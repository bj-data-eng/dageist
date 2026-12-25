/**
 * @file How a root function of an expression is laid out, decided from its catalogue entry and
 * from what the document holds of it, and nothing else. The catalogue says which parameters a
 * function has, of which kind and shape, and which it must be given; this says which of them the
 * editor draws as a list of values on lines of its own, which as a named part on a line of its own,
 * which as an option that follows the function's name, and which it does not draw. The components
 * draw what is returned and decide none of it.
 *
 * A parameter the catalogue does not offer is never drawn. A list of values is the parameter that
 * holds several expressions, with the parameter that holds the first one where the catalogue
 * names them as Polars does, `exprs` and `more_exprs`. A part is a parameter that holds one
 * expression, or any value the function must be given; one that Polars has a default for is an
 * option that is added from the list of the function's name, and is then drawn as a line.
 */

import type { Tone } from '@dageist/design';
import type { CallView, EntryView, ParameterView } from '@dageist/host';

import { CONDITION_PREDICATES, conditionId } from './catalogue';
import { expressionOf, namedArgumentOf, shapeOf } from './doc';
import type { LabelledItem } from './items';

/**
 * The colour the name of a root function of an expression is written in, a call's own: the
 * name of a method keeps the colour of a function, which is nearly the ink, and a column and a
 * literal have theirs, so a root function of an expression reads as one.
 */
export const ROOT_FUNCTION_TONE: Tone = 'call';

/** A list of values: each is an expression on a line of its own, and a faint word adds another. */
export interface ValueList {
  /** The parameter that holds the first value, where the catalogue has one beside the list. */
  readonly head: ParameterView | null;
  /** The parameter that holds the list. */
  readonly rest: ParameterView;
}

/** How the parameters of a root function of an expression are drawn. */
export interface RootFunctionLayout {
  /** The lists of values, in the order the catalogue gives them. */
  readonly lists: readonly ValueList[];
  /**
   * The parts the function must be given, in the order the catalogue gives them: each stands on a
   * line of its own whether or not it has a value yet, and waits to be picked until it has.
   */
  readonly required: readonly ParameterView[];
  /**
   * The parameters that can be added to the function from the list of its name, in the order the
   * catalogue gives them: those the engine offers and Polars has a default for.
   */
  readonly options: readonly ParameterView[];
}

/** The prefix Polars gives the parameter that holds the values after the first. */
const MORE = 'more_';

/** Returns whether `parameter` holds several expressions. */
function holdsList(parameter: ParameterView): boolean {
  return parameter.kind.kind === 'expression' && parameter.shape.shape === 'many';
}

/** Returns the lists of values of `parameters`, the parameters the engine offers that hold several expressions. */
function listsOfValues(parameters: readonly ParameterView[]): ValueList[] {
  return parameters.filter(holdsList).map((rest) => {
    const first = rest.name.startsWith(MORE)
      ? parameters.find((held) => held.name === rest.name.slice(MORE.length))
      : undefined;
    const head =
      first !== undefined &&
      first.offered &&
      first.kind.kind === 'expression' &&
      first.shape.shape === 'one'
        ? first
        : null;
    return { head, rest };
  });
}

/**
 * Returns how the parameters of the function `entry` are drawn. A function the catalogue lacks has
 * nothing to draw.
 */
export function rootFunctionLayoutOf(entry: EntryView | null): RootFunctionLayout {
  if (entry === null) return { lists: [], required: [], options: [] };
  const offered = entry.parameters.filter((parameter) => parameter.offered);
  const lists = listsOfValues(offered);
  const inLists = new Set(
    lists.flatMap((list) =>
      list.head === null ? [list.rest.name] : [list.head.name, list.rest.name],
    ),
  );
  const others = offered.filter((parameter) => !inLists.has(parameter.name));
  return {
    lists,
    required: others.filter((parameter) => parameter.default.kind === 'required'),
    options: others.filter((parameter) => parameter.default.kind !== 'required'),
  };
}

/** How a part that is added is drawn: after the function's name, or on a line of its own. */
export type ParameterLayout = 'inline' | 'line';

/**
 * Returns where the option `parameter` is drawn once it is given: an expression, and pairs, which
 * hold expressions, each stand on a line of their own, and any other value follows the function's
 * name as a method's options follow the method's.
 */
export function parameterLayoutOf(parameter: ParameterView): ParameterLayout {
  return parameter.kind.kind === 'expression' || parameter.kind.kind === 'pairs'
    ? 'line'
    : 'inline';
}

/** Returns the options that follow the function's name when they are given, in the catalogue's order. */
export function inlineOptions(layout: RootFunctionLayout): readonly ParameterView[] {
  return layout.options.filter((parameter) => parameterLayoutOf(parameter) === 'inline');
}

/** Returns the options that stand on a line of their own when they are given, in the catalogue's order. */
export function lineOptions(layout: RootFunctionLayout): readonly ParameterView[] {
  return layout.options.filter((parameter) => parameterLayoutOf(parameter) === 'line');
}

/**
 * Returns whether the function with `layout`, given what `call` holds, has anything to set on lines
 * of its own: a part it must be given, a list of values, or an option that is given and is an
 * expression. A function with none is drawn on one line, as a method is.
 */
export function hasLines(layout: RootFunctionLayout, call: CallView): boolean {
  return (
    layout.required.length > 0 ||
    layout.lists.length > 0 ||
    lineOptions(layout).some((parameter) => namedArgumentOf(call, parameter.name) !== undefined)
  );
}

/** The values a list holds, each with the parameter it is held by and its index there. */
export interface ListedValue {
  readonly parameter: ParameterView;
  /** The index among the items of `parameter`, or `null` for the parameter that holds one value. */
  readonly item: number | null;
}

/**
 * Returns the values `list` holds in `call`, in order: the first, which is drawn waiting to be
 * picked where the document does not hold it, then each of the others.
 */
export function valuesOf(list: ValueList, call: CallView): readonly ListedValue[] {
  const first: ListedValue[] = list.head === null ? [] : [{ parameter: list.head, item: null }];
  const held = namedArgumentOf(call, list.rest.name);
  const others =
    held?.kind === 'list' ? held.items.map((_, item) => ({ parameter: list.rest, item })) : [];
  return [...first, ...others];
}

/**
 * Returns the values of the list that `of` names, for a parameter that holds one value for each: a
 * column by its name, any other value by its index in the list. A value with no pick is left out,
 * and is counted where the document holds it.
 */
export function valueLabels(
  entry: EntryView | null,
  call: CallView,
  of: string,
): readonly LabelledItem[] {
  const list = rootFunctionLayoutOf(entry).lists.find(
    (held) => held.rest.name === of || held.head?.name === of,
  );
  if (list === undefined) return [];
  return valuesOf(list, call)
    .map(({ parameter, item }, drawn) => {
      const argument = namedArgumentOf(call, parameter.name);
      const held =
        item === null ? argument : argument?.kind === 'list' ? argument.items[item] : undefined;
      return { held, drawn };
    })
    .filter(({ held }) => held !== undefined)
    .flatMap(({ held, drawn }, index) => {
      const expression = expressionOf(held);
      const shape = expression === null ? null : shapeOf(expression);
      if (shape === null || shape.kind === 'unset') return [];
      return [
        { label: shape.kind === 'column' ? shape.name : `value ${String(drawn + 1)}`, index },
      ];
    });
}

/** What opens as soon as a function is picked, so that the person goes on to the first thing it needs. */
export type Opening =
  /** The part, the first value of the list, or the first test of a condition, that the function must be given. */
  | { readonly kind: 'parameter'; readonly parameter: string; readonly item: number | null }
  /** The list of methods that may follow the function, for one that must be given nothing. */
  | { readonly kind: 'methods' }
  /** Nothing: a list of values with none in it yet waits for its faint word. */
  | { readonly kind: 'nothing' };

/** Returns what opens when the function `entry` is picked. */
export function openingOf(entry: EntryView | null): Opening {
  // A condition begins with its first test, which is the one item of its predicates.
  if (entry?.id === conditionId('when')) {
    return { kind: 'parameter', parameter: CONDITION_PREDICATES, item: 0 };
  }
  const layout = rootFunctionLayoutOf(entry);
  // The first of the parameters, in the catalogue's order, that the function must be given.
  const needed = new Set([
    ...layout.required,
    ...layout.lists.flatMap((list) => (list.head === null ? [] : [list.head])),
  ]);
  const first = entry?.parameters.find((parameter) => needed.has(parameter));
  if (first !== undefined) return { kind: 'parameter', parameter: first.name, item: null };
  return layout.lists.length > 0 ? { kind: 'nothing' } : { kind: 'methods' };
}

/**
 * Returns what opens when an expression has been put inside the function `entry` as its first
 * value: the first thing the function must still be given besides that value, which is the first
 * of its parameters, in the catalogue's order, that takes an expression as the engine puts the
 * expression in; or nothing, where the function needs no more, since the expression it holds is
 * already there to carry on from.
 */
export function openingAfterWrap(entry: EntryView | null): Opening {
  const layout = rootFunctionLayoutOf(entry);
  const needed = new Set([
    ...layout.required,
    ...layout.lists.flatMap((list) => (list.head === null ? [] : [list.head])),
  ]);
  const wrapped = entry?.parameters.find(
    (parameter) => parameter.offered && parameter.kind.kind === 'expression',
  );
  const next = entry?.parameters.find(
    (parameter) => needed.has(parameter) && parameter !== wrapped,
  );
  return next === undefined
    ? { kind: 'nothing' }
    : { kind: 'parameter', parameter: next.name, item: null };
}
