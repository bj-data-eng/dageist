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
  (properties, path) => ({
    name: readProperty(properties, path, 'name', readString),
    dtype: readProperty(properties, path, 'dtype', readString),
  }),
);

/** Reads what supplies an input to the node. */
export const readOrigin: Decode<OriginView> = readTagged<OriginView>('kind', {
  node: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'node',
      name: readProperty(properties, path, 'name', readString),
    }),
  },
  column: {
    properties: ['node', 'column'],
    read: (properties, path) => ({
      kind: 'column',
      node: readProperty(properties, path, 'node', readString),
      column: readProperty(properties, path, 'column', readString),
    }),
  },
  parameter: { properties: [], read: () => ({ kind: 'parameter' }) },
});

/** Reads the first values of a column or a list, and how many more follow them. */
export const readValues: Decode<ValuesView> = readRecord(['shown', 'more'], (properties, path) => ({
  shown: readProperty(properties, path, 'shown', readList(readNullable(readString))),
  more: readProperty(properties, path, 'more', readCount),
}));

const readSource: Decode<SourceView> = readRecord(
  ['name', 'from', 'columns'],
  (properties, path) => ({
    name: readProperty(properties, path, 'name', readString),
    from: readProperty(properties, path, 'from', readOrigin),
    columns: readProperty(properties, path, 'columns', readList(readNamedDtype)),
  }),
);

export const readInput: Decode<InputView> = readTagged<InputView>('kind', {
  table: {
    properties: ['name', 'from', 'columns'],
    read: (properties, path) => ({
      kind: 'table',
      name: readProperty(properties, path, 'name', readString),
      from: readProperty(properties, path, 'from', readOrigin),
      columns: readProperty(properties, path, 'columns', readList(readNamedDtype)),
    }),
  },
  value: {
    properties: ['name', 'from', 'dtype', 'value'],
    read: (properties, path) => ({
      kind: 'value',
      name: readProperty(properties, path, 'name', readString),
      from: readProperty(properties, path, 'from', readOrigin),
      dtype: readProperty(properties, path, 'dtype', readString),
      value: readProperty(properties, path, 'value', readNullable(readString)),
    }),
  },
  list: {
    properties: ['name', 'from', 'dtype', 'values'],
    read: (properties, path) => ({
      kind: 'list',
      name: readProperty(properties, path, 'name', readString),
      from: readProperty(properties, path, 'from', readOrigin),
      dtype: readProperty(properties, path, 'dtype', readString),
      values: readProperty(properties, path, 'values', readValues),
    }),
  },
});

const readNode: Decode<NodeView> = readRecord(['source', 'inputs'], (properties, path) => ({
  source: readProperty(properties, path, 'source', readNullable(readSource)),
  inputs: readProperty(properties, path, 'inputs', readList(readInput)),
}));

const readRows: Decode<RowsView> = readRecord(['columns', 'rows'], (properties, path) => {
  const columns = readProperty(properties, path, 'columns', readList(readNamedDtype));
  const rows = readProperty(properties, path, 'rows', readList(readList(readNullable(readString))));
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
