/**
 * @file How the arguments of a call are written, by the conventions of Python: the first argument
 * stands without its name where Python takes it so, any other is `name=value`, a list that is given
 * by name stands in brackets, and an argument that is not given is not written.
 */

import type { ArgumentView, CallView, EntryView, ParameterView, RootView } from '@dageist/host';

import type { Catalogue } from './catalogue';
import { CONDITION_PREDICATES } from './catalogue';
import { columnsHeld } from './columns';
import { controlOf, isRequired, methodOptionParameters } from './controls';
import type { ExpressionView, Path } from './doc';
import { LITERAL_ID, expressionOf, itemSegment, namedArgumentOf, under } from './doc';
import { dtypeName, dtypeText } from './dtypes';
import { formOf } from './forms';
import { isCall } from './rootFunctions';
import { expressionBodyOf } from './words';

/**
 * Returns whether `parameter` takes any number of arguments after the others, as `*` does in
 * Python: `more_by` takes the keys that follow `by`.
 */
function isStarred(parameter: ParameterView): boolean {
  return parameter.default.kind === 'empty' && parameter.shape.shape === 'many';
}

/**
 * Returns whether the argument of `call` for `parameter` is written without its name: the first of
 * `entry`, unless Python takes that only by its name, and those of a starred parameter that follow
 * others written so.
 */
export function isByPosition(entry: EntryView, call: CallView, parameter: ParameterView): boolean {
  if (parameter.keywordOnly) return false;
  const at = entry.parameters.findIndex((held) => held.name === parameter.name);
  if (at === 0) return true;
  return (
    isStarred(parameter) &&
    entry.parameters
      .slice(0, at)
      .every(
        (before) =>
          namedArgumentOf(call, before.name) !== undefined && isByPosition(entry, call, before),
      )
  );
}

/**
 * Returns whether the first argument of a method, `parameter`, is drawn where the document holds
 * `given`: where it is given, and where a slot has to wait for it, since the method needs it or the
 * engine refused the method itself, which may lack it.
 */
export function isArgumentDrawn(
  parameter: ParameterView,
  given: ArgumentView | undefined,
  refused: boolean,
): boolean {
  return given !== undefined || isRequired(parameter) || refused;
}

/**
 * Returns the parameters of the method `entry` that wait for their value where `call` does not give
 * them, besides the argument that `isArgumentDrawn` is asked of: each one that the method needs, and
 * a list of expressions that it takes first, such as the keys of `over`, where the engine refused
 * the method itself, which may lack it.
 */
export function waitingParameters(
  entry: EntryView,
  call: CallView,
  refused: boolean,
): readonly ParameterView[] {
  const [first] = entry.parameters;
  return methodOptionParameters(entry).filter(
    (parameter) =>
      namedArgumentOf(call, parameter.name) === undefined &&
      (isRequired(parameter) ||
        (refused && parameter.name === first?.name && parameter.kind.kind === 'expression')),
  );
}

/**
 * Returns the way to what opens when `parameter` at `path` is given: its first item where it is drawn
 * as a list of items, each with a list of offers of its own, and otherwise the parameter.
 */
export function openingPathOf(parameter: ParameterView, path: Path): Path {
  return controlOf(parameter).shape === 'many' ? under(path, itemSegment(0)) : path;
}

/**
 * Returns whether `expression`, written inside what a method is given, stands in round brackets, which
 * part its methods from those that follow it, as in Python. One with no methods needs none: it is a
 * word, or a function with brackets of its own.
 */
export function isGrouped(expression: ExpressionView): boolean {
  // The `then` and the `otherwise` of a condition are methods of it.
  return expression.methods.length > 0;
}

/** How a list, or pairs, that a faint word adds to is drawn. */
export interface AddedTo {
  readonly parameter: ParameterView;
  readonly argument: ArgumentView | undefined;
  /** Whether the parameter is one of a method, where an expression with methods stands in brackets. */
  readonly inMethod: boolean;
  /** Whether brackets stand round it, or a comma stands after it, before the faint word. */
  readonly closed: boolean;
  /** What waits to be complete after what the document holds, with the value picked for it, or `null`. */
  readonly waiting: { readonly value: ArgumentView | undefined } | null;
}

/**
 * Returns the faint word that adds a thing to a list, or to pairs, after those that it holds. Where it
 * stands directly after a word of the last thing, a plus is enough to show what it adds. After a
 * bracket, a comma or the faint word of another list it says so itself.
 */
export function addingWord(
  { parameter, argument, inMethod, closed, waiting }: AddedTo,
  catalogue: Catalogue,
): string {
  const held =
    argument?.kind === 'list'
      ? argument.items.at(-1)
      : argument?.kind === 'pairs'
        ? argument.pairs.at(-1)?.value
        : undefined;
  const last = waiting === null ? held : waiting.value;
  const followsWord = !closed && (last === undefined || endsInWord(last, inMethod, catalogue));
  return followsWord ? '+' : `+ ${nounOf(parameter)}`;
}

/** Returns whether the last thing that is drawn of `argument`, one value, is a word. */
function endsInWord(argument: ArgumentView, inMethod: boolean, catalogue: Catalogue): boolean {
  if (argument.kind === 'dtype') {
    return argument.dtype === null || dtypeText(argument.dtype) === dtypeName(argument.dtype);
  }
  const expression = expressionOf(argument);
  if (expression === null) return argument.kind !== 'list';
  if (inMethod && isGrouped(expression)) return false;
  const last = expression.methods.at(-1);
  if (last === undefined) return !isListLiteral(expression.root) && !isCall(expression, catalogue);
  // A condition is set out on lines, with the methods after it.
  if (expressionBodyOf(expression).body === 'when') return false;
  return methodEndsInWord(last, catalogue);
}

/** Returns whether `root` is a list literal. */
function isListLiteral(root: RootView): boolean {
  return (
    root.kind === 'call' &&
    root.call.entry === LITERAL_ID &&
    root.call.arguments[0]?.value.kind === 'list'
  );
}

/** Returns whether the last thing that is drawn of the method `call` is a word. */
function methodEndsInWord(call: CallView, catalogue: Catalogue): boolean {
  const entry = catalogue.entries.get(call.entry);
  const parameter = entry?.parameters
    .filter(({ name }) => namedArgumentOf(call, name) !== undefined)
    .at(-1);
  if (entry === undefined || parameter === undefined) return true;
  const argument = namedArgumentOf(call, parameter.name);
  const standing = { named: !isByPosition(entry, call, parameter), followed: false };
  if (argument === undefined || bracketsOf(parameter, argument, standing) !== null) return false;
  const { shape } = controlOf(parameter);
  switch (shape) {
    case 'many':
    case 'pairs':
      // It ends in a faint word of its own.
      return false;
    case 'one':
      return endsInWord(argument, true, catalogue);
    case 'columns':
    case 'perItem':
      return true;
    default:
      return shape satisfies never;
  }
}

/** The names of the parameters that hold what a table or a column is sorted by. */
const SORTED_BY: readonly string[] = ['by', 'more_by'];

/** Returns what a thing that the list, or the pairs, `parameter` holds is, in a word. */
function nounOf({ name, kind, contextPosition }: ParameterView): string {
  if (kind.kind === 'pairs') return 'entry';
  if (name === CONDITION_PREDICATES) return 'predicate';
  if (SORTED_BY.includes(name)) return 'key';
  switch (contextPosition?.name) {
    case 'over.partition_by':
    case 'over.order_by':
    case 'group_key':
    case 'join_left':
    case 'join_right':
      return 'key';
    default:
      return 'value';
  }
}

/** The brackets that a value stands in: those of a list, or those of a dictionary. */
export type Brackets = 'list' | 'dictionary';

/** How an argument stands among the others of its call. */
export interface Standing {
  /** Whether its name stands before it. */
  readonly named: boolean;
  /** Whether another argument follows it on its line. */
  readonly followed: boolean;
}

/**
 * Returns the brackets that `argument` stands in for `parameter`, or `null` where it stands in none.
 * It has them where its name stands before it or another argument follows it, which tell its items
 * from the other arguments; the items of a starred parameter are arguments themselves. A list of
 * one item is written as the item, and one value for every item as the value.
 */
export function bracketsOf(
  parameter: ParameterView,
  argument: ArgumentView | undefined,
  { named, followed }: Standing,
): Brackets | null {
  if (argument === undefined || (!named && (!followed || isStarred(parameter)))) return null;
  if (parameter.shape.shape === 'perItem') return isForEvery(argument) ? null : 'dictionary';
  if (parameter.kind.kind === 'pairs') {
    return parameter.default.kind === 'empty' || formOf(argument) === 'one' ? null : 'dictionary';
  }
  const items =
    parameter.kind.kind === 'column'
      ? columnsHeld(argument).length
      : parameter.shape.shape === 'many' && argument.kind === 'list'
        ? argument.items.length
        : 1;
  return items > 1 ? 'list' : null;
}

/**
 * Returns whether `argument`, of a parameter that holds one value for each item of another, is one
 * value for every item: a value alone, or a list of one, which `set_sorted` takes so.
 */
export function isForEvery(argument: ArgumentView): boolean {
  return argument.kind !== 'list' || argument.items.length === 1;
}
