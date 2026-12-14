import { describe, expect, it } from 'vitest';

import { isOlderThanSeen, newestSeen } from './graphRevisions';

describe('a report made at an older graph revision than the one seen', () => {
  it('is older when the revision it was made at is below the newest seen', () => {
    expect(isOlderThanSeen(4, 5)).toBe(true);
    expect(isOlderThanSeen(0, 1)).toBe(true);
  });

  it('is not older at the same revision or a newer one', () => {
    expect(isOlderThanSeen(5, 5)).toBe(false);
    expect(isOlderThanSeen(6, 5)).toBe(false);
  });

  it('is not older when no revision has been seen yet', () => {
    expect(isOlderThanSeen(0, null)).toBe(false);
  });
});

describe('the newest graph revision seen', () => {
  it('is the one learned when there was none', () => {
    expect(newestSeen(null, 7)).toBe(7);
  });

  it('keeps the newer of the two and never goes back', () => {
    expect(newestSeen(7, 9)).toBe(9);
    expect(newestSeen(9, 7)).toBe(9);
    expect(newestSeen(9, 9)).toBe(9);
  });
});
