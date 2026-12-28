/**
 * @file The two ways a value draws an expression. A value can be an expression of its own, and an
 * expression is written from values, so each of the two files draws what the other draws. The
 * expression is not imported by the values: whatever draws the steps supplies it through this
 * context, which holds the shapes of what is drawn.
 */

import { createContext, useContext } from 'react';

import type { ArgumentRequest } from '@dageist/host';

import type { PlaceActions } from './PartUnit';
import type { ExpressionView, Path } from './model/doc';
import type { Schema } from './model/schema';

/**
 * Where the list that adds a method is, and at which index of an expression the method is added.
 */
export interface MethodInsertionProps {
  /** The way to the expression in the step. */
  readonly path: Path;
  /** The index among the methods of the expression the method is added at. */
  readonly at: number;
  /** The word the list opens from. */
  readonly anchor: HTMLElement;
  /** Says the list was closed, with or without a pick. */
  readonly onDone: () => void;
}

/** What an expression shows and reports. */
export interface ExpressionBlocksProps {
  /** The expression the document holds. */
  readonly expression: ExpressionView;
  /** The way to the expression in the step. */
  readonly path: Path;
  /** The columns the expression's columns are picked from. */
  readonly schema: Schema;
  /** The place the expression stands in, whose actions its root word offers with its own. */
  readonly place: PlaceActions;
  /** The argument of a method that the expression is, which the engine says what fits. */
  readonly argument?: ArgumentRequest | null | undefined;
}

/** What draws an expression and the list that adds a method to it. */
export interface ExpressionDrawing {
  /** Draws an expression as its root and its methods. */
  readonly ExpressionBlocks: (props: ExpressionBlocksProps) => React.JSX.Element;
  /** Draws the list of methods that may be added at an index of an expression. */
  readonly MethodInsertion: (props: MethodInsertionProps) => React.JSX.Element;
}

/** What draws an expression, set by whatever draws the steps. */
export const ExpressionDrawingContext = createContext<ExpressionDrawing | null>(null);

/** Returns what draws an expression, which the steps' list supplies. */
export function useExpressionDrawing(): ExpressionDrawing {
  const drawing = useContext(ExpressionDrawingContext);
  if (drawing === null) throw new Error('An expression is drawn only within a list of steps.');
  return drawing;
}
