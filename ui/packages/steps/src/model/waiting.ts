/**
 * @file The entries of pairs the person has begun and not finished. A document holds no entry of
 * pairs that lacks a side, so the editor keeps each such entry, with what has been picked on each
 * side so far, until both sides are known and the document has taken it. Several can wait at
 * once, in the order they were begun, each known by its own number while it waits.
 */

import type { ArgumentView, ValueRequest } from '@dageist/host';

/** An entry of pairs that waits: its number among those that wait, and what each side has picked. */
export interface WaitingEntry {
  readonly id: number;
  readonly key: ValueRequest | null;
  readonly value: ValueRequest | null;
}

/** The side of an entry of pairs a pick is for: the key, or the value it maps to. */
export type Side = 'key' | 'value';

/** An entry whose two sides are known, which can go into the document. */
export interface ReadyEntry {
  readonly id: number;
  readonly key: ValueRequest;
  readonly value: ValueRequest;
}

/** What waits after a pick, and the entry the pick made ready to go into the document, if any. */
export interface Picked {
  readonly waiting: readonly WaitingEntry[];
  readonly ready: ReadyEntry | null;
}

/**
 * Returns the entries that wait with one more begun after them, with nothing picked on either side
 * and a number none of the others has.
 */
export function beginEntry(waiting: readonly WaitingEntry[]): readonly WaitingEntry[] {
  const id = waiting.reduce((highest, entry) => Math.max(highest, entry.id + 1), 0);
  return [...waiting, { id, key: null, value: null }];
}

/** Returns the entries that wait without the one numbered `id`; the others keep their order. */
export function dropEntry(waiting: readonly WaitingEntry[], id: number): readonly WaitingEntry[] {
  return waiting.filter((entry) => entry.id !== id);
}

/**
 * Returns what waits once `request` is picked for `side` of the entry numbered `id`, and that entry
 * as ready to go into the document where both its sides are then known. The entry keeps waiting,
 * with what it picked, until the document has taken it; the others keep their order and picks.
 * `hole` is what a value not picked yet may stand as in the document, an expression with nothing
 * picked, or `null` where the value must be picked first. Where no entry has that number, nothing
 * changes.
 */
export function pickSide(
  waiting: readonly WaitingEntry[],
  id: number,
  side: Side,
  request: ValueRequest,
  hole: ValueRequest | null,
): Picked {
  const entry = waiting.find((each) => each.id === id);
  if (entry === undefined) return { waiting, ready: null };
  const picked: WaitingEntry =
    side === 'key' ? { ...entry, key: request } : { ...entry, value: request };
  const after = waiting.map((each) => (each.id === id ? picked : each));
  const value = picked.value ?? hole;
  if (picked.key === null || value === null) return { waiting: after, ready: null };
  return { waiting: after, ready: { id, key: picked.key, value } };
}

/**
 * Returns a side picked on an entry that waits as the argument its control draws, so that the
 * pick stays shown until the entry goes into the document. A number and an expression are shown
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
    case 'flag':
      return { kind: 'flag', value: request.value };
    case 'choice':
      return { kind: 'choice', word: request.word };
    case 'dtype':
      return { kind: 'dtype', name: request.name };
    case 'duration':
      return { kind: 'duration', text: request.text };
    case 'pattern':
      return { kind: 'pattern', text: request.text };
    case 'timeZone':
      return { kind: 'timeZone', zone: request.zone };
    case 'table':
      return { kind: 'table', name: request.name };
    case 'path':
      return { kind: 'path', text: request.text };
    case 'expression':
    case 'integer':
    case 'float':
    case 'pairs':
    case 'many':
      return undefined;
    default:
      return request satisfies never;
  }
}
