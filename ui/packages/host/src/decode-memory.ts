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
  readField,
  readNullable,
  readRecord,
  readString,
} from './decode';

/** The most the machine can use of its memory, in whole percent. */
const WHOLE = 100;

const readPercent: Decode<number> = (value, path) => {
  const percent = readCount(value, path);
  if (percent > WHOLE) {
    throw new DecodeError(
      path,
      `must be a percent from 0 to ${String(WHOLE)}, not ${String(percent)}`,
    );
  }
  return percent;
};

const readMachine: Decode<MachineMemoryView> = readRecord(
  ['used', 'total', 'percent'],
  (fields, path) => ({
    used: readField(fields, path, 'used', readString),
    total: readField(fields, path, 'total', readString),
    percent: readField(fields, path, 'percent', readPercent),
  }),
);

const readEngine: Decode<EngineMemoryView> = readRecord(
  ['size', 'counted', 'limit'],
  (fields, path) => ({
    size: readField(fields, path, 'size', readNullable(readString)),
    counted: readField(fields, path, 'counted', readNullable(readString)),
    limit: readField(fields, path, 'limit', readNullable(readString)),
  }),
);

const readMemory: Decode<MemoryView> = readRecord(['machine', 'engine'], (fields, path) => ({
  machine: readField(fields, path, 'machine', readMachine),
  engine: readField(fields, path, 'engine', readNullable(readEngine)),
}));

/**
 * Reads what the host's `engine_memory` command sent.
 *
 * @throws {DecodeError} When it is not a reading of the memory, saying where and why.
 */
export function decodeMemory(value: unknown): MemoryView {
  return readMemory(value, ROOT);
}
