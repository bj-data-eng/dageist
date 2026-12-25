/**
 * @file How a condition reads as groups and lines, and what the editor does to make it read
 * otherwise. A condition is a list of lines, all of which must hold. A line can be a group: a call
 * of `any_horizontal`, of which one line is enough, or of `all_horizontal`, with lines of its own
 * set in beneath it, as many levels deep as a person makes them. A list that holds one group and
 * nothing else is that group drawn at the head of the condition, so that the word over the lines
 * reads `any of` where the whole condition is one group of that kind.
 *
 * Which edit changes what a word says, which lines the list that adds one offers, and what taking
 * away the last line of a group does are decided here; the components send the edit.
 */

import type { ArgumentView, CallView } from '@dageist/host';

import type { ExpressionView, Path } from './doc';
import { conditionId } from './catalogue';
import {
  FURTHER_WHENS,
  ROOT_SEGMENT,
  expressionOf,
  namedArgumentOf,
  itemSegment,
  parameterSegment,
  pathKey,
  rootCall,
} from './doc';

/** What a group asks of its lines. */
export type GroupWord = 'all' | 'any';

/** The groups, in the order a list offers them. */
export const GROUP_WORDS: readonly GroupWord[] = ['all', 'any'];

/** The parameter of a group that holds its lines. */
export const GROUP_LINES = 'exprs';

/** The identifier the catalogue gives the function that makes a group of `word`. */
export function groupId(word: GroupWord): string {
  return word === 'all' ? 'polars.all_horizontal' : 'polars.any_horizontal';
}

/** Returns the group the function `entry` makes, or `null` for any other. */
export function groupWordOf(entry: string): GroupWord | null {
  return GROUP_WORDS.find((word) => groupId(word) === entry) ?? null;
}

/** What a group is called, as the word over its lines, and what it means. */
export function groupWording(word: GroupWord): {
  readonly text: string;
  readonly hint: string;
  /** The word that joins a line to the one before it. */
  readonly joiner: 'and' | 'or';
} {
  return word === 'all'
    ? { text: 'all of', hint: 'every predicate is true', joiner: 'and' }
    : { text: 'any of', hint: 'at least one predicate is true', joiner: 'or' };
}

/** A line of a condition that is a group. */
export interface ConditionGroup {
  readonly word: GroupWord;
  readonly call: CallView;
  /** What the call holds as its lines, or `undefined` where nothing is given. */
  readonly lines: ArgumentView | undefined;
}

/**
 * Returns the group `expression` is, when it is a call of a function that makes one and nothing
 * else: a group with a method after it is drawn as the expression it is.
 */
export function groupOf(expression: ExpressionView): ConditionGroup | null {
  const call = rootCall(expression.root);
  if (call === null || expression.methods.length > 0) return null;
  const word = groupWordOf(call.entry);
  return word === null ? null : { word, call, lines: namedArgumentOf(call, GROUP_LINES) };
}

/** Returns the way from a group to the list of its lines. */
export function linesPath(group: Path): Path {
  return [...group, ROOT_SEGMENT, parameterSegment(GROUP_LINES)];
}

/** Returns the items of a list of lines, or none where it is not given or is not a list. */
export function itemsOf(lines: ArgumentView | undefined): readonly ArgumentView[] {
  return lines?.kind === 'list' ? lines.items : [];
}

/**
 * Returns whether a condition with no predicate in it is a mistake, for the call `call` at
 * `callPath` that takes it, where the engine puts what is the matter with the step at `problemAt`.
 * A `when` needs a predicate or a keyword constraint. Of any other call the engine says whether it
 * runs without a predicate.
 */
export function emptyConditionIsWrong(
  call: CallView,
  callPath: Path,
  problemAt: Path | null,
): boolean {
  const constraints = namedArgumentOf(call, 'constraints');
  const constrained = constraints?.kind === 'pairs' && constraints.pairs.length > 0;
  const isWhen = call.entry === conditionId('when') || FURTHER_WHENS.has(call.entry);
  if (isWhen && !constrained) return true;
  return problemAt !== null && pathKey(problemAt) === pathKey(callPath);
}

/** How a condition is laid out: the word over its lines, and the list the lines are in. */
export interface ConditionLayout {
  /** The word that heads the lines. */
  readonly word: GroupWord;
  /** Whether the lines are the condition's own list, or the lines of the one group the list holds. */
  readonly held: 'list' | 'group';
  /** The way from the condition's list to the list of lines: nothing, or into the group. */
  readonly within: Path;
  /** What holds the lines, which is `undefined` where the condition is not given. */
  readonly lines: ArgumentView | undefined;
}

/**
 * Returns how the condition whose list is `list` is laid out: a list that holds one group alone is
 * that group, headed by its word; any other list is all of its lines.
 */
export function conditionLayoutOf(list: ArgumentView | undefined): ConditionLayout {
  const [only, ...rest] = itemsOf(list);
  const expression = rest.length === 0 ? expressionOf(only) : null;
  const group = expression === null ? null : groupOf(expression);
  if (group === null) return { word: 'all', held: 'list', within: [], lines: list };
  return {
    word: group.word,
    held: 'group',
    within: [itemSegment(0), ROOT_SEGMENT, parameterSegment(GROUP_LINES)],
    lines: group.lines,
  };
}

/** What changes where the person picks `picked` for the word that heads a condition. */
export type HeadChange =
  /** Nothing: the condition already reads so. */
  | { readonly change: 'keep' }
  /** Every line of the list becomes a line of one new group of `entry`. */
  | { readonly change: 'group'; readonly entry: string }
  /** The one group the list holds is taken apart into the list. */
  | { readonly change: 'ungroup' }
  /** The one group the list holds becomes a group of `entry`. */
  | { readonly change: 'swap'; readonly entry: string };

/** Returns what the engine is asked to do where `picked` is chosen for the word over the lines of `layout`. */
export function headChange(layout: ConditionLayout, picked: GroupWord): HeadChange {
  if (layout.word === picked) return { change: 'keep' };
  if (layout.held === 'list') return { change: 'group', entry: groupId(picked) };
  // A group of any is taken apart to read all of its lines again, which is what a list is; one of all is made any.
  return picked === 'all' ? { change: 'ungroup' } : { change: 'swap', entry: groupId(picked) };
}

/** What changes where the person picks `picked` for the word that heads a group that is a line. */
export type GroupChange =
  /** Nothing: the group already reads so. */
  | { readonly change: 'keep' }
  /** The group becomes a group of `entry`. */
  | { readonly change: 'swap'; readonly entry: string };

/** Returns what the engine is asked to do where `picked` is chosen for the word that heads the group `group`. */
export function groupChange(group: GroupWord, picked: GroupWord): GroupChange {
  return group === picked ? { change: 'keep' } : { change: 'swap', entry: groupId(picked) };
}

/** What a line that is added can be. */
export type LineKind = 'comparison' | 'any' | 'all' | 'expression';

/** One thing the list that adds a line offers. */
export interface LineChoice {
  readonly kind: LineKind;
  readonly label: string;
  readonly note: string;
}

/**
 * What the list that adds a line offers, in order: a test, a group of each kind, and an expression.
 */
export function lineChoices(): readonly LineChoice[] {
  return [
    { kind: 'comparison', label: 'column == value', note: 'a comparison' },
    ...GROUP_WORDS.map((word): LineChoice => ({
      kind: word,
      label: groupWording(word).text,
      note: `a group of predicates of its own where ${groupWording(word).hint}`,
    })),
    { kind: 'expression', label: '…', note: 'an expression of its own, ending in a comparison' },
  ];
}

/** Returns the group a line of `kind` is, or `null` for a line that is no group. */
export function groupOfKind(kind: LineKind): GroupWord | null {
  return kind === 'any' || kind === 'all' ? kind : null;
}

/** What taking away a line takes away. */
export type Removal =
  /** The line itself. */
  | 'line'
  /** The group the line is the last of, since a group with no line holds nothing. */
  | 'group';

/**
 * Returns what taking away a line takes away from a list of `count` lines: the line, or, where it
 * is the last of a group, the group, which is then no empty group left behind.
 */
export function removalOf(count: number, inGroup: boolean): Removal {
  return inGroup && count <= 1 ? 'group' : 'line';
}
