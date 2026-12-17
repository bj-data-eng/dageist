/**
 * @file Where an expression stands, as the engine's tables name it. The
 * catalogue gives each expression parameter its position, and the engine's
 * report gives where every method of an expression it walked stands. A request
 * names where an expression stands by the positions that hold the expression,
 * outermost first, and what it has so far; the engine works out the context
 * from them, so the editor never decides which context a slot stands in.
 */

import type {
  AfterView,
  ContextView,
  InsertionPointView,
  InsertionPointRequest,
  PositionView,
} from '@dageist/host';

/** What an expression that has no value yet has: a call would begin it. */
export const START: AfterView = { kind: 'start' };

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

/** Returns the request for where the engine reported a call stands. */
export function insertionPointRequest(place: InsertionPointView): InsertionPointRequest {
  return { positions: positionsOf(place.context), after: place.after };
}

/** Returns the request for where a call would begin an expression held at `positions`. */
export function startRequest(positions: readonly PositionView[]): InsertionPointRequest {
  return { positions, after: START };
}
