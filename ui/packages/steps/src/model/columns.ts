/**
 * @file The columns that a parameter holds, and the edit that changes them. A parameter holds them
 * as the names of one argument, as `on` of `unpivot` does, or as a list with an argument for each,
 * as `columns` of `drop` does, whose arguments can hold several names too.
 */

import type {
  ArgumentView,
  CallView,
  EditRequest,
  EntryView,
  ParameterView,
  ValueRequest,
} from '@dageist/host';

import type { Action } from '../editSession';
import type { Path } from './doc';
import { itemSegment, namedArgumentOf, parameterSegment, under } from './doc';
import { booleanArgument, listArgument } from './requests';

/** Returns the names of the columns that `argument` holds, in their order. */
export function columnsHeld(argument: ArgumentView | undefined): readonly string[] {
  switch (argument?.kind) {
    case 'columns':
      return argument.names;
    case 'list':
      return argument.items.flatMap(columnsHeld);
    default:
      return [];
  }
}

/** A change of the columns that a parameter holds. */
export type ColumnsChange =
  /** The column `name` goes after the others. */
  | { readonly change: 'add'; readonly name: string }
  /** The column at the index `at` goes away. */
  | { readonly change: 'remove'; readonly at: number }
  /** The column at the index `from` goes to the index `to`. */
  | { readonly change: 'move'; readonly from: number; readonly to: number };

/** Returns `items` after `change`, which adds `added`. */
function changed<Item>(items: readonly Item[], change: ColumnsChange, added: Item): Item[] {
  const after = [...items];
  switch (change.change) {
    case 'add':
      after.push(added);
      break;
    case 'remove':
      after.splice(change.at, 1);
      break;
    case 'move':
      after.splice(change.to, 0, ...after.splice(change.from, 1));
      break;
    default:
      change satisfies never;
  }
  return after;
}

/** A parameter that holds a Boolean for each column of another. */
export interface ColumnFollower {
  readonly parameter: string;
  readonly values: readonly boolean[];
}

/**
 * Returns the parameters of `call`, of the entry `entry`, that hold a Boolean for each column of
 * its parameter `of`. One that holds one Boolean for all of them is not among them.
 */
export function columnFollowers(
  entry: EntryView,
  call: CallView,
  of: string,
): readonly ColumnFollower[] {
  return entry.parameters.flatMap(({ name, shape }) => {
    const held = namedArgumentOf(call, name);
    if (shape.shape !== 'perItem' || shape.of !== of || held?.kind !== 'list') return [];
    const values = held.items.flatMap((item) =>
      item.kind === 'boolean' && item.value !== null ? [item.value] : [],
    );
    return values.length === held.items.length ? [{ parameter: name, values }] : [];
  });
}

/** The ways to make the edits that change the columns of a parameter. */
export interface ChangesColumns {
  readonly setArgument: (path: Path, value: ValueRequest) => EditRequest;
  readonly insertItem: (path: Path, at: number, item: ValueRequest) => EditRequest;
  readonly removeItem: (path: Path) => EditRequest;
  readonly moveItem: (path: Path, to: number) => EditRequest;
}

/** Returns the column `name` as an argument. */
function column(name: string): ValueRequest {
  return { kind: 'columns', names: [name] };
}

/**
 * Returns the edits that make `change` in `parameter` of the call at `callPath`, which holds
 * `argument`.
 *
 * The engine keeps the values for each item with the items that an edit of a list inserts, removes
 * or moves. Names in one argument are set as a whole, which does not say which of them went away or
 * moved, so the values of `followers` are changed with them in the same action.
 */
export function columnsAction(
  make: ChangesColumns,
  callPath: Path,
  parameter: ParameterView,
  argument: ArgumentView | undefined,
  followers: readonly ColumnFollower[],
  change: ColumnsChange,
): Action {
  const path = under(callPath, parameterSegment(parameter.name));
  const added = change.change === 'add' ? change.name : '';
  const names = changed(columnsHeld(argument), change, added);
  if (parameter.shape.shape !== 'many') {
    const set = make.setArgument(path, { kind: 'columns', names });
    // The engine gives a column that is added the value that the parameter has by default.
    if (change.change === 'add') return [set];
    return [
      set,
      ...followers.map((follower) =>
        make.setArgument(
          under(callPath, parameterSegment(follower.parameter)),
          listArgument(changed(follower.values, change, false).map(booleanArgument)),
        ),
      ),
    ];
  }
  // An item that holds several names is no one column, so the list is made again, one name in each.
  const one = argument?.kind === 'list' && argument.items.length === columnsHeld(argument).length;
  if (!one) return [make.setArgument(path, listArgument(names.map(column)))];
  switch (change.change) {
    case 'add':
      return [make.insertItem(path, argument.items.length, column(change.name))];
    case 'remove':
      return [make.removeItem(under(path, itemSegment(change.at)))];
    case 'move':
      return [make.moveItem(under(path, itemSegment(change.from)), change.to)];
    default:
      return change satisfies never;
  }
}
