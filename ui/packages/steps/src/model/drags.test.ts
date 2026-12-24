import { describe, expect, it } from 'vitest';

import { deferred } from '../../test-support/deferred';
import type { Drags, Drop } from './drags';
import { createDrags } from './drags';

/** The index a thing was picked up from and the index it was put down at. */
type Move = readonly [from: number, to: number];

/** The revision of the document a list draws. */
const DRAWN = 1;

/** The answer to a move, which is given when the test says so. */
interface Answer {
  readonly promise: Promise<boolean>;
  readonly give: (inPlace: boolean) => Promise<void>;
  readonly lose: () => Promise<void>;
}

function answer(): Answer {
  const { promise, resolve, reject } = deferred<boolean>();
  // The list is told in the microtask after the answer.
  const told = async (): Promise<void> => {
    await promise.catch(() => false);
    await Promise.resolve();
  };
  return {
    promise,
    give: async (inPlace) => {
      resolve(inPlace);
      await told();
    },
    lose: async () => {
      reject(new Error('no answer'));
      await told();
    },
  };
}

/** The drags of a list, with a count of how often it was drawn again. */
function drags(): { readonly list: Drags<Move>; readonly redrawn: () => number } {
  let count = 0;
  const list = createDrags<Move>(() => {
    count += 1;
  });
  return { list, redrawn: () => count };
}

/** A drop that writes down what it was given and is answered by `promise`. */
function recorded(made: Move[], promise: Promise<boolean>): Drop<Move> {
  return (dropped) => {
    made.push(dropped);
    return promise;
  };
}

describe('a drag of a list whose last move has no answer', () => {
  it('does not begin, and its drop makes no edit', async () => {
    const { list } = drags();
    const first = answer();
    const made: Move[] = [];
    list.begin(DRAWN, recorded(made, first.promise));
    list.end(DRAWN, [2, 0]);

    expect(list.begin(DRAWN, recorded(made, first.promise))).toBe(false);
    list.end(DRAWN, [0, 1]);

    expect(made).toEqual([[2, 0]]);
    await first.give(true);
  });

  it.each([
    ['made', async (first: Answer) => first.give(true)],
    ['refused', async (first: Answer) => first.give(false)],
    ['lost', async (first: Answer) => first.lose()],
  ])('begins once the move is %s', async (_, settle) => {
    const { list } = drags();
    const first = answer();
    list.begin(DRAWN, () => first.promise);
    list.end(DRAWN, [2, 0]);

    await settle(first);

    expect(list.begin(DRAWN, () => null)).toBe(true);
  });
});

describe('a drop', () => {
  it('is made on what was drawn when its drag began', () => {
    const { list } = drags();
    const begun: Move[] = [];
    list.begin(DRAWN, recorded(begun, Promise.resolve(true)));

    list.end(DRAWN, [1, 2]);
    // Nothing more is put down: the drag has ended.
    list.end(DRAWN, [0, 2]);

    expect(begun).toEqual([[1, 2]]);
  });

  it('makes no edit where the thing was put back, and the next drag begins', () => {
    const { list, redrawn } = drags();
    const made: Move[] = [];
    list.begin(DRAWN, recorded(made, Promise.resolve(true)));

    list.end(DRAWN, null);

    expect(made).toEqual([]);
    expect(list.begin(DRAWN, () => null)).toBe(true);
    expect(redrawn()).toBe(0);
  });
});

describe('a drag that puts nothing down', () => {
  it('has the things drawn again where another document has been drawn since it began', () => {
    const { list, redrawn } = drags();
    list.begin(DRAWN, () => null);

    list.end(DRAWN + 1, null);

    expect(redrawn()).toBe(1);
    expect(list.begin(DRAWN, () => null)).toBe(true);
  });

  it('leaves the things as they are where the same document is drawn', () => {
    const { list, redrawn } = drags();
    list.begin(DRAWN, () => null);

    list.end(DRAWN, null);

    expect(redrawn()).toBe(0);
  });
});

describe('the things of a list after a drop', () => {
  it('are drawn again where they do not stand where they are drawn', async () => {
    const { list, redrawn } = drags();
    const refused = answer();
    list.begin(DRAWN, () => refused.promise);
    list.end(DRAWN, [2, 0]);
    expect(redrawn()).toBe(0);

    await refused.give(false);

    expect(redrawn()).toBe(1);
  });

  it('are drawn again where the answer is lost', async () => {
    const { list, redrawn } = drags();
    const lost = answer();
    list.begin(DRAWN, () => lost.promise);
    list.end(DRAWN, [2, 0]);

    await lost.lose();

    expect(redrawn()).toBe(1);
  });

  it('are drawn again where the drop makes no edit', async () => {
    const { list, redrawn } = drags();
    list.begin(DRAWN, () => null);
    list.end(DRAWN, [0, 5]);

    await Promise.resolve();
    await Promise.resolve();

    expect(redrawn()).toBe(1);
  });

  it('are left as they are where they stand where they are drawn', async () => {
    const { list, redrawn } = drags();
    const made = answer();
    list.begin(DRAWN, () => made.promise);
    list.end(DRAWN, [2, 0]);

    await made.give(true);

    expect(redrawn()).toBe(0);
  });
});
