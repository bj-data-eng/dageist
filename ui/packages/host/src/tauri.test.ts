import { afterEach, describe, expect, it, vi } from 'vitest';

import { tauriHost } from './tauri';
import memoryFixture from '../fixtures/memory.json';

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

  it.each(['engineStopped', 'engineOutOfMemory', 'engineUnavailable', 'enginePanicked'] as const)(
    'rejects with the kind %s when the engine could not be started',
    async (kind) => {
      // Tauri rejects with whatever the command returned, which is not an Error.
      // oxlint-disable-next-line typescript/prefer-promise-reject-errors
      tauriAnswers(() => Promise.reject({ kind, message: 'engine restart failed: no worker' }));

      await expect(tauriHost()?.retryEngine()).rejects.toMatchObject({
        kind,
        message: 'retry_engine: engine restart failed: no worker',
      });
    },
  );
});

describe('the reading of the memory through Tauri', () => {
  it('invokes engine_memory with no arguments and decodes what the host wrote', async () => {
    const invoke = tauriAnswers(() => Promise.resolve(memoryFixture.holding));

    await expect(tauriHost()?.engineMemory()).resolves.toMatchObject({
      machine: { used: '9.5 GB', total: '16.0 GB', percent: 59 },
      engine: { size: '1.5 GB', counted: '1.2 GB', limit: '12.0 GB' },
    });

    expect(invoke).toHaveBeenCalledExactlyOnceWith('engine_memory', undefined);
  });

  it('refuses an answer that is not a reading of the memory', async () => {
    tauriAnswers(() => Promise.resolve({ machine: null, engine: null }));

    await expect(tauriHost()?.engineMemory()).rejects.toThrow('engine_memory: $.machine: must be');
  });
});
