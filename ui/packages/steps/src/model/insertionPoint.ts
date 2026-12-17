/**
 * @file The insertion point of an entry, as the engine's tables name it. The
 * catalogue gives each expression parameter its position, and the engine's
 * report gives the insertion point of every method of an expression it walked.
 * A request names an insertion point by the positions that hold the expression,
 * outermost first, and what it has so far; the engine works out the context
 * from them, so the editor never decides which context a slot is in.
 */

import type {
  AfterView,
  ContextView,
  InsertionPointView,
  InsertionPointRequest,
  PositionView,
} from '@dageist/host';

/** What an expression that has no value yet has: a call would begin it. */
export const AT_ROOT: AfterView = { kind: 'root' };

/** No position: where nothing is known of the way down from a step. */
export const NO_POSITIONS: readonly PositionView[] = [];

/** Returns `positions` followed by `position`, which a parameter inside the expression holds. */
export function within(
  positions: readonly PositionView[],
  position: PositionView | null,
): readonly PositionView[] {
  return position === null ? positions : [...positions, position];
}

/** Returns the positions that hold an expression in `context`: its outer position, and the nested one if it has one. */
export function positionsOf(context: ContextView): readonly PositionView[] {
  const outer: PositionView = { kind: 'outer', name: context.outer };
  return context.nested === null ? [outer] : [outer, { kind: 'nested', name: context.nested }];
}

/** Returns the request for the insertion point the engine reported. */
export function insertionPointRequest(insertionPoint: InsertionPointView): InsertionPointRequest {
  return { positions: positionsOf(insertionPoint.context), after: insertionPoint.after };
}

/** Returns the request for where a call would begin an expression held at `positions`. */
export function rootRequest(positions: readonly PositionView[]): InsertionPointRequest {
  return { positions, after: AT_ROOT };
}
