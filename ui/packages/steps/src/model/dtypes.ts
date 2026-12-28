/**
 * @file The dtypes a document can name: what each is called, how it is written with its parameters,
 * and what a pick from the list of dtypes makes of the dtype that is held. The engine lists the
 * dtypes, each with the parameters a list sets, and checks what is made of them.
 */

import type { DtypeView, TimeUnitView } from '@dageist/host';

/** What each unit counts, as the list of units says it. */
export const TIME_UNIT_NOTES: Readonly<Record<TimeUnitView, string>> = {
  ns: 'nanoseconds',
  us: 'microseconds',
  ms: 'milliseconds',
};

/** Returns the name of `dtype` without its parameters. */
export function dtypeName(dtype: DtypeView): string {
  switch (dtype.kind) {
    case 'simple':
      return dtype.name;
    case 'datetime':
      return 'Datetime';
    case 'duration':
      return 'Duration';
    case 'enum':
      return 'Enum';
    case 'list':
      return 'List';
    default:
      return dtype satisfies never;
  }
}

/** Returns `dtype` as Python writes it, with its parameters by position. */
export function dtypeText(dtype: DtypeView): string {
  const name = dtypeName(dtype);
  switch (dtype.kind) {
    case 'simple':
      return name;
    case 'datetime': {
      const zone = dtype.timeZone === null ? 'None' : `"${dtype.timeZone}"`;
      return `${name}("${dtype.timeUnit}", ${zone})`;
    }
    case 'duration':
      return `${name}("${dtype.timeUnit}")`;
    case 'enum':
      return `${name}([${dtype.categories.map((category) => JSON.stringify(category)).join(', ')}])`;
    case 'list':
      return `${name}(${dtypeText(dtype.inner)})`;
    default:
      return dtype satisfies never;
  }
}

/**
 * Returns what a pick of `listed` makes of `held`: the dtype that is held keeps its parameters where
 * its own name is picked, a list is made of the dtype that is held, and any other is as it is listed.
 */
export function pickedDtype(listed: DtypeView, held: DtypeView | null): DtypeView {
  if (held === null) return listed;
  if (dtypeName(held) === dtypeName(listed)) return held;
  return listed.kind === 'list' ? { kind: 'list', inner: held } : listed;
}
