import { describe, expect, it } from 'vitest';

import { DecodeError } from './decode';
import { decodeMemory } from './decode-memory';
import fixture from '../fixtures/memory.json';
import { replaced, withField, without } from '../test-support/tamper';

// The fixture holds what the host's `engine_memory` command answers for a worker that holds a
// table, one that has not answered, one with no limit, and no worker. The host's own test writes
// it from Rust.

function refusal(value: unknown): DecodeError {
  try {
    decodeMemory(value);
  } catch (error) {
    if (error instanceof DecodeError) return error;
    throw error;
  }
  throw new Error('the value was not refused');
}

describe('the memory the host reports', () => {
  it('is the machine and the worker, as the host wrote them', () => {
    expect(decodeMemory(fixture.holding)).toEqual({
      machine: { used: '9.5 GB', total: '16.0 GB', percent: 59 },
      engine: { size: '1.5 GB', counted: '1.2 GB', limit: '12.0 GB' },
    });
  });

  it('has no count of the engine when the worker did not answer at once', () => {
    expect(decodeMemory(fixture.busy).engine).toEqual({
      size: '2.0 GB',
      counted: null,
      limit: null,
    });
  });

  it('has no limit when the engine has none to stop at', () => {
    expect(decodeMemory(fixture.unlimited).engine).toEqual({
      size: '300.0 MB',
      counted: '256.0 MB',
      limit: null,
    });
  });

  it('has no worker while none is running', () => {
    expect(decodeMemory(fixture.stopped)).toEqual({
      machine: { used: '9.5 GB', total: '16.0 GB', percent: 59 },
      engine: null,
    });
  });

  it('is refused where a part is missing, of another kind, or one the contract lacks', () => {
    expect(refusal(without(fixture.holding, ['machine'], 'percent')).message).toBe(
      '$.machine: is missing the field "percent"',
    );
    expect(refusal(replaced(fixture.holding, ['machine', 'used'], 9)).message).toBe(
      '$.machine.used: must be a string, not a number',
    );
    expect(refusal(replaced(fixture.holding, ['engine', 'counted'], 12)).message).toBe(
      '$.engine.counted: must be a string, not a number',
    );
    expect(refusal(withField(fixture.holding, ['engine'], 'peak', '2.0 GB')).message).toBe(
      '$.engine: has the field "peak", which the contract lacks',
    );
    expect(refusal(without(fixture.stopped, [], 'engine')).message).toBe(
      '$: is missing the field "engine"',
    );
  });

  it.each([
    [101, '$.machine.percent: must be a percent from 0 to 100, not 101'],
    [-1, '$.machine.percent: must be a whole number from 0, not -1'],
    [59.5, '$.machine.percent: must be a whole number from 0, not 59.5'],
  ])('is refused when the machine uses %s percent', (percent, reason) => {
    expect(refusal(replaced(fixture.holding, ['machine', 'percent'], percent)).message).toBe(
      reason,
    );
  });
});
