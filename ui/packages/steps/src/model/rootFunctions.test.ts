import { describe, expect, it } from 'vitest';

import type { CallView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import { col } from '../../test-support/expressions';
import { indexCatalogue } from './catalogue';
import {
  hasLines,
  inlineOptions,
  lineOptions,
  ROOT_FUNCTION_TONE,
  openingAfterWrap,
  openingOf,
  parameterLayoutOf,
  rootFunctionLayoutOf,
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
    inline: inlineOptions(layout).map((parameter) => parameter.name),
    lines: lineOptions(layout).map((parameter) => parameter.name),
  };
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
        inline: [],
        lines: [],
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

  it('has its other options follow its name, with what it is ordered by and the Boolean options', () => {
    expect(layoutOf('polars.concat_str')).toEqual({
      lists: [['exprs', 'more_exprs']],
      required: [],
      options: ['separator', 'ignore_nulls'],
      inline: ['separator', 'ignore_nulls'],
      lines: [],
    });
    expect(layoutOf('polars.arg_sort_by').inline).toEqual([
      'descending',
      'nulls_last',
      'maintain_order',
    ]);
  });

  it('draws the named pairs of a struct on a line of its own beside its list', () => {
    expect(layoutOf('polars.struct')).toEqual({
      lists: [[null, 'exprs']],
      required: [],
      options: ['named_exprs'],
      inline: [],
      lines: ['named_exprs'],
    });
  });
});

describe('a function whose values are named parts', () => {
  it('waits for each part it must be given, named as Polars names it', () => {
    expect(layoutOf('polars.date')).toEqual({
      lists: [],
      required: ['year', 'month', 'day'],
      options: [],
      inline: [],
      lines: [],
    });
    expect(layoutOf('polars.arctan2').required).toEqual(['y', 'x']);
    expect(layoutOf('polars.corr').required).toEqual(['a', 'b']);
    expect(layoutOf('polars.from_epoch').required).toEqual(['column']);
  });

  it('waits for a part that is a literal too, as the format string of a format does', () => {
    expect(layoutOf('polars.format').required).toEqual(['f_string']);
    expect(layoutOf('polars.rolling_corr').required).toEqual(['a', 'b', 'window_size']);
  });

  it('adds a part Polars has a default for as an option, drawn on a line once it is given', () => {
    const datetime = layoutOf('polars.datetime');
    expect(datetime.required).toEqual(['year', 'month', 'day']);
    expect(datetime.lines).toEqual(['hour', 'minute', 'second', 'microsecond']);
    expect(datetime.inline).toEqual(['time_unit', 'time_zone', 'ambiguous']);
    // Every part of a duration has a default, so none is waited for.
    const duration = layoutOf('polars.duration');
    expect(duration.required).toEqual([]);
    expect(duration.lines).toEqual([
      'weeks',
      'days',
      'hours',
      'minutes',
      'seconds',
      'milliseconds',
      'microseconds',
      'nanoseconds',
    ]);
    expect(duration.inline).toEqual(['time_unit']);
    expect(layoutOf('polars.int_range')).toMatchObject({
      required: [],
      lines: ['start', 'end'],
      inline: ['step', 'dtype'],
    });
    expect(layoutOf('polars.business_day_count')).toMatchObject({
      required: ['start', 'end'],
      lines: ['holidays'],
      inline: ['week_mask'],
    });
  });

  it('draws the options of a range after its name, as a method’s options follow the method', () => {
    expect(layoutOf('polars.date_range')).toMatchObject({
      required: ['start', 'end'],
      inline: ['interval', 'closed'],
    });
    expect(layoutOf('polars.time_range')).toMatchObject({
      required: [],
      lines: ['start', 'end'],
      inline: ['interval', 'closed'],
    });
  });
});

describe('a function that is given nothing on lines of its own', () => {
  it('is drawn on one line: `len`, `first`, `element` and a row index', () => {
    for (const id of ['polars.len', 'polars.first', 'polars.last', 'polars.element']) {
      expect(layoutOf(id), id).toEqual({
        lists: [],
        required: [],
        options: [],
        inline: [],
        lines: [],
      });
      expect(hasLines(rootFunctionLayoutOf(entryOf(id)), call(id)), id).toBe(false);
    }
    expect(layoutOf('polars.row_index').inline).toEqual(['name']);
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

  it('is drawn on lines as soon as it has a part, a list, or an option that is an expression given', () => {
    const date = rootFunctionLayoutOf(entryOf('polars.date'));
    expect(hasLines(date, call('polars.date'))).toBe(true);
    const duration = rootFunctionLayoutOf(entryOf('polars.duration'));
    expect(hasLines(duration, call('polars.duration'))).toBe(false);
    expect(
      hasLines(
        duration,
        call('polars.duration', [{ parameter: 'hours', value: columnArgument('h') }]),
      ),
    ).toBe(true);
    // An option that follows the name is not a line of its own.
    expect(
      hasLines(
        duration,
        call('polars.duration', [
          { parameter: 'time_unit', value: { kind: 'choice', word: 'us' } },
        ]),
      ),
    ).toBe(false);
    expect(
      hasLines(
        rootFunctionLayoutOf(entryOf('polars.sum_horizontal')),
        call('polars.sum_horizontal'),
      ),
    ).toBe(true);
  });

  it('is drawn by nothing where the catalogue lacks the function', () => {
    expect(rootFunctionLayoutOf(null)).toEqual({ lists: [], required: [], options: [] });
  });
});

/** The parameter `name` of the function called `id`. */
function parameterOf(id: string, name: string) {
  const found = entryOf(id).parameters.find((held) => held.name === name);
  if (found === undefined) throw new Error(`no parameter ${name}`);
  return found;
}

describe('where a part that is given is drawn', () => {
  it('is on a line for an expression and for pairs, and after the name for any other value', () => {
    expect(parameterLayoutOf(parameterOf('polars.datetime', 'hour'))).toBe('line');
    expect(parameterLayoutOf(parameterOf('polars.struct', 'named_exprs'))).toBe('line');
    expect(parameterLayoutOf(parameterOf('polars.datetime', 'time_zone'))).toBe('inline');
    expect(parameterLayoutOf(parameterOf('polars.datetime', 'time_unit'))).toBe('inline');
    expect(parameterLayoutOf(parameterOf('polars.concat_str', 'separator'))).toBe('inline');
    expect(parameterLayoutOf(parameterOf('polars.concat_str', 'ignore_nulls'))).toBe('inline');
    expect(parameterLayoutOf(parameterOf('polars.int_range', 'dtype'))).toBe('inline');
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
    // A value with no pick is not a key yet.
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
