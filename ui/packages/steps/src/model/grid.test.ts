import { describe, expect, it } from 'vitest';

import type { EntryView } from '@dageist/host';
import { decodeOffers, decodeOptions } from '@dageist/host';

import offersConditionFixture from '../../../host/fixtures/offers-condition.json';
import offersRootFixture from '../../../host/fixtures/offers-root.json';
import offersValueFixture from '../../../host/fixtures/offers-value.json';
import optionsFixture from '../../../host/fixtures/options.json';
import { allowedAt } from '../../../host/test-support/grid';
import {
  FUNCTIONS,
  ROOTS,
  catalogue,
  compare,
  entryOf,
  findGaps,
  grid,
} from '../../test-support/grid-gaps';
import type { Root } from '../../test-support/grid-gaps';
import { HOLE_ROOT, expressionFrom } from '../../test-support/expressions';
import { isDrawn } from '../../test-support/insertionPoints';
import { sorted } from '../../test-support/sorted';
import { stepOptionParameters } from './catalogue';
import { expressionBodyOf, listsOf, rootWordOf } from './words';
import type { Catalogue } from './catalogue';
import { settingOf } from './controls';
import type { Gap } from './limits';
import { GAPS } from './limits';

// For every position the engine was asked about, each root of an expression that leads to it and
// every entry the engine allows there, this runs the model's functions, which the components
// call, and asks two things: whether the entry can be picked or added at that position, and whether
// each of its parameters gets a control. What it finds is compared with the declared gaps. The
// expectations are written from what the editor draws and what the grid means, not from what it
// prints.
/** The run over the grid the host wrote. */
const found = findGaps(grid, catalogue, ROOTS, grid.contexts);

describe('the context positions the engine was asked about', () => {
  it('are every context, and for each of them the root of an expression, each dtype in three result lengths, and each state of a condition', () => {
    // Nine positions of a step, alone and with each of four positions inside an expression.
    expect(grid.contexts).toHaveLength(45);
    // The root of an expression; seventy-eight classes of dtypes, each as a scalar, as one value per
    // row and as a count; four states of a condition.
    expect(grid.afters).toHaveLength(1 + 78 * 3 + 4);
    expect(found.cells).toBe(45 * 239);
    // The classes are the 26 that are no list and no array, and a list and an array of each of 25
    // scalar dtypes and of `Struct`, which the view reads by the names the engine writes them with.
    const classes = new Set(
      grid.afters.flatMap((after) => (after.kind === 'value' ? [after.dtype] : [])),
    );
    expect(classes.size).toBe(78);
    for (const name of [
      'List(Int64)',
      'List(Float64)',
      'List(Datetime(us, UTC))',
      'Array(Int64, 2)',
      'Array(Decimal(10, 2), 2)',
    ]) {
      expect(classes).toContain(name);
    }
  });

  it('hold every entry that stands in an expression, and no step', () => {
    expect(grid.entries).toHaveLength(470);
    expect(grid.entries.filter((id) => id.startsWith('LazyFrame.'))).toEqual([]);
    for (const id of grid.entries) {
      expect(catalogue.entries.has(id), id).toBe(true);
    }
  });

  it('are the same where the host wrote the offers at three of them', () => {
    // The offers the engine gave at a position, which `offers_at` writes, allow what the grid does.
    for (const fixture of [offersRootFixture, offersValueFixture, offersConditionFixture]) {
      const offered = decodeOffers(fixture);
      const at = grid.contexts.findIndex(
        (context) =>
          context.outer === offered.insertionPoint.context.outer &&
          context.nested === offered.insertionPoint.context.nested,
      );
      const kind = grid.afters.findIndex(
        (after) => JSON.stringify(after) === JSON.stringify(offered.insertionPoint.after),
      );
      const allowed = offered.entries
        .filter((entry) => entry.verdict.kind === 'allowed')
        .map((entry) => entry.entry);
      expect(allowed.length).toBeGreaterThan(0);
      expect(sorted(allowedAt(grid, at, kind))).toEqual(sorted(allowed));
    }
  });
});

/**
 * Whether an expression with a root of `kind` leads to a position of a value of the class `dtype`
 * and result length `resultLength`.
 */
function leadsTo(
  kind: string,
  dtype: string,
  resultLength: 'scalar' | 'frameLength' | 'counted',
): boolean {
  return (
    ROOTS.find((root) => root.kind === kind)?.leads({ kind: 'value', dtype, resultLength }) ?? false
  );
}

describe('the roots of the expressions that are run', () => {
  it('are a column, a connected value, a connected list, a literal of each kind a document holds, and each root function of an expression', () => {
    expect(ROOTS.map((root) => root.kind)).toEqual([
      'column',
      'connectedValue',
      'connectedList',
      'literalInteger',
      'literalFloat',
      'literalString',
      'literalBoolean',
      'literalList',
      ...FUNCTIONS.map(() => 'function'),
      'function',
    ]);
    // The root functions besides `col` and `lit`, which are the column and the literal; `when`
    // leads into a condition. A root function added to the catalogue changes this number.
    expect(FUNCTIONS).toHaveLength(50);
  });

  it('are read from the node the host reports, where there is one to read', () => {
    expect(ROOTS.map((root) => root.name).slice(0, 3)).toEqual([
      'document_id',
      'as_of',
      'holidays',
    ]);
  });

  it('lead to the classes of dtype the host’s readings give entered input', () => {
    // The host parses a typed integer as Int32, a float as Float64, and a string as String, or as
    // Date where it parses as a date.
    expect(leadsTo('literalInteger', 'Int32', 'scalar')).toBe(true);
    expect(leadsTo('literalInteger', 'Int64', 'scalar')).toBe(false);
    expect(leadsTo('literalFloat', 'Float64', 'scalar')).toBe(true);
    expect(leadsTo('literalString', 'String', 'scalar')).toBe(true);
    expect(leadsTo('literalString', 'Date', 'scalar')).toBe(true);
    expect(leadsTo('literalString', 'Int32', 'scalar')).toBe(false);
  });

  it('lead to the Boolean context positions of a scalar for a Boolean literal, as the host parses it', () => {
    expect(leadsTo('literalBoolean', 'Boolean', 'scalar')).toBe(true);
    expect(leadsTo('literalBoolean', 'String', 'scalar')).toBe(false);
    expect(leadsTo('literalBoolean', 'Boolean', 'frameLength')).toBe(false);
  });

  it('lead to the context positions of a scalar of the dtype the host gives a list literal of integers', () => {
    expect(leadsTo('literalList', 'List(Int64)', 'scalar')).toBe(true);
    expect(leadsTo('literalList', 'Int64', 'scalar')).toBe(false);
    expect(leadsTo('literalList', 'List(Int64)', 'frameLength')).toBe(false);
  });

  it('lead to the context positions of a scalar for a connected value and a literal, of one value per row for a column, and of a count for a list', () => {
    expect(leadsTo('connectedValue', 'Int32', 'scalar')).toBe(true);
    expect(leadsTo('connectedValue', 'Int32', 'frameLength')).toBe(false);
    expect(leadsTo('column', 'Int32', 'frameLength')).toBe(true);
    expect(leadsTo('column', 'Int32', 'scalar')).toBe(false);
    // A list is the values of another table: a count of its own, and not the rows of this one.
    expect(leadsTo('connectedList', 'Int32', 'counted')).toBe(true);
    expect(leadsTo('connectedList', 'Int32', 'frameLength')).toBe(false);
    expect(leadsTo('connectedList', 'Int32', 'scalar')).toBe(false);
  });
});

describe('the root literals of an expression', () => {
  it('are drawn by a word that lists the literals, so that a value can be retyped where it stands', () => {
    // A literal with methods after it has no other word to be retyped by: the root of an
    // expression is changed by the word it is drawn with.
    const literalRoots = ROOTS.filter((root) => root.kind.startsWith('literal'));
    expect(literalRoots).toHaveLength(5);
    for (const root of literalRoots) {
      const body = expressionBodyOf(root.expression);
      expect(body.body, root.kind).toBe('literal');
      expect(listsOf(rootWordOf(body)), root.kind).toContain('values');
    }
  });
});

describe('the grid, run through the functions the components call', () => {
  it('runs every cell of the grid', () => {
    expect(found.cells).toBe(45 * 239);
  });

  it('finds the gaps that are declared, and no gap that is not declared', () => {
    expect(compare(found, GAPS).undeclared).toEqual([]);
  });

  it('finds every gap that is declared, so that none is declared that the editor has drawn', () => {
    expect(compare(found, GAPS).stale).toEqual([]);
  });

  it('finds that a method can be added after each root of an expression, for a connected input and a literal are drawn so that one can', () => {
    expect(
      [...found.gaps.values()].filter((gap) => gap.cover.kind === 'root').map((gap) => gap.cover),
    ).toEqual([]);
  });

  it('finds no entry the engine allows that no list offers, but the methods that take a body', () => {
    // Every root function of an expression is offered at the root of an expression, and every
    // method of a condition, the further cases' included, is made with `when` and its words. The
    // rows of `arr.agg`, `arr.eval`, `cumulative_eval`, `list.agg`, `list.eval` and `list.filter`
    // are disabled: the editor does not draw a body.
    expect(
      sorted(
        [...found.gaps.values()].flatMap((gap) =>
          gap.cover.kind === 'entry' ? [gap.cover.entry] : [],
        ),
      ),
    ).toEqual([
      'Expr.arr.agg',
      'Expr.arr.eval',
      'Expr.cumulative_eval',
      'Expr.list.agg',
      'Expr.list.eval',
      'Expr.list.filter',
      'Expr.struct.eval',
      'Expr.struct.with_fields',
    ]);
  });

  it('finds the parameters of a column, a struct, a literal and a condition that the editor does not set', () => {
    expect(
      sorted(
        [...found.gaps.values()].flatMap((gap) =>
          gap.cover.kind === 'parameter' ? [`${gap.cover.entry} ${gap.cover.parameter}`] : [],
        ),
      ),
    ).toEqual([
      'ChainedThen.when constraints',
      'Expr.struct.drop names',
      'Expr.struct.field name',
      'polars.col more_names',
      'polars.field name',
      'polars.lit allow_object',
      'polars.lit dtype',
      'polars.when constraints',
      'Then.when constraints',
    ]);
  });

  it('finds no kind of parameter without a drawing and no context position that no word stands at', () => {
    expect([...found.gaps.values()].filter((gap) => gap.cover.kind === 'parameterKind')).toEqual(
      [],
    );
    // The keys, the aggregates and the having of a step that groups are drawn, so no position is
    // left.
    const outers = [...found.gaps.values()].flatMap((gap) =>
      gap.cover.kind === 'context' ? [gap.cover.outer] : [],
    );
    expect(sorted(outers)).toEqual([]);
  });
});

describe('a gap that is found and not declared, or declared and not found', () => {
  it('fails the check where the editor has no way to add after a root and the gap is not declared', () => {
    // An expression whose root is a hole, no value picked, is drawn as a word that no method can
    // follow.
    const unpicked: Root = {
      kind: 'connectedValue',
      name: 'nothing',
      expression: expressionFrom(HOLE_ROOT),
      leads: (after) => after.kind === 'value' && after.resultLength === 'scalar',
    };
    const run = findGaps(grid, catalogue, [...ROOTS, unpicked], grid.contexts);

    expect(compare(run, GAPS)).toEqual({ undeclared: ['root connectedValue'], stale: [] });
  });

  it('fails the check where a gap is declared that the editor has drawn, such as a method after a column', () => {
    const extra: Gap = { cover: { kind: 'root', root: 'column' }, reason: 'wrongly declared' };

    expect(compare(found, [...GAPS, extra])).toEqual({ undeclared: [], stale: ['root column'] });
  });

  it('fails the check where a gap is declared for an entry the editor offers, such as a method', () => {
    const extra: Gap = { cover: { kind: 'entry', entry: 'Expr.abs' }, reason: 'wrongly declared' };

    expect(compare(found, [...GAPS, extra])).toEqual({ undeclared: [], stale: ['entry Expr.abs'] });
  });

  it('fails the check where a gap is declared for a root function of the editor, such as `polars.date`', () => {
    const extra: Gap = {
      cover: { kind: 'entry', entry: 'polars.date' },
      reason: 'wrongly declared as a function no list offers',
    };

    expect(compare(found, [...GAPS, extra])).toEqual({
      undeclared: [],
      stale: ['entry polars.date'],
    });
  });

  it('fails the check where a gap is declared for a parameter the editor sets, such as the column of `col`', () => {
    const extra: Gap = {
      cover: { kind: 'parameter', entry: 'polars.col', parameter: 'name' },
      reason: 'wrongly declared',
    };

    expect(compare(found, [...GAPS, extra])).toEqual({
      undeclared: [],
      stale: ['parameter polars.col name'],
    });
  });

  it('fails the check where a parameter is not set and no gap is declared for it', () => {
    const without = GAPS.filter(
      (gap) =>
        !(
          gap.cover.kind === 'parameter' &&
          gap.cover.entry === 'polars.lit' &&
          gap.cover.parameter === 'dtype'
        ),
    );

    expect(compare(found, without)).toEqual({
      undeclared: ['parameter polars.lit dtype'],
      stale: [],
    });
  });

  it('is found at a context position the grid allows but no word draws, such as a named context position nothing draws', () => {
    // A catalogue whose only step parameter at the filter position is not drawn has no word there.
    const sparse: Catalogue = {
      ...catalogue,
      entries: new Map([...catalogue.entries].filter(([id]) => id !== 'LazyFrame.filter')),
    };
    const run = findGaps(grid, sparse, ROOTS, grid.contexts);

    // The five of the filter position, which are not drawn.
    expect([...run.gaps.values()].filter((gap) => gap.cover.kind === 'context')).toHaveLength(5);
    expect(run.gaps.has('context filter alone')).toBe(true);
    expect(run.gaps.has('context filter over.order_by')).toBe(true);
  });

  it('is found at an entry that no word lists, such as a method the catalogue gives no family', () => {
    // A method whose family the catalogue lacks has no row in any list, though the engine allows it.
    const orphan = { ...entryOf('Expr.abs'), family: 'no such family' };
    const orphaned: Catalogue = {
      ...catalogue,
      entries: new Map([...catalogue.entries, ['Expr.abs', orphan]]),
    };
    const run = findGaps(grid, orphaned, ROOTS, grid.contexts);

    expect(run.gaps.has('entry Expr.abs')).toBe(true);
    expect(run.gaps.get('entry Expr.abs')?.cells).toBeGreaterThan(100);
  });

  it('is found at a parameter of a kind with no drawing, such as pairs inside pairs', () => {
    const base = entryOf('Expr.filter');
    const constraints = base.parameters.find((parameter) => parameter.name === 'constraints');
    if (constraints === undefined) throw new Error('no constraints');
    const nested: EntryView = {
      ...base,
      parameters: [
        {
          ...constraints,
          kind: {
            kind: 'pairs',
            key: { kind: 'column' },
            value: {
              kind: 'pairs',
              key: { kind: 'column' },
              value: { kind: 'boolean' },
              orOne: null,
            },
            orOne: null,
          },
        },
      ],
    };
    const odd: Catalogue = {
      ...catalogue,
      entries: new Map([...catalogue.entries, ['Expr.filter', nested]]),
    };
    const run = findGaps(grid, odd, ROOTS, grid.contexts);

    expect(run.gaps.has('parameterKind one of pairs')).toBe(true);
  });
});

describe('what the engine tells of an entry beside its context position', () => {
  it('names a parameter of the entry that gets a control, for every argument and slot it is first given', () => {
    // The default argument, the parameter left out, and the slots to fill, which the engine says a
    // method is first given, are each a parameter of the method that the editor draws.
    const offered = decodeOffers(offersValueFixture);
    const named = new Set<string>();
    for (const entry of offered.entries) {
      if (entry.verdict.kind !== 'allowed') continue;
      const names = [
        ...(entry.argument === null ? [] : [entry.argument.parameter]),
        ...(entry.leftOut === null ? [] : [entry.leftOut]),
        ...entry.unsetParameters,
      ];
      const parameters = entryOf(entry.entry).parameters;
      for (const name of names) {
        const parameter = parameters.find((candidate) => candidate.name === name);
        expect(parameter, `${entry.entry} ${name}`).toBeDefined();
        if (parameter === undefined) continue;
        const setting = settingOf(entryOf(entry.entry), parameter);
        expect(['argument', 'option'], `${entry.entry} ${name}`).toContain(setting.by);
        if (setting.by === 'argument' || setting.by === 'option') {
          expect(isDrawn(setting.control), `${entry.entry} ${name}`).toBe(true);
        }
        named.add(`${entry.entry} ${name}`);
      }
    }
    // `bottom_k` is first given a 5, `cast` its dtype to be given, and `dt.replace` leaves `year`
    // at its default.
    expect(named).toContain('Expr.bottom_k k');
    expect(named).toContain('Expr.cast dtype');
    expect(named).toContain('Expr.dt.replace year');
    expect(named).toContain('Expr.dt.strftime format');
  });

  it('names an option of a join that is a Boolean or a choice, each of which is a control', () => {
    const options = decodeOptions(optionsFixture);
    const join = stepOptionParameters(catalogue, 'LazyFrame.join');
    expect(options.options.map((option) => option.parameter)).toEqual(
      expect.arrayContaining(['how', 'validate', 'nulls_equal', 'coalesce']),
    );
    for (const option of options.options) {
      const parameter = join.find((candidate) => candidate.name === option.parameter);
      expect(parameter, option.parameter).toBeDefined();
      expect(['boolean', 'choice'], option.parameter).toContain(parameter?.kind.kind);
    }
  });
});
