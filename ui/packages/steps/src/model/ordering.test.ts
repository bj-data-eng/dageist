import { describe, expect, it } from 'vitest';

import { itemSegment, keySegment, parameterSegment } from './doc';
import {
  dragInBlock,
  draggableRows,
  columnsInOrder,
  landing,
  openingLayout,
  reorderingOf,
  shownRows,
} from './ordering';

const BY = [parameterSegment('by')];
const MAPPING = [parameterSegment('mapping')];

describe('where a dropped thing lands', () => {
  it('is the index it was put down at, among the things in view', () => {
    expect(landing(0, 2, 3)).toBe(2);
    expect(landing(2, 0, 3)).toBe(0);
    expect(landing(1, 2, 3)).toBe(2);
  });

  it('is `null` when it was put back where it was', () => {
    expect(landing(1, 1, 3)).toBeNull();
  });

  it('is `null` when it was put down on what is not in view or on nothing', () => {
    // Three columns are held and two stand in view, so the third is folded away behind a count.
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
      kind: 'movePair',
      entry: [parameterSegment('mapping'), keySegment(0)],
      to: 1,
    });
  });
});

const anything = (): boolean => true;

describe('the columns of a list that picks columns', () => {
  const all = ['a', 'b', 'c', 'd'];

  it('list the columns held first, in the order the document holds them, then the others', () => {
    expect(columnsInOrder(all, ['c', 'a'], anything)).toEqual({
      ticked: ['c', 'a'],
      others: ['b', 'd'],
    });
  });

  it('list a column held twice once, and one that is not among the columns', () => {
    expect(columnsInOrder(all, ['x', 'b', 'x', 'b'], anything)).toEqual({
      ticked: ['x', 'b'],
      others: ['a', 'c', 'd'],
    });
  });

  it('are narrowed to what is wanted, in the held ones and the others alike', () => {
    expect(columnsInOrder(all, ['c', 'a'], (name) => name !== 'a' && name !== 'd')).toEqual({
      ticked: ['c'],
      others: ['b'],
    });
  });
});

describe('the rows of a list of columns while it is open', () => {
  const all = ['a', 'b', 'c', 'd', 'e'];

  it('begin with the columns held, in the order the document holds them, as a block', () => {
    expect(openingLayout(all, ['d', 'b'])).toEqual({ order: ['d', 'b', 'a', 'c', 'e'], block: 2 });
  });

  it('keep every index when a row is ticked or unticked', () => {
    const layout = openingLayout(all, ['d', 'b']);
    // `e` is ticked: it stays last, and the block does not take it in.
    expect(shownRows(layout, all, ['d', 'b', 'e'], anything)).toEqual(['d', 'b', 'a', 'c', 'e']);
    expect(draggableRows(layout, ['d', 'b', 'e'])).toEqual(new Set(['d', 'b']));
    // `d` is unticked: it stays first, and cannot be dragged.
    expect(shownRows(layout, all, ['b'], anything)).toEqual(['d', 'b', 'a', 'c', 'e']);
    expect(draggableRows(layout, ['b'])).toEqual(new Set(['b']));
  });

  it('join the block the next time the list opens', () => {
    expect(openingLayout(all, ['d', 'b', 'e']).order).toEqual(['d', 'b', 'e', 'a', 'c']);
  });

  it('keep the order of the block while what is typed narrows them', () => {
    const layout = openingLayout(all, ['d', 'b']);
    expect(shownRows(layout, all, ['d', 'b'], (name) => name !== 'a')).toEqual([
      'd',
      'b',
      'c',
      'e',
    ]);
  });

  it('show a column held that the layout does not know, and no column that is gone', () => {
    const layout = openingLayout(all, ['b']);
    expect(shownRows(layout, ['a', 'b'], ['b', 'x'], anything)).toEqual(['b', 'a', 'x']);
    expect(shownRows(layout, ['a', 'b'], ['b'], anything)).toEqual(['b', 'a']);
  });
});

describe('dropping a row of the block', () => {
  const all = ['a', 'b', 'c', 'd', 'e'];
  const held = ['c', 'a', 'd'];
  const layout = openingLayout(all, held);
  const shown = shownRows(layout, all, held, anything);

  it('moves the column in the document and the row in the layout at once', () => {
    // The rows are c, a, d, b, e. Dropping `c` on `d` puts it where `d` stands.
    expect(dragInBlock(layout, held, shown, 0, 2)).toEqual({
      move: { from: 0, to: 2 },
      layout: { order: ['a', 'd', 'c', 'b', 'e'], block: 3 },
    });
    expect(dragInBlock(layout, held, shown, 2, 0)).toEqual({
      move: { from: 2, to: 0 },
      layout: { order: ['d', 'c', 'a', 'b', 'e'], block: 3 },
    });
  });

  it('counts indices among the rows shown when what was typed narrows the list', () => {
    const narrowed = shownRows(layout, all, held, (name) => name !== 'a');
    expect(dragInBlock(layout, held, narrowed, 0, 1)?.move).toEqual({ from: 0, to: 2 });
  });

  it('moves nothing for a row put back, a row outside the block or an unticked one', () => {
    expect(dragInBlock(layout, held, shown, 1, 1)).toBeNull();
    expect(dragInBlock(layout, held, shown, 0, 3)).toBeNull();
    expect(dragInBlock(layout, held, shown, 3, 0)).toBeNull();
    expect(dragInBlock(layout, ['c', 'd'], shown, 0, 1)).toBeNull();
  });
});
