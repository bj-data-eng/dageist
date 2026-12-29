import { describe, expect, it } from 'vitest';

import { DecodeError } from './decode';
import {
  decodeFits,
  decodeOffers,
  decodeOptions,
  decodeReadings,
  decodeStepEntries,
  decodeWraps,
} from './decode-offers';
import fitsArgumentFixture from '../fixtures/fits-argument.json';
import fitsRootFixture from '../fixtures/fits-root.json';
import offersConditionFixture from '../fixtures/offers-condition.json';
import offersRootFixture from '../fixtures/offers-root.json';
import offersValueFixture from '../fixtures/offers-value.json';
import optionsFixture from '../fixtures/options.json';
import stepEntriesFixture from '../fixtures/step-entries.json';
import literalDateFixture from '../fixtures/literal-date.json';
import literalExpressionFixture from '../fixtures/literal-expression.json';
import literalBooleanFixture from '../fixtures/literal-boolean.json';
import literalListUnreadFixture from '../fixtures/literal-list-unread.json';
import literalListFixture from '../fixtures/literal-list.json';
import literalUnreadFixture from '../fixtures/literal-unread.json';
import literalIntegerFixture from '../fixtures/literal-integer.json';
import wrapsRootFixture from '../fixtures/wraps-root.json';
import wrapsValueFixture from '../fixtures/wraps-value.json';
import { replaced, withProperty, without } from '../test-support/tamper';

// The fixtures are written from Rust by the host's snapshot test. They are read as `unknown`,
// as the host's answer is, and the decoder is what says what they are.
const offersRoot: unknown = offersRootFixture;
const offersValue: unknown = offersValueFixture;
const offersCondition: unknown = offersConditionFixture;
const fitsRoot: unknown = fitsRootFixture;
const fitsArgument: unknown = fitsArgumentFixture;
const options: unknown = optionsFixture;
const stepEntries: unknown = stepEntriesFixture;
const literalExpression: unknown = literalExpressionFixture;
const literalInteger: unknown = literalIntegerFixture;
const literalDate: unknown = literalDateFixture;
const literalUnread: unknown = literalUnreadFixture;
const literalBoolean: unknown = literalBooleanFixture;
const literalList: unknown = literalListFixture;
const literalListUnread: unknown = literalListUnreadFixture;
const wrapsValue: unknown = wrapsValueFixture;
const wrapsRoot: unknown = wrapsRootFixture;

/** What decoding `value` with `decode` was refused with. */
function refusal(decode: (value: unknown) => unknown, value: unknown): DecodeError {
  try {
    decode(value);
  } catch (error) {
    if (error instanceof DecodeError) return error;
    throw error;
  }
  throw new Error('the value was not refused');
}

/** Where in the entries of `value` the entry `id` is. */
function entryAt(value: unknown, id: string): number {
  const found = decodeOffers(value).entries.findIndex((entry) => entry.entry === id);
  if (found < 0) throw new Error(`no entry ${id}`);
  return found;
}

describe('the functions that may hold an expression', () => {
  it('say the context position of the expression they were asked at, as the engine took it', () => {
    expect(decodeWraps(wrapsValue).insertionPoint).toEqual({
      context: { outer: 'select', nested: null },
      after: { kind: 'value', dtype: 'Int64', resultLength: 'frameLength' },
      scalarAtSchemaResolution: false,
    });
    expect(decodeWraps(wrapsRoot).insertionPoint.after).toEqual({ kind: 'root' });
  });

  it('are every root function of an expression, and no method', () => {
    const entries = decodeWraps(wrapsValue).entries;
    expect(entries.map((entry) => entry.entry)).toContain('polars.coalesce');
    expect(entries.some((entry) => entry.entry.startsWith('Expr.'))).toBe(false);
    expect(entries.some((entry) => entry.entry.startsWith('LazyFrame.'))).toBe(false);
  });

  it('give what a function that may hold the expression gives, and why the others may not', () => {
    const entries = decodeWraps(wrapsValue).entries;
    // An integer is a count since the Unix epoch, which is a `Datetime`.
    expect(entries.find((entry) => entry.entry === 'polars.from_epoch')?.verdict).toMatchObject({
      kind: 'allowed',
      result: 'Datetime(us)',
      resultLength: 'frameLength',
    });
    // A column is picked by its name, so it holds no expression.
    expect(entries.find((entry) => entry.entry === 'polars.col')?.verdict).toMatchObject({
      kind: 'refused',
      refusal: { reason: '`polars.col` takes no expression to pass the expression to' },
    });
  });

  it('are all refused where the expression has no value yet', () => {
    const entries = decodeWraps(wrapsRoot).entries;
    expect(entries.length).toBeGreaterThan(0);
    expect(entries.every((entry) => entry.verdict.kind === 'refused')).toBe(true);
  });

  it('are refused where the answer is not the functions of a context position', () => {
    expect(refusal(decodeWraps, without(wrapsValue, [], 'entries')).message).toContain('entries');
    expect(refusal(decodeWraps, withProperty(wrapsValue, [], 'extra', 1)).message).toContain(
      'extra',
    );
  });
});

describe('the offers at a context position', () => {
  it('say the context position they were asked at, as the engine took it', () => {
    expect(decodeOffers(offersValue).insertionPoint).toEqual({
      context: { outer: 'select', nested: null },
      after: { kind: 'value', dtype: 'Datetime(us)', resultLength: 'frameLength' },
      scalarAtSchemaResolution: false,
    });
    expect(decodeOffers(offersRoot).insertionPoint.after).toEqual({ kind: 'root' });
  });

  it('offer every entry of the catalogue that is an expression, and no step', () => {
    const entries = decodeOffers(offersValue).entries;
    expect(entries).toHaveLength(461);
    expect(entries.some((entry) => entry.entry.startsWith('LazyFrame.'))).toBe(false);
  });

  it('give what a call that may stand gives, and whether the expression may end there', () => {
    const entries = decodeOffers(offersValue).entries;
    // The date of a timestamp is a date, one for each row, and the expression may end there.
    expect(entries.find((entry) => entry.entry === 'Expr.dt.date')?.verdict).toEqual({
      kind: 'allowed',
      result: 'Date',
      resultLength: 'frameLength',
      ending: { kind: 'allowed' },
    });
    // The first of the timestamps is one timestamp.
    expect(entries.find((entry) => entry.entry === 'Expr.first')?.verdict).toMatchObject({
      kind: 'allowed',
      result: 'Datetime(us)',
      resultLength: 'scalar',
    });
  });

  it('give the reason a call may not stand, and who refused it', () => {
    const sum = decodeOffers(offersValue).entries.find((entry) => entry.entry === 'Expr.sum');
    expect(sum?.verdict).toMatchObject({
      kind: 'refused',
      refusal: { source: { by: 'polars', stage: 'schemaResolution' } },
    });
    expect(sum?.verdict.kind === 'refused' ? sum.verdict.refusal.reason : null).toContain(
      'datetime',
    );
    const element = decodeOffers(offersRoot).entries.find(
      (entry) => entry.entry === 'polars.element',
    );
    expect(element?.verdict).toMatchObject({
      kind: 'refused',
      refusal: { source: { by: 'rule', rule: 'element-only-in-pivot-aggregate' } },
    });
  });

  it('give the argument a method is added with where the tables allow it', () => {
    const entries = decodeOffers(offersValue).entries;
    expect(entries.find((entry) => entry.entry === 'Expr.shift')?.argument).toEqual({
      parameter: 'n',
      literal: { kind: 'integer', value: 1, shown: '1' },
    });
    expect(entries.find((entry) => entry.entry === 'Expr.dt.date')?.argument).toBeNull();
  });

  it('give the unset parameters a method is added with, which a step must give and Polars gives no default', () => {
    const entries = decodeOffers(offersValue).entries;
    const unsetParametersOf = (id: string) =>
      entries.find((entry) => entry.entry === id)?.unsetParameters;
    // A cast gives the dtype it is told, and `is_between` a bound besides the one it takes first.
    expect(unsetParametersOf('Expr.cast')).toEqual(['dtype']);
    expect(unsetParametersOf('Expr.is_between')).toEqual(['upper_bound']);
    // A parameter with a default is an option, and a method the engine refuses is added with none.
    expect(unsetParametersOf('Expr.shift')).toEqual([]);
    expect(unsetParametersOf('Expr.str.replace')).toEqual([]);
  });

  it('continue an unfinished condition with the methods that follow it', () => {
    const allowed = decodeOffers(offersCondition)
      .entries.filter((entry) => entry.verdict.kind === 'allowed')
      .map((entry) => entry.entry);
    expect(allowed).toEqual(['Then.otherwise', 'Then.when']);
  });

  it('are refused with the path of what is wrong', () => {
    const at = entryAt(offersValue, 'Expr.shift');
    expect(
      refusal(
        decodeOffers,
        replaced(offersValue, ['entries', at, 'argument', 'literal', 'kind'], 'big'),
      ).message,
    ).toBe(
      `$.entries[${String(at)}].argument.literal.kind: must be one of "integer", "float", "string", "boolean", "list", not "big"`,
    );
    expect(
      refusal(decodeOffers, without(offersValue, ['entries', at, 'argument', 'literal'], 'shown'))
        .message,
    ).toBe(`$.entries[${String(at)}].argument.literal: is missing the key "shown"`);
    expect(refusal(decodeOffers, without(offersValue, ['entries', at], 'verdict')).message).toBe(
      `$.entries[${String(at)}]: is missing the key "verdict"`,
    );
    expect(refusal(decodeOffers, withProperty(offersValue, [], 'extra', 1)).message).toBe(
      '$: has the key "extra", which the contract lacks',
    );
    expect(
      refusal(
        decodeOffers,
        replaced(offersValue, ['insertionPoint', 'context', 'outer'], 'selects'),
      ).path,
    ).toBe('$.insertionPoint.context.outer');
  });
});

describe('the fits of candidates for a slot', () => {
  it('say the dtype the engine gave each candidate and whether it fits', () => {
    const fits = decodeFits(fitsRoot).fits;
    expect(fits).toHaveLength(5);
    // Candidates are asked about in the order they were sent: a Boolean column, an integer column,
    // a Boolean value, a list of dates, and a dtype the tables cover no class of.
    const dtypes = fits.map((fit) => (fit.kind === 'judged' ? fit.dtype : null));
    expect(dtypes).toEqual(['Boolean', 'Int64', 'Boolean', 'Date', null]);
  });

  it('say whether a candidate may end the expression at its insertion point', () => {
    const [boolean, number] = decodeFits(fitsRoot).fits;
    expect(boolean).toMatchObject({
      kind: 'judged',
      verdict: { kind: 'allowed', ending: { kind: 'allowed' } },
    });
    expect(number).toMatchObject({
      kind: 'judged',
      verdict: {
        kind: 'allowed',
        ending: {
          kind: 'refused',
          refusal: { source: { by: 'rule', rule: 'filter-predicate-is-boolean' } },
        },
      },
    });
  });

  it('say that a candidate the tables cover no class of is not judged', () => {
    expect(decodeFits(fitsRoot).fits[4]).toEqual({
      kind: 'unjudged',
      reason: 'the tables cover no class of the dtype Object',
    });
  });

  it('refuse a candidate that does not fit the argument, with the engine reason', () => {
    const kinds = decodeFits(fitsArgument).fits.map((fit) =>
      fit.kind === 'judged' ? fit.verdict.kind : fit.kind,
    );
    // `dt.offset_by` takes a duration as a string: a string column and a connected string fit; an
    // integer column does not.
    expect(kinds).toEqual(['allowed', 'refused', 'allowed']);
  });

  it('are refused with the path of what is wrong', () => {
    expect(refusal(decodeFits, replaced(fitsRoot, ['fits', 0, 'kind'], 'maybe')).message).toBe(
      '$.fits[0].kind: must be one of "judged", "unjudged", not "maybe"',
    );
    expect(refusal(decodeFits, without(fitsRoot, ['fits', 4], 'reason')).message).toBe(
      '$.fits[4]: is missing the key "reason"',
    );
  });
});

describe('the parsings of an entered string', () => {
  it('give each literal the string parses as, with the dtype the engine gave it', () => {
    // `1.5` typed into the argument of `dt.offset_by`: a float, and the string.
    const [number, stringReading] = decodeReadings(literalExpression).readings;
    expect(number).toMatchObject({
      kind: 'read',
      literal: { kind: 'float', value: 1.5, shown: '1.5' },
      dtype: 'Float64',
    });
    expect(stringReading).toMatchObject({
      kind: 'read',
      literal: { kind: 'string', value: '1.5', shown: '1.5' },
      dtype: 'String',
    });
  });

  it('say what the tables allow of each reading in the literal target that was asked about', () => {
    // `dt.offset_by` takes a duration as a string: the float is refused when Polars runs rows.
    const [number, stringReading] = decodeReadings(literalExpression).readings;
    expect(number).toMatchObject({
      fit: {
        kind: 'judged',
        dtype: 'Float64',
        verdict: { kind: 'refused', refusal: { source: { by: 'polars', stage: 'execution' } } },
      },
    });
    expect(stringReading).toMatchObject({
      fit: { kind: 'judged', dtype: 'String', verdict: { kind: 'allowed' } },
    });
  });

  it('say nothing of the literal target where none was asked about', () => {
    expect(decodeReadings(literalInteger).readings).toEqual([
      {
        kind: 'read',
        literal: { kind: 'integer', value: 12, shown: '12' },
        dtype: 'Int32',
        fit: null,
      },
    ]);
  });

  it('give a date as the day Polars parsed, which has the dtype Date', () => {
    // `10-03-2026` is a day, month and year; the day is carried as its ISO string.
    expect(decodeReadings(literalDate).readings).toEqual([
      {
        kind: 'read',
        literal: { kind: 'string', value: '2026-03-10', shown: '2026-03-10' },
        dtype: 'Date',
        fit: null,
      },
    ]);
  });

  it('give a Boolean as the word the engine writes it with and the dtype Boolean', () => {
    const [booleanReading, stringReading] = decodeReadings(literalBoolean).readings;
    expect(booleanReading).toEqual({
      kind: 'read',
      literal: { kind: 'boolean', value: true, shown: 'True' },
      dtype: 'Boolean',
      fit: null,
    });
    expect(stringReading).toMatchObject({
      kind: 'read',
      literal: { kind: 'string', value: 'True' },
    });
  });

  it('give a list with its items, the dtype Python gives them and what the tables say of it where it is looked up', () => {
    const [list, stringReading] = decodeReadings(literalList).readings;
    expect(list).toMatchObject({
      kind: 'read',
      literal: {
        kind: 'list',
        items: [
          { kind: 'integer', value: 1, shown: '1' },
          { kind: 'integer', value: 2, shown: '2' },
        ],
        shown: '[1, 2]',
      },
      dtype: 'List(Int64)',
      fit: { kind: 'judged', dtype: 'List(Int64)', verdict: { kind: 'allowed' } },
    });
    // `is_in` looks a list up, and the string of one is refused.
    expect(stringReading).toMatchObject({
      kind: 'read',
      fit: { kind: 'judged', verdict: { kind: 'refused' } },
    });
  });

  it('give the words Python says of a list it cannot parse as one dtype, before the string', () => {
    const [refused, stringReading] = decodeReadings(literalListUnread).readings;
    expect(refused?.kind).toBe('unread');
    expect(refused?.kind === 'unread' ? refused.reason : '').toContain(
      'unexpected value while building Series',
    );
    expect(stringReading).toMatchObject({
      kind: 'read',
      literal: { kind: 'string', value: '[1, "a"]' },
    });
  });

  it('give the reason a string is not what it was entered for', () => {
    const [reading] = decodeReadings(literalUnread).readings;
    expect(reading?.kind).toBe('unread');
    expect(reading?.kind === 'unread' ? reading.reason : '').toContain('unit');
  });

  it('are refused with the path of what is wrong', () => {
    expect(
      refusal(decodeReadings, replaced(literalExpression, ['readings', 0, 'kind'], 'maybe'))
        .message,
    ).toBe('$.readings[0].kind: must be one of "read", "unread", not "maybe"');
    expect(refusal(decodeReadings, without(literalInteger, ['readings', 0], 'dtype')).message).toBe(
      '$.readings[0]: is missing the key "dtype"',
    );
    expect(
      refusal(decodeReadings, replaced(literalInteger, ['readings', 0, 'literal', 'value'], 1.5))
        .message,
    ).toBe('$.readings[0].literal.value: must be an integer, not 1.5');
    expect(
      refusal(
        decodeReadings,
        replaced(literalList, ['readings', 0, 'literal', 'items', 1, 'value'], 'x'),
      ).message,
    ).toBe('$.readings[0].literal.items[1].value: must be an integer, not a string');
    expect(refusal(decodeReadings, withProperty(literalUnread, [], 'extra', 1)).message).toBe(
      '$: has the key "extra", which the contract lacks',
    );
  });
});

describe('the options of an entry', () => {
  it('give each Boolean option and choice with its default and the words it may be set to', () => {
    const decoded = decodeOptions(options).options;
    const named = (name: string) => decoded.find((option) => option.parameter === name);
    expect(named('how')?.default).toBe('inner');
    expect(named('validate')?.words.map((word) => word.word)).toEqual(['m:m', 'm:1', '1:m', '1:1']);
    expect(named('coalesce')).toMatchObject({ default: 'unset' });
    expect(named('coalesce')?.words.map((word) => word.word)).toEqual(['true', 'false']);
  });

  it('name the word an option is first set to when it is added, where Polars allows another than its default', () => {
    const decoded = decodeOptions(options).options;
    const starter = (name: string) => decoded.find((option) => option.parameter === name)?.starter;
    // Beside a cross join every validation but the default is refused, so there is none; `how`
    // is judged against the others, and `left` is the first word after its default `inner`.
    expect(starter('validate')).toBeNull();
    expect(starter('how')).toBe('left');
  });

  it('say why an option cannot be added, with the refusal that stops it, where it has no starter', () => {
    const decoded = decodeOptions(options).options;
    const named = (name: string) => decoded.find((option) => option.parameter === name);
    expect(named('validate')?.stuck?.source).toEqual({ by: 'polars', stage: 'schemaResolution' });
    expect(named('how')?.stuck).toBeNull();
  });

  it('give the reason Polars refuses a word beside the options already chosen', () => {
    // A cross join takes no join keys, so every validation is refused with Polars' reason.
    const validate = decodeOptions(options).options.find(
      (option) => option.parameter === 'validate',
    );
    for (const word of validate?.words ?? []) {
      expect(word.refusal?.source).toEqual({ by: 'polars', stage: 'schemaResolution' });
    }
    const how = decodeOptions(options).options.find((option) => option.parameter === 'how');
    expect(how?.words.every((word) => word.refusal === null)).toBe(true);
  });

  it('are refused with the path of what is wrong', () => {
    expect(refusal(decodeOptions, replaced(options, ['options', 0, 'words'], 'none')).message).toBe(
      '$.options[0].words: must be an array, not a string',
    );
    expect(refusal(decodeOptions, withProperty(options, ['options', 0], 'extra', 1)).message).toBe(
      '$.options[0]: has the key "extra", which the contract lacks',
    );
  });
});

describe('which steps can be added', () => {
  const entries = decodeStepEntries(stepEntries).entries;

  it('has one for each step of the list that can be, ordered by identifier', () => {
    expect(entries.map((entry) => entry.entry)).toEqual([
      'LazyFrame.bottom_k',
      'LazyFrame.cast',
      'LazyFrame.clear',
      'LazyFrame.count',
      'LazyFrame.drop',
      'LazyFrame.drop_nans',
      'LazyFrame.drop_nulls',
      'LazyFrame.explode',
      'LazyFrame.fill_nan',
      'LazyFrame.fill_null',
      'LazyFrame.filter',
      'LazyFrame.first',
      'LazyFrame.gather',
      'LazyFrame.gather_every',
      'LazyFrame.group_by',
      'LazyFrame.group_by_dynamic',
      'LazyFrame.head',
      'LazyFrame.interpolate',
      'LazyFrame.join',
      'LazyFrame.join_asof',
      'LazyFrame.join_where',
      'LazyFrame.last',
      'LazyFrame.limit',
      'LazyFrame.match_to_schema',
      'LazyFrame.max',
      'LazyFrame.mean',
      'LazyFrame.median',
      'LazyFrame.merge_sorted',
      'LazyFrame.min',
      'LazyFrame.null_count',
      'LazyFrame.pivot',
      'LazyFrame.quantile',
      'LazyFrame.remove',
      'LazyFrame.rename',
      'LazyFrame.reverse',
      'LazyFrame.rolling',
      'LazyFrame.select',
      'LazyFrame.select_seq',
      'LazyFrame.set_sorted',
      'LazyFrame.shift',
      'LazyFrame.slice',
      'LazyFrame.sort',
      'LazyFrame.std',
      'LazyFrame.sum',
      'LazyFrame.tail',
      'LazyFrame.top_k',
      'LazyFrame.unique',
      'LazyFrame.unnest',
      'LazyFrame.unpivot',
      'LazyFrame.update',
      'LazyFrame.var',
      'LazyFrame.with_columns',
      'LazyFrame.with_columns_seq',
      'LazyFrame.with_row_index',
      'polars.concat',
      'polars.union',
    ]);
  });

  it('is refused with the path of what is wrong', () => {
    expect(refusal(decodeStepEntries, replaced(stepEntries, ['entries'], {})).message).toBe(
      '$.entries: must be an array, not an object',
    );
    expect(
      refusal(decodeStepEntries, replaced(stepEntries, ['entries', 0, 'entry'], 1)).message,
    ).toBe('$.entries[0].entry: must be a string, not a number');
    expect(
      refusal(decodeStepEntries, withProperty(stepEntries, ['entries', 0], 'extra', 1)).message,
    ).toBe('$.entries[0]: has the key "extra", which the contract lacks');
    expect(
      refusal(decodeStepEntries, withProperty(stepEntries, ['entries', 0], 'arguments', []))
        .message,
    ).toBe('$.entries[0]: has the key "arguments", which the contract lacks');
  });
});
