import { describe, expect, it } from 'vitest';

import { ERROR_KINDS, HostError } from '@dageist/host';

import { mayPass } from './ask';

// A request is asked again when it failed for something that is not the engine's answer: the host
// was not there, or the engine stopped and can be started again. Any other failure the host gave
// is the same each time.

describe('which failures an offer, a fit or a reading is asked again after', () => {
  it('is asked again when the engine stopped', () => {
    expect(mayPass(new HostError('offers_at', 'engineStopped', 'the worker exited'))).toBe(true);
  });

  it('is asked again when the host was not there', () => {
    expect(mayPass(new Error('the bridge is not running'))).toBe(true);
    expect(mayPass('gone')).toBe(true);
  });

  it('is not asked again when the engine ran out of memory, which the same request would do again', () => {
    expect(mayPass(new HostError('offers_at', 'engineOutOfMemory', 'the worker ended'))).toBe(
      false,
    );
  });

  it('is not asked again when Polars panicked, which the same request would do again', () => {
    expect(mayPass(new HostError('offers_at', 'enginePanicked', 'Polars panicked'))).toBe(false);
  });

  it('is not asked again for any other kind of failure of the host', () => {
    const others = ERROR_KINDS.filter((kind) => kind !== 'engineStopped');

    expect(others).toContain('engineUnavailable');
    for (const kind of others) {
      expect(mayPass(new HostError('offers_at', kind, 'the host’s words')), kind).toBe(false);
    }
  });
});
