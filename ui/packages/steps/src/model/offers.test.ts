import { describe, expect, it } from 'vitest';

import type {
  CandidateRequest,
  FitsView,
  InsertionPointView,
  OptionsView,
  RefusalView,
} from '@dageist/host';
import {
  decodeCatalogue,
  decodeFits,
  decodeOffers,
  decodeOptions,
  decodeReadings,
  decodeWraps,
} from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import fitsArgumentFixture from '../../../host/fixtures/fits-argument.json';
import fitsRootFixture from '../../../host/fixtures/fits-root.json';
import offersConditionFixture from '../../../host/fixtures/offers-condition.json';
import offersRootFixture from '../../../host/fixtures/offers-root.json';
import offersValueFixture from '../../../host/fixtures/offers-value.json';
import optionsFixture from '../../../host/fixtures/options.json';
import literalDateFixture from '../../../host/fixtures/literal-date.json';
import literalExpressionFixture from '../../../host/fixtures/literal-expression.json';
import literalRootAndArgumentFixture from '../../../host/fixtures/literal-root-and-argument.json';
import literalUnreadFixture from '../../../host/fixtures/literal-unread.json';
import literalIntegerFixture from '../../../host/fixtures/literal-integer.json';
import wrapsRootFixture from '../../../host/fixtures/wraps-root.json';
import wrapsValueFixture from '../../../host/fixtures/wraps-value.json';
import { replaced } from '../../../host/test-support/tamper';
import { indexCatalogue } from './catalogue';
import {
  candidateKey,
  chosenOptions,
  prepareFits,
  prepareOffers,
  prepareOptions,
  prepareReadings,
  rootOffers,
  wrapOffers,
} from './offers';
import {
  NO_CONTEXT_POSITIONS,
  insertionPointRequest,
  positionsOf,
  rootRequest,
  within,
} from './insertionPoint';

// The catalogue and the answers the host writes from the engine, as the editor gets them.
const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));
const afterDatetime = decodeOffers(offersValueFixture);
const atRoot = decodeOffers(offersRootFixture);
const afterThen = decodeOffers(offersConditionFixture);
const wrapsAfterIntegers = decodeWraps(wrapsValueFixture);
const wrapsAtRoot = decodeWraps(wrapsRootFixture);

describe('the methods the engine offers after a timestamp', () => {
  const families = prepareOffers(catalogue, afterDatetime, ['expression']);
  const offerNamed = (name: string) =>
    families.flatMap((family) => family.offers).find((offer) => offer.name === name);

  it('are grouped by family, the shortest group first, and those of a length in the catalogue order', () => {
    // The methods of each family, by its key: `window` two, `cumulative` and `rounding` five,
    // `structs` eight, `maths` nine, `logic` and `names` ten, `search` and `nulls` eleven, `order`,
    // `arithmetic` and `checks` twelve, `trigonometry` fifteen, `strings` and `substrings`
    // seventeen, `conversion` twenty-three, `rolling` and `compare` twenty-six, `temporal`
    // forty-five, `rows` fifty-eight, and `aggregate` sixty-one.
    expect(families.map((family) => [family.key, family.offers.length])).toEqual([
      ['window', 2],
      ['cumulative', 5],
      ['rounding', 5],
      ['structs', 8],
      ['maths', 9],
      ['logic', 10],
      ['names', 10],
      ['search', 11],
      ['nulls', 11],
      ['order', 12],
      ['arithmetic', 12],
      ['checks', 12],
      ['trigonometry', 15],
      ['strings', 17],
      ['substrings', 20],
      ['rolling', 26],
      ['compare', 28],
      ['conversion', 29],
      ['temporal', 45],
      ['rows', 58],
      ['aggregate', 61],
    ]);
    expect(families[0]?.title).toBe('Window');
  });

  it('carry the hint of the catalogue and are offered in the engine’s order', () => {
    expect(
      families.find((family) => family.key === 'rows')?.offers.map((offer) => offer.name),
    ).toEqual([
      'append',
      'arg_true',
      'arg_unique',
      'arr.explode',
      'arr.first',
      'arr.get',
      'arr.head',
      'arr.last',
      'arr.shift',
      'arr.slice',
      'arr.tail',
      'arr.unique',
      'bin.get',
      'bottom_k',
      'bottom_k_by',
      'diff',
      'explode',
      'extend_constant',
      'filter',
      'first',
      'gather',
      'gather_every',
      'get',
      'head',
      'hist',
      'item',
      'last',
      'limit',
      'list.diff',
      'list.explode',
      'list.filter',
      'list.first',
      'list.gather',
      'list.gather_every',
      'list.get',
      'list.head',
      'list.item',
      'list.last',
      'list.sample',
      'list.shift',
      'list.slice',
      'list.tail',
      'list.unique',
      'mode',
      'pct_change',
      'repeat_by',
      'reshape',
      'rle',
      'rle_id',
      'sample',
      'shift',
      'slice',
      'tail',
      'top_k',
      'top_k_by',
      'unique',
      'unique_counts',
      'value_counts',
    ]);
    expect(offerNamed('shift')?.hint).toBe('values shifted by n indices');
  });

  it('are refused with the engine’s reason, which says who refused', () => {
    const refused = offerNamed('cum_sum');
    expect(refused?.stoppedBy).toBe('engine');
    expect(refused?.reason).toContain('`cum_sum` operation not supported for dtype');
    expect(offerNamed('dt.date')).toMatchObject({ reason: null, stoppedBy: null });
  });

  it('hold the nulls, checks and conversions under Polars’ names, with the plain words in the hints', () => {
    expect(offerNamed('fill_null')).toMatchObject({ family: 'nulls', reason: null });
    expect(offerNamed('fill_null')?.hint).toBe('null values filled with value or by strategy');
    expect(offerNamed('null_count')?.hint).toBe('number of null values');
    expect(offerNamed('drop_nulls')).toMatchObject({ family: 'nulls', stoppedBy: null });
    expect(offerNamed('is_unique')).toMatchObject({ family: 'checks', stoppedBy: null });
    // `eq_missing` and `is_between` compare a value with others, so they stand with `eq`.
    expect(offerNamed('eq_missing')).toMatchObject({ family: 'compare', stoppedBy: null });
    expect(offerNamed('is_between')).toMatchObject({ family: 'compare', stoppedBy: null });
    expect(offerNamed('cast')).toMatchObject({ family: 'conversion', stoppedBy: null });
    // A `Datetime` is not numeric, so the engine refuses the tests of NaN and the fill of it.
    for (const name of ['is_nan', 'is_finite', 'fill_nan']) {
      expect(offerNamed(name)).toMatchObject({ stoppedBy: 'engine' });
    }
    expect(offerNamed('is_nan')?.reason).toContain('is_nan');
  });

  it('hold the string methods under Polars’ names, which a timestamp is refused by Polars for', () => {
    // The names are those of Polars' `str` namespace, kept whole, and the hints say them in words.
    expect(offerNamed('str.to_uppercase')).toMatchObject({
      family: 'strings',
      stoppedBy: 'engine',
    });
    expect(offerNamed('str.len_chars')).toMatchObject({
      family: 'substrings',
      stoppedBy: 'engine',
    });
    expect(offerNamed('str.starts_with')).toMatchObject({ family: 'compare', stoppedBy: 'engine' });
    expect(offerNamed('str.len_chars')?.hint).toBe('length of each string in characters');
    expect(offerNamed('str.zfill')?.hint).toBe(
      'each string padded at the start with zeros to length',
    );
    expect(offerNamed('str.to_uppercase')?.reason).toContain('expected `String`');
    // Only `str.join` casts a timestamp, which is allowed.
    expect(offerNamed('str.join')).toMatchObject({ family: 'substrings', reason: null });
    expect(offerNamed('to_uppercase')).toBeUndefined();
  });

  it('hold the maths and rounding under Polars’ names, with the plain words in the hints', () => {
    // The abbreviations keep their names and the hint says them in words.
    expect(offerNamed('cube_root')).toBeUndefined();
    expect(offerNamed('cbrt')?.hint).toBe('cube root');
    expect(offerNamed('erf')?.hint).toBe('error function');
    expect(offerNamed('round_sig_figs')).toMatchObject({ family: 'rounding' });
    expect(offerNamed('sqrt')).toMatchObject({ family: 'maths', stoppedBy: 'engine' });
    expect(offerNamed('arctan')).toMatchObject({ family: 'trigonometry', stoppedBy: 'engine' });
    // A `Datetime` is not numeric and cannot be rounded, and a call whose rows give a dtype other
    // than its schema's is refused with the reason that says so.
    expect(offerNamed('round')?.reason).toContain('rounding');
    expect(offerNamed('sqrt')?.reason).toContain('the schema says');
    // A timestamp can be clipped, which is the one of the batch that takes dates and times.
    expect(offerNamed('clip')).toMatchObject({ family: 'arithmetic', reason: null });
  });

  it('say whether an expression may end at each of them', () => {
    expect(offerNamed('dt.date')?.ends).toEqual({ kind: 'allowed' });
    // A call that is refused has no end to speak of.
    expect(offerNamed('sum')?.ends).toEqual({ kind: 'notKnown' });
  });

  it('give the argument a method is first given, only where the engine says it fits', () => {
    expect(offerNamed('shift')?.argument).toEqual({
      parameter: 'n',
      literal: { kind: 'integer', value: 1, shown: '1' },
    });
    expect(offerNamed('dt.date')?.argument).toBeNull();
    expect(offerNamed('sum')?.argument).toBeNull();
  });
});

describe('the calls the engine offers at the root of an expression', () => {
  it('are the functions and the methods of a condition, each with who refused it', () => {
    const families = prepareOffers(catalogue, atRoot, ['function', 'condition']);
    expect(families.map((family) => [family.key, family.offers.length])).toEqual([
      ['condition', 7],
      ['functions', 51],
    ]);
    const root = families.find((family) => family.key === 'functions')?.offers ?? [];
    // `element` is allowed only in a body, such as a `pivot` aggregate, by a rule the engine holds.
    const element = root.find((offer) => offer.name === 'element');
    expect(element?.stoppedBy).toBe('engine');
    expect(element?.reason).toBe(
      '`pl.element()` is allowed only in a body, such as the `expr` of `list.eval` or the `aggregate_function` of `pivot`. Read a column with `pl.col` elsewhere.',
    );
    expect(root.find((offer) => offer.name === 'col')).toMatchObject({ reason: null });
  });

  it('are every root function of an expression, `when` first and the others by the words the catalogue gives them', () => {
    const rows = rootOffers(catalogue, atRoot);
    const names = rows.map((row) => row.name);
    // `when` is the root of most expressions that are more than a value, and the rest follow in the
    // catalogue's words.
    expect(names[0]).toBe('when');
    const others = names.slice(1);
    const ordered = others.slice();
    ordered.sort();
    expect(others).toEqual(ordered);
    // The 49 root functions besides a column and a literal, and `when`.
    expect(rows).toHaveLength(50);
    for (const name of [
      'all_horizontal',
      'coalesce',
      'concat_str',
      'date',
      'datetime',
      'duration',
      'element',
      'int_range',
      'len',
      'struct',
      'zeros',
    ]) {
      expect(names, name).toContain(name);
    }
    // A column and a literal have lists of their own, and the methods of a condition follow `when`.
    for (const name of ['col', 'lit', 'then', 'otherwise']) {
      expect(names, name).not.toContain(name);
    }
  });

  it('carry the engine’s reason for a function it refuses, and none for one it allows', () => {
    const rows = rootOffers(catalogue, atRoot);
    const named = (name: string) => rows.find((row) => row.name === name);
    expect(named('element')).toMatchObject({
      stoppedBy: 'engine',
      reason:
        '`pl.element()` is allowed only in a body, such as the `expr` of `list.eval` or the `aggregate_function` of `pivot`. Read a column with `pl.col` elsewhere.',
    });
    expect(named('coalesce')).toMatchObject({ stoppedBy: null, reason: null });
    expect(named('when')).toMatchObject({ stoppedBy: null, reason: null });
    // No function is stopped by the editor: it draws every one the engine allows.
    expect(rows.filter((row) => row.stoppedBy === 'editor')).toEqual([]);
  });

  it('can be a further case of a condition, which the editor draws with its own word and not as a method', () => {
    const rows = prepareOffers(catalogue, afterThen, ['condition']).flatMap(
      (family) => family.offers,
    );
    const byName = (id: string) => rows.find((offer) => offer.id === id);
    // After `then`, `otherwise` ends the condition and a further `when` goes on, and the editor
    // draws both, so neither is stopped by it.
    expect(byName('Then.otherwise')).toMatchObject({ reason: null, stoppedBy: null });
    expect(byName('Then.when')).toMatchObject({ reason: null, stoppedBy: null });
    expect(byName('When.then')?.stoppedBy).toBe('engine');
  });
});

describe('the functions the engine says may hold an expression of integers', () => {
  const rows = wrapOffers(catalogue, wrapsAfterIntegers);
  const named = (name: string) => rows.find((row) => row.name === name);

  it('are the root functions of an expression, ordered as the list of root functions orders them', () => {
    const names = rows.map((row) => row.name);
    // A column and a literal are picked by name or by typing, never given an expression, and have
    // lists of their own.
    for (const name of ['col', 'lit', 'then', 'otherwise']) {
      expect(names, name).not.toContain(name);
    }
    expect(names[0]).toBe('when');
    const others = names.slice(1);
    const ordered = others.slice();
    ordered.sort();
    expect(others).toEqual(ordered);
    // The same functions the list of root functions offers, so that every one the engine may refuse
    // stays listed.
    expect(names).toEqual(rootOffers(catalogue, atRoot).map((row) => row.name));
  });

  it('carry no reason for a function that may hold the expression', () => {
    for (const name of ['coalesce', 'concat_str', 'date', 'datetime', 'from_epoch']) {
      expect(named(name), name).toMatchObject({ stoppedBy: null, reason: null });
    }
  });

  it('carry the engine’s reason for a function that may not, with who stopped it', () => {
    // A column, a count of rows and the like take no expression, as the engine says.
    expect(named('element')).toMatchObject({
      stoppedBy: 'engine',
      reason: '`polars.element` takes no expression to pass the expression to',
    });
    // Polars takes the first two values of a range as `Date` or `Datetime` values.
    expect(named('date_range')).toMatchObject({
      stoppedBy: 'engine',
      reason: "'start' must be Date or Datetime, got Int64",
    });
    // An integer is no test of a condition, by the rule the engine names.
    expect(named('when')).toMatchObject({
      stoppedBy: 'engine',
      reason:
        'The predicate of `when` must be `Boolean`. Cast it to `Boolean`, or compare it with a value.',
    });
  });

  it('are all refused for the reason the engine gives where there is no value yet', () => {
    const none = wrapOffers(catalogue, wrapsAtRoot);
    expect(none.length).toBe(rows.length);
    for (const row of none) {
      expect(row, row.name).toMatchObject({
        stoppedBy: 'engine',
        reason: 'no expression to pass to a function: write an expression first',
      });
    }
  });
});

const columnCandidate = (dtype: string): CandidateRequest => ({ kind: 'column', dtype });
const input = (dtype: string, list = false): CandidateRequest => ({ kind: 'input', dtype, list });

describe('the candidates that fit a slot', () => {
  it('are each given the dtype the engine gave them, and whether an expression may end at them', () => {
    // The candidates are the ones the host's snapshot of the fits of a predicate was asked about.
    const boolean = columnCandidate('Boolean');
    const integer = columnCandidate('Int64');
    const candidates: CandidateRequest[] = [
      boolean,
      integer,
      input('Boolean'),
      input('Date', true),
      columnCandidate('Categorical'),
    ];
    const fits = prepareFits(candidates, decodeFits(fitsRootFixture), true);
    const fit = (candidate: CandidateRequest) => fits.get(candidateKey(candidate));

    // A predicate is a Boolean: every candidate may stand to be continued, and an integer may not
    // end it.
    expect(fit(boolean)).toEqual({ dtype: 'Boolean', reason: null, ends: { kind: 'allowed' } });
    expect(fit(integer)).toMatchObject({ dtype: 'Int64', reason: null, ends: { kind: 'refused' } });
    // What the tables cover no class of is not refused: it is left to the run.
    expect(fit(columnCandidate('Categorical'))).toEqual({ dtype: null, reason: null, ends: null });
  });

  it('are refused with the engine’s reason as the argument of a method, with no end to speak of', () => {
    const stringColumn = columnCandidate('String');
    const candidates: CandidateRequest[] = [
      stringColumn,
      columnCandidate('Int64'),
      input('String'),
    ];
    const fits = prepareFits(candidates, decodeFits(fitsArgumentFixture), false);
    const reasons = candidates.map((candidate) => fits.get(candidateKey(candidate))?.reason);

    // `offset_by` takes a string: a column of integers is no duration.
    expect(reasons.map((reason) => reason === null)).toEqual([true, false, true]);
    expect(reasons[1]).toContain('expected `String`');
    expect(fits.get(candidateKey(stringColumn))?.ends).toBeNull();
  });

  it('are left out where the engine answered for fewer candidates than were asked', () => {
    const none: FitsView = { fits: [] };
    expect(prepareFits([columnCandidate('Int64')], none, true).size).toBe(0);
  });
});

describe('the options of an entry', () => {
  const options = prepareOptions(decodeOptions(optionsFixture));

  it('are first set to the first word that is not the default and that Polars allows', () => {
    // A choice whose default is `inner`: the next word is `left`.
    expect(options.get('how')).toMatchObject({ default: 'inner', starter: 'left', stuck: null });
    // Beside a cross join every Boolean option is refused: Polars takes no keys, and no option of
    // them.
    expect(options.get('coalesce')).toMatchObject({ default: 'unset', starter: null });
    expect(options.get('coalesce')?.stuck).toContain('cross join');
  });

  it('are first set to the word the engine says, not one the editor picks from the words', () => {
    // An option the engine says is first set to `right`, though `left` is the first other word and
    // Polars allows it: the editor does not choose between the words itself.
    const stuckBecause: RefusalView = {
      source: { by: 'structure' },
      reason: 'the engine says why\nand more',
      statement: null,
      detail: null,
      polars: null,
    };
    const view: OptionsView = {
      options: [
        {
          parameter: 'how',
          default: 'inner',
          starter: 'right',
          stuck: null,
          words: ['inner', 'left', 'right'].map((word) => ({ word, refusal: null })),
        },
        {
          parameter: 'validate',
          default: 'm:m',
          starter: null,
          stuck: stuckBecause,
          words: ['m:m', 'm:1'].map((word) => ({ word, refusal: null })),
        },
      ],
    };

    const prepared = prepareOptions(view);

    expect(prepared.get('how')).toMatchObject({ starter: 'right', stuck: null });
    // Where the engine says there is none, there is none, and the reason is the engine's, in its
    // first line, though the first other word is not refused.
    expect(prepared.get('validate')?.starter).toBeNull();
    expect(prepared.get('validate')?.stuck).toBe('the engine says why');
  });

  it('cannot be added where Polars refuses every word but the default, and say why', () => {
    // A cross join takes no keys: every validation is refused, the default `m:m` as well.
    const validate = options.get('validate');
    expect(validate?.starter).toBeNull();
    expect(validate?.stuck).toContain('cross');
    expect(validate?.words.map((word) => word.word)).toEqual(['m:m', 'm:1', '1:m', '1:1']);
  });

  it('are the Boolean and choice options a step sets, as the words of the engine’s option table', () => {
    const join = catalogue.entries.get('LazyFrame.join');
    if (join === undefined) throw new Error('no join');
    expect(
      chosenOptions(join, [
        { parameter: 'coalesce', value: { kind: 'boolean', value: true } },
        { parameter: 'how', value: { kind: 'choice', word: 'cross' } },
        { parameter: 'suffix', value: { kind: 'string', value: '_r' } },
        { parameter: 'left_on', value: { kind: 'list', items: [] } },
      ]),
    ).toEqual([
      { parameter: 'how', word: 'cross' },
      { parameter: 'coalesce', word: 'true' },
    ]);
  });
});

describe('where a slot stands', () => {
  const insertionPoint: InsertionPointView = {
    context: { outer: 'select', nested: 'condition.value' },
    after: { kind: 'value', dtype: 'Int64', resultLength: 'scalar' },
    scalarAtSchemaResolution: true,
  };

  it('is the context positions that hold the expression, which the engine reads as a context', () => {
    expect(positionsOf(insertionPoint.context)).toEqual([
      { kind: 'outer', name: 'select' },
      { kind: 'nested', name: 'condition.value' },
    ]);
    expect(positionsOf({ outer: 'sort', nested: null })).toEqual([{ kind: 'outer', name: 'sort' }]);
    expect(insertionPointRequest(insertionPoint)).toEqual({
      contextPositions: [
        { kind: 'outer', name: 'select' },
        { kind: 'nested', name: 'condition.value' },
      ],
      after: { kind: 'value', dtype: 'Int64', resultLength: 'scalar' },
      scalarAtSchemaResolution: true,
    });
  });

  it('goes one context position deeper by a parameter inside the expression', () => {
    const outer = [{ kind: 'outer', name: 'filter' }] as const;
    expect(within(outer, { kind: 'nested', name: 'over.partition_by' })).toEqual([
      { kind: 'outer', name: 'filter' },
      { kind: 'nested', name: 'over.partition_by' },
    ]);
    // A parameter that no named position holds leaves it where it is.
    expect(within(outer, null)).toBe(outer);
    expect(within(NO_CONTEXT_POSITIONS, null)).toEqual([]);
  });

  it('asks for the root of an expression as a call that follows no value', () => {
    expect(rootRequest([{ kind: 'outer', name: 'sort' }])).toEqual({
      contextPositions: [{ kind: 'outer', name: 'sort' }],
      after: { kind: 'root' },
      scalarAtSchemaResolution: false,
    });
  });
});

describe('how the engine parsed entered input', () => {
  // `1.5` typed into the argument of `dt.offset_by`, where the engine allows a string and not a
  // float.
  const asArgument = decodeReadings(literalExpressionFixture);

  it('gives each reading the literal and the dtype the engine gave it', () => {
    const [numeric, stringReading] = prepareReadings(asArgument, false);
    expect(numeric).toMatchObject({
      kind: 'read',
      literal: { kind: 'float', value: 1.5, shown: '1.5' },
    });
    expect(numeric).toMatchObject({ dtype: 'Float64' });
    expect(stringReading).toEqual({
      kind: 'read',
      literal: { kind: 'string', value: '1.5', shown: '1.5' },
      dtype: 'String',
      reason: null,
      ends: null,
    });
  });

  it('refuses a reading the tables refuse, with the engine’s reason', () => {
    const [numeric] = prepareReadings(asArgument, false);
    expect(numeric?.kind === 'read' ? numeric.reason : null).toContain('expected `String`');
  });

  it('says whether an expression may end at a reading only where the reading is its root', () => {
    const [, stringReading] = prepareReadings(asArgument, true);
    expect(stringReading).toMatchObject({ kind: 'read', ends: { kind: 'allowed' } });
  });

  it('says whether the expression with a reading as its root may end, not whether the call that takes it may', () => {
    // `1.5` typed as the root of a filter's predicate and as the argument of `shift`: the call may
    // end an expression and gives one value per row, and the float and the string may not end a
    // predicate.
    const readings = prepareReadings(decodeReadings(literalRootAndArgumentFixture), true);
    expect(readings).toHaveLength(2);
    for (const reading of readings) {
      expect(reading).toMatchObject({
        kind: 'read',
        reason: null,
        ends: {
          kind: 'refused',
          reason:
            'A `filter` or `join_where` predicate must be `Boolean`. Cast it to `Boolean`, or compare it with a value.',
        },
      });
    }
  });

  it('judges nothing of a reading where no slot was asked about', () => {
    expect(prepareReadings(decodeReadings(literalIntegerFixture), true)).toEqual([
      {
        kind: 'read',
        literal: { kind: 'integer', value: 12, shown: '12' },
        dtype: 'Int32',
        reason: null,
        ends: null,
      },
    ]);
  });

  it('gives a date as the day the engine read, with the dtype it gave', () => {
    expect(prepareReadings(decodeReadings(literalDateFixture), false)).toEqual([
      {
        kind: 'read',
        literal: { kind: 'string', value: '2026-03-10', shown: '2026-03-10' },
        dtype: 'Date',
        reason: null,
        ends: null,
      },
    ]);
  });

  it('gives the first line of why entered input is not what it was entered for', () => {
    const [unread] = prepareReadings(decodeReadings(literalUnreadFixture), false);
    expect(unread).toEqual({
      kind: 'unread',
      reason:
        "unit: 'x' not supported; available units are: 'y', 'mo', 'q', 'w', 'd', 'h', 'm', 's', 'ms', 'us', 'ns'",
    });
    const longer = decodeReadings(
      replaced(
        literalUnreadFixture,
        ['readings', 0, 'reason'],
        'not a date\nPolars says more here',
      ),
    );
    expect(prepareReadings(longer, false)).toEqual([{ kind: 'unread', reason: 'not a date' }]);
  });

  it('has nothing to say of entered input the engine gives no reading', () => {
    expect(prepareReadings({ readings: [] }, false)).toEqual([]);
  });
});
