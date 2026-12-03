import { afterEach, describe, expect, it, vi } from 'vitest';

import { tauriHost } from './tauri';

/** Makes `window.__TAURI__` answer every command with `answer`, and records the commands. */
function tauriAnswers(answer: () => Promise<unknown>): ReturnType<typeof vi.fn> {
  const invoke = vi.fn(answer);
  vi.stubGlobal('window', {
    __TAURI__: { core: { invoke }, event: { emit: vi.fn(), listen: vi.fn() } },
  });
  return invoke;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('the retry of the engine through Tauri', () => {
  it('invokes retry_engine with no arguments and resolves when the engine answers null', async () => {
    const invoke = tauriAnswers(() => Promise.resolve(null));

    await expect(tauriHost()?.retryEngine()).resolves.toBeUndefined();

    expect(invoke).toHaveBeenCalledExactlyOnceWith('retry_engine', undefined);
  });

  it('refuses an answer that is not the null of a ready engine', async () => {
    tauriAnswers(() => Promise.resolve('ready'));

    await expect(tauriHost()?.retryEngine()).rejects.toThrow('retry_engine: $: must be null');
  });

  it.each(['engineStopped', 'engineOutOfMemory', 'engineUnavailable'] as const)(
    'rejects with the kind %s when the engine could not be started',
    async (kind) => {
      // Tauri rejects with whatever the command returned, which is not an Error.
      // oxlint-disable-next-line typescript/prefer-promise-reject-errors
      tauriAnswers(() => Promise.reject({ kind, message: 'retrying the engine: no worker' }));

      await expect(tauriHost()?.retryEngine()).rejects.toMatchObject({
        kind,
        message: 'retry_engine: retrying the engine: no worker',
      });
    },
  );
});
