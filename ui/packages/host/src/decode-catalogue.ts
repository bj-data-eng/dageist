/**
 * @file Reads the catalogue of operations the host sends. See `CatalogueView`
 * in the contract.
 */

import type {
  CatalogueView,
  ChoiceView,
  NoneView,
  ComparisonView,
  DefaultView,
  EntryView,
  ParameterKindView,
  PairView,
  ParameterView,
  ContextPositionView,
  SettingView,
  ShapeView,
  WordsView,
} from './contract';
import {
  APPLIES,
  GROUPED_ROLES,
  NESTED_CONTEXT_POSITIONS,
  OUTER_CONTEXT_POSITIONS,
  VALUE_TYPES,
} from './contract';
import type { Decode } from './decode';
import { readDtype } from './decode-dtype';
import {
  ROOT,
  readBoolean,
  readProperty,
  readInteger,
  readList,
  readNullable,
  readNumber,
  readRecord,
  readString,
  readTagged,
  readWord,
} from './decode';

const readNone: Decode<NoneView> = readRecord(['shown', 'hint'], (properties, path) => ({
  shown: readProperty(properties, path, 'shown', readString),
  hint: readProperty(properties, path, 'hint', readString),
}));

const readChoice: Decode<ChoiceView> = readRecord(['word', 'shown'], (properties, path) => ({
  word: readProperty(properties, path, 'word', readString),
  shown: readProperty(properties, path, 'shown', readString),
}));

const readKind: Decode<ParameterKindView> = readTagged<ParameterKindView>('kind', {
  expression: { properties: [], read: () => ({ kind: 'expression' }) },
  column: { properties: [], read: () => ({ kind: 'column' }) },
  field: { properties: [], read: () => ({ kind: 'field' }) },
  value: {
    properties: ['type'],
    read: (properties, path) => ({
      kind: 'value',
      type: readProperty(properties, path, 'type', readWord(VALUE_TYPES)),
    }),
  },
  boolean: { properties: [], read: () => ({ kind: 'boolean' }) },
  choice: {
    properties: ['words'],
    read: (properties, path) => ({
      kind: 'choice',
      words: readProperty(properties, path, 'words', readList(readChoice)),
    }),
  },
  dtype: { properties: [], read: () => ({ kind: 'dtype' }) },
  duration: { properties: [], read: () => ({ kind: 'duration' }) },
  pattern: {
    properties: ['literalParameter'],
    read: (properties, path) => ({
      kind: 'pattern',
      literalParameter: readProperty(
        properties,
        path,
        'literalParameter',
        readNullable(readString),
      ),
    }),
  },
  timeZone: {
    properties: ['none'],
    read: (properties, path) => ({
      kind: 'timeZone',
      none: readProperty(properties, path, 'none', readNullable(readNone)),
    }),
  },
  table: { properties: [], read: () => ({ kind: 'table' }) },
  path: { properties: [], read: () => ({ kind: 'path' }) },
  pairs: {
    properties: ['key', 'value', 'orOne'],
    read: (properties, path) => ({
      kind: 'pairs',
      // A pair's two sides are kinds in their own right, so a kind reads itself.
      key: readProperty(properties, path, 'key', (value, at) => readKind(value, at)),
      value: readProperty(properties, path, 'value', (value, at) => readKind(value, at)),
      orOne: readProperty(
        properties,
        path,
        'orOne',
        readNullable((value, at) => readKind(value, at)),
      ),
    }),
  },
});

const readShape: Decode<ShapeView> = readTagged<ShapeView>('shape', {
  one: { properties: [], read: () => ({ shape: 'one' }) },
  many: { properties: [], read: () => ({ shape: 'many' }) },
  perItem: {
    properties: ['of'],
    read: (properties, path) => ({
      shape: 'perItem',
      of: readProperty(properties, path, 'of', readString),
    }),
  },
});

const readDefault: Decode<DefaultView> = readTagged<DefaultView>('kind', {
  required: { properties: [], read: () => ({ kind: 'required' }) },
  pythonNone: { properties: [], read: () => ({ kind: 'pythonNone' }) },
  boolean: {
    properties: ['value'],
    read: (properties, path) => ({
      kind: 'boolean',
      value: readProperty(properties, path, 'value', readBoolean),
    }),
  },
  integer: {
    properties: ['value'],
    read: (properties, path) => ({
      kind: 'integer',
      value: readProperty(properties, path, 'value', readInteger),
    }),
  },
  float: {
    properties: ['value'],
    read: (properties, path) => ({
      kind: 'float',
      value: readProperty(properties, path, 'value', readNumber),
    }),
  },
  string: {
    properties: ['value'],
    read: (properties, path) => ({
      kind: 'string',
      value: readProperty(properties, path, 'value', readString),
    }),
  },
  booleans: {
    properties: ['values'],
    read: (properties, path) => ({
      kind: 'booleans',
      values: readProperty(properties, path, 'values', readList(readBoolean)),
    }),
  },
  empty: { properties: [], read: () => ({ kind: 'empty' }) },
  other: { properties: [], read: () => ({ kind: 'other' }) },
});

const readSetting: Decode<SettingView> = readTagged<SettingView>('kind', {
  unset: { properties: [], read: () => ({ kind: 'unset' }) },
  boolean: {
    properties: ['value'],
    read: (properties, path) => ({
      kind: 'boolean',
      value: readProperty(properties, path, 'value', readBoolean),
    }),
  },
  integer: {
    properties: ['value', 'shown'],
    read: (properties, path) => ({
      kind: 'integer',
      value: readProperty(properties, path, 'value', readInteger),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
  float: {
    properties: ['value', 'shown'],
    read: (properties, path) => ({
      kind: 'float',
      value: readProperty(properties, path, 'value', readNumber),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
  string: {
    properties: ['value', 'shown'],
    read: (properties, path) => ({
      kind: 'string',
      value: readProperty(properties, path, 'value', readString),
      shown: readProperty(properties, path, 'shown', readString),
    }),
  },
  word: {
    properties: ['value'],
    read: (properties, path) => ({
      kind: 'word',
      value: readProperty(properties, path, 'value', readString),
    }),
  },
  column: {
    properties: ['column'],
    read: (properties, path) => ({
      kind: 'column',
      column: readProperty(properties, path, 'column', readString),
    }),
  },
  element: {
    properties: ['method'],
    read: (properties, path) => ({
      kind: 'element',
      method: readProperty(properties, path, 'method', readString),
    }),
  },
  comparison: {
    properties: ['entry', 'column', 'other'],
    read: (properties, path) => ({
      kind: 'comparison',
      entry: readProperty(properties, path, 'entry', readString),
      // What is compared are settings in their own right, so a setting reads itself.
      column: readProperty(properties, path, 'column', (value, at) => readSetting(value, at)),
      other: readProperty(properties, path, 'other', (value, at) => readSetting(value, at)),
    }),
  },
  list: {
    properties: ['items'],
    read: (properties, path) => ({
      kind: 'list',
      // A list's items are settings in their own right, so a setting reads itself.
      items: readProperty(
        properties,
        path,
        'items',
        readList((value, at) => readSetting(value, at)),
      ),
    }),
  },
  pairs: {
    properties: ['entries'],
    read: (properties, path) => ({
      kind: 'pairs',
      entries: readProperty(properties, path, 'entries', readList(readPair)),
    }),
  },
});

/** Reads one entry of pairs, whose two sides are settings in their own right. */
function readPair(value: unknown, path: string): PairView {
  return readRecord(['key', 'value'], (properties, at) => ({
    key: readProperty(properties, at, 'key', readSetting),
    value: readProperty(properties, at, 'value', readSetting),
  }))(value, path);
}

const readContextPosition: Decode<ContextPositionView> = readTagged<ContextPositionView>('kind', {
  outer: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'outer',
      name: readProperty(properties, path, 'name', readWord(OUTER_CONTEXT_POSITIONS)),
    }),
  },
  nested: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'nested',
      name: readProperty(properties, path, 'name', readWord(NESTED_CONTEXT_POSITIONS)),
    }),
  },
});

const readParameter: Decode<ParameterView> = readRecord(
  [
    'name',
    'shown',
    'hint',
    'kind',
    'shape',
    'default',
    'defaultSetting',
    'contextPosition',
    'columnsOf',
    'keywordOnly',
    'offered',
  ],
  (properties, path) => ({
    name: readProperty(properties, path, 'name', readString),
    shown: readProperty(properties, path, 'shown', readString),
    hint: readProperty(properties, path, 'hint', readString),
    kind: readProperty(properties, path, 'kind', readKind),
    shape: readProperty(properties, path, 'shape', readShape),
    default: readProperty(properties, path, 'default', readDefault),
    defaultSetting: readProperty(properties, path, 'defaultSetting', readNullable(readSetting)),
    contextPosition: readProperty(
      properties,
      path,
      'contextPosition',
      readNullable(readContextPosition),
    ),
    columnsOf: readProperty(properties, path, 'columnsOf', readNullable(readString)),
    keywordOnly: readProperty(properties, path, 'keywordOnly', readBoolean),
    offered: readProperty(properties, path, 'offered', readBoolean),
  }),
);

const readEntry: Decode<EntryView> = readRecord(
  ['id', 'applies', 'grouped', 'family', 'name', 'hint', 'head', 'lazy', 'parameters'],
  (properties, path) => ({
    id: readProperty(properties, path, 'id', readString),
    applies: readProperty(properties, path, 'applies', readWord(APPLIES)),
    grouped: readProperty(properties, path, 'grouped', readNullable(readWord(GROUPED_ROLES))),
    family: readProperty(properties, path, 'family', readString),
    name: readProperty(properties, path, 'name', readString),
    hint: readProperty(properties, path, 'hint', readString),
    head: readProperty(properties, path, 'head', readNullable(readString)),
    lazy: readProperty(properties, path, 'lazy', readBoolean),
    parameters: readProperty(properties, path, 'parameters', readList(readParameter)),
  }),
);

const readWords: Decode<WordsView> = readRecord(['key', 'title'], (properties, path) => ({
  key: readProperty(properties, path, 'key', readString),
  title: readProperty(properties, path, 'title', readString),
}));

const readComparison: Decode<ComparisonView> = readRecord(
  ['entry', 'sign'],
  (properties, path) => ({
    entry: readProperty(properties, path, 'entry', readString),
    sign: readProperty(properties, path, 'sign', readString),
  }),
);

const readCatalogue: Decode<CatalogueView> = readRecord(
  ['families', 'listedDtypes', 'comparisons', 'entries'],
  (properties, path) => ({
    families: readProperty(properties, path, 'families', readList(readWords)),
    listedDtypes: readProperty(properties, path, 'listedDtypes', readList(readDtype)),
    comparisons: readProperty(properties, path, 'comparisons', readList(readComparison)),
    entries: readProperty(properties, path, 'entries', readList(readEntry)),
  }),
);

/**
 * Reads what the host's `operation_catalogue` command sent.
 *
 * @throws {DecodeError} When it is not a catalogue, saying where and why.
 */
export function decodeCatalogue(value: unknown): CatalogueView {
  return readCatalogue(value, ROOT);
}
