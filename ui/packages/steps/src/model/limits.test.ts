import { describe, expect, it } from 'vitest';

import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import { sorted } from '../../test-support/sorted';
import { indexCatalogue } from './catalogue';
import { GAPS, coverKey, editorLimit } from './limits';

// The declared gaps, written from what the editor is known not to draw. That the editor really has
// each of them, and no other, is what the grid test checks against the engine's own grid.
const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));

describe('the declared gaps', () => {
  it('are the method that takes a body, what a column, a literal and a condition leave unset, the parameters of a step that are not offered, the columns of a second table, the starts of a query other than the connected table, the writer of a query, several dtypes that are not shown, and the actions the parts lack', () => {
    expect(sorted(GAPS.map((gap) => coverKey(gap.cover)))).toEqual(
      sorted([
        'action column add',
        'action column move',
        'action comparedColumn set',
        'action comparison wrap',
        'action comparisonLine move',
        'action comparisonSign add',
        'action comparisonSign append',
        'action element choose',
        'action entry add',
        'action entry move',
        'action expressionLine move',
        'action firstCase add',
        'action firstCase move',
        'action firstCase remove',
        'action function unwrap',
        'action functionItem add',
        'action functionItem move',
        'action furtherCase add',
        'action furtherCase move',
        'action group move',
        'action groupExpression extend',
        'action groupExpression wrap',
        'action headOption remove',
        'action item add',
        'action item move',
        'action kindItem add',
        'action kindItem move',
        'action literal set',
        'action root set',
        'action single set',
        'action soleGroup add',
        'action soleGroup append',
        'action unnamedColumns fill',
        'action when choose',
        'action when set',
        'action when unwrap',
        'entry Expr.arr.agg',
        'entry Expr.arr.eval',
        'entry Expr.cumulative_eval',
        'entry Expr.list.agg',
        'entry Expr.list.eval',
        'entry Expr.list.filter',
        'entry Expr.struct.eval',
        'entry Expr.struct.with_fields',
        'parameter ChainedThen.when constraints',
        'parameter Expr.struct.drop names',
        'parameter Expr.struct.field name',
        'parameter polars.col more_names',
        'parameter polars.field name',
        'parameter polars.lit allow_object',
        'parameter polars.lit dtype',
        'parameter polars.when constraints',
        'parameter Then.when constraints',
        'start empty',
        'start reader',
        'writer',
        'shown resolution several',
        'noContext LazyFrame.filter constraints',
        'noContext LazyFrame.remove constraints',
        'secondTable LazyFrame.join_where predicates',
        'stepParameter LazyFrame.join on',
        'stepParameter LazyFrame.sort more_by',
        'stepParameter polars.concat strict',
      ]),
    );
  });

  it('are each declared once, and each says why', () => {
    const keys = GAPS.map((gap) => coverKey(gap.cover));
    expect(new Set(keys).size).toBe(keys.length);
    for (const gap of GAPS) {
      expect(gap.reason.length, coverKey(gap.cover)).toBeGreaterThan(20);
    }
  });

  it('are no step the list leaves out, and say the parameters of a step that are not offered are not by design', () => {
    for (const gap of GAPS) {
      expect(gap.cover.kind, coverKey(gap.cover)).not.toBe('step');
      if (gap.cover.kind === 'stepParameter') {
        expect(gap.reason, coverKey(gap.cover)).toContain('not offered by design');
      }
    }
  });

  it('give reasons that cite no issue number, since a list shows them beside a disabled entry', () => {
    for (const gap of GAPS) expect(gap.reason, coverKey(gap.cover)).not.toMatch(/#\d+/);
  });

  it('declare once that the dtypes of an expression that gives several columns are not shown', () => {
    const gaps = GAPS.filter((held) => coverKey(held.cover) === 'shown resolution several');
    expect(gaps).toHaveLength(1);
    expect(gaps[0]?.reason).toContain('several columns are not shown');
  });

  it('are keyed by what they cover, so that two positions or two parameters are two gaps', () => {
    expect(coverKey({ kind: 'context', outer: 'select', nested: null })).not.toBe(
      coverKey({ kind: 'context', outer: 'select', nested: 'over.order_by' }),
    );
    expect(coverKey({ kind: 'parameter', entry: 'a', parameter: 'b' })).not.toBe(
      coverKey({ kind: 'parameter', entry: 'a', parameter: 'c' }),
    );
    expect(coverKey({ kind: 'parameterKind', of: 'one of pairs' })).toBe(
      'parameterKind one of pairs',
    );
  });
});

/** The entry of the catalogue called `id`. */
function entry(id: string) {
  const found = catalogue.entries.get(id);
  if (found === undefined) throw new Error(`no entry ${id}`);
  return found;
}

describe('what a list says of an entry the editor cannot pick', () => {
  it('is `null` for an entry the editor draws: a method, a column, a literal, and every method of a condition with its further cases', () => {
    for (const id of [
      'Expr.abs',
      'polars.col',
      'polars.lit',
      'polars.when',
      'polars.element',
      'polars.any_horizontal',
      'polars.all_horizontal',
      'When.then',
      'Then.otherwise',
      'Then.when',
      'ChainedWhen.then',
      'ChainedThen.when',
      'ChainedThen.otherwise',
    ]) {
      expect(editorLimit(entry(id)), id).toBeNull();
    }
  });
});
