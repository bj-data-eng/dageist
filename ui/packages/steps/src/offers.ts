/**
 * @file What the step editor's lists offer, and the helpers that build it.
 */

import type { Offer, OfferGroup, Tone } from '@dageist/design';

import type { Dtype, Schema } from './model/schema';
import { findColumn } from './model/schema';
import { columnsInOrder } from './model/ordering';

/** Reports whether what was typed is found in any of `candidates`. Nothing typed finds everything. */
export function matches(typed: string, ...candidates: readonly string[]): boolean {
  const sought = typed.trim().toLowerCase();
  return sought === '' || candidates.some((candidate) => candidate.toLowerCase().includes(sought));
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

/** How the columns of a frame are offered. */
export interface ColumnOffering {
  /** Returns why a column of `dtype` cannot be picked, or `null` when it can. */
  readonly reasonFor: (dtype: Dtype) => string | null;
  /** The columns that are ticked, in a list that takes several. `null` in one that takes one. */
  readonly chosen: readonly string[] | null;
  /**
   * The columns to list, in the order to list them, for a list that takes several and keeps its
   * rows where they are while it is open. Without it the ticked columns come first.
   */
  readonly rows?: readonly string[];
  /** Returns the control a ticked column has at the end of its row, or `null`. */
  readonly renderExtra: (name: string) => React.ReactNode;
  readonly onPick: (name: string) => void;
}

/**
 * Lists the columns of `frame` that match what was typed, each with its exact dtype. In a list that
 * takes several, the ticked columns come first, in the order the document holds them, and the rest
 * follow in the order of the rows.
 */
export function columnOffers(schema: Schema, typed: string, offering: ColumnOffering): Offer[] {
  const { reasonFor, chosen, renderExtra, onPick } = offering;
  const pick = (name: string): (() => void) => {
    return () => {
      onPick(name);
    };
  };
  const rowOf = (name: string, ticked: boolean | null): Offer => {
    const column = findColumn(schema, name);
    // A ticked column that is no longer in the rows is still listed, so that it can be unticked.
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
    return schema.filter((column) => wanted(column.name)).map((column) => rowOf(column.name, null));
  }
  const held = new Set(chosen);
  if (offering.rows !== undefined) {
    return offering.rows.map((name) => rowOf(name, held.has(name)));
  }
  const { ticked, others } = columnsInOrder(
    schema.map((column) => column.name),
    chosen,
    wanted,
  );
  return [...ticked.map((name) => rowOf(name, true)), ...others.map((name) => rowOf(name, false))];
}

/** Offers every column, one to pick, with nothing ruled out. */
export function anyColumn(onPick: (name: string) => void): ColumnOffering {
  return { reasonFor: () => null, chosen: null, renderExtra: () => null, onPick };
}
