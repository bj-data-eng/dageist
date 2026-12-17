/**
 * @file Reads what the host sends of a node: what is connected to it, and the
 * rows after one of its steps. See `NodeView` and `RowsView` in the contract.
 */

import type {
  NamedDtypeView,
  InputView,
  NodeView,
  OriginView,
  RowsView,
  SourceView,
  ValuesView,
} from './contract';
import type { Decode } from './decode';
import {
  DecodeError,
  ROOT,
  readProperty,
  readList,
  readNullable,
  readRecord,
  readCount,
  readString,
  readTagged,
} from './decode';

/** Reads a column and the short name of its dtype. */
export const readNamedDtype: Decode<NamedDtypeView> = readRecord(
  ['name', 'dtype'],
  (fields, path) => ({
    name: readProperty(fields, path, 'name', readString),
    dtype: readProperty(fields, path, 'dtype', readString),
  }),
);

/** Reads what supplies an input to the node. */
export const readOrigin: Decode<OriginView> = readTagged<OriginView>('kind', {
  node: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'node',
      name: readProperty(fields, path, 'name', readString),
    }),
  },
  column: {
    fields: ['node', 'column'],
    read: (fields, path) => ({
      kind: 'column',
      node: readProperty(fields, path, 'node', readString),
      column: readProperty(fields, path, 'column', readString),
    }),
  },
  parameter: { fields: [], read: () => ({ kind: 'parameter' }) },
});

/** Reads the first values of a column or a list, and how many more follow them. */
export const readValues: Decode<ValuesView> = readRecord(['shown', 'more'], (fields, path) => ({
  shown: readProperty(fields, path, 'shown', readList(readNullable(readString))),
  more: readProperty(fields, path, 'more', readCount),
}));

const readSource: Decode<SourceView> = readRecord(['name', 'from', 'columns'], (fields, path) => ({
  name: readProperty(fields, path, 'name', readString),
  from: readProperty(fields, path, 'from', readOrigin),
  columns: readProperty(fields, path, 'columns', readList(readNamedDtype)),
}));

export const readInput: Decode<InputView> = readTagged<InputView>('kind', {
  table: {
    fields: ['name', 'from', 'columns'],
    read: (fields, path) => ({
      kind: 'table',
      name: readProperty(fields, path, 'name', readString),
      from: readProperty(fields, path, 'from', readOrigin),
      columns: readProperty(fields, path, 'columns', readList(readNamedDtype)),
    }),
  },
  value: {
    fields: ['name', 'from', 'dtype', 'value'],
    read: (fields, path) => ({
      kind: 'value',
      name: readProperty(fields, path, 'name', readString),
      from: readProperty(fields, path, 'from', readOrigin),
      dtype: readProperty(fields, path, 'dtype', readString),
      value: readProperty(fields, path, 'value', readNullable(readString)),
    }),
  },
  list: {
    fields: ['name', 'from', 'dtype', 'values'],
    read: (fields, path) => ({
      kind: 'list',
      name: readProperty(fields, path, 'name', readString),
      from: readProperty(fields, path, 'from', readOrigin),
      dtype: readProperty(fields, path, 'dtype', readString),
      values: readProperty(fields, path, 'values', readValues),
    }),
  },
});

const readNode: Decode<NodeView> = readRecord(['source', 'inputs'], (fields, path) => ({
  source: readProperty(fields, path, 'source', readSource),
  inputs: readProperty(fields, path, 'inputs', readList(readInput)),
}));

const readRows: Decode<RowsView> = readRecord(['columns', 'rows'], (fields, path) => {
  const columns = readProperty(fields, path, 'columns', readList(readNamedDtype));
  const rows = readProperty(fields, path, 'rows', readList(readList(readNullable(readString))));
  rows.forEach((row, index) => {
    if (row.length !== columns.length) {
      throw new DecodeError(
        `${path}.rows[${String(index)}]`,
        `must have a cell for each of the ${String(columns.length)} columns, not ${String(row.length)}`,
      );
    }
  });
  return { columns, rows };
});

/**
 * Reads what the host's `node_inputs` command sent.
 *
 * @throws {DecodeError} When it is not a node's inputs, saying where and why.
 */
export function decodeNode(value: unknown): NodeView {
  return readNode(value, ROOT);
}

/**
 * Reads what the host's `rows_after_step` command sent.
 *
 * @throws {DecodeError} When it is not rows, or a row lacks a cell for a column,
 *   saying where and why.
 */
export function decodeRows(value: unknown): RowsView {
  return readRows(value, ROOT);
}
