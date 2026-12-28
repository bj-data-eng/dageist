/**
 * @file Arranges the code of a row on its lines. What the lines hold is measured once it is drawn:
 * a new name goes to the next line with what it holds, a chain of methods that does not fit on one
 * line has a line for each method, what stands in round brackets and does not fit on one line has
 * lines of its own between them, and a list that no line has room for is folded, with a count of
 * the rest. The chains are broken and the brackets opened before the lists are folded, since a list
 * has more room in a line of its own. The last word before closing brackets holds their room
 * meanwhile, so that a line that has room for the word with its brackets does not part them. A
 * folded list lets go of the brackets after it where they would leave no entry of it in view.
 */

import { useLayoutEffect } from 'react';

/** By how many pixels the widths of words that fill a line can add up to more than the line. */
const INEXACT = 0.05;

/** How many pixels a closing bracket goes into the room round the word before it. */
const TUCKED = 6;

/** The flows that are arranged once what is being drawn is drawn. */
const waiting = new WeakSet<Element>();

/** The flows that are arranged once what is dragged in them is put down. */
const dragged = new WeakSet<Element>();

/**
 * Arranges the flow that `element` stands in, once everything that is being drawn with it is drawn
 * and before the page is painted. An element that is in no flow has all the room it takes.
 */
export function requestArrange(element: Element | null): void {
  const flow = element?.closest('[data-dg-flow]') ?? null;
  if (flow === null || waiting.has(flow)) return;
  waiting.add(flow);
  queueMicrotask(() => {
    waiting.delete(flow);
    arrange(flow);
  });
}

/** Arranges the flow that `element` stands in after every drawing of the component that calls it. */
export function useArranged(element: Element | null): void {
  useLayoutEffect(() => {
    requestArrange(element);
  });
}

/** What closing brackets can stand after, the brackets themselves, and the commas and colons. */
const WORDS = '.dg-token, .dg-token-input, .dg-remark, .dg-open, .dg-close, .dg-tight, .dg-many';

/** A comma after a thing that a function is given on a line of its own, which is not drawn. */
const HIDDEN_COMMA = '.dg-enclosed[data-dg-open] > .dg-given-to > .dg-tight:last-child';

/** Closing brackets side by side in one box, such as a method. */
interface Run {
  readonly closers: [HTMLElement, ...HTMLElement[]];
  /** The outermost box on the line that holds the word before them and not them, or `null` for none. */
  readonly box: HTMLElement | null;
  /** What stands directly before them: the word, or the last bracket of the run before. */
  readonly last: HTMLElement;
  /** The comma directly after them, or `null` for none. */
  comma: HTMLElement | null;
}

/** A word, and the closing brackets directly after it, from the innermost box to the outermost. */
interface Closed {
  readonly word: HTMLElement;
  readonly runs: Run[];
}

/**
 * Returns whether `word` is a closing bracket that a line can part from what is before it. One below
 * the lines that it closes starts a line of its own.
 */
function isCloser(word: Element): boolean {
  const before = word.previousElementSibling;
  return (
    word.classList.contains('dg-close') &&
    before?.classList.contains('dg-open') !== true &&
    before?.matches('[data-dg-open]') !== true
  );
}

/**
 * Returns the outermost box on the line that `word` is in and `closer`, a bracket after it, is not,
 * or `null` where there is none. Returns `undefined` where `word` is on lines of its own, which the
 * bracket stands below.
 */
function boxBefore(word: HTMLElement, closer: HTMLElement): HTMLElement | null | undefined {
  let found: HTMLElement | null = null;
  for (let box = word.parentElement; box?.contains(closer) === false; box = box.parentElement) {
    const { display } = getComputedStyle(box);
    if (display.startsWith('inline-')) {
      found = box;
    } else if (display !== 'inline') {
      // What a box on the line holds is a block in it, and goes where the box goes.
      const outer = box.parentElement;
      if (outer === null || getComputedStyle(outer).display !== 'inline-flex') return undefined;
    }
  }
  return found;
}

/**
 * Returns every word of `flow` with the closing brackets directly after it. A list that folds is one
 * word with its own brackets, and so are the brackets of an empty list.
 */
function closedWords(flow: Element): readonly Closed[] {
  const found: Closed[] = [];
  let closed: Closed | null = null;
  let last: HTMLElement | null = null;
  for (const element of flow.querySelectorAll<HTMLElement>(WORDS)) {
    if (element.parentElement?.closest('.dg-many') !== null) continue;
    // No comma stands between the lines of what is in brackets.
    if (element.matches(HIDDEN_COMMA)) continue;
    const run: Run | undefined = closed?.runs.at(-1);
    if (element.classList.contains('dg-tight')) {
      if (run !== undefined && run.closers.at(-1) === last) run.comma = element;
      closed = null;
      continue;
    }
    const before = last;
    last = element;
    if (!isCloser(element)) {
      closed = { word: element, runs: [] };
      continue;
    }
    if (closed === null || before === null) continue;
    const box = boxBefore(closed.word, element);
    if (box === undefined) {
      closed = null;
    } else if (run !== undefined && run.box === box) {
      run.closers.push(element);
    } else {
      if (run === undefined) found.push(closed);
      closed.runs.push({ closers: [element], box, last: before, comma: null });
    }
  }
  return found;
}

/** The marks that {@link holdClosers} and {@link settleClosers} leave, and the measures with them. */
const HOLD_MARKS = ['dgHolds', 'dgBegins', 'dgEnds', 'dgMoved'] as const;
const HOLD_MEASURES = ['--dg-closers', '--dg-after', '--dg-across', '--dg-down'] as const;

/** Takes from `element` the room that it holds for brackets, or its place in such room. */
function clearHold(element: HTMLElement): void {
  for (const mark of HOLD_MARKS) delete element.dataset[mark];
  for (const measure of HOLD_MEASURES) element.style.removeProperty(measure);
}

/**
 * Lets each word before closing brackets in `within` hold the room for all of them. The brackets are
 * drawn in that room. Each run goes back from the end of the box before it to its place in the
 * room, and leaves the room for the runs after it, so no run takes any room.
 */
function holdClosers(within: Element): void {
  for (const element of within.querySelectorAll<HTMLElement>(
    '[data-dg-holds], [data-dg-begins], [data-dg-ends], [data-dg-moved]',
  )) {
    clearHold(element);
  }
  for (const { word, runs } of closedWords(within)) {
    let after = runs.reduce((sum, { closers }) => sum + closers.length, 0);
    word.dataset.dgHolds = '';
    word.style.setProperty('--dg-closers', String(after));
    for (const { closers } of runs) {
      const [first] = closers;
      const end = closers.at(-1) ?? first;
      after -= closers.length;
      first.dataset.dgBegins = '';
      first.style.setProperty('--dg-closers', String(closers.length));
      end.dataset.dgEnds = '';
      for (const element of [first, end]) element.style.setProperty('--dg-after', String(after));
    }
  }
}

/** Returns where the last line of `element` is. */
function lastBoxOf(element: Element): DOMRect {
  return [...element.getClientRects()].at(-1) ?? element.getBoundingClientRect();
}

/** Returns whether `list` had to let go of the brackets after it to show its first entry. */
function hasLetGo(list: HTMLElement): boolean {
  return list.style.getPropertyValue('--dg-closers') !== '' && list.dataset.dgHolds === undefined;
}

/** Returns the room that `word` holds for the brackets after it. */
function roomHeldBy(word: Element): number {
  return word.matches('[data-dg-holds]')
    ? Number.parseFloat(getComputedStyle(word).marginRight)
    : 0;
}

/**
 * Settles the closing brackets of `flow` once its lines are arranged. Where a line is too short
 * for a word with its brackets, the word holds no room, so that it does not wrap within itself for
 * them, and the brackets go to the next line and not past the edge. Brackets outside the box of the
 * word are drawn at the last word in it, with the comma after them, where the box ends elsewhere: a
 * method that wraps has its last word on another line, and WebKit makes some boxes a little too
 * wide. The brackets keep their place among what is on the line, so nothing else moves.
 */
function settleClosers(flow: Element): void {
  const edge = flow.getBoundingClientRect().right + INEXACT;
  const held = closedWords(flow).filter(({ word, runs }) => {
    const isWhole = !word.matches('.dg-token, .dg-token-input') || !wraps(word);
    const room = roomHeldBy(word);
    if (isWhole && room > 0 && lastBoxOf(word).right + room <= edge) return true;
    clearHold(word);
    for (const closer of runs.flatMap(({ closers }) => closers)) clearHold(closer);
    return false;
  });
  const height = Number.parseFloat(getComputedStyle(flow).lineHeight);
  for (const { box, last, closers, comma } of held.flatMap(({ runs }) => runs)) {
    if (box === null) continue;
    const from = closers[0].getBoundingClientRect();
    const to = lastBoxOf(last);
    // A bracket is as far into the room round a word as it is after a word on its own line.
    const across = to.right - TUCKED - from.left;
    const lines = Math.round((to.top + to.bottom - from.top - from.bottom) / 2 / height);
    if (lines === 0 && Math.abs(across) < 1) continue;
    for (const moved of comma === null ? closers : [...closers, comma]) {
      moved.dataset.dgMoved = '';
      moved.style.setProperty('--dg-across', `${String(across)}px`);
      moved.style.setProperty('--dg-down', `${String(lines * height)}px`);
    }
  }
}

/**
 * Arranges `flow`: keeps closing brackets with the word before them, moves the new names that a line
 * parts from what they hold, breaks the chains and opens the brackets that do not fit on a line, and
 * folds the lists that do not.
 */
export function arrange(flow: Element): void {
  // What is dragged stands beside its line, and what it was among keeps its order, until it is put
  // down.
  if (flow.querySelector('[data-dnd-dragging]') !== null) {
    if (dragged.has(flow)) return;
    dragged.add(flow);
    requestAnimationFrame(() => {
      dragged.delete(flow);
      arrange(flow);
    });
    return;
  }
  const units = [...flow.querySelectorAll<HTMLElement>('.dg-assigned, .dg-chain, .dg-enclosed')];
  const lists = [...flow.querySelectorAll<HTMLElement>('.dg-many')];
  const paired = [...flow.querySelectorAll<HTMLElement>('.dg-paired')];
  for (const { dataset } of paired) delete dataset.dgUnder;
  // What stood in brackets when the flow was last arranged can have none now.
  for (const { dataset } of flow.querySelectorAll<HTMLElement>('[data-dg-open]')) {
    delete dataset.dgOpen;
  }
  arrangeUnits(flow, units, lists);
  const edge = flow.getBoundingClientRect().right + INEXACT;
  for (const pair of paired) {
    if (!lacksRoom(pair, edge)) continue;
    pair.dataset.dgUnder = '';
    // What is in the value has more room under the name than it was arranged for beside it.
    const isInside = (element: HTMLElement): boolean => pair.contains(element);
    arrangeUnits(flow, units.filter(isInside), lists.filter(isInside));
  }
  // What was moved last can have taken room from what stood on one line before.
  for (const unit of units) {
    if (unit.classList.contains('dg-enclosed') && isSplit(unit)) open(flow, unit);
  }
  settleClosers(flow);
}

/** What is in round brackets and has lines of its own whatever room there is. */
const ON_LINES =
  '.dg-enclosed:is([data-dg-on-lines], :has(.dg-lines, .dg-enclosed[data-dg-on-lines]))';

/**
 * Moves the names, breaks the chains and opens the brackets of `units`, which are in `flow`, then folds
 * `lists`. The units are measured with their lists whole, from the first to the last, and one that is
 * in another after the one it is in.
 */
function arrangeUnits(
  flow: Element,
  units: readonly HTMLElement[],
  lists: readonly HTMLElement[],
): void {
  for (const { dataset } of units) {
    delete dataset.dgDown;
    delete dataset.dgBroken;
    delete dataset.dgOpen;
  }
  for (const unit of units) {
    if (unit.matches(ON_LINES)) unit.dataset.dgOpen = '';
  }
  holdClosers(flow);
  for (const list of lists) {
    showFirst(list, Number.POSITIVE_INFINITY);
    // It may have more room than it had when it let go of its brackets.
    if (hasLetGo(list)) list.dataset.dgHolds = '';
  }
  for (const unit of units) {
    if (unit.classList.contains('dg-chain')) {
      if (needsLines(unit)) unit.dataset.dgBroken = '';
    } else if (unit.classList.contains('dg-enclosed')) {
      if (isSplit(unit)) open(flow, unit);
    } else {
      keepTogether(unit);
    }
  }
  for (const list of lists) fold(list);
}

/**
 * Returns whether what `enclosed` holds does not stand on one line with its brackets, so that it needs
 * lines of its own.
 */
function isSplit(enclosed: HTMLElement): boolean {
  if (enclosed.dataset.dgOpen !== undefined) return false;
  const before = enclosed.previousElementSibling;
  const after = enclosed.nextElementSibling;
  if (before === null || after === null) return false;
  const height = Number.parseFloat(getComputedStyle(enclosed).lineHeight);
  return after.getBoundingClientRect().top - before.getBoundingClientRect().top >= height / 2;
}

/**
 * Sets what `enclosed` holds in on lines of its own. What it stands in has lines of its own then too,
 * and a closing bracket below those lines is no longer one that a word holds room for.
 */
function open(flow: Element, enclosed: HTMLElement): void {
  let outermost = enclosed;
  for (
    let unit: HTMLElement | null | undefined = enclosed;
    unit !== null && unit !== undefined && flow.contains(unit);
    unit = unit.parentElement?.closest<HTMLElement>('.dg-chain, .dg-enclosed')
  ) {
    if (unit.classList.contains('dg-chain')) {
      unit.dataset.dgBroken = '';
    } else if (unit.dataset.dgOpen === undefined) {
      unit.dataset.dgOpen = '';
      outermost = unit;
    }
  }
  // A word in the line that it stands in holds no room for a bracket outside the line: what the line
  // is in was open before.
  holdClosers(outermost.closest('.dg-given-to, .dg-line') ?? flow);
}

/** Returns whether `element` is drawn. */
function isDrawn(element: Element): boolean {
  return element.getClientRects().length > 0;
}

/** Returns whether what `assigned` holds begins on a line below that of its name. */
function isApart(assigned: HTMLElement): boolean {
  const name = assigned.querySelector(':scope > .dg-name');
  const first = [...assigned.querySelectorAll('.dg-token, .dg-token-input')].find(
    (word) => name?.contains(word) !== true && isDrawn(word),
  );
  if (name === null || first === undefined) return false;
  // What is set out on lines of its own begins below the name.
  const lines = first.closest('.dg-lines');
  if (lines !== null && assigned.contains(lines)) return false;
  return first.getBoundingClientRect().top >= name.getBoundingClientRect().bottom - 2;
}

/**
 * Moves the name of `assigned` to the next line where a line parts it from what it holds. A name that
 * begins a line stays there: what it holds is then too long to stand beside it.
 */
function keepTogether(assigned: HTMLElement): void {
  if (!isApart(assigned)) return;
  assigned.dataset.dgDown = '';
  if (isApart(assigned)) delete assigned.dataset.dgDown;
}

/** Returns whether `word` is wider than its line, so that it wraps within itself. */
function wraps(word: Element): boolean {
  const height = Number.parseFloat(getComputedStyle(word).lineHeight);
  return word.getBoundingClientRect().height >= 2 * height;
}

/**
 * Returns whether the value of `pair` has too little room beside what says what it is: a word of it
 * wraps within itself or goes past the end of the line, or a list in it shows none of its entries or
 * had to let go of the brackets after it.
 */
function lacksRoom(pair: HTMLElement, edge: number): boolean {
  const value = pair.lastElementChild;
  if (value === null) return false;
  return (
    [...value.querySelectorAll('.dg-token')].some(
      (word) => isDrawn(word) && word.getBoundingClientRect().right > edge,
    ) ||
    [...value.querySelectorAll('.dg-token')].some((word) => isDrawn(word) && wraps(word)) ||
    [...value.querySelectorAll<HTMLElement>('.dg-many')].some((list) => {
      const entries = [...list.querySelectorAll('[data-dg-entry]')];
      return hasLetGo(list) || (entries.length > 0 && !entries.some(isDrawn));
    })
  );
}

/**
 * Returns whether the methods of `chain` need lines of their own: one of them sets something out on
 * lines, or they do not all stand on the line that what comes before them ends on, where the mark
 * that a chain begins with stands. One method alone goes to the next line without that.
 */
function needsLines(chain: HTMLElement): boolean {
  if (chain.querySelector('.dg-lines, [data-dg-open]') !== null) return true;
  const mark = chain.querySelector(':scope > .dg-chain-start');
  const methods = [...chain.querySelectorAll(':scope > .dg-link')];
  if (mark === null || methods.length < 2) return false;
  const height = Number.parseFloat(getComputedStyle(chain).lineHeight);
  const { top, bottom } = mark.getBoundingClientRect();
  const middle = (top + bottom) / 2;
  // A browser can take the mark to the next line with the first method.
  const before = chain.previousElementSibling;
  if (before !== null && lastBoxOf(before).bottom < middle) return true;
  return methods.some((method) => {
    const box = method.getBoundingClientRect();
    return middle < box.top || middle >= box.top + height || box.height >= 1.5 * height;
  });
}

/** Shows the first `shown` entries of `list` and the count of the rest. */
function showFirst(list: HTMLElement, shown: number): void {
  const entries = [...list.querySelectorAll('[data-dg-entry]')];
  const count = list.querySelector('[data-dg-count]');
  if (count === null) return;
  const rest = Math.max(0, entries.length - shown);
  for (const [at, entry] of entries.entries()) entry.classList.toggle('dg-extra', at >= shown);
  count.classList.toggle('dg-extra', rest === 0);
  count.textContent = `+${String(rest)}`;
}

/** Returns the width that `element` takes on its line, with its margins. */
function advanceOf(element: Element): number {
  const { marginLeft, marginRight } = getComputedStyle(element);
  return (
    element.getBoundingClientRect().width +
    Number.parseFloat(marginLeft) +
    Number.parseFloat(marginRight)
  );
}

/**
 * Returns the room of the entries of `list`, from where it starts to the end of the line of code,
 * less the brackets it stands in and the room that it holds for the brackets after it. What else
 * follows the list takes none of it, since that can go to the next line.
 */
function roomFor(list: HTMLElement): number {
  const flow = list.closest('[data-dg-flow]');
  if (flow === null) return Number.POSITIVE_INFINITY;
  const brackets = [...list.querySelectorAll(':scope > .dg-open, :scope > .dg-close')];
  const taken = brackets.reduce((sum, bracket) => sum + advanceOf(bracket), roomHeldBy(list));
  // The sums of widths are not exact, which does not fold what fits.
  return flow.getBoundingClientRect().right - list.getBoundingClientRect().left - taken + INEXACT;
}

/**
 * Returns how many entries of `widths` fit in `room` before the count of the rest, which is as wide
 * as `countWidth` says for each count.
 */
function fitting(
  widths: readonly number[],
  countWidth: (rest: number) => number,
  room: number,
): number {
  let used = 0;
  const over = widths.findIndex((width, at) => {
    used += width;
    return used + countWidth(widths.length - at - 1) > room;
  });
  return over === -1 ? widths.length : over;
}

/**
 * Folds `list` where no line has room for all its entries. A list that has room on the next line
 * goes there whole. One that folds shows as many of its entries as fit on the line, and a count of
 * the rest. The entries are measured, not counted, so long names fold sooner than short ones. The
 * first entry shows beside the count, since a count alone says nothing of what the list holds, and
 * takes the list to the next line where this one has no room for them. Only a first entry that is
 * wider than a line together with the count leaves the count alone. The brackets after the list count
 * as part of it, except where that would leave the count alone.
 */
function fold(list: HTMLElement): void {
  const entries = [...list.querySelectorAll('[data-dg-entry]')];
  const count = list.querySelector('[data-dg-count]');
  if (count === null) return;
  let shown = entries.length;
  const show = (now: number): void => {
    shown = now;
    showFirst(list, now);
  };
  // Every digit is as wide as another, so a count is measured once for each number of digits.
  const measured = new Map<number, number>();
  const countWidth = (rest: number): number => {
    if (rest === 0) return 0;
    const text = `+${String(rest)}`;
    const known = measured.get(text.length);
    if (known !== undefined) return known;
    count.textContent = text;
    const { width } = count.getBoundingClientRect();
    measured.set(text.length, width);
    return width;
  };
  show(entries.length);
  const widths = entries.map((entry) => entry.getBoundingClientRect().width);
  const fit = (): void => {
    // The list stands on the line that has room for all of it, if there is one.
    show(entries.length);
    if (widths.reduce((sum, width) => sum + width, 0) <= roomFor(list)) return;
    // A list that folds starts with its first entry and the count.
    show(Math.min(1, entries.length));
    let room = roomFor(list);
    show(fitting(widths, countWidth, room));
    // With more entries the method that holds the list can go to the next line, where the list has
    // more room.
    for (let next = roomFor(list); next > room; next = roomFor(list)) {
      room = next;
      show(fitting(widths, countWidth, room));
    }
  };
  fit();
  // The first entry is worth more than the brackets after the list, which then go to the next line.
  if (shown === 0 && roomHeldBy(list) > 0) {
    delete list.dataset.dgHolds;
    fit();
    // The count stands alone either way, so it keeps the brackets.
    if (shown === 0) list.dataset.dgHolds = '';
  }
  // A mistake that is folded away shows on the count that stands for it.
  count.classList.toggle(
    'dg-wrong',
    entries.slice(shown).some((entry) => entry.querySelector('.dg-wrong') !== null),
  );
}
