/**
 * @file Dragging the fields of a list, and the entries of pairs, to another place. It is the
 * dragging the steps and a chain's methods have: the same drag-and-drop settings, picked up by
 * moving a few pixels so that a plain press still opens the word's list, and put down with one
 * edit of the engine. A thing is picked up by its first word, the field or the name it begins
 * with. Where the drop lands, and which edit it makes, is decided in `model/ordering.ts`; this
 * only draws what is dragged and reports the pick-up and the put-down.
 */

import type { Plugins } from '@dnd-kit/abstract';
import { Accessibility, PointerActivationConstraints, PointerSensor } from '@dnd-kit/dom';
import { DragDropProvider } from '@dnd-kit/react';
import { isSortable, useSortable } from '@dnd-kit/react/sortable';
import { createContext, useCallback, useContext, useLayoutEffect, useRef, useState } from 'react';

import type { EntryWrapProps, RowWrapProps } from '@dageist/design';
import { cx } from '@dageist/design';

import { DragSettingsContext } from './Chain';
import type { StepEdits } from './editor';
import type { Reordering } from './model/ordering';

/** Which of the things of one list is dragged: a plain item or entry, a field on the line, or a row of the list. */
export type Part = 'thing' | 'line' | 'row';

/** A thing put down: where it was picked up and where it was put down, among the things of its part. */
export interface Dropped {
  readonly part: Part;
  readonly from: number;
  readonly to: number;
  /** The element that was dragged, which says how many of its neighbours stand in view. */
  readonly element: Element | undefined;
}

/** Things are picked up after the pointer has moved a few pixels, so a plain press still opens the word's list. */
const AFTER_MOVING = [
  PointerSensor.configure({
    activationConstraints: [new PointerActivationConstraints.Distance({ value: 6 })],
    preventActivation: () => false,
  }),
];

/** A thing is picked up by its first word, which is a button already. */
const BY_FIRST_WORD = '.dg-block';

/** A row of a list is picked up by its button. */
const BY_ROW_BUTTON = '.dg-offer-pick';

/** The rows of a list of fields that can be dragged, by field. */
export const DraggableRowsContext = createContext<ReadonlySet<string>>(new Set());

/** Which list the things being dragged belong to, so that none leaves its list. */
const ListContext = createContext('');

interface OrderedProps {
  /** Tells the list from every other, so that a thing cannot be put down in another list. */
  readonly list: string;
  /** Says what was put down, when it was put in another place than it was picked up at. */
  readonly onDrop: (dropped: Dropped) => unknown;
  /**
   * Whether the things are drawn by their places, so that the one at a place is another after a
   * move. Dragging moves their elements itself, and React, which sees the same things at the same
   * places, does not move them back, so the things are drawn again from the start once the edit
   * has been made. Things drawn by what identifies them need no such thing.
   */
  readonly byPlace?: boolean;
  readonly children: React.ReactNode;
}

/** Holds the things of one list that can be dragged to another place within it. */
export function Ordered({
  list,
  onDrop,
  byPlace = false,
  children,
}: OrderedProps): React.JSX.Element {
  const settings = useContext(DragSettingsContext);
  // The accessibility plugin writes `aria-pressed`, `aria-grabbed`, `aria-disabled` and more onto
  // the button a thing is picked up by, which overwrites the button's own state, such as the tick
  // of a row. These lists leave it out: their buttons keep their own attributes and nothing
  // around them becomes a tab stop or a button.
  const plugins = (defaults: Plugins): Plugins =>
    (settings.plugins?.(defaults) ?? defaults).filter((plugin) => plugin !== Accessibility);
  const [round, setRound] = useState(0);
  return (
    <ListContext.Provider value={list}>
      <DragDropProvider
        key={byPlace ? round : 0}
        {...settings}
        plugins={plugins}
        onDragEnd={(event) => {
          const dragged = event.operation.source;
          if (event.canceled || !isSortable(dragged)) return;
          if (dragged.index === dragged.initialIndex) return;
          const part = String(dragged.group).slice(list.length + 1);
          if (part !== 'thing' && part !== 'line' && part !== 'row') return;
          const made = onDrop({
            part,
            from: dragged.initialIndex,
            to: dragged.index,
            element: dragged.element,
          });
          if (byPlace) {
            const redraw = (): void => {
              setRound((before) => before + 1);
            };
            void Promise.resolve(made).then(redraw, redraw);
          }
        }}
      >
        {children}
      </DragDropProvider>
    </ListContext.Provider>
  );
}

/** Returns what makes a thing of `part` of the list sortable among the others of its part. */
function useDraggable(
  id: string,
  index: number,
  part: Part,
  grip: string,
  disabled = false,
): { readonly ref: (element: Element | null) => void; readonly dragged: boolean } {
  const list = useContext(ListContext);
  const group = `${list}:${part}`;
  const { ref, handleRef, isDragSource } = useSortable({
    id,
    index,
    group,
    type: group,
    accept: group,
    sensors: AFTER_MOVING,
    disabled,
  });
  // The thing's own button, its first word or its row's button, is what picks it up. Nothing
  // around it becomes a button or a tab stop, and a press elsewhere takes no focus.
  const element = useRef<Element | null>(null);
  useLayoutEffect(() => {
    handleRef(disabled ? null : (element.current?.querySelector(grip) ?? null));
  });
  const attach = useCallback(
    (held: Element | null) => {
      element.current = held;
      ref(held);
    },
    [ref],
  );
  return { ref: attach, dragged: isDragSource };
}

interface DraggableThingProps {
  /** Where the thing stands among the things of its list. */
  readonly index: number;
  readonly children: React.ReactNode;
}

/** Wraps an item of a list, or an entry of pairs, drawn on the line, so that it can be dragged. */
export function DraggableThing({ index, children }: DraggableThingProps): React.JSX.Element {
  const { ref, dragged } = useDraggable(String(index), index, 'thing', BY_FIRST_WORD);
  return (
    <span ref={ref} className={cx(dragged && 'dg-dragged')}>
      {children}
    </span>
  );
}

/** Wraps a field of a list of fields that stands on the line, so that it can be dragged. */
export function DraggableField({ id, index, children }: EntryWrapProps): React.JSX.Element {
  const { ref, dragged } = useDraggable(id, index, 'line', BY_FIRST_WORD);
  return (
    <span ref={ref} className={cx(dragged && 'dg-dragged')}>
      {children}
    </span>
  );
}

/** Wraps a row of a list of fields, so that a ticked row can be dragged. */
export function DraggableRow({ offer, index, children }: RowWrapProps): React.JSX.Element {
  // The rows that are not ticked stay where they are.
  const ticked = useContext(DraggableRowsContext).has(offer.label);
  const { ref, dragged } = useDraggable(offer.id, index, 'row', BY_ROW_BUTTON, !ticked);
  if (!ticked) return <>{children}</>;
  return (
    <div ref={ref} className={cx(dragged && 'dg-dragged')}>
      {children}
    </div>
  );
}

/**
 * Returns how many of the fields of the list a dragged one belongs to stand in view, or `null`
 * where they cannot be counted. A list on a line is folded to the room it has, and the fields
 * folded away are not in view.
 */
export function fieldsInView(element: Element | undefined): number | null {
  const slot = element?.closest('.dg-many');
  if (slot === null || slot === undefined) return null;
  return slot.querySelectorAll('[data-dg-entry]:not(.dg-extra)').length;
}

/** Sends the edit that `reordering` is. */
export async function sendReordering(edits: StepEdits, reordering: Reordering): Promise<boolean> {
  switch (reordering.kind) {
    case 'moveItem':
      return (await edits.moveItem(reordering.item, reordering.to)).status === 'edited';
    case 'moveEntry':
      return (await edits.moveEntry(reordering.entry, reordering.to)).status === 'edited';
    default:
      return reordering satisfies never;
  }
}
