/**
 * @file Which control each parameter of the catalogue gets. The components draw a control and
 * decide nothing about it: this file says, from the parameter's kind and shape and from the entry
 * it belongs to, whether the editor draws it as a column, a literal, a Boolean, a choice, a list of
 * these, entries of pairs or one value for each item of another parameter, and whether it draws
 * the parameter at all. A parameter that gets no control is a gap, which the list of declared gaps
 * in [limits.ts](./limits.ts) names.
 */

import type {
  CallView,
  ChoiceView,
  EntryView,
  ParameterKindView,
  NoneView,
  ParameterView,
} from '@dageist/host';

import { CONDITION_PREDICATES, argumentOf } from './catalogue';
import { namedArgumentOf } from './doc';
import { findColumn } from './schema';
import type { Schema } from './schema';

/**
 * What is typed into a literal: an integer or a float of a stated dtype, a string, a duration, a
 * pattern, a path or a date.
 */
export type LiteralType =
  | 'integer'
  | 'float'
  | 'string'
  | 'date'
  | 'any'
  | 'anyorlist'
  | 'duration'
  | 'pattern'
  | 'timeZone'
  | 'path';

/** How one argument of one kind is drawn. */
export type OneControl =
  /** An expression, a connected input, a column or a literal, in the slot of a value. */
  | { readonly control: 'expression' }
  /** One column of the rows. */
  | { readonly control: 'column' }
  /** One field of the struct the method follows, among those the engine says it has. */
  | { readonly control: 'field' }
  /** Something typed into the search box of its list. */
  | { readonly control: 'literal'; readonly type: LiteralType }
  | { readonly control: 'boolean' }
  | { readonly control: 'choice'; readonly words: readonly ChoiceView[] }
  | { readonly control: 'dtype' }
  | { readonly control: 'timeZone'; readonly none: NoneView | null }
  /** A table connected to the node. */
  | { readonly control: 'table' }
  /** No drawing: the words say why. */
  | { readonly control: 'none'; readonly why: string };

/** Returns how an argument of `kind` is drawn on its own: every kind but a pair of pairs has a drawing. */
export function oneControlOf(kind: ParameterKindView): OneControl {
  switch (kind.kind) {
    case 'expression':
      return { control: 'expression' };
    case 'column':
      return { control: 'column' };
    case 'field':
      return { control: 'field' };
    case 'value':
      return { control: 'literal', type: kind.type };
    case 'duration':
    case 'pattern':
    case 'path':
      return { control: 'literal', type: kind.kind };
    case 'boolean':
      return { control: 'boolean' };
    case 'choice':
      return { control: 'choice', words: kind.words };
    case 'dtype':
      return { control: 'dtype' };
    case 'timeZone':
      return { control: 'timeZone', none: kind.none };
    case 'table':
      return { control: 'table' };
    case 'pairs':
      // Entries are one kind each, so a pair does not hold pairs.
      return { control: 'none', why: 'the editor does not draw pairs within pairs' };
    default:
      return kind satisfies never;
  }
}

/** How a parameter is drawn, by its shape and kind. */
export type ParameterControl =
  /** One argument of one kind. */
  | { readonly shape: 'one'; readonly one: OneControl }
  /** Several columns, folded to the room on the line. */
  | { readonly shape: 'columns' }
  /** Several arguments of one kind, in order, each of which can be taken away. */
  | { readonly shape: 'many'; readonly each: OneControl }
  /**
   * The entries of pairs: a key of one kind beside a value of another. Where the parameter also
   * takes one argument for every entry, `orOne` draws it.
   */
  | {
      readonly shape: 'pairs';
      readonly key: OneControl;
      readonly value: OneControl;
      readonly orOne: OneControl | null;
    }
  /** One value for each item of another parameter, chosen from a short list. */
  | { readonly shape: 'perItem'; readonly each: 'choose' }
  /** One value for each item of another parameter, of a kind that is not chosen from a short list. */
  | { readonly shape: 'perItem'; readonly each: 'none'; readonly why: string };

/**
 * Returns how `parameter` is drawn: a parameter that holds one value for each item of another is
 * chosen from a list, pairs are entries, several of a kind are a list, and anything else is one
 * argument of its kind.
 */
export function controlOf(parameter: ParameterView): ParameterControl {
  const { kind, shape } = parameter;
  if (shape.shape === 'perItem') {
    // What a value takes when it is typed is parsed by the engine in a list of its own, which a row
    // of a list has no room for, so a parameter of another kind is not drawn here.
    return kind.kind === 'boolean' || kind.kind === 'choice'
      ? { shape: 'perItem', each: 'choose' }
      : {
          shape: 'perItem',
          each: 'none',
          why: `the editor does not draw ${parameter.shown} for each item`,
        };
  }
  if (kind.kind === 'pairs') {
    return {
      shape: 'pairs',
      key: oneControlOf(kind.key),
      value: oneControlOf(kind.value),
      orOne: kind.orOne === null ? null : oneControlOf(kind.orOne),
    };
  }
  // One argument of columns holds several names too, so a parameter of columns is never one column.
  if (kind.kind === 'column') return { shape: 'columns' };
  return shape.shape === 'many'
    ? { shape: 'many', each: oneControlOf(kind) }
    : { shape: 'one', one: oneControlOf(kind) };
}

/** Returns whether `control` is drawn as a pick among the fields of a struct, one or several. */
export function offersFields(control: ParameterControl): boolean {
  switch (control.shape) {
    case 'one':
      return control.one.control === 'field';
    case 'many':
      return control.each.control === 'field';
    default:
      return false;
  }
}

/**
 * Returns whether a parameter that is added as an option waits for the engine to say its first
 * word: a Boolean and a choice are first set to the word that the engine's table of options gives.
 * Every other kind, and a list, as `week_mask` is, is added by asking the engine for its first
 * value.
 */
export function startsWithEngineWord({
  kind,
  shape,
}: Pick<ParameterView, 'kind' | 'shape'>): boolean {
  return shape.shape !== 'many' && (kind.kind === 'boolean' || kind.kind === 'choice');
}

/**
 * The parameters the editor sets of an entry that it draws as a word of its own, so that it does not
 * set the others. An entry that is not here has every parameter set where its parameters are drawn.
 */
const SET_BY_THE_ENTRY: Readonly<Record<string, readonly string[]>> = {
  // A column is picked by its name; several names at once are not drawn.
  'polars.col': ['name'],
  // A numeric or string literal is typed; a literal of a given dtype is not drawn.
  'polars.lit': ['value'],
  // A condition is its predicates; keyword constraints are not drawn.
  'polars.when': [CONDITION_PREDICATES],
  'Then.when': [CONDITION_PREDICATES],
  'ChainedThen.when': [CONDITION_PREDICATES],
};

/** How the editor gives one parameter of an entry its value. */
export type Setting =
  /** The entry's own drawing sets it: a column's name, a literal, a condition's predicates. */
  | { readonly by: 'entry' }
  /** The slot beside a method's name, which takes the method's first parameter when it is one expression. */
  | { readonly by: 'argument'; readonly control: ParameterControl }
  /** An option of the method or the step, added from the list of its name. */
  | { readonly by: 'option'; readonly control: ParameterControl }
  /** The engine does not offer it: it is in Python's signature and changes nothing here. */
  | { readonly by: 'unoffered' }
  /** The entry's drawing does not set it, though the engine offers it. */
  | { readonly by: 'unset' };

/**
 * Returns how the editor sets `parameter` of `entry`: by the entry's own word where the entry is
 * drawn as one, otherwise as the argument of a method, an option, or not at all where the engine
 * does not offer it.
 */
export function settingOf(entry: EntryView, parameter: ParameterView): Setting {
  const set = Object.hasOwn(SET_BY_THE_ENTRY, entry.id) ? SET_BY_THE_ENTRY[entry.id] : undefined;
  if (set !== undefined) return set.includes(parameter.name) ? { by: 'entry' } : { by: 'unset' };
  if (!parameter.offered) return { by: 'unoffered' };
  const control = controlOf(parameter);
  return argumentOf(entry)?.parameter.name === parameter.name
    ? { by: 'argument', control }
    : { by: 'option', control };
}

/**
 * Returns the parameters of the method `entry` that can be added to it as options: those the engine
 * offers, all but the argument that is drawn where the method is.
 */
export function methodOptionParameters(entry: EntryView | null): readonly ParameterView[] {
  if (entry === null) return [];
  return entry.parameters.filter((parameter) => settingOf(entry, parameter).by === 'option');
}

/**
 * Returns the parameters that the list of the method `entry` adds and takes away: its argument and
 * its options, but those that the method needs, which wait in the row where they are not given.
 */
export function methodListParameters(entry: EntryView | null): readonly ParameterView[] {
  const argument = entry === null ? null : argumentOf(entry)?.parameter;
  const options = methodOptionParameters(entry);
  const all = argument?.offered === true ? [argument, ...options] : options;
  return all.filter((parameter) => !isRequired(parameter));
}

/** Returns the sign between the key and the value of an entry of pairs: `=` for keyword arguments, which are named, `:` for a dictionary. */
export function pairsJoiner(parameter: ParameterView): '=' | ':' {
  return parameter.default.kind === 'empty' ? '=' : ':';
}

/**
 * Returns what a parameter that is not given holds, as a word the controls hold it as: `true` or
 * `false` for a Boolean, the word of a choice, a dtype, a column or a table, and the empty string
 * for any other setting or none.
 */
export function defaultWordOf(parameter: ParameterView): string {
  const held = parameter.defaultSetting;
  if (held?.kind === 'boolean') return String(held.value);
  return held?.kind === 'word' ? held.value : '';
}

/** A key that may be a name the table has no column of. */
export interface NewColumnKey {
  /** Whether the call gives what the key names: a column, or a field of a struct. */
  readonly added: boolean;
}

/** How Polars names the parameters whose keywords are the names of what their expressions give. */
const NAMES_WHAT_IT_GIVES = 'named_';

/**
 * Returns what a key of the parameter `parameter` of `call` may name besides the columns of the
 * table, or `null` where it names one of them. A key of `named_exprs` names what its expression
 * gives, which is a field for `polars.struct` and a column elsewhere. The `schema` of
 * `match_to_schema` names the columns of the table the step gives, which may hold one the table
 * lacks: `missing_columns` `insert` adds it, and `raise` refuses it.
 */
export function newColumnKeyOf(call: CallView, parameter: string): NewColumnKey | null {
  if (parameter.startsWith(NAMES_WHAT_IT_GIVES)) return { added: true };
  if (call.entry !== 'LazyFrame.match_to_schema' || parameter !== 'schema') return null;
  const missing = namedArgumentOf(call, 'missing_columns');
  return { added: missing?.kind === 'choice' && missing.word === 'insert' };
}

/**
 * Returns what was typed as the name of a column the table of `schema` lacks, which the list of a
 * key offers beside the columns, or `null` where it offers none.
 */
export function typedNewColumn(
  schema: Schema,
  typed: string,
  key: NewColumnKey | null,
): string | null {
  if (key === null || typed.trim() === '' || findColumn(schema, typed) !== null) return null;
  return typed;
}

/**
 * Returns how many items the list that `parameter` holds has, or `null` where it holds any number.
 * A list whose default is Booleans has as many as its default: `week_mask` holds one for each day
 * of the week, and the engine refuses another number of them.
 */
function fixedLengthOf({ default: held }: Pick<ParameterView, 'default'>): number | null {
  return held.kind === 'booleans' ? held.values.length : null;
}

/** What the editor offers on the items of a list. */
export interface ItemOffers {
  /** Whether another item can be added. */
  readonly add: boolean;
  /** Whether an item can be taken away. */
  readonly remove: boolean;
}

/**
 * Returns what is offered on the items of a list of `parameter` that has `count` of them. A list of
 * a fixed length takes an item only while it lacks one, and loses one only while it has too many.
 */
export function itemOffers(parameter: Pick<ParameterView, 'default'>, count: number): ItemOffers {
  const length = fixedLengthOf(parameter);
  return length === null
    ? { add: true, remove: true }
    : { add: count < length, remove: count > length };
}

/** Returns whether a call must be given `parameter`. */
export function isRequired(parameter: ParameterView): boolean {
  return parameter.default.kind === 'required';
}

/** Returns whether a column drawn as `value` is wrong: none, or one the table lacks and keeps lacking. */
export function isWrongColumn(
  schema: Schema,
  value: string | null,
  key: NewColumnKey | null,
): boolean {
  if (value === null || value === '') return true;
  return findColumn(schema, value) === null && key?.added !== true;
}
