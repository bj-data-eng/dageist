import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView, EditRequest, EntryView, ParameterView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import type { ChangesColumns, ColumnFollower, ColumnsChange } from './columns';
import { columnFollowers, columnsAction, columnsHeld } from './columns';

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
/** A list of Booleans. */
const booleans = (...values: readonly boolean[]): ArgumentView =>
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

describe('the values for each column', () => {
  const entry = entryOf('LazyFrame.set_sorted');
  const column = parameterOf('LazyFrame.set_sorted', 'column');
  const call = (descending: ArgumentView): CallView => ({
    entry: entry.id,
    arguments: [
      { parameter: 'column', value: columns('a', 'b') },
      { parameter: 'more_columns', value: list(columns('c')) },
      { parameter: 'descending', value: descending },
    ],
  });
  const held = columns('a', 'b');
  const followers: readonly ColumnFollower[] = [
    { parameter: 'descending', values: [true, false, true] },
  ];

  it('are those of the parameters that hold a list of them', () => {
    expect(columnFollowers(entry, call(booleans(true, false, true)), 'column')).toEqual(followers);
    expect(columnFollowers(entry, call({ kind: 'boolean', value: true }), 'column')).toEqual([]);
    expect(columnFollowers(entry, call(booleans(true, false, true)), 'more_columns')).toEqual([]);
  });

  it('go away and move with their column, and those of the other columns stay', () => {
    expect(
      setBy(columnsAction(make, [], column, held, followers, { change: 'remove', at: 0 })),
    ).toEqual([
      ['column', 'b'],
      ['descending', false, true],
    ]);
    expect(
      setBy(columnsAction(make, [], column, held, followers, { change: 'move', from: 0, to: 1 })),
    ).toEqual([
      ['column', 'b', 'a'],
      ['descending', false, true, true],
    ]);
  });

  it('are left to the engine for a column that is added, which has the default', () => {
    expect(
      setBy(columnsAction(make, [], column, held, followers, { change: 'add', name: 'd' })),
    ).toEqual([['column', 'a', 'b', 'd']]);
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
});
