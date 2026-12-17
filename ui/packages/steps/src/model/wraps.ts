/**
 * @file Where an expression is put inside a function, decided from the index the list of methods
 * was opened at and what the engine reported of it. The list that adds a method after a part is
 * opened at an index among the methods of an expression: the expression so far is what it begins
 * with and the methods before that index, and wrapping it makes the function the first call with
 * that expression as its first value, the methods after the index carrying on after the function.
 * Which functions may hold it, and why the others may not, is the engine's to say: this asks it
 * and only reads what it answers.
 */

import type { InsertionPointView, InsertionPointRequest } from '@dageist/host';

import type { Path } from './doc';
import { START_SEGMENT, methodSegment, under } from './doc';
import { insertionPointRequest } from './insertionPoint';

/**
 * Returns the way to the last part of the expression so far where a method would be added at `at`,
 * the index among the methods of the expression at `path`: the method before that index, or what
 * the expression begins with where it is the first. It is the location a wrap is made at, which
 * the engine reads as the end of the expression to put inside the function.
 */
export function wrapPathOf(path: Path, at: number): Path {
  return under(path, at === 0 ? START_SEGMENT : methodSegment(at - 1));
}

/**
 * Returns whether the expression so far has a value to put in a function where the engine reported
 * `insertionPoint`. A position the engine did not report, one that has no value yet and the middle of a
 * condition have none.
 */
export function holdsValue(insertionPoint: InsertionPointView | null): boolean {
  return insertionPoint !== null && insertionPoint.after.kind === 'value';
}

/**
 * Returns what to ask the engine which functions may hold the expression at `insertionPoint`, or `null`
 * where there is none to ask.
 */
export function wrapRequest(
  insertionPoint: InsertionPointView | null,
): InsertionPointRequest | null {
  return insertionPoint !== null && holdsValue(insertionPoint)
    ? insertionPointRequest(insertionPoint)
    : null;
}
