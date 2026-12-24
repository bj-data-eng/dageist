/**
 * @file The `SyntaxUnit`: the words that make up one part of the code, such as a
 * method and what it works with, or a step and what it takes. A `SyntaxUnit` draws
 * nothing of its own. It says what can be done to the part as a whole, such as
 * taking it away and adding something after it, and the word that names the
 * part offers this at the foot of its list.
 */

import { createContext } from 'react';

import { cx } from './cx';

/** One thing that can be done to a part as a whole. */
export interface SideAction {
  /** What it does, as the list says it. */
  readonly label: string;
  /** Called with the word that names the part, so that a list can be placed against it. */
  readonly onPress: (anchor: HTMLElement) => void;
}

/** What can be done to the nearest part, for the word that names it, in the order of its list. */
export const SyntaxUnitContext = createContext<readonly SideAction[]>([]);

/** What a part holds and what can be done to it. */
export interface SyntaxUnitProps {
  /** What can be done to the part, in the order a list shows it. */
  readonly actions: readonly SideAction[];
  /** Whether the part is being dragged to another index. */
  readonly dragged?: boolean;
  readonly children: React.ReactNode;
}

/** Holds `children` as one part. */
export function SyntaxUnit({
  actions,
  dragged = false,
  children,
}: SyntaxUnitProps): React.JSX.Element {
  return (
    <SyntaxUnitContext.Provider value={actions}>
      <span className={cx(dragged && 'dg-dragged')}>{children}</span>
    </SyntaxUnitContext.Provider>
  );
}
