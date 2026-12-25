import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView, EditRequest, EntryView, ParameterView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import type { ChangesColumns, ColumnsChange } from './columns';
import { columnFollowers, columnsAction, columnsHeld } from './columns';
import { parameterSegment } from './doc';

const catalogue = decodeCatalogue(catalogueFixture);

function entryOf(id: string): EntryView {
  const found = catalogue.entries.find((entry) => entry.id === id);
  if (found === undefined) throw new Error(`no entry ${id}`);
  return found;
}

function parameterOf(id: string, name: string): ParameterView {
  const found = entryOf(id).parameters.find((parameter) => parameter.name === name);
  if (found === undefined) throw new Error(`no parameter ${name} of ${id}`);
  return found;
}

/** One argument that holds `names`. */
const columns = (...names: readonly string[]): ArgumentView => ({ kind: 'columns', names });
/** A list of `items`. */
const list = (...items: readonly ArgumentView[]): ArgumentView => ({ kind: 'list', items });
/** A list of Booleans, each of which can be null. */
const booleans = (...values: ReadonlyArray<boolean | null>): ArgumentView =>
  list(...values.map((value): ArgumentView => ({ kind: 'boolean', value })));

/** Requests that say what they are, with the names of their parameters in place of a location. */
const at = (path: Parameters<ChangesColumns['removeItem']>[0]) => ({
  stepIndex: 0,
  stepId: 'step',
  path,
});
const make: ChangesColumns = {
  setArgument: (path, value): EditRequest => ({ kind: 'setArgument', location: at(path), value }),
  insertItem: (path, index, item): EditRequest => ({
    kind: 'insertItem',
    list: at(path),
    at: index,
    item,
  }),
  removeItem: (path): EditRequest => ({ kind: 'removeItem', item: at(path) }),
  moveItem: (path, to): EditRequest => ({ kind: 'moveItem', item: at(path), to }),
  clearArgument: (path): EditRequest => ({ kind: 'clearArgument', location: at(path) }),
};

/** The names or the Booleans that each edit sets, by the parameter it sets them in. */
function setBy(edits: readonly EditRequest[]): readonly unknown[] {
  return edits.map((edit) => {
    if (edit.kind !== 'setArgument') return edit.kind;
    const parameter = edit.location.path.at(-1);
    const name = parameter?.kind === 'parameter' ? parameter.name : null;
    const { value } = edit;
    if (value.kind === 'columns') return [name, ...value.names];
    if (value.kind !== 'list') return value.kind;
    return [
      name,
      ...value.items.map((item) =>
        item.kind === 'boolean' ? item.value : item.kind === 'columns' ? item.names : item.kind,
      ),
    ];
  });
}

describe('the columns a parameter holds', () => {
  it('are the names of its argument, or those of each argument of its list', () => {
    expect(columnsHeld(columns('a', 'b'))).toEqual(['a', 'b']);
    expect(columnsHeld(list(columns('a', 'b'), columns('c')))).toEqual(['a', 'b', 'c']);
    expect(columnsHeld(undefined)).toEqual([]);
  });
});

describe('a change of the columns in one argument', () => {
  const on = parameterOf('LazyFrame.unpivot', 'on');
  const change = (held: ArgumentView | undefined, made: ColumnsChange) =>
    setBy(columnsAction(make, [], on, held, [], made));

  it('sets the names it leaves, in their order', () => {
    const held = columns('a', 'b', 'c');
    expect(change(held, { change: 'add', name: 'd' })).toEqual([['on', 'a', 'b', 'c', 'd']]);
    expect(change(held, { change: 'remove', at: 1 })).toEqual([['on', 'a', 'c']]);
    expect(change(held, { change: 'move', from: 0, to: 2 })).toEqual([['on', 'b', 'c', 'a']]);
    expect(change(held, { change: 'move', from: 2, to: 0 })).toEqual([['on', 'c', 'a', 'b']]);
  });

  it('begins the names where the parameter is not given', () => {
    expect(change(undefined, { change: 'add', name: 'a' })).toEqual([['on', 'a']]);
  });
});

describe('the last column of a parameter that goes away', () => {
  const removed = { change: 'remove', at: 0 } as const;

  it('takes an option with it, which is not given then', () => {
    // `index` of unpivot and `by` of join_asof are None by default.
    const index = parameterOf('LazyFrame.unpivot', 'index');
    expect(columnsAction(make, [], index, columns('a'), [], removed)).toEqual([
      make.clearArgument([parameterSegment('index')]),
    ]);
    const by = parameterOf('LazyFrame.join_asof', 'by');
    expect(columnsAction(make, [], by, list(columns('a')), [], removed)).toEqual([
      make.clearArgument([parameterSegment('by')]),
    ]);
  });

  it('leaves the list of a parameter that has to be given, or that is starred', () => {
    const column = parameterOf('LazyFrame.set_sorted', 'column');
    expect(setBy(columnsAction(make, [], column, columns('a'), [], removed))).toEqual([['column']]);
    const dropped = parameterOf('LazyFrame.drop', 'columns');
    expect(setBy(columnsAction(make, [], dropped, list(columns('a')), [], removed))).toEqual([
      'removeItem',
    ]);
  });
});

describe('the values for each column', () => {
  const entry = entryOf('LazyFrame.set_sorted');
  /** What each edit sets when `made` is made to the parameter `changed` of `set_sorted`. */
  const change = (
    given: Readonly<Record<string, ArgumentView>>,
    changed: string,
    made: ColumnsChange,
  ) => {
    const call: CallView = {
      entry: entry.id,
      arguments: Object.entries(given).map(([parameter, value]) => ({ parameter, value })),
    };
    return setBy(
      columnsAction(
        make,
        [],
        parameterOf(entry.id, changed),
        given[changed],
        columnFollowers(entry, call, changed),
        made,
      ),
    );
  };
  const given = {
    column: columns('a', 'b'),
    more_columns: list(columns('c')),
    descending: booleans(true, false, true),
  };

  it('go away and move with their column, and those of the other columns stay', () => {
    expect(change(given, 'column', { change: 'remove', at: 0 })).toEqual([
      ['column', 'b'],
      ['descending', false, true],
    ]);
    expect(change(given, 'column', { change: 'move', from: 0, to: 1 })).toEqual([
      ['column', 'b', 'a'],
      ['descending', false, true, true],
    ]);
  });

  it('are left to the engine for a column that is added, which has the default', () => {
    expect(change(given, 'column', { change: 'add', name: 'd' })).toEqual([
      ['column', 'a', 'b', 'd'],
    ]);
  });

  it('stay as they are where one value applies to every column', () => {
    const removed = { change: 'remove', at: 0 } as const;
    for (const descending of [booleans(true), { kind: 'boolean', value: true } as const]) {
      expect(change({ ...given, descending }, 'column', removed)).toEqual([['column', 'b']]);
    }
  });

  it('move with a column of an item that holds several, after those of the first columns', () => {
    const several = {
      column: columns('a'),
      more_columns: list(columns('b', 'c')),
      descending: booleans(false, true, false),
    };
    expect(change(several, 'more_columns', { change: 'move', from: 0, to: 1 })).toEqual([
      ['more_columns', ['c'], ['b']],
      ['descending', false, false, true],
    ]);
    expect(change(several, 'more_columns', { change: 'remove', at: 0 })).toEqual([
      ['more_columns', ['c']],
      ['descending', false, false],
    ]);
  });

  it('move with their column where one of them is null', () => {
    const unset = { column: columns('a', 'b', 'c'), descending: booleans(null, true, false) };
    expect(change(unset, 'column', { change: 'move', from: 0, to: 1 })).toEqual([
      ['column', 'b', 'a', 'c'],
      ['descending', true, null, false],
    ]);
    expect(change(unset, 'column', { change: 'remove', at: 0 })).toEqual([
      ['column', 'b', 'c'],
      ['descending', true, false],
    ]);
  });

  it('stay where they are where the list ends before the column', () => {
    const short = { column: columns('a', 'b', 'c'), descending: booleans(true, false) };
    expect(change(short, 'column', { change: 'move', from: 0, to: 2 })).toEqual([
      ['column', 'b', 'c', 'a'],
      ['descending', true, false],
    ]);
  });
});

describe('a change of the columns in a list', () => {
  const dropped = parameterOf('LazyFrame.drop', 'columns');

  it('is the edit of its item where each item is one column', () => {
    const held = list(columns('a'), columns('b'));
    const kinds = (made: ColumnsChange) =>
      columnsAction(make, [], dropped, held, [], made).map(({ kind }) => kind);
    expect(kinds({ change: 'add', name: 'c' })).toEqual(['insertItem']);
    expect(kinds({ change: 'remove', at: 0 })).toEqual(['removeItem']);
    expect(kinds({ change: 'move', from: 0, to: 1 })).toEqual(['moveItem']);
  });

  it('makes the list again, with one column in each item, where an item holds several', () => {
    const held = list(columns('a', 'b'), columns('c'));
    expect(setBy(columnsAction(make, [], dropped, held, [], { change: 'remove', at: 1 }))).toEqual([
      ['columns', ['a'], ['c']],
    ]);
  });

  it('makes the list again where an item holds no column', () => {
    const held = list(columns('a', 'b'), columns());
    expect(setBy(columnsAction(make, [], dropped, held, [], { change: 'remove', at: 1 }))).toEqual([
      ['columns', ['a']],
    ]);
  });
});
