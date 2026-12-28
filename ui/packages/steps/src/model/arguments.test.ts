import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView, DtypeView, EntryView, ParameterView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import { bare, calls, col, expressionFrom, lit } from '../../test-support/expressions';
import type { AddedTo } from './arguments';
import {
  addingWord,
  bracketsOf,
  isArgumentDrawn,
  isByPosition,
  isForEvery,
  isGrouped,
  openingPathOf,
  waitingParameters,
} from './arguments';
import { indexCatalogue } from './catalogue';
import type { ExpressionView } from './doc';
import { itemSegment, parameterSegment } from './doc';

const catalogue = decodeCatalogue(catalogueFixture);

/** The entry of the catalogue called `id`. */
function entryOf(id: string): EntryView {
  const found = catalogue.entries.find((entry) => entry.id === id);
  if (found === undefined) throw new Error(`no entry ${id}`);
  return found;
}

/** The parameter `name` of the entry `id`. */
function parameterOf(id: string, name: string): ParameterView {
  const found = entryOf(id).parameters.find((parameter) => parameter.name === name);
  if (found === undefined) throw new Error(`no parameter ${name} of ${id}`);
  return found;
}

const REGION = expressionFrom(calls(col('region')));
const QUANTITY = expressionFrom(calls(col('quantity')));

/** The list of `items`. */
function list(...items: ArgumentView[]): ArgumentView {
  return { kind: 'list', items };
}

/** The Boolean `value`. */
function boolean(value: boolean): ArgumentView {
  return { kind: 'boolean', value };
}

/** Which arguments of a call of `id` that holds `given` are written without their names. */
function unnamed(id: string, ...given: readonly string[]): readonly string[] {
  const call: CallView = {
    entry: id,
    arguments: given.map((parameter) => ({ parameter, value: REGION })),
  };
  return given.filter((name) => isByPosition(entryOf(id), call, parameterOf(id, name)));
}

describe('an argument that is written without its name', () => {
  // The signatures are those of the Python API.
  it('is the first one, and none after it', () => {
    // is_between(lower_bound, upper_bound, closed='both')
    expect(unnamed('Expr.is_between', 'lower_bound', 'upper_bound', 'closed')).toEqual([
      'lower_bound',
    ]);
    // rank(method='average', *, descending=False, seed=None)
    expect(unnamed('Expr.rank', 'method', 'descending')).toEqual(['method']);
  });

  it('is not a first one that Python takes only by its name', () => {
    // str.to_integer(*, base=10, ...) and cum_sum(*, reverse=False)
    expect(unnamed('Expr.str.to_integer', 'base')).toEqual([]);
    expect(unnamed('Expr.cum_sum', 'reverse')).toEqual([]);
  });

  it('is one of a starred parameter where every one before it is given without its name', () => {
    // over(partition_by=None, *more_exprs, order_by=None, ...)
    expect(unnamed('Expr.over', 'partition_by', 'more_exprs', 'order_by')).toEqual([
      'partition_by',
      'more_exprs',
    ]);
    expect(unnamed('Expr.over', 'more_exprs', 'order_by')).toEqual([]);
  });

  it('is no keyword argument, which has a name of its own', () => {
    expect(unnamed('Expr.filter', 'predicates', 'constraints')).toEqual(['predicates']);
  });
});

const ABS: CallView = { entry: 'Expr.abs', arguments: [] };
const INDEXED = indexCatalogue(catalogue);

/** Whether `expression` stands in brackets inside a method. */
function grouped(expression: ExpressionView): boolean {
  return isGrouped(expression);
}

describe('an expression inside what a method is given', () => {
  it('stands in brackets where methods follow its root', () => {
    expect(grouped(expressionFrom(calls(col('quantity')), [ABS]))).toBe(true);
    expect(grouped(expressionFrom(calls(col('quantity'))))).toBe(false);
  });

  it('stands in them too after a function that is written on one line', () => {
    // len() takes nothing that is an expression, and duration() is given none here.
    for (const entry of ['polars.len', 'polars.duration']) {
      expect(grouped(expressionFrom(calls(bare(entry)), [ABS])), entry).toBe(true);
    }
  });

  it('stands in them whatever its root is, so that what follows the brackets is not part of it', () => {
    expect(grouped(expressionFrom(calls(bare('polars.coalesce')), [ABS]))).toBe(true);
    const cases = [bare('When.then'), bare('Then.otherwise')];
    expect(grouped(expressionFrom(calls(bare('polars.when')), [...cases, ABS]))).toBe(true);
    // The cases of a `when` are methods, so it stands in them with nothing after `otherwise` too.
    expect(grouped(expressionFrom(calls(bare('polars.when')), cases))).toBe(true);
  });

  it('stands in none where it is a function alone, which has brackets of its own', () => {
    expect(grouped(expressionFrom(calls(bare('polars.coalesce'))))).toBe(false);
  });
});

/**
 * The word that adds to the parameter `name` of the step or the method `id`, which holds `argument`:
 * `closed` where brackets stand round it or a comma after it, and `waiting` what waits after it.
 */
function adding(
  id: string,
  name: string,
  argument: ArgumentView | undefined,
  following: Partial<Pick<AddedTo, 'closed' | 'waiting'>> = {},
): string {
  const parameter = parameterOf(id, name);
  return addingWord(
    {
      parameter,
      argument,
      inMethod: id.startsWith('Expr.'),
      closed: false,
      waiting: null,
      ...following,
    },
    INDEXED,
  );
}

/** The word after `last`, the last item of the parameter `name` of the method `id`. */
function after(last: ArgumentView, id: string, name: string): string {
  return adding(id, name, list(REGION, last));
}

/** The dtype `dtype` for one column. */
function dtypeOfOne(dtype: DtypeView): ArgumentView {
  return {
    kind: 'pairs',
    pairs: [{ key: { kind: 'columns', names: ['a'] }, value: { kind: 'dtype', dtype } }],
  };
}

describe('the faint word after the items of a list', () => {
  const chained = expressionFrom(calls(col('region')), [ABS]);
  const called = expressionFrom(calls(bare('polars.any_horizontal')));

  it('is a plus after a word, which shows what it adds', () => {
    expect(after(QUANTITY, 'Expr.over', 'partition_by')).toBe('+');
    expect(adding('Expr.over', 'order_by', undefined)).toBe('+');
    expect(adding('Expr.over', 'order_by', list())).toBe('+');
  });

  it('says what it adds after a closing bracket', () => {
    expect(after(chained, 'Expr.over', 'partition_by')).toBe('+ key');
    expect(after(called, 'Expr.over', 'order_by')).toBe('+ key');
    expect(after(called, 'Expr.filter', 'predicates')).toBe('+ predicate');
    expect(after(called, 'Expr.and_', 'others')).toBe('+ value');
  });

  it('says what it adds after the brackets round the list and after a comma', () => {
    // over([region, quantity], order_by=...) and over(region, order_by=...)
    const keys = list(REGION, QUANTITY);
    expect(adding('Expr.over', 'partition_by', keys, { closed: true })).toBe('+ key');
    expect(adding('Expr.over', 'partition_by', list(REGION), { closed: true })).toBe('+ key');
  });

  it('is a plus after a word that waits for its value', () => {
    expect(
      adding('Expr.over', 'partition_by', list(chained), { waiting: { value: undefined } }),
    ).toBe('+');
  });

  it('says that it adds an entry after a dtype with parameters, and is a plus after one without', () => {
    const int64: DtypeView = { kind: 'simple', name: 'Int64' };
    expect(adding('LazyFrame.cast', 'dtypes', dtypeOfOne(int64))).toBe('+');
    expect(adding('LazyFrame.cast', 'dtypes', dtypeOfOne({ kind: 'list', inner: int64 }))).toBe(
      '+ entry',
    );
  });

  it('says what it adds after the lines of a condition', () => {
    const when = expressionFrom(calls(bare('polars.when')), [
      bare('When.then'),
      bare('Then.otherwise'),
    ]);
    expect(adding('LazyFrame.sort', 'by', list(when))).toBe('+ key');
    // A method after `otherwise` stands on a line of its own among them.
    const followed = { ...when, methods: [...when.methods, ABS] };
    expect(adding('LazyFrame.sort', 'by', list(followed))).toBe('+ key');
  });

  it('says what it adds after a list literal, which ends in a bracket however it is held', () => {
    const literal = list({ kind: 'integer', shown: '1' }, { kind: 'integer', shown: '2' });
    expect(after(literal, 'Expr.and_', 'others')).toBe('+ value');
    expect(after(expressionFrom(calls(lit(literal))), 'Expr.and_', 'others')).toBe('+ value');
  });

  it('is a plus after a function that has no brackets', () => {
    expect(after(expressionFrom(calls(bare('polars.len'))), 'Expr.and_', 'others')).toBe('+');
  });

  it('is a plus after an expression of a step that ends in a word, since it stands in no brackets', () => {
    expect(adding('LazyFrame.sort', 'by', list(chained))).toBe('+');
    expect(adding('LazyFrame.sort', 'by', list(called))).toBe('+ key');
  });

  it('says what it adds after an expression of a step whose last method ends in a bracket or a plus', () => {
    // quantity.add(duration(days=quantity)) and quantity.sum().over(region)
    const days = { parameter: 'days', value: QUANTITY };
    const duration = expressionFrom(calls({ entry: 'polars.duration', arguments: [days] }));
    const added = expressionFrom(calls(col('quantity')), [
      { entry: 'Expr.add', arguments: [{ parameter: 'other', value: duration }] },
    ]);
    const windowed = expressionFrom(calls(col('quantity')), [
      { entry: 'Expr.over', arguments: [{ parameter: 'partition_by', value: list(REGION) }] },
    ]);
    expect(adding('LazyFrame.sort', 'by', list(added))).toBe('+ key');
    expect(adding('LazyFrame.sort', 'by', list(windowed))).toBe('+ key');
  });

  it('calls what a method sorts by a key, as it does for a step', () => {
    for (const id of ['Expr.sort_by', 'Expr.top_k_by', 'Expr.bottom_k_by']) {
      expect(after(chained, id, 'by'), id).toBe('+ key');
    }
  });
});

/** The word after an entry of dtypes for columns that waits for its column and has `dtype` picked. */
function afterWaiting(dtype: DtypeView): string {
  return adding('LazyFrame.cast', 'dtypes', undefined, {
    waiting: { value: { kind: 'dtype', dtype } },
  });
}

describe('the faint word after an entry that waits for its key', () => {
  it('is a plus where its value is a word, and says what it adds where that ends in a bracket', () => {
    expect(afterWaiting({ kind: 'simple', name: 'Int64' })).toBe('+');
    expect(afterWaiting({ kind: 'duration', timeUnit: 'us' })).toBe('+ entry');
  });
});

describe('what opens when an argument is given', () => {
  const path = [parameterSegment('held')];

  it('is the first item of a list of items, and the parameter where one list of offers holds it all', () => {
    const opens = (id: string, name: string) => openingPathOf(parameterOf(id, name), path);
    expect(opens('Expr.over', 'partition_by')).toEqual([...path, itemSegment(0)]);
    expect(opens('Expr.is_between', 'upper_bound')).toEqual(path);
    expect(opens('LazyFrame.unpivot', 'index')).toEqual(path);
    expect(opens('LazyFrame.join_asof', 'by')).toEqual(path);
  });
});

describe('the first argument of a method', () => {
  const characters = parameterOf('Expr.str.strip_chars', 'characters');

  it('is not drawn where it is not given and the method runs without it', () => {
    expect(isArgumentDrawn(characters, undefined, false)).toBe(false);
    expect(isArgumentDrawn(characters, REGION, false)).toBe(true);
  });

  it('is drawn as a slot that waits where the method needs it or the engine refuses the method', () => {
    const lower = parameterOf('Expr.is_between', 'lower_bound');
    expect(isArgumentDrawn(lower, undefined, false)).toBe(true);
    expect(isArgumentDrawn(characters, undefined, true)).toBe(true);
  });
});

/** The names of those that wait in a call of `id` that gives `given`. */
function waiting(id: string, refused: boolean, ...given: readonly string[]): readonly string[] {
  return waitingParameters(
    entryOf(id),
    { entry: id, arguments: given.map((parameter) => ({ parameter, value: REGION })) },
    refused,
  ).map(({ name }) => name);
}

describe('the other arguments of a method that wait for their value', () => {
  it('are those that the method needs and that are not given', () => {
    expect(waiting('Expr.sort_by', false)).toEqual(['by']);
    expect(waiting('Expr.sort_by', false, 'by')).toEqual([]);
    expect(waiting('Expr.str.replace', false, 'pattern')).toEqual(['value']);
  });

  it('are the keys of a window that the engine refuses for the lack of them', () => {
    // over() is refused: at least one of partition_by and order_by must be specified.
    expect(waiting('Expr.over', true)).toEqual(['partition_by']);
    expect(waiting('Expr.over', false, 'order_by')).toEqual([]);
  });

  it('are neither the one drawn beside the name of the method nor an option of a refused one', () => {
    expect(waiting('Expr.is_between', false, 'upper_bound')).toEqual([]);
    expect(waiting('Expr.cum_sum', true)).toEqual([]);
  });
});

/** An argument after its name, with none after it. */
const NAMED = { named: true, followed: false };

describe('the brackets of an argument', () => {
  it('are those of a list round more than one item, and none round one', () => {
    const orderBy = parameterOf('Expr.over', 'order_by');
    expect(bracketsOf(orderBy, list(REGION, QUANTITY), NAMED)).toBe('list');
    expect(bracketsOf(orderBy, list(REGION), NAMED)).toBeNull();
    expect(bracketsOf(orderBy, undefined, NAMED)).toBeNull();
  });

  it('are those of a list round more than one column, also in one argument', () => {
    const on = parameterOf('LazyFrame.unpivot', 'on');
    expect(bracketsOf(on, { kind: 'columns', names: ['region', 'quantity'] }, NAMED)).toBe('list');
    expect(bracketsOf(on, { kind: 'columns', names: ['region'] }, NAMED)).toBeNull();
  });

  it('are those of a dictionary round a value for each item, and none round one for every item', () => {
    const descending = parameterOf('LazyFrame.sort', 'descending');
    expect(bracketsOf(descending, list(boolean(true), boolean(false)), NAMED)).toBe('dictionary');
    expect(bracketsOf(descending, boolean(true), NAMED)).toBeNull();
    expect(bracketsOf(descending, list(boolean(true)), NAMED)).toBeNull();
  });

  it('are those of a dictionary round pairs, and none round keyword arguments or one dtype', () => {
    const pairs: ArgumentView = {
      kind: 'pairs',
      pairs: [
        {
          key: { kind: 'columns', names: ['region'] },
          value: { kind: 'dtype', dtype: { kind: 'simple', name: 'String' } },
        },
      ],
    };
    const dtypes = parameterOf('LazyFrame.cast', 'dtypes');
    expect(bracketsOf(dtypes, pairs, NAMED)).toBe('dictionary');
    expect(
      bracketsOf(dtypes, { kind: 'dtype', dtype: { kind: 'simple', name: 'String' } }, NAMED),
    ).toBeNull();
    expect(bracketsOf(parameterOf('polars.struct', 'named_exprs'), pairs, NAMED)).toBeNull();
  });

  it('are those of a list without its name, where another argument follows it on its line', () => {
    const on = parameterOf('LazyFrame.unpivot', 'on');
    const columns: ArgumentView = { kind: 'columns', names: ['region', 'quantity'] };
    expect(bracketsOf(on, columns, { named: false, followed: true })).toBe('list');
    expect(bracketsOf(on, columns, { named: false, followed: false })).toBeNull();
  });

  it('are none round the arguments of a starred parameter without its name', () => {
    const more = parameterOf('Expr.over', 'more_exprs');
    expect(bracketsOf(more, list(REGION, QUANTITY), { named: false, followed: true })).toBeNull();
    expect(bracketsOf(more, list(REGION, QUANTITY), NAMED)).toBe('list');
  });

  it('are none round one value', () => {
    expect(bracketsOf(parameterOf('Expr.is_between', 'upper_bound'), REGION, NAMED)).toBeNull();
  });
});

describe('one value for every item', () => {
  it('is a value alone or a list of one', () => {
    expect(isForEvery(boolean(true))).toBe(true);
    expect(isForEvery(list(boolean(true)))).toBe(true);
    expect(isForEvery(list(boolean(true), boolean(false)))).toBe(false);
  });
});
