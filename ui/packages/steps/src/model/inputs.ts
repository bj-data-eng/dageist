/**
 * @file What the step editor's node is connected to, as the host reports it:
 * the table the steps begin from, where that is a connected table, and every
 * other input by the name a step uses for it. An input is a table, a value or a
 * list, each with its dtypes. The view keeps none of it; it asks the host.
 */

import type {
  CallView,
  InputView,
  NodeView,
  OriginView,
  ParameterView,
  SourceView,
} from '@dageist/host';

import { countedWords } from './counted';
import { namedArgumentOf } from './doc';
import type { Column, Schema } from './schema';
import { NULL_DASH, valuesLine } from './values';

/** A table a step can join to, by the name the step refers to it with. */
export interface NamedTable {
  readonly name: string;
  readonly columns: Schema;
}

/** Returns the input called `name`, if the node has one. */
export function findInput(node: NodeView, name: string): InputView | null {
  return node.inputs.find((input) => input.name === name) ?? null;
}

/** Returns the connected tables a step can join to or pivot by. */
export function tablesOf(node: NodeView): readonly NamedTable[] {
  return node.inputs.flatMap((input) =>
    input.kind === 'table' ? [{ name: input.name, columns: input.columns }] : [],
  );
}

/** Returns the table called `name`, if there is one. */
export function findTable(node: NodeView, name: string): NamedTable | null {
  return tablesOf(node).find((table) => table.name === name) ?? null;
}

/**
 * Returns the columns the parameter of `call` is picked from: those of the table that `call` names
 * in the parameter `columnsOf` of `parameter`, or else `schema`, the columns the step is given.
 * Where no connected table is named there, there are none.
 */
export function columnsReadBy(
  parameter: Pick<ParameterView, 'columnsOf'>,
  call: CallView,
  node: NodeView,
  schema: Schema,
): Schema {
  if (parameter.columnsOf === null) return schema;
  const table = tableReadBy(parameter, call, null);
  return table === null ? [] : (findTable(node, table)?.columns ?? []);
}

/**
 * Returns the name of the other table whose columns the parameter of `call` is picked from, which
 * `call` names in the parameter `columnsOf` of `parameter`, or `null` where no table is named
 * there. A parameter that reads no other table keeps `around`, the other table that what it stands
 * in is picked from, or `null` for the columns the step is given.
 */
export function tableReadBy(
  parameter: Pick<ParameterView, 'columnsOf'>,
  call: CallView,
  around: string | null,
): string | null {
  if (parameter.columnsOf === null) return around;
  const table = namedArgumentOf(call, parameter.columnsOf);
  return table?.kind === 'table' ? table.name : null;
}

/**
 * Returns the hint of a column: its name, its dtype and where it comes from. A column of another
 * table than the one the step is given, which `table` names, comes from that table. A column the
 * step is given comes from the step that `made` says last made it, or else from `source`.
 */
export function columnHint(
  column: Column,
  table: string | null,
  made: ReadonlyMap<string, number>,
  source: string,
): string {
  const step = made.get(column.name);
  const from = table ?? (step === undefined ? source : `step ${String(step)}`);
  return `${column.name} · ${column.dtype} · from ${from}`;
}

/** Returns the words that say what supplies an input to the node. */
export function originWords(origin: OriginView): string {
  switch (origin.kind) {
    case 'node':
      return origin.name;
    case 'column':
      return `${origin.node} · column "${origin.column}"`;
    case 'parameter':
      return 'Parameters';
    default:
      return origin satisfies never;
  }
}

/** Returns the short description shown beside an input's name: how many columns a table has, a value's dtype, a list's inner dtype. */
export function inputDetail(input: InputView): string {
  switch (input.kind) {
    case 'table':
      return countedWords(input.columns.length, 'column');
    case 'value':
      return input.dtype;
    case 'list':
      return `list of ${input.dtype}`;
    default:
      return input satisfies never;
  }
}

/** Returns the lines that describe an input: what it is, where it comes from and what it holds. */
export function inputLines(input: InputView): string[] {
  const from = `from ${originWords(input.from)}`;
  switch (input.kind) {
    case 'table':
      return [
        `${input.name} · table`,
        from,
        ...input.columns.map((column) => `${column.name} · ${column.dtype}`),
      ];
    case 'value':
      return [`${input.name} · ${input.dtype}`, from, input.value ?? NULL_DASH];
    case 'list':
      return [`${input.name} · list of ${input.dtype}`, from, valuesLine(input.values)];
    default:
      return input satisfies never;
  }
}

/** Returns the lines that describe `source`, the table the steps begin from. */
export function sourceLines(source: SourceView): string[] {
  return [
    `${source.name} · table · the first step is given its rows`,
    `from ${originWords(source.from)}`,
    ...source.columns.map((column) => `${column.name} · ${column.dtype}`),
  ];
}
