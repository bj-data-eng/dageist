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
  it('are what a field, a typed value and a condition leave unset, what cannot follow a word, the parameters of a step that are not offered, a flag that cannot be typed and a flag and several dtypes that are not shown', () => {
    expect(sorted(GAPS.map((gap) => coverKey(gap.cover)))).toEqual(
      sorted([
        'parameter ChainedThen.when constraints',
        'parameter Expr.struct.drop names',
        'parameter Expr.struct.field name',
        'parameter polars.col more_names',
        'parameter polars.lit allow_object',
        'parameter polars.lit dtype',
        'parameter polars.when constraints',
        'parameter Then.when constraints',
        'shown literal flag',
        'shown literal list',
        'shown resolution several',
        'noContext LazyFrame.filter constraints',
        'noContext LazyFrame.remove constraints',
        'stepParameter LazyFrame.join on',
        'stepParameter LazyFrame.sort more_by',
        'typed flag',
        'typed list',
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
        expect(gap.reason, coverKey(gap.cover)).not.toMatch(/#\d+/);
      }
    }
  });

  it('name the issue that is to show a flag or a list a document holds, to type one and to show the dtypes of several columns', () => {
    const keys = [
      'typed flag',
      'shown literal flag',
      'typed list',
      'shown literal list',
      'shown resolution several',
    ];
    for (const gap of GAPS.filter((held) => keys.includes(coverKey(held.cover)))) {
      expect(gap.reason, coverKey(gap.cover)).toContain('#177');
    }
    expect(GAPS.filter((gap) => keys.includes(coverKey(gap.cover)))).toHaveLength(5);
  });

  it('are keyed by what they cover, so that two places or two parameters are two gaps', () => {
    expect(coverKey({ kind: 'place', outer: 'select', nested: null })).not.toBe(
      coverKey({ kind: 'place', outer: 'select', nested: 'over.order_by' }),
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
  it('is nothing for an entry the editor draws: a method, a field, a typed value, and every link of a condition with its further cases', () => {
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
