import { describe, expect, it } from 'vitest';

import { DecodeError } from '@dageist/host';

import censusFixture from '../../../host/fixtures/census.json';
import { decodeCensus } from '../../../host/test-support/census';
import type { Census } from '../../../host/test-support/census';
import { compareCensus, planFor } from '../../test-support/census-plans';
import { sorted } from '../../test-support/sorted';
import { GAPS } from './limits';

// Every variant the step editor has to handle, as the host writes them from the Rust types, held
// against what the editor can draw. A variant the engine or the host gains reaches the census, and
// from it this test, so it fails until the editor draws the variant or declares it a gap with its
// reason. The expectations are written from what the editor does and what each list means, not from
// what the run prints.
const census = decodeCensus(censusFixture);
const planned = planFor(census);

/** The names of the lists of a census. */
type ListName = {
  [Name in keyof Census]: Census[Name] extends readonly unknown[] ? Name : never;
}[keyof Census];

/** The census with `extra` added to its list `name`. */
function plus<Name extends ListName>(
  name: Name,
  extra: Census[Name] extends ReadonlyArray<infer Item> ? Item : never,
): Census {
  const held: readonly unknown[] = census[name];
  return Object.assign({}, census, { [name]: [...held, extra] });
}

describe('the census the host wrote', () => {
  it('lists the kinds of what an expression begins with, of parameter and of option, the classes of dtype, the causes and rules of a refusal, the states of a step and the kinds of input and of value', () => {
    // Each kind of what an expression begins with: a column, a connected value and list, a hole,
    // five kinds of literal.
    const roots = new Set(census.roots.map((root) => root.kind));
    expect(roots).toEqual(
      new Set(['column', 'connectedValue', 'connectedList', 'hole', 'literal', 'function']),
    );
    expect(census.literalValues.map((value) => value.literal)).toEqual([
      'integer',
      'float',
      'string',
      'boolean',
      'list',
    ]);
    // The twelve kinds of parameter the contract names, of which two are set as options.
    expect(census.parameterKinds).toHaveLength(13);
    expect(census.optionKinds).toEqual(['boolean', 'choice']);
    // The classes of dtype the tables hold lines for and the lists and arrays of the others, in three shapes.
    expect(census.dtypeClasses).toHaveLength(67);
    expect(census.resultLengths).toEqual(['scalar', 'frameLength', 'counted']);
    expect(census.causes).toHaveLength(5);
    expect(census.outcomes).toEqual(['valid', 'refused', 'incomplete', 'notRun']);
    expect(census.rowsStates).toEqual(['notCounted', 'notReached', 'counted', 'failed']);
    expect(census.inputKinds).toEqual(['table', 'value', 'list']);
    expect(census.cells).toEqual(['string', 'null']);
  });

  it('holds a state of a step after one that was refused and after one that failed on the rows', () => {
    const after = new Set(census.states.map((state) => state.after));
    expect(after).toEqual(new Set(['clear', 'refused', 'incomplete', 'failed', 'notRun']));
    expect(
      census.states.some(
        (state) =>
          state.outcome === 'valid' && state.rows === 'notReached' && state.after === 'failed',
      ),
    ).toBe(true);
    // A step Polars accepts is not left uncounted after a failure: it is not reached.
    expect(
      census.states.some(
        (state) =>
          state.outcome === 'valid' && state.rows === 'notCounted' && state.after === 'failed',
      ),
    ).toBe(false);
  });

  it('has a plan in the editor for every variant it lists', () => {
    expect(planned.unplanned).toEqual([]);
  });

  it('shows the gaps that are declared, and no gap that is not declared', () => {
    expect(compareCensus(planned, GAPS)).toEqual({ undeclared: [], stale: [] });
  });

  it('shows the one gap that is left: the dtypes of an expression that gives several columns', () => {
    // The document holds an integer, a float, a string, a Boolean or a list as the value of `lit`;
    // the host parses typed input as each of them, and the literal control shows each. A `Date`, a
    // `Time`, a `Datetime` or a `Duration` is not held by a document.
    expect(sorted([...planned.gaps.keys()])).toEqual(['shown resolution several']);
    expect(census.literalValues.filter((value) => !value.readable)).toEqual([]);
  });

  it('lists the families the view decodes and decides on', () => {
    expect(census.changes).toEqual(['added', 'replaced']);
    expect(census.resolutions).toEqual(['dtype', 'several', 'unfinished', 'noContext', 'refused']);
    expect(census.editAnswers).toEqual(['edited', 'refused']);
    expect(census.problemKinds).toHaveLength(16);
    expect(census.valueKinds).toHaveLength(16);
    expect(census.settingKinds).toHaveLength(11);
    expect(census.defaultKinds).toHaveLength(8);
  });

  it('parses the entered input of a date and of a duration where a literal target takes one, and no other temporal value', () => {
    // A date is parsed as the string of the day with the class Date, in a literal target that takes a date; a
    // duration has no class. Neither begins an expression: the literal an expression begins with is
    // an integer, a float, a string, a Boolean or a list.
    const targets = census.literalReadings.map((reading) => reading.target.kind);
    expect(targets).toContain('duration');
    expect(census.literalReadings).toContainEqual({
      target: { kind: 'value', type: 'date' },
      literal: 'string',
      dtype: 'Date',
    });
    expect(census.roots.filter((root) => root.kind === 'literal')).toHaveLength(5);
  });
});

describe('a variant the census gains that the editor lacks', () => {
  it('is refused by the host’s decoder where it is a kind of what an expression begins with that the contract does not name', () => {
    const odd = { ...census, roots: [...census.roots, { kind: 'dateTime' }] };

    expect(() => decodeCensus(odd)).toThrow(DecodeError);
  });

  it('fails the check where it is a rule the decoders refuse, and where it is a rule with no words', () => {
    expect(
      planFor(plus('rules', { name: 'a-new-rule', statement: 'says something' })).unplanned,
    ).toEqual([expect.stringContaining('refusal by rule a-new-rule')]);
    expect(
      planFor(plus('rules', { name: 'pattern-is-valid', statement: ' ' })).unplanned,
    ).toContain('rule pattern-is-valid: says nothing');
  });

  it('fails the check where it is a reason the walk cannot tell that says nothing', () => {
    expect(planFor(plus('notKnown', { name: 'a-new-reason', because: ' ' })).unplanned).toEqual([
      'not known a-new-reason: says nothing',
    ]);
  });

  it('fails the check where it is a class of dtype, a result length or a state of a condition the grid does not hold', () => {
    expect(planFor(plus('dtypeClasses', 'Decimal(38, 9)')).unplanned).toEqual([
      'dtype class Decimal(38, 9): not in the grid',
    ]);
    expect(planFor(plus('resultLengths', 'few')).unplanned).toEqual([
      'value shape few: not in the grid',
    ]);
    expect(planFor(plus('conditionStates', 'otherwise')).unplanned).toEqual([
      'state of a condition otherwise: not in the grid',
    ]);
  });

  it('fails the check where it is a function an expression begins with and the grid test runs none of that name', () => {
    expect(
      planFor(plus('roots', { kind: 'function', entry: 'polars.a_new_start' })).unplanned,
    ).toEqual(['root function polars.a_new_start']);
  });

  it('fails the check where it is a literal of a kind the grid test begins no expression with, such as a date', () => {
    const withDate: Census = {
      ...plus('literalValues', { literal: 'date', dtype: 'Date', readable: false }),
      roots: [...census.roots, { kind: 'literal', literal: 'date' }],
    };
    const run = planFor(withDate);

    expect(run.unplanned).toEqual([
      'literal value date',
      'literal value date: no argument',
      'root literal date',
    ]);
    // It is a gap too, since the host parses no entered input as one, and the check fails until it is
    // declared.
    expect(compareCensus(run, GAPS)).toEqual({ undeclared: ['literal date'], stale: [] });
  });

  it('fails the check where it is a kind of parameter, an option or a shape the controls do not draw', () => {
    expect(planFor(plus('parameterKinds', 'matrix')).unplanned).toEqual(['parameter kind matrix']);
    expect(planFor(plus('optionKinds', 'matrix')).unplanned).toEqual([
      'option kind matrix: not a kind of parameter',
    ]);
    expect(planFor(plus('parameterShapes', 'several')).unplanned).toEqual([
      'parameter shape several',
    ]);
  });

  it('fails the check where it is an outcome, a rows state or a state of a step the editor has no words for', () => {
    expect(
      planFor(
        plus('states', { outcome: 'paused', cause: null, rows: 'notCounted', after: 'clear' }),
      ).unplanned,
    ).toEqual([expect.stringContaining('state paused')]);
    expect(
      planFor(plus('states', { outcome: 'valid', cause: null, rows: 'partly', after: 'clear' }))
        .unplanned,
    ).toEqual([expect.stringContaining('state valid')]);
  });

  it('fails the check where it is a kind of input, an origin or a cell the editor does not show', () => {
    expect(planFor(plus('inputKinds', 'stream')).unplanned).toHaveLength(census.origins.length);
    expect(planFor(plus('origins', 'sensor')).unplanned).toHaveLength(census.inputKinds.length);
    expect(planFor(plus('origins', 'sensor')).unplanned).toEqual(
      sorted(census.inputKinds.map((kind) => `input ${kind} from sensor`)),
    );
    expect(planFor(plus('cells', 'error')).unplanned).toEqual(['cell error']);
  });
});

describe('a family of variants the census gains that the editor lacks', () => {
  it('fails the check where it is a cause, a stage, a source or a rows state the decoders refuse', () => {
    expect(planFor(plus('causes', 'timedOut')).unplanned).toEqual(['cause timedOut']);
    expect(planFor(plus('stages', 'planning')).unplanned).toEqual([
      'refusal by polars at planning: $.steps[0].outcome.cause.refusal.source.stage: must be one of "schemaResolution", "execution", "emptyExecution", not "planning"',
    ]);
    expect(planFor(plus('refusalSources', 'network')).unplanned).toEqual([
      'refusal source network',
    ]);
    expect(planFor(plus('rowsStates', 'partly')).unplanned).toEqual(['rows state partly']);
    expect(planFor(plus('outcomes', 'paused')).unplanned).toEqual(['outcome paused']);
  });

  it('fails the check where it is a change, a resolution, a default or a setting the decoders refuse', () => {
    expect(planFor(plus('changes', 'dropped')).unplanned).toEqual([
      expect.stringContaining('change dropped'),
    ]);
    expect(planFor(plus('resolutions', 'guessed')).unplanned).toEqual(['resolution guessed']);
    expect(planFor(plus('defaultKinds', 'computed')).unplanned).toEqual(['default computed']);
    expect(planFor(plus('settingKinds', 'range')).unplanned).toEqual(['setting range']);
  });

  it('fails the check where it is a kind of edit answer, of refusal, of thing or of value the decoders refuse', () => {
    expect(planFor(plus('editAnswers', 'deferred')).unplanned).toEqual(['edit answer deferred']);
    expect(planFor(plus('problemKinds', 'timedOut')).unplanned).toEqual(['problem timedOut']);
    expect(planFor(plus('thingKinds', 'sheet')).unplanned).toEqual([
      expect.stringContaining('thing sheet'),
    ]);
    expect(planFor(plus('valueKinds', 'matrix')).unplanned).toEqual([
      expect.stringContaining('value kind matrix'),
    ]);
    expect(planFor(plus('wanted', 'sheet')).unplanned).toEqual([
      expect.stringContaining('wanted sheet'),
    ]);
  });

  it('shows an expression of several columns as one that has no dtype shown, and no value a document holds as one that is not shown', () => {
    expect(planned.gaps.get('shown resolution several')).toEqual({
      kind: 'shown',
      what: 'resolution several',
    });
    // A Boolean and a list of values a document holds are shown, so no other value is left unshown.
    expect([...planned.gaps.values()].filter((gap) => gap.kind === 'shown')).toHaveLength(1);
  });
});

describe('a gap that goes stale when the editor draws what it lacked', () => {
  it('fails the check where the editor shows the dtypes of an expression that gives several columns', () => {
    // An editor that shows a dtype wherever the engine gives one, as it would for several columns.
    const run = planFor(census, () => 'Int64');

    const { undeclared, stale } = compareCensus(run, GAPS);

    expect(undeclared).toEqual([]);
    expect(stale).toContain('shown resolution several');
  });
});

describe('a gap that appears when the host stops parsing what the editor types', () => {
  it('finds a gap for a Boolean and for a list that the host parses no entered input as', () => {
    const unreadable: Census = {
      ...census,
      literalValues: census.literalValues.map((value) =>
        value.literal === 'boolean' || value.literal === 'list'
          ? { ...value, readable: false }
          : value,
      ),
    };

    expect(compareCensus(planFor(unreadable), GAPS)).toEqual({
      undeclared: ['literal boolean', 'literal list'],
      stale: [],
    });
  });

  it('finds no gap for a Boolean and a list that the host parses, which are literal values of the census', () => {
    const kinds = census.literalValues.map((value) => value.literal);
    expect(kinds).toEqual(['integer', 'float', 'string', 'boolean', 'list']);
    expect(census.literalValues.every((value) => value.readable)).toBe(true);
    expect(GAPS.filter((gap) => gap.cover.kind === 'literal')).toEqual([]);
  });
});
