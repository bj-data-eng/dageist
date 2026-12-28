import { describe, expect, it } from 'vitest';

import type { CallView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import { col } from '../../test-support/expressions';
import { indexCatalogue } from './catalogue';
import {
  ROOT_FUNCTION_TONE,
  hasBrackets,
  openingAfterWrap,
  openingOf,
  rootFunctionLayoutOf,
  standsOnLines,
  valueLabels,
  valuesOf,
} from './rootFunctions';

// What each root function of an expression is laid out as, written from what the catalogue
// says of its parameters and from how Polars names them, not from what the functions print.
const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));

/** The entry of the function called `id`. */
function entryOf(id: string) {
  const found = catalogue.entries.get(id);
  if (found === undefined) throw new Error(`no entry ${id}`);
  return found;
}

/** The layout of the function called `id`, with the names of its parameters in place of the parameters. */
function layoutOf(id: string) {
  const layout = rootFunctionLayoutOf(entryOf(id));
  return {
    lists: layout.lists.map((list) => [list.head?.name ?? null, list.rest.name]),
    required: layout.required.map((parameter) => parameter.name),
    options: layout.options.map((parameter) => parameter.name),
  };
}

/** An expression that is the function `id`, given nothing, as an argument. */
function functionArgument(id: string) {
  return { kind: 'expression', root: { kind: 'call', call: call(id) }, methods: [] } as const;
}

/** A call of `entry` given `arguments`. */
function call(entry: string, given: CallView['arguments'] = []): CallView {
  return { entry, arguments: given };
}

/** An expression that reads the column `name`, as an argument. */
function columnArgument(name: string) {
  return { kind: 'expression', root: { kind: 'call', call: col(name) }, methods: [] } as const;
}

describe('a function that takes several values', () => {
  it('owns one list that holds the first value and the others, where Polars names them `exprs` and `more_exprs`', () => {
    for (const id of ['polars.coalesce', 'polars.concat_list', 'polars.concat_arr']) {
      expect(layoutOf(id), id).toEqual({
        lists: [['exprs', 'more_exprs']],
        required: [],
        options: [],
      });
    }
  });

  it('owns a list of the one parameter where it holds them all', () => {
    expect(layoutOf('polars.max_horizontal').lists).toEqual([[null, 'exprs']]);
    expect(layoutOf('polars.all_horizontal').lists).toEqual([[null, 'exprs']]);
    expect(layoutOf('polars.cum_sum_horizontal').lists).toEqual([[null, 'exprs']]);
    // `args` is not named as the others of a first value, so it is a list of its own.
    expect(layoutOf('polars.format').lists).toEqual([[null, 'args']]);
  });

  it('has options, with what it is ordered by and the Boolean options', () => {
    expect(layoutOf('polars.concat_str')).toEqual({
      lists: [['exprs', 'more_exprs']],
      required: [],
      options: ['separator', 'ignore_nulls'],
    });
    expect(layoutOf('polars.arg_sort_by').options).toEqual([
      'descending',
      'nulls_last',
      'maintain_order',
    ]);
  });

  it('draws the named pairs of a struct as an option beside its list', () => {
    expect(layoutOf('polars.struct')).toEqual({
      lists: [[null, 'exprs']],
      required: [],
      options: ['named_exprs'],
    });
  });
});

describe('a function whose values are named parts', () => {
  it('waits for each part it must be given, named as Polars names it', () => {
    expect(layoutOf('polars.date')).toEqual({
      lists: [],
      required: ['year', 'month', 'day'],
      options: [],
    });
    expect(layoutOf('polars.arctan2').required).toEqual(['y', 'x']);
    expect(layoutOf('polars.corr').required).toEqual(['a', 'b']);
    expect(layoutOf('polars.from_epoch').required).toEqual(['column']);
  });

  it('waits for a part that is a literal too, as the format string of a format does', () => {
    expect(layoutOf('polars.format').required).toEqual(['f_string']);
    expect(layoutOf('polars.rolling_corr').required).toEqual(['a', 'b', 'window_size']);
  });

  it('adds a part that Polars has a default for as an option', () => {
    const datetime = layoutOf('polars.datetime');
    expect(datetime.required).toEqual(['year', 'month', 'day']);
    expect(datetime.options).toEqual([
      'hour',
      'minute',
      'second',
      'microsecond',
      'time_unit',
      'time_zone',
      'ambiguous',
    ]);
    // Every part of a duration has a default, so none is waited for.
    expect(layoutOf('polars.duration').required).toEqual([]);
    expect(layoutOf('polars.int_range')).toMatchObject({
      required: [],
      options: ['start', 'end', 'step', 'dtype'],
    });
    expect(layoutOf('polars.business_day_count')).toMatchObject({
      required: ['start', 'end'],
      options: ['week_mask', 'holidays'],
    });
  });
});

describe('a range', () => {
  it('waits for its bounds where Polars has no default for them, and has them as options otherwise', () => {
    expect(layoutOf('polars.date_range')).toMatchObject({
      required: ['start', 'end'],
      options: ['interval', 'closed'],
    });
    expect(layoutOf('polars.time_range')).toMatchObject({
      required: [],
      options: ['start', 'end', 'interval', 'closed'],
    });
  });
});

describe('a function that is given nothing', () => {
  it('has no brackets: `len`, `first`, `element` and a row index', () => {
    for (const id of ['polars.len', 'polars.first', 'polars.last', 'polars.element']) {
      expect(layoutOf(id), id).toEqual({
        lists: [],
        required: [],
        options: [],
      });
      expect(hasBrackets(rootFunctionLayoutOf(entryOf(id)), call(id)), id).toBe(false);
    }
    expect(layoutOf('polars.row_index').options).toEqual(['name']);
    expect(
      hasBrackets(rootFunctionLayoutOf(entryOf('polars.row_index')), call('polars.row_index')),
    ).toBe(false);
  });

  it('never draws a parameter the catalogue does not offer', () => {
    // `eager` of `coalesce`, `schema` of `struct`, the columns of `first` and `multithreaded` of
    // `arg_sort_by` are in Python’s signature and change nothing here.
    for (const id of ['polars.coalesce', 'polars.struct', 'polars.first', 'polars.arg_sort_by']) {
      const layout = rootFunctionLayoutOf(entryOf(id));
      const drawn = [
        ...layout.lists.flatMap((list) => [list.head, list.rest]),
        ...layout.required,
        ...layout.options,
      ];
      for (const parameter of drawn) {
        expect(parameter?.offered, `${id} ${parameter?.name ?? ''}`).not.toBe(false);
      }
    }
    expect(layoutOf('polars.arg_sort_by').options).not.toContain('multithreaded');
    expect(layoutOf('polars.struct').options).not.toContain('schema');
    expect(layoutOf('polars.first').options).toEqual([]);
  });

  it('is drawn by nothing where the catalogue lacks the function', () => {
    expect(rootFunctionLayoutOf(null)).toEqual({ lists: [], required: [], options: [] });
  });
});

/** Whether the function `id` has brackets where it is given `given`. */
const brackets = (id: string, given: CallView['arguments'] = []): boolean =>
  hasBrackets(rootFunctionLayoutOf(entryOf(id)), call(id, given));

describe('the brackets of a function', () => {
  it('stand after one that waits for a part, takes a list of values or is given an option', () => {
    expect(brackets('polars.date')).toBe(true);
    expect(brackets('polars.sum_horizontal')).toBe(true);
    expect(brackets('polars.duration')).toBe(false);
    expect(brackets('polars.duration', [{ parameter: 'days', value: columnArgument('n') }])).toBe(
      true,
    );
    const unit = { parameter: 'time_unit', value: { kind: 'choice', word: 'us' } } as const;
    expect(brackets('polars.duration', [unit])).toBe(true);
  });
});

/** Whether each thing that the function `id` is given in `given` has a line of its own. */
const onLines = (id: string, given: CallView['arguments'] = []): boolean =>
  standsOnLines(rootFunctionLayoutOf(entryOf(id)), call(id, given), catalogue);

describe('what a function is given', () => {
  const chained = {
    ...columnArgument('n'),
    methods: [{ entry: 'Expr.abs', arguments: [] }],
  } as const;
  it('stands on one line where each thing is one word', () => {
    expect(
      onLines('polars.coalesce', [
        { parameter: 'exprs', value: columnArgument('a') },
        { parameter: 'more_exprs', value: { kind: 'list', items: [columnArgument('b')] } },
      ]),
    ).toBe(false);
    expect(onLines('polars.date')).toBe(false);
    expect(onLines('polars.sum_horizontal')).toBe(false);
  });

  it('stands on one line where it is one expression, so that a short one stays short', () => {
    expect(onLines('polars.duration', [{ parameter: 'days', value: chained }])).toBe(false);
    expect(
      onLines('polars.max_horizontal', [
        { parameter: 'exprs', value: { kind: 'list', items: [chained] } },
      ]),
    ).toBe(false);
  });

  it('has a line for each thing where there are several and one is an expression with methods or a function', () => {
    expect(
      onLines('polars.coalesce', [
        { parameter: 'exprs', value: columnArgument('a') },
        { parameter: 'more_exprs', value: { kind: 'list', items: [chained] } },
      ]),
    ).toBe(true);
    expect(
      onLines('polars.duration', [
        { parameter: 'days', value: chained },
        { parameter: 'time_unit', value: { kind: 'choice', word: 'us' } },
      ]),
    ).toBe(true);
    const coalesced = functionArgument('polars.coalesce');
    expect(onLines('polars.date', [{ parameter: 'year', value: coalesced }])).toBe(true);
  });

  it('stands on one line beside a function that is one word, since it is given nothing', () => {
    for (const id of ['polars.len', 'polars.element']) {
      const word = functionArgument(id);
      expect(onLines('polars.date', [{ parameter: 'year', value: word }]), id).toBe(false);
    }
  });

  it('has a line for each thing where it holds named expressions beside others', () => {
    expect(
      onLines('polars.struct', [
        { parameter: 'exprs', value: { kind: 'list', items: [columnArgument('a')] } },
        { parameter: 'named_exprs', value: { kind: 'pairs', pairs: [] } },
      ]),
    ).toBe(true);
  });
});

describe('the values of a list', () => {
  const coalesce = rootFunctionLayoutOf(entryOf('polars.coalesce')).lists[0];
  if (coalesce === undefined) throw new Error('no list');

  it('are the first, drawn waiting where it is not given, then each of the others in order', () => {
    expect(
      valuesOf(coalesce, call('polars.coalesce')).map(({ parameter, item }) => [
        parameter.name,
        item,
      ]),
    ).toEqual([['exprs', null]]);
    const given = call('polars.coalesce', [
      { parameter: 'exprs', value: columnArgument('a') },
      {
        parameter: 'more_exprs',
        value: { kind: 'list', items: [columnArgument('b'), columnArgument('c')] },
      },
    ]);
    expect(valuesOf(coalesce, given).map(({ parameter, item }) => [parameter.name, item])).toEqual([
      ['exprs', null],
      ['more_exprs', 0],
      ['more_exprs', 1],
    ]);
  });

  it('are none for a list with no first value until one is added', () => {
    const horizontal = rootFunctionLayoutOf(entryOf('polars.sum_horizontal')).lists[0];
    if (horizontal === undefined) throw new Error('no list');
    expect(valuesOf(horizontal, call('polars.sum_horizontal'))).toEqual([]);
    const given = call('polars.sum_horizontal', [
      { parameter: 'exprs', value: { kind: 'list', items: [columnArgument('a')] } },
    ]);
    expect(valuesOf(horizontal, given).map(({ item }) => item)).toEqual([0]);
  });

  it('are named for a parameter that holds one value for each: a column by its name, any other by its index', () => {
    const entry = entryOf('polars.arg_sort_by');
    const chained = {
      kind: 'expression',
      root: { kind: 'call', call: col('x') },
      methods: [{ entry: 'Expr.abs', arguments: [] }],
    } as const;
    const given = call('polars.arg_sort_by', [
      { parameter: 'exprs', value: columnArgument('a') },
      { parameter: 'more_exprs', value: { kind: 'list', items: [chained] } },
    ]);
    expect(valueLabels(entry, given, 'exprs')).toEqual([
      { label: 'a', index: 0 },
      { label: 'value 2', index: 1 },
    ]);
    // A value with no pick is not listed.
    expect(
      valueLabels(
        entry,
        call('polars.arg_sort_by', [
          {
            parameter: 'exprs',
            value: { kind: 'expression', root: { kind: 'hole' }, methods: [] },
          },
        ]),
        'exprs',
      ),
    ).toEqual([]);
    expect(valueLabels(entry, given, 'no_such_parameter')).toEqual([]);
    expect(valueLabels(null, given, 'exprs')).toEqual([]);
  });

  it('are counted as the engine counts them: with a value that is not picked, and without a first value the document does not hold', () => {
    const entry = entryOf('polars.arg_sort_by');
    const more = {
      parameter: 'more_exprs',
      value: { kind: 'list', items: [columnArgument('b')] },
    } as const;
    const notPicked = {
      parameter: 'exprs',
      value: { kind: 'expression', root: { kind: 'hole' }, methods: [] },
    } as const;

    expect(valueLabels(entry, call('polars.arg_sort_by', [notPicked, more]), 'exprs')).toEqual([
      { label: 'b', index: 1 },
    ]);
    expect(valueLabels(entry, call('polars.arg_sort_by', [more]), 'exprs')).toEqual([
      { label: 'b', index: 0 },
    ]);
  });
});

describe('what opens when a function is picked', () => {
  it('is the first part it must be given, or the first value of its list', () => {
    expect(openingOf(entryOf('polars.date'))).toEqual({
      kind: 'parameter',
      parameter: 'year',
      item: null,
    });
    expect(openingOf(entryOf('polars.coalesce'))).toEqual({
      kind: 'parameter',
      parameter: 'exprs',
      item: null,
    });
    expect(openingOf(entryOf('polars.format'))).toEqual({
      kind: 'parameter',
      parameter: 'f_string',
      item: null,
    });
    expect(openingOf(entryOf('polars.business_day_count'))).toEqual({
      kind: 'parameter',
      parameter: 'start',
      item: null,
    });
  });

  it('is the first test of a condition for `when`', () => {
    expect(openingOf(entryOf('polars.when'))).toEqual({
      kind: 'parameter',
      parameter: 'predicates',
      item: 0,
    });
  });

  it('is nothing for a list with no value in it, which waits for its faint word', () => {
    expect(openingOf(entryOf('polars.sum_horizontal'))).toEqual({ kind: 'nothing' });
    expect(openingOf(entryOf('polars.struct'))).toEqual({ kind: 'nothing' });
  });

  it('is the list of methods for a function that is given nothing it must have', () => {
    for (const id of ['polars.len', 'polars.duration', 'polars.int_range', 'polars.element']) {
      expect(openingOf(entryOf(id)), id).toEqual({ kind: 'methods' });
    }
    expect(openingOf(null)).toEqual({ kind: 'methods' });
  });
});

describe('what opens once an expression has been put inside a function as its first value', () => {
  it('is the next part the function must be given, as the first is held by the expression', () => {
    // `polars.date(year=<expression>, month, day)`: the year is the expression, so the month is
    // what is next.
    expect(openingAfterWrap(entryOf('polars.date'))).toEqual({
      kind: 'parameter',
      parameter: 'month',
      item: null,
    });
    expect(openingAfterWrap(entryOf('polars.datetime'))).toEqual({
      kind: 'parameter',
      parameter: 'month',
      item: null,
    });
    expect(openingAfterWrap(entryOf('polars.business_day_count'))).toEqual({
      kind: 'parameter',
      parameter: 'end',
      item: null,
    });
  });

  it('is nothing where the expression was the one value the function must be given', () => {
    for (const id of ['polars.from_epoch', 'polars.coalesce', 'polars.concat_str']) {
      expect(openingAfterWrap(entryOf(id)), id).toEqual({ kind: 'nothing' });
    }
    // A list that is only a list has the expression as its first item, and waits for its faint
    // word.
    expect(openingAfterWrap(entryOf('polars.sum_horizontal'))).toEqual({ kind: 'nothing' });
    expect(openingAfterWrap(null)).toEqual({ kind: 'nothing' });
  });

  it('is nothing for a condition, which holds the expression as its first test and draws its cases itself', () => {
    expect(openingAfterWrap(entryOf('polars.when'))).toEqual({ kind: 'nothing' });
  });
});

describe('the colour of a root function of an expression', () => {
  it('is a call’s own, which is none of those of a column, a value, an input or a method', () => {
    expect(ROOT_FUNCTION_TONE).toBe('call');
    for (const other of ['column', 'value', 'input', 'table', 'function', 'ink']) {
      expect(ROOT_FUNCTION_TONE).not.toBe(other);
    }
  });
});
