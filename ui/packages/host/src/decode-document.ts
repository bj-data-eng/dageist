/**
 * @file Reads the document the host holds for the node, and the answer to an edit of it. See
 * `DocumentStateView` and `EditAnswerView` in the contract. Every closed list of words is read
 * against the contract's own list, which a test compares with the host's.
 */

import type {
  ArgumentView,
  CallView,
  DocumentStateView,
  DocumentStepView,
  DocumentView,
  StartView,
  WriterView,
  EditAnswerView,
  NamedArgumentView,
  ArgumentPairView,
  ProblemView,
  RootView,
  ThingView,
} from './contract';
import { THING_KINDS, VALUE_KINDS, WANTED } from './contract';
import type { Decode } from './decode';
import {
  ROOT,
  readBoolean,
  readCount,
  readProperty,
  readList,
  readNullable,
  readRecord,
  readString,
  readTagged,
  readWord,
} from './decode';
import { readDtype } from './decode-dtype';
import { readLocation, readRun } from './decode-run';

/** The reader of arguments by their kind, built the first time one is read. */
let argumentReader: Decode<ArgumentView> | null = null;

/** Reads an argument. An argument holds arguments, so this is a function and not a table. */
function readArgument(value: unknown, path: string): ArgumentView {
  argumentReader ??= readArgumentTagged();
  return argumentReader(value, path);
}

const readCall: Decode<CallView> = readRecord(['entry', 'arguments'], (properties, path) => ({
  entry: readProperty(properties, path, 'entry', readString),
  arguments: readProperty(properties, path, 'arguments', readList(readNamedArgument)),
}));

function readNamedArgument(value: unknown, path: string): NamedArgumentView {
  return readRecord(['parameter', 'value'], (properties, at) => ({
    parameter: readProperty(properties, at, 'parameter', readString),
    value: readProperty(properties, at, 'value', readArgument),
  }))(value, path);
}

const readRoot: Decode<RootView> = readTagged<RootView>('kind', {
  call: {
    properties: ['call'],
    read: (properties, path) => ({
      kind: 'call',
      call: readProperty(properties, path, 'call', readCall),
    }),
  },
  input: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'input',
      name: readProperty(properties, path, 'name', readString),
    }),
  },
  hole: { properties: [], read: () => ({ kind: 'hole' }) },
});

const readPairsEntry: Decode<ArgumentPairView> = readRecord(
  ['key', 'value'],
  (properties, path) => ({
    key: readProperty(properties, path, 'key', readArgument),
    value: readProperty(properties, path, 'value', readArgument),
  }),
);

/** Returns the reader of an argument by its kind. */
function readArgumentTagged(): Decode<ArgumentView> {
  return readTagged<ArgumentView>('kind', {
    expression: {
      properties: ['root', 'methods'],
      read: (properties, path) => ({
        kind: 'expression',
        root: readProperty(properties, path, 'root', readRoot),
        methods: readProperty(properties, path, 'methods', readList(readCall)),
      }),
    },
    columns: {
      properties: ['names'],
      read: (properties, path) => ({
        kind: 'columns',
        names: readProperty(properties, path, 'names', readList(readString)),
      }),
    },
    field: {
      properties: ['name'],
      read: (properties, path) => ({
        kind: 'field',
        name: readProperty(properties, path, 'name', readString),
      }),
    },
    integer: {
      properties: ['shown'],
      read: (properties, path) => ({
        kind: 'integer',
        shown: readProperty(properties, path, 'shown', readString),
      }),
    },
    float: {
      properties: ['shown'],
      read: (properties, path) => ({
        kind: 'float',
        shown: readProperty(properties, path, 'shown', readString),
      }),
    },
    string: {
      properties: ['value'],
      read: (properties, path) => ({
        kind: 'string',
        value: readProperty(properties, path, 'value', readString),
      }),
    },
    boolean: {
      properties: ['value'],
      read: (properties, path) => ({
        kind: 'boolean',
        value: readProperty(properties, path, 'value', readNullable(readBoolean)),
      }),
    },
    choice: {
      properties: ['word'],
      read: (properties, path) => ({
        kind: 'choice',
        word: readProperty(properties, path, 'word', readString),
      }),
    },
    dtype: {
      properties: ['dtype'],
      read: (properties, path) => ({
        kind: 'dtype',
        dtype: readProperty(properties, path, 'dtype', readDtype),
      }),
    },
    duration: {
      properties: ['value'],
      read: (properties, path) => ({
        kind: 'duration',
        value: readProperty(properties, path, 'value', readString),
      }),
    },
    pattern: {
      properties: ['value'],
      read: (properties, path) => ({
        kind: 'pattern',
        value: readProperty(properties, path, 'value', readString),
      }),
    },
    timeZone: {
      properties: ['zone'],
      read: (properties, path) => ({
        kind: 'timeZone',
        zone: readProperty(properties, path, 'zone', readNullable(readString)),
      }),
    },
    table: {
      properties: ['name'],
      read: (properties, path) => ({
        kind: 'table',
        name: readProperty(properties, path, 'name', readString),
      }),
    },
    path: {
      properties: ['value'],
      read: (properties, path) => ({
        kind: 'path',
        value: readProperty(properties, path, 'value', readString),
      }),
    },
    pairs: {
      properties: ['pairs'],
      read: (properties, path) => ({
        kind: 'pairs',
        pairs: readProperty(properties, path, 'pairs', readList(readPairsEntry)),
      }),
    },
    list: {
      properties: ['items'],
      read: (properties, path) => ({
        kind: 'list',
        items: readProperty(properties, path, 'items', readList(readArgument)),
      }),
    },
    pythonNone: { properties: [], read: () => ({ kind: 'pythonNone' }) },
  });
}

const readDocumentStep: Decode<DocumentStepView> = readRecord(
  ['id', 'call', 'methods'],
  (properties, path) => ({
    id: readProperty(properties, path, 'id', readString),
    call: readProperty(properties, path, 'call', readCall),
    methods: readProperty(properties, path, 'methods', readList(readCall)),
  }),
);

const readStart: Decode<StartView> = readTagged<StartView>('kind', {
  empty: { properties: [], read: () => ({ kind: 'empty' }) },
  reader: {
    properties: ['id', 'call'],
    read: (properties, path) => ({
      kind: 'reader',
      id: readProperty(properties, path, 'id', readString),
      call: readProperty(properties, path, 'call', readCall),
    }),
  },
});

const readWriter: Decode<WriterView> = readRecord(['id', 'call'], (properties, path) => ({
  id: readProperty(properties, path, 'id', readString),
  call: readProperty(properties, path, 'call', readCall),
}));

export const readDocument: Decode<DocumentView> = readRecord(
  ['start', 'steps', 'writer'],
  (properties, path) => ({
    start: readProperty(properties, path, 'start', readNullable(readStart)),
    steps: readProperty(properties, path, 'steps', readList(readDocumentStep)),
    writer: readProperty(properties, path, 'writer', readNullable(readWriter)),
  }),
);

const readThing: Decode<ThingView> = (value, path) =>
  readTagged<ThingView>(
    'kind',
    Object.fromEntries(
      THING_KINDS.map((kind) => [
        kind,
        kind === 'value'
          ? {
              properties: ['of'],
              read: (properties: Readonly<Record<string, unknown>>, at: string): ThingView => ({
                kind: 'value',
                of: readProperty(properties, at, 'of', readWord(VALUE_KINDS)),
              }),
            }
          : {
              properties: [],
              read: (): ThingView => ({ kind }),
            },
      ]),
    ),
  )(value, path);

const readProblem: Decode<ProblemView> = readTagged<ProblemView>('kind', {
  noStep: {
    properties: ['steps'],
    read: (properties, path) => ({
      kind: 'noStep',
      steps: readProperty(properties, path, 'steps', readCount),
    }),
  },
  stepChanged: {
    properties: ['found'],
    read: (properties, path) => ({
      kind: 'stepChanged',
      found: readProperty(properties, path, 'found', readString),
    }),
  },
  absent: { properties: [], read: () => ({ kind: 'absent' }) },
  doesNotFit: {
    properties: ['found'],
    read: (properties, path) => ({
      kind: 'doesNotFit',
      found: readProperty(properties, path, 'found', readThing),
    }),
  },
  wrongLocation: {
    properties: ['needs', 'found'],
    read: (properties, path) => ({
      kind: 'wrongLocation',
      needs: readProperty(properties, path, 'needs', readWord(WANTED)),
      found: readProperty(properties, path, 'found', readThing),
    }),
  },
  notPerItem: { properties: [], read: () => ({ kind: 'notPerItem' }) },
  noDefault: { properties: [], read: () => ({ kind: 'noDefault' }) },
  outOfBounds: {
    properties: ['index', 'length'],
    read: (properties, path) => ({
      kind: 'outOfBounds',
      index: readProperty(properties, path, 'index', readCount),
      length: readProperty(properties, path, 'length', readCount),
    }),
  },
  unknownEntry: {
    properties: ['entry'],
    read: (properties, path) => ({
      kind: 'unknownEntry',
      entry: readProperty(properties, path, 'entry', readString),
    }),
  },
  notAStep: {
    properties: ['entry'],
    read: (properties, path) => ({
      kind: 'notAStep',
      entry: readProperty(properties, path, 'entry', readString),
    }),
  },
  takesNoExpression: {
    properties: ['entry'],
    read: (properties, path) => ({
      kind: 'takesNoExpression',
      entry: readProperty(properties, path, 'entry', readString),
    }),
  },
  notAGroup: {
    properties: ['entry'],
    read: (properties, path) => ({
      kind: 'notAGroup',
      entry: readProperty(properties, path, 'entry', readNullable(readString)),
    }),
  },
  notACondition: {
    properties: ['entry'],
    read: (properties, path) => ({
      kind: 'notACondition',
      entry: readProperty(properties, path, 'entry', readNullable(readString)),
    }),
  },
  cannotAdd: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'cannotAdd',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
  needsValue: {
    properties: ['parameter'],
    read: (properties, path) => ({
      kind: 'needsValue',
      parameter: readProperty(properties, path, 'parameter', readString),
    }),
  },
  refused: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'refused',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
});

const readState: Decode<DocumentStateView> = readRecord(
  ['revision', 'graphRevision', 'document', 'run'],
  (properties, path) => ({
    revision: readProperty(properties, path, 'revision', readCount),
    graphRevision: readProperty(properties, path, 'graphRevision', readCount),
    document: readProperty(properties, path, 'document', readDocument),
    run: readProperty(properties, path, 'run', readRun),
  }),
);

const readEditAnswer: Decode<EditAnswerView> = readTagged<EditAnswerView>('status', {
  edited: {
    properties: ['revision', 'graphRevision', 'document', 'run'],
    read: (properties, path) => ({
      status: 'edited',
      revision: readProperty(properties, path, 'revision', readCount),
      graphRevision: readProperty(properties, path, 'graphRevision', readCount),
      document: readProperty(properties, path, 'document', readDocument),
      run: readProperty(properties, path, 'run', readRun),
    }),
  },
  refused: {
    properties: ['revision', 'index', 'location', 'problem', 'message'],
    read: (properties, path) => ({
      status: 'refused',
      revision: readProperty(properties, path, 'revision', readCount),
      index: readProperty(properties, path, 'index', readCount),
      location: readProperty(properties, path, 'location', readLocation),
      problem: readProperty(properties, path, 'problem', readProblem),
      message: readProperty(properties, path, 'message', readString),
    }),
  },
});

/**
 * Reads what the host's `node_document` command sent.
 *
 * @throws {DecodeError} When it is not the document and its report, saying where and why.
 */
export function decodeDocumentState(value: unknown): DocumentStateView {
  return readState(value, ROOT);
}

/**
 * Reads what the host's `edit_document` command sent.
 *
 * @throws {DecodeError} When it is not an answer to a list of edits, saying where and why.
 */
export function decodeEditAnswer(value: unknown): EditAnswerView {
  return readEditAnswer(value, ROOT);
}
