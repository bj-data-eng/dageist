import { describe, expect, it } from 'vitest';

import type { ValueRequest } from '@dageist/host';

import { HOLE } from './requests';
import type { EntryState, WaitingEntry } from './waiting';
import {
  beginEntry,
  dropEntry,
  markSending,
  nextToSend,
  pickSide,
  settleEntry,
  waitingArgument,
} from './waiting';

const column = (name: string): ValueRequest => ({ kind: 'columns', names: [name] });
const stringRequest = (value: string): ValueRequest => ({ kind: 'string', value });
const dtype = (name: string): ValueRequest => ({
  kind: 'dtype',
  dtype: { kind: 'simple', name },
});

/** An entry numbered `id` that waits with the picks given, open unless `state` says otherwise. */
function entry(
  id: number,
  key: ValueRequest | null = null,
  value: ValueRequest | null = null,
  state: EntryState = 'open',
): WaitingEntry {
  return { id, key, value, state };
}

describe('an entry of pairs begun and not finished', () => {
  it('is begun open after those that already wait, with nothing picked and a number of its own', () => {
    expect(beginEntry([])).toEqual([entry(0)]);

    const waiting = [entry(0, column('a')), entry(4)];
    expect(beginEntry(waiting)).toEqual([...waiting, entry(5)]);
  });

  it('gets a number no other that waits has after one begun before it is taken away', () => {
    const begun = beginEntry(beginEntry([]));

    expect(beginEntry(dropEntry(begun, 0))).toEqual([entry(1), entry(2)]);
  });

  it('keeps a key picked first while its value is still to be picked', () => {
    expect(pickSide([entry(0)], 0, 'key', column('a'))).toEqual([entry(0, column('a'))]);
  });

  it('keeps a value picked first while its key is still to be picked', () => {
    expect(pickSide([entry(0)], 0, 'value', dtype('Int64'))).toEqual([
      entry(0, null, dtype('Int64')),
    ]);
  });

  it('keeps the picks of the others that wait, and their order, when one of them is picked on', () => {
    const waiting = [entry(0, column('a')), entry(1), entry(2, null, stringRequest('z'))];

    expect(pickSide(waiting, 1, 'key', column('b'))).toEqual([
      entry(0, column('a')),
      entry(1, column('b')),
      entry(2, null, stringRequest('z')),
    ]);
  });

  it('keeps both picks when two entries are picked on one after the other', () => {
    const first = pickSide([entry(0), entry(1)], 0, 'key', column('a'));

    expect(pickSide(first, 1, 'key', column('b'))).toEqual([
      entry(0, column('a')),
      entry(1, column('b')),
    ]);
  });

  it('keeps both sides when its key and its value are picked one after the other', () => {
    const keyed = pickSide([entry(0)], 0, 'key', column('a'));

    expect(pickSide(keyed, 0, 'value', stringRequest('b'))).toEqual([
      entry(0, column('a'), stringRequest('b')),
    ]);
  });

  it('changes nothing where no entry waits with the number picked on', () => {
    const waiting = [entry(0, column('a'))];

    expect(pickSide(waiting, 3, 'value', stringRequest('b'))).toEqual(waiting);
  });

  it('is taken away alone, the others keeping their order', () => {
    const waiting = [entry(0, column('a')), entry(1), entry(2, column('c'))];

    expect(dropEntry(waiting, 1)).toEqual([entry(0, column('a')), entry(2, column('c'))]);
    expect(dropEntry(waiting, 0)).toEqual([entry(1), entry(2, column('c'))]);
    expect(dropEntry(waiting, 7)).toEqual(waiting);
  });
});

describe('an entry of pairs sent to the document', () => {
  it('is the first open one whose sides are both known', () => {
    const waiting = [
      entry(0, column('a')),
      entry(1, column('b'), stringRequest('x')),
      entry(2, column('c'), stringRequest('y')),
    ];

    expect(nextToSend(waiting, null)).toEqual({
      id: 1,
      key: column('b'),
      value: stringRequest('x'),
    });
  });

  it('is sent with its key alone where the value can stand as an expression with nothing picked', () => {
    expect(nextToSend([entry(0, column('a'))], HOLE)).toEqual({
      id: 0,
      key: column('a'),
      value: HOLE,
    });
    expect(nextToSend([entry(0, column('a'))], null)).toBeNull();
    expect(nextToSend([entry(0, null, stringRequest('x'))], HOLE)).toBeNull();
  });

  it('is one at a time: none is sent while one sent waits for its answer', () => {
    const waiting = [
      entry(0, column('a'), stringRequest('x'), 'sending'),
      entry(1, column('b'), stringRequest('y')),
    ];

    expect(nextToSend(waiting, null)).toBeNull();
  });

  it('waits with its picks while it is sent, and takes no pick and is not taken away until answered', () => {
    const sent = markSending([entry(0, column('a'), stringRequest('x')), entry(1)], 0);
    expect(sent).toEqual([entry(0, column('a'), stringRequest('x'), 'sending'), entry(1)]);

    expect(pickSide(sent, 0, 'key', column('z'))).toEqual(sent);
    expect(dropEntry(sent, 0)).toEqual(sent);
  });

  it('waits no longer once the document has taken it, the others staying as they were', () => {
    const waiting = [entry(0, column('a'), stringRequest('x'), 'sending'), entry(1, column('b'))];

    expect(settleEntry(waiting, 0, true)).toEqual([entry(1, column('b'))]);
  });

  it('stays with its picks, refused and not sent again, when the engine refuses it', () => {
    const waiting = [entry(0, column('a'), stringRequest('x'), 'sending')];
    const refused = settleEntry(waiting, 0, false);

    expect(refused).toEqual([entry(0, column('a'), stringRequest('x'), 'refused')]);
    expect(nextToSend(refused, null)).toBeNull();
  });

  it('is open to be sent again once a side of a refused one is picked anew', () => {
    const refused = [entry(0, column('a'), stringRequest('x'), 'refused')];
    const picked = pickSide(refused, 0, 'value', stringRequest('y'));

    expect(picked).toEqual([entry(0, column('a'), stringRequest('y'))]);
    expect(nextToSend(picked, null)).toEqual({
      id: 0,
      key: column('a'),
      value: stringRequest('y'),
    });
  });

  it('can be taken away once refused', () => {
    expect(dropEntry([entry(0, column('a'), stringRequest('x'), 'refused')], 0)).toEqual([]);
  });
});

describe('a side picked on an entry that waits, as its control draws it', () => {
  it('is the column, string or dtype that was picked', () => {
    expect(waitingArgument(column('a'))).toEqual({ kind: 'columns', names: ['a'] });
    expect(waitingArgument(stringRequest('new name'))).toEqual({
      kind: 'string',
      value: 'new name',
    });
    expect(waitingArgument(dtype('Int64'))).toEqual({
      kind: 'dtype',
      dtype: { kind: 'simple', name: 'Int64' },
    });
  });

  it('is the word, Boolean, column or table that was picked', () => {
    expect(waitingArgument({ kind: 'choice', word: 'left' })).toEqual({
      kind: 'choice',
      word: 'left',
    });
    expect(waitingArgument({ kind: 'boolean', value: false })).toEqual({
      kind: 'boolean',
      value: false,
    });
    expect(waitingArgument({ kind: 'field', name: 'f' })).toEqual({ kind: 'field', name: 'f' });
    expect(waitingArgument({ kind: 'table', name: 't' })).toEqual({ kind: 'table', name: 't' });
  });

  it('is the string of a duration, pattern, path or time zone that was typed', () => {
    expect(waitingArgument({ kind: 'duration', value: '1d' })).toEqual({
      kind: 'duration',
      value: '1d',
    });
    expect(waitingArgument({ kind: 'pattern', value: '^a' })).toEqual({
      kind: 'pattern',
      value: '^a',
    });
    expect(waitingArgument({ kind: 'path', value: 'x.csv' })).toEqual({
      kind: 'path',
      value: 'x.csv',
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
    expect(waitingArgument({ kind: 'pairs', pairs: [] })).toBeUndefined();
    expect(waitingArgument({ kind: 'list', items: [] })).toBeUndefined();
  });
});
