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
  table: { properties: [], read: () => ({ kind: 'table' }) },
  input: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'input',
      name: readProperty(properties, path, 'name', readString),
    }),
  },
  written: { properties: [], read: () => ({ kind: 'written' }) },
});

const readReference: Decode<ReferenceView> = readTagged<ReferenceView>('kind', {
  table: {
    properties: ['node'],
    read: (properties, path) => ({
      kind: 'table',
      node: readProperty(properties, path, 'node', readString),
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
  parameter: {
    properties: ['node', 'name'],
    read: (properties, path) => ({
      kind: 'parameter',
      node: readProperty(properties, path, 'node', readString),
      name: readProperty(properties, path, 'name', readString),
    }),
  },
});

const readFeed: Decode<GraphFeedView> = readTagged<GraphFeedView>('kind', {
  table: {
    properties: ['node'],
    read: (properties, path) => ({
      kind: 'table',
      node: readProperty(properties, path, 'node', readString),
    }),
  },
  parameter: {
    properties: ['node', 'name'],
    read: (properties, path) => ({
      kind: 'parameter',
      node: readProperty(properties, path, 'node', readString),
      name: readProperty(properties, path, 'name', readString),
    }),
  },
});

const readSlotState: Decode<SlotStateView> = readRecord(
  ['slot', 'takes', 'from', 'feeds'],
  (properties, path) => ({
    slot: readProperty(properties, path, 'slot', readSlot),
    takes: readProperty(properties, path, 'takes', readWord(['table', 'value', 'list'] as const)),
    from: readProperty(properties, path, 'from', readNullable(readReference)),
    feeds: readProperty(properties, path, 'feeds', readList(readFeed)),
  }),
);

const readFile: Decode<FileView> = readRecord(['path', 'format'], (properties, path) => ({
  path: readProperty(properties, path, 'path', readString),
  format: readProperty(properties, path, 'format', readWord(['parquet', 'csv'] as const)),
}));

const readParameter: Decode<GraphParameterView> = readRecord(
  ['name', 'dtype', 'value'],
  (properties, path) => ({
    name: readProperty(properties, path, 'name', readString),
    dtype: readProperty(properties, path, 'dtype', readString),
    value: readProperty(properties, path, 'value', readString),
  }),
);

const readBounds: Decode<BoundsView> = readRecord(
  ['x', 'y', 'width', 'height'],
  (properties, path) => ({
    x: readProperty(properties, path, 'x', readInteger),
    y: readProperty(properties, path, 'y', readInteger),
    width: readProperty(properties, path, 'width', readNullable(readCount)),
    height: readProperty(properties, path, 'height', readNullable(readCount)),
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
  (properties, path) => ({
    id: readProperty(properties, path, 'id', readString),
    name: readProperty(properties, path, 'name', readString),
    kind: readProperty(
      properties,
      path,
      'kind',
      readWord(['source', 'transform', 'output', 'parameters'] as const),
    ),
    summary: readProperty(properties, path, 'summary', readString),
    slots: readProperty(properties, path, 'slots', readList(readSlotState)),
    newInput: readProperty(properties, path, 'newInput', readNullable(readList(readFeed))),
    columns: readProperty(properties, path, 'columns', readNullable(readList(readNamedDtype))),
    parameters: readProperty(properties, path, 'parameters', readList(readParameter)),
    file: readProperty(properties, path, 'file', readNullable(readFile)),
    problems: readProperty(properties, path, 'problems', readList(readString)),
    bounds: readProperty(properties, path, 'bounds', readNullable(readBounds)),
  }),
);

const readGraph: Decode<GraphView> = readRecord(
  ['revision', 'layoutRevision', 'nodes', 'parameterDtypes'],
  (properties, path) => ({
    revision: readProperty(properties, path, 'revision', readCount),
    layoutRevision: readProperty(properties, path, 'layoutRevision', readCount),
    nodes: readProperty(properties, path, 'nodes', readList(readNodeBox)),
    parameterDtypes: readProperty(properties, path, 'parameterDtypes', readList(readString)),
  }),
);

const readGraphEditAnswer: Decode<GraphEditAnswerView> = readTagged<GraphEditAnswerView>('kind', {
  edited: {
    properties: ['graph', 'added'],
    read: (properties, path) => ({
      kind: 'edited',
      graph: readProperty(properties, path, 'graph', readGraph),
      added: readProperty(properties, path, 'added', readNullable(readString)),
    }),
  },
  refused: {
    properties: ['revision', 'message'],
    read: (properties, path) => ({
      kind: 'refused',
      revision: readProperty(properties, path, 'revision', readCount),
      message: readProperty(properties, path, 'message', readString),
    }),
  },
});

const readLayoutRevision: Decode<LayoutRevisionView> = readRecord(
  ['layoutRevision'],
  (properties, path) => ({
    layoutRevision: readProperty(properties, path, 'layoutRevision', readCount),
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
