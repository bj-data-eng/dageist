/**
 * @file Test support: reads `table-block-working-window.json` and `table-block-result.json`,
 * which the host's tests write from the block command: what was asked for and the
 * frame the host answered, as a hexadecimal string. It is not something the host
 * sends, so it is not part of the package's front door.
 */

import type { BlockRequest } from '../src/contract';
import type { Decode } from '../src/decode';
import {
  DecodeError,
  ROOT,
  readCount,
  readProperty,
  readList,
  readRecord,
  readString,
} from '../src/decode';

/** A request for a block and the frame the host answered it with. */
export interface BlockFixture {
  readonly request: BlockRequest;
  readonly frame: ArrayBuffer;
}

const readRequest: Decode<BlockRequest> = readRecord(
  ['offset', 'length', 'columns'],
  (properties, path) => ({
    offset: readProperty(properties, path, 'offset', readCount),
    length: readProperty(properties, path, 'length', readCount),
    columns: readProperty(properties, path, 'columns', readList(readString)),
  }),
);

/** The bytes that `text`, written in hexadecimal, stands for. */
export function bytesOfHex(text: string): ArrayBuffer {
  const pairs = text.match(/[0-9a-f]{2}/gu) ?? [];
  if (pairs.length * 2 !== text.length) throw new DecodeError(ROOT, 'is not hexadecimal text');
  return Uint8Array.from(pairs, (pair) => Number(`0x${pair}`)).buffer;
}

/** Reads a block fixture. */
export function readBlockFixture(value: unknown): BlockFixture {
  return readRecord(['request', 'frame'], (properties, path) => ({
    request: readProperty(properties, path, 'request', readRequest),
    frame: bytesOfHex(readProperty(properties, path, 'frame', readString)),
  }))(value, ROOT);
}
