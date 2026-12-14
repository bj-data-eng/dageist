import { describe, expect, it } from 'vitest';

import type { ArgumentView, ParameterView } from '@dageist/host';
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

const dtype = (name: string): ArgumentView => ({ kind: 'dtype', name });
const column = (name: string): ArgumentView => ({ kind: 'columns', names: [name] });
const pairs = (...entries: Array<[string, string]>): ArgumentView => ({
  kind: 'pairs',
  entries: entries.map(([name, held]) => ({ key: column(name), value: dtype(held) })),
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
  it('is one dtype where the argument is a dtype, and pairs for pairs or for nothing', () => {
    expect(formOf(dtype('Float64'))).toBe('one');
    expect(formOf(pairs(['amount', 'Float64']))).toBe('pairs');
    expect(formOf({ kind: 'pairs', entries: [] })).toBe('pairs');
    expect(formOf(undefined)).toBe('pairs');
  });

  it('is named by the columns it applies to', () => {
    expect(formName('one')).toBe('every column');
    expect(formName('pairs')).toBe('each column');
  });
});

describe('what turns one form into the other', () => {
  const listed = ['String', 'Int64', 'Float64'];

  it('starts one dtype for every column with the dtype of the first entry', () => {
    const [toOne, toPairs] = formChoices(pairs(['id', 'Int64'], ['amount', 'Float64']), listed);
    expect(toOne).toMatchObject({
      form: 'one',
      label: 'every column, one dtype',
      held: false,
      request: { kind: 'dtype', name: 'Int64' },
      reason: null,
    });
    expect(toPairs).toMatchObject({
      form: 'pairs',
      label: 'each column on its own',
      held: true,
    });
  });

  it('starts one dtype for every column with String when no entry holds one, wherever the engine lists it', () => {
    const first = ['Boolean', 'Int64', 'String'];
    expect(formChoices({ kind: 'pairs', entries: [] }, first)[0]?.request).toEqual({
      kind: 'dtype',
      name: 'String',
    });
    expect(formChoices(undefined, listed)[0]?.request).toEqual({ kind: 'dtype', name: 'String' });
  });

  it('starts one dtype with the first the engine lists where it does not list String', () => {
    expect(formChoices(undefined, ['Boolean', 'Int64'])[0]?.request).toEqual({
      kind: 'dtype',
      name: 'Boolean',
    });
  });

  it('cannot start one dtype where the engine lists none', () => {
    expect(formChoices(undefined, [])[0]).toMatchObject({
      request: null,
      reason: 'the engine lists no dtype',
    });
  });

  it('starts pairs from one dtype with no entries, and holds the dtype as the form now', () => {
    const [toOne, toPairs] = formChoices(dtype('Float64'), listed);
    expect(toOne).toMatchObject({ held: true, request: { kind: 'dtype', name: 'Float64' } });
    expect(toPairs).toMatchObject({ held: false, request: { kind: 'pairs', entries: [] } });
  });
});
