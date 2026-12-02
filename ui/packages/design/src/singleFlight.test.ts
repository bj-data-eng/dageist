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
    const act = singleFlight(
      async () => {
        runs += 1;
        await running.promise;
      },
      () => undefined,
    );

    const first = act();
    await act();
    await act();
    running.done();
    await first;

    expect(runs).toBe(1);
  });

  it('runs again for a call after it is over', async () => {
    let runs = 0;
    const act = singleFlight(
      async () => {
        runs += 1;
      },
      () => undefined,
    );

    await act();
    await act();

    expect(runs).toBe(2);
  });

  it('tells a run that failed to the one that asked, and runs again after it', async () => {
    const failures: unknown[] = [];
    let runs = 0;
    const act = singleFlight(
      async () => {
        runs += 1;
        await Promise.reject(new Error('the engine did not start'));
      },
      (error) => {
        failures.push(error);
      },
    );

    await act();
    await act();

    expect(runs).toBe(2);
    expect(failures.map(String)).toEqual([
      'Error: the engine did not start',
      'Error: the engine did not start',
    ]);
  });

  it('does not run a second call while the first is still waiting, whether it fails or not', async () => {
    const running = deferred();
    let runs = 0;
    const act = singleFlight(
      async () => {
        runs += 1;
        await running.promise;
        throw new Error('the engine did not start');
      },
      () => undefined,
    );

    const first = act();
    await act();
    running.done();
    await first;

    expect(runs).toBe(1);
  });
});
