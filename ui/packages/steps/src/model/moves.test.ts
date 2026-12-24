import { describe, expect, it } from 'vitest';

import { dropOf, movesOf } from './moves';

describe('movesOf', () => {
  it('offers nothing for a method that stands alone', () => {
    expect(movesOf(['sum'], 0)).toEqual([]);
  });

  it('offers only a move later for the first method', () => {
    expect(movesOf(['a', 'b', 'c'], 0)).toEqual([{ label: 'Move after b', to: 1 }]);
  });

  it('offers only a move earlier for the last method', () => {
    expect(movesOf(['a', 'b', 'c'], 2)).toEqual([{ label: 'Move before b', to: 1 }]);
  });

  it('offers both, earlier first, for a method between two', () => {
    expect(movesOf(['a', 'b', 'c'], 1)).toEqual([
      { label: 'Move before a', to: 0 },
      { label: 'Move after c', to: 2 },
    ]);
  });

  it('offers nothing for an index that is not there', () => {
    expect(movesOf(['a', 'b'], 5)).toEqual([]);
  });
});

describe('dropOf', () => {
  it('is no move for a method put back where it was', () => {
    expect(dropOf(0, 1, 1)).toBeNull();
    expect(dropOf(4, 0, 0)).toBeNull();
  });

  it('is between the indices of the drag where every method can be dragged', () => {
    expect(dropOf(0, 2, 0)).toEqual({ from: 2, to: 0 });
  });

  it('counts the methods of the condition before the methods that follow it', () => {
    // A `when` with two cases holds four methods, and `abs`, `neg` and `sign` follow them.
    expect(dropOf(4, 2, 0)).toEqual({ from: 6, to: 4 });
    expect(dropOf(4, 0, 2)).toEqual({ from: 4, to: 6 });
  });

  it('is a move where the index put down at is the index picked up from among all the methods', () => {
    // A `when` with one case holds two methods: the first after them goes to the third index.
    expect(dropOf(2, 0, 2)).toEqual({ from: 2, to: 4 });
  });
});
