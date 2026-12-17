/**
 * @file The pure decisions behind a popover's focus: whether a node of the page
 * belongs to a popover and the lists opened from it, and where focus goes back
 * to when it closes. They take plain descriptions of the page, so they need no
 * DOM.
 */

/** Something that holds nodes: an element, on the page. */
export interface Holder<Target> {
  readonly contains: (target: Target) => boolean;
}

/** What a popover is made of: its panel and the thing it is placed against. */
export interface Floating<Target> {
  readonly panel: Holder<Target>;
  readonly anchor: Holder<Target>;
  /** The anchor itself, as a node. */
  readonly anchorAt: Target;
}

/**
 * Reports whether `target` belongs to `popover`: it is in the panel or the anchor, or in a popover of
 * `open` that was opened from something that belongs to `popover`, however many lists deep. A list
 * opened from a row of another list is drawn at the top of the page, not inside the row, but
 * pressing it or moving focus into it is still within the first list.
 */
export function belongsTo<Target>(
  target: Target,
  popover: Floating<Target>,
  open: ReadonlyArray<Floating<Target>>,
): boolean {
  const members = [popover];
  // Members found along the way are visited too, as the loop reaches them.
  for (const member of members) {
    if (member.panel.contains(target) || member.anchor.contains(target)) return true;
    for (const other of open) {
      const opened =
        member.panel.contains(other.anchorAt) || member.anchor.contains(other.anchorAt);
      if (opened && !members.includes(other)) members.push(other);
    }
  }
  return false;
}

/**
 * Returns where focus goes when a popover closes, or `null` to leave it where it is. `active` is
 * what has focus then, `opener` what had it when the popover opened and `anchor` what the popover
 * stood against. Focus is put back only when it has nowhere to be: nothing has it, or what has it
 * went away with the popover. A press that put focus somewhere else on purpose keeps it there.
 * The opener is preferred, and the anchor stands in for an opener that is gone.
 */
export function returnTarget<Target>(
  active: Target | null,
  lost: (target: Target | null) => boolean,
  opener: Target | null,
  anchor: Target,
  present: (target: Target) => boolean,
): Target | null {
  if (!lost(active)) return null;
  if (opener !== null && present(opener)) return opener;
  return present(anchor) ? anchor : null;
}

/**
 * Reports whether a Tab leaves the popover, as it does when no tab stop of the popover lies ahead
 * in the direction of the Tab. `before` and `after` count the tab stops that precede and follow
 * what has focus, which may itself be no tab stop, such as a list the browser lets be focused to
 * scroll it. Tab between stops inside the popover stays as it is.
 */
export function tabLeaves(backwards: boolean, before: number, after: number): boolean {
  return backwards ? before === 0 : after === 0;
}
