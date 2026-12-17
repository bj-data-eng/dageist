/**
 * @file The one list of what the step editor does not yet express of what the engine allows. Each
 * declared gap names what it covers, an entry, a position, what an expression begins with, a
 * parameter, a step, a parameter of a step, an expression the walk gives no context, a kind of
 * literal, or something a document or a report holds that the editor does not show, and says why.
 * Three tests find the gaps, each of the kinds that `FOUND_BY` names for it, and fail on a gap that
 * is found and not declared, and on a gap that is declared and not found. The grid test runs the
 * model's functions for every position the engine was asked about; the census test holds every
 * variant the host lists against what the editor can draw; and the corpus test rebuilds every part
 * of every document the engine made, and finds the steps, the parameters of steps and the
 * expressions without a context that the grid does not reach. The corpus test accepts any gap
 * declared of a kind another test finds, for a part it cannot build: it only names the part. A
 * change of the engine or of the catalogue that adds something the editor cannot draw, or a change
 * of the editor that draws it, changes this list.
 *
 * A list shows an entry that is declared here as disabled, with the reason, where it lists the
 * entry at all.
 */

import type { EntryView } from '@dageist/host';

/** The kinds of what an expression begins with, for a gap in what can follow it. */
export type RootKind =
  /** A column of the rows. */
  | 'column'
  /** A connected single value. */
  | 'connectedValue'
  /** A connected list. */
  | 'connectedList'
  /** An integer literal. */
  | 'literalInteger'
  /** A float literal. */
  | 'literalFloat'
  /** A string literal. */
  | 'literalString'
  /** A Boolean literal, which a document may hold. */
  | 'literalBoolean'
  /** A list literal of integers, floats, strings and Booleans, which a document may hold. */
  | 'literalList'
  /** A function an expression begins with. */
  | 'function';

/** What a declared gap covers. */
export type Cover =
  /** An entry the engine allows that the editor cannot pick or make. */
  | { readonly kind: 'entry'; readonly entry: string }
  /**
   * A position that no word of the editor stands at: where the outer position or the nested one is
   * not drawn.
   */
  | { readonly kind: 'context'; readonly outer: string; readonly nested: string | null }
  /**
   * What an expression begins with, after which the editor cannot add a method that the engine
   * allows.
   */
  | { readonly kind: 'root'; readonly root: RootKind }
  /** A parameter of an entry that its drawing does not set. */
  | { readonly kind: 'parameter'; readonly entry: string; readonly parameter: string }
  /** A kind of parameter that has no drawing, by the shape and kind that make it up. */
  | { readonly kind: 'parameterKind'; readonly of: string }
  /** An expression of a document that the engine's walk walks and gives no context, so no list can be asked what may stand at it. */
  | { readonly kind: 'noContext'; readonly entry: string; readonly parameter: string }
  /** A step of the catalogue that no list adds, though a document may hold it. */
  | { readonly kind: 'step'; readonly entry: string }
  /** A parameter of a step that the editor draws neither in the step's head nor as an option. */
  | { readonly kind: 'stepParameter'; readonly entry: string; readonly parameter: string }
  /**
   * A kind of numeric, string or Boolean literal a document holds, which the editor has no way to
   * type.
   */
  | { readonly kind: 'literal'; readonly literal: string }
  /** What a document or a report holds that the editor does not show, by what it is. */
  | { readonly kind: 'shown'; readonly what: string };

/**
 * What finds the gaps of each kind of cover: the grid test, the census test, or
 * the corpus test.
 */
export const FOUND_BY = {
  entry: 'grid',
  context: 'grid',
  root: 'grid',
  parameter: 'grid',
  parameterKind: 'grid',
  noContext: 'corpus',
  step: 'corpus',
  stepParameter: 'corpus',
  literal: 'census',
  shown: 'census',
} as const satisfies Readonly<Record<Cover['kind'], 'grid' | 'census' | 'corpus'>>;

/** One declared gap: what it covers and why. */
export interface Gap {
  readonly cover: Cover;
  readonly reason: string;
}

/** Returns what tells one cover from another, so that a gap found can be matched with one declared. */
export function coverKey(cover: Cover): string {
  switch (cover.kind) {
    case 'entry':
      return `entry ${cover.entry}`;
    case 'context':
      return `context ${cover.outer} ${cover.nested ?? 'alone'}`;
    case 'root':
      return `root ${cover.root}`;
    case 'parameter':
      return `parameter ${cover.entry} ${cover.parameter}`;
    case 'parameterKind':
      return `parameterKind ${cover.of}`;
    case 'noContext':
      return `noContext ${cover.entry} ${cover.parameter}`;
    case 'step':
      return `step ${cover.entry}`;
    case 'stepParameter':
      return `stepParameter ${cover.entry} ${cover.parameter}`;
    case 'literal':
      return `literal ${cover.literal}`;
    case 'shown':
      return `shown ${cover.what}`;
    default:
      return cover satisfies never;
  }
}

/** Why the dtypes of an expression that gives several columns are not shown. */
const SEVERAL_NOT_SHOWN =
  'the editor shows the dtype after an expression only where it gives one column; the dtypes of an expression that gives several columns are not shown';

/** Why the name of a field of a struct is offered only where the walk reports the fields. */
const FIELDS_LOST =
  'the editor offers the fields of a Struct only where the engine reports them; after a `when` of Struct values or in the `values` of a pivot none is offered, and the engine refuses a name that is not a field';

/** Declares the parameter `parameter` of `entry`, which its drawing does not set, for `reason`. */
function parameterGap(entry: string, parameter: string, reason: string): Gap {
  return { cover: { kind: 'parameter', entry, parameter }, reason };
}

/** Every gap the editor has, declared. */
export const GAPS: readonly Gap[] = [
  // The names of a struct's fields, which are offered where the walk reports them.
  parameterGap('Expr.struct.drop', 'names', FIELDS_LOST),
  parameterGap('Expr.struct.field', 'name', FIELDS_LOST),
  // The parameters of a step that its head does not draw and its options do not offer.
  {
    cover: { kind: 'stepParameter', entry: 'LazyFrame.sort', parameter: 'more_by' },
    reason: 'the columns to sort by are one list in `by`, so `more_by` is not offered by design',
  },
  {
    cover: { kind: 'stepParameter', entry: 'LazyFrame.join', parameter: 'on' },
    reason:
      'the join keys of each table are given in `left_on` and `right_on`, so `on`, the keys both tables share, is not offered by design',
  },
  // An expression the walk gives no context.
  {
    cover: { kind: 'noContext', entry: 'LazyFrame.filter', parameter: 'constraints' },
    reason:
      'the engine reports no context for the value of a keyword constraint of `filter`, so the editor cannot ask which expressions are valid in it',
  },
  {
    cover: { kind: 'noContext', entry: 'LazyFrame.remove', parameter: 'constraints' },
    reason:
      'the engine reports no context for the value of a keyword constraint of `remove`, so the editor cannot ask which expressions are valid in it',
  },
  // The parameters of the entries the editor draws as a word of their own, which it does not set.
  parameterGap(
    'polars.col',
    'more_names',
    'a column is picked by its name; `more_names` is not drawn',
  ),
  parameterGap(
    'polars.lit',
    'dtype',
    'a literal is typed without an explicit dtype; `dtype` is not drawn',
  ),
  parameterGap('polars.lit', 'allow_object', 'a literal is typed; `allow_object` is not drawn'),
  parameterGap(
    'polars.when',
    'constraints',
    'the condition of `when` is its predicates; keyword constraints are not drawn',
  ),
  parameterGap(
    'Then.when',
    'constraints',
    'the condition of a further `when` is its predicates; keyword constraints are not drawn',
  ),
  parameterGap(
    'ChainedThen.when',
    'constraints',
    'the condition of a further `when` is its predicates; keyword constraints are not drawn',
  ),
  { cover: { kind: 'shown', what: 'resolution several' }, reason: SEVERAL_NOT_SHOWN },
];

/**
 * Returns why the editor cannot pick or make `entry` where the engine allows it, or `null` when a
 * list may offer it. A list that has a row for such an entry shows it disabled with this reason.
 */
export function editorLimit(entry: EntryView): string | null {
  return (
    GAPS.find((gap) => gap.cover.kind === 'entry' && gap.cover.entry === entry.id)?.reason ?? null
  );
}
