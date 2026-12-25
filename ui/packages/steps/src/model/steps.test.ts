import { describe, expect, it } from 'vitest';

import { decodeCatalogue } from '@dageist/host';
import type { CallView, EntryView } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import { sorted } from '../../test-support/sorted';
import { indexCatalogue } from './catalogue';
import type { Catalogue } from './catalogue';
import { headParameters, isStep, offeredSteps, optionRowsOf } from './steps';

const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));

/** The entry of the catalogue called `id`. */
function entryOf(id: string): EntryView {
  const found = catalogue.entries.get(id);
  if (found === undefined) throw new Error(`no entry ${id}`);
  return found;
}

/** A call of `entry` that holds an empty list for each parameter in `given`. */
function callOf(entry: string, ...given: readonly string[]): CallView {
  return {
    entry,
    arguments: given.map((parameter) => ({
      parameter,
      value: { kind: 'list', items: [] },
    })),
  };
}

/** What the head of the step `id` draws, as each parameter's name and the word before it. */
function headOf(id: string, ...given: readonly string[]): string[] {
  return headParameters(entryOf(id), callOf(id, ...given)).map(
    ({ parameter, label }) => `${label ?? '-'}:${parameter.name}`,
  );
}

describe('the steps the editor offers', () => {
  it('are the eight with heads in their order, then every other step of the catalogue by its words', () => {
    const { headed, plain } = offeredSteps(catalogue);

    expect(headed).toEqual([
      'LazyFrame.with_columns',
      'LazyFrame.filter',
      'LazyFrame.sort',
      'LazyFrame.group_by',
      'LazyFrame.select',
      'LazyFrame.rename',
      'LazyFrame.join',
      'LazyFrame.pivot',
    ]);
    expect(plain).toHaveLength(47);
    expect(plain.slice(0, 6)).toEqual([
      // Add column sequentially, Add row index, Bottom k rows, Cast columns, Clear table,
      // Concatenate tables.
      'LazyFrame.with_columns_seq',
      'LazyFrame.with_row_index',
      'LazyFrame.bottom_k',
      'LazyFrame.cast',
      'LazyFrame.clear',
      'polars.concat',
    ]);
  });

  it('hold every step of the catalogue once, and no entry that is no step', () => {
    const { headed, plain } = offeredSteps(catalogue);
    const everyStep = catalogue.view.entries.filter(isStep).map((entry) => entry.id);

    expect(sorted([...headed, ...plain])).toEqual(sorted(everyStep));
    expect(everyStep).toHaveLength(55);
    expect(isStep(entryOf('Expr.abs'))).toBe(false);
  });

  it('offer a step the catalogue gains with no change here', () => {
    const extra: EntryView = {
      ...entryOf('LazyFrame.head'),
      id: 'LazyFrame.zip',
      head: 'Aaa first',
    };
    const grown: Catalogue = {
      ...catalogue,
      view: { ...catalogue.view, entries: [...catalogue.view.entries, extra] },
    };

    expect(offeredSteps(grown).plain[0]).toBe('LazyFrame.zip');
  });

  it('are ordered by the entry name where two steps share their words', () => {
    const twin: EntryView = { ...entryOf('LazyFrame.head'), id: 'LazyFrame.a_head' };
    const grown: Catalogue = {
      ...catalogue,
      view: { ...catalogue.view, entries: [...catalogue.view.entries, twin] },
    };
    const { plain } = offeredSteps(grown);

    expect(plain.indexOf('LazyFrame.a_head')).toBe(plain.indexOf('LazyFrame.head') - 1);
  });
});

describe('the head of a step with none written for it', () => {
  it('draws nothing for a step that takes nothing', () => {
    expect(headOf('LazyFrame.count')).toEqual([]);
    expect(headOf('LazyFrame.first')).toEqual([]);
    expect(headOf('LazyFrame.sum')).toEqual([]);
  });

  it('draws nothing for a step that only has options, until an option that has no default is given', () => {
    expect(headOf('LazyFrame.head')).toEqual([]);
    expect(headOf('LazyFrame.head', 'n')).toEqual([]);
    expect(headOf('LazyFrame.unpivot')).toEqual([]);
    expect(headOf('LazyFrame.unpivot', 'on', 'variable_name')).toEqual([
      '-:on',
      'variable_name:variable_name',
    ]);
  });

  it('draws the parameters a step cannot be run without, given or not, each but the first after its name', () => {
    expect(headOf('LazyFrame.top_k')).toEqual(['-:k', 'by:by']);
    expect(headOf('LazyFrame.slice')).toEqual(['-:offset']);
    expect(headOf('LazyFrame.gather_every')).toEqual(['-:n']);
    expect(headOf('LazyFrame.fill_nan')).toEqual(['-:value']);
  });

  it('leaves out the name of a starred parameter that follows the first', () => {
    expect(headOf('LazyFrame.explode', 'columns', 'more_columns')).toEqual([
      '-:columns',
      '-:more_columns',
    ]);
  });

  it('writes the name of a parameter that Python takes only by its name, also where it stands alone', () => {
    // shift(n=1, *, fill_value=None) and unpivot(on=None, *, index=None, ...)
    expect(headOf('LazyFrame.shift', 'fill_value')).toEqual(['fill_value:fill_value']);
    expect(headOf('LazyFrame.shift', 'n', 'fill_value')).toEqual(['fill_value:fill_value']);
    expect(headOf('LazyFrame.unpivot', 'index')).toEqual(['index:index']);
  });

  it('leaves out the name of keyword arguments that stand alone, which have names of their own', () => {
    expect(headOf('LazyFrame.with_columns_seq', 'named_exprs')).toEqual(['-:named_exprs']);
    expect(headOf('LazyFrame.with_columns_seq', 'exprs', 'named_exprs')).toEqual([
      '-:exprs',
      'named_exprs:named_exprs',
    ]);
  });

  it('leaves out the name of a single first parameter, whatever it holds', () => {
    expect(headOf('LazyFrame.explode')).toEqual(['-:columns']);
    expect(headOf('LazyFrame.cast')).toEqual(['-:dtypes']);
    expect(headOf('LazyFrame.gather')).toEqual(['-:indices']);
    expect(headOf('LazyFrame.drop', 'columns')).toEqual(['-:columns']);
  });

  it('draws a parameter that Polars has no default for, which the engine gave a value when it added the step', () => {
    expect(headOf('LazyFrame.drop', 'columns')).toEqual(['-:columns']);
    expect(headOf('LazyFrame.fill_null', 'strategy')).toEqual(['strategy:strategy']);
    expect(headOf('LazyFrame.fill_null', 'value', 'strategy')).toEqual([
      '-:value',
      'strategy:strategy',
    ]);
  });

  it('keeps a parameter that has a default an option, even when it is given', () => {
    expect(headOf('LazyFrame.drop', 'columns', 'strict')).toEqual(['-:columns']);
    expect(headOf('LazyFrame.top_k', 'reverse')).toEqual(['-:k', 'by:by']);
    expect(headOf('LazyFrame.shift', 'n')).toEqual([]);
  });

  it('draws the tests of a remove as a filter draws them, whether or not one is there', () => {
    expect(headOf('LazyFrame.remove')).toEqual(['-:predicates']);
    expect(headOf('LazyFrame.remove', 'predicates')).toEqual(['-:predicates']);
  });

  it('draws nothing of a parameter the catalogue marks not offered', () => {
    const base = entryOf('LazyFrame.top_k');
    const hidden: EntryView = {
      ...base,
      parameters: base.parameters.map((parameter) =>
        parameter.name === 'by' ? { ...parameter, offered: false } : parameter,
      ),
    };

    expect(
      headParameters(hidden, callOf('LazyFrame.top_k', 'by')).map((held) => held.parameter.name),
    ).toEqual(['k']);
  });

  it('draws nothing for a step that has a head written for it', () => {
    expect(headOf('LazyFrame.sort', 'by')).toEqual([]);
    expect(headOf('LazyFrame.pivot', 'on')).toEqual([]);
  });
});

describe('the options row of a step', () => {
  it('draws the options that are set but those the head draws', () => {
    const entry = entryOf('LazyFrame.unpivot');
    const call = callOf('LazyFrame.unpivot', 'on', 'index');
    const options = entry.parameters;

    expect(optionRowsOf(options, entry, call).map((held) => held.name)).toEqual([
      'variable_name',
      'value_name',
    ]);
  });

  it('is every option for a step with a head of its own, whose head is fixed', () => {
    const entry = entryOf('LazyFrame.sort');
    const options = entry.parameters.filter((parameter) => parameter.name === 'descending');

    expect(optionRowsOf(options, entry, callOf('LazyFrame.sort', 'by'))).toEqual(options);
  });
});
