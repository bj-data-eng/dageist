/**
 * @file Reads what the host sends of the engine's own state. See `retryEngine`
 * in the contract.
 */

import { DecodeError, ROOT, kindOf } from './decode';

/**
 * Reads what the host's `retry_engine` command sent. The command answers `null` once the engine is
 * ready, and a failure otherwise, so anything else is not its answer.
 *
 * @throws {DecodeError} When it is not `null`, saying where and why.
 */
export function decodeRetried(value: unknown): null {
  if (value !== null) {
    throw new DecodeError(ROOT, `must be null, the answer of a ready engine, not ${kindOf(value)}`);
  }
  return value;
}
