import { describe, expect, it } from 'vitest';

import type { SideAction } from '@dageist/design';

import type { PartUnit } from '../PartUnit';
import type { Action, Cell, Part, SideActionsOf } from './parts';
import {
  ACTIONS,
  PARTS,
  PART_NAMES,
  SIDE_ACTIONS,
  cellOf,
  isOffered,
  missingActions,
} from './parts';
import type { Group, ListedWord } from './words';
import { GROUPS_OF_WORD } from './words';

/** `true` where a component may give the part `Of` the side actions `Made`. */
type Takes<Of extends Part, Made> = Made extends SideActionsOf<Of, string> ? true : false;

/** `true` where a `PartUnit` takes `Parts` as the parts its word names. */
type Names<Parts> = Parts extends Parameters<typeof PartUnit>[0]['parts'] ? true : false;

/** A column that is a root, with the action its row offers. */
interface Root {
  readonly part: 'root';
  readonly made: { readonly extend: SideAction };
}

/** The slot an expression is alone in, with the action its row offers. */
interface Slot {
  readonly part: 'expressionSlot';
  readonly made: { readonly remove: SideAction };
}

/**
 * What the editor has for every action on every part, written from what a person finds in it and
 * not from the table, so that the state of a cell cannot change without this list.
 */
const FOUND_IN_THE_EDITOR: Readonly<Record<Part, string>> = {
  root: 'choose offered, set missing, extend sometimes, wrap sometimes, unwrap none',
  literal: 'choose offered, set missing, extend sometimes, wrap sometimes, unwrap none',
  function: 'choose offered, set offered, extend sometimes, wrap sometimes, unwrap missing',
  when: 'choose missing, set missing, extend sometimes, wrap sometimes, unwrap missing',
  element: 'choose missing, set none, extend sometimes, wrap sometimes, unwrap none',
  single: 'choose offered, set missing, extend sometimes, wrap sometimes, unwrap none',
  comparison: 'choose elsewhere, set none, extend elsewhere, wrap missing, unwrap none',
  comparedColumn: 'choose offered, set missing, extend sometimes, wrap sometimes, unwrap none',
  comparisonSign: 'choose offered, set none, append missing, add missing, remove none, move none',
  groupExpression: 'choose elsewhere, set none, extend missing, wrap missing, unwrap elsewhere',
  argument:
    'choose offered, set missing, extend missing, wrap missing, unwrap missing, fill elsewhere, remove missing',
  argumentItem: 'append missing, add missing, remove missing, move missing',
  unset: 'choose offered',
  kindValue: 'choose sometimes, fill elsewhere, remove none',
  valueForItem: 'choose offered',
  valueForMethodItem: 'choose missing',
  expressionName: 'choose elsewhere',
  dtypesForm: 'choose offered',
  step: 'choose offered, set offered, append elsewhere, add offered, remove offered, move elsewhere',
  method:
    'choose sometimes, set offered, append elsewhere, add sometimes, remove offered, move offered',
  having: 'choose none, set none, fill elsewhere, remove offered',
  finishing: 'choose offered, set offered, fill none, remove none',
  condition: 'choose offered, extend offered, unwrap elsewhere, fill elsewhere, remove offered',
  group:
    'choose offered, extend offered, unwrap offered, append elsewhere, add offered, remove offered, move missing',
  soleGroup: 'append missing, add missing, remove elsewhere, move none',
  expressionSlot: 'fill elsewhere, remove offered',
  valueSlot: 'fill elsewhere, remove elsewhere',
  item: 'append elsewhere, add missing, remove offered, move missing',
  functionItem: 'append elsewhere, add missing, remove offered, move missing',
  kindItem: 'append elsewhere, add missing, remove offered, move missing',
  column: 'append elsewhere, add missing, remove elsewhere, move missing',
  entry: 'append elsewhere, add missing, remove sometimes, move missing',
  namedExpression: 'append elsewhere, add offered, remove offered, move offered',
  headOption: 'fill elsewhere, remove missing',
  unnamedColumns: 'fill missing, remove elsewhere',
  option: 'fill elsewhere, remove elsewhere',
  comparisonLine: 'append elsewhere, add offered, remove offered, move missing',
  expressionLine: 'append elsewhere, add offered, remove offered, move missing',
  firstCase: 'append elsewhere, add missing, remove missing, move missing',
  furtherCase: 'append elsewhere, add missing, remove offered, move missing',
};

/** The groups of a list that do not put another thing where the word stands. */
const CHANGE_NOTHING_ELSE: ReadonlySet<Group> = new Set(['options', 'wraps']);

/** The words that add a thing and name no part of their own. */
const ADDING_WORDS: ReadonlyArray<ListedWord['word']> = ['insertion', 'newStep'];

/** Every cell of the table, with its part and its action. */
function cells(): ReadonlyArray<{
  readonly part: Part;
  readonly action: Action;
  readonly cell: Cell;
}> {
  return PART_NAMES.flatMap((part) =>
    ACTIONS.flatMap((action) => {
      const cell = cellOf(part, action);
      return cell === null ? [] : [{ part, action, cell }];
    }),
  );
}

describe('the side actions a component gives a part', () => {
  it('are all those its row offers and no other, which the compiler holds them to', () => {
    // Each constant compiles only with the value it has.
    const everyOne: Takes<'method', { add: string; move: string[]; remove: string }> = true;
    const oneLacking: Takes<'method', { add: string; remove: string }> = false;
    const onlyOffered: Takes<'item', { remove: string }> = true;
    const oneMissingFromTheTable: Takes<'item', { remove: string; add: string }> = false;
    const noneOffered: Takes<'valueSlot', { remove: string }> = false;
    const notNow: Takes<'entry', { remove: null }> = true;
    const neverNull: Takes<'item', { remove: null }> = false;

    expect([everyOne, onlyOffered, notNow]).toEqual([true, true, true]);
    expect([oneLacking, oneMissingFromTheTable, noneOffered, neverNull]).toEqual([
      false,
      false,
      false,
      false,
    ]);
  });
});

describe('the parts a word names', () => {
  it('are what it holds with where it stands, which the compiler asks for', () => {
    // Each constant compiles only with the value it has.
    const rootInItsSlot: Names<readonly [Root, Slot]> = true;
    const slotAlone: Names<readonly [Slot]> = true;
    const rootWithNoPlace: Names<readonly [Root]> = false;
    const nothing: Names<readonly []> = false;

    expect([rootInItsSlot, slotAlone]).toEqual([true, true]);
    expect([rootWithNoPlace, nothing]).toEqual([false, false]);
  });
});

describe('the table of parts', () => {
  it('says of every action on every part what a person finds in the editor', () => {
    expect(new Set(PART_NAMES)).toEqual(new Set(Object.keys(FOUND_IN_THE_EDITOR)));
    for (const part of PART_NAMES) {
      const said = new Map(
        FOUND_IN_THE_EDITOR[part].split(', ').map((cell) => {
          const [action = '', state = ''] = cell.split(' ');
          return [action, state];
        }),
      );
      const held = new Map(
        cells().flatMap((cell) => (cell.part === part ? [[cell.action, cell.cell.state]] : [])),
      );
      expect(held, part).toEqual(said);
    }
  });

  it('offers to choose and to set exactly where the list of the word holds rows for it', () => {
    for (const part of PART_NAMES) {
      const { word } = PARTS[part];
      if (word === null) continue;
      const groups: readonly Group[] = GROUPS_OF_WORD[word];
      expect(isOffered(part, 'choose'), `choose ${part}`).toBe(
        groups.some((group) => !CHANGE_NOTHING_ELSE.has(group)),
      );
      expect(isOffered(part, 'set'), `set ${part}`).toBe(groups.includes('options'));
    }
  });

  it('offers to wrap from every word that offers to add a method, in whose list the functions are', () => {
    expect(GROUPS_OF_WORD.insertion).toContain('wraps');
    for (const part of PART_NAMES) {
      // A part that is extended by the word of another part opens no list of its own.
      const { form } = PARTS[part];
      if (form !== 'expression') continue;
      if (cellOf(part, 'extend')?.state === 'elsewhere') continue;
      expect(isOffered(part, 'wrap'), part).toBe(isOffered(part, 'extend'));
    }
  });

  it('has a part for each word that opens a list, but for those that only add', () => {
    const named = new Set(PART_NAMES.map((part) => PARTS[part].word));
    for (const word of Object.keys(GROUPS_OF_WORD)) {
      const adds = ADDING_WORDS.some((adding) => adding === word);
      expect(
        [...named].some((held) => held === word),
        word,
      ).toBe(!adds);
    }
  });

  it('says why of every action that is not offered, in words that cite no issue', () => {
    for (const { part, action, cell } of cells()) {
      const words =
        cell.state === 'missing' ? cell.reason : cell.state === 'none' ? cell.why : null;
      if (words === null) continue;
      expect(words.length, `${action} ${part}`).toBeGreaterThan(15);
      expect(words, `${action} ${part}`).not.toMatch(/#\d+/);
    }
  });

  it('answers for the actions of a part and for no others', () => {
    expect(cellOf('method', 'extend')).toBeNull();
    expect(isOffered('method', 'extend')).toBe(false);
    expect(isOffered('step', 'move')).toBe(true);
    expect(isOffered('entry', 'remove')).toBe(true);
    expect(isOffered('finishing', 'remove')).toBe(false);
    expect(isOffered('item', 'move')).toBe(false);
  });

  it('gives the reason of each missing action with its part', () => {
    expect(missingActions()).toContainEqual({
      part: 'functionItem',
      action: 'move',
      reason: 'the values of a function cannot be put in another order',
    });
    expect(missingActions().filter(({ part }) => part === 'method')).toEqual([]);
  });

  it('orders every side action that a row can offer, each once', () => {
    // An action a component gives and the order lacks would not be drawn.
    const rows: readonly Action[] = ['choose', 'set', 'wrap'];
    const given = cells().flatMap(({ action, cell }) =>
      (cell.state === 'offered' || cell.state === 'sometimes') && !rows.includes(action)
        ? [action]
        : [],
    );
    expect(SIDE_ACTIONS).toEqual(['extend', 'unwrap', 'add', 'move', 'remove']);
    expect(new Set(SIDE_ACTIONS)).toEqual(new Set(given));
  });
});
