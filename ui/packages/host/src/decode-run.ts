/**
 * @file Reads what running a step document reported, as the host sends it.
 * See `RunView` in the contract.
 */

import type {
  AfterView,
  CaseView,
  CauseView,
  ColumnChangeView,
  ColumnValuesView,
  ConditionStateView,
  ContextView,
  CountView,
  EndingView,
  ExpressionDtypesView,
  NestedContextPosition,
  InsertionPointView,
  OuterContextPosition,
  OutcomeView,
  LocationView,
  RefusalSourceView,
  RefusalView,
  ResolutionView,
  RuleName,
  RunView,
  SegmentView,
  StageView,
  WalkedCallView,
  StepReportView,
  ResultLengthView,
  VerdictView,
  WalkRefusalView,
  WalkView,
  StructView,
  WalkedExpressionView,
} from './contract';
import {
  CHANGES,
  CONDITION_STATES,
  NESTED_CONTEXT_POSITIONS,
  OUTER_CONTEXT_POSITIONS,
  RULE_NAMES,
  STAGES,
  RESULT_LENGTHS,
} from './contract';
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
import { readNamedDtype, readValues } from './decode-node';

const readSegment: Decode<SegmentView> = readTagged<SegmentView>('kind', {
  parameter: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'parameter',
      name: readProperty(properties, path, 'name', readString),
    }),
  },
  item: {
    properties: ['index'],
    read: (properties, path) => ({
      kind: 'item',
      index: readProperty(properties, path, 'index', readCount),
    }),
  },
  key: {
    properties: ['index'],
    read: (properties, path) => ({
      kind: 'key',
      index: readProperty(properties, path, 'index', readCount),
    }),
  },
  value: {
    properties: ['index'],
    read: (properties, path) => ({
      kind: 'value',
      index: readProperty(properties, path, 'index', readCount),
    }),
  },
  root: { properties: [], read: () => ({ kind: 'root' }) },
  start: { properties: [], read: () => ({ kind: 'start' }) },
  writer: { properties: [], read: () => ({ kind: 'writer' }) },
  method: {
    properties: ['index'],
    read: (properties, path) => ({
      kind: 'method',
      index: readProperty(properties, path, 'index', readCount),
    }),
  },
});

export const readLocation: Decode<LocationView> = readRecord(
  ['stepIndex', 'stepId', 'path'],
  (properties, path) => ({
    stepIndex: readProperty(properties, path, 'stepIndex', readNullable(readCount)),
    stepId: readProperty(properties, path, 'stepId', readNullable(readString)),
    path: readProperty(properties, path, 'path', readList(readSegment)),
  }),
);

const readResolution: Decode<ResolutionView> = readTagged<ResolutionView>('kind', {
  dtype: {
    properties: ['dtype'],
    read: (properties, path) => ({
      kind: 'dtype',
      dtype: readProperty(properties, path, 'dtype', readString),
    }),
  },
  several: {
    properties: ['dtypes'],
    read: (properties, path) => ({
      kind: 'several',
      dtypes: readProperty(properties, path, 'dtypes', readList(readString)),
    }),
  },
  unfinished: { properties: [], read: () => ({ kind: 'unfinished' }) },
  noContext: { properties: [], read: () => ({ kind: 'noContext' }) },
  refused: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'refused',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
});

const readExpressionDtypes: Decode<ExpressionDtypesView> = readRecord(
  ['location', 'root', 'methods'],
  (properties, path) => ({
    location: readProperty(properties, path, 'location', readLocation),
    root: readProperty(properties, path, 'root', readResolution),
    methods: readProperty(properties, path, 'methods', readList(readResolution)),
  }),
);

const readResultLength: Decode<ResultLengthView> = readWord(RESULT_LENGTHS);

const readConditionState: Decode<ConditionStateView> = readWord(CONDITION_STATES);

export const readAfter: Decode<AfterView> = readTagged<AfterView>('kind', {
  root: { properties: [], read: () => ({ kind: 'root' }) },
  value: {
    properties: ['dtype', 'resultLength'],
    read: (properties, path) => ({
      kind: 'value',
      dtype: readProperty(properties, path, 'dtype', readString),
      resultLength: readProperty(properties, path, 'resultLength', readResultLength),
    }),
  },
  condition: {
    properties: ['state'],
    read: (properties, path) => ({
      kind: 'condition',
      state: readProperty(properties, path, 'state', readConditionState),
    }),
  },
});

const readOuter: Decode<OuterContextPosition> = readWord(OUTER_CONTEXT_POSITIONS);

const readNested: Decode<NestedContextPosition> = readWord(NESTED_CONTEXT_POSITIONS);

export const readContext: Decode<ContextView> = readRecord(
  ['outer', 'nested'],
  (properties, path) => ({
    outer: readProperty(properties, path, 'outer', readOuter),
    nested: readProperty(properties, path, 'nested', readNullable(readNested)),
  }),
);

export const readInsertionPoint: Decode<InsertionPointView> = readRecord(
  ['context', 'after', 'scalarAtSchemaResolution'],
  (properties, path) => ({
    context: readProperty(properties, path, 'context', readContext),
    after: readProperty(properties, path, 'after', readAfter),
    scalarAtSchemaResolution: readProperty(
      properties,
      path,
      'scalarAtSchemaResolution',
      readBoolean,
    ),
  }),
);

const readStage: Decode<StageView> = readWord(STAGES);

const readRule: Decode<RuleName> = readWord(RULE_NAMES);

const readRefusalSource: Decode<RefusalSourceView> = readTagged<RefusalSourceView>('by', {
  polars: {
    properties: ['stage'],
    read: (properties, path) => ({
      by: 'polars',
      stage: readProperty(properties, path, 'stage', readStage),
    }),
  },
  rule: {
    properties: ['rule'],
    read: (properties, path) => ({
      by: 'rule',
      rule: readProperty(properties, path, 'rule', readRule),
    }),
  },
  structure: { properties: [], read: () => ({ by: 'structure' }) },
});

export const readRefusal: Decode<RefusalView> = readRecord(
  ['source', 'reason', 'statement', 'detail', 'polars'],
  (properties, path) => ({
    source: readProperty(properties, path, 'source', readRefusalSource),
    reason: readProperty(properties, path, 'reason', readString),
    statement: readProperty(properties, path, 'statement', readNullable(readString)),
    detail: readProperty(properties, path, 'detail', readNullable(readString)),
    polars: readProperty(properties, path, 'polars', readNullable(readString)),
  }),
);

const readCase: Decode<CaseView> = readRecord(['text', 'dtype'], (properties, path) => ({
  text: readProperty(properties, path, 'text', readString),
  dtype: readProperty(properties, path, 'dtype', readNullable(readString)),
}));

const readEnding: Decode<EndingView> = readTagged<EndingView>('kind', {
  allowed: { properties: [], read: () => ({ kind: 'allowed' }) },
  refused: {
    properties: ['refusal'],
    read: (properties, path) => ({
      kind: 'refused',
      refusal: readProperty(properties, path, 'refusal', readRefusal),
    }),
  },
  notKnown: {
    properties: ['because'],
    read: (properties, path) => ({
      kind: 'notKnown',
      because: readProperty(properties, path, 'because', readString),
    }),
  },
});

export const readVerdict: Decode<VerdictView> = readTagged<VerdictView>('kind', {
  allowed: {
    properties: ['result', 'resultLength', 'ending'],
    read: (properties, path) => ({
      kind: 'allowed',
      result: readProperty(properties, path, 'result', readNullable(readString)),
      resultLength: readProperty(properties, path, 'resultLength', readResultLength),
      ending: readProperty(properties, path, 'ending', readEnding),
    }),
  },
  refused: {
    properties: ['refusal'],
    read: (properties, path) => ({
      kind: 'refused',
      refusal: readProperty(properties, path, 'refusal', readRefusal),
    }),
  },
});

const readWalkedCall: Decode<WalkedCallView> = readRecord(
  ['follows', 'verdict'],
  (properties, path) => ({
    follows: readProperty(properties, path, 'follows', readNullable(readAfter)),
    verdict: readProperty(properties, path, 'verdict', readNullable(readVerdict)),
  }),
);

const readStruct: Decode<StructView> = readRecord(['dtype', 'fields'], (properties, path) => ({
  dtype: readProperty(properties, path, 'dtype', readString),
  fields: readProperty(properties, path, 'fields', readNullable(readList(readNamedDtype))),
}));

const readWalkedExpression: Decode<WalkedExpressionView> = readRecord(
  ['location', 'context', 'calls', 'insertionPoints', 'fields', 'ending'],
  (properties, path) => ({
    location: readProperty(properties, path, 'location', readLocation),
    context: readProperty(properties, path, 'context', readNullable(readContext)),
    calls: readProperty(properties, path, 'calls', readList(readWalkedCall)),
    insertionPoints: readProperty(
      properties,
      path,
      'insertionPoints',
      readList(readNullable(readInsertionPoint)),
    ),
    fields: readProperty(properties, path, 'fields', readList(readNullable(readStruct))),
    ending: readProperty(properties, path, 'ending', readNullable(readEnding)),
  }),
);

const readWalkRefusal: Decode<WalkRefusalView> = readRecord(
  ['location', 'refusal', 'atEnd', 'case'],
  (properties, path) => ({
    location: readProperty(properties, path, 'location', readLocation),
    refusal: readProperty(properties, path, 'refusal', readRefusal),
    atEnd: readProperty(properties, path, 'atEnd', readBoolean),
    case: readProperty(properties, path, 'case', readNullable(readCase)),
  }),
);

const readWalk: Decode<WalkView> = readRecord(
  ['expressions', 'refusal', 'notKnown'],
  (properties, path) => ({
    expressions: readProperty(properties, path, 'expressions', readList(readWalkedExpression)),
    refusal: readProperty(properties, path, 'refusal', readNullable(readWalkRefusal)),
    notKnown: readProperty(properties, path, 'notKnown', readNullable(readString)),
  }),
);

const readCause: Decode<CauseView> = readTagged<CauseView>('kind', {
  unknownTable: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'unknownTable',
      name: readProperty(properties, path, 'name', readString),
    }),
  },
  unknownInput: {
    properties: ['name'],
    read: (properties, path) => ({
      kind: 'unknownInput',
      name: readProperty(properties, path, 'name', readString),
    }),
  },
  build: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'build',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
  notAllowed: {
    properties: ['refusal'],
    read: (properties, path) => ({
      kind: 'notAllowed',
      refusal: readProperty(properties, path, 'refusal', readRefusal),
    }),
  },
  polars: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'polars',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
});

const readColumnChange: Decode<ColumnChangeView> = readRecord(
  ['name', 'change'],
  (properties, path) => ({
    name: readProperty(properties, path, 'name', readString),
    change: readProperty(properties, path, 'change', readWord(CHANGES)),
  }),
);

const readColumnValues: Decode<ColumnValuesView> = readRecord(
  ['name', 'values'],
  (properties, path) => ({
    name: readProperty(properties, path, 'name', readString),
    values: readProperty(properties, path, 'values', readValues),
  }),
);

const readCountView: Decode<CountView> = readTagged<CountView>('kind', {
  notCounted: { properties: [], read: () => ({ kind: 'notCounted' }) },
  notReached: {
    properties: ['failed'],
    read: (properties, path) => ({
      kind: 'notReached',
      failed: readProperty(properties, path, 'failed', readString),
    }),
  },
  counted: {
    properties: ['received', 'kept', 'first'],
    read: (properties, path) => ({
      kind: 'counted',
      received: readProperty(properties, path, 'received', readCount),
      kept: readProperty(properties, path, 'kept', readCount),
      first: readProperty(properties, path, 'first', readList(readColumnValues)),
    }),
  },
  failed: {
    properties: ['reason'],
    read: (properties, path) => ({
      kind: 'failed',
      reason: readProperty(properties, path, 'reason', readString),
    }),
  },
});

const readOutcome: Decode<OutcomeView> = readTagged<OutcomeView>('status', {
  valid: {
    properties: ['columns', 'changes'],
    read: (properties, path) => ({
      status: 'valid',
      columns: readProperty(properties, path, 'columns', readList(readNamedDtype)),
      changes: readProperty(properties, path, 'changes', readList(readColumnChange)),
    }),
  },
  refused: {
    properties: ['location', 'cause', 'case'],
    read: (properties, path) => ({
      status: 'refused',
      location: readProperty(properties, path, 'location', readLocation),
      cause: readProperty(properties, path, 'cause', readCause),
      case: readProperty(properties, path, 'case', readNullable(readCase)),
    }),
  },
  incomplete: {
    properties: ['location'],
    read: (properties, path) => ({
      status: 'incomplete',
      location: readProperty(properties, path, 'location', readLocation),
    }),
  },
  notRun: {
    properties: ['blockedBy'],
    read: (properties, path) => ({
      status: 'notRun',
      blockedBy: readProperty(properties, path, 'blockedBy', readString),
    }),
  },
});

const readStepReport: Decode<StepReportView> = readRecord(
  ['id', 'summary', 'lazy', 'outcome', 'count', 'expressions', 'walk', 'atDefault'],
  (properties, path) => ({
    id: readProperty(properties, path, 'id', readString),
    summary: readProperty(properties, path, 'summary', readString),
    lazy: readProperty(properties, path, 'lazy', readBoolean),
    outcome: readProperty(properties, path, 'outcome', readOutcome),
    count: readProperty(properties, path, 'count', readCountView),
    expressions: readProperty(properties, path, 'expressions', readList(readExpressionDtypes)),
    walk: readProperty(properties, path, 'walk', readWalk),
    atDefault: readProperty(properties, path, 'atDefault', readList(readLocation)),
  }),
);

/** Reads what running a document reported: the columns it begins from, and each step. */
export const readRun: Decode<RunView> = readRecord(['source', 'steps'], (properties, path) => ({
  source: readProperty(properties, path, 'source', readList(readNamedDtype)),
  steps: readProperty(properties, path, 'steps', readList(readStepReport)),
}));

/**
 * Reads what a command sent as the report of a run.
 *
 * @throws {DecodeError} When it is not a report of a run, saying where and why.
 */
export function decodeRun(value: unknown): RunView {
  return readRun(value, ROOT);
}
