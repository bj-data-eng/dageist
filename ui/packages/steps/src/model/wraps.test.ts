import { describe, expect, it } from 'vitest';

import type { OfferPlaceView } from '@dageist/host';

import { linkSegment, parameterSegment, START_SEGMENT } from './doc';
import { holdsValue, wrapPlaceOf, wrapRequest } from './wraps';

/** Where a method would be added after a column of whole numbers in a select. */
const AFTER_NUMBERS: OfferPlaceView = {
  context: { outer: 'select', nested: null },
  after: { kind: 'value', dtype: 'Int64', shape: 'many' },
};

const AT_START: OfferPlaceView = {
  context: { outer: 'select', nested: null },
  after: { kind: 'start' },
};

const IN_CONDITION: OfferPlaceView = {
  context: { outer: 'select', nested: null },
  after: { kind: 'condition', state: 'then' },
};

describe('where a chain is wrapped', () => {
  const chain = [parameterSegment('exprs'), { kind: 'item', index: 0 } as const];

  it('is the start where the list of methods was opened before the first method', () => {
    expect(wrapPlaceOf(chain, 0)).toEqual([...chain, START_SEGMENT]);
  });

  it('is the link before the place the list of methods was opened at', () => {
    // `quantity › mul unit_price`, with the list opened after `mul`, which is the first link.
    expect(wrapPlaceOf(chain, 1)).toEqual([...chain, linkSegment(0)]);
    expect(wrapPlaceOf(chain, 3)).toEqual([...chain, linkSegment(2)]);
  });
});

describe('whether a chain has a value to put in a function', () => {
  it('is so where the engine reported the dtype of the chain so far', () => {
    expect(holdsValue(AFTER_NUMBERS)).toBe(true);
  });

  it('is not so where nothing is picked yet, in the middle of a condition, or where the engine reported nothing', () => {
    expect(holdsValue(AT_START)).toBe(false);
    expect(holdsValue(IN_CONDITION)).toBe(false);
    expect(holdsValue(null)).toBe(false);
  });
});

describe('what is asked of the engine about the functions that may hold a chain', () => {
  it('is the place of the chain so far as the engine reported it', () => {
    expect(wrapRequest(AFTER_NUMBERS)).toEqual({
      positions: [{ kind: 'outer', name: 'select' }],
      after: { kind: 'value', dtype: 'Int64', shape: 'many' },
    });
  });

  it('is nothing where there is no value to put in a function', () => {
    expect(wrapRequest(AT_START)).toBeNull();
    expect(wrapRequest(IN_CONDITION)).toBeNull();
    expect(wrapRequest(null)).toBeNull();
  });
});
