import { describe, expect, it } from 'vitest';

import type { ArgumentView, EditRequest } from '@dageist/host';

import { parameterSegment } from './doc';
import type { InsertsNamed } from './named';
import { calledBy, freeName, insertNamed, namedEntries, namesGiven } from './named';

const HOLE: ArgumentView = { kind: 'expression', root: { kind: 'hole' }, methods: [] };

/** The argument that holds an expression for each of `names`, none of which has a value yet. */
function pairs(...names: readonly string[]): ArgumentView {
  return {
    kind: 'pairs',
    pairs: names.map((name) => ({ key: { kind: 'columns', names: [name] }, value: HOLE })),
  };
}

describe('the named expressions of an argument', () => {
  it('are its pairs in their order, each with its name', () => {
    expect(namedEntries(pairs('total', 'share'))).toEqual([
      { name: 'total', value: HOLE },
      { name: 'share', value: HOLE },
    ]);
  });

  it('are none where the argument is not given or holds no pairs', () => {
    expect(namedEntries(undefined)).toEqual([]);
    expect(namedEntries(pairs())).toEqual([]);
  });
});

describe('what a named expression is called in a list', () => {
  it('is its name, or what it is with its index where it has none', () => {
    expect(calledBy(namedEntries(pairs('total', '', ' ')), 'new column')).toEqual([
      'total',
      'new column 2',
      'new column 3',
    ]);
  });
});

describe('the names given in a step', () => {
  it('are those of every parameter of its calls, so that a key and an aggregate do not share one', () => {
    const groupBy = {
      entry: 'LazyFrame.group_by',
      arguments: [
        { parameter: 'by', value: { kind: 'list' as const, items: [HOLE] } },
        { parameter: 'named_by', value: pairs('region') },
      ],
    };
    const agg = {
      entry: 'LazyGroupBy.agg',
      arguments: [{ parameter: 'named_aggs', value: pairs('total', 'share') }],
    };
    expect(namesGiven([groupBy, agg])).toEqual(['region', 'total', 'share']);
  });
});

describe('the name a new expression begins with', () => {
  it('is the base where it is free', () => {
    expect(freeName('new_column', ['total'])).toBe('new_column');
  });

  it('has the first number from 2 that is free where the base is taken', () => {
    expect(freeName('new_column', ['new_column'])).toBe('new_column_2');
    expect(freeName('new_column', ['new_column_2', 'new_column', 'new_column_4'])).toBe(
      'new_column_3',
    );
  });
});

describe('the edit that puts a named expression in a step', () => {
  const path = [parameterSegment('named_by')];
  const at = { stepIndex: 0, stepId: 'step', path };
  const make: InsertsNamed = {
    setArgument: (_path, value): EditRequest => ({ kind: 'setArgument', location: at, value }),
    insertPair: (_path, index, key, value): EditRequest => ({
      kind: 'insertPair',
      pairs: at,
      at: index,
      key,
      value,
    }),
  };
  const key = { kind: 'columns', names: ['region'] };
  const value = { kind: 'expression', expression: { kind: 'hole' } };

  it('makes the argument with it where the step does not hold the argument', () => {
    expect(insertNamed(make, path, undefined, 0, 'region')).toEqual({
      kind: 'setArgument',
      location: at,
      value: { kind: 'pairs', pairs: [{ key, value }] },
    });
  });

  it('puts it at the index among those the argument holds, or as the first of none', () => {
    expect(insertNamed(make, path, pairs('a', 'b'), 1, 'region')).toEqual({
      kind: 'insertPair',
      pairs: at,
      at: 1,
      key,
      value,
    });
    expect(insertNamed(make, path, pairs(), 0, 'region')).toMatchObject({
      kind: 'insertPair',
      at: 0,
    });
  });
});
