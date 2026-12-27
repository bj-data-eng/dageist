import { describe, expect, it } from 'vitest';

import type { EntryView, ParameterView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import {
  controlOf,
  itemOffers,
  defaultWordOf,
  isWrongColumn,
  methodListParameters,
  methodOptionParameters,
  newColumnKeyOf,
  oneControlOf,
  pairsJoiner,
  settingOf,
  startsWithEngineWord,
  typedNewColumn,
} from './controls';

// What each kind and shape of parameter is drawn as, written from what the catalogue's entries are
// and what the drawings of the editor are. There is no earlier version of these functions to have
// failed first: the components used to decide this inline, and these tests state what they drew.
const catalogue = decodeCatalogue(catalogueFixture);

/** The entry of the catalogue called `id`. */
function entryOf(id: string): EntryView {
  const found = catalogue.entries.find((entry) => entry.id === id);
  if (found === undefined) throw new Error(`no entry ${id}`);
  return found;
}

/** The parameter `name` of the entry `id`. */
function parameterOf(id: string, name: string): ParameterView {
  const found = entryOf(id).parameters.find((parameter) => parameter.name === name);
  if (found === undefined) throw new Error(`no parameter ${name} of ${id}`);
  return found;
}

describe('how an argument of one kind is drawn', () => {
  it('is by its own control for every kind that holds one value', () => {
    expect(oneControlOf({ kind: 'expression' })).toEqual({ control: 'expression' });
    expect(oneControlOf({ kind: 'column' })).toEqual({ control: 'column' });
    // The name of a field of a struct is picked among the fields the engine says the value has.
    expect(oneControlOf({ kind: 'field' })).toEqual({ control: 'field' });
    expect(oneControlOf({ kind: 'boolean' })).toEqual({ control: 'boolean' });
    expect(oneControlOf({ kind: 'dtype' })).toEqual({ control: 'dtype' });
    expect(oneControlOf({ kind: 'table' })).toEqual({ control: 'table' });
  });

  it('is a literal of its own type, or the literal kind it is for a duration, a pattern or a path', () => {
    expect(oneControlOf({ kind: 'value', type: 'integer' })).toEqual({
      control: 'literal',
      type: 'integer',
    });
    expect(oneControlOf({ kind: 'value', type: 'any' })).toEqual({
      control: 'literal',
      type: 'any',
    });
    expect(oneControlOf({ kind: 'duration' })).toEqual({ control: 'literal', type: 'duration' });
    expect(oneControlOf({ kind: 'pattern', literalParameter: 'literal' })).toEqual({
      control: 'literal',
      type: 'pattern',
    });
    expect(oneControlOf({ kind: 'path' })).toEqual({ control: 'literal', type: 'path' });
  });

  it('keeps the words of a choice and the word for `None` of a time zone', () => {
    const words = [{ word: 'earliest', shown: 'earliest' }];
    expect(oneControlOf({ kind: 'choice', words })).toEqual({ control: 'choice', words });
    const none = { shown: 'None', hint: 'no zone' };
    expect(oneControlOf({ kind: 'timeZone', none })).toEqual({ control: 'timeZone', none });
  });

  it('is none for pairs, which an entry of pairs does not hold', () => {
    expect(
      oneControlOf({
        kind: 'pairs',
        key: { kind: 'column' },
        value: { kind: 'boolean' },
        orOne: null,
      }),
    ).toEqual({ control: 'none', why: 'the editor does not draw pairs within pairs' });
  });
});

describe('how a parameter is drawn', () => {
  it('is one argument for a parameter of one', () => {
    expect(controlOf(parameterOf('Expr.shift', 'n'))).toEqual({
      shape: 'one',
      one: { control: 'expression' },
    });
    expect(controlOf(parameterOf('Expr.cast', 'strict'))).toEqual({
      shape: 'one',
      one: { control: 'boolean' },
    });
  });

  it('is folded columns for a parameter of columns, which one parameter holds several of too', () => {
    for (const [entry, name] of [
      ['LazyFrame.unpivot', 'on'],
      ['LazyFrame.pivot', 'index'],
      ['LazyFrame.set_sorted', 'column'],
    ] as const) {
      expect(controlOf(parameterOf(entry, name)), `${entry} ${name}`).toEqual({ shape: 'columns' });
    }
  });

  it('is a list of one kind for a parameter that holds several, and folded columns for columns', () => {
    expect(controlOf(parameterOf('Expr.sort_by', 'by'))).toEqual({
      shape: 'many',
      each: { control: 'expression' },
    });
    expect(controlOf(parameterOf('polars.col', 'more_names'))).toEqual({ shape: 'columns' });
  });

  it('is entries of pairs for pairs, a key beside a value, each of its own kind', () => {
    expect(controlOf(parameterOf('Expr.filter', 'constraints'))).toEqual({
      shape: 'pairs',
      key: { control: 'column' },
      value: { control: 'expression' },
      orOne: null,
    });
  });

  it('is entries of pairs and the one dtype for every column for the dtypes of a cast', () => {
    expect(controlOf(parameterOf('LazyFrame.cast', 'dtypes'))).toEqual({
      shape: 'pairs',
      key: { control: 'column' },
      value: { control: 'dtype' },
      orOne: { control: 'dtype' },
    });
  });

  it('is a choice for each item for a Boolean that holds one value for each item of another', () => {
    expect(controlOf(parameterOf('Expr.sort_by', 'descending'))).toEqual({
      shape: 'perItem',
      each: 'choose',
    });
  });

  it('is not drawn for a value for each item of a kind that a row of a list has no room to type', () => {
    const typed: ParameterView = {
      ...parameterOf('Expr.sort_by', 'descending'),
      shown: 'every',
      kind: { kind: 'value', type: 'integer' },
    };

    expect(controlOf(typed)).toEqual({
      shape: 'perItem',
      each: 'none',
      why: 'the editor does not draw every for each item',
    });
  });
});

describe('what an option waits for', () => {
  it('is the engine’s word for a Boolean and a choice, and none for any other kind', () => {
    const shape = { shape: 'one' } as const;
    expect(startsWithEngineWord({ kind: { kind: 'boolean' }, shape })).toBe(true);
    expect(startsWithEngineWord({ kind: { kind: 'choice', words: [] }, shape })).toBe(true);
    expect(startsWithEngineWord({ kind: { kind: 'dtype' }, shape })).toBe(false);
    expect(startsWithEngineWord({ kind: { kind: 'expression' }, shape })).toBe(false);
  });

  it('is a word for one value for each key, and none for a list of Booleans', () => {
    expect(startsWithEngineWord(parameterOf('Expr.sort_by', 'descending'))).toBe(true);
    expect(startsWithEngineWord(parameterOf('Expr.dt.is_business_day', 'week_mask'))).toBe(false);
  });
});

describe('the items of a list', () => {
  const mask = parameterOf('Expr.dt.is_business_day', 'week_mask');
  const names = parameterOf('Expr.struct.rename_fields', 'names');

  it('are full at seven for a week mask, and for no other list', () => {
    const full = catalogue.entries.flatMap(({ id, parameters }) =>
      parameters
        .filter((parameter) => !itemOffers(parameter, 7).add)
        .map(({ name }) => `${id} ${name}`),
    );
    expect(full).toEqual([
      'Expr.dt.add_business_days week_mask',
      'Expr.dt.is_business_day week_mask',
      'polars.business_day_count week_mask',
    ]);
  });

  it('can be added and taken away where the list holds any number', () => {
    for (const count of [0, 1, 7, 8]) {
      expect(itemOffers(names, count)).toEqual({ add: true, remove: true });
    }
  });

  it('are only brought to the number that a list of a fixed length holds', () => {
    expect(itemOffers(mask, 0)).toEqual({ add: true, remove: false });
    expect(itemOffers(mask, 6)).toEqual({ add: true, remove: false });
    expect(itemOffers(mask, 7)).toEqual({ add: false, remove: false });
    expect(itemOffers(mask, 8)).toEqual({ add: false, remove: true });
  });
});

describe('how a parameter of an entry is set', () => {
  it('is the argument of a method for its first parameter when that is an expression', () => {
    const shift = entryOf('Expr.shift');
    expect(settingOf(shift, parameterOf('Expr.shift', 'n'))).toEqual({
      by: 'argument',
      control: { shape: 'one', one: { control: 'expression' } },
    });
    expect(settingOf(shift, parameterOf('Expr.shift', 'fill_value'))).toMatchObject({
      by: 'option',
    });
  });

  it('is an option for a first parameter that takes a list of expressions, whose items are all drawn', () => {
    expect(settingOf(entryOf('Expr.over'), parameterOf('Expr.over', 'partition_by'))).toEqual({
      by: 'option',
      control: { shape: 'many', each: { control: 'expression' } },
    });
  });

  it('is an option for every other offered parameter, of the kind it has', () => {
    expect(settingOf(entryOf('Expr.cast'), parameterOf('Expr.cast', 'dtype'))).toEqual({
      by: 'option',
      control: { shape: 'one', one: { control: 'dtype' } },
    });
  });

  it('is nothing for a parameter the engine does not offer, which the signature has and nothing here changes', () => {
    expect(
      settingOf(entryOf('Expr.str.contains'), parameterOf('Expr.str.contains', 'strict')),
    ).toEqual({ by: 'unoffered' });
  });

  it('is the entry’s own word for the one parameter of a column, a literal or a condition that it sets', () => {
    expect(settingOf(entryOf('polars.col'), parameterOf('polars.col', 'name'))).toEqual({
      by: 'entry',
    });
    expect(settingOf(entryOf('polars.lit'), parameterOf('polars.lit', 'value'))).toEqual({
      by: 'entry',
    });
    expect(settingOf(entryOf('polars.when'), parameterOf('polars.when', 'predicates'))).toEqual({
      by: 'entry',
    });
  });

  it('is unset for the rest of the parameters of those entries', () => {
    expect(settingOf(entryOf('polars.col'), parameterOf('polars.col', 'more_names'))).toEqual({
      by: 'unset',
    });
    expect(settingOf(entryOf('polars.lit'), parameterOf('polars.lit', 'dtype'))).toEqual({
      by: 'unset',
    });
    expect(settingOf(entryOf('polars.lit'), parameterOf('polars.lit', 'allow_object'))).toEqual({
      by: 'unset',
    });
    expect(settingOf(entryOf('polars.when'), parameterOf('polars.when', 'constraints'))).toEqual({
      by: 'unset',
    });
  });
});

describe('the parameters of a method that are added as options', () => {
  it('are those the engine offers, but the one expression that is drawn where the method is', () => {
    expect(
      methodOptionParameters(entryOf('Expr.shift')).map((parameter) => parameter.name),
    ).toEqual(['fill_value']);
    expect(
      methodOptionParameters(entryOf('Expr.str.contains')).map((parameter) => parameter.name),
    ).toEqual(['pattern', 'literal']);
    expect(
      methodOptionParameters(entryOf('Expr.sort_by')).map((parameter) => parameter.name),
    ).toEqual(['by', 'more_by', 'descending', 'nulls_last', 'multithreaded', 'maintain_order']);
  });

  it('are none for a method that is not in the catalogue', () => {
    expect(methodOptionParameters(null)).toEqual([]);
  });
});

/** The names of the parameters that the list of the method `id` adds and takes away. */
function listed(id: string): string[] {
  return methodListParameters(entryOf(id)).map((parameter) => parameter.name);
}

describe('the parameters that the list of a method adds and takes away', () => {
  it('begin with the argument, where the method can be called without it', () => {
    expect(listed('Expr.str.strip_chars')).toEqual(['characters']);
    expect(listed('Expr.shift')).toEqual(['n', 'fill_value']);
  });

  it('are none that the method needs, which wait where the document does not hold them', () => {
    expect(listed('Expr.is_between')).toEqual(['closed']);
    expect(listed('Expr.str.contains')).toEqual(['literal']);
    expect(listed('Expr.sort_by')).toEqual([
      'more_by',
      'descending',
      'nulls_last',
      'multithreaded',
      'maintain_order',
    ]);
  });

  it('are none for a method that is not in the catalogue', () => {
    expect(methodListParameters(null)).toEqual([]);
  });
});

describe('the words drawn from what a parameter holds by default', () => {
  const descending = parameterOf('LazyFrame.sort', 'descending');

  it('is a Boolean’s word for a parameter whose default is a Boolean, and none for one that is not a word', () => {
    expect(defaultWordOf(descending)).toBe('false');
    expect(defaultWordOf({ ...descending, defaultSetting: null })).toBe('');
    expect(defaultWordOf({ ...descending, defaultSetting: { kind: 'word', value: 'max' } })).toBe(
      'max',
    );
    expect(
      defaultWordOf({ ...descending, defaultSetting: { kind: 'integer', value: 1, shown: '1' } }),
    ).toBe('');
  });

  it('joins the key and the value of pairs with = for keyword arguments and : for a dictionary', () => {
    expect(pairsJoiner({ ...descending, default: { kind: 'empty' } })).toBe('=');
    expect(pairsJoiner({ ...descending, default: { kind: 'pythonNone' } })).toBe(':');
  });
});

describe('a key that names what its expression gives', () => {
  it('is added by the call, whatever columns the table has', () => {
    for (const [entry, parameter] of [
      ['LazyFrame.select', 'named_exprs'],
      ['LazyFrame.with_columns_seq', 'named_exprs'],
      ['polars.struct', 'named_exprs'],
    ] as const) {
      expect(newColumnKeyOf({ entry, arguments: [] }, parameter), entry).toEqual({ added: true });
    }
  });
});

/** A `match_to_schema` whose `missing_columns` is `missing`, or is not given. */
const matched = (missing: string | null) => ({
  entry: 'LazyFrame.match_to_schema',
  arguments:
    missing === null
      ? []
      : [{ parameter: 'missing_columns', value: { kind: 'choice' as const, word: missing } }],
});

describe('a key of the schema of match_to_schema', () => {
  const schema = [{ name: 'region', dtype: 'String' }];
  it('may name a column the table lacks, which missing_columns insert adds', () => {
    expect(newColumnKeyOf(matched('insert'), 'schema')).toEqual({ added: true });
    expect(newColumnKeyOf(matched('raise'), 'schema')).toEqual({ added: false });
    expect(newColumnKeyOf(matched(null), 'schema')).toEqual({ added: false });
  });

  it('is the only key of a step that may, beside the names of what expressions give', () => {
    expect(newColumnKeyOf(matched('insert'), 'extra_columns')).toBeNull();
    expect(newColumnKeyOf({ entry: 'LazyFrame.cast', arguments: [] }, 'dtypes')).toBeNull();
    expect(newColumnKeyOf({ entry: 'LazyFrame.filter', arguments: [] }, 'constraints')).toBeNull();
  });

  it('offers what was typed where it names no column of the table', () => {
    const key = { added: false };
    expect(typedNewColumn(schema, 'area', key)).toBe('area');
    expect(typedNewColumn(schema, 'region', key)).toBeNull();
    expect(typedNewColumn(schema, '  ', key)).toBeNull();
    expect(typedNewColumn(schema, 'area', null)).toBeNull();
  });

  it('draws a column the table lacks as wrong unless the step adds it', () => {
    expect(isWrongColumn(schema, 'area', { added: true })).toBe(false);
    expect(isWrongColumn(schema, 'area', { added: false })).toBe(true);
    expect(isWrongColumn(schema, 'area', null)).toBe(true);
    expect(isWrongColumn(schema, 'region', null)).toBe(false);
    expect(isWrongColumn(schema, null, { added: true })).toBe(true);
    expect(isWrongColumn(schema, '', { added: true })).toBe(true);
  });
});
