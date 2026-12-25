import { describe, expect, it } from 'vitest';

import type { ArgumentView, DtypeView, ParameterView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import { formChoices, formName, formOf, takesBothForms } from './forms';

const catalogue = decodeCatalogue(catalogueFixture);

/** The parameter `name` of the entry `id`. */
function parameterOf(id: string, name: string): ParameterView {
  const found = catalogue.entries
    .find((entry) => entry.id === id)
    ?.parameters.find((parameter) => parameter.name === name);
  if (found === undefined) throw new Error(`no parameter ${name} of ${id}`);
  return found;
}

const simple = (name: string): DtypeView => ({ kind: 'simple', name });
const dtype = (name: string): ArgumentView => ({ kind: 'dtype', dtype: simple(name) });
const column = (name: string): ArgumentView => ({ kind: 'columns', names: [name] });
const pairs = (...entries: Array<[string, string]>): ArgumentView => ({
  kind: 'pairs',
  pairs: entries.map(([name, held]) => ({ key: column(name), value: dtype(held) })),
});

describe('which parameters take both forms', () => {
  it('is so for the dtypes of a cast and for no other pairs', () => {
    expect(takesBothForms(parameterOf('LazyFrame.cast', 'dtypes'))).toBe(true);
    expect(takesBothForms(parameterOf('LazyFrame.rename', 'mapping'))).toBe(false);
    expect(takesBothForms(parameterOf('LazyFrame.with_columns', 'named_exprs'))).toBe(false);
    expect(takesBothForms(parameterOf('LazyFrame.cast', 'strict'))).toBe(false);
  });
});

describe('which form a document holds', () => {
  it('is one dtype where the argument is a dtype, and pairs for pairs or for no argument', () => {
    expect(formOf(dtype('Float64'))).toBe('one');
    expect(formOf(pairs(['amount', 'Float64']))).toBe('pairs');
    expect(formOf({ kind: 'pairs', pairs: [] })).toBe('pairs');
    expect(formOf(undefined)).toBe('pairs');
  });

  it('is named by the columns it applies to', () => {
    expect(formName('one')).toBe('every column');
    expect(formName('pairs')).toBe('each column');
  });
});

describe('what turns one form into the other', () => {
  const listed = ['String', 'Int64', 'Float64'].map(simple);

  it('makes one dtype for every column from the dtype of the first entry', () => {
    const [toOne, toPairs] = formChoices(pairs(['id', 'Int64'], ['amount', 'Float64']), listed);
    expect(toOne).toMatchObject({
      form: 'one',
      label: 'every column, one dtype',
      held: false,
      request: { kind: 'dtype', dtype: simple('Int64') },
      reason: null,
    });
    expect(toPairs).toMatchObject({
      form: 'pairs',
      label: 'each column on its own',
      held: true,
    });
  });

  it('makes one dtype for every column of String when no entry holds one, wherever the engine lists it', () => {
    const first = ['Boolean', 'Int64', 'String'].map(simple);
    expect(formChoices({ kind: 'pairs', pairs: [] }, first)[0]?.request).toEqual({
      kind: 'dtype',
      dtype: simple('String'),
    });
    expect(formChoices(undefined, listed)[0]?.request).toEqual({
      kind: 'dtype',
      dtype: simple('String'),
    });
  });

  it('makes one dtype of the first the engine lists where it does not list String', () => {
    expect(formChoices(undefined, ['Boolean', 'Int64'].map(simple))[0]?.request).toEqual({
      kind: 'dtype',
      dtype: simple('Boolean'),
    });
  });

  it('cannot make one dtype where the engine lists none', () => {
    expect(formChoices(undefined, [])[0]).toMatchObject({
      request: null,
      reason: 'the engine lists no dtype',
    });
  });

  it('makes pairs from one dtype with no entries, and holds the dtype as the form now', () => {
    const [toOne, toPairs] = formChoices(dtype('Float64'), listed);
    expect(toOne).toMatchObject({
      held: true,
      request: { kind: 'dtype', dtype: simple('Float64') },
    });
    expect(toPairs).toMatchObject({ held: false, request: { kind: 'pairs', pairs: [] } });
  });
});
