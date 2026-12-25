/**
 * @file When a thing of a list may be dragged, and which document a drop edits. While a thing is
 * dragged the list shows an order that no document holds, and it goes on showing it until the
 * engine has answered the move, so two things are held to here. A drag does not begin while a move
 * of the list has no answer, because it would count its indices in that order. And a drop is made
 * on the document that was drawn when the drag began, whatever has been drawn since, so that the
 * host refuses it as stale where the document has changed under it. A rename changes no index: the
 * drop is made where renames of this window alone have changed the document, as `editSession.ts`
 * says.
 *
 * A drag that puts nothing down leaves the things at the indices they had when it began. Where the
 * document has changed since, those may not be the indices it holds, and the list is drawn again.
 */

/**
 * Makes the edit that putting a thing down is, and says whether the things then stand where they
 * are drawn. `null` is for a drop that makes no edit.
 */
export type Drop<Dropped> = (dropped: Dropped) => Promise<boolean> | null;

/** The drags of one list, one after another. */
export interface Drags<Dropped> {
  /**
   * Begins a drag of the document drawn now, at `revision`, whose drop is made by `drop`. Returns
   * `false` where the list still waits for the answer to a move, and the drag must not begin.
   */
  readonly begin: (revision: number | null, drop: Drop<Dropped>) => boolean;
  /**
   * Ends the drag while the document is drawn at `revision`, with the thing put down as `dropped`,
   * or with nothing moved where it is `null`, as when it was canceled or put back.
   */
  readonly end: (revision: number | null, dropped: Dropped | null) => void;
}

/**
 * Returns the drags of a list, which calls `redraw` where the things do not stand where they are
 * drawn once a drop has been answered, or once a drag has put nothing down: the drag moved their
 * elements, and nothing else moves them back.
 */
export function createDrags<Dropped>(redraw: () => void): Drags<Dropped> {
  let held: { readonly revision: number | null; readonly drop: Drop<Dropped> } | null = null;
  let waiting = false;

  const settle = (inPlace: boolean): void => {
    waiting = false;
    if (!inPlace) redraw();
  };

  return {
    begin: (revision, drop) => {
      if (waiting) return false;
      held = { revision, drop };
      return true;
    },
    end: (revision, dropped) => {
      const drag = held;
      held = null;
      if (drag === null) return;
      if (dropped === null) {
        if (drag.revision !== revision) redraw();
        return;
      }
      waiting = true;
      const made = drag.drop(dropped) ?? Promise.resolve(false);
      void made.then(settle, () => {
        settle(false);
      });
    },
  };
}
