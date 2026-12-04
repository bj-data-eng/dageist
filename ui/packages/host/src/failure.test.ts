import { afterEach, describe, expect, it, vi } from 'vitest';

import { bridgeHost } from './bridge';
import {
  HostError,
  decodeFailure,
  engineFailureOf,
  engineStateOf,
  isUnreadableAnswer,
  restartEngine,
} from './failure';
import { tauriHost } from './tauri';

// The host rejects a failed command with its kind beside its message. The view decides on the
// kind, so both hosts hand it over the same way, whatever carries the failure.

const KINDS = [
  'noSuchStep',
  'notRun',
  'refused',
  'limit',
  'stale',
  'failed',
  'engineStopped',
  'engineOutOfMemory',
  'enginePanicked',
  'engineUnavailable',
] as const;

function jsonResponse(value: unknown, status = 200): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

/** Makes the bridge answer every command with `answer`. */
function bridgeAnswers(answer: () => Response): void {
  vi.stubGlobal(
    'fetch',
    vi.fn(() => Promise.resolve(answer())),
  );
}

/** Makes `window.__TAURI__` reject every command with `reason`. */
function tauriRejects(reason: unknown): void {
  vi.stubGlobal('window', {
    __TAURI__: {
      // Tauri rejects with whatever the command returned, which is not an Error.
      // oxlint-disable-next-line typescript/prefer-promise-reject-errors
      core: { invoke: vi.fn(() => Promise.reject(reason)) },
      event: { emit: vi.fn(), listen: vi.fn() },
    },
  });
}

/** What a promise rejected with. */
async function rejection(promise: Promise<unknown>): Promise<unknown> {
  return promise.then(
    () => {
      throw new Error('the command was expected to fail');
    },
    (error: unknown) => error,
  );
}

afterEach(() => {
  vi.unstubAllGlobals();
});

it('decodes an engineStopped failure with its original message', () => {
  const failure = { kind: 'engineStopped', message: 'the worker stopped' };

  expect(decodeFailure(failure)).toEqual(failure);
});

it('decodes an engineOutOfMemory failure with its original message', () => {
  const failure = { kind: 'engineOutOfMemory', message: 'the worker ran out of memory and ended' };

  expect(decodeFailure(failure)).toEqual(failure);
});

it('decodes an enginePanicked failure with its original message', () => {
  const failure = {
    kind: 'enginePanicked',
    message: 'running the document: Polars panicked: cannot get ref Float64 from Boolean',
  };

  expect(decodeFailure(failure)).toEqual(failure);
});

it('decodes an engineUnavailable failure with its original message', () => {
  const failure = { kind: 'engineUnavailable', message: 'incompatible worker catalogue or wire' };

  expect(decodeFailure(failure)).toEqual(failure);
});

describe('what a failure says of the engine', () => {
  it('is stopped for the kind engineStopped and unavailable for engineUnavailable', () => {
    expect(engineStateOf(new HostError('graph', 'engineStopped', 'the worker exited'))).toBe(
      'stopped',
    );
    expect(engineStateOf(new HostError('graph', 'engineUnavailable', 'incompatible'))).toBe(
      'unavailable',
    );
  });

  it('is outOfMemory for the kind engineOutOfMemory', () => {
    expect(engineStateOf(new HostError('graph', 'engineOutOfMemory', 'the worker ended'))).toBe(
      'outOfMemory',
    );
  });

  it('is panicked for the kind enginePanicked', () => {
    expect(engineStateOf(new HostError('graph', 'enginePanicked', 'Polars panicked'))).toBe(
      'panicked',
    );
  });

  it.each(['noSuchStep', 'notRun', 'refused', 'limit', 'stale', 'unknownName', 'failed'] as const)(
    'is nothing for the kind %s, whatever its words say',
    (kind) => {
      expect(engineStateOf(new HostError('graph', kind, 'the engine stopped'))).toBeNull();
    },
  );

  it("is nothing for a failure that is not the host's, whatever its words say", () => {
    expect(engineStateOf(new Error('graph: the engine stopped'))).toBeNull();
    expect(engineStateOf('engineStopped')).toBeNull();
    expect(engineStateOf({ kind: 'engineStopped', message: 'stopped' })).toBeNull();
  });
});

describe('what a window may do about a failure of the engine', () => {
  it('is to retry a stopped engine, with the host’s words', () => {
    expect(engineFailureOf(new HostError('graph', 'engineStopped', 'worker exited'))).toEqual({
      state: 'stopped',
      detail: 'graph: worker exited',
      retry: true,
    });
  });

  it('is to retry an engine that ran out of memory, with the host’s words', () => {
    expect(engineFailureOf(new HostError('graph', 'engineOutOfMemory', 'worker ended'))).toEqual({
      state: 'outOfMemory',
      detail: 'graph: worker ended',
      retry: true,
    });
  });

  it('is nothing to retry for a panic of Polars, whose engine was replaced, with the host’s words', () => {
    expect(
      engineFailureOf(new HostError('graph', 'enginePanicked', 'Polars panicked: no way')),
    ).toEqual({
      state: 'panicked',
      detail: 'graph: Polars panicked: no way',
      retry: false,
    });
  });

  it('is nothing for an engine that cannot be started, with the host’s words', () => {
    expect(engineFailureOf(new HostError('graph', 'engineUnavailable', 'incompatible'))).toEqual({
      state: 'unavailable',
      detail: 'graph: incompatible',
      retry: false,
    });
  });

  it('is nothing at all for a failure that does not speak of the engine', () => {
    expect(engineFailureOf(new HostError('graph', 'failed', 'the engine stopped'))).toBeNull();
    expect(engineFailureOf(new Error('the engine stopped'))).toBeNull();
  });
});

describe('asking the host to start the engine again', () => {
  it('says the engine is ready once the host answers', async () => {
    let asked = 0;
    const host = {
      retryEngine: async () => {
        asked += 1;
      },
    };

    await expect(restartEngine(host)).resolves.toEqual({ ready: true });
    expect(asked).toBe(1);
  });

  it('gives what the host rejected with when the engine could not be started', async () => {
    const error = new HostError('retry_engine', 'engineUnavailable', 'incompatible');
    const host = {
      retryEngine: async () => {
        throw error;
      },
    };

    await expect(restartEngine(host)).resolves.toEqual({ ready: false, error });
  });
});

describe.each(KINDS)('a command that fails with the kind %s', (kind) => {
  it('rejects through the bridge with that kind and the message, under its name', async () => {
    bridgeAnswers(() => jsonResponse({ kind, message: 'the reason' }, 422));

    const error = await rejection(bridgeHost().rowsAfterStep('document-timing', 1, 'a', 5));

    expect(error).toBeInstanceOf(Error);
    expect(error).toMatchObject({
      kind,
      message: 'rows_after_step: the reason',
    });
  });

  it('rejects through Tauri with that kind and the message, under its name', async () => {
    tauriRejects({ kind, message: 'the reason' });
    const host = tauriHost();

    const error = await rejection(
      host?.rowsAfterStep('document-timing', 1, 'a', 5) ?? Promise.resolve(),
    );

    expect(error).toBeInstanceOf(Error);
    expect(error).toMatchObject({
      kind,
      message: 'rows_after_step: the reason',
    });
  });
});

describe('a failure whose kind is not one the contract names', () => {
  it('is a failed command through the bridge, and says what was wrong with it', async () => {
    bridgeAnswers(() => jsonResponse({ kind: 'exploded', message: 'the reason' }, 422));

    const error = await rejection(bridgeHost().rowsAfterStep('document-timing', 1, 'a', 5));

    expect(error).toMatchObject({ kind: 'failed' });
    expect(String(error instanceof Error ? error.message : error)).toContain('exploded');
  });

  it('is a failed command through Tauri, and says what was wrong with it', async () => {
    tauriRejects({ kind: 'exploded', message: 'the reason' });

    const error = await rejection(
      tauriHost()?.rowsAfterStep('document-timing', 1, 'a', 5) ?? Promise.resolve(),
    );

    expect(error).toMatchObject({ kind: 'failed' });
    expect(String(error instanceof Error ? error.message : error)).toContain('exploded');
  });
});

describe('a failure that Tauri words itself', () => {
  it('is a failed command that keeps its text', async () => {
    tauriRejects('invalid args `limit` for command `rows_after_step`');

    const error = await rejection(
      tauriHost()?.rowsAfterStep('document-timing', 1, 'a', 5) ?? Promise.resolve(),
    );

    expect(error).toMatchObject({
      kind: 'failed',
      message: 'rows_after_step: invalid args `limit` for command `rows_after_step`',
    });
  });
});

describe('an answer the view could not read', () => {
  const unreadable = { machine: null, engine: null };

  it('is told from a command that failed, through the bridge', async () => {
    bridgeAnswers(() => jsonResponse(unreadable));
    expect(isUnreadableAnswer(await rejection(bridgeHost().engineMemory()))).toBe(true);

    bridgeAnswers(() => jsonResponse({ kind: 'failed', message: 'the host failed' }, 500));
    expect(isUnreadableAnswer(await rejection(bridgeHost().engineMemory()))).toBe(false);
  });

  it('is told from a command that failed, through Tauri', async () => {
    vi.stubGlobal('window', {
      __TAURI__: {
        core: { invoke: vi.fn(() => Promise.resolve(unreadable)) },
        event: { emit: vi.fn(), listen: vi.fn() },
      },
    });
    const host = tauriHost();
    expect(isUnreadableAnswer(await rejection(host?.engineMemory() ?? Promise.resolve()))).toBe(
      true,
    );

    tauriRejects({ kind: 'failed', message: 'the host failed' });
    const failing = tauriHost();
    expect(isUnreadableAnswer(await rejection(failing?.engineMemory() ?? Promise.resolve()))).toBe(
      false,
    );
  });

  it('is nothing of what is not an error of a command', () => {
    expect(isUnreadableAnswer('unreadable')).toBe(false);
    expect(isUnreadableAnswer(new Error('unreadable'))).toBe(false);
  });
});
