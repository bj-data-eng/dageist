/**
 * @file The document the host holds, as the editor reads it: the locations in it, and what an
 * expression of it is as far as the editor draws it. The editor never writes a document. It draws
 * the document it is sent and says what the person did as an edit, which the host's engine makes;
 * what is here only finds things in what was sent and names where they are.
 */

import type {
  ArgumentView,
  CallView,
  DocumentStepView,
  EditLocation,
  SegmentView,
  RootView,
} from '@dageist/host';

import { shownOf } from './values';

/** The way from a step to a thing inside it, outermost first. */
export type Path = readonly SegmentView[];

/** The way to the call of a step itself. */
export const NO_PATH: Path = [];

/** The segment that is the argument for the parameter `name`. */
export function parameterSegment(name: string): SegmentView {
  return { kind: 'parameter', name };
}

/** The segment that is the item at `index` of a list. */
export function itemSegment(index: number): SegmentView {
  return { kind: 'item', index };
}

/** The segment that is the key of the entry at `index` of pairs. */
export function keySegment(index: number): SegmentView {
  return { kind: 'key', index };
}

/** The segment that is the value of the entry at `index` of pairs. */
export function valueSegment(index: number): SegmentView {
  return { kind: 'value', index };
}

/** The segment that is the root of an expression. */
export const ROOT_SEGMENT: SegmentView = { kind: 'root' };

/** The segment that is the method at `index` of an expression. */
export function methodSegment(index: number): SegmentView {
  return { kind: 'method', index };
}

/** Returns `path` followed by `segments`. */
export function under(path: Path, ...segments: readonly SegmentView[]): Path {
  return [...path, ...segments];
}

/** Returns one word for a segment, so that a way can be a key. */
function word(segment: SegmentView): string {
  switch (segment.kind) {
    case 'parameter':
      return `parameter:${segment.name}`;
    case 'item':
    case 'key':
    case 'value':
    case 'method':
      return `${segment.kind}:${String(segment.index)}`;
    case 'root':
      return 'root';
    case 'start':
      return 'start';
    case 'writer':
      return 'writer';
    default:
      return segment satisfies never;
  }
}

/** Returns what tells a way apart from the others in a step. */
export function pathKey(path: Path): string {
  return path.map(word).join('/');
}

/** Returns whether `path` is `prefix` or goes further down from it. */
export function isWithin(path: Path, prefix: Path): boolean {
  return (
    prefix.length <= path.length &&
    prefix.every((segment, at) => word(segment) === word(path[at] ?? ROOT_SEGMENT))
  );
}

/** The step the editor is drawing: its location in the document and its name. */
export interface StepAt {
  readonly index: number;
  readonly id: string;
}

/** Returns the location of `path` in the step `step`, as an edit names it. */
export function locationOf(step: StepAt, path: Path): EditLocation {
  return { stepIndex: step.index, stepId: step.id, path };
}

/** Returns the argument given for `parameter` of `call`, or `undefined` when it is not given. */
export function namedArgumentOf(call: CallView, parameter: string): ArgumentView | undefined {
  return call.arguments.find((named) => named.parameter === parameter)?.value;
}

/** Returns the step of `steps` called `id`, with its index in the list. */
export function stepNamed(
  steps: readonly DocumentStepView[],
  id: string,
): { readonly step: DocumentStepView; readonly index: number } | null {
  const index = steps.findIndex((step) => step.id === id);
  const step = steps[index];
  return step === undefined ? null : { step, index };
}

/** What a way through a step reaches on its way: a call, or an argument. */
type Reached =
  | { readonly kind: 'call'; readonly call: CallView }
  | { readonly kind: 'argument'; readonly argument: ArgumentView };

/** Returns what `segment` reaches from `from`, or `null` where there is nothing of that kind. */
function reach(from: Reached, segment: SegmentView): Reached | null {
  if (from.kind === 'call') {
    if (segment.kind !== 'parameter') return null;
    const argument = namedArgumentOf(from.call, segment.name);
    return argument === undefined ? null : { kind: 'argument', argument };
  }
  const { argument } = from;
  switch (segment.kind) {
    case 'item': {
      const item = argument.kind === 'list' ? argument.items[segment.index] : undefined;
      return item === undefined ? null : { kind: 'argument', argument: item };
    }
    case 'key':
    case 'value': {
      const entry = argument.kind === 'pairs' ? argument.pairs[segment.index] : undefined;
      if (entry === undefined) return null;
      return { kind: 'argument', argument: segment.kind === 'key' ? entry.key : entry.value };
    }
    case 'root': {
      const call = argument.kind === 'expression' ? rootCall(argument.root) : null;
      return call === null ? null : { kind: 'call', call };
    }
    case 'method': {
      const method = argument.kind === 'expression' ? argument.methods[segment.index] : undefined;
      return method === undefined ? null : { kind: 'call', call: method };
    }
    case 'parameter':
    case 'start':
    case 'writer':
      return null;
    default:
      return segment satisfies never;
  }
}

/**
 * Returns the call that the way `path` from the call `from` reaches, or `null` where the document
 * has nothing there or what is there is not a call. The empty way is `from` itself.
 */
export function callAt(from: CallView, path: Path): CallView | null {
  let reached: Reached | null = { kind: 'call', call: from };
  for (const segment of path) {
    if (reached === null) return null;
    reached = reach(reached, segment);
  }
  return reached?.kind === 'call' ? reached.call : null;
}

/** The calls of a step: the call it makes, and the calls on a group by that follow it. */
export type StepCalls = Pick<DocumentStepView, 'call' | 'methods'>;

/**
 * Returns the call that the way `path` from the step `step` reaches: where the way begins with a
 * method's segment, the call of a group by that follows the step's own, and otherwise one inside
 * the step's own call. `null` where the document has nothing there or what is there is not a call.
 */
export function callInStep(step: StepCalls, path: Path): CallView | null {
  const [first, ...rest] = path;
  if (first?.kind !== 'method') return callAt(step.call, path);
  const method = step.methods[first.index];
  return method === undefined ? null : callAt(method, rest);
}

/** An expression, as the document holds it. */
export type ExpressionView = Extract<ArgumentView, { readonly kind: 'expression' }>;

/** Returns `argument` as an expression, or `null` when it is any other kind of argument. */
export function expressionOf(argument: ArgumentView | undefined): ExpressionView | null {
  return argument?.kind === 'expression' ? argument : null;
}

/**
 * What an expression is, as far as the editor draws it as a word and not as the expression written
 * out.
 */
export type Shape =
  /** No value is picked: the root is a hole and no method follows. */
  | { readonly kind: 'unset' }
  /** A column alone. */
  | { readonly kind: 'column'; readonly name: string }
  /** A numeric, string, Boolean or list literal, alone, with the words the engine shows it as. */
  | { readonly kind: 'literal'; readonly shown: string; readonly isString: boolean }
  /** A connected input alone. */
  | { readonly kind: 'input'; readonly name: string }
  /** Anything else, which is drawn as the expression written out. */
  | { readonly kind: 'expression' };

/** The identifier of the function that reads a column. */
export const COLUMN_ID = 'polars.col';

/** The identifier of the function that holds a literal. */
export const LITERAL_ID = 'polars.lit';

/** Returns the one name a call of `polars.col` reads, or `null` when it is not one. */
export function columnNameOf(call: CallView): string | null {
  if (call.entry !== COLUMN_ID) return null;
  const [only, ...rest] = call.arguments;
  if (rest.length > 0 || only?.parameter !== 'name' || only.value.kind !== 'columns') return null;
  const [name, ...more] = only.value.names;
  return name !== undefined && more.length === 0 ? name : null;
}

/** A numeric, string, Boolean or list literal, as the words the editor shows it by. */
export type LiteralShape = Extract<Shape, { readonly kind: 'literal' }>;

/**
 * Returns the numeric, string, Boolean or list literal a call of `polars.lit` holds alone, as it is
 * shown, or `null` where the call is another, holds no value the editor shows a word for, such as
 * a Boolean that is unset, or holds a list of more than integers, floats, strings and Booleans.
 */
export function literalShapeOf(call: CallView): LiteralShape | null {
  if (call.entry !== LITERAL_ID || call.arguments.length !== 1) return null;
  const value = call.arguments[0]?.value;
  const shown = shownOf(value);
  if (value === undefined || shown === null) return null;
  switch (value.kind) {
    case 'integer':
    case 'float':
    case 'string':
    case 'boolean':
    case 'list':
      return { kind: 'literal', ...shown };
    default:
      return null;
  }
}

/**
 * Returns the list of numeric values an argument is where a parameter that takes an expression
 * holds the list itself, as the indices of a gather and the edges of a histogram do, in the words
 * it is shown by, or `null` where the argument is no list the editor shows a word for.
 */
export function listedOf(argument: ArgumentView | undefined): LiteralShape | null {
  if (argument?.kind !== 'list') return null;
  const shown = shownOf(argument);
  return shown === null ? null : { kind: 'literal', ...shown };
}

/** Returns what an expression is, in the editor's terms. */
export function shapeOf(expression: ExpressionView): Shape {
  if (expression.methods.length > 0) return { kind: 'expression' };
  const { root } = expression;
  switch (root.kind) {
    case 'hole':
      return { kind: 'unset' };
    case 'input':
      return { kind: 'input', name: root.name };
    case 'call': {
      const name = columnNameOf(root.call);
      if (name !== null) return { kind: 'column', name };
      return literalShapeOf(root.call) ?? { kind: 'expression' };
    }
    default:
      return root satisfies never;
  }
}

/**
 * Returns what the argument of a method is, which is drawn as one word: what its expression is, or
 * the list of numeric values it holds itself; `null` where it is not given or is another kind.
 */
export function argumentShapeOf(argument: ArgumentView | undefined): Shape | null {
  const expression = expressionOf(argument);
  return expression === null ? listedOf(argument) : shapeOf(expression);
}

/** Returns the call that is the root of an expression, or `null` for a root that is no call. */
export function rootCall(root: RootView): CallView | null {
  return root.kind === 'call' ? root.call : null;
}

/** The method of a condition that gives the value of the first case. */
export const THEN = 'When.then';

/** The method that gives the value of a case after the first. */
export const FURTHER_THEN = 'ChainedWhen.then';

/** The methods that begin a case after the first, by what comes before them. */
export const FURTHER_WHENS: ReadonlySet<string> = new Set(['Then.when', 'ChainedThen.when']);

/** The methods that end a condition with the value of every case that did not hold. */
export const OTHERWISES: ReadonlySet<string> = new Set(['Then.otherwise', 'ChainedThen.otherwise']);

/** One case of a condition: the calls that hold its predicates and its value, and where they are. */
export interface WhenCase {
  /**
   * The index among the methods of the one that holds the test, or `null` for the first case, whose
   * test the `when` call holds.
   */
  readonly whenIndex: number | null;
  /** The call that holds the predicates: the `when` call for the first case. */
  readonly whenCall: CallView;
  /** The index among the methods of the one that holds the value. */
  readonly value: number;
  /** The call that holds the value. */
  readonly thenCall: CallView;
}

/** An expression whose root is `when`, drawn as its cases and its `otherwise`. */
export interface WhenLayout {
  /** The cases in order, the first by the `when` call itself. */
  readonly cases: readonly WhenCase[];
  /** The index among the methods of the `otherwise`. */
  readonly otherwise: number;
  /** The call of the `otherwise`. */
  readonly otherwiseCall: CallView;
  /** How many methods come before the other methods: the cases' and the `otherwise`. */
  readonly before: number;
}

/**
 * Returns the layout of an expression whose root is `when`, with its `then`, any further
 * cases, an `otherwise`, and perhaps methods; `null` for any other expression, or one that lacks
 * its `otherwise`, which is drawn as the methods it is made of.
 */
export function whenOf(expression: ExpressionView): WhenLayout | null {
  const call = rootCall(expression.root);
  if (call?.entry !== 'polars.when') return null;
  const { methods } = expression;
  const [firstThen] = methods;
  if (firstThen?.entry !== THEN) return null;
  const cases: WhenCase[] = [{ whenIndex: null, whenCall: call, value: 0, thenCall: firstThen }];
  let at = 1;
  let next = methods[at];
  while (next !== undefined && FURTHER_WHENS.has(next.entry)) {
    const thenCall = methods[at + 1];
    if (thenCall?.entry !== FURTHER_THEN) return null;
    cases.push({ whenIndex: at, whenCall: next, value: at + 1, thenCall });
    at += 2;
    next = methods[at];
  }
  if (next === undefined || !OTHERWISES.has(next.entry)) return null;
  return {
    cases,
    otherwise: at,
    otherwiseCall: next,
    before: at + 1,
  };
}

/** Returns whether `call` is the root call `polars.element`. */
export function isElement(call: CallView): boolean {
  return call.entry === 'polars.element';
}

/** What a comparison of a test is made of. */
export interface ComparisonLine {
  /** The column it reads, or `null` where it is still to be picked. */
  readonly column: string | null;
  /** The call that compares: its entry is one of the comparisons the catalogue lists. */
  readonly comparison: CallView;
  /** What it is compared with, or `undefined` where nothing is given. */
  readonly other: ArgumentView | undefined;
}

/**
 * Returns the test an expression is, when it is a column and one comparison of the entries
 * `comparisons`, as a filter's lines are; `null` for any other expression.
 */
export function comparisonLineOf(
  expression: ExpressionView,
  comparisons: ReadonlySet<string>,
): ComparisonLine | null {
  const [comparison, ...rest] = expression.methods;
  if (comparison === undefined || rest.length > 0 || !comparisons.has(comparison.entry)) {
    return null;
  }
  if (comparison.arguments.some((named) => named.parameter !== 'other')) return null;
  const { root } = expression;
  if (root.kind === 'input') return null;
  const column = root.kind === 'hole' ? null : columnNameOf(root.call);
  if (root.kind === 'call' && column === null) return null;
  return { column, comparison, other: namedArgumentOf(comparison, 'other') };
}
