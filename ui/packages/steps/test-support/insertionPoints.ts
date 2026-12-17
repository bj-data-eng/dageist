/**
 * @file Test support: the grid test's statement of which words of the editor stand at a position
 * and which group of a list each entry is picked from. It is built from what the components call,
 * the groups a word lists, how an entry's parameters are set, the functions an expression begins
 * with and the parameters a step's head draws, but the components do not call it: they compose
 * their words by their structure, and this says what that structure puts at each position. It is
 * not part of the package's front door.
 */

import type {
  ContextView,
  EntryView,
  InsertionPointView,
  ParameterView,
  ContextPositionView,
} from '@dageist/host';

import type { Catalogue } from '../src/model/catalogue';
import { HEAD, VERBS, conditionId, groupedHeadOf, verbId } from '../src/model/catalogue';
import { isStep } from '../src/model/steps';
import type { ParameterControl } from '../src/model/controls';
import { settingOf } from '../src/model/controls';
import {
  COLUMN_ID,
  FURTHER_THEN,
  FURTHER_WHENS,
  LITERAL_ID,
  OTHERWISES,
  THEN,
} from '../src/model/doc';
import { AT_ROOT } from '../src/model/insertionPoint';
import type { Actions, Group, ListedWord, ValueDrawing } from '../src/model/words';
import { actionsOf, listsOf } from '../src/model/words';

/** Returns whether every argument a parameter holds has a drawing: none of its controls is `none`. */
export function isDrawn(control: ParameterControl): boolean {
  switch (control.shape) {
    case 'one':
      return control.one.control !== 'none';
    case 'columns':
      return true;
    case 'many':
      return control.each.control !== 'none';
    case 'pairs':
      return (
        control.key.control !== 'none' &&
        control.value.control !== 'none' &&
        control.orOne?.control !== 'none'
      );
    case 'perItem':
      return control.each !== 'none';
    default:
      return control satisfies never;
  }
}

/**
 * Returns whether the editor draws the outer position of `context`: the head of some step draws a
 * parameter that stands there, or the head of a step that groups draws one of a call after `group_by`.
 */
function outerIsDrawn(catalogue: Catalogue, context: ContextView): boolean {
  const stands = (parameter: ParameterView): boolean =>
    parameter.contextPosition?.kind === 'outer' && parameter.contextPosition.name === context.outer;
  return (
    VERBS.some((verb) =>
      (catalogue.entries.get(verbId(verb))?.parameters ?? []).some(
        (parameter) =>
          Object.values<string>(HEAD[verb]).includes(parameter.name) && stands(parameter),
      ),
    ) ||
    [...catalogue.entries.values()].some((entry) =>
      entry.parameters.some(
        (parameter) =>
          entry.grouped !== null &&
          groupedHeadOf(entry).some((held) => held.name === parameter.name) &&
          stands(parameter),
      ),
    )
  );
}

/** Returns whether the editor draws the nested position of `context`: the drawing of some entry sets a parameter that stands there. */
function nestedIsDrawn(catalogue: Catalogue, nested: string): boolean {
  return [...catalogue.entries.values()].some((entry) =>
    entry.parameters.some(
      (parameter) =>
        parameter.contextPosition?.kind === 'nested' &&
        parameter.contextPosition.name === nested &&
        ['argument', 'option', 'entry'].includes(settingOf(entry, parameter).by),
    ),
  );
}

/**
 * Returns whether an argument holds the innermost position of `context`, which is where an
 * expression begins there: the position of an entry's parameter that is drawn beside the method's
 * name, or the step's first parameter, as `settingOf` says.
 */
function argumentHolds(catalogue: Catalogue, context: ContextView): boolean {
  const innermost: ContextPositionView =
    context.nested === null
      ? { kind: 'outer', name: context.outer }
      : { kind: 'nested', name: context.nested };
  return [...catalogue.entries.values()].some((entry) =>
    entry.parameters.some(
      (parameter) =>
        parameter.contextPosition?.kind === innermost.kind &&
        parameter.contextPosition.name === innermost.name &&
        settingOf(entry, parameter).by === 'argument',
    ),
  );
}

/**
 * What `wordsAt` worked out, by catalogue and position, as a grid asks it for every entry of every
 * position.
 */
const REMEMBERED = new WeakMap<Catalogue, Map<string, readonly ListedWord[]>>();

/**
 * Returns the words of the editor that stand at a position of `context` and `kind` and list what
 * the engine allows there. Where an expression begins, a value slot stands wherever a step's head
 * or an option draws a parameter that holds one there, the word an expression begins with stands
 * with it, and the argument of a method stands where the position that holds the expression is
 * held by an argument of some entry, as the catalogue's parameter settings say.
 * After a value, a list adds a method after it and the name of a method that stands there swaps it.
 * Inside a condition the editor draws a `when` with its `then` and `otherwise` and lists nothing at
 * the positions between them. Where no position of the context is drawn, no word stands.
 */
export function wordsAt(
  catalogue: Catalogue,
  context: ContextView,
  kind: InsertionPointView['after']['kind'],
): readonly ListedWord[] {
  const key = `${context.outer}/${context.nested ?? ''}/${kind}`;
  const remembered = REMEMBERED.get(catalogue)?.get(key);
  if (remembered !== undefined) return remembered;
  const words = wordsOf(catalogue, context, kind);
  const held = REMEMBERED.get(catalogue) ?? new Map<string, readonly ListedWord[]>();
  held.set(key, words);
  REMEMBERED.set(catalogue, held);
  return words;
}

/** Works out the words that stand at a position; `wordsAt` remembers them. */
function wordsOf(
  catalogue: Catalogue,
  context: ContextView,
  kind: InsertionPointView['after']['kind'],
): readonly ListedWord[] {
  const drawn =
    outerIsDrawn(catalogue, context) &&
    (context.nested === null || nestedIsDrawn(catalogue, context.nested));
  if (!drawn || kind === 'condition') return [];
  if (kind === 'value') {
    return [
      { word: 'insertion', wraps: true },
      { word: 'method', options: false },
    ];
  }
  return [
    { word: 'value', fromPath: true },
    { word: 'root' },
    ...(argumentHolds(catalogue, context) ? [{ word: 'argument' } as const] : []),
  ];
}

/** How an entry is picked or made by the editor. */
export type Route =
  /** It is a row of this group of a list. */
  | { readonly route: 'group'; readonly group: Group }
  /** It is made with the function `via`: a `then` and an `otherwise` come with `when`. */
  | { readonly route: 'with'; readonly via: string }
  /** The editor has no way to pick or make it. */
  | { readonly route: 'none' };

/**
 * The methods the editor draws with `when`: the `then` of each case, the `when` of each further one
 * and the `otherwise`.
 */
const MADE_WITH_WHEN: ReadonlySet<string> = new Set([
  THEN,
  FURTHER_THEN,
  ...FURTHER_WHENS,
  ...OTHERWISES,
]);

/** Returns how the editor picks or makes `entry`. */
export function routeOf(entry: EntryView): Route {
  // A column is one `columns` picks and a literal one `values` does.
  if (entry.id === COLUMN_ID) return { route: 'group', group: 'columns' };
  if (entry.id === LITERAL_ID) return { route: 'group', group: 'values' };
  // Every other function begins an expression from the list of functions, and `when` is one of
  // them.
  if (entry.applies === 'function' || entry.id === conditionId('when')) {
    return { route: 'group', group: 'functions' };
  }
  if (MADE_WITH_WHEN.has(entry.id)) return { route: 'with', via: conditionId('when') };
  if (entry.applies === 'expression') return { route: 'group', group: 'methods' };
  // Every step the catalogue holds is offered in the list of steps.
  if (isStep(entry)) {
    return { route: 'group', group: 'steps' };
  }
  return { route: 'none' };
}

/**
 * Returns whether a person can pick or make `entry` at `insertionPoint`: a word stands there whose list
 * holds the group the entry is picked from, or, for a method made with a function, the function can
 * be picked where an expression begins in the same context and the position is inside a condition.
 */
export function canPick(
  catalogue: Catalogue,
  entry: EntryView,
  insertionPoint: InsertionPointView,
): boolean {
  const route = routeOf(entry);
  switch (route.route) {
    case 'group':
      return wordsAt(catalogue, insertionPoint.context, insertionPoint.after.kind).some((word) =>
        listsOf(word).includes(route.group),
      );
    case 'with': {
      const via = catalogue.entries.get(route.via);
      return (
        insertionPoint.after.kind === 'condition' &&
        via !== undefined &&
        canPick(catalogue, via, { context: insertionPoint.context, after: AT_ROOT })
      );
    }
    case 'none':
      return false;
    default:
      return route satisfies never;
  }
}

/**
 * Returns what can be done to the part a value slot draws for `drawing`: a value drawn as an
 * expression is drawn by the expression, whose part is the word it begins with, and one drawn as
 * one word by the slot, whose part is a word, which a method can follow where it is a connected
 * input or a literal.
 */
export function actionsOfSlot(drawing: ValueDrawing, removable = true): Actions {
  switch (drawing.drawn) {
    case 'expression':
      return actionsOf('root');
    case 'root':
      return actionsOf('rootWord', removable);
    case 'word':
      return actionsOf('word', removable);
    default:
      return drawing satisfies never;
  }
}
