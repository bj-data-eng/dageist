/**
 * @file Arranges the code of a row on its lines. What the lines hold is measured once it is drawn: a
 * chain of methods that does not fit on one line has a line for each method, and a list that no
 * line has room for is folded, with a count of the rest. The chains are broken first, since a list
 * has more room in a line of its own.
 */

import { useLayoutEffect } from 'react';

/** The flows that are arranged once what is being drawn is drawn. */
const waiting = new WeakSet<Element>();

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

/** Breaks the chains of `flow` that do not fit on a line, and folds the lists that do not. */
export function arrange(flow: Element): void {
  // What is dragged stands beside its line, and what it was among keeps its order until it is put
  // down.
  if (flow.querySelector('[data-dnd-dragging]') !== null) return;
  const chains = [...flow.querySelectorAll<HTMLElement>('.dg-chain')];
  const lists = [...flow.querySelectorAll<HTMLElement>('.dg-many')];
  // A chain is measured with its lists whole, and a chain inside a method after the one it is in.
  for (const chain of chains) delete chain.dataset.dgBroken;
  for (const list of lists) showFirst(list, Number.POSITIVE_INFINITY);
  for (const chain of chains) {
    if (needsLines(chain)) chain.dataset.dgBroken = '';
  }
  for (const list of lists) fold(list);
}

/**
 * Returns whether the methods of `chain` need lines of their own: one of them sets something out on
 * lines, or they do not all stand on the line that what comes before them ends on, where the mark
 * that a chain begins with stands. One method alone goes to the next line without that.
 */
function needsLines(chain: HTMLElement): boolean {
  if (chain.querySelector('.dg-lines, .dg-parts') !== null) return true;
  const mark = chain.querySelector(':scope > .dg-chain-start');
  const methods = [...chain.querySelectorAll(':scope > .dg-link')];
  if (mark === null || methods.length < 2) return false;
  const height = Number.parseFloat(getComputedStyle(chain).lineHeight);
  const { top, bottom } = mark.getBoundingClientRect();
  const middle = (top + bottom) / 2;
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
 * less the brackets it stands in. What follows the list takes none of it, since that can go to the
 * next line.
 */
function roomFor(list: HTMLElement): number {
  const flow = list.closest('[data-dg-flow]');
  if (flow === null) return Number.POSITIVE_INFINITY;
  const brackets = [...list.querySelectorAll(':scope > .dg-open, :scope > .dg-close')];
  const taken = brackets.reduce((sum, bracket) => sum + advanceOf(bracket), 0);
  // Rounded up, so that a part of a pixel does not fold what fits.
  return Math.ceil(flow.getBoundingClientRect().right - list.getBoundingClientRect().left - taken);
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
 * wider than a line together with the count leaves the count alone.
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
  // The list stands on the line that has room for all of it, if there is one.
  show(entries.length);
  const widths = entries.map((entry) => entry.getBoundingClientRect().width);
  if (widths.reduce((sum, width) => sum + width, 0) > roomFor(list)) {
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
  }
  // A mistake that is folded away shows on the count that stands for it.
  count.classList.toggle(
    'dg-wrong',
    entries.slice(shown).some((entry) => entry.querySelector('.dg-wrong') !== null),
  );
}
