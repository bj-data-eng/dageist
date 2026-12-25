/**
 * @file Lays out the first values of a column or a list for a line.
 * The values are written by the engine; only their layout is the view's.
 */

import type { ArgumentView, ValuesView } from '@dageist/host';

/** What stands for a null, which the engine writes no string for. */
export const NULL_DASH = '—';

/** Returns the values as one line: each as the engine wrote it, a null as a dash, and an ellipsis where more follow. */
export function valuesLine(values: ValuesView): string {
  const shown = values.shown.map((value) => cellText(value)).join(', ');
  return values.more > 0 ? `${shown}, …` : shown;
}

/**
 * Returns the string of a cell of the rows: as the engine wrote it, or a dash for a null, which it
 * writes no string for.
 */
export function cellText(cell: string | null): string {
  return cell ?? NULL_DASH;
}

/**
 * How a numeric, string, Boolean, list, duration, pattern, path or time-zone literal is shown by
 * what the document holds there.
 */
export interface Shown {
  /** Whether it is drawn as a string, between quotation marks. */
  readonly isString: boolean;
  /** The words the engine shows it as. */
  readonly shown: string;
}

/** The words a Boolean is shown as, as the engine writes one: Python's. */
const BOOLEAN_WORDS = { true: 'True', false: 'False', none: 'None' } as const;

/** Returns the word a Boolean is shown as. */
export function booleanWord(value: boolean): string {
  return value ? BOOLEAN_WORDS.true : BOOLEAN_WORDS.false;
}

/** How many items of a list are shown before the rest are counted. */
export const LIST_ITEMS_SHOWN = 5;

/** The longest string of a list's item that is shown whole. */
const LIST_STRING_SHOWN = 24;

/** Returns the item of a list as one word, or `null` where it is not one a list literal holds. */
function itemWord(item: ArgumentView): string | null {
  switch (item.kind) {
    case 'integer':
    case 'float':
      return item.shown;
    case 'string': {
      const truncated =
        item.value.length > LIST_STRING_SHOWN
          ? `${item.value.slice(0, LIST_STRING_SHOWN)}…`
          : item.value;
      return `"${truncated}"`;
    }
    case 'boolean':
      return item.value === null ? BOOLEAN_WORDS.none : booleanWord(item.value);
    default:
      // A list holds numeric, string and Boolean literals, and no list or expression.
      return null;
  }
}

/**
 * Returns a list literal as one line in square brackets, each item as the engine wrote it, a string
 * between quotation marks, and, where more follow the first few, how many: `[1, 2, 3, 4, 5, … 2
 * more]`. It is `null` where an item is not a numeric, string or Boolean literal.
 */
function listLine(items: readonly ArgumentView[]): string | null {
  const words: string[] = [];
  for (const item of items) {
    const word = itemWord(item);
    if (word === null) return null;
    words.push(word);
  }
  const rest = words.length - LIST_ITEMS_SHOWN;
  const shown = words.slice(0, LIST_ITEMS_SHOWN);
  if (rest > 0) shown.push(`… ${String(rest)} more`);
  return `[${shown.join(', ')}]`;
}

/**
 * Returns how an argument that holds a literal is shown, or `null` where it holds none the editor
 * shows: no argument, a Boolean that is unset, a time zone that is `None`, a list that holds more
 * than numeric, string and Boolean literals, and a kind of argument that is not a literal. A
 * Boolean is its word, and a list its first values in brackets, in the colour of a value and not
 * of a string.
 */
export function shownOf(argument: ArgumentView | undefined): Shown | null {
  switch (argument?.kind) {
    case 'integer':
    case 'float':
      return { isString: false, shown: argument.shown };
    case 'string':
      return { isString: true, shown: argument.value };
    case 'boolean':
      return argument.value === null
        ? null
        : { isString: false, shown: booleanWord(argument.value) };
    case 'list': {
      const line = listLine(argument.items);
      return line === null ? null : { isString: false, shown: line };
    }
    case 'duration':
    case 'pattern':
    case 'path':
      return { isString: true, shown: argument.value };
    case 'field':
      return { isString: true, shown: argument.name };
    case 'timeZone':
      return argument.zone === null ? null : { isString: true, shown: argument.zone };
    default:
      return null;
  }
}
