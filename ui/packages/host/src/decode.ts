/**
 * @file The readers every decoder is made of. The host sends JSON, which
 * TypeScript can only call `unknown`. A decoder checks the value against the
 * contract and returns it typed, or refuses it with the path and the reason,
 * so a change of shape on the host's side fails where it is read and not
 * somewhere far from it.
 *
 * Objects are closed: an object with a key the contract lacks, or without
 * one it has, is refused, as is a tag that is not one of the contract's.
 */

/** A value that does not have the shape the contract names, and where. */
export class DecodeError extends Error {
  /**
   * @param path Where in the value, written as `$.steps[2].outcome`.
   * @param problem What is wrong there.
   */
  constructor(
    readonly path: string,
    readonly problem: string,
  ) {
    super(`${path}: ${problem}`);
    this.name = 'DecodeError';
  }
}

/** Reads `value`, found at `path`, as a `T`, or refuses it with a `DecodeError`. */
export type Decode<T> = (value: unknown, path: string) => T;

/** The properties of a JSON object, each one still unread. */
export type Properties = Readonly<Record<string, unknown>>;

/** The path of the whole value. */
export const ROOT = '$';

/** The path of the property `name` of the object at `path`. */
export function propertyPath(path: string, name: string): string {
  return `${path}.${name}`;
}

/** The path of the item `index` of the list at `path`. */
export function itemPath(path: string, index: number): string {
  return `${path}[${String(index)}]`;
}

function isObject(value: unknown): value is Properties {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isList(value: unknown): value is readonly unknown[] {
  return Array.isArray(value);
}

/** What `value` is in JSON, as a phrase for a reason. */
export function kindOf(value: unknown): string {
  if (value === null) return 'null';
  if (isList(value)) return 'an array';
  switch (typeof value) {
    case 'string':
      return 'a string';
    case 'number':
      return 'a number';
    case 'boolean':
      return 'a Boolean';
    case 'object':
      return 'an object';
    default:
      return typeof value;
  }
}

function refuseShape(path: string, expected: string, value: unknown): never {
  throw new DecodeError(path, `must be ${expected}, not ${kindOf(value)}`);
}

/** Reads a string. */
export const readString: Decode<string> = (value, path) => {
  if (typeof value !== 'string') return refuseShape(path, 'a string', value);
  return value;
};

/** Reads a Boolean. */
export const readBoolean: Decode<boolean> = (value, path) => {
  if (typeof value !== 'boolean') return refuseShape(path, 'a Boolean', value);
  return value;
};

/** Reads a finite number. */
export const readNumber: Decode<number> = (value, path) => {
  if (typeof value !== 'number') return refuseShape(path, 'a number', value);
  if (!Number.isFinite(value)) throw new DecodeError(path, 'must be a finite number');
  return value;
};

/** Reads a non-negative integer, as a count or a position is. */
export const readCount: Decode<number> = (value, path) => {
  if (typeof value !== 'number') return refuseShape(path, 'an integer', value);
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new DecodeError(path, `must be a non-negative integer, not ${String(value)}`);
  }
  return value;
};

/** Reads an integer that may be negative. */
export const readInteger: Decode<number> = (value, path) => {
  if (typeof value !== 'number') return refuseShape(path, 'an integer', value);
  if (!Number.isSafeInteger(value)) {
    throw new DecodeError(path, `must be an integer, not ${String(value)}`);
  }
  return value;
};

/** Reads a list, each of whose items `each` reads. */
export function readList<T>(each: Decode<T>): Decode<readonly T[]> {
  return (value, path) => {
    if (!isList(value)) return refuseShape(path, 'an array', value);
    return value.map((item, index) => each(item, itemPath(path, index)));
  };
}

/** Reads `null`, or what `each` reads. */
export function readNullable<T>(each: Decode<T>): Decode<T | null> {
  return (value, path) => (value === null ? null : each(value, path));
}

/** Reads one of `words`. */
export function readWord<W extends string>(words: readonly W[]): Decode<W> {
  return (value, path) => {
    const string = readString(value, path);
    const found = words.find((word) => word === string);
    if (found === undefined) {
      throw new DecodeError(
        path,
        `must be one of ${words.map((word) => JSON.stringify(word)).join(', ')}, not ${JSON.stringify(string)}`,
      );
    }
    return found;
  };
}

/** Reads an object that has exactly the properties `names`. */
export function readProperties(value: unknown, path: string, names: readonly string[]): Properties {
  if (!isObject(value)) return refuseShape(path, 'an object', value);
  for (const name of names) {
    if (!Object.hasOwn(value, name)) {
      throw new DecodeError(path, `is missing the key ${JSON.stringify(name)}`);
    }
  }
  for (const name of Object.keys(value)) {
    if (!names.includes(name)) {
      throw new DecodeError(path, `has the key ${JSON.stringify(name)}, which the contract lacks`);
    }
  }
  return value;
}

/** Reads the property `name` of `properties`, found under `path`, with `each`. */
export function readProperty<T>(
  properties: Properties,
  path: string,
  name: string,
  each: Decode<T>,
): T {
  return each(properties[name], propertyPath(path, name));
}

/** One way an object tagged with a word can be, and how it is read. */
export interface Variant<T> {
  /** The properties it has besides the tag. */
  readonly properties: readonly string[];
  /** Reads it, once its properties are known to be exactly those. */
  readonly read: (properties: Properties, path: string) => T;
}

/**
 * Reads an object whose property `tag` names which of `variants` it is, and
 * which then has exactly that variant's properties.
 */
export function readTagged<T>(
  tag: string,
  variants: Readonly<Record<string, Variant<T>>>,
): Decode<T> {
  const names = Object.keys(variants);
  return (value, path) => {
    if (!isObject(value)) return refuseShape(path, 'an object', value);
    if (!Object.hasOwn(value, tag)) {
      throw new DecodeError(path, `is missing the key ${JSON.stringify(tag)}`);
    }
    const word = readWord(names)(value[tag], propertyPath(path, tag));
    const variant = variants[word];
    if (variant === undefined) {
      throw new DecodeError(path, `has no variant ${JSON.stringify(word)}`);
    }
    return variant.read(readProperties(value, path, [tag, ...variant.properties]), path);
  };
}

/** Reads an object that has exactly the properties `names`, with `read`. */
export function readRecord<T>(
  names: readonly string[],
  read: (properties: Properties, path: string) => T,
): Decode<T> {
  return (value, path) => read(readProperties(value, path, names), path);
}
