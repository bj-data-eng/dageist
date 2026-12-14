import { describe, expect, it } from 'vitest';

import { itemSegment, keySegment, parameterSegment } from './doc';
import { fieldsInOrder, landing, reorderingOf, tickedMove } from './ordering';

const BY = [parameterSegment('by')];
const MAPPING = [parameterSegment('mapping')];

describe('where a dropped thing lands', () => {
  it('is the place it was put down at, among the things in view', () => {
    expect(landing(0, 2, 3)).toBe(2);
    expect(landing(2, 0, 3)).toBe(0);
    expect(landing(1, 2, 3)).toBe(2);
  });

  it('is nothing when it was put back where it was', () => {
    expect(landing(1, 1, 3)).toBeNull();
  });

  it('is nothing when it was put down on what is not in view or on nothing', () => {
    // Three fields are held and two stand in view, so the third is folded away behind a count.
    expect(landing(0, 2, 2)).toBeNull();
    expect(landing(2, 0, 2)).toBeNull();
    expect(landing(-1, 0, 2)).toBeNull();
    expect(landing(0, -1, 2)).toBeNull();
  });
});

describe('the edit a drop makes', () => {
  it('moves an item of a list by the way to the item', () => {
    expect(reorderingOf('items', BY, 2, 0)).toEqual({
      kind: 'moveItem',
      item: [parameterSegment('by'), itemSegment(2)],
      to: 0,
    });
  });

  it('moves an entry of pairs by the way to its key', () => {
    expect(reorderingOf('entries', MAPPING, 0, 1)).toEqual({
      kind: 'moveEntry',
      entry: [parameterSegment('mapping'), keySegment(0)],
      to: 1,
    });
  });
});

const anything = (): boolean => true;

describe('the fields of a list that picks fields', () => {
  const all = ['a', 'b', 'c', 'd'];

  it('list the fields held first, in the order the document holds them, then the others', () => {
    expect(fieldsInOrder(all, ['c', 'a'], anything)).toEqual({
      ticked: ['c', 'a'],
      others: ['b', 'd'],
    });
  });

  it('list a field held twice once, and one that is not among the fields', () => {
    expect(fieldsInOrder(all, ['x', 'b', 'x', 'b'], anything)).toEqual({
      ticked: ['x', 'b'],
      others: ['a', 'c', 'd'],
    });
  });

  it('are narrowed to what is wanted, in the held ones and the others alike', () => {
    expect(fieldsInOrder(all, ['c', 'a'], (name) => name !== 'a' && name !== 'd')).toEqual({
      ticked: ['c'],
      others: ['b'],
    });
  });
});

describe('what dropping a ticked row moves in the document', () => {
  const held = ['a', 'b', 'c', 'd'];

  it('moves the field of the row to where the field of the row it was put on stands', () => {
    expect(tickedMove(held, held, 0, 2)).toEqual({ from: 0, to: 2 });
    expect(tickedMove(held, held, 3, 1)).toEqual({ from: 3, to: 1 });
  });

  it('counts places among the rows shown when what was typed narrows the list', () => {
    // Only `b` and `d` are shown: dropping `d` on `b` puts it where `b` stands in the document.
    expect(tickedMove(held, ['b', 'd'], 1, 0)).toEqual({ from: 3, to: 1 });
    expect(tickedMove(held, ['b', 'd'], 0, 1)).toEqual({ from: 1, to: 3 });
  });

  it('moves nothing when the row is put back or on nothing', () => {
    expect(tickedMove(held, held, 1, 1)).toBeNull();
    expect(tickedMove(held, held, 0, 4)).toBeNull();
    expect(tickedMove(held, ['b', 'd'], 0, 2)).toBeNull();
  });

  it('moves nothing for a row whose field the document does not hold', () => {
    expect(tickedMove(held, ['b', 'x'], 0, 1)).toBeNull();
  });
});
