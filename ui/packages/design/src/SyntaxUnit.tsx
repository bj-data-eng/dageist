/**
 * @file The `SyntaxUnit`: the words that make up one part of the code, such as a
 * method and what it works with, or a step and what it takes. A `SyntaxUnit` draws
 * nothing of its own. It says what can be done to the part as a whole, taking
 * it away and adding something after it, and the word that names the part
 * offers both at the foot of its list.
 */

import { createContext, useMemo } from 'react';

import { cx } from './cx';

/** One thing that can be done to a part as a whole. */
export interface SideAction {
  /** What it does, as the list says it. */
  readonly label: string;
  /** Called with the word that names the part, so that a list can be placed against it. */
  readonly onPress: (anchor: HTMLElement) => void;
}

/** What can be done to the part a word stands in. */
export interface SyntaxUnitActions {
  /** Takes the part away, or `null` when it cannot be taken away. */
  readonly remove: SideAction | null;
  /** Adds something after the part, or `null` when nothing can follow it. */
  readonly add: SideAction | null;
  /** Moves the part to another index, offered between adding and taking away. */
  readonly moves: readonly SideAction[];
}

/** What can be done to the nearest part, for the word that names it. */
export const SyntaxUnitContext = createContext<SyntaxUnitActions>({
  remove: null,
  add: null,
  moves: [],
});

/** What a part holds and what can be done to it. */
export interface SyntaxUnitProps extends Omit<SyntaxUnitActions, 'moves'> {
  /** What moves the part, when it can be moved. */
  readonly moves?: readonly SideAction[];
  /** Whether the part is being dragged to another index. */
  readonly dragged?: boolean;
  readonly children: React.ReactNode;
}

const NO_MOVES: readonly SideAction[] = [];

/** Holds `children` as one part. */
export function SyntaxUnit({
  remove,
  add,
  moves = NO_MOVES,
  dragged = false,
  children,
}: SyntaxUnitProps): React.JSX.Element {
  const actions = useMemo(() => ({ remove, add, moves }), [remove, add, moves]);
  return (
    <SyntaxUnitContext.Provider value={actions}>
      <span className={cx(dragged && 'dg-dragged')}>{children}</span>
    </SyntaxUnitContext.Provider>
  );
}
