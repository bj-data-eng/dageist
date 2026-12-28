import { describe, expect, it } from 'vitest';

import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import galleryFile from '../../../host/fixtures/gallery.json?raw';
import { decodeGallery } from '../../../host/test-support/gallery';
import type { ExampleDocument } from '../../../host/test-support/gallery';
import { sorted } from '../../test-support/sorted';
import { indexCatalogue } from './catalogue';
import { exampleParts, groupExamples, partWords } from './gallery';
import { PART_NAMES } from './parts';
import type { Part } from './parts';
import { partsShown } from './shown';

const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));
const parsed: unknown = JSON.parse(galleryFile);
const EXAMPLES = decodeGallery(parsed);

/** The example called `name`. */
function example(name: string): ExampleDocument {
  const found = EXAMPLES.find((held) => held.name === name);
  if (found === undefined) throw new Error(`the gallery has no example ${name}`);
  return found;
}

/** The parts that the example called `name` draws, by name. */
function partsOf(name: string): readonly string[] {
  return sorted([...partsShown(catalogue, example(name).document.steps)]);
}

/** Whether each step of `held` runs on the rows of the sample. */
function runs(held: ExampleDocument): boolean {
  return held.ends.every(({ outcome, rows }) => outcome === 'valid' && rows === 'counted');
}

describe('the parts a step draws', () => {
  // Each list is written from what the page shows of the example.
  it('are those of a line that compares, with its condition and its value', () => {
    expect(partsOf('Conditions: one comparison')).toEqual(
      sorted([
        'step',
        'condition',
        'comparisonLine',
        'comparison',
        'comparedColumn',
        'comparisonSign',
        'valueSlot',
        'single',
      ]),
    );
  });

  it('are a group as the condition itself, whose word heads its lines', () => {
    expect(partsOf('Conditions: one group as the whole condition')).toContain('soleGroup');
    expect(partsOf('Conditions: one group as the whole condition')).not.toContain('group');
    expect(partsOf('Conditions: groups inside groups')).toContain('group');
    expect(partsOf('Conditions: groups inside groups')).not.toContain('soleGroup');
  });

  it('reach into the one expression that a method takes first', () => {
    // `quantity` times `unit_price` times 1.2, and `ordered_at` and a duration of `quantity` days.
    const parts = partsOf('Expressions: an expression as an argument');
    expect(parts).toContain('single');
    expect(parts).toContain('function');
    expect(parts).toContain('option');
  });

  it('are each item of a list that a method takes first, with the methods in it', () => {
    expect(partsOf('Windows: a list of keys')).toContain('item');
    expect(partsOf('Columns and aggregates: a filter inside an aggregate')).toContain('valueSlot');
  });

  it('include a value for each key of a step, and of a method alike', () => {
    expect(partsOf('Lists and options: a sort by three keys')).toContain('valueForItem');
    expect(partsOf('Lists and options: a method with a value for each key')).toContain(
      'valueForItem',
    );
  });

  it('are the columns of a parameter that holds several of them itself', () => {
    expect(partsOf('Lists and options: two columns in one parameter')).toEqual(
      sorted(['step', 'column']),
    );
  });

  it('are none of a transform with no steps', () => {
    expect(partsOf('Waiting parts: no steps')).toEqual([]);
  });
});

describe('the gallery', () => {
  it('has an example of each part in the table', () => {
    const shown = new Set<Part>(
      EXAMPLES.flatMap(({ document }) => [...partsShown(catalogue, document.steps)]),
    );
    expect(PART_NAMES.filter((part) => !shown.has(part))).toEqual([]);
  });

  it('has the examples that do not run in the two groups that say so', () => {
    const stopped = groupExamples(
      EXAMPLES.filter((held) => !runs(held)).map(({ name }) => ({ id: name, name })),
    );
    expect(stopped.map(({ name }) => name)).toEqual(['Waiting parts', 'Refusals and failures']);
    const failures = EXAMPLES.filter(({ name }) => name.startsWith('Refusals and failures: '));
    expect(failures.filter(runs)).toEqual([]);
  });

  it('names each example once, with its group', () => {
    const names = EXAMPLES.map(({ name }) => name);
    expect(new Set(names).size).toBe(names.length);
    expect(groupExamples(names.map((name) => ({ id: name, name })))).not.toContainEqual(
      expect.objectContaining({ name: 'Others' }),
    );
  });
});

describe('the groups of the examples', () => {
  it('are in the order of their first examples, with the group left out of each title', () => {
    expect(
      groupExamples([
        { id: '1', name: 'First: one' },
        { id: '2', name: 'alone' },
        { id: '3', name: 'First: two: three' },
      ]),
    ).toEqual([
      {
        name: 'First',
        examples: [
          { id: '1', title: 'one' },
          { id: '3', title: 'two: three' },
        ],
      },
      { name: 'Others', examples: [{ id: '2', title: 'alone' }] },
    ]);
  });
});

describe('what the gallery says of an example', () => {
  it('is its parts in the order of the table and the actions they lack', () => {
    const { parts, missing } = exampleParts(new Set<Part>(['step', 'root']));
    expect(parts).toEqual(['root', 'step']);
    expect(missing.map(({ part, action }) => `${part} ${action}`)).toEqual(['root set']);
  });

  it('names a part in words', () => {
    expect(partWords('comparedColumn')).toBe('compared column');
    expect(partWords('step')).toBe('step');
  });
});
