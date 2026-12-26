/** @file How many of something there are, in words. */

/** Returns `count` with the word `one`, or its plural in `s` where there is not exactly one. */
export function countedWords(count: number, one: string): string {
  return `${String(count)} ${count === 1 ? one : `${one}s`}`;
}
