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

const readNone: Decode<NoneView> = readRecord(['shown', 'hint'], (fields, path) => ({
  shown: readProperty(fields, path, 'shown', readString),
  hint: readProperty(fields, path, 'hint', readString),
}));

const readChoice: Decode<ChoiceView> = readRecord(['word', 'shown'], (fields, path) => ({
  word: readProperty(fields, path, 'word', readString),
  shown: readProperty(fields, path, 'shown', readString),
}));

const readKind: Decode<ParameterKindView> = readTagged<ParameterKindView>('kind', {
  expression: { fields: [], read: () => ({ kind: 'expression' }) },
  column: { fields: [], read: () => ({ kind: 'column' }) },
  field: { fields: [], read: () => ({ kind: 'field' }) },
  value: {
    fields: ['type'],
    read: (fields, path) => ({
      kind: 'value',
      type: readProperty(fields, path, 'type', readWord(VALUE_TYPES)),
    }),
  },
  boolean: { fields: [], read: () => ({ kind: 'boolean' }) },
  choice: {
    fields: ['words'],
    read: (fields, path) => ({
      kind: 'choice',
      words: readProperty(fields, path, 'words', readList(readChoice)),
    }),
  },
  dtype: { fields: [], read: () => ({ kind: 'dtype' }) },
  duration: { fields: [], read: () => ({ kind: 'duration' }) },
  pattern: {
    fields: ['literalParameter'],
    read: (fields, path) => ({
      kind: 'pattern',
      literalParameter: readProperty(fields, path, 'literalParameter', readNullable(readString)),
    }),
  },
  timeZone: {
    fields: ['none'],
    read: (fields, path) => ({
      kind: 'timeZone',
      none: readProperty(fields, path, 'none', readNullable(readNone)),
    }),
  },
  table: { fields: [], read: () => ({ kind: 'table' }) },
  path: { fields: [], read: () => ({ kind: 'path' }) },
  pairs: {
    fields: ['key', 'value', 'orOne'],
    read: (fields, path) => ({
      kind: 'pairs',
      // A pair's two sides are kinds in their own right, so a kind reads itself.
      key: readProperty(fields, path, 'key', (value, at) => readKind(value, at)),
      value: readProperty(fields, path, 'value', (value, at) => readKind(value, at)),
      orOne: readProperty(
        fields,
        path,
        'orOne',
        readNullable((value, at) => readKind(value, at)),
      ),
    }),
  },
});

const readShape: Decode<ShapeView> = readTagged<ShapeView>('shape', {
  one: { fields: [], read: () => ({ shape: 'one' }) },
  many: { fields: [], read: () => ({ shape: 'many' }) },
  perItem: {
    fields: ['of'],
    read: (fields, path) => ({
      shape: 'perItem',
      of: readProperty(fields, path, 'of', readString),
    }),
  },
});

const readDefault: Decode<DefaultView> = readTagged<DefaultView>('kind', {
  required: { fields: [], read: () => ({ kind: 'required' }) },
  pythonNone: { fields: [], read: () => ({ kind: 'pythonNone' }) },
  boolean: {
    fields: ['value'],
    read: (fields, path) => ({
      kind: 'boolean',
      value: readProperty(fields, path, 'value', readBoolean),
    }),
  },
  integer: {
    fields: ['value'],
    read: (fields, path) => ({
      kind: 'integer',
      value: readProperty(fields, path, 'value', readInteger),
    }),
  },
  float: {
    fields: ['value'],
    read: (fields, path) => ({
      kind: 'float',
      value: readProperty(fields, path, 'value', readNumber),
    }),
  },
  string: {
    fields: ['value'],
    read: (fields, path) => ({
      kind: 'string',
      value: readProperty(fields, path, 'value', readString),
    }),
  },
  empty: { fields: [], read: () => ({ kind: 'empty' }) },
  other: { fields: [], read: () => ({ kind: 'other' }) },
});

const readSetting: Decode<SettingView> = readTagged<SettingView>('kind', {
  unset: { fields: [], read: () => ({ kind: 'unset' }) },
  boolean: {
    fields: ['value'],
    read: (fields, path) => ({
      kind: 'boolean',
      value: readProperty(fields, path, 'value', readBoolean),
    }),
  },
  integer: {
    fields: ['value', 'shown'],
    read: (fields, path) => ({
      kind: 'integer',
      value: readProperty(fields, path, 'value', readInteger),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
  float: {
    fields: ['value', 'shown'],
    read: (fields, path) => ({
      kind: 'float',
      value: readProperty(fields, path, 'value', readNumber),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
  string: {
    fields: ['value', 'shown'],
    read: (fields, path) => ({
      kind: 'string',
      value: readProperty(fields, path, 'value', readString),
      shown: readProperty(fields, path, 'shown', readString),
    }),
  },
  word: {
    fields: ['value'],
    read: (fields, path) => ({
      kind: 'word',
      value: readProperty(fields, path, 'value', readString),
    }),
  },
  column: {
    fields: ['column'],
    read: (fields, path) => ({
      kind: 'column',
      column: readProperty(fields, path, 'column', readString),
    }),
  },
  element: {
    fields: ['method'],
    read: (fields, path) => ({
      kind: 'element',
      method: readProperty(fields, path, 'method', readString),
    }),
  },
  comparison: {
    fields: ['entry', 'column', 'other'],
    read: (fields, path) => ({
      kind: 'comparison',
      entry: readProperty(fields, path, 'entry', readString),
      // What is compared are settings in their own right, so a setting reads itself.
      column: readProperty(fields, path, 'column', (value, at) => readSetting(value, at)),
      other: readProperty(fields, path, 'other', (value, at) => readSetting(value, at)),
    }),
  },
  list: {
    fields: ['items'],
    read: (fields, path) => ({
      kind: 'list',
      // A list's items are settings in their own right, so a setting reads itself.
      items: readProperty(
        fields,
        path,
        'items',
        readList((value, at) => readSetting(value, at)),
      ),
    }),
  },
  pairs: {
    fields: ['entries'],
    read: (fields, path) => ({
      kind: 'pairs',
      entries: readProperty(fields, path, 'entries', readList(readPair)),
    }),
  },
});

/** Reads one entry of pairs, whose two sides are settings in their own right. */
function readPair(value: unknown, path: string): PairView {
  return readRecord(['key', 'value'], (fields, at) => ({
    key: readProperty(fields, at, 'key', readSetting),
    value: readProperty(fields, at, 'value', readSetting),
  }))(value, path);
}

const readContextPosition: Decode<ContextPositionView> = readTagged<ContextPositionView>('kind', {
  outer: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'outer',
      name: readProperty(fields, path, 'name', readWord(OUTER_CONTEXT_POSITIONS)),
    }),
  },
  nested: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'nested',
      name: readProperty(fields, path, 'name', readWord(NESTED_CONTEXT_POSITIONS)),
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
    'offered',
  ],
  (fields, path) => ({
    name: readProperty(fields, path, 'name', readString),
    shown: readProperty(fields, path, 'shown', readString),
    hint: readProperty(fields, path, 'hint', readString),
    kind: readProperty(fields, path, 'kind', readKind),
    shape: readProperty(fields, path, 'shape', readShape),
    default: readProperty(fields, path, 'default', readDefault),
    defaultSetting: readProperty(fields, path, 'defaultSetting', readNullable(readSetting)),
    contextPosition: readProperty(
      fields,
      path,
      'contextPosition',
      readNullable(readContextPosition),
    ),
    offered: readProperty(fields, path, 'offered', readBoolean),
  }),
);

const readEntry: Decode<EntryView> = readRecord(
  ['id', 'applies', 'grouped', 'family', 'name', 'hint', 'head', 'lazy', 'parameters'],
  (fields, path) => ({
    id: readProperty(fields, path, 'id', readString),
    applies: readProperty(fields, path, 'applies', readWord(APPLIES)),
    grouped: readProperty(fields, path, 'grouped', readNullable(readWord(GROUPED_ROLES))),
    family: readProperty(fields, path, 'family', readString),
    name: readProperty(fields, path, 'name', readString),
    hint: readProperty(fields, path, 'hint', readString),
    head: readProperty(fields, path, 'head', readNullable(readString)),
    lazy: readProperty(fields, path, 'lazy', readBoolean),
    parameters: readProperty(fields, path, 'parameters', readList(readParameter)),
  }),
);

const readWords: Decode<WordsView> = readRecord(['key', 'title'], (fields, path) => ({
  key: readProperty(fields, path, 'key', readString),
  title: readProperty(fields, path, 'title', readString),
}));

const readComparison: Decode<ComparisonView> = readRecord(['entry', 'sign'], (fields, path) => ({
  entry: readProperty(fields, path, 'entry', readString),
  sign: readProperty(fields, path, 'sign', readString),
}));

const readCatalogue: Decode<CatalogueView> = readRecord(
  ['families', 'listedDtypes', 'comparisons', 'entries'],
  (fields, path) => ({
    families: readProperty(fields, path, 'families', readList(readWords)),
    listedDtypes: readProperty(fields, path, 'listedDtypes', readList(readString)),
    comparisons: readProperty(fields, path, 'comparisons', readList(readComparison)),
    entries: readProperty(fields, path, 'entries', readList(readEntry)),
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
