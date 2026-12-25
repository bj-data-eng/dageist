/**
 * @file What the editor asks the host's engine to put into a document, said as the arguments of
 * its edits. These are not the document's JSON: the engine reads each into the typed model and
 * checks it. Which kind of argument a parameter takes is the catalogue's, so what is here only
 * names the one the person's pick is for.
 */

import type {
  ExpressionRequest,
  ParameterKindView,
  LiteralRequest,
  LiteralView,
  RootRequest,
  ValueRequest,
  DtypeView,
} from '@dageist/host';

/** An expression with no value picked yet, as an argument. */
export const HOLE: ValueRequest = { kind: 'expression', expression: { kind: 'hole' } };

/** Returns `expression` as an argument. */
export function expressionArgument(expression: ExpressionRequest): ValueRequest {
  return { kind: 'expression', expression };
}

/** Returns the expression that reads the column `name`, as an argument. */
export function columnArgument(name: string): ValueRequest {
  return expressionArgument({ kind: 'column', name });
}

/** Returns the expression that is the connected input `name`, as an argument. */
export function inputArgument(name: string): ValueRequest {
  return expressionArgument({ kind: 'input', name });
}

/**
 * Returns what a numeric, string, Boolean or list literal the engine parsed is, as the one word of
 * an expression.
 */
function literalOf(literal: LiteralView): LiteralRequest {
  switch (literal.kind) {
    case 'integer':
      return { kind: 'integer', value: literal.value };
    case 'float':
      return { kind: 'float', value: literal.value };
    case 'string':
      return { kind: 'string', value: literal.value };
    case 'boolean':
      return { kind: 'boolean', value: literal.value };
    case 'list':
      return { kind: 'list', items: literal.items.map(literalOf) };
    default:
      return literal satisfies never;
  }
}

/** Returns the expression that is `literal`, as an argument. */
export function literalExpression(literal: LiteralView): ValueRequest {
  return expressionArgument({ kind: 'literal', literal: literalOf(literal) });
}

/**
 * Returns the request for `literal` as the root of an expression, which an edit puts in place of
 * the old root.
 */
export function literalRoot(literal: LiteralView): RootRequest {
  return { kind: 'literal', literal: literalOf(literal) };
}

/** Returns the string a literal is shown as, whichever kind it is. */
function stringOf(literal: LiteralView): string {
  return literal.kind === 'string' ? literal.value : literal.shown;
}

/**
 * Returns the value of an integer or float literal, or `NaN` where it holds none: a string, a
 * Boolean or a list.
 */
function numericValueOf(literal: LiteralView): number {
  return literal.kind === 'integer' || literal.kind === 'float' ? literal.value : Number.NaN;
}

/**
 * Returns what one item of a list the engine parsed is, as the argument of a value of any type, or
 * `null` where it is none.
 */
function itemArgument(literal: LiteralView): ValueRequest | null {
  switch (literal.kind) {
    case 'integer':
    case 'float':
      return Number.isFinite(literal.value) ? numericArgument(literal.kind, literal.value) : null;
    case 'string':
      return { kind: 'string', value: literal.value };
    case 'boolean':
      return booleanArgument(literal.value);
    case 'list':
      // A list holds no list.
      return null;
    default:
      return literal satisfies never;
  }
}

/**
 * Returns a finite numeric value as the argument of a value of any type: an integer stays an
 * integer, a float stays a float.
 */
function numericArgument(kind: 'integer' | 'float', value: number): ValueRequest {
  return kind === 'float' || !Number.isSafeInteger(value)
    ? { kind: 'float', value }
    : { kind: 'integer', value };
}

/**
 * Returns `literal` as the argument of a parameter of `kind`: an integer or a float for a parameter
 * that takes one of its type, the string as a duration, a pattern, a path or a time zone where the
 * kind is one, and as the expression of one word where the parameter takes an expression. It is
 * `null` where an integer or a float is wanted and the literal holds none, holds a string, or is
 * NaN: there is no value to send, and the slot is left as it was.
 */
export function literalArgument(
  kind: ParameterKindView,
  literal: LiteralView,
): ValueRequest | null {
  const number = numericValueOf(literal);
  switch (kind.kind) {
    case 'expression':
      return literalExpression(literal);
    case 'value':
      if (kind.type === 'string') return { kind: 'string', value: stringOf(literal) };
      // A string holds no integer or float for a parameter that takes one, and a NaN is no value
      // the engine could parse.
      if (kind.type === 'integer' || kind.type === 'float') {
        if (!Number.isFinite(number)) return null;
        return { kind: kind.type, value: number };
      }
      // A literal of any type, as `lit` takes: its own kind, and a list of them where the type
      // takes one.
      if (literal.kind === 'list') {
        if (kind.type !== 'anyorlist') return null;
        const items = literal.items.map(itemArgument);
        return items.every((item) => item !== null) ? listArgument(items) : null;
      }
      return itemArgument(literal);
    case 'duration':
      return { kind: 'duration', value: stringOf(literal) };
    case 'pattern':
      return { kind: 'pattern', value: stringOf(literal) };
    case 'timeZone':
      return { kind: 'timeZone', zone: stringOf(literal) };
    case 'path':
      return { kind: 'path', value: stringOf(literal) };
    default:
      return { kind: 'string', value: stringOf(literal) };
  }
}

/**
 * Returns the word `word` as the argument of a parameter of `kind`: a choice's word, a column, a
 * field or a table by its name, or, for a time zone that may be `None`, `None`.
 */
export function wordArgument(kind: ParameterKindView, word: string): ValueRequest {
  switch (kind.kind) {
    case 'choice':
      return { kind: 'choice', word };
    case 'column':
      return { kind: 'columns', names: [word] };
    case 'field':
      return { kind: 'field', name: word };
    case 'table':
      return { kind: 'table', name: word };
    case 'timeZone':
      return { kind: 'timeZone', zone: null };
    default:
      return { kind: 'string', value: word };
  }
}

/** Returns `dtype` as an argument. */
export function dtypeArgument(dtype: DtypeView): ValueRequest {
  return { kind: 'dtype', dtype };
}

/** Returns the Boolean `value` as an argument. */
export function booleanArgument(value: boolean): ValueRequest {
  return { kind: 'boolean', value };
}

/** Returns the list of `items` as an argument. */
export function listArgument(items: readonly ValueRequest[]): ValueRequest {
  return { kind: 'list', items };
}

/** Returns `request` as the one item of a list, for a parameter that holds a list. */
export function listOfOne(request: ValueRequest): ValueRequest {
  return listArgument([request]);
}

/**
 * Whether a parameter of `kind` has an argument that stands for no value yet: only an expression
 * does.
 */
export function canBeLeftUnpicked(kind: ParameterKindView): boolean {
  return kind.kind === 'expression';
}
