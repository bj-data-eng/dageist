import { describe, expect, it } from 'vitest';

import type { ArgumentView } from '@dageist/host';

import { LIST_ITEMS_SHOWN, NULL_DASH, booleanWord, cellText, shownOf, valuesLine } from './values';

describe('the values of a column as a line', () => {
  it('are the values the engine wrote, apart by commas', () => {
    expect(valuesLine({ shown: ['2026-03-03', '2026-03-05'], more: 0 })).toBe(
      '2026-03-03, 2026-03-05',
    );
  });

  it('write a null as a dash, since the engine writes no string for it', () => {
    expect(valuesLine({ shown: [null, '2', null], more: 0 })).toBe('—, 2, —');
  });

  it('end in an ellipsis where more values follow those shown', () => {
    expect(valuesLine({ shown: ['1', '2', '3', '4'], more: 3 })).toBe('1, 2, 3, 4, …');
  });

  it('are an empty string where there are none', () => {
    expect(valuesLine({ shown: [], more: 0 })).toBe('');
  });
});

describe('a cell of the rows as a string', () => {
  it('is the string the engine wrote, whatever it holds', () => {
    expect(cellText('2026-03-03')).toBe('2026-03-03');
    expect(cellText('')).toBe('');
  });

  it('is a dash for a null, since the engine writes no string for it', () => {
    expect(cellText(null)).toBe(NULL_DASH);
  });
});

describe('the word of a Boolean', () => {
  it('is that of Python', () => {
    expect(booleanWord(true)).toBe('True');
    expect(booleanWord(false)).toBe('False');
  });
});

describe('how a literal is shown', () => {
  it('is the words the engine wrote, between quotation marks for a string', () => {
    expect(shownOf({ kind: 'integer', shown: '12' })).toEqual({ isString: false, shown: '12' });
    expect(shownOf({ kind: 'float', shown: '1.5' })).toEqual({ isString: false, shown: '1.5' });
    expect(shownOf({ kind: 'string', value: 'a b' })).toEqual({ isString: true, shown: 'a b' });
    expect(shownOf({ kind: 'duration', value: '1mo' })).toEqual({ isString: true, shown: '1mo' });
    expect(shownOf({ kind: 'pattern', value: 'a+' })).toEqual({ isString: true, shown: 'a+' });
    expect(shownOf({ kind: 'path', value: 'a/b.csv' })).toEqual({
      isString: true,
      shown: 'a/b.csv',
    });
    expect(shownOf({ kind: 'timeZone', zone: 'UTC' })).toEqual({ isString: true, shown: 'UTC' });
  });

  it('is null where no argument is held, a time zone is `None`, or the argument is not a literal', () => {
    expect(shownOf(undefined)).toBeNull();
    expect(shownOf({ kind: 'timeZone', zone: null })).toBeNull();
    expect(shownOf({ kind: 'columns', names: ['a'] })).toBeNull();
  });

  it('is the word the engine writes for a Boolean, in the colour of a value and not of a string', () => {
    expect(shownOf({ kind: 'boolean', value: true })).toEqual({ isString: false, shown: 'True' });
    expect(shownOf({ kind: 'boolean', value: false })).toEqual({ isString: false, shown: 'False' });
  });

  it('is null for a Boolean that is unset, which leaves the choice to Polars', () => {
    expect(shownOf({ kind: 'boolean', value: null })).toBeNull();
  });
});

/** An integer a list holds, as the engine wrote it. */
const integer = (shown: string): ArgumentView => ({ kind: 'integer', shown });

describe('how a list literal is shown', () => {
  it('is its values apart by commas in square brackets, as the engine wrote each', () => {
    expect(shownOf({ kind: 'list', items: [integer('1'), integer('2'), integer('3')] })).toEqual({
      isString: false,
      shown: '[1, 2, 3]',
    });
    expect(
      shownOf({
        kind: 'list',
        items: [
          { kind: 'float', shown: '2.0' },
          { kind: 'string', value: 'a b' },
          { kind: 'boolean', value: false },
          { kind: 'boolean', value: null },
        ],
      }),
    ).toEqual({ isString: false, shown: '[2.0, "a b", False, None]' });
  });

  it('is two brackets for an empty list', () => {
    expect(shownOf({ kind: 'list', items: [] })).toEqual({ isString: false, shown: '[]' });
  });

  it('keeps the first values of a long list and counts those that follow', () => {
    const items = ['1', '2', '3', '4', '5', '6', '7'].map(integer);
    expect(shownOf({ kind: 'list', items })).toEqual({
      isString: false,
      shown: '[1, 2, 3, 4, 5, … 2 more]',
    });
    expect(shownOf({ kind: 'list', items: items.slice(0, LIST_ITEMS_SHOWN) })).toEqual({
      isString: false,
      shown: '[1, 2, 3, 4, 5]',
    });
    expect(shownOf({ kind: 'list', items: [...items, integer('8')] })?.shown).toBe(
      '[1, 2, 3, 4, 5, … 3 more]',
    );
  });

  it('truncates a string of a list that is longer than a word, between its quotation marks', () => {
    const long = 'a'.repeat(40);
    expect(shownOf({ kind: 'list', items: [{ kind: 'string', value: long }] })?.shown).toBe(
      `["${'a'.repeat(24)}…"]`,
    );
  });

  it('is null where an item is more than a numeric, string or Boolean literal, or a list in a list', () => {
    expect(
      shownOf({ kind: 'list', items: [integer('1'), { kind: 'columns', names: ['a'] }] }),
    ).toBeNull();
    expect(shownOf({ kind: 'list', items: [{ kind: 'list', items: [] }] })).toBeNull();
  });
});
