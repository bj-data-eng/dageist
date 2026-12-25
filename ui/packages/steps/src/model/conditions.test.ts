import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView } from '@dageist/host';

import { bare, calls, expressionFrom, col } from '../../test-support/expressions';
import {
  GROUP_WORDS,
  conditionLayoutOf,
  emptyConditionIsWrong,
  groupChange,
  groupId,
  groupOf,
  groupOfKind,
  groupWordOf,
  groupWording,
  headChange,
  itemsOf,
  lineChoices,
  linesPath,
  removalOf,
} from './conditions';
import { ROOT_SEGMENT, itemSegment, methodSegment, parameterSegment } from './doc';
import type { ExpressionView } from './doc';

/** A test of the column `name` against no value. */
function test(name: string): ExpressionView {
  return expressionFrom(calls(col(name)), [bare('Expr.eq')]);
}

/** A group of `entry` holding `lines`. */
function group(entry: string, lines: readonly ExpressionView[]): ExpressionView {
  const call: CallView = {
    entry,
    arguments: [{ parameter: 'exprs', value: { kind: 'list', items: lines } }],
  };
  return expressionFrom(calls(call));
}

const ANY = 'polars.any_horizontal';
const ALL = 'polars.all_horizontal';

/** A list of conditions holding `items`. */
function list(...items: readonly ExpressionView[]): ArgumentView {
  return { kind: 'list', items };
}

describe('the groups of a condition', () => {
  it('are two, each made by the function the catalogue gives it', () => {
    expect(GROUP_WORDS).toEqual(['all', 'any']);
    expect(groupId('all')).toBe(ALL);
    expect(groupId('any')).toBe(ANY);
    expect(groupWordOf(ANY)).toBe('any');
    expect(groupWordOf(ALL)).toBe('all');
    expect(groupWordOf('polars.max_horizontal')).toBeNull();
  });

  it('are worded as the word over their predicates and what it asks of them', () => {
    expect(groupWording('all')).toEqual({
      text: 'all of',
      hint: 'every predicate is true',
      joiner: 'and',
    });
    expect(groupWording('any')).toEqual({
      text: 'any of',
      hint: 'at least one predicate is true',
      joiner: 'or',
    });
  });

  it('are a call of the function alone, with the lines it holds', () => {
    const lines = [test('a'), test('b')];
    expect(groupOf(group(ANY, lines))).toMatchObject({ word: 'any', lines: list(...lines) });
    expect(groupOf(group(ALL, []))).toMatchObject({ word: 'all' });
  });

  it('are not a group with a method after it, a call of another function, or a column', () => {
    expect(groupOf({ ...group(ANY, [test('a')]), methods: [bare('Expr.not_')] })).toBeNull();
    expect(groupOf(group('polars.max_horizontal', [test('a')]))).toBeNull();
    expect(groupOf(test('a'))).toBeNull();
    expect(groupOf(expressionFrom({ kind: 'hole' }))).toBeNull();
  });

  it('keep their lines at the parameter exprs of their call, under the root', () => {
    expect(linesPath([itemSegment(2)])).toEqual([
      itemSegment(2),
      ROOT_SEGMENT,
      parameterSegment('exprs'),
    ]);
    expect(itemsOf(undefined)).toEqual([]);
    expect(itemsOf({ kind: 'string', value: 'x' })).toEqual([]);
    expect(itemsOf(list(test('a')))).toHaveLength(1);
  });
});

describe('how a condition is laid out', () => {
  it('is all of its lines for a list of tests, and for nothing given', () => {
    const tests = list(test('a'), test('b'));
    expect(conditionLayoutOf(tests)).toEqual({
      word: 'all',
      held: 'list',
      within: [],
      lines: tests,
    });
    expect(conditionLayoutOf(undefined)).toMatchObject({ word: 'all', held: 'list' });
  });

  it('is the one group a list holds alone, headed by its word, with the lines of that group', () => {
    const lines = list(test('a'), test('b'));
    const layout = conditionLayoutOf(list(group(ANY, [test('a'), test('b')])));
    expect(layout).toEqual({
      word: 'any',
      held: 'group',
      within: [itemSegment(0), ROOT_SEGMENT, parameterSegment('exprs')],
      lines,
    });
    expect(conditionLayoutOf(list(group(ALL, [test('a')]))).word).toBe('all');
  });

  it('is all of its lines where a group is one of several, which is drawn as a line', () => {
    const layout = conditionLayoutOf(list(test('a'), group(ANY, [test('b')])));
    expect(layout).toMatchObject({ word: 'all', held: 'list', within: [] });
  });
});

describe('what picking a word for a condition asks of the engine', () => {
  const plain = conditionLayoutOf(list(test('a'), test('b')));
  const anyHeld = conditionLayoutOf(list(group(ANY, [test('a')])));
  const allHeld = conditionLayoutOf(list(group(ALL, [test('a')])));

  it('is nothing where the condition already reads so', () => {
    expect(headChange(plain, 'all')).toEqual({ change: 'keep' });
    expect(headChange(anyHeld, 'any')).toEqual({ change: 'keep' });
    expect(headChange(allHeld, 'all')).toEqual({ change: 'keep' });
  });

  it('is making a group of every line of a list that is picked as any of', () => {
    expect(headChange(plain, 'any')).toEqual({ change: 'group', entry: ANY });
  });

  it('is taking the group apart where a group of any is picked as all of', () => {
    expect(headChange(anyHeld, 'all')).toEqual({ change: 'ungroup' });
  });

  it('is making a group of all of any where it is picked so', () => {
    expect(headChange(allHeld, 'any')).toEqual({ change: 'swap', entry: ANY });
  });

  it('is making a group that is a line the other group, and nothing where it is the same', () => {
    expect(groupChange('any', 'all')).toEqual({ change: 'swap', entry: ALL });
    expect(groupChange('all', 'any')).toEqual({ change: 'swap', entry: ANY });
    expect(groupChange('any', 'any')).toEqual({ change: 'keep' });
  });
});

describe('what the list that adds a line offers', () => {
  it('is a comparison, a group of each kind and an expression, in that order', () => {
    expect(lineChoices().map((choice) => choice.kind)).toEqual([
      'comparison',
      'all',
      'any',
      'expression',
    ]);
  });

  it('says of each group what it asks of its predicates', () => {
    const notes = lineChoices().flatMap((choice) => (choice.kind === 'any' ? [choice.note] : []));
    expect(notes).toEqual([
      'a group of predicates of its own where at least one predicate is true',
    ]);
  });

  it('makes a group of a line of kind all or any, and no group of a comparison or an expression', () => {
    expect(groupOfKind('all')).toBe('all');
    expect(groupOfKind('any')).toBe('any');
    expect(groupOfKind('comparison')).toBeNull();
    expect(groupOfKind('expression')).toBeNull();
  });
});

describe('what taking away a line takes away', () => {
  it('is the line, except where it is the last of a group, which is then taken away with it', () => {
    expect(removalOf(3, true)).toBe('line');
    expect(removalOf(2, true)).toBe('line');
    expect(removalOf(1, true)).toBe('group');
    expect(removalOf(1, false)).toBe('line');
  });
});

/** A `when` that holds the keyword constraints `pairs` and no predicate. */
function constrained(pairs: Extract<ArgumentView, { kind: 'pairs' }>['pairs']): CallView {
  return {
    entry: 'polars.when',
    arguments: [{ parameter: 'constraints', value: { kind: 'pairs', pairs } }],
  };
}

describe('a condition with no predicate in it', () => {
  const root = [parameterSegment('named_exprs'), ROOT_SEGMENT];

  it('is a mistake of a `when`, whatever the engine says of the step', () => {
    expect(emptyConditionIsWrong(bare('polars.when'), root, null)).toBe(true);
    expect(emptyConditionIsWrong(bare('Then.when'), [methodSegment(1)], null)).toBe(true);
    expect(emptyConditionIsWrong(bare('ChainedThen.when'), [methodSegment(3)], null)).toBe(true);
  });

  it('is none of a `when` that holds a keyword constraint', () => {
    const region: ArgumentView = { kind: 'columns', names: ['region'] };
    const north: ArgumentView = { kind: 'string', value: 'North' };
    expect(emptyConditionIsWrong(constrained([{ key: region, value: north }]), root, null)).toBe(
      false,
    );
    expect(emptyConditionIsWrong(constrained([]), root, null)).toBe(true);
  });

  it('is none of a call that the engine runs without one', () => {
    expect(emptyConditionIsWrong(bare('LazyFrame.filter'), [], null)).toBe(false);
    expect(emptyConditionIsWrong(bare('LazyGroupBy.having'), [methodSegment(0)], null)).toBe(false);
  });

  it('is a mistake where the engine refuses the call that takes it, and not another part', () => {
    expect(emptyConditionIsWrong(bare('LazyFrame.join_where'), [], [])).toBe(true);
    expect(
      emptyConditionIsWrong(bare('LazyFrame.join_where'), [], [parameterSegment('other')]),
    ).toBe(false);
    expect(emptyConditionIsWrong(bare('LazyGroupBy.having'), [methodSegment(0)], [])).toBe(false);
  });
});
