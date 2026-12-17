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
  NestedPosition,
  InsertionPointView,
  OuterPosition,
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
  ValueShapeView,
  VerdictView,
  WalkRefusalView,
  WalkView,
  StructView,
  WalkedExpressionView,
} from './contract';
import {
  CHANGES,
  CONDITION_STATES,
  NESTED_POSITIONS,
  OUTER_POSITIONS,
  RULE_NAMES,
  STAGES,
  VALUE_SHAPES,
} from './contract';
import type { Decode } from './decode';
import {
  ROOT,
  readBoolean,
  readCount,
  readField,
  readList,
  readNullable,
  readRecord,
  readString,
  readTagged,
  readWord,
} from './decode';
import { readFieldView, readValues } from './decode-node';

const readSegment: Decode<SegmentView> = readTagged<SegmentView>('kind', {
  parameter: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'parameter',
      name: readField(fields, path, 'name', readString),
    }),
  },
  item: {
    fields: ['index'],
    read: (fields, path) => ({ kind: 'item', index: readField(fields, path, 'index', readCount) }),
  },
  key: {
    fields: ['index'],
    read: (fields, path) => ({ kind: 'key', index: readField(fields, path, 'index', readCount) }),
  },
  value: {
    fields: ['index'],
    read: (fields, path) => ({
      kind: 'value',
      index: readField(fields, path, 'index', readCount),
    }),
  },
  start: { fields: [], read: () => ({ kind: 'start' }) },
  method: {
    fields: ['index'],
    read: (fields, path) => ({
      kind: 'method',
      index: readField(fields, path, 'index', readCount),
    }),
  },
});

export const readLocation: Decode<LocationView> = readRecord(
  ['stepIndex', 'stepId', 'path'],
  (fields, path) => ({
    stepIndex: readField(fields, path, 'stepIndex', readNullable(readCount)),
    stepId: readField(fields, path, 'stepId', readNullable(readString)),
    path: readField(fields, path, 'path', readList(readSegment)),
  }),
);

const readResolution: Decode<ResolutionView> = readTagged<ResolutionView>('kind', {
  dtype: {
    fields: ['dtype'],
    read: (fields, path) => ({
      kind: 'dtype',
      dtype: readField(fields, path, 'dtype', readString),
    }),
  },
  several: {
    fields: ['dtypes'],
    read: (fields, path) => ({
      kind: 'several',
      dtypes: readField(fields, path, 'dtypes', readList(readString)),
    }),
  },
  unfinished: { fields: [], read: () => ({ kind: 'unfinished' }) },
  noContext: { fields: [], read: () => ({ kind: 'noContext' }) },
  refused: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'refused',
      reason: readField(fields, path, 'reason', readString),
    }),
  },
});

const readExpressionDtypes: Decode<ExpressionDtypesView> = readRecord(
  ['location', 'start', 'methods'],
  (fields, path) => ({
    location: readField(fields, path, 'location', readLocation),
    start: readField(fields, path, 'start', readResolution),
    methods: readField(fields, path, 'methods', readList(readResolution)),
  }),
);

const readValueShape: Decode<ValueShapeView> = readWord(VALUE_SHAPES);

const readConditionState: Decode<ConditionStateView> = readWord(CONDITION_STATES);

export const readAfter: Decode<AfterView> = readTagged<AfterView>('kind', {
  start: { fields: [], read: () => ({ kind: 'start' }) },
  value: {
    fields: ['dtype', 'shape'],
    read: (fields, path) => ({
      kind: 'value',
      dtype: readField(fields, path, 'dtype', readString),
      shape: readField(fields, path, 'shape', readValueShape),
    }),
  },
  condition: {
    fields: ['state'],
    read: (fields, path) => ({
      kind: 'condition',
      state: readField(fields, path, 'state', readConditionState),
    }),
  },
});

const readOuter: Decode<OuterPosition> = readWord(OUTER_POSITIONS);

const readNested: Decode<NestedPosition> = readWord(NESTED_POSITIONS);

export const readContext: Decode<ContextView> = readRecord(['outer', 'nested'], (fields, path) => ({
  outer: readField(fields, path, 'outer', readOuter),
  nested: readField(fields, path, 'nested', readNullable(readNested)),
}));

export const readInsertionPoint: Decode<InsertionPointView> = readRecord(
  ['context', 'after'],
  (fields, path) => ({
    context: readField(fields, path, 'context', readContext),
    after: readField(fields, path, 'after', readAfter),
  }),
);

const readStage: Decode<StageView> = readWord(STAGES);

const readRule: Decode<RuleName> = readWord(RULE_NAMES);

const readRefusalSource: Decode<RefusalSourceView> = readTagged<RefusalSourceView>('by', {
  polars: {
    fields: ['stage'],
    read: (fields, path) => ({
      by: 'polars',
      stage: readField(fields, path, 'stage', readStage),
    }),
  },
  rule: {
    fields: ['rule'],
    read: (fields, path) => ({ by: 'rule', rule: readField(fields, path, 'rule', readRule) }),
  },
  structure: { fields: [], read: () => ({ by: 'structure' }) },
});

export const readRefusal: Decode<RefusalView> = readRecord(
  ['source', 'reason', 'statement', 'detail', 'polars'],
  (fields, path) => ({
    source: readField(fields, path, 'source', readRefusalSource),
    reason: readField(fields, path, 'reason', readString),
    statement: readField(fields, path, 'statement', readNullable(readString)),
    detail: readField(fields, path, 'detail', readNullable(readString)),
    polars: readField(fields, path, 'polars', readNullable(readString)),
  }),
);

const readCase: Decode<CaseView> = readRecord(['text', 'dtype'], (fields, path) => ({
  text: readField(fields, path, 'text', readString),
  dtype: readField(fields, path, 'dtype', readNullable(readString)),
}));

const readEnding: Decode<EndingView> = readTagged<EndingView>('kind', {
  allowed: { fields: [], read: () => ({ kind: 'allowed' }) },
  refused: {
    fields: ['refusal'],
    read: (fields, path) => ({
      kind: 'refused',
      refusal: readField(fields, path, 'refusal', readRefusal),
    }),
  },
  notKnown: {
    fields: ['because'],
    read: (fields, path) => ({
      kind: 'notKnown',
      because: readField(fields, path, 'because', readString),
    }),
  },
});

export const readVerdict: Decode<VerdictView> = readTagged<VerdictView>('kind', {
  allowed: {
    fields: ['result', 'shape', 'ending'],
    read: (fields, path) => ({
      kind: 'allowed',
      result: readField(fields, path, 'result', readNullable(readString)),
      shape: readField(fields, path, 'shape', readValueShape),
      ending: readField(fields, path, 'ending', readEnding),
    }),
  },
  refused: {
    fields: ['refusal'],
    read: (fields, path) => ({
      kind: 'refused',
      refusal: readField(fields, path, 'refusal', readRefusal),
    }),
  },
});

const readWalkedCall: Decode<WalkedCallView> = readRecord(
  ['follows', 'verdict'],
  (fields, path) => ({
    follows: readField(fields, path, 'follows', readNullable(readAfter)),
    verdict: readField(fields, path, 'verdict', readNullable(readVerdict)),
  }),
);

const readStruct: Decode<StructView> = readRecord(['dtype', 'fields'], (fields, path) => ({
  dtype: readField(fields, path, 'dtype', readString),
  fields: readField(fields, path, 'fields', readNullable(readList(readFieldView))),
}));

const readWalkedExpression: Decode<WalkedExpressionView> = readRecord(
  ['location', 'context', 'calls', 'insertionPoints', 'fields', 'ending'],
  (fields, path) => ({
    location: readField(fields, path, 'location', readLocation),
    context: readField(fields, path, 'context', readNullable(readContext)),
    calls: readField(fields, path, 'calls', readList(readWalkedCall)),
    insertionPoints: readField(
      fields,
      path,
      'insertionPoints',
      readList(readNullable(readInsertionPoint)),
    ),
    fields: readField(fields, path, 'fields', readList(readNullable(readStruct))),
    ending: readField(fields, path, 'ending', readNullable(readEnding)),
  }),
);

const readWalkRefusal: Decode<WalkRefusalView> = readRecord(
  ['location', 'refusal', 'atEnd', 'case'],
  (fields, path) => ({
    location: readField(fields, path, 'location', readLocation),
    refusal: readField(fields, path, 'refusal', readRefusal),
    atEnd: readField(fields, path, 'atEnd', readBoolean),
    case: readField(fields, path, 'case', readNullable(readCase)),
  }),
);

const readWalk: Decode<WalkView> = readRecord(
  ['expressions', 'refusal', 'notKnown'],
  (fields, path) => ({
    expressions: readField(fields, path, 'expressions', readList(readWalkedExpression)),
    refusal: readField(fields, path, 'refusal', readNullable(readWalkRefusal)),
    notKnown: readField(fields, path, 'notKnown', readNullable(readString)),
  }),
);

const readCause: Decode<CauseView> = readTagged<CauseView>('kind', {
  unknownTable: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'unknownTable',
      name: readField(fields, path, 'name', readString),
    }),
  },
  unknownInput: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'unknownInput',
      name: readField(fields, path, 'name', readString),
    }),
  },
  build: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'build',
      reason: readField(fields, path, 'reason', readString),
    }),
  },
  notAllowed: {
    fields: ['refusal'],
    read: (fields, path) => ({
      kind: 'notAllowed',
      refusal: readField(fields, path, 'refusal', readRefusal),
    }),
  },
  polars: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'polars',
      reason: readField(fields, path, 'reason', readString),
    }),
  },
});

const readColumnChange: Decode<ColumnChangeView> = readRecord(
  ['name', 'change'],
  (fields, path) => ({
    name: readField(fields, path, 'name', readString),
    change: readField(fields, path, 'change', readWord(CHANGES)),
  }),
);

const readColumnValues: Decode<ColumnValuesView> = readRecord(
  ['name', 'values'],
  (fields, path) => ({
    name: readField(fields, path, 'name', readString),
    values: readField(fields, path, 'values', readValues),
  }),
);

const readCountView: Decode<CountView> = readTagged<CountView>('kind', {
  notCounted: { fields: [], read: () => ({ kind: 'notCounted' }) },
  notReached: {
    fields: ['failed'],
    read: (fields, path) => ({
      kind: 'notReached',
      failed: readField(fields, path, 'failed', readString),
    }),
  },
  counted: {
    fields: ['received', 'kept', 'first'],
    read: (fields, path) => ({
      kind: 'counted',
      received: readField(fields, path, 'received', readCount),
      kept: readField(fields, path, 'kept', readCount),
      first: readField(fields, path, 'first', readList(readColumnValues)),
    }),
  },
  failed: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'failed',
      reason: readField(fields, path, 'reason', readString),
    }),
  },
});

const readOutcome: Decode<OutcomeView> = readTagged<OutcomeView>('status', {
  valid: {
    fields: ['columns', 'changes'],
    read: (fields, path) => ({
      status: 'valid',
      columns: readField(fields, path, 'columns', readList(readFieldView)),
      changes: readField(fields, path, 'changes', readList(readColumnChange)),
    }),
  },
  refused: {
    fields: ['location', 'cause', 'case'],
    read: (fields, path) => ({
      status: 'refused',
      location: readField(fields, path, 'location', readLocation),
      cause: readField(fields, path, 'cause', readCause),
      case: readField(fields, path, 'case', readNullable(readCase)),
    }),
  },
  incomplete: {
    fields: ['location'],
    read: (fields, path) => ({
      status: 'incomplete',
      location: readField(fields, path, 'location', readLocation),
    }),
  },
  notRun: {
    fields: ['blockedBy'],
    read: (fields, path) => ({
      status: 'notRun',
      blockedBy: readField(fields, path, 'blockedBy', readString),
    }),
  },
});

const readStepReport: Decode<StepReportView> = readRecord(
  ['id', 'summary', 'lazy', 'outcome', 'count', 'expressions', 'walk', 'atDefault'],
  (fields, path) => ({
    id: readField(fields, path, 'id', readString),
    summary: readField(fields, path, 'summary', readString),
    lazy: readField(fields, path, 'lazy', readBoolean),
    outcome: readField(fields, path, 'outcome', readOutcome),
    count: readField(fields, path, 'count', readCountView),
    expressions: readField(fields, path, 'expressions', readList(readExpressionDtypes)),
    walk: readField(fields, path, 'walk', readWalk),
    atDefault: readField(fields, path, 'atDefault', readList(readLocation)),
  }),
);

/** Reads what running a document reported: the columns it begins from, and each step. */
export const readRun: Decode<RunView> = readRecord(['source', 'steps'], (fields, path) => ({
  source: readField(fields, path, 'source', readList(readFieldView)),
  steps: readField(fields, path, 'steps', readList(readStepReport)),
}));

/**
 * Reads what a command sent as the report of a run.
 *
 * @throws {DecodeError} When it is not a report of a run, saying where and why.
 */
export function decodeRun(value: unknown): RunView {
  return readRun(value, ROOT);
}
