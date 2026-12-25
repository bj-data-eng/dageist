import { describe, expect, it } from 'vitest';

import type { DtypeView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import { dtypeName, dtypeText, pickedDtype } from './dtypes';

const INT: DtypeView = { kind: 'simple', name: 'Int64' };
const PARIS: DtypeView = { kind: 'datetime', timeUnit: 'ms', timeZone: 'Europe/Paris' };
const LISTED = decodeCatalogue(catalogueFixture).listedDtypes;

/** The dtype that the engine lists by the name `name`. */
function listed(name: string): DtypeView {
  const found = LISTED.find((dtype) => dtypeName(dtype) === name);
  if (found === undefined) throw new Error(`the engine lists no ${name}`);
  return found;
}

describe('a dtype with its parameters', () => {
  it('is written as Python writes it', () => {
    expect(dtypeText(INT)).toBe('Int64');
    expect(dtypeText(PARIS)).toBe('Datetime("ms", "Europe/Paris")');
    expect(dtypeText({ kind: 'datetime', timeUnit: 'us', timeZone: null })).toBe(
      'Datetime("us", None)',
    );
    expect(dtypeText({ kind: 'duration', timeUnit: 'ns' })).toBe('Duration("ns")');
    expect(dtypeText({ kind: 'list', inner: { kind: 'list', inner: PARIS } })).toBe(
      'List(List(Datetime("ms", "Europe/Paris")))',
    );
  });
});

describe('the dtypes the engine lists', () => {
  it('have each a name of their own, which the list shows', () => {
    const names = LISTED.map(dtypeName);
    expect(new Set(names).size).toBe(names.length);
    expect(names).toEqual(expect.arrayContaining(['Int64', 'Datetime', 'Duration', 'List']));
  });
});

describe('a dtype picked from the list', () => {
  it('is as the engine lists it where none is held', () => {
    expect(pickedDtype(listed('Datetime'), null)).toEqual({
      kind: 'datetime',
      timeUnit: 'us',
      timeZone: null,
    });
    expect(pickedDtype(listed('List'), null)).toEqual({
      kind: 'list',
      inner: { kind: 'simple', name: 'String' },
    });
  });

  it('keeps the parameters that are held where its own name is picked', () => {
    expect(pickedDtype(listed('Datetime'), PARIS)).toEqual(PARIS);
    expect(pickedDtype(listed('List'), { kind: 'list', inner: INT })).toEqual({
      kind: 'list',
      inner: INT,
    });
  });

  it('makes a list of the dtype that is held', () => {
    expect(pickedDtype(listed('List'), PARIS)).toEqual({ kind: 'list', inner: PARIS });
  });

  it('takes the place of any other dtype', () => {
    expect(pickedDtype(listed('Int64'), { kind: 'list', inner: PARIS })).toEqual(INT);
    expect(pickedDtype(listed('Duration'), PARIS)).toEqual({ kind: 'duration', timeUnit: 'us' });
  });
});
