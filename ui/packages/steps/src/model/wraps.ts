/**
 * @file Where a chain is put inside a function, decided from the place the list of methods was
 * opened at and what the engine reported of it. The list that adds a method after a piece is opened
 * at a place among the links of an expression: the chain so far is the start and the links before
 * that place, and wrapping it makes the function the start with that chain as its first value, the
 * links after the place carrying on after the function. Which functions may hold it, and why the
 * others may not, is the engine's to say: this asks it and only reads what it answers.
 */

import type { OfferPlaceView, PlaceRequest } from '@dageist/host';

import type { Path } from './doc';
import { START_SEGMENT, linkSegment, under } from './doc';
import { placeRequest } from './place';

/**
 * Returns the way to the last piece of the chain so far where a method would be added at `at`,
 * the place among the links of the expression at `path`: the link before that place, or the start
 * where it is the first. It is the place a wrap is made at, which the engine reads as the end of
 * the chain to put inside the function.
 */
export function wrapPlaceOf(path: Path, at: number): Path {
  return under(path, at === 0 ? START_SEGMENT : linkSegment(at - 1));
}

/**
 * Returns whether the chain so far has a value to put in a function where the engine reported
 * `place`. A place the engine did not report, one that has nothing yet and the middle of a
 * condition have none.
 */
export function holdsValue(place: OfferPlaceView | null): boolean {
  return place !== null && place.after.kind === 'value';
}

/** Returns what to ask the engine which functions may hold the chain at `place`, or `null` where there is none to ask. */
export function wrapRequest(place: OfferPlaceView | null): PlaceRequest | null {
  return place !== null && holdsValue(place) ? placeRequest(place) : null;
}
