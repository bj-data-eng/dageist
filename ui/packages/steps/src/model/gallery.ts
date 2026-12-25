/**
 * @file The gallery of the step editor: how the transforms of a workspace are put in groups, and
 * what is said of the parts that each one draws. The name of an example begins with its group and a
 * colon, as in `Group: title`, so the workspace alone says what the gallery holds.
 */

import type { MissingAction, Part } from './parts';
import { PART_NAMES, missingActions } from './parts';

/** A transform that the gallery shows. */
export interface GalleryExample {
  /** The id of the transform. */
  readonly id: string;
  readonly name: string;
}

/** An example as its group shows it. */
export interface GroupedExample {
  readonly id: string;
  /** Its name without that of the group. */
  readonly title: string;
}

/** The examples of one group, in the order of the workspace. */
export interface ExampleGroup {
  readonly name: string;
  readonly examples: readonly GroupedExample[];
}

/** What stands between the group and the title in the name of an example. */
const SEPARATOR = ': ';

/** The group of the transforms whose names give none. */
const OTHERS = 'Others';

/** Returns `examples` in their groups, each group where its first example stands. */
export function groupExamples(examples: readonly GalleryExample[]): readonly ExampleGroup[] {
  const groups = new Map<string, GroupedExample[]>();
  for (const { id, name } of examples) {
    const at = name.indexOf(SEPARATOR);
    const group = at < 0 ? OTHERS : name.slice(0, at);
    const title = at < 0 ? name : name.slice(at + SEPARATOR.length);
    const held = groups.get(group);
    if (held === undefined) groups.set(group, [{ id, title }]);
    else held.push({ id, title });
  }
  return [...groups].map(([name, held]) => ({ name, examples: held }));
}

/** Returns the name of a part as words: `comparedColumn` is `compared column`. */
export function partWords(part: Part): string {
  return part.replace(/[A-Z]/g, (letter) => ` ${letter.toLowerCase()}`);
}

/** What the editor has for the parts an example draws. */
export interface ExampleParts {
  /** The parts, in the order of the table. */
  readonly parts: readonly Part[];
  /** The actions that the editor does not offer yet on them. */
  readonly missing: readonly MissingAction[];
}

/** Returns what the table says of the parts `shown`. */
export function exampleParts(shown: ReadonlySet<Part>): ExampleParts {
  return {
    parts: PART_NAMES.filter((part) => shown.has(part)),
    missing: missingActions().filter(({ part }) => shown.has(part)),
  };
}
