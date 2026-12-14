/**
 * @file Which graph revision a window has seen, and whether an answer from the host is made at an
 * older one. What the steps run on is what the graph binds to them, so a report made at an older
 * revision of the graph than the window has seen was made from inputs that are no longer the
 * transform's, and is not drawn over a newer one.
 */

/** Whether a report made at graph revision `answered` is older than the newest, `seen`. */
export function isOlderThanSeen(answered: number, seen: number | null): boolean {
  return seen !== null && answered < seen;
}

/** The newest graph revision of `seen`, which is `null` before there is one, and `learned`. */
export function newestSeen(seen: number | null, learned: number): number {
  return seen === null ? learned : Math.max(seen, learned);
}
