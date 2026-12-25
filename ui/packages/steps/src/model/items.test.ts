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

describe('the keys that an option holds one value for each of', () => {
  it('are named by the column of a key, or else by the index of the key', () => {
    const sort = callOf('LazyFrame.sort', { by: { kind: 'list', items: [QUANTITY, ABSOLUTE] } });
    expect(keyLabels(sort, 'by')).toEqual([
      { label: 'quantity', index: 0 },
      { label: 'key 2', index: 1 },
    ]);
  });

  it('are the columns of `set_sorted`, those of `more_columns` after that of `column`', () => {
    const sorted = callOf('LazyFrame.set_sorted', {
      column: columns('order_id'),
      more_columns: { kind: 'list', items: [columns('quantity')] },
    });
    expect(keyLabels(sorted, 'column')).toEqual([
      { label: 'order_id', index: 0 },
      { label: 'quantity', index: 1 },
    ]);
  });

  it('are the keys of a method, those of `more_by` after those of `by`', () => {
    const sorted = callOf('Expr.sort_by', {
      by: { kind: 'list', items: [QUANTITY, ABSOLUTE] },
      more_by: { kind: 'list', items: [NOT_PICKED, QUANTITY] },
    });
    expect(keyLabels(sorted, 'by')).toEqual([
      { label: 'quantity', index: 0 },
      { label: 'key 2', index: 1 },
      { label: 'quantity', index: 3 },
    ]);
  });

  it('leave out a key that is not picked, which the others are still counted with', () => {
    const sort = callOf('LazyFrame.sort', { by: { kind: 'list', items: [NOT_PICKED, QUANTITY] } });
    expect(keyLabels(sort, 'by')).toEqual([{ label: 'quantity', index: 1 }]);
  });

  it('are none where the parameter is not given', () => {
    expect(keyLabels(callOf('LazyFrame.sort', {}), 'by')).toEqual([]);
  });
});
