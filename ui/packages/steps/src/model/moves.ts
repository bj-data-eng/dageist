/**
 * @file Where a method of an expression can be moved to by its own list: one
 * index earlier, before the method there, or one index later, after the method
 * there. The list offers only what applies.
 */

/** One move a method's list offers. */
export interface MoveOffer {
  /** What the list says it does. */
  readonly label: string;
  /** The index the method stands at after the move, among the methods of its expression. */
  readonly to: number;
}

/**
 * Returns the moves of the method at `at` among the methods named `names`, earlier first. A
 * method that stands alone, or at an end, has no move past that end.
 */
export function movesOf(names: readonly string[], at: number): readonly MoveOffer[] {
  const offers: MoveOffer[] = [];
  const earlier = names[at - 1];
  const later = names[at + 1];
  if (at > 0 && earlier !== undefined) offers.push({ label: `Move before ${earlier}`, to: at - 1 });
  if (later !== undefined) offers.push({ label: `Move after ${later}`, to: at + 1 });
  return offers;
}
