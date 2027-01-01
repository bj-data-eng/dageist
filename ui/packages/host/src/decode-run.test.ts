import { describe, expect, it } from 'vitest';

import type { ExpressionDtypesView, RunView, SegmentView, StepReportView } from './contract';
import { DecodeError } from './decode';
import { decodeRun } from './decode-run';
import incompleteFixture from '../fixtures/step-report-incomplete.json';
import refusedFixture from '../fixtures/step-report-refused.json';
import reportFixture from '../fixtures/step-report.json';
import variantsFixture from '../fixtures/step-report-variants.json';
import { replaced, withProperty, without } from '../test-support/tamper';

// The fixtures are what the report of the host's `node_document` command holds for the document-timing steps,
// for a document with a step Polars refuses, and for one with a step still to be picked, written
// from Rust by its snapshot test. They are read as `unknown`, as the host's answer is, and the
// decoder is what says what they are.
const report: unknown = reportFixture;
const refused: unknown = refusedFixture;
const variants: unknown = variantsFixture;

/** The steps of a run. */
function stepsOf(run: RunView): readonly StepReportView[] {
  return run.steps;
}

function stepNamed(run: RunView, id: string): StepReportView {
  const found = stepsOf(run).find((step) => step.id === id);
  if (found === undefined) throw new Error(`no step ${id}`);
  return found;
}

/** The dtypes of the expression of `step` that is the argument at `path`. */
function expressionAt(step: StepReportView, path: readonly SegmentView[]): ExpressionDtypesView {
  const found = step.expressions.find(
    (expression) => JSON.stringify(expression.location.path) === JSON.stringify(path),
  );
  if (found === undefined) throw new Error(`no expression at ${JSON.stringify(path)}`);
  return found;
}

/** The expression a step computes into its first new column: the value of the first pair. */
const FIRST_VALUE: readonly SegmentView[] = [
  { kind: 'parameter', name: 'named_exprs' },
  { kind: 'value', index: 0 },
];

function refusal(value: unknown): DecodeError {
  try {
    decodeRun(value);
  } catch (error) {
    if (error instanceof DecodeError) return error;
    throw error;
  }
  throw new Error('the value was not refused');
}

describe('the report of running the document-timing steps', () => {
  const run = decodeRun(report);

  it('has a step for each of the twelve, valid, and only the pivot collects', () => {
    expect(stepsOf(run).map((step) => step.id)).toEqual([
      'sort',
      'step_index',
      'resolved_at',
      'received_at',
      'resolved_day',
      'days_open',
      'a_days',
      'join',
      'sla_status',
      'flag',
      'holiday_count',
      'pivot',
    ]);
    for (const step of stepsOf(run)) {
      expect(step.outcome.status, step.id).toBe('valid');
      expect(step.lazy, step.id).toBe(step.id !== 'pivot');
    }
  });

  it('gives the columns each step leaves, by the engine short dtype', () => {
    expect(run.source.map((column) => column.name)).toEqual([
      'document_id',
      'timestamp',
      'step_to',
      'owner',
      'row_days',
    ]);
    const pivot = stepNamed(run, 'pivot').outcome;
    expect(pivot).toEqual({
      status: 'valid',
      columns: [
        { name: 'document_id', dtype: 'String' },
        { name: 'Intake', dtype: 'Int64' },
        { name: 'Review', dtype: 'Int64' },
        { name: 'Pending', dtype: 'Int64' },
        { name: 'Complete', dtype: 'Int64' },
      ],
      changes: [
        { name: 'Intake', change: 'added' },
        { name: 'Review', change: 'added' },
        { name: 'Pending', change: 'added' },
        { name: 'Complete', change: 'added' },
      ],
    });
    const added = stepNamed(run, 'received_at').outcome;
    expect(added.status === 'valid' && added.columns.slice(5)).toEqual([
      { name: 'step_index', dtype: 'UInt32' },
      { name: 'resolved_at', dtype: 'Datetime(us)' },
      { name: 'received_at', dtype: 'Datetime(us)' },
    ]);
  });

  it('counts the rows each step kept of those it received, and writes the first values it added', () => {
    expect(stepNamed(run, 'sort').count).toEqual({
      kind: 'counted',
      received: 7,
      kept: 7,
      first: [],
    });
    expect(stepNamed(run, 'resolved_day').count).toEqual({
      kind: 'counted',
      received: 7,
      kept: 7,
      first: [
        {
          name: 'resolved_day',
          values: { shown: [null, '2026-03-02', '2026-03-03', '2026-03-05'], more: 3 },
        },
      ],
    });
    // Two documents are what the seven rows make of the pivot.
    const pivot = stepNamed(run, 'pivot').count;
    expect(pivot.kind === 'counted' && [pivot.received, pivot.kept]).toEqual([7, 2]);
  });

  it('gives the dtype after each method of an expression and where the expression is', () => {
    // `days_open` takes the difference of two timestamps, a duration, and its total days.
    expect(expressionAt(stepNamed(run, 'days_open'), FIRST_VALUE)).toEqual({
      location: {
        stepIndex: 5,
        stepId: 'days_open',
        path: [
          { kind: 'parameter', name: 'named_exprs' },
          { kind: 'value', index: 0 },
        ],
      },
      root: { kind: 'dtype', dtype: 'Datetime(us)' },
      methods: [
        { kind: 'dtype', dtype: 'Duration(us)' },
        { kind: 'dtype', dtype: 'Int64' },
      ],
    });
  });

  it('says a condition has no dtype until it has its then, and element has none outside a pivot', () => {
    expect(expressionAt(stepNamed(run, 'a_days'), FIRST_VALUE).root).toEqual({
      kind: 'unfinished',
    });
    const aggregate = expressionAt(stepNamed(run, 'pivot'), [
      { kind: 'parameter', name: 'aggregate_function' },
    ]);
    expect(aggregate.root).toEqual({ kind: 'noContext' });
    expect(aggregate.methods).toEqual([{ kind: 'noContext' }]);
  });

  it('gives what the tables say of each call of an expression', () => {
    const walked = stepNamed(run, 'resolved_day').walk.expressions[0];
    expect(walked?.context).toEqual({ outer: 'select', nested: null });
    expect(walked?.calls[1]?.follows).toEqual({
      kind: 'value',
      dtype: 'Datetime(us)',
      resultLength: 'frameLength',
    });
    expect(walked?.calls[1]?.verdict).toEqual({
      kind: 'allowed',
      result: 'Date',
      resultLength: 'frameLength',
      ending: { kind: 'allowed' },
    });
    expect(walked?.ending).toEqual({ kind: 'allowed' });
    expect(stepNamed(run, 'resolved_day').walk.refusal).toBeNull();
  });

  it('asks the tables about every step of the sample, so none says it could not be asked', () => {
    // A numeric literal without an explicit dtype, as `shift(1)` and `otherwise 0` hold, is asked
    // as the dtype Polars gives it, and a connected input as a literal of its dtype.
    for (const step of run.steps) {
      expect(step.walk.notKnown, step.id).toBeNull();
    }
  });

  it('asks the tables about an expression whose root is a connected list, as a literal of its dtype', () => {
    // `holidays` is a list of dates: a count of values of a date of its own. Its length is a scalar.
    const walked = stepNamed(run, 'holiday_count').walk.expressions[0];
    expect(stepNamed(run, 'holiday_count').walk.notKnown).toBeNull();
    expect(walked?.calls[0]).toEqual({
      follows: { kind: 'root' },
      verdict: {
        kind: 'allowed',
        result: 'Date',
        resultLength: 'counted',
        ending: { kind: 'allowed' },
      },
    });
    expect(walked?.calls[1]?.follows).toEqual({
      kind: 'value',
      dtype: 'Date',
      resultLength: 'counted',
    });
    expect(walked?.calls[1]?.verdict).toEqual({
      kind: 'allowed',
      result: 'UInt32',
      resultLength: 'scalar',
      ending: { kind: 'allowed' },
    });
    expect(walked?.insertionPoints).toEqual([
      {
        context: { outer: 'select', nested: null },
        after: { kind: 'value', dtype: 'Date', resultLength: 'counted' },
        scalarAtSchemaResolution: false,
      },
      {
        context: { outer: 'select', nested: null },
        after: { kind: 'value', dtype: 'UInt32', resultLength: 'scalar' },
        scalarAtSchemaResolution: true,
      },
    ]);
  });
});

describe('the summary of each step', () => {
  const run = decodeRun(report);

  it('gives each step what it works on, as the engine wrote it', () => {
    expect(stepNamed(run, 'sort')).toMatchObject({ summary: 'by document_id, timestamp' });
    expect(stepNamed(run, 'step_index')).toMatchObject({ summary: 'step_index' });
    expect(stepNamed(run, 'join')).toMatchObject({ summary: 'step_sla on step_to' });
    expect(stepNamed(run, 'pivot')).toMatchObject({ summary: 'on step_to' });
  });

  it('refuses a step that lacks its summary or has one that is not a string', () => {
    expect(() => decodeRun(without(report, ['steps', 0], 'summary'))).toThrow(DecodeError);
    expect(() => decodeRun(replaced(report, ['steps', 0, 'summary'], 3))).toThrow(DecodeError);
  });
});

describe('the arguments of a step that are at their default', () => {
  it('are the locations the engine names, whether or not the step ran', () => {
    const run = decodeRun(report);
    // The sample gives the first argument of `shift` its default of 1, and no other step an
    // argument equal to its default.
    expect(stepNamed(run, 'resolved_at').atDefault).toEqual([
      {
        stepIndex: 2,
        stepId: 'resolved_at',
        path: [
          { kind: 'parameter', name: 'named_exprs' },
          { kind: 'value', index: 0 },
          { kind: 'method', index: 0 },
          { kind: 'parameter', name: 'n' },
        ],
      },
    ]);
    expect(stepNamed(run, 'sort').atDefault).toEqual([]);
    expect(stepNamed(decodeRun(variants), 'variants').atDefault).toHaveLength(2);
  });

  it('are refused where the field is missing or holds something that is not a location', () => {
    expect(refusal(without(report, ['steps', 0], 'atDefault')).message).toBe(
      '$.steps[0]: is missing the key "atDefault"',
    );
    expect(refusal(replaced(report, ['steps', 2, 'atDefault', 0, 'stepIndex'], -1)).message).toBe(
      '$.steps[2].atDefault[0].stepIndex: must be a non-negative integer, not -1',
    );
  });
});

describe('the report of a document with a step the tables refuse', () => {
  const run = decodeRun(refused);

  it('locates the refusal at the method, with the words the tables recorded of Polars', () => {
    const outcome = stepNamed(run, 'total').outcome;
    if (outcome.status !== 'refused') throw new Error('the step was not refused');
    expect(outcome.location).toEqual({
      stepIndex: 1,
      stepId: 'total',
      path: [
        { kind: 'parameter', name: 'named_exprs' },
        { kind: 'value', index: 0 },
        { kind: 'method', index: 0 },
      ],
    });
    if (outcome.cause.kind !== 'notAllowed') {
      throw new Error('the step was not refused by the tables');
    }
    expect(outcome.cause.refusal.source).toEqual({ by: 'polars', stage: 'schemaResolution' });
    expect(outcome.cause.refusal.reason).toBe('`sum` operation not supported for dtype `str`');
  });

  it('splits the reason into Polars error alone, and names the column the sum was applied to', () => {
    const outcome = stepNamed(run, 'total').outcome;
    if (outcome.status !== 'refused' || outcome.cause.kind !== 'notAllowed') {
      throw new Error('the step was not refused by the tables');
    }
    expect(outcome.cause.refusal).toMatchObject({
      statement: null,
      detail: null,
      polars: '`sum` operation not supported for dtype `str`',
    });
    expect(outcome.case).toEqual({ text: 'pl.col("document_id")', dtype: 'String' });
  });

  it('does not run the step after it, and names the one that blocked it', () => {
    expect(stepNamed(run, 'after').outcome).toEqual({ status: 'notRun', blockedBy: 'total' });
    expect(stepNamed(run, 'sort').outcome.status).toBe('valid');
  });

  it('gives the refusal the tables found and who made it', () => {
    const walk = stepNamed(run, 'total').walk;
    expect(walk.refusal).toEqual({
      location: {
        stepIndex: 1,
        stepId: 'total',
        path: [
          { kind: 'parameter', name: 'named_exprs' },
          { kind: 'value', index: 0 },
          { kind: 'method', index: 0 },
        ],
      },
      refusal: {
        source: { by: 'polars', stage: 'schemaResolution' },
        reason: '`sum` operation not supported for dtype `str`',
        statement: null,
        detail: null,
        polars: '`sum` operation not supported for dtype `str`',
      },
      atEnd: false,
      case: { text: 'pl.col("document_id")', dtype: 'String' },
    });
    // The expression is walked to the call that is refused and no further, so it has no end.
    expect(walk.expressions[0]?.ending).toBeNull();
  });
});

describe('the report of a document with a step that holds something still to be picked', () => {
  const run = decodeRun(incompleteFixture);
  const steps = run.steps;

  it('says the step is incomplete at the root of the expression that is a hole', () => {
    expect(steps.map((step) => step.outcome.status)).toEqual(['valid', 'incomplete', 'notRun']);
    expect(steps[1]?.outcome).toEqual({
      status: 'incomplete',
      location: {
        stepIndex: 1,
        stepId: 'later',
        path: [
          { kind: 'parameter', name: 'named_exprs' },
          { kind: 'value', index: 0 },
          { kind: 'method', index: 0 },
          { kind: 'parameter', name: 'n' },
          { kind: 'root' },
        ],
      },
    });
  });

  it('says the next step was not run, and because of which', () => {
    expect(steps[2]?.outcome).toEqual({ status: 'notRun', blockedBy: 'later' });
  });

  it('walks the incomplete step up to the hole: the shift stands after a timestamp', () => {
    const value = steps[1]?.walk.expressions.find(
      (expression) => expression.location.path.length === 2,
    );
    expect(value?.insertionPoints[0]).toEqual({
      context: { outer: 'select', nested: null },
      after: { kind: 'value', dtype: 'Datetime(us)', resultLength: 'frameLength' },
      scalarAtSchemaResolution: false,
    });
  });
});

describe('the report built by hand for the variants no document gives together', () => {
  // The host writes it from views it builds itself, so each variant is read in the shape the
  // host really serializes it, and each expectation below is written out by hand.
  const run = decodeRun(variants);
  const refusedCause = (id: string) => {
    const outcome = stepNamed(run, id).outcome;
    if (outcome.status !== 'refused') throw new Error(`${id} was not refused`);
    return outcome.cause;
  };

  it('reads a root that has several columns', () => {
    expect(stepNamed(run, 'variants').expressions[0]).toEqual({
      location: {
        stepIndex: 0,
        stepId: 'variants',
        path: [
          { kind: 'parameter', name: 'named_exprs' },
          { kind: 'key', index: 1 },
          { kind: 'root' },
        ],
      },
      root: { kind: 'several', dtypes: ['Int64', 'String'] },
      methods: [{ kind: 'refused', reason: 'no' }],
    });
  });

  it('reads a condition that has been chained, and a context two positions deep', () => {
    const walked = stepNamed(run, 'variants').walk.expressions[0];
    expect(walked?.context).toEqual({ outer: 'filter', nested: 'over.order_by' });
    expect(walked?.calls).toEqual([
      {
        follows: { kind: 'condition', state: 'chainedWhen' },
        verdict: {
          kind: 'refused',
          refusal: {
            source: { by: 'structure' },
            reason: 'the reason',
            statement: null,
            detail: null,
            polars: null,
          },
        },
      },
      { follows: { kind: 'condition', state: 'chainedThen' }, verdict: null },
    ]);
    expect(walked?.insertionPoints).toEqual([
      {
        context: { outer: 'sort', nested: null },
        after: { kind: 'condition', state: 'chainedThen' },
        scalarAtSchemaResolution: false,
      },
      null,
    ]);
  });

  it('reads an ending the tables do not know and a refusal at the end', () => {
    const walk = stepNamed(run, 'variants').walk;
    expect(walk.expressions[0]?.ending).toEqual({
      kind: 'notKnown',
      because: 'the dtype is not known',
    });
    expect(walk.refusal?.refusal.source).toEqual({ by: 'polars', stage: 'emptyExecution' });
    expect(walk.refusal?.atEnd).toBe(true);
    expect(walk.notKnown).toBe('why');
    expect(stepNamed(run, 'variants').lazy).toBe(false);
  });

  it('reads each cause a step can be refused with', () => {
    expect(refusedCause('unknown_table')).toEqual({ kind: 'unknownTable', name: 'nope' });
    expect(refusedCause('unknown_input')).toEqual({ kind: 'unknownInput', name: 'none' });
    expect(refusedCause('build')).toEqual({ kind: 'build', reason: 'a parameter is missing' });
    expect(refusedCause('rule')).toEqual({
      kind: 'notAllowed',
      refusal: {
        source: { by: 'rule', rule: 'element-only-in-a-body' },
        reason: 'the reason',
        statement: null,
        detail: null,
        polars: null,
      },
    });
    expect(refusedCause('rows_stage')).toEqual({
      kind: 'notAllowed',
      refusal: {
        source: { by: 'polars', stage: 'execution' },
        reason: 'the reason',
        statement: null,
        detail: null,
        polars: 'the reason',
      },
    });
    expect(refusedCause('ruled')).toEqual({
      kind: 'notAllowed',
      refusal: {
        source: { by: 'rule', rule: 'element-only-in-a-body' },
        reason: 'the statement: the detail',
        statement: 'the statement',
        detail: 'the detail',
        polars: 'the error',
      },
    });
    // Polars refuses a step that the tables allow, which a step the tables refuse never comes to.
    expect(refusedCause('polars')).toEqual({ kind: 'polars', reason: 'the reason' });
  });

  it('reads the case of a refusal, whether or not it has a dtype, and `null` at the step itself', () => {
    const caseOf = (id: string): unknown => {
      const outcome = stepNamed(run, id).outcome;
      return outcome.status === 'refused' ? outcome.case : undefined;
    };
    expect(caseOf('ruled')).toEqual({ text: 'pl.col("a")', dtype: 'Int64' });
    expect(caseOf('parameter')).toEqual({ text: 'other', dtype: null });
    expect(caseOf('at_the_step')).toBeNull();
    const atTheStep = stepNamed(run, 'at_the_step').outcome;
    expect(atTheStep.status === 'refused' && atTheStep.location.path).toEqual([]);
    expect(stepNamed(run, 'variants').walk.refusal?.case).toEqual({
      text: 'pl.col("a")',
      dtype: 'Int64',
    });
  });

  it('locates a refusal at the root of an expression', () => {
    const outcome = stepNamed(run, 'build').outcome;
    expect(outcome.status === 'refused' && outcome.location).toEqual({
      stepIndex: 1,
      stepId: 'build',
      path: [{ kind: 'root' }],
    });
  });
});

describe('a report that is not what the host sends', () => {
  it('is refused where the status is not one the host has', () => {
    expect(refusal(replaced(report, ['steps', 3, 'outcome', 'status'], 'skipped')).message).toBe(
      '$.steps[3].outcome.status: must be one of "valid", "refused", "incomplete", "notRun", not "skipped"',
    );
  });

  it('is refused where a field has another kind', () => {
    expect(refusal(replaced(report, ['steps', 0, 'lazy'], 'yes')).message).toBe(
      '$.steps[0].lazy: must be a Boolean, not a string',
    );
    expect(
      refusal(replaced(report, ['steps', 0, 'outcome', 'columns', 0, 'dtype'], null)).message,
    ).toBe('$.steps[0].outcome.columns[0].dtype: must be a string, not null');
    expect(refusal([]).message).toBe('$: must be an object, not an array');
  });

  it('is refused where a position is not a non-negative integer', () => {
    expect(
      refusal(replaced(report, ['steps', 4, 'expressions', 0, 'location', 'path', 1, 'index'], -1))
        .message,
    ).toBe(
      '$.steps[4].expressions[0].location.path[1].index: must be a non-negative integer, not -1',
    );
    expect(
      refusal(replaced(report, ['steps', 4, 'expressions', 0, 'location', 'stepIndex'], 1.5))
        .problem,
    ).toBe('must be a non-negative integer, not 1.5');
  });

  it('is refused where a field is missing or one the contract lacks is there', () => {
    expect(refusal(without(report, ['steps', 2, 'walk'], 'notKnown')).message).toBe(
      '$.steps[2].walk: is missing the key "notKnown"',
    );
    expect(refusal(withProperty(report, ['steps', 2, 'walk'], 'cost', 1)).message).toBe(
      '$.steps[2].walk: has the key "cost", which the contract lacks',
    );
    expect(refusal(without(report, [], 'source')).message).toBe('$: is missing the key "source"');
  });

  it('is refused where a rule, a context or a dtype resolution is not one the engine has', () => {
    const source = ['steps', 1, 'walk', 'refusal', 'refusal', 'source'];
    expect(refusal(replaced(refused, source, { by: 'rule', rule: 'no-such-rule' })).problem).toBe(
      'must be one of "pivot-aggregate-gives-one-value", "condition-predicate-is-boolean", "decimal-scale-is-in-range", "duration-is-valid", "element-dtype-is-implemented", "element-dtype-is-measured", "cast-gives-the-named-dtype", "dtype-of-each-value-is-read", "nested-structs-share-fields", "element-only-in-a-body", "aggregated-body-is-no-constant", "list-filter-predicate-is-boolean", "body-gives-one-column", "array-eval-body-is-length-preserving", "column-in-a-body-meets-the-rows", "rolling-stands-in-no-element-body", "arg-sort-by-names-its-first-key", "filter-predicate-is-boolean", "folded-function-is-no-join-key", "group-keys-depend-on-the-table", "join-key-names-are-not-repeated", "join-where-predicate-is-elementwise", "join-where-predicate-is-no-selection", "join-where-takes-a-predicate", "key-flags-are-one-for-each-key", "key-is-elementwise", "key-matches-the-values", "literal-beside-values-in-a-group", "moments-share-a-zone", "parameter-takes-one-value", "pattern-is-valid", "range-is-valid", "replacement-values-match-in-number", "time-zone-is-valid", "values-meet-in-count", "vertical-concat-columns-match", "window-input-is-not-counted", "window-input-is-not-widened", "arrays-meet-at-one-width", "field-index-is-in-the-struct", "field-is-of-the-struct", "field-names-fit-the-struct", "one-column-is-needed", "written-names-are-distinct", "struct-is-filled-forward-or-backward", "time-format-is-readable", "struct-arithmetic-needs-numbers", "to-struct-names-are-distinct", "is-in-takes-a-list", "item-takes-one-value", "having-gives-one-value", "integer-base-is-in-range", "having-casts-to-boolean", "grouped-names-are-distinct", "kept-order-needs-keys-of-the-rows", "nanosecond-moment-is-held", "zfill-width-fits", "lookup-list-is-typed", "group-window-reads-the-table", "open-number-floor-divisor-becomes-numeric", "moment-is-not-shifted-in-an-open-number", "struct-is-no-bound-of-a-literal", "struct-key-is-not-filled-with-a-number", "array-cut-is-of-a-constant", "place-is-not-a-struct", "array-place-is-in-the-width", "array-cut-keeps-its-dtype", "array-interpolate-keeps-its-dtype", "rolling-key-matches-the-values", "rolling-min-samples-fits-the-window", "rolling-values-are-not-a-struct", "strptime-dtype-is-a-time", "ewm-decay-is-valid", "nanosecond-moment-has-a-year", "seed-is-unsigned", "json-path-is-valid", "json-encode-takes-no-binary", "bound-needs-a-dtype", "angle-is-not-of-a-struct", "append-without-upcast-meets-one-dtype", "concat-arr-meets-one-dtype", "align-shared-columns-are-keys", "align-takes-a-common-column", "concat-casts-to-the-supertype", "concat-decimals-are-one-dtype", "concat-takes-no-strict", "format-places-are-the-arguments", "typed-list-elements-fit-their-dtype", "typed-list-is-given-a-list-dtype", "typed-list-meets-one-dtype", "unique-keys-are-not-empty", "unique-key-is-not-a-bare-value", "fill-null-takes-a-value-or-a-strategy", "fill-null-limit-needs-a-direction", "shift-fill-meets-the-shifted-dtype", "categories-are-the-same", "enum-literal-is-a-category", "enum-fill-takes-no-string-literal", "bin-argument-is-valid", "bin-breaks-are-valid", "bin-count-is-within-bounds", "bin-count-takes-numeric", "bin-labels-are-one-for-each-bin", "cat-method-takes-categories", "cat-to-takes-categories", "cat-to-takes-codes", "gather-indices-are-whole-numbers", "exclude-follows-a-selection", "explode-takes-a-column", "explode-takes-lists-and-arrays", "unnest-takes-structs", "unnest-fields-meet-no-column", "unpivot-names-meet-no-column", "unpivot-values-share-a-dtype", "update-columns-share-a-dtype", "update-keys-are-paired", "update-key-names-are-not-repeated", "asof-by-column-is-not-nested-alone", "asof-by-columns-share-a-dtype", "asof-by-is-not-empty", "asof-by-names-are-paired-once", "asof-key-is-ordered", "asof-keys-are-paired", "asof-nearest-needs-a-distance", "asof-tolerance-fits-the-key", "asof-tolerance-is-a-distance", "asof-tolerance-is-not-scaled", "hist-bins-are-no-string-or-struct", "hist-bins-increase", "hist-takes-bins-or-a-bin-count", "holidays-are-a-list-of-dates", "week-mask-has-a-business-day", "week-mask-is-seven-flags", "flat-number-is-no-list", "overlapping-is-not-leftmost", "replacement-list-meets-the-patterns", "replacement-lists-hold-no-null", "reshape-dimensions-are-valid", "alias-is-no-join-key", "name-keep-needs-a-column", "column-place-is-in-the-table", "one-or-zero-fits-the-dtype", "pivot-aggregate-reads-no-column", "reinterpret-takes-signed-or-a-dtype", "open-number-is-not-reinterpreted", "sample-takes-n-or-a-fraction", "first-sorted-column-is-in-the-table", "date-diff-takes-dates-or-times", "array-width-is-a-literal", "time-range-bound-is-no-struct", "matched-column-casts-to-its-dtype", "schema-columns-are-in-the-table", "table-columns-are-in-the-schema", "path-is-not-empty", "path-is-not-a-url", "path-does-not-begin-with-a-tilde", "path-has-no-parent-part", "relative-path-has-plain-parts", "relative-path-needs-a-workspace", "row-count-is-unsigned", "row-index-offset-fits-the-index", "schema-columns-are-named-once", "row-index-name-is-no-schema-column", "csv-byte-is-one-byte", "quote-char-differs", "comment-prefix-is-not-empty", "infer-schema-length-is-bounded", "new-columns-are-named-once", "new-columns-beside-schema-need-a-header", "schema-overrides-stand-without-schema", "ignored-extra-columns-are-truncated", "reader-reads-the-dtype", "row-index-name-is-no-line-column", "window-index-is-a-column", "window-index-is-a-date-or-integer", "window-key-gives-each-row-a-value", "weekday-start-needs-a-date", "infer-schema-length-is-positive", "compression-level-fits-the-compression", "size-in-rows-fits-the-index", "data-page-size-is-unsigned", "metadata-keys-are-named-once", "metadata-keeps-arrow-schema", "parquet-struct-has-a-field", "json-lines-hold-no-binary", "csv-byte-stands-apart-from-values", "csv-column-dtype-is-written", "external-compression-level-fits-the-compression", "csv-table-has-a-column", "csv-writer-byte-is-one-byte", "csv-writer-quote-char-differs", "cumulative-eval-body-is-scalar", "cumulative-eval-body-keeps-its-dtype", "cumulative-eval-body-reads-no-column-in-a-group", "cumulative-eval-follows-no-scalar-in-a-group", "field-stands-in-a-struct-body", "field-stands-in-no-element-body", "struct-body-meets-the-rows", "literal-struct-in-a-group-takes-literals", "struct-body-follows-no-field-of-one-value-in-a-group", "struct-body-keeps-its-dtype-over-no-group", "struct-of-one-value-takes-operators-in-a-group", "cumulative-eval-min-samples-is-unsigned", "cumulative-eval-window-reads-no-column", "extension-fits-the-compression", "float-precision-fits", "line-terminator-ends-a-row", "null-value-needs-no-quotes", "scientific-decimal-comma-needs-a-precision", "temporal-format-needs-no-quotes", not "no-such-rule"',
    );
    expect(
      refusal(
        replaced(report, ['steps', 4, 'walk', 'expressions', 0, 'context', 'outer'], 'nowhere'),
      ).path,
    ).toBe('$.steps[4].walk.expressions[0].context.outer');
    expect(
      refusal(replaced(report, ['steps', 4, 'expressions', 0, 'root'], { kind: 'maybe' })).path,
    ).toBe('$.steps[4].expressions[0].root.kind');
  });

  it('is refused where a part of a refusal or its case is not a string or null', () => {
    const refusalAt = ['steps', 1, 'walk', 'refusal', 'refusal'];
    for (const part of ['statement', 'detail', 'polars']) {
      expect(refusal(replaced(refused, [...refusalAt, part], 3)).message).toBe(
        `$.steps[1].walk.refusal.refusal.${part}: must be a string, not a number`,
      );
      expect(refusal(without(refused, refusalAt, part)).message).toBe(
        `$.steps[1].walk.refusal.refusal: is missing the key "${part}"`,
      );
    }
    expect(refusal(replaced(refused, ['steps', 1, 'outcome', 'case'], 'pl.col')).message).toBe(
      '$.steps[1].outcome.case: must be an object, not a string',
    );
    expect(
      refusal(replaced(refused, ['steps', 1, 'outcome', 'case', 'dtype'], ['String'])).message,
    ).toBe('$.steps[1].outcome.case.dtype: must be a string, not an array');
    expect(
      refusal(replaced(refused, ['steps', 1, 'walk', 'refusal', 'case', 'text'], null)).message,
    ).toBe('$.steps[1].walk.refusal.case.text: must be a string, not null');
    expect(refusal(without(refused, ['steps', 1, 'outcome'], 'case')).message).toBe(
      '$.steps[1].outcome: is missing the key "case"',
    );
  });

  it('is refused where a field is one the contract lacks or is missing one it has', () => {
    expect(refusal(withProperty(report, [], 'status', 'run')).message).toBe(
      '$: has the key "status", which the contract lacks',
    );
    expect(refusal(without(report, [], 'source')).message).toBe('$: is missing the key "source"');
  });
});

// A report written by hand for what no one document gives together: each way a step's rows were
// counted, and a step that replaced a column.
function handWrittenStep(count: unknown): unknown {
  return {
    id: 'add',
    summary: 'slow',
    lazy: true,
    outcome: {
      status: 'valid',
      columns: [
        { name: 'owner', dtype: 'String' },
        { name: 'slow', dtype: 'Boolean' },
      ],
      changes: [
        { name: 'owner', change: 'replaced' },
        { name: 'slow', change: 'added' },
      ],
    },
    count,
    expressions: [],
    walk: { expressions: [], refusal: null, notKnown: null },
    atDefault: [],
  };
}

const COUNTED = {
  kind: 'counted',
  received: 7,
  kept: 4,
  first: [{ name: 'slow', values: { shown: ['true', null], more: 2 } }],
};

function runOf(count: unknown): unknown {
  return { source: [], steps: [handWrittenStep(count)] };
}

describe('the columns a step changed and how its rows were counted', () => {
  it('are read as the host sends them, each way a count can be', () => {
    for (const count of [
      COUNTED,
      { kind: 'notCounted' },
      { kind: 'notReached', failed: 'date' },
      { kind: 'failed', reason: 'no' },
    ]) {
      expect(stepsOf(decodeRun(runOf(count)))[0]).toEqual(handWrittenStep(count));
    }
  });

  it('are refused for a change, a count or a value that the contract does not name', () => {
    const changed = replaced(
      runOf(COUNTED),
      ['steps', 0, 'outcome', 'changes', 0, 'change'],
      'removed',
    );
    expect(refusal(changed).message).toBe(
      '$.steps[0].outcome.changes[0].change: must be one of "added", "replaced", not "removed"',
    );
    expect(
      refusal(replaced(runOf(COUNTED), ['steps', 0, 'count', 'kind'], 'partial')).message,
    ).toBe(
      '$.steps[0].count.kind: must be one of "notCounted", "notReached", "counted", "failed", not "partial"',
    );
    expect(refusal(replaced(runOf(COUNTED), ['steps', 0, 'count', 'kept'], 'four')).message).toBe(
      '$.steps[0].count.kept: must be an integer, not a string',
    );
    expect(refusal(replaced(runOf(COUNTED), ['steps', 0, 'count', 'received'], -1)).message).toBe(
      '$.steps[0].count.received: must be a non-negative integer, not -1',
    );
    expect(
      refusal(without(runOf(COUNTED), ['steps', 0, 'count', 'first', 0, 'values'], 'more')).message,
    ).toBe('$.steps[0].count.first[0].values: is missing the key "more"');
    expect(
      refusal(withProperty(runOf({ kind: 'notCounted' }), ['steps', 0, 'count'], 'kept', 1))
        .message,
    ).toBe('$.steps[0].count: has the key "kept", which the contract lacks');
    expect(
      refusal(
        replaced(runOf({ kind: 'notReached', failed: 'date' }), ['steps', 0, 'count', 'failed'], 3),
      ).message,
    ).toBe('$.steps[0].count.failed: must be a string, not a number');
    expect(refusal(without(runOf(COUNTED), ['steps', 0], 'count')).message).toBe(
      '$.steps[0]: is missing the key "count"',
    );
    expect(refusal(without(runOf(COUNTED), ['steps', 0, 'outcome'], 'changes')).message).toBe(
      '$.steps[0].outcome: is missing the key "changes"',
    );
  });
});
