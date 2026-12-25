import { describe, expect, it } from 'vitest';

import { countedWords } from './counted';

describe('how many there are, in words', () => {
  it('has the plural for none and for several, and the singular for one', () => {
    expect([0, 1, 2].map((count) => countedWords(count, 'column'))).toEqual([
      '0 columns',
      '1 column',
      '2 columns',
    ]);
  });
});
