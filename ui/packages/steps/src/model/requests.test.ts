import { describe, expect, it } from 'vitest';

import type { ParameterKindView, LiteralView } from '@dageist/host';

import {
  HOLE,
  canBeLeftUnpicked,
  columnArgument,
  booleanArgument,
  inputArgument,
  listArgument,
  listOfOne,
  literalArgument,
  literalExpression,
  literalRoot,
  wordArgument,
} from './requests';

const integer = (value: number): LiteralView => ({ kind: 'integer', value, shown: String(value) });
const float = (value: number): LiteralView => ({ kind: 'float', value, shown: String(value) });
const stringLiteral = (value: string): LiteralView => ({
  kind: 'string',
  value,
  shown: `"${value}"`,
});
const booleanLiteral = (value: boolean): LiteralView => ({
  kind: 'boolean',
  value,
  shown: value ? 'True' : 'False',
});
const list = (items: readonly LiteralView[]): LiteralView => ({
  kind: 'list',
  items,
  shown: `[${items.map((item) => item.shown).join(', ')}]`,
});

const valueOf = (
  type: 'integer' | 'float' | 'string' | 'date' | 'any' | 'anyorlist',
): ParameterKindView => ({
  kind: 'value',
  type,
});

describe('a literal as what an expression begins with', () => {
  it('is one word of the numeric or string literal, which an edit puts in place of what the expression began with', () => {
    expect(literalRoot(integer(3))).toEqual({
      kind: 'literal',
      literal: { kind: 'integer', value: 3 },
    });
    expect(literalRoot(float(1.5))).toEqual({
      kind: 'literal',
      literal: { kind: 'float', value: 1.5 },
    });
    expect(literalRoot(stringLiteral('x'))).toEqual({
      kind: 'literal',
      literal: { kind: 'string', value: 'x' },
    });
  });
});

describe('a literal as the argument of a parameter', () => {
  it('is a one-word expression where the parameter takes an expression', () => {
    expect(literalArgument({ kind: 'expression' }, integer(3))).toEqual({
      kind: 'expression',
      expression: { kind: 'literal', literal: { kind: 'integer', value: 3 } },
    });
    expect(literalExpression(float(1.5))).toEqual({
      kind: 'expression',
      expression: { kind: 'literal', literal: { kind: 'float', value: 1.5 } },
    });
    expect(literalExpression(stringLiteral('x'))).toEqual({
      kind: 'expression',
      expression: { kind: 'literal', literal: { kind: 'string', value: 'x' } },
    });
  });

  it('is an integer or a float of the parameter’s own type where it takes one', () => {
    expect(literalArgument(valueOf('integer'), integer(7))).toEqual({ kind: 'integer', value: 7 });
    expect(literalArgument(valueOf('float'), integer(7))).toEqual({ kind: 'float', value: 7 });
    expect(literalArgument(valueOf('float'), float(2.5))).toEqual({ kind: 'float', value: 2.5 });
  });

  it('is no request where a string is given for a parameter that takes an integer or a float', () => {
    // There is no integer or float in it to send, and a NaN is not one the engine could parse.
    expect(literalArgument(valueOf('integer'), stringLiteral('abc'))).toBeNull();
    expect(literalArgument(valueOf('float'), stringLiteral('abc'))).toBeNull();
    expect(literalArgument(valueOf('integer'), integer(Number.NaN))).toBeNull();
    expect(literalArgument(valueOf('any'), float(Number.NaN))).toBeNull();
  });

  it('is no request for a float that is not finite', () => {
    // JSON has no infinity, so it would reach the host as null.
    expect(literalArgument(valueOf('float'), float(Number.POSITIVE_INFINITY))).toBeNull();
    expect(literalArgument(valueOf('integer'), integer(Number.NEGATIVE_INFINITY))).toBeNull();
    expect(literalArgument(valueOf('any'), float(Number.POSITIVE_INFINITY))).toBeNull();
  });

  it('is a string where the parameter takes a string, written as the literal shows it if it is numeric', () => {
    expect(literalArgument(valueOf('string'), stringLiteral('Company A'))).toEqual({
      kind: 'string',
      value: 'Company A',
    });
    expect(literalArgument(valueOf('string'), integer(12))).toEqual({
      kind: 'string',
      value: '12',
    });
  });

  it('keeps its own kind where the parameter takes a value of any type', () => {
    expect(literalArgument(valueOf('any'), stringLiteral('a'))).toEqual({
      kind: 'string',
      value: 'a',
    });
    expect(literalArgument(valueOf('any'), integer(4))).toEqual({ kind: 'integer', value: 4 });
    expect(literalArgument(valueOf('any'), float(4.5))).toEqual({ kind: 'float', value: 4.5 });
    // A float literal stays a float even where its value is an integer.
    expect(literalArgument(valueOf('any'), float(4))).toEqual({ kind: 'float', value: 4 });
    // An integer too large to be held exactly is sent as a float.
    expect(literalArgument(valueOf('any'), integer(2 ** 60))).toEqual({
      kind: 'float',
      value: 2 ** 60,
    });
  });

  it('is a Boolean where the parameter takes a value of any type, and no Boolean for a parameter that takes an integer or a float', () => {
    expect(literalArgument(valueOf('any'), booleanLiteral(true))).toEqual({
      kind: 'boolean',
      value: true,
    });
    expect(literalArgument(valueOf('anyorlist'), booleanLiteral(false))).toEqual({
      kind: 'boolean',
      value: false,
    });
    expect(literalArgument(valueOf('integer'), booleanLiteral(true))).toBeNull();
    expect(literalArgument(valueOf('float'), booleanLiteral(true))).toBeNull();
  });

  it('is a Boolean as one word of an expression, and a list as one, for a parameter that takes an expression', () => {
    expect(literalExpression(booleanLiteral(true))).toEqual({
      kind: 'expression',
      expression: { kind: 'literal', literal: { kind: 'boolean', value: true } },
    });
    expect(
      literalArgument(
        { kind: 'expression' },
        list([integer(1), stringLiteral('a'), booleanLiteral(false)]),
      ),
    ).toEqual({
      kind: 'expression',
      expression: {
        kind: 'literal',
        literal: {
          kind: 'list',
          items: [
            { kind: 'integer', value: 1 },
            { kind: 'string', value: 'a' },
            { kind: 'boolean', value: false },
          ],
        },
      },
    });
    expect(literalRoot(list([integer(1)]))).toEqual({
      kind: 'literal',
      literal: { kind: 'list', items: [{ kind: 'integer', value: 1 }] },
    });
  });

  it('is a list of the arguments of its items where the parameter takes a value or a list of them, and no list elsewhere', () => {
    expect(
      literalArgument(
        valueOf('anyorlist'),
        list([integer(1), float(2.5), stringLiteral('a'), booleanLiteral(true)]),
      ),
    ).toEqual({
      kind: 'list',
      items: [
        { kind: 'integer', value: 1 },
        { kind: 'float', value: 2.5 },
        { kind: 'string', value: 'a' },
        { kind: 'boolean', value: true },
      ],
    });
    expect(literalArgument(valueOf('anyorlist'), list([]))).toEqual({ kind: 'list', items: [] });
    // A NaN is no value the engine could parse, in a list as alone.
    expect(literalArgument(valueOf('anyorlist'), list([integer(1), float(Number.NaN)]))).toBeNull();
    expect(literalArgument(valueOf('any'), list([integer(1)]))).toBeNull();
    expect(literalArgument(valueOf('integer'), list([integer(1)]))).toBeNull();
  });

  it('is one value of its own kind where the parameter takes a value or a list of them and a value is typed', () => {
    expect(literalArgument(valueOf('anyorlist'), stringLiteral('a'))).toEqual({
      kind: 'string',
      value: 'a',
    });
    expect(literalArgument(valueOf('anyorlist'), integer(4))).toEqual({
      kind: 'integer',
      value: 4,
    });
    expect(literalArgument(valueOf('anyorlist'), float(4))).toEqual({ kind: 'float', value: 4 });
    expect(literalArgument(valueOf('anyorlist'), float(Number.NaN))).toBeNull();
  });

  it('is the string where the parameter takes a duration, a pattern, a time zone or a path', () => {
    expect(literalArgument({ kind: 'duration' }, stringLiteral('1d'))).toEqual({
      kind: 'duration',
      value: '1d',
    });
    expect(
      literalArgument({ kind: 'pattern', literalParameter: null }, stringLiteral('a.*')),
    ).toEqual({
      kind: 'pattern',
      value: 'a.*',
    });
    expect(literalArgument({ kind: 'timeZone', none: null }, stringLiteral('UTC'))).toEqual({
      kind: 'timeZone',
      zone: 'UTC',
    });
    expect(literalArgument({ kind: 'path' }, stringLiteral('a/b'))).toEqual({
      kind: 'path',
      value: 'a/b',
    });
  });

  it('is a string for any other kind', () => {
    expect(literalArgument({ kind: 'boolean' }, stringLiteral('yes'))).toEqual({
      kind: 'string',
      value: 'yes',
    });
  });
});

describe('a picked word as the argument of a parameter', () => {
  it('is a choice, a dtype, a column or a table by the parameter’s kind', () => {
    expect(wordArgument({ kind: 'choice', words: [] }, 'left')).toEqual({
      kind: 'choice',
      word: 'left',
    });
    expect(wordArgument({ kind: 'dtype' }, 'Int8')).toEqual({ kind: 'dtype', name: 'Int8' });
    expect(wordArgument({ kind: 'column' }, 'document_id')).toEqual({
      kind: 'columns',
      names: ['document_id'],
    });
    expect(wordArgument({ kind: 'table' }, 'step_sla')).toEqual({
      kind: 'table',
      name: 'step_sla',
    });
  });

  it('is no time zone for a time zone, and a string for any other kind', () => {
    expect(wordArgument({ kind: 'timeZone', none: null }, 'none')).toEqual({
      kind: 'timeZone',
      zone: null,
    });
    expect(wordArgument({ kind: 'path' }, 'x')).toEqual({ kind: 'string', value: 'x' });
  });
});

describe('the other arguments the editor builds', () => {
  it('are a hole, a column, an input, a Boolean and lists', () => {
    expect(HOLE).toEqual({ kind: 'expression', expression: { kind: 'hole' } });
    expect(columnArgument('document_id')).toEqual({
      kind: 'expression',
      expression: { kind: 'column', name: 'document_id' },
    });
    expect(inputArgument('holidays')).toEqual({
      kind: 'expression',
      expression: { kind: 'input', name: 'holidays' },
    });
    expect(booleanArgument(false)).toEqual({ kind: 'boolean', value: false });
    expect(listArgument([HOLE, columnArgument('a')])).toEqual({
      kind: 'list',
      items: [HOLE, columnArgument('a')],
    });
    expect(listOfOne(booleanArgument(true))).toEqual({
      kind: 'list',
      items: [booleanArgument(true)],
    });
  });

  it('can be left unpicked only for an expression', () => {
    expect(canBeLeftUnpicked({ kind: 'expression' })).toBe(true);
    expect(canBeLeftUnpicked({ kind: 'column' })).toBe(false);
    expect(canBeLeftUnpicked(valueOf('integer'))).toBe(false);
  });
});
