import { describe, expect, it } from 'vitest';

import { singleFlight } from './singleFlight';

/** A promise settled from outside, so that a test decides when the action is over. */
function deferred(): { readonly promise: Promise<void>; readonly done: () => void } {
  const settle: Array<() => void> = [];
  const promise = new Promise<void>((resolve) => {
    settle.push(resolve);
  });
  return {
    promise,
    done: () => {
      settle[0]?.();
    },
  };
}

describe('an action that is asked for again while it runs', () => {
  it('runs once for any number of calls before it is over', async () => {
    const running = deferred();
    let runs = 0;
    const act = singleFlight(async () => {
      runs += 1;
      await running.promise;
    });

    act();
    act();
    act();
    running.done();
    await running.promise;

    expect(runs).toBe(1);
  });

  it('runs again for a call after it is over', async () => {
    let runs = 0;
    const gates = [deferred(), deferred()];
    const act = singleFlight(async () => {
      const gate = gates[runs];
      runs += 1;
      await gate?.promise;
    });

    act();
    gates[0]?.done();
    await gates[0]?.promise;
    // The action settles on a later turn than the gate it waited for.
    await Promise.resolve();
    await Promise.resolve();
    act();

    expect(runs).toBe(2);
    gates[1]?.done();
  });
});
