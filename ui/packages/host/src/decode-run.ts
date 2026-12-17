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
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'parameter',
      name: readProperty(fields, path, 'name', readString),
    }),
  },
  item: {
    fields: ['index'],
    read: (fields, path) => ({
      kind: 'item',
      index: readProperty(fields, path, 'index', readCount),
    }),
  },
  key: {
    fields: ['index'],
    read: (fields, path) => ({
      kind: 'key',
      index: readProperty(fields, path, 'index', readCount),
    }),
  },
  value: {
    fields: ['index'],
    read: (fields, path) => ({
      kind: 'value',
      index: readProperty(fields, path, 'index', readCount),
    }),
  },
  root: { fields: [], read: () => ({ kind: 'root' }) },
  method: {
    fields: ['index'],
    read: (fields, path) => ({
      kind: 'method',
      index: readProperty(fields, path, 'index', readCount),
    }),
  },
});

export const readLocation: Decode<LocationView> = readRecord(
  ['stepIndex', 'stepId', 'path'],
  (fields, path) => ({
    stepIndex: readProperty(fields, path, 'stepIndex', readNullable(readCount)),
    stepId: readProperty(fields, path, 'stepId', readNullable(readString)),
    path: readProperty(fields, path, 'path', readList(readSegment)),
  }),
);

const readResolution: Decode<ResolutionView> = readTagged<ResolutionView>('kind', {
  dtype: {
    fields: ['dtype'],
    read: (fields, path) => ({
      kind: 'dtype',
      dtype: readProperty(fields, path, 'dtype', readString),
    }),
  },
  several: {
    fields: ['dtypes'],
    read: (fields, path) => ({
      kind: 'several',
      dtypes: readProperty(fields, path, 'dtypes', readList(readString)),
    }),
  },
  unfinished: { fields: [], read: () => ({ kind: 'unfinished' }) },
  noContext: { fields: [], read: () => ({ kind: 'noContext' }) },
  refused: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'refused',
      reason: readProperty(fields, path, 'reason', readString),
    }),
  },
});

const readExpressionDtypes: Decode<ExpressionDtypesView> = readRecord(
  ['location', 'root', 'methods'],
  (fields, path) => ({
    location: readProperty(fields, path, 'location', readLocation),
    root: readProperty(fields, path, 'root', readResolution),
    methods: readProperty(fields, path, 'methods', readList(readResolution)),
  }),
);

const readResultLength: Decode<ResultLengthView> = readWord(RESULT_LENGTHS);

const readConditionState: Decode<ConditionStateView> = readWord(CONDITION_STATES);

export const readAfter: Decode<AfterView> = readTagged<AfterView>('kind', {
  root: { fields: [], read: () => ({ kind: 'root' }) },
  value: {
    fields: ['dtype', 'resultLength'],
    read: (fields, path) => ({
      kind: 'value',
      dtype: readProperty(fields, path, 'dtype', readString),
      resultLength: readProperty(fields, path, 'resultLength', readResultLength),
    }),
  },
  condition: {
    fields: ['state'],
    read: (fields, path) => ({
      kind: 'condition',
      state: readProperty(fields, path, 'state', readConditionState),
    }),
  },
});

const readOuter: Decode<OuterContextPosition> = readWord(OUTER_CONTEXT_POSITIONS);

const readNested: Decode<NestedContextPosition> = readWord(NESTED_CONTEXT_POSITIONS);

export const readContext: Decode<ContextView> = readRecord(['outer', 'nested'], (fields, path) => ({
  outer: readProperty(fields, path, 'outer', readOuter),
  nested: readProperty(fields, path, 'nested', readNullable(readNested)),
}));

export const readInsertionPoint: Decode<InsertionPointView> = readRecord(
  ['context', 'after'],
  (fields, path) => ({
    context: readProperty(fields, path, 'context', readContext),
    after: readProperty(fields, path, 'after', readAfter),
  }),
);

const readStage: Decode<StageView> = readWord(STAGES);

const readRule: Decode<RuleName> = readWord(RULE_NAMES);

const readRefusalSource: Decode<RefusalSourceView> = readTagged<RefusalSourceView>('by', {
  polars: {
    fields: ['stage'],
    read: (fields, path) => ({
      by: 'polars',
      stage: readProperty(fields, path, 'stage', readStage),
    }),
  },
  rule: {
    fields: ['rule'],
    read: (fields, path) => ({ by: 'rule', rule: readProperty(fields, path, 'rule', readRule) }),
  },
  structure: { fields: [], read: () => ({ by: 'structure' }) },
});

export const readRefusal: Decode<RefusalView> = readRecord(
  ['source', 'reason', 'statement', 'detail', 'polars'],
  (fields, path) => ({
    source: readProperty(fields, path, 'source', readRefusalSource),
    reason: readProperty(fields, path, 'reason', readString),
    statement: readProperty(fields, path, 'statement', readNullable(readString)),
    detail: readProperty(fields, path, 'detail', readNullable(readString)),
    polars: readProperty(fields, path, 'polars', readNullable(readString)),
  }),
);

const readCase: Decode<CaseView> = readRecord(['text', 'dtype'], (fields, path) => ({
  text: readProperty(fields, path, 'text', readString),
  dtype: readProperty(fields, path, 'dtype', readNullable(readString)),
}));

const readEnding: Decode<EndingView> = readTagged<EndingView>('kind', {
  allowed: { fields: [], read: () => ({ kind: 'allowed' }) },
  refused: {
    fields: ['refusal'],
    read: (fields, path) => ({
      kind: 'refused',
      refusal: readProperty(fields, path, 'refusal', readRefusal),
    }),
  },
  notKnown: {
    fields: ['because'],
    read: (fields, path) => ({
      kind: 'notKnown',
      because: readProperty(fields, path, 'because', readString),
    }),
  },
});

export const readVerdict: Decode<VerdictView> = readTagged<VerdictView>('kind', {
  allowed: {
    fields: ['result', 'resultLength', 'ending'],
    read: (fields, path) => ({
      kind: 'allowed',
      result: readProperty(fields, path, 'result', readNullable(readString)),
      resultLength: readProperty(fields, path, 'resultLength', readResultLength),
      ending: readProperty(fields, path, 'ending', readEnding),
    }),
  },
  refused: {
    fields: ['refusal'],
    read: (fields, path) => ({
      kind: 'refused',
      refusal: readProperty(fields, path, 'refusal', readRefusal),
    }),
  },
});

const readWalkedCall: Decode<WalkedCallView> = readRecord(
  ['follows', 'verdict'],
  (fields, path) => ({
    follows: readProperty(fields, path, 'follows', readNullable(readAfter)),
    verdict: readProperty(fields, path, 'verdict', readNullable(readVerdict)),
  }),
);

const readStruct: Decode<StructView> = readRecord(['dtype', 'fields'], (fields, path) => ({
  dtype: readProperty(fields, path, 'dtype', readString),
  fields: readProperty(fields, path, 'fields', readNullable(readList(readNamedDtype))),
}));

const readWalkedExpression: Decode<WalkedExpressionView> = readRecord(
  ['location', 'context', 'calls', 'insertionPoints', 'fields', 'ending'],
  (fields, path) => ({
    location: readProperty(fields, path, 'location', readLocation),
    context: readProperty(fields, path, 'context', readNullable(readContext)),
    calls: readProperty(fields, path, 'calls', readList(readWalkedCall)),
    insertionPoints: readProperty(
      fields,
      path,
      'insertionPoints',
      readList(readNullable(readInsertionPoint)),
    ),
    fields: readProperty(fields, path, 'fields', readList(readNullable(readStruct))),
    ending: readProperty(fields, path, 'ending', readNullable(readEnding)),
  }),
);

const readWalkRefusal: Decode<WalkRefusalView> = readRecord(
  ['location', 'refusal', 'atEnd', 'case'],
  (fields, path) => ({
    location: readProperty(fields, path, 'location', readLocation),
    refusal: readProperty(fields, path, 'refusal', readRefusal),
    atEnd: readProperty(fields, path, 'atEnd', readBoolean),
    case: readProperty(fields, path, 'case', readNullable(readCase)),
  }),
);

const readWalk: Decode<WalkView> = readRecord(
  ['expressions', 'refusal', 'notKnown'],
  (fields, path) => ({
    expressions: readProperty(fields, path, 'expressions', readList(readWalkedExpression)),
    refusal: readProperty(fields, path, 'refusal', readNullable(readWalkRefusal)),
    notKnown: readProperty(fields, path, 'notKnown', readNullable(readString)),
  }),
);

const readCause: Decode<CauseView> = readTagged<CauseView>('kind', {
  unknownTable: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'unknownTable',
      name: readProperty(fields, path, 'name', readString),
    }),
  },
  unknownInput: {
    fields: ['name'],
    read: (fields, path) => ({
      kind: 'unknownInput',
      name: readProperty(fields, path, 'name', readString),
    }),
  },
  build: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'build',
      reason: readProperty(fields, path, 'reason', readString),
    }),
  },
  notAllowed: {
    fields: ['refusal'],
    read: (fields, path) => ({
      kind: 'notAllowed',
      refusal: readProperty(fields, path, 'refusal', readRefusal),
    }),
  },
  polars: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'polars',
      reason: readProperty(fields, path, 'reason', readString),
    }),
  },
});

const readColumnChange: Decode<ColumnChangeView> = readRecord(
  ['name', 'change'],
  (fields, path) => ({
    name: readProperty(fields, path, 'name', readString),
    change: readProperty(fields, path, 'change', readWord(CHANGES)),
  }),
);

const readColumnValues: Decode<ColumnValuesView> = readRecord(
  ['name', 'values'],
  (fields, path) => ({
    name: readProperty(fields, path, 'name', readString),
    values: readProperty(fields, path, 'values', readValues),
  }),
);

const readCountView: Decode<CountView> = readTagged<CountView>('kind', {
  notCounted: { fields: [], read: () => ({ kind: 'notCounted' }) },
  notReached: {
    fields: ['failed'],
    read: (fields, path) => ({
      kind: 'notReached',
      failed: readProperty(fields, path, 'failed', readString),
    }),
  },
  counted: {
    fields: ['received', 'kept', 'first'],
    read: (fields, path) => ({
      kind: 'counted',
      received: readProperty(fields, path, 'received', readCount),
      kept: readProperty(fields, path, 'kept', readCount),
      first: readProperty(fields, path, 'first', readList(readColumnValues)),
    }),
  },
  failed: {
    fields: ['reason'],
    read: (fields, path) => ({
      kind: 'failed',
      reason: readProperty(fields, path, 'reason', readString),
    }),
  },
});

const readOutcome: Decode<OutcomeView> = readTagged<OutcomeView>('status', {
  valid: {
    fields: ['columns', 'changes'],
    read: (fields, path) => ({
      status: 'valid',
      columns: readProperty(fields, path, 'columns', readList(readNamedDtype)),
      changes: readProperty(fields, path, 'changes', readList(readColumnChange)),
    }),
  },
  refused: {
    fields: ['location', 'cause', 'case'],
    read: (fields, path) => ({
      status: 'refused',
      location: readProperty(fields, path, 'location', readLocation),
      cause: readProperty(fields, path, 'cause', readCause),
      case: readProperty(fields, path, 'case', readNullable(readCase)),
    }),
  },
  incomplete: {
    fields: ['location'],
    read: (fields, path) => ({
      status: 'incomplete',
      location: readProperty(fields, path, 'location', readLocation),
    }),
  },
  notRun: {
    fields: ['blockedBy'],
    read: (fields, path) => ({
      status: 'notRun',
      blockedBy: readProperty(fields, path, 'blockedBy', readString),
    }),
  },
});

const readStepReport: Decode<StepReportView> = readRecord(
  ['id', 'summary', 'lazy', 'outcome', 'count', 'expressions', 'walk', 'atDefault'],
  (fields, path) => ({
    id: readProperty(fields, path, 'id', readString),
    summary: readProperty(fields, path, 'summary', readString),
    lazy: readProperty(fields, path, 'lazy', readBoolean),
    outcome: readProperty(fields, path, 'outcome', readOutcome),
    count: readProperty(fields, path, 'count', readCountView),
    expressions: readProperty(fields, path, 'expressions', readList(readExpressionDtypes)),
    walk: readProperty(fields, path, 'walk', readWalk),
    atDefault: readProperty(fields, path, 'atDefault', readList(readLocation)),
  }),
);

/** Reads what running a document reported: the columns it begins from, and each step. */
export const readRun: Decode<RunView> = readRecord(['source', 'steps'], (fields, path) => ({
  source: readProperty(fields, path, 'source', readList(readNamedDtype)),
  steps: readProperty(fields, path, 'steps', readList(readStepReport)),
}));

/**
 * Reads what a command sent as the report of a run.
 *
 * @throws {DecodeError} When it is not a report of a run, saying where and why.
 */
export function decodeRun(value: unknown): RunView {
  return readRun(value, ROOT);
}
