import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView, DocumentStepView, StepReportView } from '@dageist/host';
import { decodeDocumentState, decodeRun, HostError } from '@dageist/host';

import documentFixture from '../../../host/fixtures/node-document.json';
import incompleteFixture from '../../../host/fixtures/step-report-incomplete.json';
import refusedFixture from '../../../host/fixtures/step-report-refused.json';
import variantsFixture from '../../../host/fixtures/step-report-variants.json';
import type { Path } from './doc';
import { itemSegment, methodSegment, parameterSegment, pathKey, valueSegment } from './doc';
import type { ExpressionDtypes, PreparedRun, PreparedStep } from './report';
import {
  isChanged,
  methodHint,
  prepareRun,
  rowEndOf,
  rowsFailure,
  rowsToShow,
  sayingOf,
} from './report';

// What the host reports of the document-timing steps, and what the editor shows of it. The fixtures
// are written from Rust; the expectations are written by hand from what the steps do.
const held = decodeDocumentState(documentFixture);
const prepared = prepareRun(held.document.steps, held.run);

/** The step called `id`, prepared. */
function stepOf(run: PreparedRun, id: string): PreparedStep {
  const found = run.steps.find((step) => step.id === id);
  if (found === undefined) throw new Error(`no step ${id}`);
  return found;
}

/** Steps with these names, which is all a report of them needs of the document. */
function named(...ids: string[]): DocumentStepView[] {
  return ids.map((id) => ({
    id,
    call: { entry: 'DataFrame.select', arguments: [] },
    methods: [],
  }));
}

/** The way to the expression a column is made from, in a `with_columns`. */
const COLUMN: Path = [parameterSegment('named_exprs'), valueSegment(0)];

/** The position a method stands at, in a select, after a value of `dtype`. */
function selectAfter(dtype: string, resultLength: 'scalar' | 'frameLength' | 'counted') {
  return {
    context: { outer: 'select', nested: null },
    after: { kind: 'value', dtype, resultLength },
    scalarAtSchemaResolution: resultLength === 'scalar',
  } as const;
}

/** What the editor says of a step in one line, with nothing beneath it. */
function said(message: string): { readonly text: string; readonly parts: readonly [] } {
  return { text: message, parts: [] };
}

describe('the columns the editor shows after each step', () => {
  it('are the engine’s columns of the step, and the columns a step is given are the step before’s', () => {
    expect(prepared.source).toEqual(held.run.source);
    expect(stepOf(prepared, 'sort').before).toEqual(held.run.source);
    expect(stepOf(prepared, 'step_index').before).toEqual(stepOf(prepared, 'sort').after);
    expect(
      stepOf(prepared, 'step_index').after.map((column) => `${column.name}:${column.dtype}`),
    ).toEqual([
      'document_id:String',
      'timestamp:Datetime(us)',
      'step_to:String',
      'owner:String',
      'row_days:Int64',
      'step_index:UInt32',
    ]);
  });

  it('say which columns a step added, as the engine reports them', () => {
    expect(stepOf(prepared, 'sort').changes).toEqual([]);
    expect(stepOf(prepared, 'step_index').changes).toEqual([
      { name: 'step_index', change: 'added' },
    ]);
    expect(stepOf(prepared, 'join').changes).toEqual([{ name: 'sla_days', change: 'added' }]);
    expect(stepOf(prepared, 'pivot').changes).toEqual(
      ['Intake', 'Review', 'Pending', 'Complete'].map((name) => ({ name, change: 'added' })),
    );
  });

  it('say a column is replaced where the engine says so', () => {
    const variants = decodeRun(variantsFixture);
    const run = prepareRun(named(...variants.steps.map((step) => step.id)), variants);

    expect(stepOf(run, 'variants').changes).toEqual([
      { name: 'a', change: 'replaced' },
      { name: 'b', change: 'added' },
    ]);
  });

  it('say which steps stay lazy, as the engine reports it', () => {
    expect(stepOf(prepared, 'join').lazy).toBe(true);
    expect(stepOf(prepared, 'pivot').lazy).toBe(false);
  });
});

describe('the rows each step kept and the first values it added', () => {
  it('are how many rows the step kept of those it received, where the engine counted them', () => {
    expect(stepOf(prepared, 'sort').rows).toEqual({ received: 7, kept: 7 });
    // Seven document rows make two documents.
    expect(stepOf(prepared, 'pivot').rows).toEqual({ received: 7, kept: 2 });
  });

  it('are the first values of each column a step changed, as one line of the strings the engine wrote', () => {
    // A null is a dash, and a column with more values than are shown ends in an ellipsis.
    expect(stepOf(prepared, 'step_index').first).toEqual(
      new Map([['step_index', '1, 2, 3, 4, …']]),
    );
    expect(stepOf(prepared, 'resolved_day').first).toEqual(
      new Map([['resolved_day', '—, 2026-03-02, 2026-03-03, 2026-03-05, …']]),
    );
    expect(stepOf(prepared, 'join').first).toEqual(new Map([['sla_days', '1, 1, 2, 3, …']]));
    // The two rows of the pivot are all there are: no ellipsis.
    expect(stepOf(prepared, 'pivot').first).toEqual(
      new Map([
        ['Intake', '0, 0'],
        ['Review', '1, 2'],
        ['Pending', '2, —'],
        ['Complete', '2, 2'],
      ]),
    );
  });

  it('are `null` for a step the engine did not count, or could not run on the rows', () => {
    const variants = decodeRun(variantsFixture);
    const run = prepareRun(named(...variants.steps.map((step) => step.id)), variants);

    expect(stepOf(run, 'unknown_table')).toMatchObject({ rows: null, rowsProblem: null });
    expect(stepOf(run, 'failed')).toMatchObject({ rows: null, first: new Map() });
    expect(stepOf(run, 'variants').rows).toEqual({ received: 9, kept: 6 });
  });
});

describe('a step the engine did not run on the rows because an earlier step failed there', () => {
  const variants = decodeRun(variantsFixture);
  const found = variants.steps.find((step) => step.id === 'failed');
  if (found === undefined) throw new Error('no failed step');
  const failed: StepReportView = found;
  /** The step `failed` followed by a step Polars accepts, which the host says was not reached. */
  function after(named_: string): PreparedRun {
    const reached: StepReportView = {
      ...failed,
      id: 'later',
      count: { kind: 'notReached', failed: named_ },
    };
    return prepareRun(named('failed', 'later'), { ...variants, steps: [failed, reached] });
  }

  it('is valid, was not counted, and says which step failed there', () => {
    expect(stepOf(after('failed'), 'later')).toMatchObject({
      status: 'valid',
      rows: null,
      first: new Map(),
      rowsProblem: 'Not run on the sample rows: step 1 failed on them.',
    });
  });

  it('is said to be after a step before it where the step that failed is not in the document', () => {
    expect(stepOf(after('gone'), 'later').rowsProblem).toBe(
      'Not run on the sample rows: a step before it failed on them.',
    );
  });

  it('is said as a matter beside its row, as a step that failed there is', () => {
    expect(sayingOf(stepOf(after('failed'), 'later'))).toEqual({
      says: 'problem',
      lines: [said('Not run on the sample rows: step 1 failed on them.')],
    });
  });
});

describe('a step the engine could not run on the rows', () => {
  it('is valid, and says what went wrong', () => {
    const variants = decodeRun(variantsFixture);
    const run = prepareRun(named(...variants.steps.map((step) => step.id)), variants);

    expect(stepOf(run, 'failed')).toMatchObject({
      status: 'valid',
      rowsProblem: 'Could not be run on the sample rows: no rows',
    });
  });

  it('is `null` for the steps that were counted', () => {
    for (const step of prepared.steps) {
      expect(step, step.id).toMatchObject({ rowsProblem: null });
    }
  });
});

describe('the dtype the editor shows after each method of an expression', () => {
  it('is the engine’s dtype after the root of the expression and after each method, with where each stands', () => {
    expect(stepOf(prepared, 'step_index').expressionDtypes.get(pathKey(COLUMN))).toEqual({
      root: 'String',
      methods: ['UInt32', 'UInt32'],
      // After a string, then after a count, for each row, twice.
      insertionPoints: [
        selectAfter('String', 'frameLength'),
        selectAfter('UInt32', 'frameLength'),
        selectAfter('UInt32', 'frameLength'),
      ],
      // No value there is a struct.
      fields: [null, null, null],
    });
    expect(stepOf(prepared, 'resolved_day').expressionDtypes.get(pathKey(COLUMN))).toMatchObject({
      root: 'Datetime(us)',
      methods: ['Date'],
    });
  });

  it('is the dtype of the condition, for an expression whose root is a when', () => {
    const test: Path = [
      ...COLUMN,
      { kind: 'root' },
      parameterSegment('predicates'),
      { kind: 'item', index: 0 },
    ];

    expect(stepOf(prepared, 'a_days').expressionDtypes.get(pathKey(test))).toMatchObject({
      root: 'String',
      methods: ['Boolean'],
    });
  });

  it('is the dtype of the root input of an expression, with the methods that follow it', () => {
    expect(stepOf(prepared, 'holiday_count').expressionDtypes.get(pathKey(COLUMN))).toEqual({
      root: 'Date',
      methods: ['UInt32'],
      // A list of dates is a count of values of its own. Its length is a scalar.
      insertionPoints: [selectAfter('Date', 'counted'), selectAfter('UInt32', 'scalar')],
      fields: [null, null],
    });
  });

  it('is `null` where the engine gives no dtype', () => {
    // `element` has no dtype outside the cell of a pivot.
    expect(
      stepOf(prepared, 'pivot').expressionDtypes.get(
        pathKey([parameterSegment('aggregate_function')]),
      ),
    ).toMatchObject({ root: null, methods: [null] });
  });

  it('holds the arguments of a method as expressions of their own, by their ways', () => {
    const other: Path = [...COLUMN, methodSegment(0), parameterSegment('other')];

    expect(stepOf(prepared, 'days_open').expressionDtypes.get(pathKey(other))).toMatchObject({
      root: 'Datetime(us)',
      methods: [],
    });
  });
});

describe('a refusal', () => {
  // The documents sorted, then a sum of a string column, which the tables refuse, then a step never
  // run.
  const run = prepareRun(named('sort', 'total', 'after'), decodeRun(refusedFixture));

  it('is shown on the way it marks: here, the method the engine refused', () => {
    expect(stepOf(run, 'total')).toMatchObject({ status: 'refused' });
    expect(stepOf(run, 'total').problemAt).toEqual([...COLUMN, methodSegment(0)]);
  });

  it('says what Polars said of it, as far as the first paragraph, which is before its plan', () => {
    expect(stepOf(run, 'total').problem).toBe('`sum` operation not supported for dtype `str`');
  });

  it('says beneath it what the sum was applied to, and not Polars error a second time', () => {
    // The reason is Polars' error alone, which is the line itself.
    expect(stepOf(run, 'total').problemParts).toEqual([
      { kind: 'case', text: 'pl.col("document_id")', dtype: 'String' },
    ]);
  });

  it('gives the step the columns it was given, and the next step is not run', () => {
    const total = stepOf(run, 'total');

    expect(total.after).toEqual(total.before);
    expect(stepOf(run, 'after')).toMatchObject({
      status: 'notRun',
      problem: 'Not run: step 2 was refused.',
      problemAt: null,
    });
  });

  it('leaves the steps before it as they were', () => {
    expect(stepOf(run, 'sort')).toMatchObject({ status: 'valid', problem: null });
  });

  it('has no dtype for the expression, as a step the tables refuse is not planned', () => {
    expect(stepOf(run, 'total').expressionDtypes.get(pathKey(COLUMN))).toMatchObject({
      root: null,
      methods: [],
    });
  });

  it('shows the dtype the walk gives before each method where no dtype is built', () => {
    const refusedExpression = stepOf(run, 'total').expressionDtypes.get(pathKey(COLUMN));

    // The sum of a string column: the walk puts the sum after a value of dtype String.
    expect(refusedExpression?.insertionPoints[0]).toEqual(selectAfter('String', 'frameLength'));
    expect(methodHint(refusedExpression, 0)).toBe('after a value of dtype String');
  });

  it('says a Struct by the fields the walk gives it, not by the dtype the tables measured', () => {
    const expression: ExpressionDtypes = {
      root: null,
      methods: [],
      insertionPoints: [selectAfter('Struct(x: Int64, y: String)', 'frameLength')],
      fields: [
        {
          dtype: 'Struct(document_id: String, count: UInt32)',
          fields: [
            { name: 'document_id', dtype: 'String' },
            { name: 'count', dtype: 'UInt32' },
          ],
        },
      ],
    };
    expect(methodHint(expression, 0)).toBe(
      'after a value of dtype Struct(document_id: String, count: UInt32)',
    );
    expect(methodHint({ ...expression, fields: [{ dtype: 'Struct', fields: null }] }, 0)).toBe(
      'after a value of dtype Struct',
    );
  });

  it('shows the dtype in and the dtype out of a method of a step that was planned, not a class', () => {
    const planned = stepOf(prepared, 'step_index').expressionDtypes.get(pathKey(COLUMN));

    expect(methodHint(planned, 0)).toBe('String → UInt32');
    expect(methodHint(planned, 1)).toBe('UInt32 → UInt32');
  });

  it('shows nothing of a method whose position the walk did not give, or of an expression the engine did not report', () => {
    const refusedExpression = stepOf(run, 'total').expressionDtypes.get(pathKey(COLUMN));

    // The position after the refused method is not known, and no method stands after it.
    expect(methodHint(refusedExpression, 1)).toBeNull();
    expect(methodHint(undefined, 0)).toBeNull();
  });
});

describe('what the engine says of why it refused', () => {
  const variants = decodeRun(variantsFixture);
  const run = prepareRun(named(...variants.steps.map((step) => step.id)), variants);

  it('is put in words by the kind of cause', () => {
    expect(stepOf(run, 'unknown_table').problem).toBe('There is no table "nope".');
    expect(stepOf(run, 'unknown_input').problem).toBe('There is no input "none".');
    expect(stepOf(run, 'build').problem).toBe('a parameter is missing');
    expect(stepOf(run, 'rule').problem).toBe('the reason');
    expect(stepOf(run, 'rows_stage').problem).toBe('the reason');
    expect(stepOf(run, 'polars').problem).toBe('the reason');
  });

  it('is the statement of a refusal that has one, with the case, the detail and Polars error beneath', () => {
    expect(stepOf(run, 'ruled').problem).toBe('the statement');
    expect(stepOf(run, 'ruled').problemParts).toEqual([
      { kind: 'case', text: 'pl.col("a")', dtype: 'Int64' },
      { kind: 'detail', text: 'the detail' },
      { kind: 'polars', text: 'the error' },
    ]);
  });

  it('is the reason of a refusal that has no statement, with the case alone beneath', () => {
    // A refusal of a rule its parts were not found in is drawn whole, as it was.
    expect(stepOf(run, 'rule').problemParts).toEqual([
      { kind: 'case', text: 'pl.col("a")', dtype: null },
    ]);
    expect(stepOf(run, 'rows_stage').problemParts).toEqual([
      { kind: 'case', text: 'pl.col("a")', dtype: null },
    ]);
    expect(stepOf(run, 'parameter')).toMatchObject({
      problem: 'There is no table "nope".',
      problemParts: [{ kind: 'case', text: 'other', dtype: null }],
    });
  });

  it('says nothing beneath a refusal of the step itself, which has no case', () => {
    expect(stepOf(run, 'at_the_step')).toMatchObject({ problem: 'the reason', problemParts: [] });
  });
});

describe('a step with a parameter that is not set', () => {
  const run = prepareRun(named('sort', 'later', 'after'), decodeRun(incompleteFixture));

  it('is said to be incomplete, naming the parameter at the location the report gives', () => {
    expect(run.steps.map((step) => step.status)).toEqual(['valid', 'incomplete', 'notRun']);
    expect(stepOf(run, 'later').problem).toBe('Parameter `n` is not set.');
    expect(stepOf(run, 'later').problemAt).toEqual([
      ...COLUMN,
      methodSegment(0),
      parameterSegment('n'),
      { kind: 'root' },
    ]);
  });

  it('keeps the positions of the expression before the hole, where the argument would stand', () => {
    // The shift stands after the timestamp, for each row.
    expect(stepOf(run, 'later').expressionDtypes.get(pathKey(COLUMN))?.insertionPoints[0]).toEqual(
      selectAfter('Datetime(us)', 'frameLength'),
    );
  });

  it('gives the step the columns it was given', () => {
    expect(stepOf(run, 'later').after).toEqual(stepOf(run, 'later').before);
  });

  it('says why the step after it was not run', () => {
    expect(stepOf(run, 'after').problem).toBe('Not run: parameter `n` of step 2 is not set.');
  });
});

/** The steps with one `with_columns`, or one sort, that is incomplete at `path`. */
function problemOf(made: CallView, path: Path): string | null {
  const incomplete = decodeRun(incompleteFixture);
  const run = prepareRun([{ id: 'later', call: made, methods: [] }], {
    ...incomplete,
    steps: incomplete.steps
      .filter((step) => step.id === 'later')
      .map((step) => ({
        ...step,
        outcome: {
          status: 'incomplete',
          location: { stepIndex: 0, stepId: 'later', path: [...path] },
        },
      })),
  });
  return stepOf(run, 'later').problem;
}
/** An expression with no root yet. */
const HOLE = { kind: 'expression', root: { kind: 'hole' }, methods: [] } as const;
/** A new column `total` whose expression has no root yet. */
const NEW_TOTAL: CallView = {
  entry: 'LazyFrame.with_columns',
  arguments: [
    {
      parameter: 'named_exprs',
      value: {
        kind: 'pairs',
        pairs: [{ key: { kind: 'columns', names: ['total'] }, value: HOLE }],
      },
    },
  ],
};

/** A sort by `items`. */
function sortBy(...items: ArgumentView[]): CallView {
  return {
    entry: 'LazyFrame.sort',
    arguments: [{ parameter: 'by', value: { kind: 'list', items } }],
  };
}

describe('where in a step an argument is not set', () => {
  it('is said by the name of the expression, and by the parameter inside it', () => {
    expect(problemOf(NEW_TOTAL, [...COLUMN, { kind: 'root' }])).toBe(
      'The expression of `total` is not set.',
    );
    expect(problemOf(NEW_TOTAL, [...COLUMN, methodSegment(0), parameterSegment('other')])).toBe(
      'Parameter `other` is not set, in the expression of `total`.',
    );
  });

  it('is said by the index of an item, counted from 1, where a list holds more than one', () => {
    const second: Path = [parameterSegment('by'), itemSegment(1), { kind: 'root' }];
    expect(problemOf(sortBy(HOLE, HOLE), second)).toBe('Item 2 of parameter `by` is not set.');
    expect(
      problemOf(sortBy(HOLE), [parameterSegment('by'), itemSegment(0), { kind: 'root' }]),
    ).toBe('Parameter `by` is not set.');
  });
});

describe('a step that is incomplete at a location that names no parameter', () => {
  const incomplete = decodeRun(incompleteFixture);
  const run = prepareRun(named('sort', 'later', 'after'), {
    ...incomplete,
    steps: incomplete.steps.map((step) =>
      step.outcome.status === 'incomplete'
        ? {
            ...step,
            outcome: { ...step.outcome, location: { ...step.outcome.location, path: [] } },
          }
        : step,
    ),
  });

  it('is said to have an argument that is not set', () => {
    expect(stepOf(run, 'later').problem).toBe('An argument of the step is not set.');
  });

  it('says of the step after it that an argument of the step is not set', () => {
    expect(stepOf(run, 'after').problem).toBe('Not run: an argument of step 2 is not set.');
  });
});

describe('the summary the engine wrote of the steps', () => {
  it('is shown for each step the report is of', () => {
    expect(stepOf(prepared, 'sort').summary).toBe('by document_id, timestamp');
    expect(prepared.steps.every((step) => step.summary.length > 0)).toBe(true);
  });
});

describe('the arguments that are at their default', () => {
  it('are the ways the engine reported, by key, for the step or the method that holds them', () => {
    // The sample gives `shift` its default of 1, the only argument at its default in the steps.
    expect(stepOf(prepared, 'resolved_at').atDefault).toEqual(
      new Set([pathKey([...COLUMN, methodSegment(0), parameterSegment('n')])]),
    );
    expect(stepOf(prepared, 'sort').atDefault).toEqual(new Set());
  });
});

describe('the words for a step that has no rows', () => {
  const step = stepOf(prepared, 'sort');

  it('follow the kind of the failure, not its message', () => {
    expect(rowsFailure('noSuchStep', 'there is no step "x"', null)).toBe(
      'The selected step is not in the step document yet.',
    );
    expect(rowsFailure('limit', 'a preview holds at most 1000 rows', null)).toBe(
      'There are more rows than the preview can show.',
    );
    expect(rowsFailure('stale', 'the document is at revision 3', null)).toBe(
      'The steps changed; the rows are asked for again.',
    );
  });

  it('say why the step was refused or not run when the report has said', () => {
    const refusedStep = { ...step, status: 'refused' as const, problem: 'the reason' };

    expect(rowsFailure('refused', 'previewing the rows: …', refusedStep)).toBe('the reason');
    expect(rowsFailure('notRun', 'previewing the rows: …', refusedStep)).toBe('the reason');
    expect(rowsFailure('refused', 'previewing the rows: …', null)).toBe(
      'The selected step was refused.',
    );
  });

  it('keep the message of a failure that has no kind of its own', () => {
    expect(rowsFailure('failed', 'could not collect the rows', null)).toBe(
      'could not collect the rows',
    );
    expect(rowsFailure('unknownName', 'the catalogue has no entry Expr.nothing', null)).toBe(
      'the catalogue has no entry Expr.nothing',
    );
  });
});

describe('the rows shown after a step is chosen', () => {
  const rows = { columns: [{ name: 'a', dtype: 'Int64' }], rows: [['1']] };
  const step = stepOf(prepared, 'sort');

  it('are those the engine gave for that step', () => {
    expect(rowsToShow({ step: 'sort', outcome: { ok: true, answer: rows } }, 'sort', step)).toEqual(
      { kind: 'rows', columns: rows.columns, rows: rows.rows },
    );
  });

  it('are `null` yet when the answer is for another step, whether it holds rows or a failure', () => {
    const failed = new HostError('rows_after_step', 'refused', 'previewing the rows: …');

    expect(
      rowsToShow({ step: 'sort', outcome: { ok: true, answer: rows } }, 'join', step),
    ).toBeNull();
    expect(
      rowsToShow({ step: 'sort', outcome: { ok: false, error: failed } }, 'join', step),
    ).toBeNull();
    expect(rowsToShow(null, 'join', step)).toBeNull();
  });

  it('say why there are none by the kind of the failure for the step that was chosen', () => {
    const failed = new HostError('rows_after_step', 'refused', 'previewing the rows: …');
    const refusedStep = { ...step, status: 'refused' as const, problem: 'the reason' };

    expect(
      rowsToShow({ step: 'sort', outcome: { ok: false, error: failed } }, 'sort', refusedStep),
    ).toEqual({ kind: 'message', text: 'the reason' });
  });

  it('keep the message of a failure that is not the host’s', () => {
    expect(
      rowsToShow(
        { step: 'sort', outcome: { ok: false, error: new Error('no network') } },
        'sort',
        step,
      ),
    ).toEqual({ kind: 'message', text: 'no network' });
  });
});

describe('what the editor says of a step beside its row', () => {
  const refused = decodeRun(refusedFixture);
  const refusedRun = prepareRun(named(...refused.steps.map((step) => step.id)), refused);
  const incomplete = decodeRun(incompleteFixture);
  const incompleteRun = prepareRun(named(...incomplete.steps.map((step) => step.id)), incomplete);
  const variants = decodeRun(variantsFixture);
  const variantsRun = prepareRun(named(...variants.steps.map((step) => step.id)), variants);

  it('is that its rows were counted, for a step the engine ran on the rows', () => {
    expect(sayingOf(stepOf(prepared, 'sort'))).toEqual({ says: 'rows' });
    expect(sayingOf(stepOf(prepared, 'pivot'))).toEqual({ says: 'rows' });
  });

  it('is what is the matter, for a step Polars refused, and for a step with a parameter not set', () => {
    expect(sayingOf(stepOf(refusedRun, 'total'))).toEqual({
      says: 'problem',
      lines: [
        {
          text: '`sum` operation not supported for dtype `str`',
          parts: [{ kind: 'case', text: 'pl.col("document_id")', dtype: 'String' }],
        },
      ],
    });
    expect(sayingOf(stepOf(incompleteRun, 'later'))).toEqual({
      says: 'problem',
      lines: [said('Parameter `n` is not set.')],
    });
  });

  it('is that a step before it was refused, or has a parameter not set, for a step that was not run', () => {
    expect(sayingOf(stepOf(refusedRun, 'after'))).toEqual({
      says: 'problem',
      lines: [said('Not run: step 2 was refused.')],
    });
    expect(sayingOf(stepOf(incompleteRun, 'after'))).toEqual({
      says: 'problem',
      lines: [said('Not run: parameter `n` of step 2 is not set.')],
    });
  });

  it('is what went wrong on the sample rows, for a step Polars accepts and the engine could not run there', () => {
    expect(sayingOf(stepOf(variantsRun, 'failed'))).toEqual({
      says: 'problem',
      lines: [said('Could not be run on the sample rows: no rows')],
    });
  });

  it('is nothing for a step that is accepted and was not counted, whatever the cause', () => {
    const [first] = variants.steps;
    if (first === undefined) throw new Error('no step');
    const uncounted = { ...first, count: { kind: 'notCounted' } } as const;
    const run = prepareRun(named(first.id), { ...variants, steps: [uncounted] });

    expect(sayingOf(stepOf(run, first.id))).toEqual({ says: 'nothing' });
  });
});

/** A call of `entry` with no arguments. */
function call(entry: string): CallView {
  return { entry, arguments: [] };
}

/** The call of the step `id` of the document-timing steps. */
function stepCall(id: string): CallView {
  const found = held.document.steps.find((step) => step.id === id);
  if (found === undefined) throw new Error(`no step ${id}`);
  return found.call;
}

describe('what stands at the end of a step’s row', () => {
  it('is how many rows and columns the step gives, and which of the columns are new', () => {
    // Seven rows come in, and the pivot gives one for each of its two keys.
    expect(rowEndOf(stepCall('pivot'), stepOf(prepared, 'pivot'))).toEqual({
      kind: 'table',
      rows: 2,
      columns: 5,
      changes: [
        { change: 'added', names: ['Intake', 'Review', 'Pending', 'Complete'] },
        {
          change: 'removed',
          names: stepOf(prepared, 'pivot')
            .before.map((column) => column.name)
            .filter((name) => name !== 'document_id'),
        },
      ],
    });
    expect(rowEndOf(stepCall('step_index'), stepOf(prepared, 'step_index'))).toEqual({
      kind: 'table',
      rows: 7,
      columns: 6,
      changes: [{ change: 'added', names: ['step_index'] }],
    });
  });

  it('is said of a step that changes no column, and without the rows where they were not counted', () => {
    const sort = stepOf(prepared, 'sort');
    expect(rowEndOf(stepCall('sort'), sort)).toEqual({
      kind: 'table',
      rows: 7,
      columns: 5,
      changes: [],
    });
    expect(rowEndOf(stepCall('sort'), { ...sort, rows: null })).toMatchObject({ rows: null });
  });

  it('is the columns a join adds, each with its dtype and first values', () => {
    expect(rowEndOf(stepCall('join'), stepOf(prepared, 'join'))).toEqual({
      kind: 'join',
      added: [{ name: 'sla_days', dtype: 'Int64', first: '1, 1, 2, 3, …' }],
    });
  });

  it('is how many rows a filter kept of those it was given', () => {
    // The sort kept seven of seven rows; given as a filter, the row says so.
    expect(rowEndOf(call('LazyFrame.filter'), stepOf(prepared, 'sort'))).toEqual({
      kind: 'kept',
      kept: 7,
      received: 7,
    });
  });

  it('is `null` for a step that is not accepted', () => {
    const refused = decodeRun(refusedFixture);
    const run = prepareRun(named(...refused.steps.map((step) => step.id)), refused);
    expect(rowEndOf(call('LazyFrame.filter'), stepOf(run, 'total'))).toBeNull();
  });
});

describe('the columns a step changed', () => {
  it('are those it added and those it replaced, by name', () => {
    const changes = [
      { name: 'a', change: 'added' },
      { name: 'b', change: 'replaced' },
    ] as const;

    expect(isChanged(changes, 'a')).toBe(true);
    expect(isChanged(changes, 'b')).toBe(true);
    expect(isChanged(changes, 'c')).toBe(false);
    expect(isChanged([], 'a')).toBe(false);
  });
});
