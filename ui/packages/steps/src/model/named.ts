/**
 * @file The named expressions of a step: the new columns of an `Add column` step, and the named keys
 * and the named aggregates of a step that groups. What is decided here is what each is called in
 * the lists, the name a new one begins with and the edit that puts it among the others.
 */

import type { ArgumentView, CallView, EditRequest, ValueRequest } from '@dageist/host';

import type { Path } from './doc';
import { HOLE } from './requests';

/** One named expression, as the document holds it. */
export interface NamedEntry {
  /** What it is named, which is empty where no name is typed. */
  readonly name: string;
  readonly value: ArgumentView;
}

/** Returns the named expressions that `argument` holds, in their order. */
export function namedEntries(argument: ArgumentView | undefined): readonly NamedEntry[] {
  if (argument?.kind !== 'pairs') return [];
  return argument.pairs.map(({ key, value }) => ({
    name: key.kind === 'columns' ? (key.names[0] ?? '') : '',
    value,
  }));
}

/**
 * Returns what each of `entries` is called in a list: its name, or `noun` with its index, counted
 * from 1, where no name is typed.
 */
export function calledBy(entries: readonly NamedEntry[], noun: string): readonly string[] {
  return entries.map(({ name }, at) => (name.trim() === '' ? `${noun} ${String(at + 1)}` : name));
}

/** Returns the names that the named expressions of `calls` have, whichever parameter holds them. */
export function namesGiven(calls: readonly CallView[]): readonly string[] {
  return calls.flatMap((call) =>
    call.arguments.flatMap(({ value }) => namedEntries(value).map(({ name }) => name)),
  );
}

/**
 * Returns the name a new expression begins with: `base`, or `base` with the first number from 2
 * that makes a name that is not `taken`. The document can hold a name twice, and the engine then
 * refuses the step.
 */
export function freeName(base: string, taken: Iterable<string>): string {
  const names = new Set(taken);
  if (!names.has(base)) return base;
  let number = 2;
  while (names.has(`${base}_${String(number)}`)) number += 1;
  return `${base}_${String(number)}`;
}

/** The ways to make the edits that put a named expression in a step. */
export interface InsertsNamed {
  readonly setArgument: (path: Path, value: ValueRequest) => EditRequest;
  readonly insertPair: (
    path: Path,
    at: number,
    key: ValueRequest,
    value: ValueRequest,
  ) => EditRequest;
}

/**
 * Returns the edit that puts an expression named `name`, with no value picked yet, at the index `at`
 * of those that `argument` holds. Where the step does not hold the argument at `path` yet, the edit
 * makes it.
 */
export function insertNamed(
  make: InsertsNamed,
  path: Path,
  argument: ArgumentView | undefined,
  at: number,
  name: string,
): EditRequest {
  const key: ValueRequest = { kind: 'columns', names: [name] };
  return argument === undefined
    ? make.setArgument(path, { kind: 'pairs', pairs: [{ key, value: HOLE }] })
    : make.insertPair(path, at, key, HOLE);
}
