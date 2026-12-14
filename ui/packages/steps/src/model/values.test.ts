import { describe, expect, it } from 'vitest';

import type { ArgumentView } from '@dageist/host';

import { LIST_ITEMS_SHOWN, NULL_DASH, cellText, shownOf, valuesLine } from './values';

describe('the values of a column as a line', () => {
  it('are the values the engine wrote, apart by commas', () => {
    expect(valuesLine({ shown: ['2026-03-03', '2026-03-05'], more: 0 })).toBe(
      '2026-03-03, 2026-03-05',
    );
  });

  it('write a null as a dash, since the engine writes no text for it', () => {
    expect(valuesLine({ shown: [null, '2', null], more: 0 })).toBe('—, 2, —');
  });

  it('end in an ellipsis where more values follow those shown', () => {
    expect(valuesLine({ shown: ['1', '2', '3', '4'], more: 3 })).toBe('1, 2, 3, 4, …');
  });

  it('are nothing where there are none', () => {
    expect(valuesLine({ shown: [], more: 0 })).toBe('');
  });
});

describe('a cell of the rows as text', () => {
  it('is the text the engine wrote, whatever it holds', () => {
    expect(cellText('2026-03-03')).toBe('2026-03-03');
    expect(cellText('')).toBe('');
  });

  it('is a dash for a null, since the engine writes no text for it', () => {
    expect(cellText(null)).toBe(NULL_DASH);
  });
});

describe('how what is typed in is shown', () => {
  it('is the words the engine wrote, between quotation marks for text', () => {
    expect(shownOf({ kind: 'integer', shown: '12' })).toEqual({ text: false, shown: '12' });
    expect(shownOf({ kind: 'float', shown: '1.5' })).toEqual({ text: false, shown: '1.5' });
    expect(shownOf({ kind: 'string', value: 'a b' })).toEqual({ text: true, shown: 'a b' });
    expect(shownOf({ kind: 'duration', text: '1mo' })).toEqual({ text: true, shown: '1mo' });
    expect(shownOf({ kind: 'pattern', text: 'a+' })).toEqual({ text: true, shown: 'a+' });
    expect(shownOf({ kind: 'path', text: 'a/b.csv' })).toEqual({ text: true, shown: 'a/b.csv' });
    expect(shownOf({ kind: 'timeZone', zone: 'UTC' })).toEqual({ text: true, shown: 'UTC' });
  });

  it('is nothing where nothing is held, a time zone is none, or the argument is not typed in', () => {
    expect(shownOf(undefined)).toBeNull();
    expect(shownOf({ kind: 'timeZone', zone: null })).toBeNull();
    expect(shownOf({ kind: 'columns', names: ['a'] })).toBeNull();
  });

  it('is the word the engine writes for a flag, in the colour of a value and not of a text', () => {
    expect(shownOf({ kind: 'flag', value: true })).toEqual({ text: false, shown: 'True' });
    expect(shownOf({ kind: 'flag', value: false })).toEqual({ text: false, shown: 'False' });
  });

  it('is nothing for a flag that is unset, which leaves the choice to Polars', () => {
    expect(shownOf({ kind: 'flag', value: null })).toBeNull();
  });
});

/** A whole number a list holds, as the engine wrote it. */
const whole = (shown: string): ArgumentView => ({ kind: 'integer', shown });

describe('how a list typed in is shown', () => {
  it('is its values apart by commas in square brackets, as the engine wrote each', () => {
    expect(shownOf({ kind: 'many', items: [whole('1'), whole('2'), whole('3')] })).toEqual({
      text: false,
      shown: '[1, 2, 3]',
    });
    expect(
      shownOf({
        kind: 'many',
        items: [
          { kind: 'float', shown: '2.0' },
          { kind: 'string', value: 'a b' },
          { kind: 'flag', value: false },
          { kind: 'flag', value: null },
        ],
      }),
    ).toEqual({ text: false, shown: '[2.0, "a b", False, None]' });
  });

  it('is two brackets for a list of nothing', () => {
    expect(shownOf({ kind: 'many', items: [] })).toEqual({ text: false, shown: '[]' });
  });

  it('keeps the first values of a long list and counts those that follow', () => {
    const items = ['1', '2', '3', '4', '5', '6', '7'].map(whole);
    expect(shownOf({ kind: 'many', items })).toEqual({
      text: false,
      shown: '[1, 2, 3, 4, 5, … 2 more]',
    });
    expect(shownOf({ kind: 'many', items: items.slice(0, LIST_ITEMS_SHOWN) })).toEqual({
      text: false,
      shown: '[1, 2, 3, 4, 5]',
    });
    expect(shownOf({ kind: 'many', items: [...items, whole('8')] })?.shown).toBe(
      '[1, 2, 3, 4, 5, … 3 more]',
    );
  });

  it('cuts a text of a list that is longer than a word, between its quotation marks', () => {
    const long = 'a'.repeat(40);
    expect(shownOf({ kind: 'many', items: [{ kind: 'string', value: long }] })?.shown).toBe(
      `["${'a'.repeat(24)}…"]`,
    );
  });

  it('is nothing where an item is more than a number, text or flag, or a list in a list', () => {
    expect(
      shownOf({ kind: 'many', items: [whole('1'), { kind: 'columns', names: ['a'] }] }),
    ).toBeNull();
    expect(shownOf({ kind: 'many', items: [{ kind: 'many', items: [] }] })).toBeNull();
  });
});
