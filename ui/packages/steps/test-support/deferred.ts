/**
 * @file Test support: a promise that the test settles itself, for an answer that is late, refused
 * or lost. It is not part of the package's front door.
 */

/** A promise settled from outside, so that a test decides in what order answers arrive. */
export interface Deferred<T> {
  readonly promise: Promise<T>;
  readonly resolve: (value: T) => void;
  readonly reject: (error: Error) => void;
}

/** Returns a promise that is settled by calling what it is returned with. */
export function deferred<T>(): Deferred<T> {
  const settle: Array<(value: T) => void> = [];
  const fail: Array<(error: Error) => void> = [];
  const promise = new Promise<T>((done, failed) => {
    settle.push(done);
    fail.push(failed);
  });
  return {
    promise,
    resolve: (value) => {
      settle[0]?.(value);
    },
    reject: (error) => {
      fail[0]?.(error);
    },
  };
}
