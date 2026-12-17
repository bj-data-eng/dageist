/**
 * @file What the editor can do with a part of an expression, decided here and drawn by the
 * components. A word of the editor opens a list, and which groups of offers that list holds is
 * written here, and the components make each group the model lists and no other. How a value is
 * drawn, as a word, as an expression, or as the lines of a condition, and which actions a part has,
 * are decided here as well. Which words stand at which position of the engine's grid, and which
 * group an entry is picked from, is the grid test's own statement of the editor and is kept with
 * it, in the package's test support.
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
  /** The row that begins an expression of its own where a value is picked. */
  | 'expression'
  /** A numeric or string literal, as the engine parses it. */
  | 'values'
  /** The connected values and lists. */
  | 'inputs'
  /** The columns of the rows. */
  | 'columns'
  /** The functions an expression may begin with. */
  | 'functions'
  /** The parameters a method or a step can be given. */
  | 'options'
  /** The methods that may follow what comes before. */
  | 'methods'
  /** The functions that may hold the expression so far as their first value. */
  | 'wraps'
  /** The steps that can be added or changed to. */
  | 'steps';

/** The connected inputs a list of values offers: the single values and the lists, never a table. */
export const OFFERED_INPUTS = ['value', 'list'] as const;

/** A word of the editor that opens a list. */
export type ListedWord =
  /** The word an expression begins with, which swaps what it begins with. */
  | { readonly word: 'root' }
  /**
   * The word an expression begins with where it begins with a function, which also sets the
   * function's options.
   */
  | { readonly word: 'rootFunction'; readonly options: boolean }
  /**
   * The word an expression begins with where it begins with a numeric or string literal, which also
   * retypes it.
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
   * can begin with it.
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
 * Whether the row that begins an expression of its own is shown, which it is while nothing is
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
  /** As the expression it is, which begins with a column or a function and has methods. */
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

/** How an expression is laid out, by what it begins with. */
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
 * Returns the word the expression laid out as `body` begins with: one that begins with a numeric
 * or string literal lists the literals too, since its value is retyped where it stands and a
 * method that follows it stays; one that begins with a function lists the function's options
 * where it has `options` to set.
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
 * word an expression begins with offers too, worded as its own is, or `null` where a method cannot
 * follow it. The method is added at index 0 among the methods, so that the comparison stays last,
 * and the line is then drawn as the expression it is.
 */
export function columnInsertion(comparisonLine: ComparisonLine): ColumnInsertion | null {
  if (!actionsOf('root').add) return null;
  return {
    label:
      comparisonLine.column === null
        ? 'Add a method after the column'
        : `Add a method after ${comparisonLine.column}`,
    at: 0,
  };
}

/** A part the editor draws with actions of its own. */
export type ActionTarget =
  /** The word an expression begins with, which takes the whole expression away. */
  | 'root'
  /** The name of a method of an expression. */
  | 'method'
  /** A value drawn as one word. */
  | 'word'
  /** A connected input or a numeric or string literal, alone in the document, drawn as one word. */
  | 'rootWord'
  /** The name of a step. */
  | 'step'
  /** The word `all of` or `any of`, which heads a condition or a group of lines. */
  | 'conditionHead'
  /** A line of a condition. */
  | 'conditionLine'
  /** An entry of pairs. */
  | 'entry';

/** What can be done to a part from the list its word opens. */
export interface Actions<Add extends boolean = boolean> {
  /**
   * Whether a part can be added after it: a method after a part of an expression, a step after a
   * step, a line after a line.
   */
  readonly add: Add;
  /** Whether it can be taken away. */
  readonly remove: boolean;
}

/**
 * Whether something can be added after each kind of part. Nothing can be added after a word that
 * holds no value in the document yet, or after an entry of pairs. A method can be added after a
 * connected input or a numeric or string literal that stands in the document. The type of each
 * entry is its value, so that a component that draws no adding for a kind fails to compile when
 * this table says it has one.
 */
const ADDS = {
  root: true,
  method: true,
  step: true,
  conditionHead: true,
  conditionLine: true,
  rootWord: true,
  word: false,
  entry: false,
} as const satisfies Readonly<Record<ActionTarget, boolean>>;

/**
 * Returns what can be done to a part of `kind`. A word that is one of several, with or without
 * a method to follow it, can be taken away where `removable`, and otherwise only be unset.
 */
export function actionsOf<Kind extends ActionTarget>(
  kind: Kind,
  removable = true,
): Actions<(typeof ADDS)[Kind]> {
  return { add: ADDS[kind], remove: kind === 'word' || kind === 'rootWord' ? removable : true };
}

/**
 * Returns the adding a part has where the model says nothing can be added after it, which is no
 * adding. It compiles only for a part whose kind has none, so a component that draws none stops
 * compiling when the model gives that kind one.
 */
export function noAddition(_actions: Actions<false>): null {
  return null;
}
