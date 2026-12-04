import { describe, expect, it } from 'vitest';

import { HostError } from '@dageist/host';

import { failureOf, restartEngine } from './failure';

describe('what a window says of a failure', () => {
  it('offers to start the engine again when it stopped, and gives the host’s words', () => {
    const stopped = new HostError('graph', 'engineStopped', 'worker exited');

    expect(failureOf(stopped)).toEqual({
      summary: 'The engine stopped.',
      detail: 'graph: worker exited',
      retry: true,
    });
  });

  it('offers to start the engine again when it ran out of memory, and gives the host’s words', () => {
    const outOfMemory = new HostError('graph', 'engineOutOfMemory', 'worker ended');

    expect(failureOf(outOfMemory)).toEqual({
      summary: 'The engine ran out of memory.',
      detail: 'graph: worker ended',
      retry: true,
    });
  });

  it('says Polars panicked and offers nothing, since the next request meets a new engine', () => {
    const panicked = new HostError('graph', 'enginePanicked', 'Polars panicked: no way');

    expect(failureOf(panicked)).toEqual({
      summary: 'Polars panicked.',
      detail: 'graph: Polars panicked: no way',
      retry: false,
    });
  });

  it('offers nothing when the engine cannot be started, and gives the host’s words', () => {
    const unavailable = new HostError('graph', 'engineUnavailable', 'incompatible worker');

    expect(failureOf(unavailable)).toEqual({
      summary: 'The engine cannot be started.',
      detail: 'graph: incompatible worker',
      retry: false,
    });
  });

  it.each(['failed', 'stale', 'refused', 'unknownName'] as const)(
    'says only the host’s words for a failure of the kind %s, though they speak of the engine',
    (kind) => {
      const failure = new HostError('graph', kind, 'the engine stopped');

      expect(failureOf(failure)).toEqual({
        summary: 'graph: the engine stopped',
        detail: null,
        retry: false,
      });
    },
  );

  it('says what it can of a failure that is not the host’s', () => {
    expect(failureOf(new Error('the bridge is not running'))).toEqual({
      summary: 'the bridge is not running',
      detail: null,
      retry: false,
    });
    expect(failureOf('gone')).toEqual({ summary: 'gone', detail: null, retry: false });
  });
});

describe('asking the host to start the engine again', () => {
  it('gives nothing once the engine is ready', async () => {
    let asked = 0;
    const host = {
      retryEngine: async () => {
        asked += 1;
      },
    };

    await expect(restartEngine(host)).resolves.toBeNull();
    expect(asked).toBe(1);
  });

  it('gives what to draw of the failure when the engine stopped again', async () => {
    const host = {
      retryEngine: async () => {
        throw new HostError('retry_engine', 'engineStopped', 'worker exited');
      },
    };

    await expect(restartEngine(host)).resolves.toEqual({
      summary: 'The engine stopped.',
      detail: 'retry_engine: worker exited',
      retry: true,
    });
  });

  it('gives what to draw of the failure when the engine cannot be started', async () => {
    const host = {
      retryEngine: async () => {
        throw new HostError('retry_engine', 'engineUnavailable', 'incompatible worker');
      },
    };

    await expect(restartEngine(host)).resolves.toMatchObject({ retry: false });
  });
});
