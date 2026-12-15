import { describe, expect, it } from 'vitest';

import { movesOf } from './moves';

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
