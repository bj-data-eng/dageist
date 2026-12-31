/**
 * @file The one list of what the step editor does not yet express of what the engine allows. Each
 * declared gap names what it covers, an entry, a position, the root of an expression, a
 * parameter, a step, a parameter of a step, the columns of a second table of a step, an expression
 * the walk gives no context, the start or the writer of a query, a kind of literal, something a
 * document or a report holds that the editor does not show, or an action on a part, and says why.
 * The gaps of the actions are those that the table in `parts.ts` states. Three tests find the
 * others, each of the kinds that
 * `FOUND_BY` names for it, and fail on a gap that is found and not declared, and on a gap that is
 * declared and not found. The grid test runs the
 * model's functions for every position the engine was asked about; the census test holds every
 * variant the host lists against what the editor can draw; and the corpus test rebuilds every part
 * of every document the engine made, and finds the steps, the parameters of steps, the columns of a
 * second table, the expressions without a context that the grid does not reach and the starts of
 * the queries. The corpus test
 * accepts any gap declared of a kind another test finds, for a part it cannot build: it only names
 * the part. A change of the engine or of the catalogue that adds something the editor cannot draw,
 * or a change of the editor that draws it, changes this list.
 *
 * A list shows an entry that is declared here as disabled, with the reason, where it lists the
 * entry at all.
 */

import type { EntryView, StartView } from '@dageist/host';

import type { Action, Part } from './parts';
import { missingActions } from './parts';

/** The kinds of the root of an expression, for a gap in what can follow it. */
export type RootKind =
  /** A column of the rows. */
  | 'column'
  /** A connected value. */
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
  /** A root function of an expression. */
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
  /** A root of an expression after which the editor cannot add a method that the engine allows. */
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
   * A parameter of a step whose expressions read the columns of a second table that the step
   * names, where the editor does not offer them.
   */
  | { readonly kind: 'secondTable'; readonly entry: string; readonly parameter: string }
  /**
   * A kind of numeric, string or Boolean literal a document holds, which the editor has no way to
   * type.
   */
  | { readonly kind: 'literal'; readonly literal: string }
  /** A start of a query other than the connected table, which the editor does not draw. */
  | { readonly kind: 'start'; readonly start: StartView['kind'] }
  /** The writer of a query, which the editor does not draw. */
  | { readonly kind: 'writer' }
  /** What a document or a report holds that the editor does not show, by what it is. */
  | { readonly kind: 'shown'; readonly what: string }
  /** An action on a part that the editor draws and does not offer it on. */
  | { readonly kind: 'action'; readonly part: Part; readonly action: Action };

/**
 * What finds the gaps of each kind of cover: the grid test, the census test, the corpus test, or
 * the table of parts, which states them itself.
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
  secondTable: 'corpus',
  start: 'corpus',
  writer: 'corpus',
  literal: 'census',
  shown: 'census',
  action: 'parts',
} as const satisfies Readonly<Record<Cover['kind'], 'grid' | 'census' | 'corpus' | 'parts'>>;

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
    case 'secondTable':
      return `secondTable ${cover.entry} ${cover.parameter}`;
    case 'start':
      return `start ${cover.start}`;
    case 'writer':
      return 'writer';
    case 'literal':
      return `literal ${cover.literal}`;
    case 'shown':
      return `shown ${cover.what}`;
    case 'action':
      return `action ${cover.part} ${cover.action}`;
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
  parameterGap(
    'polars.field',
    'name',
    'the editor draws no item of a struct body, where alone `field` names a field',
  ),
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
  {
    cover: { kind: 'stepParameter', entry: 'polars.concat', parameter: 'strict' },
    reason: 'Polars deprecates `strict`, so the catalogue omits it and it is not offered by design',
  },
  // The methods that take a body, an expression evaluated on the elements of each sub-list (#611),
  // sub-array or prefix (#612), or on the fields of a struct (#613).
  {
    cover: { kind: 'entry', entry: 'Expr.arr.agg' },
    reason:
      'the editor does not draw a body, the expression that `arr.agg` evaluates on each sub-array; write it in the step document or in the text form',
  },
  {
    cover: { kind: 'entry', entry: 'Expr.arr.eval' },
    reason:
      'the editor does not draw a body, the expression that `arr.eval` evaluates on each sub-array; write it in the step document or in the text form',
  },
  {
    cover: { kind: 'entry', entry: 'Expr.list.agg' },
    reason:
      'the editor does not draw a body, the expression that `list.agg` evaluates on each sub-list; write it in the step document or in the text form',
  },
  {
    cover: { kind: 'entry', entry: 'Expr.list.eval' },
    reason:
      'the editor does not draw a body, the expression that `list.eval` evaluates on each sub-list; write it in the step document or in the text form',
  },
  {
    cover: { kind: 'entry', entry: 'Expr.list.filter' },
    reason:
      'the editor does not draw a body, the predicate that `list.filter` evaluates on each sub-list; write it in the step document or in the text form',
  },
  {
    cover: { kind: 'entry', entry: 'Expr.cumulative_eval' },
    reason:
      'the editor does not draw a body, the expression that `cumulative_eval` evaluates on each prefix; write it in the step document or in the text form',
  },
  {
    cover: { kind: 'entry', entry: 'Expr.struct.eval' },
    reason:
      'the editor does not draw a body, the expressions that `struct.eval` evaluates on the fields of a struct; write them in the step document or in the text form',
  },
  {
    cover: { kind: 'entry', entry: 'Expr.struct.with_fields' },
    reason:
      'the editor does not draw a body, the expressions that `struct.with_fields` evaluates on the fields of a struct; write them in the step document or in the text form',
  },
  // The columns of the second table of a step (#638).
  {
    cover: { kind: 'secondTable', entry: 'LazyFrame.join_where', parameter: 'predicates' },
    reason:
      'the columns offered in a predicate of `join_where` are those of the table the step is given; those of the second table are not offered',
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
  {
    cover: { kind: 'start', start: 'empty' },
    reason:
      'the editor does not draw a query that starts from an empty table: its inputs show no table, and no control sets the start',
  },
  {
    cover: { kind: 'start', start: 'reader' },
    reason:
      'the editor does not draw a reader of a file: its inputs show no table, and no control sets the reader or its path',
  },
  {
    cover: { kind: 'writer' },
    reason:
      'the editor does not draw a writer of a file: its steps show the table that the writer writes, and no control sets the writer or its path',
  },
  { cover: { kind: 'shown', what: 'resolution several' }, reason: SEVERAL_NOT_SHOWN },
  // The actions on the parts, which the table of parts declares where it lacks them.
  ...missingActions().map(({ part, action, reason }): Gap => ({
    cover: { kind: 'action', part, action },
    reason,
  })),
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
