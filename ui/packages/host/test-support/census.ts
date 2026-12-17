/**
 * @file Test support: reads `census.json`, which the host's tests write from the Rust types: every
 * variant the step editor has to handle. It is not something the host sends, so it is not part of
 * the package's front door. The lists of words are read as words, so that a variant the engine adds
 * reaches the view's test, which holds each against what the editor can draw; what an expression
 * begins with, of a kind the census does not know, or a slot or a kind of parameter of a shape it
 * lacks, is refused here.
 */

import type { LiteralTargetKind } from '../src/contract';
import type { Decode } from '../src/decode';
import {
  ROOT,
  readBoolean,
  readProperty,
  readList,
  readNullable,
  readRecord,
  readString,
  readTagged,
} from '../src/decode';

/** A kind of parameter as the census writes it: its word, a value's type, and each side of pairs. */
export interface CensusKind {
  readonly kind: string;
  readonly type: string | null;
  readonly key: CensusKind | null;
  readonly value: CensusKind | null;
}

/** How a parameter is held: its shape and its kind. */
export interface CensusForm {
  readonly shape: string;
  readonly kind: CensusKind;
}

/** What an expression begins with. */
export type CensusRoot =
  | { readonly kind: 'column' }
  | { readonly kind: 'connectedValue' }
  | { readonly kind: 'connectedList' }
  | { readonly kind: 'hole' }
  /** A numeric, string or Boolean literal, by the kind of literal. */
  | { readonly kind: 'literal'; readonly literal: string }
  /** A function an expression begins with, by its entry. */
  | { readonly kind: 'function'; readonly entry: string };

/** A numeric, string or Boolean literal a document holds. */
export interface CensusLiteralValue {
  readonly literal: string;
  /** The class of dtype Polars gives it. */
  readonly dtype: string | null;
  /** Whether the host parses typed input as one. */
  readonly readable: boolean;
}

/** How a literal target parses a string typed into it: as a literal of a kind, or not at all. */
export interface CensusReading {
  readonly target: LiteralTargetKind;
  readonly literal: string | null;
  readonly dtype: string | null;
}

/** A rule the engine holds that Polars does not, with what it says. */
export interface CensusRule {
  readonly name: string;
  readonly statement: string;
}

/** A reason the engine says it cannot tell whether an expression may end. */
export interface CensusNotKnown {
  readonly name: string;
  readonly because: string;
}

/** A state a step can be reported in. */
export interface CensusState {
  readonly outcome: string;
  /** The cause of the refusal, where the step was refused. */
  readonly cause: string | null;
  readonly rows: string;
  /** What came before it: `clear`, `refused`, `incomplete`, `failed` or `notRun`. */
  readonly after: string;
}

/** Every variant the step editor has to handle. */
export interface Census {
  readonly roots: readonly CensusRoot[];
  readonly literalValues: readonly CensusLiteralValue[];
  readonly literalReadings: readonly CensusReading[];
  readonly parameterKinds: readonly string[];
  readonly valueTypes: readonly string[];
  readonly parameterShapes: readonly string[];
  readonly parameterForms: readonly CensusForm[];
  readonly optionKinds: readonly string[];
  readonly defaultKinds: readonly string[];
  readonly settingKinds: readonly string[];
  readonly dtypeClasses: readonly string[];
  readonly resultLengths: readonly string[];
  readonly afterKinds: readonly string[];
  readonly conditionStates: readonly string[];
  readonly resolutions: readonly string[];
  readonly causes: readonly string[];
  readonly refusalSources: readonly string[];
  readonly stages: readonly string[];
  readonly rules: readonly CensusRule[];
  readonly notKnown: readonly CensusNotKnown[];
  readonly outcomes: readonly string[];
  readonly rowsStates: readonly string[];
  readonly changes: readonly string[];
  readonly states: readonly CensusState[];
  readonly editAnswers: readonly string[];
  readonly problemKinds: readonly string[];
  readonly thingKinds: readonly string[];
  readonly valueKinds: readonly string[];
  readonly wanted: readonly string[];
  readonly inputKinds: readonly string[];
  readonly origins: readonly string[];
  readonly cells: readonly string[];
}

const readWords: Decode<readonly string[]> = readList(readString);

/** Reads a kind, which has the fields its word gives it. */
function readKind(value: unknown, path: string): CensusKind {
  const none = { type: null, key: null, value: null };
  return readTagged<CensusKind>('kind', {
    value: {
      fields: ['type'],
      read: (fields, at) => ({
        kind: 'value',
        ...none,
        type: readProperty(fields, at, 'type', readString),
      }),
    },
    pairs: {
      fields: ['key', 'value'],
      read: (fields, at) => ({
        kind: 'pairs',
        ...none,
        key: readProperty(fields, at, 'key', readKind),
        value: readProperty(fields, at, 'value', readKind),
      }),
    },
    ...Object.fromEntries(
      [
        'expression',
        'column',
        'field',
        'boolean',
        'choice',
        'dtype',
        'duration',
        'pattern',
        'timeZone',
        'table',
        'path',
      ].map((word) => [word, { fields: [], read: (): CensusKind => ({ kind: word, ...none }) }]),
    ),
  })(value, path);
}

const readForm: Decode<CensusForm> = readRecord(['shape', 'kind'], (fields, path) => ({
  shape: readProperty(fields, path, 'shape', readString),
  kind: readProperty(fields, path, 'kind', readKind),
}));

const readRoot: Decode<CensusRoot> = readTagged<CensusRoot>('kind', {
  column: { fields: [], read: () => ({ kind: 'column' }) },
  connectedValue: { fields: [], read: () => ({ kind: 'connectedValue' }) },
  connectedList: { fields: [], read: () => ({ kind: 'connectedList' }) },
  hole: { fields: [], read: () => ({ kind: 'hole' }) },
  literal: {
    fields: ['literal'],
    read: (fields, path) => ({
      kind: 'literal',
      literal: readProperty(fields, path, 'literal', readString),
    }),
  },
  function: {
    fields: ['entry'],
    read: (fields, path) => ({
      kind: 'function',
      entry: readProperty(fields, path, 'entry', readString),
    }),
  },
});

const readLiteralValue: Decode<CensusLiteralValue> = readRecord(
  ['literal', 'dtype', 'readable'],
  (fields, path) => ({
    literal: readProperty(fields, path, 'literal', readString),
    dtype: readProperty(fields, path, 'dtype', readNullable(readString)),
    readable: readProperty(fields, path, 'readable', readBoolean),
  }),
);

const readLiteralTarget: Decode<LiteralTargetKind> = readTagged<LiteralTargetKind>('kind', {
  expression: { fields: [], read: () => ({ kind: 'expression' }) },
  value: {
    fields: ['type'],
    read: (fields, path) => {
      const type = readProperty(fields, path, 'type', readString);
      switch (type) {
        case 'integer':
        case 'float':
        case 'string':
        case 'date':
        case 'any':
        case 'anyorlist':
          return { kind: 'value', type };
        default:
          throw new Error(`${path}: ${type} is no type of literal the contract names`);
      }
    },
  },
  duration: { fields: [], read: () => ({ kind: 'duration' }) },
  pattern: { fields: [], read: () => ({ kind: 'pattern' }) },
  timeZone: { fields: [], read: () => ({ kind: 'timeZone' }) },
  path: { fields: [], read: () => ({ kind: 'path' }) },
});

const readReading: Decode<CensusReading> = readRecord(
  ['target', 'literal', 'dtype'],
  (fields, path) => ({
    target: readProperty(fields, path, 'target', readLiteralTarget),
    literal: readProperty(fields, path, 'literal', readNullable(readString)),
    dtype: readProperty(fields, path, 'dtype', readNullable(readString)),
  }),
);

const readRule: Decode<CensusRule> = readRecord(['name', 'statement'], (fields, path) => ({
  name: readProperty(fields, path, 'name', readString),
  statement: readProperty(fields, path, 'statement', readString),
}));

const readNotKnown: Decode<CensusNotKnown> = readRecord(['name', 'because'], (fields, path) => ({
  name: readProperty(fields, path, 'name', readString),
  because: readProperty(fields, path, 'because', readString),
}));

const readState: Decode<CensusState> = readRecord(
  ['outcome', 'cause', 'rows', 'after'],
  (fields, path) => ({
    outcome: readProperty(fields, path, 'outcome', readString),
    cause: readProperty(fields, path, 'cause', readNullable(readString)),
    rows: readProperty(fields, path, 'rows', readString),
    after: readProperty(fields, path, 'after', readString),
  }),
);

const readCensus: Decode<Census> = readRecord(
  [
    'roots',
    'literalValues',
    'literalReadings',
    'parameterKinds',
    'valueTypes',
    'parameterShapes',
    'parameterForms',
    'optionKinds',
    'defaultKinds',
    'settingKinds',
    'dtypeClasses',
    'resultLengths',
    'afterKinds',
    'conditionStates',
    'resolutions',
    'causes',
    'refusalSources',
    'stages',
    'rules',
    'notKnown',
    'outcomes',
    'rowsStates',
    'changes',
    'states',
    'editAnswers',
    'problemKinds',
    'thingKinds',
    'valueKinds',
    'wanted',
    'inputKinds',
    'origins',
    'cells',
  ],
  (fields, path) => ({
    roots: readProperty(fields, path, 'roots', readList(readRoot)),
    literalValues: readProperty(fields, path, 'literalValues', readList(readLiteralValue)),
    literalReadings: readProperty(fields, path, 'literalReadings', readList(readReading)),
    parameterKinds: readProperty(fields, path, 'parameterKinds', readWords),
    valueTypes: readProperty(fields, path, 'valueTypes', readWords),
    parameterShapes: readProperty(fields, path, 'parameterShapes', readWords),
    parameterForms: readProperty(fields, path, 'parameterForms', readList(readForm)),
    optionKinds: readProperty(fields, path, 'optionKinds', readWords),
    defaultKinds: readProperty(fields, path, 'defaultKinds', readWords),
    settingKinds: readProperty(fields, path, 'settingKinds', readWords),
    dtypeClasses: readProperty(fields, path, 'dtypeClasses', readWords),
    resultLengths: readProperty(fields, path, 'resultLengths', readWords),
    afterKinds: readProperty(fields, path, 'afterKinds', readWords),
    conditionStates: readProperty(fields, path, 'conditionStates', readWords),
    resolutions: readProperty(fields, path, 'resolutions', readWords),
    causes: readProperty(fields, path, 'causes', readWords),
    refusalSources: readProperty(fields, path, 'refusalSources', readWords),
    stages: readProperty(fields, path, 'stages', readWords),
    rules: readProperty(fields, path, 'rules', readList(readRule)),
    notKnown: readProperty(fields, path, 'notKnown', readList(readNotKnown)),
    outcomes: readProperty(fields, path, 'outcomes', readWords),
    rowsStates: readProperty(fields, path, 'rowsStates', readWords),
    changes: readProperty(fields, path, 'changes', readWords),
    states: readProperty(fields, path, 'states', readList(readState)),
    editAnswers: readProperty(fields, path, 'editAnswers', readWords),
    problemKinds: readProperty(fields, path, 'problemKinds', readWords),
    thingKinds: readProperty(fields, path, 'thingKinds', readWords),
    valueKinds: readProperty(fields, path, 'valueKinds', readWords),
    wanted: readProperty(fields, path, 'wanted', readWords),
    inputKinds: readProperty(fields, path, 'inputKinds', readWords),
    origins: readProperty(fields, path, 'origins', readWords),
    cells: readProperty(fields, path, 'cells', readWords),
  }),
);

/** Reads the census the host wrote, refusing what is not one. */
export function decodeCensus(value: unknown): Census {
  return readCensus(value, ROOT);
}
