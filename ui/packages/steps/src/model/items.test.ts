import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView } from '@dageist/host';

import { HOLE_ROOT, bare, calls, col, expressionFrom } from '../../test-support/expressions';
import { keyLabels } from './items';

/** A call of `entry` that holds `given`, by parameter. */
function callOf(entry: string, given: Readonly<Record<string, ArgumentView>>): CallView {
  return {
    entry,
    arguments: Object.entries(given).map(([parameter, value]) => ({ parameter, value })),
  };
}

/** The columns `names`, as a call holds them. */
function columns(...names: string[]): ArgumentView {
  return { kind: 'columns', names };
}

const QUANTITY = expressionFrom(calls(col('quantity')));
const ABSOLUTE = expressionFrom(calls(col('order_id')), [bare('Expr.abs')]);
const NOT_PICKED = expressionFrom(HOLE_ROOT);

describe('the keys that an option of a step holds one value for each of', () => {
  it('are named by the column of a key, or else by the index of the key', () => {
    const sort = callOf('LazyFrame.sort', { by: { kind: 'list', items: [QUANTITY, ABSOLUTE] } });
    expect(keyLabels(sort, 'by')).toEqual(['quantity', 'key 2']);
  });

  it('are the columns of `set_sorted`, those of `more_columns` after that of `column`', () => {
    const sorted = callOf('LazyFrame.set_sorted', {
      column: columns('order_id'),
      more_columns: { kind: 'list', items: [columns('quantity')] },
    });
    expect(keyLabels(sorted, 'column')).toEqual(['order_id', 'quantity']);
  });

  it('leave out a key that is not picked, and are none where the parameter is not given', () => {
    const sort = callOf('LazyFrame.sort', { by: { kind: 'list', items: [NOT_PICKED, QUANTITY] } });
    expect(keyLabels(sort, 'by')).toEqual(['quantity']);
    expect(keyLabels(callOf('LazyFrame.sort', {}), 'by')).toEqual([]);
  });
});
