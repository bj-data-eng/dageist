import { describe, expect, it } from 'vitest';

import type { ValueRequest } from '@dageist/host';

import { HOLE } from './requests';
import type { WaitingEntry } from './waiting';
import { beginEntry, dropEntry, pickSide, waitingArgument } from './waiting';

const column = (name: string): ValueRequest => ({ kind: 'columns', names: [name] });
const text = (value: string): ValueRequest => ({ kind: 'string', value });
const dtype = (name: string): ValueRequest => ({ kind: 'dtype', name });

/** An entry numbered `id` that waits with nothing picked. */
const empty = (id: number): WaitingEntry => ({ id, key: null, value: null });

describe('an entry of pairs begun and not finished', () => {
  it('is begun after those that already wait, with nothing picked and a number of its own', () => {
    expect(beginEntry([])).toEqual([empty(0)]);

    const waiting: readonly WaitingEntry[] = [{ id: 0, key: column('a'), value: null }, empty(4)];
    expect(beginEntry(waiting)).toEqual([...waiting, empty(5)]);
  });

  it('keeps its number when one begun before it is taken away, so no two that wait share one', () => {
    const begun = beginEntry(beginEntry([]));
    const left = dropEntry(begun, 0);

    expect(beginEntry(left)).toEqual([empty(1), empty(2)]);
  });

  it('keeps a key picked first while its value is still to be picked', () => {
    const picked = pickSide([empty(0)], 0, 'key', column('a'), null);

    expect(picked.ready).toBeNull();
    expect(picked.waiting).toEqual([{ id: 0, key: column('a'), value: null }]);
  });

  it('keeps a value picked first while its key is still to be picked', () => {
    const picked = pickSide([empty(0)], 0, 'value', dtype('Int64'), null);

    expect(picked.ready).toBeNull();
    expect(picked.waiting).toEqual([{ id: 0, key: null, value: dtype('Int64') }]);
  });

  it('is ready to go into the document once both sides are known, and still shows both until it has', () => {
    const waiting: readonly WaitingEntry[] = [{ id: 3, key: column('a'), value: null }];
    const picked = pickSide(waiting, 3, 'value', text('b'), null);

    expect(picked.ready).toEqual({ id: 3, key: column('a'), value: text('b') });
    expect(picked.waiting).toEqual([{ id: 3, key: column('a'), value: text('b') }]);
  });

  it('is ready with its key alone where the value can stand as an expression with nothing picked', () => {
    const picked = pickSide([empty(0)], 0, 'key', column('a'), HOLE);

    expect(picked.ready).toEqual({ id: 0, key: column('a'), value: HOLE });
    expect(picked.waiting).toEqual([{ id: 0, key: column('a'), value: null }]);
  });

  it('leaves the others that wait as they were when one of them is picked on', () => {
    const waiting: readonly WaitingEntry[] = [
      { id: 0, key: column('a'), value: null },
      empty(1),
      { id: 2, key: null, value: text('z') },
    ];

    const middle = pickSide(waiting, 1, 'key', column('b'), null);
    expect(middle.ready).toBeNull();
    expect(middle.waiting).toEqual([
      { id: 0, key: column('a'), value: null },
      { id: 1, key: column('b'), value: null },
      { id: 2, key: null, value: text('z') },
    ]);

    const last = pickSide(waiting, 2, 'key', column('c'), null);
    expect(last.ready).toEqual({ id: 2, key: column('c'), value: text('z') });
    expect(last.waiting).toEqual([
      { id: 0, key: column('a'), value: null },
      empty(1),
      { id: 2, key: column('c'), value: text('z') },
    ]);
  });

  it('keeps both picks when two entries are picked on one after the other', () => {
    const waiting: readonly WaitingEntry[] = [empty(0), empty(1)];
    const first = pickSide(waiting, 0, 'key', column('a'), null);
    const second = pickSide(first.waiting, 1, 'key', column('b'), null);

    expect(second.waiting).toEqual([
      { id: 0, key: column('a'), value: null },
      { id: 1, key: column('b'), value: null },
    ]);
  });

  it('changes nothing where no entry waits with the number picked on', () => {
    const waiting: readonly WaitingEntry[] = [{ id: 0, key: column('a'), value: null }];
    const picked = pickSide(waiting, 3, 'value', text('b'), null);

    expect(picked.ready).toBeNull();
    expect(picked.waiting).toEqual(waiting);
  });

  it('is taken away alone, the others keeping their order', () => {
    const waiting: readonly WaitingEntry[] = [
      { id: 0, key: column('a'), value: null },
      empty(1),
      { id: 2, key: column('c'), value: null },
    ];

    expect(dropEntry(waiting, 1)).toEqual([
      { id: 0, key: column('a'), value: null },
      { id: 2, key: column('c'), value: null },
    ]);
    expect(dropEntry(waiting, 0)).toEqual([empty(1), { id: 2, key: column('c'), value: null }]);
    expect(dropEntry(waiting, 7)).toEqual(waiting);
  });
});

describe('a side picked on an entry that waits, as its control draws it', () => {
  it('is the column, text or dtype that was picked', () => {
    expect(waitingArgument(column('a'))).toEqual({ kind: 'columns', names: ['a'] });
    expect(waitingArgument(text('new name'))).toEqual({ kind: 'string', value: 'new name' });
    expect(waitingArgument(dtype('Int64'))).toEqual({ kind: 'dtype', name: 'Int64' });
  });

  it('is the word, flag, field or table that was picked', () => {
    expect(waitingArgument({ kind: 'choice', word: 'left' })).toEqual({
      kind: 'choice',
      word: 'left',
    });
    expect(waitingArgument({ kind: 'flag', value: false })).toEqual({ kind: 'flag', value: false });
    expect(waitingArgument({ kind: 'field', name: 'f' })).toEqual({ kind: 'field', name: 'f' });
    expect(waitingArgument({ kind: 'table', name: 't' })).toEqual({ kind: 'table', name: 't' });
  });

  it('is the text of a duration, pattern, path or time zone that was typed', () => {
    expect(waitingArgument({ kind: 'duration', text: '1d' })).toEqual({
      kind: 'duration',
      text: '1d',
    });
    expect(waitingArgument({ kind: 'pattern', text: '^a' })).toEqual({
      kind: 'pattern',
      text: '^a',
    });
    expect(waitingArgument({ kind: 'path', text: 'x.csv' })).toEqual({
      kind: 'path',
      text: 'x.csv',
    });
    expect(waitingArgument({ kind: 'timeZone', zone: 'UTC' })).toEqual({
      kind: 'timeZone',
      zone: 'UTC',
    });
  });

  it('is not picked where nothing was, or where the engine has yet to give the words it is shown in', () => {
    expect(waitingArgument(null)).toBeUndefined();
    expect(waitingArgument({ kind: 'integer', value: 3 })).toBeUndefined();
    expect(waitingArgument({ kind: 'float', value: 1.5 })).toBeUndefined();
    expect(waitingArgument(HOLE)).toBeUndefined();
  });

  it('is not picked where the side holds several of its own, as pairs or a list', () => {
    expect(waitingArgument({ kind: 'pairs', entries: [] })).toBeUndefined();
    expect(waitingArgument({ kind: 'many', items: [] })).toBeUndefined();
  });
});
