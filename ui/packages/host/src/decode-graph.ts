/**
 * @file Reads what the host sends of the graph: the graph view the canvas draws, the answer to
 * an edit of it, the layout's revision after the bounds of a box are set, and the file a dialog chose. See
 * `GraphView`, `GraphEditAnswerView`, `LayoutRevisionView` and `FileView` in the contract.
 */

import type {
  FileView,
  GraphFeedView,
  BoundsView,
  GraphEditAnswerView,
  GraphParameterView,
  GraphView,
  NodeBoxView,
  LayoutRevisionView,
  ReferenceView,
  SlotStateView,
  SlotView,
} from './contract';
import type { Decode } from './decode';
import {
  ROOT,
  readCount,
  readProperty,
  readInteger,
  readList,
  readNullable,
  readRecord,
  readString,
  readTagged,
  readWord,
} from './decode';
import { readNamedDtype } from './decode-node';

const readSlot: Decode<SlotView> = readTagged<SlotView>('kind', {
  table: { fields: [], read: () => ({ kind: 'table' }) },
  input: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'input',
      name: readProperty(fields, path, 'name', readString),
    }),
  },
  written: { fields: [], read: () => ({ kind: 'written' }) },
});

const readReference: Decode<ReferenceView> = readTagged<ReferenceView>('kind', {
  table: {
    fields: ['node'],
    read: (fields, path) => ({
      kind: 'table',
      node: readProperty(fields, path, 'node', readString),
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
  parameter: {
    fields: ['node', 'name'],
    read: (fields, path) => ({
      kind: 'parameter',
      node: readProperty(fields, path, 'node', readString),
      name: readProperty(fields, path, 'name', readString),
    }),
  },
});

const readFeed: Decode<GraphFeedView> = readTagged<GraphFeedView>('kind', {
  table: {
    fields: ['node'],
    read: (fields, path) => ({
      kind: 'table',
      node: readProperty(fields, path, 'node', readString),
    }),
  },
  parameter: {
    fields: ['node', 'name'],
    read: (fields, path) => ({
      kind: 'parameter',
      node: readProperty(fields, path, 'node', readString),
      name: readProperty(fields, path, 'name', readString),
    }),
  },
});

const readSlotState: Decode<SlotStateView> = readRecord(
  ['slot', 'takes', 'from', 'feeds'],
  (fields, path) => ({
    slot: readProperty(fields, path, 'slot', readSlot),
    takes: readProperty(fields, path, 'takes', readWord(['table', 'value', 'list'] as const)),
    from: readProperty(fields, path, 'from', readNullable(readReference)),
    feeds: readProperty(fields, path, 'feeds', readList(readFeed)),
  }),
);

const readFile: Decode<FileView> = readRecord(['path', 'format'], (fields, path) => ({
  path: readProperty(fields, path, 'path', readString),
  format: readProperty(fields, path, 'format', readWord(['parquet', 'csv'] as const)),
}));

const readParameter: Decode<GraphParameterView> = readRecord(
  ['name', 'dtype', 'value'],
  (fields, path) => ({
    name: readProperty(fields, path, 'name', readString),
    dtype: readProperty(fields, path, 'dtype', readString),
    value: readProperty(fields, path, 'value', readString),
  }),
);

const readBounds: Decode<BoundsView> = readRecord(
  ['x', 'y', 'width', 'height'],
  (fields, path) => ({
    x: readProperty(fields, path, 'x', readInteger),
    y: readProperty(fields, path, 'y', readInteger),
    width: readProperty(fields, path, 'width', readNullable(readCount)),
    height: readProperty(fields, path, 'height', readNullable(readCount)),
  }),
);

const readNodeBox: Decode<NodeBoxView> = readRecord(
  [
    'id',
    'name',
    'kind',
    'summary',
    'slots',
    'newInput',
    'columns',
    'parameters',
    'file',
    'problems',
    'bounds',
  ],
  (fields, path) => ({
    id: readProperty(fields, path, 'id', readString),
    name: readProperty(fields, path, 'name', readString),
    kind: readProperty(
      fields,
      path,
      'kind',
      readWord(['source', 'transform', 'output', 'parameters'] as const),
    ),
    summary: readProperty(fields, path, 'summary', readString),
    slots: readProperty(fields, path, 'slots', readList(readSlotState)),
    newInput: readProperty(fields, path, 'newInput', readNullable(readList(readFeed))),
    columns: readProperty(fields, path, 'columns', readNullable(readList(readNamedDtype))),
    parameters: readProperty(fields, path, 'parameters', readList(readParameter)),
    file: readProperty(fields, path, 'file', readNullable(readFile)),
    problems: readProperty(fields, path, 'problems', readList(readString)),
    bounds: readProperty(fields, path, 'bounds', readNullable(readBounds)),
  }),
);

const readGraph: Decode<GraphView> = readRecord(
  ['revision', 'layoutRevision', 'nodes', 'parameterDtypes'],
  (fields, path) => ({
    revision: readProperty(fields, path, 'revision', readCount),
    layoutRevision: readProperty(fields, path, 'layoutRevision', readCount),
    nodes: readProperty(fields, path, 'nodes', readList(readNodeBox)),
    parameterDtypes: readProperty(fields, path, 'parameterDtypes', readList(readString)),
  }),
);

const readGraphEditAnswer: Decode<GraphEditAnswerView> = readTagged<GraphEditAnswerView>('kind', {
  edited: {
    fields: ['graph', 'added'],
    read: (fields, path) => ({
      kind: 'edited',
      graph: readProperty(fields, path, 'graph', readGraph),
      added: readProperty(fields, path, 'added', readNullable(readString)),
    }),
  },
  refused: {
    fields: ['revision', 'message'],
    read: (fields, path) => ({
      kind: 'refused',
      revision: readProperty(fields, path, 'revision', readCount),
      message: readProperty(fields, path, 'message', readString),
    }),
  },
});

const readLayoutRevision: Decode<LayoutRevisionView> = readRecord(
  ['layoutRevision'],
  (fields, path) => ({
    layoutRevision: readProperty(fields, path, 'layoutRevision', readCount),
  }),
);

/**
 * Reads what the host's `graph` command sent.
 *
 * @throws {DecodeError} When it is not a graph view, saying where and why.
 */
export function decodeGraph(value: unknown): GraphView {
  return readGraph(value, ROOT);
}

/**
 * Reads what the host's `edit_graph` command sent.
 *
 * @throws {DecodeError} When it is not an answer to an edit of the graph, saying where and why.
 */
export function decodeGraphEditAnswer(value: unknown): GraphEditAnswerView {
  return readGraphEditAnswer(value, ROOT);
}

/**
 * Reads what the host's `set_node_bounds` command sent.
 *
 * @throws {DecodeError} When it is not the layout's revision, saying where and why.
 */
export function decodeLayoutRevision(value: unknown): LayoutRevisionView {
  return readLayoutRevision(value, ROOT);
}

/**
 * Reads what the host's `choose_file` command sent: the file chosen, or `null`.
 *
 * @throws {DecodeError} When it is neither, saying where and why.
 */
export function decodeChosenFile(value: unknown): FileView | null {
  return readNullable(readFile)(value, ROOT);
}

/**
 * Reads what the host's `choose_folder` command sent: the folder chosen, or `null`.
 *
 * @throws {DecodeError} When it is neither, saying where and why.
 */
export function decodeChosenFolder(value: unknown): string | null {
  return readNullable(readString)(value, ROOT);
}
