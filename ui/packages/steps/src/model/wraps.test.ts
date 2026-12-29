import { describe, expect, it } from 'vitest';

import type { InsertionPointView } from '@dageist/host';

import { methodSegment, parameterSegment, ROOT_SEGMENT } from './doc';
import { holdsValue, wrapPathOf, wrapRequest } from './wraps';

/** Where a method would be added after a column of integers in a select. */
const AFTER_INTEGERS: InsertionPointView = {
  context: { outer: 'select', nested: null },
  after: { kind: 'value', dtype: 'Int64', resultLength: 'frameLength' },
  scalarAtSchemaResolution: false,
};

const AT_ROOT: InsertionPointView = {
  context: { outer: 'select', nested: null },
  after: { kind: 'root' },
  scalarAtSchemaResolution: false,
};

const IN_CONDITION: InsertionPointView = {
  context: { outer: 'select', nested: null },
  after: { kind: 'condition', state: 'then' },
  scalarAtSchemaResolution: false,
};

describe('where an expression is wrapped', () => {
  const expression = [parameterSegment('exprs'), { kind: 'item', index: 0 } as const];

  it('is the root where the list of methods was opened before the first method', () => {
    expect(wrapPathOf(expression, 0)).toEqual([...expression, ROOT_SEGMENT]);
  });

  it('is the method before the index the list of methods was opened at', () => {
    // `quantity › mul unit_price`, with the list opened after `mul`, which is the first method.
    expect(wrapPathOf(expression, 1)).toEqual([...expression, methodSegment(0)]);
    expect(wrapPathOf(expression, 3)).toEqual([...expression, methodSegment(2)]);
  });
});

describe('whether an expression has a value to put in a function', () => {
  it('is so where the engine reported the dtype of the expression so far', () => {
    expect(holdsValue(AFTER_INTEGERS)).toBe(true);
  });

  it('is not so where no value is picked yet, in the middle of a condition, or where the engine reported none', () => {
    expect(holdsValue(AT_ROOT)).toBe(false);
    expect(holdsValue(IN_CONDITION)).toBe(false);
    expect(holdsValue(null)).toBe(false);
  });
});

describe('what is asked of the engine about the functions that may hold an expression', () => {
  it('is the context position of the expression so far as the engine reported it', () => {
    expect(wrapRequest(AFTER_INTEGERS)).toEqual({
      contextPositions: [{ kind: 'outer', name: 'select' }],
      after: { kind: 'value', dtype: 'Int64', resultLength: 'frameLength' },
      scalarAtSchemaResolution: false,
    });
  });

  it('is `null` where there is no value to put in a function', () => {
    expect(wrapRequest(AT_ROOT)).toBeNull();
    expect(wrapRequest(IN_CONDITION)).toBeNull();
    expect(wrapRequest(null)).toBeNull();
  });
});
