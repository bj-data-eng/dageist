import { describe, expect, it } from 'vitest';

import type { EditRequest, ValueRequest } from '@dageist/host';

import type { Path } from './doc';
import { parameterSegment } from './doc';
import type { InsertsLine } from './actions';
import { columnArgument, listArgument } from './requests';
import { joinTableAction, lineIntoNewListAction } from './actions';

/** Requests that only say what they are, with the path they are made at as the location. */
const make: InsertsLine = {
  setArgument: (path: Path, value: ValueRequest): EditRequest => ({
    kind: 'setArgument',
    location: { stepIndex: 0, stepId: 'step', path },
    value,
  }),
  insertPredicate: (path: Path, at: number): EditRequest => ({
    kind: 'insertPredicate',
    list: { stepIndex: 0, stepId: 'step', path },
    at,
  }),
  insertGroup: (path: Path, at: number, entry: string): EditRequest => ({
    kind: 'insertGroup',
    list: { stepIndex: 0, stepId: 'step', path },
    at,
    entry,
  }),
};

const JOIN = { other: 'other', rightOn: 'right_on' };

describe('picking the table of a join', () => {
  it('is the pick and the new table first column as the right keys, in that order', () => {
    expect(joinTableAction(make, JOIN, 'customers', 'customer_id')).toEqual([
      make.setArgument([parameterSegment('other')], { kind: 'table', name: 'customers' }),
      make.setArgument(
        [parameterSegment('right_on')],
        listArgument([columnArgument('customer_id')]),
      ),
    ]);
  });

  it('is the pick alone where the new table has no column to begin the keys from', () => {
    expect(joinTableAction(make, JOIN, 'customers', undefined)).toEqual([
      make.setArgument([parameterSegment('other')], { kind: 'table', name: 'customers' }),
    ]);
  });
});

describe('adding a line to a list of conditions the document does not hold yet', () => {
  const list = [parameterSegment('predicates')];

  it('makes the list empty and then puts a test into it', () => {
    const action = lineIntoNewListAction(make, list, 0, null);
    expect(action).toHaveLength(2);
    expect(action[0]).toMatchObject({ kind: 'setArgument', location: { path: list } });
    expect(action[1]).toEqual(make.insertPredicate(list, 0));
  });

  it('puts a group into it where the line is a group', () => {
    const action = lineIntoNewListAction(make, list, 1, 'polars.any_horizontal');
    expect(action[1]).toEqual(make.insertGroup(list, 1, 'polars.any_horizontal'));
  });
});
