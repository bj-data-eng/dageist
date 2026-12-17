/**
 * @file Reads what the host sends of the memory the machine and the engine worker use. See
 * `engineMemory` in the contract.
 */

import type { EngineMemoryView, MachineMemoryView, MemoryView } from './contract';
import type { Decode } from './decode';
import {
  DecodeError,
  ROOT,
  readCount,
  readProperty,
  readNullable,
  readRecord,
  readString,
} from './decode';

/** The most the machine can use of its memory, in percent. */
const WHOLE = 100;

const readPercent: Decode<number> = (value, path) => {
  const percent = readCount(value, path);
  if (percent > WHOLE) {
    throw new DecodeError(path, `must be 0 <= percent <= ${String(WHOLE)}, not ${String(percent)}`);
  }
  return percent;
};

const readMachine: Decode<MachineMemoryView> = readRecord(
  ['used', 'total', 'percent'],
  (fields, path) => ({
    used: readProperty(fields, path, 'used', readString),
    total: readProperty(fields, path, 'total', readString),
    percent: readProperty(fields, path, 'percent', readPercent),
  }),
);

const readEngine: Decode<EngineMemoryView> = readRecord(
  ['size', 'counted', 'limit'],
  (fields, path) => ({
    size: readProperty(fields, path, 'size', readNullable(readString)),
    counted: readProperty(fields, path, 'counted', readNullable(readString)),
    limit: readProperty(fields, path, 'limit', readNullable(readString)),
  }),
);

const readMemory: Decode<MemoryView> = readRecord(['machine', 'engine'], (fields, path) => ({
  machine: readProperty(fields, path, 'machine', readMachine),
  engine: readProperty(fields, path, 'engine', readNullable(readEngine)),
}));

/**
 * Reads what the host's `engine_memory` command sent.
 *
 * @throws {DecodeError} When it is not a reading of the memory, saying where and why.
 */
export function decodeMemory(value: unknown): MemoryView {
  return readMemory(value, ROOT);
}
