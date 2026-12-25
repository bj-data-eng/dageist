/**
 * @file Test support: reads `gallery.json`, which a test of the host writes: the document of each
 * transform of the gallery workspace, and how each of its steps ends. It is not something the host
 * sends, so it is not part of the package's front door. A document is read by the decoder the view
 * reads the host with, so that one the contract refuses is refused here, with its path.
 */

import type { DocumentView } from '../src/contract';
import type { Decode } from '../src/decode';
import { ROOT, readList, readProperty, readRecord, readString } from '../src/decode';
import { readDocument } from '../src/decode-document';

/** How a step of an example ends. */
export interface StepEnd {
  /** What the engine says of the step, such as `valid` or `refused`. */
  readonly outcome: string;
  /** What became of its rows, such as `counted` or `failed`. */
  readonly rows: string;
}

/** An example of the gallery. */
export interface ExampleDocument {
  readonly name: string;
  readonly document: DocumentView;
  readonly ends: readonly StepEnd[];
}

const readEnd: Decode<StepEnd> = readRecord(['outcome', 'rows'], (properties, path) => ({
  outcome: readProperty(properties, path, 'outcome', readString),
  rows: readProperty(properties, path, 'rows', readString),
}));

const readExample: Decode<ExampleDocument> = readRecord(
  ['name', 'document', 'ends'],
  (properties, path) => ({
    name: readProperty(properties, path, 'name', readString),
    document: readProperty(properties, path, 'document', readDocument),
    ends: readProperty(properties, path, 'ends', readList(readEnd)),
  }),
);

const readGallery: Decode<readonly ExampleDocument[]> = readRecord(
  ['inputs', 'documents'],
  (properties, path) => readProperty(properties, path, 'documents', readList(readExample)),
);

/**
 * Reads the examples of the gallery that the host wrote.
 *
 * @throws {DecodeError} When the value does not hold them, saying where and why.
 */
export function decodeGallery(value: unknown): readonly ExampleDocument[] {
  return readGallery(value, ROOT);
}
