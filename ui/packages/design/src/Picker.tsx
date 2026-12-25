/**
 * @file The slot: what takes a value. At rest it shows what it holds as a
 * word, or several things as several words. A click opens the list it is
 * filled from. A slot whose word names the part it stands in also offers,
 * at the foot of that list, what can be done to the part. A slot that holds
 * several folds them to the room on its line and counts the rest, so a long
 * list is truncated before it would wrap.
 */

import {
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useState,
} from 'react';

import type { Look, Tone } from './Token';
import { Token } from './Token';
import { HintContext } from './Hint';
import type { ListAction, OfferGroup } from './OfferList';
import { OfferList } from './OfferList';
import { SyntaxUnitContext } from './SyntaxUnit';
import { Popover } from './Popover';

/** What every slot needs to open its list. */
interface Listing {
  /** What the slot is for, for assistive technology. */
  readonly describedAs: string;
  /** What the list's search box says while it is empty. */
  readonly placeholder: string;
  /** Returns what the slot can take, for the string typed so far. */
  readonly offers: (typed: string) => readonly OfferGroup[];
  /** Whether the list is wide enough for a control at the end of its rows. */
  readonly wide?: boolean;
  /** Whether what the slot holds cannot be worked out. */
  readonly wrong?: boolean;
  /** Whether to open the list as soon as the slot is shown, as for something just added. */
  readonly openNow?: boolean;
  /**
   * Called when the list opens and when it closes, for a caller that asks for
   * what to offer only while the list is open.
   */
  readonly onOpenChange?: ((open: boolean) => void) | undefined;
  /** Called with what is typed into the list's search box each time it changes. */
  readonly onType?: ((typed: string) => void) | undefined;
}

/** What a slot that holds one thing shows and offers. */
export interface PickerProps extends Listing {
  readonly label: string;
  readonly tone: Tone;
  readonly look: Look;
  /** Whether the slot is a faint word that waits where the next thing goes. */
  readonly waits?: boolean;
  /**
   * Whether the slot's word names the part it stands in, as a method's name
   * does. Its list then ends with what can be done to that part.
   */
  readonly names?: boolean;
  /**
   * Whether the list is what can be done to the part the word names and nothing to choose from,
   * so that it has no search box and no rows.
   */
  readonly actionsOnly?: boolean;
  /** Receives the slot's word, for a caller that drags by it or places a list against it. */
  readonly buttonRef?: (element: HTMLButtonElement | null) => void;
}

/** Shows what the slot holds as a word that opens the list it is filled from. */
export function Picker({
  label,
  tone,
  look,
  describedAs,
  placeholder,
  offers,
  wide = false,
  actionsOnly = false,
  wrong = false,
  waits = false,
  names = false,
  openNow = false,
  onOpenChange,
  onType,
  buttonRef,
}: PickerProps): React.JSX.Element {
  const [open, setOpen] = useState(openNow);
  const reportOpen = useEffectEvent((now: boolean) => {
    onOpenChange?.(now);
  });
  useEffect(() => {
    reportOpen(open);
  }, [open]);
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const note = useContext(HintContext);
  const sideActions = useContext(SyntaxUnitContext);
  const keepButton = useCallback(
    (element: HTMLButtonElement | null) => {
      setButton(element);
      buttonRef?.(element);
    },
    [buttonRef],
  );
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const actions: ListAction[] = [];
  if (names && button !== null) {
    for (const action of sideActions) {
      actions.push({
        label: action.label,
        onPress: () => {
          action.onPress(button);
        },
      });
    }
  }
  return (
    <>
      <Token
        label={label}
        tone={tone}
        look={look}
        describedAs={describedAs}
        wrong={wrong}
        waits={waits}
        expanded={open}
        buttonRef={keepButton}
        onPress={() => {
          setOpen(!open);
        }}
      />
      {open && button !== null && (
        <Popover anchor={button} onDismiss={close}>
          <OfferList
            about={note.lines}
            aboutCode={note.code}
            actions={actions}
            placeholder={placeholder}
            groups={offers}
            actionsOnly={actionsOnly}
            keepOpen={false}
            wide={wide}
            onDone={close}
            onType={onType}
          />
        </Popover>
      )}
    </>
  );
}

/** One of the several things a slot holds: a word, or two words that belong together. */
export interface Entry {
  /** Tells the entry from the others in its slot. */
  readonly id: string;
  /** Whether the entry cannot be worked out, such as a column that is no longer there. */
  readonly wrong: boolean;
  readonly blocks: ReadonlyArray<{
    readonly label: string;
    readonly tone: Tone;
    readonly look: Look;
  }>;
}

/** What an entry of a slot that holds several things is wrapped in. */
export interface EntryWrapProps {
  /** The entry's id. */
  readonly id: string;
  /** Where the entry stands among the slot's entries. */
  readonly index: number;
  readonly children: React.ReactNode;
}

/** What a slot that holds several things shows and offers. */
export interface MultiPickerProps extends Listing {
  readonly entries: readonly Entry[];
  /**
   * Wraps each entry, for a caller that lets entries be dragged to another index. The wrapper
   * holds the entry and no more: the entry is what is folded away when the room is short.
   */
  readonly entryWrap?: React.ComponentType<EntryWrapProps> | undefined;
  /** What the slot says while it holds nothing. */
  readonly empty: string;
  /** What stands between the two words of an entry, such as an arrow. A space when not given. */
  readonly between?: string;
}

/**
 * Returns how many of the entries of the list `element` belongs to stand in view, or `null`
 * where they cannot be counted. A list on a line is folded to the room it has, and the entries
 * folded away are not in view.
 */
export function entriesInView(element: Element | undefined): number | null {
  const picker = element?.closest('.dg-many');
  if (picker === null || picker === undefined) return null;
  return picker.querySelectorAll('[data-dg-entry]:not(.dg-extra)').length;
}

/** The room a count takes at the end of a folded slot. */
const COUNT_ROOM = 40;

/**
 * Returns the room the entries of `slot` have on their line: from where the
 * slot starts to the end of the line of code it is in, less whatever follows
 * the slot on that line. What follows on lines of its own, such as a step's
 * problem or the values of a function, takes no room on this one.
 */
function roomFor(picker: HTMLElement): number {
  const flow = picker.closest('[data-dg-flow]');
  if (flow === null) return Number.POSITIVE_INFINITY;
  let after = 0;
  for (let next = picker.nextElementSibling; next !== null; next = next.nextElementSibling) {
    // The methods of an expression, and what follows them, can go to the next line.
    if (next.classList.contains('dg-link')) break;
    if (!getComputedStyle(next).display.startsWith('inline')) continue;
    after += next.getBoundingClientRect().width;
  }
  return flow.getBoundingClientRect().right - after - picker.getBoundingClientRect().left;
}

/**
 * Folds `slot` to the room it has: shows as many of its entries as fit on
 * the line, and a count of the rest, so a long list is truncated before it
 * would wrap. The entries are measured, not counted, so long names fold
 * sooner than short ones.
 */
function fold(picker: HTMLElement): void {
  const entries = [...picker.querySelectorAll('[data-dg-entry]')];
  const count = picker.querySelector('[data-dg-count]');
  if (count === null) return;
  for (const entry of entries) entry.classList.remove('dg-extra');
  const widths = entries.map((entry) => entry.getBoundingClientRect().width);
  const needed = widths.reduce((sum, width) => sum + width, 0);
  // With every entry out of the way the slot stands where its line starts, which is where its
  // room has to be measured from.
  for (const entry of entries) entry.classList.add('dg-extra');
  count.classList.remove('dg-extra');
  const room = roomFor(picker);
  let shown = entries.length;
  if (needed > room) {
    let used = 0;
    shown = 0;
    for (const width of widths) {
      if (used + width > room - COUNT_ROOM) break;
      used += width;
      shown += 1;
    }
  }
  for (const entry of entries.slice(0, shown)) entry.classList.remove('dg-extra');
  count.classList.toggle('dg-extra', shown === entries.length);
  // A mistake that is folded away shows on the count that stands for it.
  const hidden = entries.slice(shown);
  count.classList.toggle(
    'dg-wrong',
    hidden.some((entry) => entry.querySelector('.dg-wrong') !== null),
  );
  count.textContent = `+${String(entries.length - shown)}`;
}

/**
 * Shows what the slot holds as words with commas between them, as a list is
 * written, folded to the room on its line with a count of the rest. Any of
 * them opens the list, which takes several and stays open.
 */
export function MultiPicker({
  entries,
  empty,
  between = ' ',
  describedAs,
  placeholder,
  offers,
  wide = false,
  wrong = false,
  openNow = false,
  entryWrap,
  onOpenChange,
  onType,
}: MultiPickerProps): React.JSX.Element {
  const [open, setOpen] = useState(openNow);
  const reportOpen = useEffectEvent((now: boolean) => {
    onOpenChange?.(now);
  });
  useEffect(() => {
    reportOpen(open);
  }, [open]);
  const [picker, setPicker] = useState<HTMLSpanElement | null>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const toggle = (): void => {
    setOpen(!open);
  };

  // What is drawn is folded after every drawing, and again whenever the line changes size.
  useLayoutEffect(() => {
    if (picker !== null) fold(picker);
  });
  useEffect(() => {
    const flow = picker?.closest('[data-dg-flow]') ?? null;
    if (picker === null || flow === null) return undefined;
    const watcher = new ResizeObserver(() => {
      fold(picker);
    });
    watcher.observe(flow);
    return () => {
      watcher.disconnect();
    };
  }, [picker]);

  return (
    <>
      <span ref={setPicker} className="dg-many">
        {entries.map((entry, at) => {
          const drawn = (
            <span key={entry.id} data-dg-entry className="dg-entry">
              {entry.blocks.map((block, part) => (
                // The words of an entry keep their indices.
                <span key={part}>
                  {part > 0 && <i className="dg-quiet">{between}</i>}
                  <Token
                    label={block.label}
                    tone={block.tone}
                    look={block.look}
                    describedAs={`${describedAs}: ${block.label}`}
                    wrong={wrong || entry.wrong}
                    expanded={open}
                    onPress={toggle}
                  />
                </span>
              ))}
              {at < entries.length - 1 && <i className="dg-quiet">,</i>}
            </span>
          );
          const Wrap = entryWrap;
          return Wrap === undefined ? (
            drawn
          ) : (
            <Wrap key={entry.id} id={entry.id} index={at}>
              {drawn}
            </Wrap>
          );
        })}
        {entries.length === 0 && (
          <Token
            label={empty}
            tone="value"
            look="none"
            describedAs={describedAs}
            wrong={wrong}
            expanded={open}
            onPress={toggle}
          />
        )}
        {/* The count of what is folded away. Its number is written when the slot is folded. */}
        <button
          type="button"
          data-dg-count
          data-tone="function"
          data-look="plain"
          aria-label={`${describedAs}: open the list of entries`}
          aria-expanded={open}
          className="dg-token dg-extra"
          onClick={toggle}
        >
          +
        </button>
      </span>
      {open && picker !== null && (
        <Popover anchor={picker} onDismiss={close}>
          <OfferList
            placeholder={placeholder}
            groups={offers}
            keepOpen
            wide={wide}
            onDone={close}
            onType={onType}
          />
        </Popover>
      )}
    </>
  );
}
