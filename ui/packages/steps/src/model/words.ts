/**
 * @file What the editor can do with a part of an expression, decided here and drawn by the
 * components. A word of the editor opens a list, and which groups of offers that list holds is
 * written here, and the components make each group the model lists and no other. How a value is
 * drawn, as a word, as an expression, or as the lines of a condition, is decided here as well.
 * Which actions a part has is the table in `parts.ts`. Which words stand at which position of the
 * engine's grid, and which group an entry is picked from, is the grid test's own statement of the
 * editor and is kept with it, in the package's test support.
 */

import type { ConditionGroup } from './conditions';
import { groupOf } from './conditions';
import type { ExpressionView, Shape, ComparisonLine, WhenLayout } from './doc';
import type { LiteralShape } from './doc';
import {
  columnNameOf,
  isElement,
  shapeOf,
  rootCall,
  comparisonLineOf,
  literalShapeOf,
  whenOf,
} from './doc';

/** A group of offers, as a list holds it. */
export type Group =
  /** The row that makes an expression of its own where a value is picked. */
  | 'expression'
  /** A numeric or string literal, as the engine parses it. */
  | 'values'
  /** The connected values and lists. */
  | 'inputs'
  /** The columns of the rows. */
  | 'columns'
  /** The root functions of an expression. */
  | 'functions'
  /** The parameters a method or a step can be given. */
  | 'options'
  /** The methods that may follow what comes before. */
  | 'methods'
  /** The functions that may hold the expression so far as their first value. */
  | 'wraps'
  /** The steps that can be added or changed to. */
  | 'steps';

/** The connected inputs a list of values offers: the values and the lists, never a table. */
export const OFFERED_INPUTS = ['value', 'list'] as const;

/** A word of the editor that opens a list. */
export type ListedWord =
  /** The root word of an expression, which swaps the root. */
  | { readonly word: 'root' }
  /** The root word of an expression whose root is a function, which also sets its options. */
  | { readonly word: 'rootFunction'; readonly options: boolean }
  /**
   * The root word of an expression whose root is a numeric or string literal, which also retypes
   * it.
   */
  | { readonly word: 'literalRoot' }
  /** The name of a method, which swaps the method and sets its options. */
  | { readonly word: 'method'; readonly options: boolean }
  /**
   * The list that adds a method after a part: `wraps` says whether there is a value to put in a
   * function.
   */
  | { readonly word: 'insertion'; readonly wraps: boolean }
  /**
   * The slot of a value: `fromPath` says whether the value is in the document, so that a function
   * can be its root.
   */
  | { readonly word: 'value'; readonly fromPath: boolean }
  /** The slot of a method's argument. */
  | { readonly word: 'argument' }
  /** The name of a step, which changes the step and sets its options. */
  | { readonly word: 'step'; readonly options: boolean }
  /** The list that adds a step. */
  | { readonly word: 'newStep' };

/** What each kind of word may list, in the order it shows it: the groups its components make. */
export const GROUPS_OF_WORD = {
  root: ['functions', 'inputs', 'columns'],
  rootFunction: ['options', 'functions', 'inputs', 'columns'],
  literalRoot: ['values', 'functions', 'inputs', 'columns'],
  method: ['options', 'methods'],
  insertion: ['methods', 'wraps'],
  value: ['expression', 'values', 'inputs', 'columns', 'functions'],
  argument: ['values', 'inputs', 'columns'],
  step: ['options', 'steps'],
  newStep: ['steps'],
} as const satisfies Readonly<Record<ListedWord['word'], readonly Group[]>>;

/** The groups a kind of word may list. */
export type GroupOfWord<Kind extends ListedWord['word']> = (typeof GROUPS_OF_WORD)[Kind][number];

/**
 * Returns the groups the list of `word` holds, in the order it shows them: those `GROUPS_OF_WORD`
 * gives its kind, less the options of a name that has none to set, the functions of a value that
 * is not in the document and the wrapping of a position that has no value yet.
 */
export function listsOf(word: ListedWord): readonly Group[] {
  const groups: readonly Group[] = GROUPS_OF_WORD[word.word];
  switch (word.word) {
    case 'method':
    case 'step':
    case 'rootFunction':
      return word.options ? groups : groups.filter((group) => group !== 'options');
    case 'value':
      return word.fromPath ? groups : groups.filter((group) => group !== 'functions');
    case 'insertion':
      return word.wraps ? groups : groups.filter((group) => group !== 'wraps');
    case 'root':
    case 'literalRoot':
    case 'argument':
    case 'newStep':
      return groups;
    default:
      return word satisfies never;
  }
}

/**
 * Whether the row that makes an expression of its own is shown, which it is while nothing is
 * typed.
 */
export function listsExpressionRow(typed: string): boolean {
  return typed === '';
}

/** What a value slot draws when it holds one word and not an expression. */
export type WordShape = Exclude<Shape, { readonly kind: 'expression' }>;

/**
 * What a value in the document is when it is a connected input or a numeric or string literal,
 * alone.
 */
export type RootShape = Extract<Shape, { readonly kind: 'input' | 'literal' }>;

/** How a slot draws the value it holds. */
export type ValueDrawing =
  /** As the expression it is, whose root is a column or a function, with methods. */
  | { readonly drawn: 'expression' }
  /**
   * As one word that a method can be added after: a connected input or a numeric or string literal,
   * in the document.
   */
  | { readonly drawn: 'root'; readonly shape: RootShape }
  /**
   * As one word, after which nothing can be added: no pick, or a value that is not in the document.
   */
  | { readonly drawn: 'word'; readonly shape: WordShape };

/** What a slot with no pick draws. */
const UNSET: WordShape = { kind: 'unset' };

/**
 * Returns how a slot draws `expression`: a column and any other expression are written where they
 * stand, which needs the expression to be in the document, `inDocument`; a connected input and a
 * literal are one word each, which a method can be added after where they are in the document,
 * and no value at all is one word.
 */
export function valueDrawing(expression: ExpressionView | null, inDocument: boolean): ValueDrawing {
  const shape = expression === null ? UNSET : shapeOf(expression);
  if (shape.kind === 'expression') {
    return inDocument ? { drawn: 'expression' } : { drawn: 'word', shape: UNSET };
  }
  if (shape.kind === 'column' && inDocument && expression !== null) return { drawn: 'expression' };
  // A method is added at a location of the document, so a value that is not in it has nothing to
  // add to.
  if ((shape.kind === 'input' || shape.kind === 'literal') && inDocument) {
    return { drawn: 'root', shape };
  }
  return { drawn: 'word', shape };
}

/** How an expression is laid out, by its root. */
export type ExpressionBody =
  /** A `when`, with its condition, its `then` and its `otherwise` on lines of their own. */
  | { readonly body: 'when'; readonly layout: WhenLayout }
  /** `element`, which stands for the values of one cell of a pivot. */
  | { readonly body: 'element' }
  /** A numeric or string literal, drawn as the word it is shown by. */
  | ({ readonly body: 'literal' } & Omit<LiteralShape, 'kind'>)
  /** A function with no word of its own, drawn as its name with what it was given. */
  | { readonly body: 'function' }
  /** A column, a connected input or no value yet, drawn as one word. */
  | { readonly body: 'root' };

/** Returns how the expression `expression` is laid out. */
export function expressionBodyOf(expression: ExpressionView): ExpressionBody {
  const layout = whenOf(expression);
  if (layout !== null) return { body: 'when', layout };
  const call = rootCall(expression.root);
  if (call !== null && isElement(call)) return { body: 'element' };
  const literal = call === null ? null : literalShapeOf(call);
  if (literal !== null) {
    return { body: 'literal', shown: literal.shown, isString: literal.isString };
  }
  if (call !== null && columnNameOf(call) === null) return { body: 'function' };
  return { body: 'root' };
}

/**
 * Returns the root word of the expression laid out as `body`. The word of a numeric or string
 * literal lists the literals too, since its value is retyped where it stands and a method that
 * follows it stays. The word of a function lists the function's options where it has `options` to
 * set.
 */
export function rootWordOf(
  body: ExpressionBody,
  options = false,
): Extract<ListedWord, { readonly word: 'root' | 'literalRoot' | 'rootFunction' }> {
  if (body.body === 'literal') return { word: 'literalRoot' };
  return body.body === 'function' ? { word: 'rootFunction', options } : { word: 'root' };
}

/** How a line of a condition is drawn. */
export type LineDrawing =
  /** A column, a comparison and a value, as three words. */
  | { readonly drawn: 'condition'; readonly comparisonLine: ComparisonLine }
  /** A group of lines of its own, any of them or all of them. */
  | { readonly drawn: 'group'; readonly group: ConditionGroup }
  /** An expression of its own, which ends in a comparison. */
  | { readonly drawn: 'expression' };

/** Returns how the line `expression` of a condition is drawn, given the entries that compare. */
export function lineDrawing(
  expression: ExpressionView,
  comparisons: ReadonlySet<string>,
): LineDrawing {
  const group = groupOf(expression);
  if (group !== null) return { drawn: 'group', group };
  const comparisonLine = comparisonLineOf(expression, comparisons);
  return comparisonLine === null ? { drawn: 'expression' } : { drawn: 'condition', comparisonLine };
}

/** Where a method is added after the column of a comparison line, and what the list says of it. */
export interface ColumnInsertion {
  /** What the column word's list says it does. */
  readonly label: string;
  /** The index among the line's methods the method is added at: first, before the comparison. */
  readonly at: number;
}

/**
 * Returns what the column word of a comparison line offers for adding a method after it, which the
 * root word of an expression offers too, worded as its own is. The method is added at index 0 among
 * the methods, so that the comparison stays last, and the line is then drawn as the expression it
 * is.
 */
export function columnInsertion(comparisonLine: ComparisonLine): ColumnInsertion {
  return {
    label:
      comparisonLine.column === null
        ? 'Add a method after the column'
        : `Add a method after ${comparisonLine.column}`,
    at: 0,
  };
}
