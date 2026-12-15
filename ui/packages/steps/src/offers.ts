/**
 * @file What the step editor's lists offer, and the helpers that build it.
 */

import type { Offer, OfferGroup, Tone } from '@dageist/design';

import type { Dtype, Frame } from './model/frame';
import { findColumn } from './model/frame';
import { fieldsInOrder } from './model/ordering';

/** Reports whether what was typed is found in any of `texts`. Nothing typed finds everything. */
export function matches(typed: string, ...texts: readonly string[]): boolean {
  const sought = typed.trim().toLowerCase();
  return sought === '' || texts.some((text) => text.toLowerCase().includes(sought));
}

/** Returns a row that shows `label` as a plain block in `tone`, changed by whatever is in `more`. */
export function offer(
  label: string,
  tone: Tone,
  note: string,
  onPick: () => void,
  more: Partial<Offer> = {},
): Offer {
  return {
    id: `${tone}:${label}`,
    label,
    tone,
    look: 'plain',
    note,
    reason: null,
    ticked: null,
    act: false,
    extra: null,
    onPick,
    ...more,
  };
}

/** Returns `offers` under a heading that says how many there are. */
export function counted(title: string, offers: readonly Offer[]): OfferGroup {
  return { title, counted: true, offers };
}

/** Returns `offers` under a heading, or under none. */
export function titled(title: string | null, offers: readonly Offer[]): OfferGroup {
  return { title, counted: false, offers };
}

/** How the fields of a frame are offered. */
export interface FieldOffering {
  /** Returns why a field of `dtype` cannot be picked, or `null` when it can. */
  readonly reasonFor: (dtype: Dtype) => string | null;
  /** The fields that are ticked, in a list that takes several. `null` in one that takes one. */
  readonly chosen: readonly string[] | null;
  /**
   * The fields to list, in the order to list them, for a list that takes several and keeps its
   * rows where they are while it is open. Without it the ticked fields come first.
   */
  readonly rows?: readonly string[];
  /** Returns the control a ticked field has at the end of its row, or `null`. */
  readonly renderExtra: (name: string) => React.ReactNode;
  readonly onPick: (name: string) => void;
}

/**
 * Lists the fields of `frame` that match what was typed, each with its exact dtype. In a list that
 * takes several, the ticked fields come first, in the order the document holds them, and the rest
 * follow in the order of the rows.
 */
export function fieldOffers(frame: Frame, typed: string, offering: FieldOffering): Offer[] {
  const { reasonFor, chosen, renderExtra, onPick } = offering;
  const pick = (name: string): (() => void) => {
    return () => {
      onPick(name);
    };
  };
  const rowOf = (name: string, ticked: boolean | null): Offer => {
    const column = findColumn(frame, name);
    // A ticked field that is no longer in the rows is still listed, so that it can be unticked.
    return column === null
      ? offer(name, 'column', 'not in the table', pick(name), {
          id: `missing:${name}`,
          ticked,
          extra: renderExtra(name),
        })
      : offer(name, 'column', column.dtype, pick(name), {
          reason: reasonFor(column.dtype),
          ticked,
          extra: renderExtra(name),
        });
  };
  const wanted = (name: string): boolean => matches(typed, name);
  if (chosen === null) {
    return frame.filter((column) => wanted(column.name)).map((column) => rowOf(column.name, null));
  }
  const held = new Set(chosen);
  if (offering.rows !== undefined) {
    return offering.rows.map((name) => rowOf(name, held.has(name)));
  }
  const { ticked, others } = fieldsInOrder(
    frame.map((column) => column.name),
    chosen,
    wanted,
  );
  return [...ticked.map((name) => rowOf(name, true)), ...others.map((name) => rowOf(name, false))];
}

/** Offers every field, one to pick, with nothing ruled out. */
export function anyField(onPick: (name: string) => void): FieldOffering {
  return { reasonFor: () => null, chosen: null, renderExtra: () => null, onPick };
}
