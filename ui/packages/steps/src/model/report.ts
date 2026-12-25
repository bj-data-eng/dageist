/**
 * @file Prepares what the engine reports of a run for display, and nothing else: for each step of
 * the document the columns it is given and the columns it gives, which of them it added, the dtype
 * after the root of each expression and after each method, whether the step stays lazy, and
 * what is the matter with it, and where. The report and the document come from the host together,
 * so the locations in the report are locations in the document the editor draws. Everything here
 * is read off the report; no rule about a dtype, a column or a value is worked out in the view.
 */

import type {
  ArgumentView,
  CallView,
  CaseView,
  CauseView,
  ChangeView,
  ColumnChangeView,
  CountView,
  DocumentStepView,
  ErrorKind,
  InsertionPointView,
  LocationView,
  ResolutionView,
  RowsView,
  RunView,
  SegmentView,
  StepReportView,
  StructView,
} from '@dageist/host';
import { HostError } from '@dageist/host';

import type { Path, StepCalls } from './doc';
import { callInStep, namedArgumentOf, pathKey } from './doc';
import type { Schema } from './schema';
import { findColumn } from './schema';
import type { Outcome } from './latest';
import { valuesLine } from './values';

/**
 * The dtype after the root of an expression and after each of its methods, and where each method
 * stands; `null` where the engine gives none.
 */
export interface ExpressionDtypes {
  /** The dtype after the root of the expression. */
  readonly root: string | null;
  /** The dtype after each method, in order. */
  readonly methods: ReadonlyArray<string | null>;
  /**
   * The position of each method of the expression, then the position a method added at the end
   * would have, as the engine's walk reports them: what each follows. `null` where the engine could
   * not say. What may stand at a position is asked of the engine at it.
   */
  readonly insertionPoints: ReadonlyArray<InsertionPointView | null>;
  /**
   * The struct each of the positions follows, as the engine writes it; `null` where it follows
   * none.
   */
  readonly fields: ReadonlyArray<StructView | null>;
}

/** What a step is, as far as anyone knows. */
export type StepStatus =
  /** The engine accepts it. */
  | 'valid'
  /** The engine refused it. */
  | 'refused'
  /** A parameter of it is not set, so the engine walked it up to there and did not build it. */
  | 'incomplete'
  /** A step before it cannot be run, so it was not. */
  | 'notRun';

/** How many rows a step kept of those it was given, on the working window. */
export interface RowsKept {
  readonly received: number;
  readonly kept: number;
}

/** What the editor shows of one step. */
export interface PreparedStep {
  readonly id: string;
  readonly status: StepStatus;
  /** The columns the step is given. */
  readonly before: Schema;
  /** The columns the step gives; those it is given when it cannot be run. */
  readonly after: Schema;
  /** What the step works on in a few words, as the engine wrote it. */
  readonly summary: string;
  /** The columns the step added or replaced, as the engine reports them. */
  readonly changes: readonly ColumnChangeView[];
  /** How many rows the step kept of those it received, or `null` where the engine did not count them. */
  readonly rows: RowsKept | null;
  /** The first values of each column the step changed, by the column's name, each as one line. */
  readonly first: ReadonlyMap<string, string>;
  /** Whether the step stays in a lazy plan. */
  readonly lazy: boolean;
  /**
   * Why the engine could not run the step on the sample rows, in words, though it accepts the step:
   * it failed there, or a step before it did. `null` where there is none.
   */
  readonly rowsProblem: string | null;
  /**
   * What is the matter with the step, in words, or `null`: a refusal's statement, or what is said
   * of the refusal where it has none.
   */
  readonly problem: string | null;
  /** The lines that say more of the problem beneath it, in the order they are drawn. */
  readonly problemParts: readonly ProblemPart[];
  /** Where in the step the matter is, as a way from the step, or `null` where it is the whole step. */
  readonly problemAt: Path | null;
  /** The dtypes of each expression of the step, by the key of the way to it. */
  readonly expressionDtypes: ReadonlyMap<string, ExpressionDtypes>;
  /**
   * The ways to the arguments of the step and of the calls inside it that are set to what Polars
   * holds when they are not given, as the engine says, by key.
   */
  readonly atDefault: ReadonlySet<string>;
}

/** What the editor shows of a run. */
export interface PreparedRun {
  /** The columns of the table the steps begin from. */
  readonly source: Schema;
  /** One for each step of the document, in its order. */
  readonly steps: readonly PreparedStep[];
}

/** Returns the dtype a resolution gives, or `null` when it gives none. */
function dtypeOf(resolution: ResolutionView | undefined): string | null {
  return resolution?.kind === 'dtype' ? resolution.dtype : null;
}

/** Returns the way a location names, from its step. */
function pathOf(location: LocationView): Path {
  return location.path;
}

/**
 * Returns what the engine reports of each expression of a step by the key of its way: the dtypes
 * built, and the positions its walk reported for the methods, which a step it could not build, as
 * one with a hole, still has.
 */
function expressionDtypesOf(report: StepReportView): ReadonlyMap<string, ExpressionDtypes> {
  const found = new Map<string, ExpressionDtypes>();
  for (const expression of report.expressions) {
    found.set(pathKey(pathOf(expression.location)), {
      root: dtypeOf(expression.root),
      methods: expression.methods.map(dtypeOf),
      insertionPoints: [],
      fields: [],
    });
  }
  // A join's `on` is walked twice, as a left key and as a right key, so the walk holds two
  // expressions at its location, the left then the right; the first is read.
  const walked = new Set<string>();
  for (const expression of report.walk.expressions) {
    const key = pathKey(pathOf(expression.location));
    if (walked.has(key)) continue;
    walked.add(key);
    const held = found.get(key);
    found.set(key, {
      root: held?.root ?? null,
      methods: held?.methods ?? [],
      insertionPoints: expression.insertionPoints,
      fields: expression.fields,
    });
  }
  return found;
}

/**
 * Returns what the hint of the method at `index` of an expression says of what it is handed: the
 * dtype in and the dtype out where the engine built them, and otherwise, for a step the walk
 * refused, which is not planned, the class of the value the walk says the method follows. `null`
 * where the engine gives neither.
 */
export function methodHint(dtypes: ExpressionDtypes | undefined, index: number): string | null {
  if (dtypes === undefined) return null;
  const input = index === 0 ? dtypes.root : (dtypes.methods[index - 1] ?? null);
  if (input !== null) return `${input} → ${dtypes.methods[index] ?? 'does not fit'}`;
  const after = dtypes.insertionPoints[index]?.after;
  if (after?.kind !== 'value') return null;
  // The tables measure one struct of two fields, so the dtype of a struct is the one the engine
  // writes for what the walk carries, and not its class.
  return `after a value of dtype ${dtypes.fields[index]?.dtype ?? after.dtype}`;
}

/** Returns the first paragraph of `reason`, which is what Polars says before it prints its plan. */
function firstParagraph(reason: string): string {
  return (reason.split('\n\n')[0] ?? reason).trim();
}

/** One line that says more of what is the matter with a step, beneath what it is. */
export type ProblemPart =
  /** What the refused call was applied to: an expression and its dtype, or a parameter's name. */
  | { readonly kind: 'case'; readonly text: string; readonly dtype: string | null }
  /** dageist's own words of the case after the statement, such as a rule's clause. */
  | { readonly kind: 'detail'; readonly text: string }
  /** Polars' own error, quoted. */
  | { readonly kind: 'polars'; readonly text: string };

/**
 * Returns the lines that say more of a refusal for `cause` at a location whose case is `found`: the
 * case, then dageist's words of it and Polars' error where the refusal has a statement. A refusal
 * with no statement is drawn as its whole reason, which already holds them.
 */
function partsOf(cause: CauseView, found: CaseView | null): ProblemPart[] {
  const parts: ProblemPart[] = [];
  if (found !== null) parts.push({ kind: 'case', text: found.text, dtype: found.dtype });
  if (cause.kind === 'notAllowed' && cause.refusal.statement !== null) {
    const { detail, polars } = cause.refusal;
    if (detail !== null) parts.push({ kind: 'detail', text: detail });
    if (polars !== null) parts.push({ kind: 'polars', text: polars });
  }
  return parts;
}

/** Returns what a cause says, in words: a refusal's statement where it has one. */
function causeWords(cause: CauseView): string {
  switch (cause.kind) {
    case 'unknownTable':
      return `There is no table "${cause.name}".`;
    case 'unknownInput':
      return `There is no input "${cause.name}".`;
    case 'build':
      return firstParagraph(cause.reason);
    case 'notAllowed':
      return cause.refusal.statement ?? cause.refusal.reason;
    case 'polars':
      return firstParagraph(cause.reason);
    default:
      return cause satisfies never;
  }
}

/** Returns how a step is called in words: its number in the list `steps`, or `a step before it` where the list lacks it. */
function stepWords(steps: readonly DocumentStepView[], id: string): string {
  const at = steps.findIndex((step) => step.id === id);
  return at < 0 ? 'a step before it' : `step ${String(at + 1)}`;
}

/**
 * Returns how many rows a step kept, and the first values of what it changed, from how the engine
 * counted it. `before` are the steps ahead of it, which name the step that failed where the step
 * was not reached.
 */
function countOf(
  count: CountView,
  before: readonly DocumentStepView[],
): Pick<PreparedStep, 'rows' | 'first' | 'rowsProblem'> {
  switch (count.kind) {
    case 'notCounted':
      return { rows: null, first: new Map(), rowsProblem: null };
    case 'notReached':
      return {
        rows: null,
        first: new Map(),
        rowsProblem: `Not run on the sample rows: ${stepWords(before, count.failed)} failed on them.`,
      };
    case 'counted':
      return {
        rows: { received: count.received, kept: count.kept },
        first: new Map(count.first.map((column) => [column.name, valuesLine(column.values)])),
        rowsProblem: null,
      };
    case 'failed':
      return {
        rows: null,
        first: new Map(),
        rowsProblem: `Could not be run on the sample rows: ${firstParagraph(count.reason)}`,
      };
    default:
      return count satisfies never;
  }
}

/** What is not set in an incomplete step, in words. */
interface Unset {
  /** What it is: a parameter, an item of its list, or the expression of a name. */
  readonly what: string;
  /** The named expression or the item it is inside, or `null` where it is inside neither. */
  readonly inside: string | null;
}

/**
 * Returns what the entry or the item of `argument` that `segment` reaches is called, or `null` where
 * the parameter `parameter`, which holds `argument`, says enough: a list of one has no other item.
 */
function partWords(
  parameter: string,
  argument: ArgumentView | undefined,
  segment: SegmentView | undefined,
): string | null {
  if (segment?.kind === 'value' && argument?.kind === 'pairs') {
    const key = argument.pairs[segment.index]?.key;
    const name = key?.kind === 'columns' ? key.names[0] : undefined;
    return name === undefined || name === '' ? null : `the expression of \`${name}\``;
  }
  if (segment?.kind === 'item' && argument?.kind === 'list' && argument.items.length > 1) {
    return `item ${String(segment.index + 1)} of parameter \`${parameter}\``;
  }
  return null;
}

/** Returns what is not set at `path` of `step`, or `null` where the way names no parameter. */
function unsetAt(step: StepCalls, path: Path): Unset | null {
  let inside: string | null = null;
  let unset: Unset | null = null;
  for (const [at, segment] of path.entries()) {
    if (segment.kind !== 'parameter') continue;
    const call = callInStep(step, path.slice(0, at));
    const argument = call === null ? undefined : namedArgumentOf(call, segment.name);
    const part = partWords(segment.name, argument, path[at + 1]);
    unset = { what: part ?? `parameter \`${segment.name}\``, inside };
    // The outermost name or item is where it is looked for.
    inside ??= part;
  }
  return unset;
}

/**
 * What is said of a step that has to wait for the step called `blockedBy`: that step was refused,
 * or, where `incomplete` has it, what `incomplete` gives for it is not set.
 */
function waitingWords(
  steps: readonly DocumentStepView[],
  blockedBy: string,
  incomplete: ReadonlyMap<string, Unset | null>,
): string {
  const which = stepWords(steps, blockedBy);
  if (!incomplete.has(blockedBy)) return `Not run: ${which} was refused.`;
  const unset = incomplete.get(blockedBy) ?? null;
  return `Not run: ${unset?.what ?? 'an argument'} of ${which} is not set.`;
}

/** What is said of a step in which `unset` is not set, or one whose location names no parameter. */
function notSetWords(unset: Unset | null): string {
  if (unset === null) return 'An argument of the step is not set.';
  const { what, inside } = unset;
  const where = inside === null ? '' : `, in ${inside}`;
  return `${what.charAt(0).toUpperCase()}${what.slice(1)} is not set${where}.`;
}

/**
 * Prepares what the engine reported of the document whose steps are `steps`, for display. The
 * report is the host's of the very document, so each step's report is found by its index in the
 * list.
 */
export function prepareRun(steps: readonly DocumentStepView[], run: RunView): PreparedRun {
  const source: Schema = run.source;
  let before = source;
  // What is not set in each incomplete step, by the step's identifier.
  const incomplete = new Map<string, Unset | null>();
  const prepared: PreparedStep[] = [];
  for (const [index, report] of run.steps.entries()) {
    const base = {
      id: report.id,
      before,
      summary: report.summary,
      lazy: report.lazy,
      expressionDtypes: expressionDtypesOf(report),
      atDefault: new Set(report.atDefault.map((location) => pathKey(pathOf(location)))),
      ...countOf(report.count, steps.slice(0, index)),
    };
    const { outcome } = report;
    let result: PreparedStep;
    switch (outcome.status) {
      case 'valid':
        result = {
          ...base,
          status: 'valid',
          after: outcome.columns,
          changes: outcome.changes,
          problem: null,
          problemParts: [],
          problemAt: null,
        };
        break;
      case 'refused':
        result = {
          ...base,
          status: 'refused',
          after: before,
          changes: [],
          problem: causeWords(outcome.cause),
          problemParts: partsOf(outcome.cause, outcome.case),
          problemAt: pathOf(outcome.location),
        };
        break;
      case 'incomplete': {
        const step = steps[index];
        const unset = step === undefined ? null : unsetAt(step, pathOf(outcome.location));
        incomplete.set(report.id, unset);
        result = {
          ...base,
          status: 'incomplete',
          after: before,
          changes: [],
          problem: notSetWords(unset),
          problemParts: [],
          problemAt: pathOf(outcome.location),
        };
        break;
      }
      case 'notRun':
        result = {
          ...base,
          status: 'notRun',
          after: before,
          changes: [],
          problem: waitingWords(steps.slice(0, index), outcome.blockedBy, incomplete),
          problemParts: [],
          problemAt: null,
        };
        break;
      default:
        return outcome satisfies never;
    }
    prepared.push(result);
    before = result.after;
  }
  return { source, steps: prepared };
}

/** Returns whether the step changed the column `name`: it added it or replaced it, as the engine reports. */
export function isChanged(changes: readonly ColumnChangeView[], name: string): boolean {
  return changes.some((change) => change.name === name);
}

/** One thing the editor says is the matter with a step, and the lines that say more of it. */
export interface ProblemSaid {
  readonly text: string;
  readonly parts: readonly ProblemPart[];
}

/** What the editor says of a step beside its row. */
export type Saying =
  /** The engine ran the step on the rows and counted them, so the rows say what it did. */
  | { readonly says: 'rows' }
  /** Something is the matter, said in these lines, each with the lines that say more of it. */
  | { readonly says: 'problem'; readonly lines: readonly ProblemSaid[] }
  /** The step was not counted and nothing is said to be the matter: the row says nothing of it. */
  | { readonly says: 'nothing' };

/**
 * Returns what the editor says of `step` beside its row: the matter with it, with the lines that
 * say more of it, and what went wrong running it on the sample rows, or that its rows were counted,
 * or nothing.
 */
export function sayingOf(step: PreparedStep): Saying {
  const lines: ProblemSaid[] = [];
  if (step.problem !== null) lines.push({ text: step.problem, parts: step.problemParts });
  if (step.rowsProblem !== null) lines.push({ text: step.rowsProblem, parts: [] });
  if (lines.length > 0) return { says: 'problem', lines };
  return step.rows === null ? { says: 'nothing' } : { says: 'rows' };
}

/** One column a join added, with what the engine said of it. */
export interface AddedColumn {
  readonly name: string;
  readonly dtype: string;
  /** The first values of the column, as one line, or `null` where the engine ran no rows. */
  readonly first: string | null;
}

/** The columns a step changed in one way, by name, in the order of the table. */
export interface ColumnsChanged {
  readonly change: ChangeView | 'removed';
  readonly names: readonly string[];
}

/** What stands at the end of a step's row. */
export type RowEnd =
  /** The table the step gives: how many rows and columns it has, and what changed of its columns. */
  | {
      readonly kind: 'table';
      /** `null` where the engine did not count them. */
      readonly rows: number | null;
      readonly columns: number;
      /** The ways in which columns changed; one that no column changed in is not listed. */
      readonly changes: readonly ColumnsChanged[];
    }
  /** A join: the columns it adds. */
  | { readonly kind: 'join'; readonly added: readonly AddedColumn[] }
  /** A filter: how many rows it kept of those it was given. */
  | { readonly kind: 'kept'; readonly kept: number; readonly received: number }
  /** A step that groups: how many groups it gave from the rows it was given. */
  | { readonly kind: 'grouped'; readonly groups: number; readonly received: number };

/** Returns the columns that `result` added, replaced and removed. */
function columnsChanged(result: PreparedStep): readonly ColumnsChanged[] {
  const changed = (change: ChangeView): readonly string[] =>
    result.changes.filter((column) => column.change === change).map((column) => column.name);
  const removed = result.before
    .map((column) => column.name)
    .filter((name) => findColumn(result.after, name) === null);
  const all: readonly ColumnsChanged[] = [
    { change: 'added', names: changed('added') },
    { change: 'replaced', names: changed('replaced') },
    { change: 'removed', names: removed },
  ];
  return all.filter(({ names }) => names.length > 0);
}

/**
 * Returns what stands at the end of the row of the step `call`, which `result` reports, or `null`
 * where nothing does: the step was not accepted, or the engine did not count the rows it speaks of.
 */
export function rowEndOf(call: CallView, result: PreparedStep): RowEnd | null {
  if (result.status !== 'valid') return null;
  switch (call.entry) {
    case 'LazyFrame.join':
      return {
        kind: 'join',
        added: result.changes
          .filter((change) => change.change === 'added')
          .map(({ name }) => ({
            name,
            dtype: findColumn(result.after, name)?.dtype ?? '',
            first: result.first.get(name) ?? null,
          })),
      };
    case 'LazyFrame.filter':
      return result.rows === null
        ? null
        : { kind: 'kept', kept: result.rows.kept, received: result.rows.received };
    case 'LazyFrame.group_by':
      return result.rows === null
        ? null
        : { kind: 'grouped', groups: result.rows.kept, received: result.rows.received };
    default:
      return {
        kind: 'table',
        rows: result.rows?.kept ?? null,
        columns: result.after.length,
        changes: columnsChanged(result),
      };
  }
}

/**
 * Returns the dtype of the column `name` that the accepted step `result` gives, as the engine
 * reports it, or `null` where the step was not accepted or gives no such column.
 */
export function outputDtypeOf(result: PreparedStep, name: string): string | null {
  return result.status === 'valid' ? (findColumn(result.after, name)?.dtype ?? null) : null;
}

/** What the rows of a step show: the rows, or why there are none. */
export type RowsDisplay =
  | {
      readonly kind: 'rows';
      readonly columns: Schema;
      readonly rows: ReadonlyArray<ReadonlyArray<string | null>>;
    }
  | { readonly kind: 'message'; readonly text: string };

/**
 * Says why the engine gave no rows for a step, by the kind of the failure and
 * never by its message, except where the message is all there is to say.
 * `step` is what is known of the step asked for, when it is known.
 */
export function rowsFailure(kind: ErrorKind, message: string, step: PreparedStep | null): string {
  switch (kind) {
    case 'noSuchStep':
      return 'The selected step is not in the step document yet.';
    case 'notRun':
      return step?.problem ?? 'Not run: a step before it was refused.';
    case 'refused':
      return step?.problem ?? 'The selected step was refused.';
    case 'limit':
      return 'There are more rows than the preview can show.';
    case 'stale':
      return 'The steps changed; the rows are asked for again.';
    case 'unknownName':
    case 'failed':
    case 'engineStopped':
    case 'engineOutOfMemory':
    case 'enginePanicked':
    case 'engineUnavailable':
      return message;
    default:
      return kind satisfies never;
  }
}

/** What the host answered when asked for the rows after a step. */
export interface RowsAnswer {
  /** The step the rows were asked for. */
  readonly step: string;
  readonly outcome: Outcome<RowsView>;
}

/**
 * Returns what to show of the rows after the step `selectedId`: the rows, or
 * why there are none, and `null` while there is nothing to show yet. An answer
 * for another step is not shown, rows or failure, so choosing a step never
 * shows what was said of the one before it. `step` is what is known of the
 * chosen step.
 */
export function rowsToShow(
  answer: RowsAnswer | null,
  selectedId: string,
  step: PreparedStep | null,
): RowsDisplay | null {
  if (answer === null || answer.step !== selectedId) return null;
  const { outcome } = answer;
  if (outcome.ok) {
    return { kind: 'rows', columns: outcome.answer.columns, rows: outcome.answer.rows };
  }
  const { error } = outcome;
  return {
    kind: 'message',
    text:
      error instanceof HostError
        ? rowsFailure(error.kind, error.message, step)
        : error instanceof Error
          ? error.message
          : String(error),
  };
}
