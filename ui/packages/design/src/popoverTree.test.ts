import { describe, expect, it } from 'vitest';

import { belongsTo, returnTarget, tabLeaves } from './popoverTree';
import type { Floating } from './popoverTree';

/** Builds a popover whose panel and anchor hold the named nodes. */
function popover(
  anchorAt: string,
  inPanel: readonly string[],
  inAnchor: readonly string[] = [],
): Floating<string> {
  return {
    panel: { contains: (target) => inPanel.includes(target) },
    anchor: { contains: (target) => target === anchorAt || inAnchor.includes(target) },
    anchorAt,
  };
}

describe('belongsTo', () => {
  const first = popover('button', ['search', 'row']);
  // Opened from the first list's row, and drawn elsewhere on the page.
  const nested = popover('row', ['nested-search']);
  const deeper = popover('nested-search', ['deep-search']);
  const unrelated = popover('elsewhere', ['other-search']);

  it('holds its own panel and anchor', () => {
    expect(belongsTo('search', first, [first])).toBe(true);
    expect(belongsTo('button', first, [first])).toBe(true);
  });

  it('holds a list opened from its panel', () => {
    expect(belongsTo('nested-search', first, [first, nested])).toBe(true);
  });

  it('holds a list opened from a list it holds', () => {
    expect(belongsTo('deep-search', first, [first, nested, deeper])).toBe(true);
  });

  it('does not hold a list opened from elsewhere', () => {
    expect(belongsTo('other-search', first, [first, nested, unrelated])).toBe(false);
  });

  it('does not hold the list it was opened from', () => {
    expect(belongsTo('search', nested, [first, nested])).toBe(false);
  });

  it('does not hold the page around it', () => {
    expect(belongsTo('page', first, [first, nested])).toBe(false);
  });
});

/** Focus has nowhere to be when nothing has it, or the page does. */
const lost = (target: string | null): boolean => target === null || target === 'body';
/** A node is still there unless it is called gone. */
const present = (target: string): boolean => target !== 'gone';

describe('returnTarget', () => {
  it('puts focus back on the opener when it has nowhere to be', () => {
    expect(returnTarget('body', lost, 'button', 'slot', present)).toBe('button');
    expect(returnTarget(null, lost, 'button', 'slot', present)).toBe('button');
  });

  it('leaves focus where a press put it on purpose', () => {
    expect(returnTarget('field', lost, 'button', 'slot', present)).toBeNull();
  });

  it('falls back to the anchor when the opener is gone', () => {
    expect(returnTarget('body', lost, 'gone', 'slot', present)).toBe('slot');
    expect(returnTarget('body', lost, null, 'slot', present)).toBe('slot');
  });

  it('has nowhere to put focus when both are gone', () => {
    expect(returnTarget('body', lost, 'gone', 'gone', present)).toBeNull();
  });
});

describe('tabLeaves', () => {
  it('stays inside between tab stops', () => {
    expect(tabLeaves(false, 0, 2)).toBe(false);
    expect(tabLeaves(false, 1, 1)).toBe(false);
    expect(tabLeaves(true, 2, 0)).toBe(false);
    expect(tabLeaves(true, 1, 1)).toBe(false);
  });

  it('leaves forward from the last tab stop and back from the first', () => {
    expect(tabLeaves(false, 2, 0)).toBe(true);
    expect(tabLeaves(true, 0, 2)).toBe(true);
    expect(tabLeaves(false, 0, 0)).toBe(true);
    expect(tabLeaves(true, 0, 0)).toBe(true);
  });

  it('goes on inside from something that is no tab stop while stops lie ahead', () => {
    // A scrolling list focused between the search box and the actions below it.
    expect(tabLeaves(false, 1, 2)).toBe(false);
    expect(tabLeaves(true, 1, 2)).toBe(false);
  });

  it('leaves from something that is no tab stop with none ahead', () => {
    expect(tabLeaves(false, 3, 0)).toBe(true);
    expect(tabLeaves(true, 0, 3)).toBe(true);
  });
});
