/**
 * @file The two forms a parameter of pairs may take when it also takes one argument for every
 * entry, as `cast` takes its `dtypes`: pairs of a column and a dtype, or one dtype for every
 * column. The engine reads and keeps both; this file says which one a document holds, what turns
 * it into the other, and the words the editor uses for each. The turning is an edit of the whole
 * argument, which the engine makes and checks like any other.
 */

import type { ArgumentView, DtypeView, ParameterView, ValueRequest } from '@dageist/host';

import { dtypeName } from './dtypes';
import { dtypeArgument } from './requests';

/** Which form the parameter holds: pairs, or one argument for every entry. */
export type Form = 'pairs' | 'one';

/** One way of holding the parameter, as the list that names its form offers it. */
export interface FormChoice {
  readonly form: Form;
  /** What the row says. */
  readonly label: string;
  /** What the row adds to its words. */
  readonly note: string;
  /** Whether the document holds this form now. */
  readonly held: boolean;
  /** The argument that makes the parameter hold this form, or `null` where none can be made. */
  readonly request: ValueRequest | null;
  /** Why the form cannot be chosen, or `null` where it can. */
  readonly reason: string | null;
}

/** The words of a form: its name where it stands, and the row that offers it. */
interface FormWords {
  readonly name: string;
  readonly label: string;
  readonly note: string;
}

/** The dtype every dtype can be cast to. */
const STRING_DTYPE = 'String';

/** The words of the forms of a parameter of columns and dtypes. */
const DTYPE_WORDS: Readonly<Record<Form, FormWords>> = {
  pairs: {
    name: 'each column',
    label: 'each column on its own',
    note: 'a dtype for each column',
  },
  one: {
    name: 'every column',
    label: 'every column, one dtype',
    note: 'one dtype for every column',
  },
};

/**
 * Returns whether the parameter takes either form: pairs of a column and a dtype, or one dtype for
 * every column. No other parameter of pairs takes one argument for every entry.
 */
export function takesBothForms(parameter: ParameterView): boolean {
  const { kind } = parameter;
  return (
    kind.kind === 'pairs' &&
    kind.orOne?.kind === 'dtype' &&
    kind.key.kind === 'column' &&
    kind.value.kind === 'dtype'
  );
}

/** Returns the form `argument` is: one dtype where the document holds a dtype, otherwise pairs. */
export function formOf(argument: ArgumentView | undefined): Form {
  return argument?.kind === 'dtype' ? 'one' : 'pairs';
}

/** Returns the words that name `form` where it stands, such as `every column`. */
export function formName(form: Form): string {
  return DTYPE_WORDS[form].name;
}

/**
 * Returns the dtype the argument is, or the dtype of its first entry that holds one, which a cast
 * of every column is first given.
 */
function firstDtype(argument: ArgumentView | undefined): DtypeView | null {
  if (argument?.kind === 'dtype') return argument.dtype;
  if (argument?.kind !== 'pairs') return null;
  for (const entry of argument.pairs) {
    if (entry.value.kind === 'dtype') return entry.value.dtype;
  }
  return null;
}

/**
 * Returns the dtype a cast of every column is first given where none is held: `String`, or else the
 * first dtype the engine lists.
 */
function fallbackDtype(listed: readonly DtypeView[]): DtypeView | null {
  return listed.find((dtype) => dtypeName(dtype) === STRING_DTYPE) ?? listed[0] ?? null;
}

/**
 * Returns the two forms of the parameter, each as the row that holds the parameter in it. Pairs to
 * one dtype takes the dtype of the first entry that has one, or else `String` where the engine
 * lists it and the first dtype it lists where not; one dtype to pairs has no entries, since a dtype
 * for every column does not name a column.
 */
export function formChoices(
  argument: ArgumentView | undefined,
  listedDtypes: readonly DtypeView[],
): readonly FormChoice[] {
  const now = formOf(argument);
  const start = firstDtype(argument) ?? fallbackDtype(listedDtypes);
  const dtype: ValueRequest | null = start === null ? null : dtypeArgument(start);
  const pairs: ValueRequest = { kind: 'pairs', pairs: [] };
  return [
    {
      form: 'one',
      ...rowOf('one'),
      held: now === 'one',
      request: dtype,
      reason: dtype === null ? 'the engine lists no dtype' : null,
    },
    { form: 'pairs', ...rowOf('pairs'), held: now === 'pairs', request: pairs, reason: null },
  ];
}

function rowOf(form: Form): { readonly label: string; readonly note: string } {
  const { label, note } = DTYPE_WORDS[form];
  return { label, note };
}
