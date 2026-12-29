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
  ContextPositionView,
} from '@dageist/host';

/** What an expression that has no value yet has: a call would be its root. */
export const AT_ROOT: AfterView = { kind: 'root' };

/** No position: where nothing is known of the way down from a step. */
export const NO_CONTEXT_POSITIONS: readonly ContextPositionView[] = [];

/** Returns `contextPositions` followed by `contextPosition`, which a parameter inside the expression holds. */
export function within(
  contextPositions: readonly ContextPositionView[],
  contextPosition: ContextPositionView | null,
): readonly ContextPositionView[] {
  return contextPosition === null ? contextPositions : [...contextPositions, contextPosition];
}

/** Returns the positions that hold an expression in `context`: its outer position, and the nested one if it has one. */
export function positionsOf(context: ContextView): readonly ContextPositionView[] {
  const outer: ContextPositionView = { kind: 'outer', name: context.outer };
  return context.nested === null ? [outer] : [outer, { kind: 'nested', name: context.nested }];
}

/** Returns the request for the insertion point the engine reported. */
export function insertionPointRequest(insertionPoint: InsertionPointView): InsertionPointRequest {
  return {
    contextPositions: positionsOf(insertionPoint.context),
    after: insertionPoint.after,
    scalarAtSchemaResolution: insertionPoint.scalarAtSchemaResolution,
  };
}

/** Returns the request for where a call would be a root at `contextPositions`. */
export function rootRequest(
  contextPositions: readonly ContextPositionView[],
): InsertionPointRequest {
  return { contextPositions, after: AT_ROOT, scalarAtSchemaResolution: false };
}
