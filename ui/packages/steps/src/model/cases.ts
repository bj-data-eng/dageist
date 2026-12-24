/**
 * @file How the cases of a `when` are drawn, decided from the layout of the expression: the calls
 * that hold each case's predicates and value and where they are among the methods, which of the
 * cases can be taken away, and where a case that is added lands. A `when` draws each case as its
 * predicates and its value on lines of their own, one case after another, and the `otherwise` last,
 * with a faint word before it that adds a case.
 */

import type { CallView } from '@dageist/host';

import type { Path, WhenCase, WhenLayout } from './doc';
import { ROOT_SEGMENT, methodSegment, parameterSegment, under } from './doc';
import { CONDITION_PREDICATES } from './catalogue';

/** One case as it is drawn. */
export interface CaseDrawing {
  /**
   * The index among the methods of the one that holds the test, or `null` for the first case, whose
   * test the `when` call holds.
   */
  readonly whenIndex: number | null;
  /** The call that holds the predicates: the `when` call for the first case. */
  readonly whenCall: CallView;
  /** The index among the methods of the one that holds the value. */
  readonly thenIndex: number;
  /** The call that holds the value. */
  readonly thenCall: CallView;
  /** Which of the further cases it is, counted from the one after the first, or `null` for the first, which cannot be taken away. */
  readonly further: number | null;
}

/** Returns the cases of `layout` as they are drawn, in order. */
export function casesOf(layout: WhenLayout): readonly CaseDrawing[] {
  return layout.cases.map((held: WhenCase, index) => ({
    whenIndex: held.whenIndex,
    whenCall: held.whenCall,
    thenIndex: held.value,
    thenCall: held.thenCall,
    further: index === 0 ? null : index - 1,
  }));
}

/**
 * Returns the way from a step to the list of tests of a case of the expression at `path`: the
 * `predicates` of the root `when` for the first case, and those of the method that begins a
 * further one.
 */
export function predicatesPathOf(path: Path, held: CaseDrawing): Path {
  const owner =
    held.whenIndex === null
      ? under(path, ROOT_SEGMENT)
      : under(path, methodSegment(held.whenIndex));
  return under(owner, parameterSegment(CONDITION_PREDICATES));
}

/** Where a case that is added lands. */
export interface AddedCase {
  /** Which of the further cases it will be, counted from the one after the first: the number the engine's edit takes. */
  readonly at: number;
  /** The index among the methods that its test will be at. */
  readonly whenIndex: number;
}

/** Returns where a case added before the `otherwise` of `layout` lands: after the last case. */
export function addedCase(layout: WhenLayout): AddedCase {
  const last = layout.cases[layout.cases.length - 1];
  return { at: layout.cases.length - 1, whenIndex: (last?.value ?? -1) + 1 };
}
