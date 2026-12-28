/** @file Reads a dtype by its parts, which a document holds and the catalogue lists. See `DtypeView` in the contract. */

import type { DtypeView } from './contract';
import { TIME_UNITS } from './contract';
import type { Decode } from './decode';
import { readList, readNullable, readProperty, readString, readTagged, readWord } from './decode';

/** The reader of dtypes by their kind, built the first time one is read. */
let dtypeReader: Decode<DtypeView> | null = null;

/** Reads a dtype. A list holds a dtype, so this is a function and not a table. */
export function readDtype(value: unknown, path: string): DtypeView {
  dtypeReader ??= readTagged<DtypeView>('kind', {
    simple: {
      properties: ['name'],
      read: (properties, at) => ({
        kind: 'simple',
        name: readProperty(properties, at, 'name', readString),
      }),
    },
    datetime: {
      properties: ['timeUnit', 'timeZone'],
      read: (properties, at) => ({
        kind: 'datetime',
        timeUnit: readProperty(properties, at, 'timeUnit', readWord(TIME_UNITS)),
        timeZone: readProperty(properties, at, 'timeZone', readNullable(readString)),
      }),
    },
    duration: {
      properties: ['timeUnit'],
      read: (properties, at) => ({
        kind: 'duration',
        timeUnit: readProperty(properties, at, 'timeUnit', readWord(TIME_UNITS)),
      }),
    },
    enum: {
      properties: ['categories'],
      read: (properties, at) => ({
        kind: 'enum',
        categories: readProperty(properties, at, 'categories', readList(readString)),
      }),
    },
    list: {
      properties: ['inner'],
      read: (properties, at) => ({
        kind: 'list',
        inner: readProperty(properties, at, 'inner', readDtype),
      }),
    },
  });
  return dtypeReader(value, path);
}
