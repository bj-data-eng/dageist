/**
 * @file Which steps the editor offers, and what the head of a step that has none of its own draws.
 *
 * The catalogue holds the steps and the words for each. The eight steps with a head written for
 * them come first, in their order; every other step the catalogue holds follows, so that a step
 * added to the catalogue is offered with no change here. A step with no head of its own draws,
 * after its name, the parameters that are its structure: those it cannot be run without and those
 * the engine gave a value, in the form the step is added in, that Polars has no default for. Its
 * other parameters stay options added from its name. A parameter the catalogue does not offer is
 * never drawn. Whether any of it is accepted is the engine's to say, never this file's.
 */

import type { CallView, EntryView, ParameterView } from '@dageist/host';

import type { Catalogue } from './catalogue';
import { isByPosition } from './arguments';
import { CONDITION_PREDICATES, VERBS, verbId, verbOf } from './catalogue';
import { isRequired } from './controls';

/** The family the catalogue keeps the steps of a table in. */
const STEP_FAMILY = 'steps';

/** The steps the editor offers, in the order it offers them, in the two groups it lists them under. */
export interface OfferedSteps {
  /** The steps with a head written for them, in their own order. */
  readonly headed: readonly string[];
  /** Every other step the catalogue holds, ordered by the words the catalogue gives them. */
  readonly plain: readonly string[];
}

/** Returns the words the catalogue gives the step `entry`: its head, or else its name. */
function wordsOf(entry: EntryView): string {
  return entry.head ?? entry.name;
}

/** Returns whether `entry` is a step of a table, which the editor offers. */
export function isStep(entry: EntryView): boolean {
  return entry.family === STEP_FAMILY && entry.applies === 'frame';
}

/** Returns the identifiers of the steps the editor offers, from what the catalogue holds. */
export function offeredSteps(catalogue: Catalogue): OfferedSteps {
  const headed = VERBS.map((verb) => verbId(verb));
  const steps = catalogue.view.entries.filter(
    (entry) => isStep(entry) && verbOf(entry.id) === null,
  );
  steps.sort(
    (left, right) => wordsOf(left).localeCompare(wordsOf(right)) || left.id.localeCompare(right.id),
  );
  const plain = steps.map((entry) => entry.id);
  return { headed, plain };
}

/**
 * Returns whether `parameter` is part of the structure of a step that has no head of its own: one
 * the step cannot be run without, or one that has nothing to fall back on when it is not given
 * and is given. The first is drawn even before it has a value; the second only once the document
 * holds one, so an option the person added that has a default of its own stays an option.
 */
function isStructure(parameter: ParameterView, call: CallView): boolean {
  if (!parameter.offered) return false;
  // The tests of a condition are drawn as a condition is, whether or not one is there yet.
  if (isRequired(parameter) || parameter.name === CONDITION_PREDICATES) return true;
  return (
    parameter.defaultSetting === null &&
    call.arguments.some((named) => named.parameter === parameter.name)
  );
}

/** One parameter drawn in the head of a step, with the word that names it. */
export interface HeadParameter {
  readonly parameter: ParameterView;
  /** Its name, which is drawn before it, or `null` where it is written without one. */
  readonly label: string | null;
}

/** The kinds that say what they are: the columns, the expressions or the pairs a single parameter holds. */
const SELF_EXPLAINING = new Set<string>(['column', 'expression', 'pairs']);

/**
 * Returns the parameters the head of the step `call` of `entry` draws after the step's name, in the
 * order the catalogue lists them, or none for a step that has a head written for it. Each is
 * named by its words, except one that is written without its name, and a parameter that stands alone
 * and holds columns, expressions or pairs, which the step's own name already introduces.
 */
export function headParameters(entry: EntryView, call: CallView): readonly HeadParameter[] {
  if (verbOf(entry.id) !== null) return [];
  const drawn = entry.parameters.filter((parameter) => isStructure(parameter, call));
  return drawn.map((parameter) => ({
    parameter,
    label:
      isByPosition(entry, call, parameter) ||
      (drawn.length === 1 && SELF_EXPLAINING.has(parameter.kind.kind))
        ? null
        : parameter.shown,
  }));
}

/**
 * Returns the parameters of the step `call` of `entry` that its options row draws when they are
 * set: the options of the step, but those its head draws.
 */
export function optionRowsOf(
  options: readonly ParameterView[],
  entry: EntryView,
  call: CallView,
): readonly ParameterView[] {
  const drawn = new Set(headParameters(entry, call).map(({ parameter }) => parameter.name));
  return options.filter((parameter) => !drawn.has(parameter.name));
}

/**
 * Returns the names of the parameters of the step `call` of `entry` that its head draws by
 * structure, which a step with a head of its own does not have.
 */
export function headNames(entry: EntryView, call: CallView): ReadonlySet<string> {
  return new Set(headParameters(entry, call).map(({ parameter }) => parameter.name));
}
