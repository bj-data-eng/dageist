import { describe, expect, it } from 'vitest';

import { HostError } from '@dageist/host';

import { loadFailureOf, restartEngine } from './failure';

describe('what the canvas says when the host cannot give the graph', () => {
  it('says the engine stopped and offers to start it, with the host’s words', () => {
    expect(loadFailureOf(new HostError('graph', 'engineStopped', 'worker exited'))).toEqual({
      summary: 'The engine stopped.',
      detail: 'graph: worker exited',
      retry: true,
    });
  });

  it('says the engine ran out of memory and offers to start it, with the host’s words', () => {
    expect(loadFailureOf(new HostError('graph', 'engineOutOfMemory', 'worker ended'))).toEqual({
      summary: 'The engine ran out of memory.',
      detail: 'graph: worker ended',
      retry: true,
    });
  });

  it('says Polars panicked and offers nothing, since the next request meets a new engine', () => {
    expect(
      loadFailureOf(new HostError('graph', 'enginePanicked', 'Polars panicked: no way')),
    ).toEqual({
      summary: 'Polars panicked.',
      detail: 'graph: Polars panicked: no way',
      retry: false,
    });
  });

  it('says the engine cannot be started and offers nothing, with the host’s words', () => {
    expect(loadFailureOf(new HostError('graph', 'engineUnavailable', 'incompatible'))).toEqual({
      summary: 'The engine cannot be started.',
      detail: 'graph: incompatible',
      retry: false,
    });
  });

  it('says the host did not answer for any other failure, though its words speak of the engine', () => {
    expect(loadFailureOf(new HostError('graph', 'failed', 'the engine stopped'))).toEqual({
      summary: 'The host did not answer: graph: the engine stopped',
      detail: null,
      retry: false,
    });
    expect(loadFailureOf(new Error('the bridge is not running'))).toEqual({
      summary: 'The host did not answer: the bridge is not running',
      detail: null,
      retry: false,
    });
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
});
