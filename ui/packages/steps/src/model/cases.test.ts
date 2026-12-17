import { describe, expect, it } from 'vitest';

import type { CallView } from '@dageist/host';

import { bare, calls, expressionFrom } from '../../test-support/expressions';
import { addedCase, casesOf, predicatesPathOf } from './cases';
import { methodSegment, parameterSegment, whenOf } from './doc';

/** A `when` whose methods are `entries`, and the layout the model reads from it. */
function layoutOf(entries: readonly string[]) {
  const when: CallView = { entry: 'polars.when', arguments: [] };
  const layout = whenOf(expressionFrom(calls(when), entries.map(bare)));
  if (layout === null) throw new Error('not a when');
  return layout;
}

const ONE = ['When.then', 'Then.otherwise'];
const THREE = [
  'When.then',
  'Then.when',
  'ChainedWhen.then',
  'ChainedThen.when',
  'ChainedWhen.then',
  'ChainedThen.otherwise',
];

describe('the cases of a when as they are drawn', () => {
  it('are one for a when with a then and an otherwise, which cannot be taken away', () => {
    expect(casesOf(layoutOf(ONE))).toEqual([{ whenIndex: null, thenIndex: 0, further: null }]);
  });

  it('are the first and each further case in order, each further case counted from the one after the first', () => {
    expect(casesOf(layoutOf(THREE))).toEqual([
      { whenIndex: null, thenIndex: 0, further: null },
      { whenIndex: 1, thenIndex: 2, further: 0 },
      { whenIndex: 3, thenIndex: 4, further: 1 },
    ]);
  });
});

describe('where the tests of a case are held', () => {
  const [first, second] = casesOf(layoutOf(THREE));
  const path = [parameterSegment('exprs'), { kind: 'item', index: 0 } as const];

  it('is the predicates of the when for the first case, and those of its method for any other', () => {
    if (first === undefined || second === undefined) throw new Error('no cases');
    expect(predicatesPathOf(path, first)).toEqual([
      ...path,
      { kind: 'root' },
      parameterSegment('predicates'),
    ]);
    expect(predicatesPathOf(path, second)).toEqual([
      ...path,
      methodSegment(1),
      parameterSegment('predicates'),
    ]);
  });
});

describe('where a case that is added lands', () => {
  it('is the first further case after the then of a when with one case, its test the method after that then', () => {
    expect(addedCase(layoutOf(ONE))).toEqual({ at: 0, whenIndex: 1 });
  });

  it('is after the last case, before the otherwise, whatever the number of cases', () => {
    expect(addedCase(layoutOf(THREE))).toEqual({ at: 2, whenIndex: 5 });
  });
});
