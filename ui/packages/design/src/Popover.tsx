/**
 * @file A floating panel placed against another element. It is drawn at the
 * top of the page, outside whatever scrolls or clips its anchor, and Floating
 * UI keeps it in the right place: beneath the anchor, or above it when there
 * is more room there, moved sideways to stay inside the window, and no taller
 * than the room it has. It stays against its anchor while the page scrolls
 * or changes size, and is not drawn while the anchor is scrolled out of view.
 * A wheel turned over it scrolls only what is in it. It goes away when the
 * pointer is pressed elsewhere, when Escape is pressed, or when focus moves
 * out of it. Lists opened from inside it, however many deep, count as part of
 * it, so pressing in one or moving focus into one does not close the first.
 * When it closes, focus goes back to what had it when it opened, unless
 * something else has taken it on purpose.
 */

import { autoUpdate, flip, hide, offset, shift, size, useFloating } from '@floating-ui/react-dom';
import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

import { belongsTo, returnTarget, tabLeaves } from './popoverTree';
import type { Floating } from './popoverTree';

/** The space kept between the panel and its anchor, in pixels. */
const GAP = 4;
/** The space kept between the panel and the window's edge, in pixels. */
const EDGE = 8;
/** The least height the panel is told it has, so that a list in it never shrinks to nothing. */
const LEAST_ROOM = 140;

/**
 * How the panel is placed. The room it has is written on it as
 * `--popover-room`, for what is inside it to shrink to.
 */
const PLACING = [
  offset(GAP),
  flip({ padding: EDGE }),
  shift({ padding: EDGE }),
  size({
    padding: EDGE,
    apply: ({ availableHeight, elements }) => {
      const room = Math.max(LEAST_ROOM, Math.floor(availableHeight));
      elements.floating.style.setProperty('--popover-room', `${String(room)}px`);
    },
  }),
  hide(),
];

/**
 * Reports whether a wheel turned by `delta` over `target` can still scroll
 * something between it and `panel`. When nothing can, the turn would carry
 * on to the page behind the panel.
 */
function scrollsWithin(panel: HTMLElement, target: EventTarget | null, delta: number): boolean {
  let element = target instanceof HTMLElement ? target : null;
  while (element !== null && panel.contains(element)) {
    const room = element.scrollHeight - element.clientHeight;
    const style = window.getComputedStyle(element).overflowY;
    if (room > 0 && (style === 'auto' || style === 'scroll')) {
      if (delta < 0 && element.scrollTop > 0) return true;
      if (delta > 0 && element.scrollTop < room - 1) return true;
    }
    element = element.parentElement;
  }
  return false;
}

/** The popovers that are open now, outermost first, for telling which list a press or a focus belongs to. */
const OPEN: Array<Floating<Node>> = [];

/** Returns the element that has focus, or `null` when nothing but the page does. */
function focusedElement(): HTMLElement | null {
  const active = document.activeElement;
  return active instanceof HTMLElement && active !== document.body ? active : null;
}

/** Returns the elements of `panel` that Tab stops at, in order. */
function tabStops(panel: HTMLElement): HTMLElement[] {
  const found = panel.querySelectorAll<HTMLElement>(
    'a[href], button, input, select, textarea, [tabindex]',
  );
  return [...found].filter(
    (element) =>
      element.tabIndex >= 0 && !element.matches(':disabled') && element.getClientRects().length > 0,
  );
}

/** What a popover is placed against and holds. */
export interface PopoverProps {
  /** The element the panel opens beneath, or above when there is more room there. */
  readonly anchor: HTMLElement;
  readonly onDismiss: () => void;
  readonly children: React.ReactNode;
}

/** Shows `children` in a floating panel against `anchor`. */
export function Popover({ anchor, onDismiss, children }: PopoverProps): React.JSX.Element {
  const [panel, setPanel] = useState<HTMLDivElement | null>(null);
  const registered = useRef<Floating<Node> | null>(null);
  // The popover is known to the others as soon as its panel is on the page, in the same commit,
  // before an effect of anything inside it can take the focus. A list opened from this one would
  // otherwise be outside it for the moment, and focus moving into it would close this one.
  const keepPanel = useCallback(
    (node: HTMLDivElement | null) => {
      if (registered.current !== null) {
        OPEN.splice(OPEN.indexOf(registered.current), 1);
        registered.current = null;
      }
      if (node !== null) {
        registered.current = { panel: node, anchor, anchorAt: anchor };
        OPEN.push(registered.current);
      }
      setPanel(node);
    },
    [anchor],
  );
  // What had focus as the popover opened, which is read while it is drawn, before anything in it
  // takes the focus.
  const [opener] = useState(focusedElement);
  const { floatingStyles, isPositioned, middlewareData } = useFloating({
    placement: 'bottom-start',
    strategy: 'fixed',
    elements: { reference: anchor, floating: panel },
    middleware: PLACING,
    // The anchor moves when the page scrolls or changes size, and the panel goes with it.
    whileElementsMounted: autoUpdate,
  });

  // Focus goes back to where it came from when the popover goes, by Escape, a pick or a press
  // outside, unless it is already somewhere on purpose. A press on something that takes focus
  // lands there after this, so it is not taken from it.
  useEffect(
    () => () => {
      const target = returnTarget<HTMLElement>(
        focusedElement(),
        (element) => element === null || !element.isConnected,
        opener,
        anchor,
        (element) => element.isConnected,
      );
      target?.focus();
    },
    [anchor, opener],
  );

  useEffect(() => {
    const isInside = (target: EventTarget | null): boolean =>
      panel !== null &&
      target instanceof Node &&
      belongsTo(target, { panel, anchor, anchorAt: anchor }, OPEN);
    const onPointerDown = (event: PointerEvent): void => {
      if (!isInside(event.target)) onDismiss();
    };
    // Focus moving out of the popover, by Tab or by anything else, closes it. Focus leaving the
    // window, or going to nothing, is not a move to somewhere else.
    const onFocusIn = (event: FocusEvent): void => {
      if (!isInside(event.target)) onDismiss();
    };
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') onDismiss();
    };
    // A wheel turned over the panel scrolls the panel's list and nothing else: at the end of
    // the list, or over a list too short to scroll, the page behind stays where it is.
    const onWheel = (event: WheelEvent): void => {
      // A pinch to zoom, or a turn sideways, is not a scroll of the list and is left alone.
      if (event.ctrlKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
      if (panel !== null && !scrollsWithin(panel, event.target, event.deltaY)) {
        event.preventDefault();
      }
    };
    // The panel stands at the end of the page, so Tab out of it would go nowhere. As with a menu
    // button's menu, Tab from its last stop, or Shift+Tab from its first, closes it and goes on
    // from what opened it: Tab to what follows the opener, Shift+Tab to the opener itself.
    const onTab = (event: KeyboardEvent): void => {
      if (event.key !== 'Tab' || panel === null) return;
      const stops = tabStops(panel);
      const active = document.activeElement;
      // What has focus may be no tab stop, so the stops are counted on each side of it.
      const lies = (stop: HTMLElement, side: number): boolean =>
        active !== null && stop !== active && (stop.compareDocumentPosition(active) & side) !== 0;
      const before = stops.filter((stop) => lies(stop, Node.DOCUMENT_POSITION_FOLLOWING)).length;
      const after = stops.filter((stop) => lies(stop, Node.DOCUMENT_POSITION_PRECEDING)).length;
      if (!tabLeaves(event.shiftKey, before, after)) return;
      const target = opener?.isConnected === true ? opener : anchor;
      target.focus();
      // Going forward the browser's own Tab carries on from the opener.
      if (event.shiftKey) event.preventDefault();
      onDismiss();
    };
    panel?.addEventListener('keydown', onTab);
    panel?.addEventListener('wheel', onWheel, { passive: false });
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    document.addEventListener('focusin', onFocusIn);
    return () => {
      document.removeEventListener('focusin', onFocusIn);
      panel?.removeEventListener('keydown', onTab);
      panel?.removeEventListener('wheel', onWheel);
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [anchor, onDismiss, opener, panel]);

  // Until it is placed, and while its anchor is scrolled out of view, the panel is transparent
  // and out of the pointer's way. It is not hidden, so that something inside it can take the
  // focus as soon as it opens, and keeps it until the anchor comes back.
  const shown = isPositioned && middlewareData.hide?.referenceHidden !== true;
  return createPortal(
    <div
      ref={keepPanel}
      className="dg-ground z-50 overflow-hidden rounded border border-line-strong bg-panel text-ink shadow-[0_8px_22px_rgb(0_0_0/55%)]"
      style={{
        ...floatingStyles,
        opacity: shown ? 1 : 0,
        pointerEvents: shown ? 'auto' : 'none',
      }}
    >
      {children}
    </div>,
    document.body,
  );
}
