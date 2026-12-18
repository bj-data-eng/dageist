/**
 * @file Putting the columns of a list, or the entries of pairs, in another order by dragging. What
 * the components draw of a drag says where a thing was picked up and where it was put down; what
 * is decided here is whether that is a move, which edit makes it, and, for a list of columns
 * narrowed by what was typed, which of the columns the document holds the drop means.
 */

import type { Path } from './doc';
import { itemSegment, keySegment, under } from './doc';

/** What is put in another order: the items of a list, or the entries of pairs. */
export type Orderable = 'items' | 'entries';

/** The edit that puts one thing at another position, which the editor sends to the engine. */
export type Reordering =
  | { readonly kind: 'moveItem'; readonly item: Path; readonly to: number }
  | { readonly kind: 'movePair'; readonly entry: Path; readonly to: number };

/**
 * Returns where a thing picked up at `from` lands when it is put down at `to`, among the `shown`
 * things that stand in view, or `null` when nothing moves: it was put back where it was, or on
 * something that is not shown, such as a column folded away behind a count.
 */
export function landing(from: number, to: number, shown: number): number | null {
  if (from === to) return null;
  if (from < 0 || to < 0 || from >= shown || to >= shown) return null;
  return to;
}

/**
 * Returns the edit that moves the `from`th thing of what `list` is the way to, to the position
 * `to`: an item of a list is moved by the way to the item, and an entry of pairs by the way to its
 * key.
 */
export function reorderingOf(kind: Orderable, list: Path, from: number, to: number): Reordering {
  return kind === 'items'
    ? { kind: 'moveItem', item: under(list, itemSegment(from)), to }
    : { kind: 'movePair', entry: under(list, keySegment(from)), to };
}

/**
 * Returns the columns of a list that picks columns in the order the list shows them: the columns
 * held come first, in the order the document holds them, each once, and then the other columns as
 * they come. A column held that is not among `columns` is still listed, so that it can be taken
 * away. Only the columns `wanted` says are listed, which is what narrows the list to what was
 * typed.
 */
export function columnsInOrder(
  columns: readonly string[],
  held: readonly string[],
  wanted: (name: string) => boolean,
): { readonly ticked: readonly string[]; readonly others: readonly string[] } {
  const ticked = [...new Set(held)].filter(wanted);
  const taken = new Set(held);
  return { ticked, others: columns.filter((name) => !taken.has(name) && wanted(name)) };
}

/**
 * How the rows of a list that picks columns stand while it is open. It is worked out when the list
 * opens and kept, so that ticking or unticking a row never moves any row: `order` is every row,
 * and the first `block` of them are the columns held at that time, in the order the document
 * held them, which can be dragged.
 */
export interface Layout {
  readonly order: readonly string[];
  readonly block: number;
}

/** Returns the layout of the list of `columns` when it opens, with the columns `held` ticked. */
export function openingLayout(columns: readonly string[], held: readonly string[]): Layout {
  const { ticked, others } = columnsInOrder(columns, held, () => true);
  return { order: [...ticked, ...others], block: ticked.length };
}

/**
 * Returns the rows of the list in the order they are shown: those of `layout` that `wanted` says
 * are listed, then any column held that the layout does not know. A row of a column that is
 * neither among the rows nor held is not shown.
 */
export function shownRows(
  layout: Layout,
  columns: readonly string[],
  held: readonly string[],
  wanted: (name: string) => boolean,
): readonly string[] {
  const known = new Set(layout.order);
  const exists = new Set([...columns, ...held]);
  const kept = layout.order.filter((name) => exists.has(name) && wanted(name));
  return [...kept, ...[...new Set(held)].filter((name) => !known.has(name) && wanted(name))];
}

/** Returns the rows that can be dragged: those of the block that are still ticked. */
export function draggableRows(layout: Layout, held: readonly string[]): ReadonlySet<string> {
  const ticked = new Set(held);
  return new Set(layout.order.slice(0, layout.block).filter((name) => ticked.has(name)));
}

/** What dropping a row in the block does: the move in the document and the layout it leaves. */
export interface Dragged {
  readonly move: { readonly from: number; readonly to: number };
  readonly layout: Layout;
}

/**
 * Returns what dropping the row at `from` on the row at `to` does, where `shown` is the rows as
 * they are shown. Both must be rows that can be dragged. The column of the first goes to where the
 * column of the second stands in the document, and to where the second stands in the layout, which
 * moves at once. Nothing moves when either is not a draggable row.
 */
export function dragInBlock(
  layout: Layout,
  held: readonly string[],
  shown: readonly string[],
  from: number,
  to: number,
): Dragged | null {
  const target = landing(from, to, shown.length);
  if (target === null) return null;
  const picked = shown[from];
  const onto = shown[target];
  if (picked === undefined || onto === undefined) return null;
  const draggable = draggableRows(layout, held);
  if (!draggable.has(picked) || !draggable.has(onto)) return null;
  const start = held.indexOf(picked);
  const end = held.indexOf(onto);
  if (start < 0 || end < 0 || start === end) return null;
  const order = layout.order.filter((name) => name !== picked);
  order.splice(
    order.indexOf(onto) + (layout.order.indexOf(picked) < layout.order.indexOf(onto) ? 1 : 0),
    0,
    picked,
  );
  return { move: { from: start, to: end }, layout: { ...layout, order } };
}
