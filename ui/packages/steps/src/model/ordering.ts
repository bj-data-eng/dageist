/**
 * @file Putting the fields of a list, or the entries of pairs, in another order by dragging. What
 * the components draw of a drag says where a thing was picked up and where it was put down; what
 * is decided here is whether that is a move, which edit makes it, and, for a list of fields
 * narrowed by what was typed, which of the fields the document holds the drop means.
 */

import type { Path } from './doc';
import { itemSegment, keySegment, under } from './doc';

/** What is put in another order: the items of a list, or the entries of pairs. */
export type Orderable = 'items' | 'entries';

/** The edit that puts one thing at another position, which the editor sends to the engine. */
export type Reordering =
  | { readonly kind: 'moveItem'; readonly item: Path; readonly to: number }
  | { readonly kind: 'moveEntry'; readonly entry: Path; readonly to: number };

/**
 * Returns where a thing picked up at `from` lands when it is put down at `to`, among the `shown`
 * things that stand in view, or `null` when nothing moves: it was put back where it was, or on
 * something that is not shown, such as a field folded away behind a count.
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
    : { kind: 'moveEntry', entry: under(list, keySegment(from)), to };
}

/**
 * Returns the fields of a list that picks fields in the order the list shows them: the fields held
 * come first, in the order the document holds them, each once, and then the other fields as they
 * come. A field held that is not among `fields` is still listed, so that it can be taken away.
 * Only the fields `wanted` says are listed, which is what narrows the list to what was typed.
 */
export function fieldsInOrder(
  fields: readonly string[],
  held: readonly string[],
  wanted: (name: string) => boolean,
): { readonly ticked: readonly string[]; readonly others: readonly string[] } {
  const ticked = [...new Set(held)].filter(wanted);
  const taken = new Set(held);
  return { ticked, others: fields.filter((name) => !taken.has(name) && wanted(name)) };
}

/**
 * Returns the move in the document that dropping a ticked row stands for. `shown` is the ticked
 * rows as the list shows them, which is fewer than the fields `held` when what was typed narrows
 * the list, and `from` and `to` are places among them. The field of the row picked up goes to
 * where the field of the row it was put down on stands in the document, or `null` when nothing
 * moves.
 */
export function tickedMove(
  held: readonly string[],
  shown: readonly string[],
  from: number,
  to: number,
): { readonly from: number; readonly to: number } | null {
  const target = landing(from, to, shown.length);
  if (target === null) return null;
  const picked = shown[from];
  const onto = shown[target];
  if (picked === undefined || onto === undefined) return null;
  const start = held.indexOf(picked);
  const end = held.indexOf(onto);
  if (start < 0 || end < 0 || start === end) return null;
  return { from: start, to: end };
}
