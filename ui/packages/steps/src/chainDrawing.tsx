/**
 * @file The two ways a value draws a chain. A value can be a chain of its own, and a chain is
 * written from values, so each of the two files draws what the other draws. The chain is not
 * imported by the values: whatever draws the steps supplies it through this context, which
 * holds the shapes of what is drawn.
 */

import { createContext, useContext } from 'react';

import type { ExpressionView, Path } from './model/doc';
import type { Frame } from './model/frame';

/** Where the list that adds a method is, and which place of an expression the method is added at. */
export interface MethodInsertionProps {
  /** The way to the expression in the step. */
  readonly path: Path;
  /** The place among the links of the expression the method is added at. */
  readonly at: number;
  /** The piece the list opens from. */
  readonly anchor: HTMLElement;
  /** Says the list was closed, with or without a pick. */
  readonly onDone: () => void;
}

/** What a chain shows and reports. */
export interface ChainBlocksProps {
  /** The expression the document holds. */
  readonly expression: ExpressionView;
  /** The way to the expression in the step. */
  readonly path: Path;
  /** The columns the chain's fields are picked from. */
  readonly frame: Frame;
  /** Takes the whole chain away, leaving its place for something else. */
  readonly onRemove: () => void;
}

/** What draws a chain and the list that adds a method to it. */
export interface ChainDrawing {
  /** Draws an expression as what it starts from and its methods. */
  readonly ChainBlocks: (props: ChainBlocksProps) => React.JSX.Element;
  /** Draws the list of methods that may be added at a place of an expression. */
  readonly MethodInsertion: (props: MethodInsertionProps) => React.JSX.Element;
}

/** What draws a chain, set by whatever draws the steps. */
export const ChainDrawingContext = createContext<ChainDrawing | null>(null);

/** Returns what draws a chain, which the steps' list supplies. */
export function useChainDrawing(): ChainDrawing {
  const drawing = useContext(ChainDrawingContext);
  if (drawing === null) throw new Error('An expression is drawn only within a list of steps.');
  return drawing;
}
