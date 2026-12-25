/**
 * @file Where the columns a step works on come from. Each step's result says
 * which columns it added or replaced, so the step that last made a column can
 * be read off the results, whatever the steps are.
 */

import { createContext, useContext } from 'react';

import { useNode } from './EngineProvider';
import { columnHint } from './model/inputs';
import type { Column } from './model/schema';
import type { PreparedStep } from './model/report';

/**
 * The step that last made each column, by the column's name: the step's number,
 * from 1. A column with no entry was in the table the steps begin from.
 */
export type Origins = ReadonlyMap<string, number>;

/** Returns, for each step in order, where the columns it is given come from. */
export function originsBefore(results: readonly PreparedStep[]): readonly Origins[] {
  const each: Origins[] = [];
  const made = new Map<string, number>();
  for (const [index, result] of results.entries()) {
    each.push(new Map(made));
    for (const { name } of result.changes) made.set(name, index + 1);
  }
  return each;
}

/** Where the columns of the step being drawn come from. */
export const OriginsContext = createContext<Origins>(new Map());

/**
 * The other table whose columns the parameter being drawn is picked from, by its
 * name, or `null` for the columns the step is given.
 */
export const ReadTableContext = createContext<string | null>(null);

/**
 * Returns what a column's hint says: its name, its dtype and where it comes
 * from. A column that is not there has nothing to say.
 */
export function useColumnHint(): (column: Column | null) => string[] {
  const origins = useContext(OriginsContext);
  const table = useContext(ReadTableContext);
  // A query that starts empty has no table, and each of its columns is made by a step.
  const source = useNode().source?.name ?? 'the start';
  return (column) => (column === null ? [] : [columnHint(column, table, origins, source)]);
}
