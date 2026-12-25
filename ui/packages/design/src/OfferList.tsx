/**
 * @file The list a word opens: a note about the word when there is one, a
 * search box, then what is on offer in groups. Each row shows the thing as
 * the word it would become and a few words on what it is. A row that cannot
 * be picked says why. What is typed narrows the offer, and the caller may
 * offer the typed string itself as a value. At its foot the list holds what
 * can be done to the thing the word names, such as adding after it and taking
 * it away.
 */

import { useEffect, useRef, useState } from 'react';

import type { Look, Tone } from './Token';
import { cx } from './cx';

/** One row of an offer. */
export interface Offer {
  /** Tells the row from the others in its list. */
  readonly id: string;
  /** What the row's block says. */
  readonly label: string;
  readonly tone: Tone;
  readonly look: Look;
  /** A word on what the row is, such as its dtype. */
  readonly note: string;
  /** Why the row cannot be picked, or `null` when it can. */
  readonly reason: string | null;
  /** Whether the row is ticked, in a list that takes several. `null` in a list that takes one. */
  readonly ticked: boolean | null;
  /** Whether the row does something, such as adding a line. Enter is not meant for such a row. */
  readonly act: boolean;
  /** A control shown at the end of the row, such as the name a ticked column is given. */
  readonly extra: React.ReactNode;
  readonly onPick: () => void;
}

/** What a row is wrapped in, where its group lets rows be dragged to another index. */
export interface RowWrapProps {
  /** The row's offer. */
  readonly offer: Offer;
  /** Where the row stands among the rows of its group. */
  readonly index: number;
  readonly children: React.ReactNode;
}

/** Rows that belong together, under one heading. */
export interface OfferGroup {
  /** The heading, or `null` for rows that need none. */
  readonly title: string | null;
  /** Whether the heading says how many rows there are. */
  readonly counted: boolean;
  readonly offers: readonly Offer[];
  /**
   * Wraps each row of the group, for a caller that lets rows be dragged to another index. The
   * rows are then shown in the order they are given, not where they stood when the list opened,
   * so a row put at another index stays there.
   */
  readonly rowWrap?: React.ComponentType<RowWrapProps> | undefined;
}

/** Something done to the thing a word names, offered at the foot of its list. */
export interface ListAction {
  readonly label: string;
  readonly onPress: () => void;
}

/** What an offer list shows and reports. */
export interface OfferListProps {
  /** A note about the word the list belongs to, shown above the search box. */
  readonly about?: readonly string[];
  /** Whether the note is code, and so set in the code font. */
  readonly aboutCode?: boolean;
  /** What can be done to the thing the word names, shown at the foot of the list. */
  readonly actions?: readonly ListAction[];
  /** What the search box says while it is empty. */
  readonly placeholder: string;
  /** Returns what is on offer for the string typed so far. */
  readonly groups: (typed: string) => readonly OfferGroup[];
  /**
   * Whether the list is its actions alone: a word that names a part and has nothing to choose
   * from. It then has no search box and no rows, and says nothing is found where nothing is.
   */
  readonly actionsOnly?: boolean;
  /** Whether the list stays open when a row is picked, as one that takes several does. */
  readonly keepOpen: boolean;
  /** Whether the list is wide enough for a control at the end of its rows. */
  readonly wide: boolean;
  /** Called when a row was picked and the list is done with. */
  readonly onDone: () => void;
  /**
   * Called with what is typed into the search box each time it changes, for a
   * caller whose rows depend on it, as the rows that offer what was typed do.
   */
  readonly onType?: ((typed: string) => void) | undefined;
}

/** Returns what tells a row from every other row of a list: its group and its id. */
function keyOf(group: OfferGroup, offer: Offer): string {
  return `${group.title ?? ''}\u0000${offer.id}`;
}

/** Returns the index of every row within its group. */
function indicesOf(groups: readonly OfferGroup[]): ReadonlyMap<string, number> {
  const indices = new Map<string, number>();
  for (const group of groups) {
    for (const [at, offer] of group.offers.entries()) indices.set(keyOf(group, offer), at);
  }
  return indices;
}

/** Shows what is on offer and picks from it by pointer or keyboard. */
export function OfferList({
  about = [],
  aboutCode = false,
  actions = [],
  placeholder,
  groups,
  actionsOnly = false,
  keepOpen,
  wide,
  onDone,
  onType,
}: OfferListProps): React.JSX.Element {
  const [typed, setTyped] = useState('');
  /** The row the keyboard is on, or `null` for the first one Enter is meant for. */
  const [marked, setMarked] = useState<string | null>(null);
  // Where each row stood when the list opened or was last searched. A list that stays open
  // keeps those indices while rows are ticked, so the row under the pointer does not move away
  // from it. A list that closes at a pick has no ticks, and shows its rows in the order it is
  // given them, so a row that arrives later, as an answer does, takes its place among the rest.
  const [indices, setIndices] = useState(() => indicesOf(groups('')));
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const firstAction = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    // A list that is its actions alone has no search box, and the keyboard reaches a list only from
    // inside it: Tab from the word that opened it goes on to the next word.
    (search.current ?? firstAction.current)?.focus();
  }, []);

  const choices = !actionsOnly;
  const shown = groups(typed)
    .filter((group) => group.offers.length > 0)
    .map((group) => {
      const offers = [...group.offers];
      const indexOf = (offer: Offer): number =>
        indices.get(keyOf(group, offer)) ?? Number.MAX_SAFE_INTEGER;
      if (keepOpen && group.rowWrap === undefined) {
        offers.sort((left, right) => indexOf(left) - indexOf(right));
      }
      return { ...group, offers };
    });
  const pickable = shown.flatMap((group) => group.offers).filter((offer) => offer.reason === null);
  const first = pickable.find((offer) => !offer.act) ?? pickable[0];
  const chosen = pickable.find((offer) => offer.id === marked) ?? first;

  const chosenId = chosen?.id ?? null;
  useEffect(() => {
    // The row the keyboard is on is kept in view.
    if (chosenId === null) return;
    list.current?.querySelector('.dg-chosen')?.scrollIntoView({ block: 'nearest' });
  }, [chosenId]);

  const pick = (offer: Offer): void => {
    if (offer.reason !== null) return;
    offer.onPick();
    if (!keepOpen) onDone();
  };
  const step = (by: number): void => {
    const at = chosen === undefined ? -1 : pickable.indexOf(chosen);
    const next = pickable[(at + by + pickable.length) % pickable.length];
    if (next !== undefined) setMarked(next.id);
  };

  return (
    <div className={cx('dg-offers', wide && 'dg-wide')}>
      {about.length > 0 && (
        <div className={cx('dg-about', aboutCode && 'dg-code-note')}>
          {about.map((line, at) => (
            <div key={at}>{line}</div>
          ))}
        </div>
      )}
      {choices && (
        <label className="dg-search">
          <input
            ref={search}
            type="text"
            aria-label={placeholder}
            placeholder={placeholder}
            spellCheck={false}
            value={typed}
            onChange={(event) => {
              setTyped(event.currentTarget.value);
              onType?.(event.currentTarget.value);
              setMarked(null);
              setIndices(indicesOf(groups(event.currentTarget.value)));
            }}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
                event.preventDefault();
                step(event.key === 'ArrowDown' ? 1 : -1);
              } else if (event.key === 'Enter' && chosen !== undefined) {
                event.preventDefault();
                pick(chosen);
              }
            }}
          />
        </label>
      )}
      {choices && (
        <div
          ref={list}
          // The rows are moved through by the arrow keys from the search box, so the list that
          // holds them, which a browser lets be focused to scroll it, is not a tab stop.
          tabIndex={-1}
          className="dg-offer-list"
        >
          {shown.map((group, at) => (
            <section
              // Groups keep their order while the list is open, so a group's index identifies it.
              key={group.title ?? String(at)}
              aria-label={group.title ?? undefined}
              className="dg-group"
            >
              {group.title !== null && (
                <div className="dg-group-head">
                  {group.title}
                  {group.counted && <span>{group.offers.length}</span>}
                </div>
              )}
              {group.offers.map((offer, index) => {
                const row = (
                  <div key={offer.id} className={cx('dg-offer', offer === chosen && 'dg-chosen')}>
                    <button
                      type="button"
                      tabIndex={-1}
                      disabled={offer.reason !== null}
                      title={offer.reason ?? undefined}
                      aria-pressed={offer.ticked ?? undefined}
                      className="dg-offer-pick"
                      onPointerDown={(event) => {
                        // A press on a row must not take the search box's focus.
                        event.preventDefault();
                      }}
                      onClick={() => {
                        pick(offer);
                      }}
                    >
                      {offer.ticked !== null && <span aria-hidden="true" className="dg-tick" />}
                      <span data-tone={offer.tone} data-look={offer.look} className="dg-token">
                        {offer.label}
                      </span>
                      {/* The note stays beside a control at the end of the row, so a row always says what it is. */}
                      <span className="dg-offer-note">{offer.reason ?? offer.note}</span>
                    </button>
                    {offer.extra}
                  </div>
                );
                const Wrap = group.rowWrap;
                return Wrap === undefined ? (
                  row
                ) : (
                  <Wrap key={offer.id} offer={offer} index={index}>
                    {row}
                  </Wrap>
                );
              })}
            </section>
          ))}
          {shown.length === 0 && (
            <div className="dg-nothing">
              {typed.trim() === '' ? 'No entries' : `No matches for “${typed.trim()}”`}
            </div>
          )}
        </div>
      )}
      {actions.length > 0 && (
        <div className="dg-acts">
          {actions.map((action, at) => (
            <button
              key={action.label}
              ref={at === 0 ? firstAction : undefined}
              type="button"
              className="dg-act"
              onClick={() => {
                onDone();
                action.onPress();
              }}
            >
              {action.label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
