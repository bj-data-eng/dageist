/**
 * @file The entries of pairs the person has begun and not finished. A document holds no entry of
 * pairs that lacks a side, so the editor keeps each such entry, with what has been picked on each
 * side so far, until both sides are known and the document has taken it. Several can wait at
 * once, in the order they were begun, each known by its own number while it waits. One at a time
 * is sent, so that each edit is made against the document the one before it gave.
 */

import type { ArgumentView, ValueRequest } from '@dageist/host';

/**
 * Where an entry that waits stands: open to picks, sent and not yet answered, or refused by the
 * engine, which keeps it with its picks until a new pick opens it again.
 */
export type EntryState = 'open' | 'sending' | 'refused';

/** An entry of pairs that waits: its number among those that wait, its picks and where it stands. */
export interface WaitingEntry {
  readonly id: number;
  readonly key: ValueRequest | null;
  readonly value: ValueRequest | null;
  readonly state: EntryState;
}

/** The side of an entry of pairs a pick is for: the key, or the value it maps to. */
export type Side = 'key' | 'value';

/** An entry whose two sides are known, which can go into the document. */
export interface ReadyEntry {
  readonly id: number;
  readonly key: ValueRequest;
  readonly value: ValueRequest;
}

/**
 * Returns the entries that wait with one more begun after them, open, with nothing picked on
 * either side and a number none of the others has.
 */
export function beginEntry(waiting: readonly WaitingEntry[]): readonly WaitingEntry[] {
  const id = waiting.reduce((highest, entry) => Math.max(highest, entry.id + 1), 0);
  return [...waiting, { id, key: null, value: null, state: 'open' }];
}

/**
 * Returns the entries that wait without the one numbered `id`; the others keep their order. One
 * that has been sent stays until the engine answers, since the document may yet take it.
 */
export function dropEntry(waiting: readonly WaitingEntry[], id: number): readonly WaitingEntry[] {
  return waiting.filter((entry) => entry.id !== id || entry.state === 'sending');
}

/**
 * Returns what waits once `request` is picked for `side` of the entry numbered `id`, which the pick
 * opens again if the engine had refused it. The others keep their order and picks. An entry that
 * has been sent takes no pick until the engine answers, and where no entry has that number,
 * nothing changes.
 */
export function pickSide(
  waiting: readonly WaitingEntry[],
  id: number,
  side: Side,
  request: ValueRequest,
): readonly WaitingEntry[] {
  const entry = waiting.find((each) => each.id === id);
  if (entry === undefined || entry.state === 'sending') return waiting;
  const picked: WaitingEntry =
    side === 'key'
      ? { ...entry, key: request, state: 'open' }
      : { ...entry, value: request, state: 'open' };
  return waiting.map((each) => (each.id === id ? picked : each));
}

/**
 * Returns the first open entry whose sides are both known, to be sent, or `null` where there is
 * none or one already sent waits for its answer. `hole` is what a value not picked yet may stand
 * as in the document, an expression with nothing picked, or `null` where it must be picked first.
 */
export function nextToSend(
  waiting: readonly WaitingEntry[],
  hole: ValueRequest | null,
): ReadyEntry | null {
  if (waiting.some((entry) => entry.state === 'sending')) return null;
  for (const entry of waiting) {
    const value = entry.value ?? hole;
    if (entry.state === 'open' && entry.key !== null && value !== null) {
      return { id: entry.id, key: entry.key, value };
    }
  }
  return null;
}

/** Returns the entries that wait with the one numbered `id` marked as sent. */
export function markSending(waiting: readonly WaitingEntry[], id: number): readonly WaitingEntry[] {
  return waiting.map((entry) => (entry.id === id ? { ...entry, state: 'sending' } : entry));
}

/**
 * Returns the entries that wait once the engine has answered the one numbered `id`: gone where the
 * document took it, and refused, with its picks, where it did not.
 */
export function settleEntry(
  waiting: readonly WaitingEntry[],
  id: number,
  taken: boolean,
): readonly WaitingEntry[] {
  if (taken) return waiting.filter((entry) => entry.id !== id);
  return waiting.map((entry) =>
    entry.id === id && entry.state === 'sending' ? { ...entry, state: 'refused' } : entry,
  );
}

/**
 * Returns a side picked on an entry that waits as the argument its control draws, so that the pick
 * stays shown until the entry goes into the document. A numeric literal and an expression are shown
 * in the words the engine gives them, which an entry that is not in the document has not been
 * given: they are drawn as not picked, as are a side not picked and the kinds that hold others.
 */
export function waitingArgument(request: ValueRequest | null): ArgumentView | undefined {
  if (request === null) return undefined;
  switch (request.kind) {
    case 'columns':
      return { kind: 'columns', names: request.names };
    case 'field':
      return { kind: 'field', name: request.name };
    case 'string':
      return { kind: 'string', value: request.value };
    case 'boolean':
      return { kind: 'boolean', value: request.value };
    case 'choice':
      return { kind: 'choice', word: request.word };
    case 'dtype':
      return { kind: 'dtype', dtype: request.dtype };
    case 'duration':
      return { kind: 'duration', value: request.value };
    case 'pattern':
      return { kind: 'pattern', value: request.value };
    case 'timeZone':
      return { kind: 'timeZone', zone: request.zone };
    case 'table':
      return { kind: 'table', name: request.name };
    case 'path':
      return { kind: 'path', value: request.value };
    case 'pythonNone':
      return { kind: 'pythonNone' };
    case 'expression':
    case 'integer':
    case 'float':
    case 'pairs':
    case 'list':
      return undefined;
    default:
      return request satisfies never;
  }
}
