import { describe, expect, it } from 'vitest';

import { DecodeError } from './decode';
import { decodeRetried } from './decode-engine';

// `retry_engine` answers `null` once the engine is ready, and a failure of the contract otherwise.

describe('what retry_engine answers', () => {
  it('is read when it is null, the answer of a ready engine', () => {
    expect(decodeRetried(null)).toBeNull();
  });

  it.each([
    ['an object', {}],
    ['an array', []],
    ['a string', 'ready'],
    ['a number', 0],
    ['a Boolean', true],
    ['undefined', undefined],
  ])('is refused when it is %s', (_, value) => {
    expect(() => {
      decodeRetried(value);
    }).toThrow(DecodeError);
  });

  it('is refused with the place and the reason', () => {
    expect(() => {
      decodeRetried({ ready: true });
    }).toThrow('$: must be null, the answer of a ready engine, not an object');
  });
});
