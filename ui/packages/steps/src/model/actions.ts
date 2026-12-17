/**
 * @file The edits that one action of the person is, where it is more than one. The host makes the
 * list whole or not at all, so what is decided here is only which edits make the action, and in
 * what order. Each takes the requests that build an edit, so that it is decided without a window.
 */

import type { EditRequest, ValueRequest } from '@dageist/host';

import type { Action } from '../editSession';
import type { Path } from './doc';
import { parameterSegment } from './doc';
import { columnArgument, listArgument } from './requests';

/** The way to make an edit that sets the argument at a path of a step. */
export interface SetsArgument {
  readonly setArgument: (path: Path, value: ValueRequest) => EditRequest;
}

/** The ways to make the edits that put a line into a list of conditions. */
export interface InsertsLine extends SetsArgument {
  readonly insertPredicate: (path: Path, at: number) => EditRequest;
  readonly insertGroup: (path: Path, at: number, entry: string) => EditRequest;
}

/**
 * Returns the edits of picking `table` for a join, whose keys belonged to the old table: the pick,
 * then, where the new table has a column, its first column as the right keys. `parameters` name
 * the join's parameters for the table and for the right keys.
 */
export function joinTableAction(
  make: SetsArgument,
  parameters: { readonly other: string; readonly rightOn: string },
  table: string,
  firstColumn: string | undefined,
): Action {
  const picking = make.setArgument([parameterSegment(parameters.other)], {
    kind: 'table',
    name: table,
  });
  return firstColumn === undefined
    ? [picking]
    : [
        picking,
        make.setArgument(
          [parameterSegment(parameters.rightOn)],
          listArgument([columnArgument(firstColumn)]),
        ),
      ];
}

/**
 * Returns the edits of adding a line at `at` to a list of conditions the document does not hold
 * yet: the list is made first, empty, and the line goes into it. The line is a test, or the group
 * `group` where there is one.
 */
export function lineIntoNewListAction(
  make: InsertsLine,
  list: Path,
  at: number,
  group: string | null,
): Action {
  return [
    make.setArgument(list, listArgument([])),
    group === null ? make.insertPredicate(list, at) : make.insertGroup(list, at, group),
  ];
}
