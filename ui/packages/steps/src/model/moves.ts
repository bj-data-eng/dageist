/**
 * @file Where a method of an expression can be moved to. Its own list moves it one
 * index earlier, before the method there, or one index later, after the method
 * there, and offers only what applies. A drag moves it to any index among the methods
 * it is dragged among.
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

/** The move a drag makes, by indices among all the methods of the expression. */
export interface MethodDrop {
  /** The index of the method that was dragged. */
  readonly from: number;
  /** The index the method stands at after the move. */
  readonly to: number;
}

/**
 * Returns the move of a method that was picked up at `from` and put down at `to`, or `null` where it
 * was put back. Both are counted among the methods that can be dragged, which follow the first
 * `before` methods of the expression: those of the cases and the `otherwise` of a `when`, or none.
 */
export function dropOf(before: number, from: number, to: number): MethodDrop | null {
  return from === to ? null : { from: before + from, to: before + to };
}
