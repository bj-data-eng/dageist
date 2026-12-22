/**
 * @file Test support: builds the expressions of a step document by hand, so that a test can ask
 * the model what the editor does with each kind of root of an expression. It is not part
 * of the package's front door.
 */

import type { ArgumentView, CallView, RootView } from '@dageist/host';

import type { ExpressionView } from '../src/model/doc';

/** An expression with the root `root`, followed by the methods `methods`. */
export function expressionFrom(root: RootView, methods: readonly CallView[] = []): ExpressionView {
  return { kind: 'expression', root, methods };
}

/** A call of `entry` with no arguments. */
export function bare(entry: string): CallView {
  return { entry, arguments: [] };
}

/** A call of `polars.col` that reads `names`. */
export function col(...names: string[]): CallView {
  return {
    entry: 'polars.col',
    arguments: [{ parameter: 'name', value: { kind: 'columns', names } }],
  };
}

/** A call of `polars.lit` that holds `value`. */
export function lit(value: ArgumentView): CallView {
  return { entry: 'polars.lit', arguments: [{ parameter: 'value', value }] };
}

/** The root of an expression, where it is a call. */
export function calls(call: CallView): RootView {
  return { kind: 'call', call };
}

/** The root of an expression, where it is the connected input called `name`. */
export function input(name: string): RootView {
  return { kind: 'input', name };
}

/** The root of an expression, where no value was picked for it. */
export const HOLE_ROOT: RootView = { kind: 'hole' };
