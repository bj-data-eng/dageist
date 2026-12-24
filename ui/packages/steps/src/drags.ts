/**
 * @file The drags of a list as a component holds them: what a `DragDropProvider` is given so that
 * its drags keep to `model/drags.ts`.
 */

import type { DragDropProvider } from '@dnd-kit/react';
import { isSortable } from '@dnd-kit/react/sortable';
import { useState } from 'react';

import { useEditorHandle } from './editor';
import type { Drop } from './model/drags';
import { createDrags } from './model/drags';

type ProviderProps = React.ComponentProps<typeof DragDropProvider>;

/** A thing put down at another index of its group than it was picked up at. */
export interface Landed {
  /** The group the thing is sorted in. */
  readonly group: string;
  /** The index it was picked up at, among the things of its group. */
  readonly from: number;
  /** The index it was put down at. */
  readonly to: number;
  /** The element that was dragged. */
  readonly element: Element | undefined;
}

/**
 * Keeps the press that `event` belongs to from being a click once it is released. A drag that does
 * not begin leaves the press to the page, which would take its release for a click of the thing.
 */
function stopClickOf(event: Event | null | undefined): void {
  if (!(event instanceof PointerEvent)) return;
  const { pointerId } = event;
  const listening = new AbortController();
  const listen = { capture: true, signal: listening.signal };
  const stop = (): void => {
    listening.abort();
  };
  document.addEventListener(
    'click',
    (click) => {
      // A key makes a click that counts no press.
      if (click.detail === 0) return;
      click.preventDefault();
      click.stopPropagation();
    },
    listen,
  );
  const released = (release: PointerEvent): void => {
    // The click of a release comes before the next task.
    if (release.pointerId === pointerId) setTimeout(stop, 0);
  };
  document.addEventListener('pointerup', released, listen);
  document.addEventListener('pointercancel', released, listen);
  // A release outside the page may not reach it: the next press is another one.
  document.addEventListener('pointerdown', stop, listen);
}

/** What the `DragDropProvider` of a list is given. */
export interface DragHandlers {
  /** The key of the provider: a new one draws the things again from scratch. */
  readonly round: number;
  readonly handlers: Required<Pick<ProviderProps, 'onBeforeDragStart' | 'onDragEnd'>>;
}

/**
 * Returns what the provider of a list is given, where `drop` makes the edit of a thing put down.
 * Each drop is made by the `drop` of the render that was drawn when the drag began.
 */
export function useDrags(drop: Drop<Landed>): DragHandlers {
  const [round, setRound] = useState(0);
  const [drags] = useState(() =>
    createDrags<Landed>(() => {
      setRound((last) => last + 1);
    }),
  );
  // The revision, since the window takes the same document anew whenever it is looked at again.
  const revision = useEditorHandle().state?.revision ?? null;
  return {
    round,
    handlers: {
      onBeforeDragStart: (event) => {
        if (drags.begin(revision, drop)) return;
        event.preventDefault();
        stopClickOf(event.operation.activatorEvent);
      },
      onDragEnd: (event) => {
        const { source } = event.operation;
        const moved = !event.canceled && isSortable(source) && source.index !== source.initialIndex;
        drags.end(
          revision,
          moved
            ? {
                group: String(source.group),
                from: source.initialIndex,
                to: source.index,
                element: source.element,
              }
            : null,
        );
      },
    },
  };
}
