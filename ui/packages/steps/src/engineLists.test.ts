import { describe, expect, it } from 'vitest';

import type { OfferGroup } from '@dageist/design';
import { decodeCatalogue, decodeReadings, decodeWraps } from '@dageist/host';

import catalogueFixture from '../../host/fixtures/catalogue.json';
import literalBooleanFixture from '../../host/fixtures/literal-boolean.json';
import literalListUnreadFixture from '../../host/fixtures/literal-list-unread.json';
import literalListFixture from '../../host/fixtures/literal-list.json';
import wrapsValueFixture from '../../host/fixtures/wraps-value.json';
import type { Maker, Makers } from './engineLists';
import {
  listedGroups,
  methodGroups,
  readingRows,
  rootFunctions,
  wrapFunctions,
} from './engineLists';
import { indexCatalogue } from './model/catalogue';
import { prepareReadings } from './model/offers';
import type { ListedWord } from './model/words';

/** `true` where a drawing that gives `Given` is accepted for the list of a word of `Kind`. */
type Accepts<Kind extends ListedWord['word'], Given> = Given extends Makers<Kind> ? true : false;

// The groups a list is made of are the ones the model says its word lists, each made by a function
// the drawing gives. There is no earlier version of this helper to have failed first.

/** A group that says which maker made it. */
function made(title: string): () => OfferGroup[] {
  return () => [{ title, counted: false, offers: [] }];
}

/** The titles of the groups, in order. */
function titles(groups: readonly OfferGroup[]): Array<string | null> {
  return groups.map((group) => group.title);
}

/** The reasons of the rows, in order. */
function reasons(groups: readonly OfferGroup[]): Array<string | null | undefined> {
  return groups.flatMap((group) => group.offers.map((offered) => offered.reason));
}

describe('the groups a list is made of', () => {
  it('are those the model lists for the word, in its order, each made by its own function', () => {
    const groups = listedGroups(
      { word: 'root' },
      {
        columns: made('columns'),
        functions: made('functions'),
        inputs: made('inputs'),
        values: made('values'),
      },
    );

    expect(titles(groups)).toEqual(['values', 'functions', 'inputs', 'columns']);
  });

  it('hold the options of a function first where it has some, then the functions, inputs and columns', () => {
    const makers = {
      options: made('options'),
      values: made('values'),
      columns: made('columns'),
      functions: made('functions'),
      inputs: made('inputs'),
    };

    expect(titles(listedGroups({ word: 'rootFunction', options: true }, makers))).toEqual([
      'options',
      'functions',
      'inputs',
      'columns',
    ]);
    expect(titles(listedGroups({ word: 'rootFunction', options: false }, makers))).toEqual([
      'functions',
      'inputs',
      'columns',
    ]);
  });

  it('leave out a group the word does not list, though the drawing has a function for it', () => {
    const makers = { options: made('options'), methods: made('methods') };

    expect(titles(listedGroups({ word: 'method', options: true }, makers))).toEqual([
      'options',
      'methods',
    ]);
    expect(titles(listedGroups({ word: 'method', options: false }, makers))).toEqual(['methods']);
  });

  it('hold the functions that may hold the expression so far after the methods, where there is a value to put in one', () => {
    const makers = { methods: made('methods'), wraps: made('wraps') };

    expect(titles(listedGroups({ word: 'insertion', wraps: true }, makers))).toEqual([
      'methods',
      'wraps',
    ]);
    expect(titles(listedGroups({ word: 'insertion', wraps: false }, makers))).toEqual(['methods']);
  });

  it('are none from a function that makes none, as a function with nothing to offer makes', () => {
    const groups = listedGroups(
      { word: 'value', fromPath: true },
      {
        expression: made('expression'),
        values: made('values'),
        inputs: made('inputs'),
        columns: made('columns'),
        functions: () => [],
      },
    );

    expect(titles(groups)).toEqual(['expression', 'values', 'inputs', 'columns']);
  });

  it('are not made where the drawing gives no function for a group the word may list, which does not compile', () => {
    // A drawing that lacks the function for a group is refused by the type, so it cannot fail while it draws.
    const lacking: Accepts<'root', { readonly inputs: Maker }> = false;
    const lackingSome: Accepts<'newStep', { readonly columns: Maker }> = false;
    const complete: Accepts<
      'root',
      {
        readonly values: Maker;
        readonly functions: Maker;
        readonly inputs: Maker;
        readonly columns: Maker;
      }
    > = true;
    expect([lacking, lackingSome, complete]).toEqual([false, false, true]);
  });
});

describe('the group of functions that may hold the expression so far', () => {
  const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));
  const ready = { state: 'ready', answer: decodeWraps(wrapsValueFixture) } as const;

  it('has a row for each function the engine answered, with its reason where it may not hold the expression', () => {
    const [group] = wrapFunctions(catalogue, ready, true, '', () => undefined);
    expect(group?.title).toBe('Pass the expression to a function');
    const row = (label: string) => group?.offers.find((offered) => offered.label === label);
    expect(row('coalesce')?.reason).toBeNull();
    expect(row('element')?.reason).toBe(
      '`polars.element` takes no expression to pass the expression to',
    );
    expect(group?.offers[0]?.label).toBe('when');
  });

  it('gives the identifier of the function that was picked', () => {
    const picked: string[] = [];
    const [group] = wrapFunctions(catalogue, ready, true, '', (id) => {
      picked.push(id);
    });
    group?.offers.find((offered) => offered.label === 'from_epoch')?.onPick();
    expect(picked).toEqual(['polars.from_epoch']);
  });

  it('is narrowed to what was typed, and is no group where nothing matches', () => {
    const [group] = wrapFunctions(catalogue, ready, true, 'concat', () => undefined);
    expect(group?.offers.map((offered) => offered.label)).toEqual([
      'concat_arr',
      'concat_list',
      'concat_str',
    ]);
    expect(wrapFunctions(catalogue, ready, true, 'zzzz', () => undefined)).toEqual([]);
  });

  it('says it is waiting for the engine under its own heading while the engine has not answered', () => {
    const [group] = wrapFunctions(catalogue, { state: 'waiting' }, true, '', () => undefined);
    expect(group?.title).toBe('Pass the expression to a function');
    expect(group?.offers.map((offered) => offered.reason)).toEqual(['waiting for the engine']);
  });
});

/** The rows that offer what was typed as the engine parsed it, in the fixture the host wrote. */
function rowsOf(typed: string, fixture: unknown, asRoot = false) {
  return readingRows(
    typed,
    { state: 'ready', answer: prepareReadings(decodeReadings(fixture), asRoot) },
    () => undefined,
  );
}

describe('the rows that offer what was typed as the engine parsed it', () => {
  it('has a row for a Boolean, in the colour of a value, and one for the string, each by its own id', () => {
    const rows = rowsOf('True', literalBooleanFixture);
    expect(rows.map((row) => [row.id, row.label, row.look, row.note])).toEqual([
      ['boolean', 'True', 'plain', 'Boolean'],
      ['string', 'True', 'quoted', 'String'],
    ]);
  });

  it('has a row for a list as the engine wrote it, with its dtype, and one for the string, which is refused where a list is looked up', () => {
    const rows = rowsOf('[1, 2]', literalListFixture);
    expect(rows.map((row) => [row.id, row.label, row.look, row.note])).toEqual([
      ['list', '[1, 2]', 'plain', 'List(Int64)'],
      ['string', '[1, 2]', 'quoted', 'String'],
    ]);
    expect(rows[0]?.reason).toBeNull();
    expect(rows[1]?.reason).toContain('is_in');
  });

  it('says why a list that Python gives no one dtype is not parsed, in a row of its own that cannot be picked', () => {
    const picked: string[] = [];
    const rows = readingRows(
      '[1, "a"]',
      {
        state: 'ready',
        answer: prepareReadings(decodeReadings(literalListUnreadFixture), false),
      },
      (literal) => {
        picked.push(literal.shown);
      },
    );
    expect(rows.map((row) => row.id)).toEqual(['unread', 'string']);
    expect(rows[0]?.reason).toContain('unexpected value while building Series');
    rows[0]?.onPick();
    expect(picked).toEqual([]);
    rows[1]?.onPick();
    expect(picked).toEqual(['[1, "a"]']);
  });
});

describe('a list at a position that the engine does not know', () => {
  const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));
  const idle = { state: 'idle' } as const;

  it('says that the calls at a position are not known, for no later answer brings it', () => {
    const words = 'the engine cannot tell which calls the expression at this position takes';

    expect(reasons(methodGroups(catalogue, idle, false, '', () => undefined))).toEqual([words]);
    expect(reasons(wrapFunctions(catalogue, idle, false, '', () => undefined))).toEqual([words]);
  });

  it('says that the position of a root is not known, which has no dtype before it', () => {
    expect(reasons(rootFunctions(catalogue, idle, false, '', () => undefined))).toEqual([
      'the engine does not know the context position of the expression',
    ]);
  });
});
