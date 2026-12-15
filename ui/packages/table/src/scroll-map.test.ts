import { describe, expect, it } from 'vitest';

import { anchoredTop, nextPosition, type ScrollGeometry } from './scroll-map';

// A scroller of 100 000 pixels standing for a table of 1 000 000, shown 800 pixels at a time.
// The ends match pixel for pixel for 20 000 pixels; the 60 000 between them stand for 960 000.
const scaled: ScrollGeometry = { physicalMax: 100_000, virtualMax: 1_000_000, page: 800 };

describe('the position after the scroller moves', () => {
  it('is the scroller itself when the table fits in the scroller', () => {
    const fits: ScrollGeometry = { physicalMax: 5000, virtualMax: 5000, page: 800 };
    expect(nextPosition({ top: 100, virtual: 100 }, 4000, fits)).toEqual({
      top: 4000,
      virtual: 4000,
    });
  });

  it('is the scroller itself when the scroller is too short to have end zones', () => {
    const short: ScrollGeometry = { physicalMax: 30_000, virtualMax: 900_000, page: 800 };
    expect(nextPosition({ top: 0, virtual: 0 }, 25_000, short)).toEqual({
      top: 25_000,
      virtual: 25_000,
    });
  });

  it('moves the table as far as the scroller moved when the move is within a page', () => {
    expect(nextPosition({ top: 50_000, virtual: 500_000 }, 50_300, scaled)).toEqual({
      top: 50_300,
      virtual: 500_300,
    });
    expect(nextPosition({ top: 50_000, virtual: 500_000 }, 49_200, scaled)).toEqual({
      top: 49_200,
      virtual: 499_200,
    });
  });

  it('counts a move of exactly a page as a scroll and one pixel more as a jump', () => {
    expect(nextPosition({ top: 50_000, virtual: 500_000 }, 50_800, scaled).virtual).toBe(500_800);
    // 50 801 is 30 801 into the 60 000 between the zones, so 51.335% of 960 000 past 20 000.
    expect(nextPosition({ top: 50_000, virtual: 500_000 }, 50_801, scaled).virtual).toBeCloseTo(
      20_000 + (30_801 / 60_000) * 960_000,
      6,
    );
  });

  it('lands in proportion when the scroller jumps between the end zones', () => {
    // Two thirds of the way between the zones: 20 000 + 2/3 * 960 000.
    expect(nextPosition({ top: 0, virtual: 0 }, 60_000, scaled)).toEqual({
      top: 60_000,
      virtual: 660_000,
    });
  });

  it('lands pixel for pixel when the scroller jumps into either end zone', () => {
    expect(nextPosition({ top: 60_000, virtual: 660_000 }, 10_000, scaled).virtual).toBe(10_000);
    expect(nextPosition({ top: 0, virtual: 0 }, 20_000, scaled).virtual).toBe(20_000);
    // 5 000 short of the scroller's end is 5 000 short of the table's end.
    expect(nextPosition({ top: 0, virtual: 0 }, 95_000, scaled).virtual).toBe(995_000);
    expect(nextPosition({ top: 0, virtual: 0 }, 100_000, scaled).virtual).toBe(1_000_000);
  });

  it('never leaves the table', () => {
    expect(nextPosition({ top: 100, virtual: 10 }, 0, scaled).virtual).toBe(0);
    expect(nextPosition({ top: 99_900, virtual: 999_950 }, 100_000, scaled).virtual).toBe(
      1_000_000,
    );
  });
});

describe('where the scroller is moved to', () => {
  it('stays where it is when the table fits in the scroller', () => {
    const fits: ScrollGeometry = { physicalMax: 5000, virtualMax: 5000, page: 800 };
    expect(anchoredTop({ top: 100, virtual: 4000 }, fits)).toBeNull();
  });

  it('stays where it is when the thumb already shows how far through the table it is', () => {
    expect(anchoredTop({ top: 60_000, virtual: 660_000 }, scaled)).toBeNull();
  });

  it('tolerates a drift of up to 1 500 pixels between the zones', () => {
    expect(anchoredTop({ top: 58_600, virtual: 660_000 }, scaled)).toBeNull();
    expect(anchoredTop({ top: 61_500, virtual: 660_000 }, scaled)).toBeNull();
  });

  it('moves to the proportional position once the drift is more than that', () => {
    expect(anchoredTop({ top: 58_400, virtual: 660_000 }, scaled)).toBe(60_000);
    expect(anchoredTop({ top: 50_000, virtual: 660_000 }, scaled)).toBe(60_000);
  });

  it('tolerates a drift of one pixel in an end zone and no more', () => {
    expect(anchoredTop({ top: 9_999.5, virtual: 10_000 }, scaled)).toBeNull();
    expect(anchoredTop({ top: 9_998, virtual: 10_000 }, scaled)).toBe(10_000);
    expect(anchoredTop({ top: 8_000, virtual: 10_000 }, scaled)).toBe(10_000);
  });

  it('lines the last rows up with the end of the scroller', () => {
    expect(anchoredTop({ top: 90_000, virtual: 995_000 }, scaled)).toBe(95_000);
    expect(anchoredTop({ top: 95_000, virtual: 1_000_000 }, scaled)).toBe(100_000);
  });
});
