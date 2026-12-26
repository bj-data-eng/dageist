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
import { isRequired } from './controls';
import { listArgument } from './requests';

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

/** Returns `items` without the one at the index `at`. */
function without<Item>(items: readonly Item[], at: number): readonly Item[] {
  return items.filter((_, index) => index !== at);
}

/** Returns `items` with the one at the index `from` moved to the index `to`. */
function moved<Item>(items: readonly Item[], from: number, to: number): readonly Item[] {
  const after = [...items];
  after.splice(to, 0, ...after.splice(from, 1));
  return after;
}

/** Returns `names` after `change`. */
function changed(names: readonly string[], change: ColumnsChange): readonly string[] {
  switch (change.change) {
    case 'add':
      return [...names, change.name];
    case 'remove':
      return without(names, change.at);
    case 'move':
      return moved(names, change.from, change.to);
    default:
      return change satisfies never;
  }
}

/** A parameter that holds a Boolean for each column, which goes with its column. */
export interface ColumnFollower {
  readonly parameter: string;
  /** The index of the value of the first column. */
  readonly at: number;
  /** All its values, those of the columns of other parameters among them. */
  readonly values: ReadonlyArray<boolean | null>;
}

/**
 * Returns where the values of the columns of `name` begin among those for each item of `of`, or
 * `null` where they are not among them. The columns of `more_columns` come after those of `column`,
 * as `keyLabels` lists them.
 */
function firstValueOf(call: CallView, name: string, of: string): number | null {
  if (name === of) return 0;
  return name === 'more_columns' ? columnsHeld(namedArgumentOf(call, of)).length : null;
}

/**
 * Returns the parameters of `call`, of the entry `entry`, that hold a Boolean for each column of
 * its parameter `name`. One that holds one Boolean for all of them is not among them, be it alone or
 * in a list.
 */
export function columnFollowers(
  entry: EntryView,
  call: CallView,
  name: string,
): readonly ColumnFollower[] {
  return entry.parameters.flatMap(({ name: parameter, shape }) => {
    if (shape.shape !== 'perItem') return [];
    const at = firstValueOf(call, name, shape.of);
    const held = namedArgumentOf(call, parameter);
    if (at === null || held?.kind !== 'list' || held.items.length === 1) return [];
    const values = held.items.flatMap((item) => (item.kind === 'boolean' ? [item.value] : []));
    return values.length === held.items.length ? [{ parameter, at, values }] : [];
  });
}

/**
 * Returns the values of `follower` after `change`. A list that ends before a column that goes away
 * or moves stays as it is, as the engine leaves it.
 */
function valuesAfter(
  { at, values }: ColumnFollower,
  change: Exclude<ColumnsChange, { readonly change: 'add' }>,
): ReadonlyArray<boolean | null> {
  if (change.change === 'remove') return without(values, at + change.at);
  const [from, to] = [at + change.from, at + change.to];
  return Math.max(from, to) < values.length ? moved(values, from, to) : values;
}

/** The ways to make the edits that change the columns of a parameter. */
export interface ChangesColumns {
  readonly setArgument: (path: Path, value: ValueRequest) => EditRequest;
  readonly insertItem: (path: Path, at: number, item: ValueRequest) => EditRequest;
  readonly removeItem: (path: Path) => EditRequest;
  readonly moveItem: (path: Path, to: number) => EditRequest;
  readonly clearArgument: (path: Path) => EditRequest;
}

/**
 * Returns whether `parameter` is not given once it holds nothing: it is an option. An empty list is
 * a value of its own there, such as an `on` of `unpivot` that names no column. A parameter that must
 * be given keeps its empty list, and a starred one that is empty is one that is not given.
 */
export function goesAwayEmpty(parameter: ParameterView): boolean {
  return !isRequired(parameter) && parameter.default.kind !== 'empty';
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
 * or moves. An argument that is set as a whole does not say which of its columns went away or moved,
 * so the values of `followers` are changed with it in the same action.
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
  const held = columnsHeld(argument);
  // The engine takes the values for each item away with the items of an argument that is cleared.
  if (change.change === 'remove' && held.length === 1 && goesAwayEmpty(parameter)) {
    return [make.clearArgument(path)];
  }
  // Where each item of a list is one column, the change is the edit of an item.
  if (
    parameter.shape.shape === 'many' &&
    argument?.kind === 'list' &&
    argument.items.every((item) => item.kind === 'columns' && item.names.length === 1)
  ) {
    switch (change.change) {
      case 'add':
        return [make.insertItem(path, held.length, column(change.name))];
      case 'remove':
        return [make.removeItem(under(path, itemSegment(change.at)))];
      case 'move':
        return [make.moveItem(under(path, itemSegment(change.from)), change.to)];
      default:
        return change satisfies never;
    }
  }
  const names = changed(held, change);
  const set = make.setArgument(
    path,
    parameter.shape.shape === 'many' ? listArgument(names.map(column)) : { kind: 'columns', names },
  );
  // The engine gives a column that is added the default value of each follower.
  if (change.change === 'add') return [set];
  return [
    set,
    ...followers.map((follower) =>
      make.setArgument(
        under(callPath, parameterSegment(follower.parameter)),
        listArgument(
          valuesAfter(follower, change).map((value): ValueRequest => ({ kind: 'boolean', value })),
        ),
      ),
    ),
  ];
}
