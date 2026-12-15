/**
 * @file Lines under a step. Whatever a step takes that is more than one thing
 * is written on lines of its own beneath it, each set in under what it
 * belongs to, as code is. A line can hold lines of its own, set in again.
 */

import { createContext } from 'react';

import { cx } from './cx';

/** Something just added, which is to be gone to as soon as it is shown. */
export interface Fresh {
  /** The id of what was just added, or `null`. */
  readonly id: string | null;
  /** Says that the thing with `id` was just added. */
  readonly mark: (id: string) => void;
}

/** What was just added, so that its first slot opens or its name is typed straight away. */
export const FreshContext = createContext<Fresh>({ id: null, mark: () => undefined });

/** Holds lines that belong to what stands before them. */
export function Lines({ children }: { readonly children: React.ReactNode }): React.JSX.Element {
  return <span className="dg-lines">{children}</span>;
}

/** One line: what it holds, and any lines of its own beneath it. */
export function Line({
  problem = false,
  children,
}: {
  /** Whether the line says what is wrong, in the plain small type of a note. */
  readonly problem?: boolean;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <span className={cx('dg-line', problem && 'font-sans text-xs text-wrong')}>{children}</span>
  );
}

/**
 * Quiet lines beneath a line that says what is wrong, each a label and what it says: the labels
 * stand in a column of their own, so that what the lines say starts in one place, and a long one
 * wraps within its own column.
 */
export function Notes({ children }: { readonly children: React.ReactNode }): React.JSX.Element {
  return <span className="dg-notes font-sans text-xs text-muted">{children}</span>;
}

/** One line of {@link Notes}: its label, or none, and what it says. */
export function Note({
  label = null,
  children,
}: {
  /** The label, such as `At:`, or `null` for a line that goes on from the one before it. */
  readonly label?: string | null;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <>
      <span className="dg-note-label">{label}</span>
      <span className="dg-note-text">{children}</span>
    </>
  );
}
