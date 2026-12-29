/**
 * @file Test support: rebuilds every document of the corpus the host wrote from what the model
 * offers, and returns the parts it cannot build, which a test compares with the declared gaps. A
 * document is made of parts: the root of each expression, each method after it, each argument and
 * option, and each step. For each part this asks the functions the components call
 * whether the editor has an action that makes it: the root of an expression from the list at
 * its position, a method by adding after the part before it, an argument or an option from the
 * control its parameter gets, a step from the list of steps; whether a column of a second table that
 * an expression reads is offered there; and whether the step says something.
 * It is not part of the package's front door.
 */

import type {
  ArgumentView,
  CallView,
  EntryView,
  InputView,
  InsertionPointView,
  ParameterView,
  RootView,
  StepReportView,
  VerdictView,
  WalkedExpressionView,
} from '@dageist/host';

import type { CorpusDocument } from '../../host/test-support/corpus';
import { isOffered } from '../src/model/parts';
import { CONDITION_PREDICATES, HEAD, stepOptionParameters, verbOf } from '../src/model/catalogue';
import type { Catalogue } from '../src/model/catalogue';
import type { OneControl, ParameterControl } from '../src/model/controls';
import { controlOf, settingOf } from '../src/model/controls';
import { linesPath } from '../src/model/conditions';
import type { ExpressionView, Path } from '../src/model/doc';
import {
  ROOT_SEGMENT,
  columnNameOf,
  itemSegment,
  keySegment,
  methodSegment,
  parameterSegment,
  pathKey,
  under,
  valueSegment,
  whenOf,
  listedOf,
  namedArgumentOf,
} from '../src/model/doc';
import { tableReadBy } from '../src/model/inputs';
import type { Schema } from '../src/model/schema';
import type { Cover, Gap, RootKind } from '../src/model/limits';
import { FOUND_BY, coverKey } from '../src/model/limits';
import { methodFamilies, rootOffers } from '../src/model/offers';
import { headNames, offeredSteps } from '../src/model/steps';
import type { PreparedOffer } from '../src/model/offers';
import { AT_ROOT } from '../src/model/insertionPoint';
import { prepareRun, sayingOf } from '../src/model/report';
import type { PreparedStep } from '../src/model/report';
import { OFFERED_INPUTS, lineDrawing, listsOf } from '../src/model/words';
import { undrawnKind } from './grid-gaps';
import { canPick, isDrawn, partOfSlot, routeOf, wordsAt } from './insertionPoints';
import { sorted } from './sorted';

/** What a rebuild of the corpus found. */
export interface CorpusFound {
  /** The gaps found, by cover key, each with the parts that showed it. */
  readonly gaps: ReadonlyMap<string, { readonly cover: Cover; readonly pieces: string[] }>;
  /**
   * What is wrong that no gap can declare: a part the model should offer an action for and a kind
   * that disagrees with the control.
   */
  readonly failures: readonly string[];
  /** How many parts were rebuilt. */
  readonly pieces: number;
  /**
   * How many expressions the walk did not place, so that no list at their position could be asked.
   */
  readonly withoutContext: readonly string[];
}

/** Returns whether `value` is one value of the kind `control` draws, or why it is not. */
function oneFits(control: OneControl, value: ArgumentView): string | null {
  // A list that a parameter of an expression holds itself is drawn as a literal of that list.
  if (control.control === 'expression' && listedOf(value) !== null) return null;
  // Such an argument can name several columns, of which a control for one column shows the first.
  if (control.control === 'column' && value.kind === 'columns' && value.names.length > 1) {
    return `${String(value.names.length)} columns, where one column is drawn`;
  }
  const expected = ((): ReadonlyArray<ArgumentView['kind']> => {
    switch (control.control) {
      case 'expression':
        return ['expression'];
      case 'column':
        return ['columns'];
      case 'field':
        return ['field'];
      case 'literal':
        switch (control.type) {
          case 'integer':
            return ['integer'];
          case 'float':
            return ['float', 'integer'];
          case 'string':
          case 'date':
            return ['string'];
          case 'any':
          case 'anyorlist':
            return ['integer', 'float', 'string', 'boolean'];
          case 'duration':
            return ['duration'];
          case 'pattern':
            return ['pattern'];
          case 'timeZone':
            return ['timeZone'];
          case 'path':
            return ['path'];
          default:
            return control.type satisfies never;
        }
      case 'boolean':
        return ['boolean'];
      case 'choice':
        return ['choice'];
      case 'dtype':
        return ['dtype'];
      case 'timeZone':
        return ['timeZone'];
      case 'table':
        return ['table'];
      case 'none':
        return [];
      default:
        return control satisfies never;
    }
  })();
  return expected.includes(value.kind)
    ? null
    : `a ${value.kind}, where ${control.control} is drawn`;
}

/** Returns whether `value` is held as `control` holds a parameter, or why it is not. */
export function argumentFits(control: ParameterControl, value: ArgumentView): string | null {
  switch (control.shape) {
    case 'one':
      return oneFits(control.one, value);
    case 'columns':
      if (value.kind === 'columns') return null;
      return value.kind === 'list' && value.items.every((item) => item.kind === 'columns')
        ? null
        : `a ${value.kind}, where fields are drawn`;
    case 'many':
      if (value.kind !== 'list') return `a ${value.kind}, where a list is drawn`;
      for (const item of value.items) {
        const problem = oneFits(control.each, item);
        if (problem !== null) return `an item that is ${problem}`;
      }
      return null;
    case 'pairs': {
      // One argument for every entry, where the parameter takes one.
      if (control.orOne !== null && value.kind !== 'pairs') return oneFits(control.orOne, value);
      if (value.kind !== 'pairs') return `a ${value.kind}, where entries are drawn`;
      for (const entry of value.pairs) {
        const problem = oneFits(control.key, entry.key) ?? oneFits(control.value, entry.value);
        if (problem !== null) return `an entry that is ${problem}`;
      }
      return null;
    }
    case 'perItem':
      // One for each item of another parameter, or one for all of them.
      if (value.kind === 'list') {
        return value.items.every((item) => item.kind === 'boolean' || item.kind === 'choice')
          ? null
          : 'an item that is no Boolean or choice';
      }
      return value.kind === 'boolean' || value.kind === 'choice'
        ? null
        : `a ${value.kind}, where a Boolean or a choice for each item is drawn`;
    default:
      return control satisfies never;
  }
}

/** Returns the name of each column that an expression inside `value` reads by its name. */
function columnsNamed(value: ArgumentView): readonly string[] {
  const inCall = (call: CallView): readonly string[] => {
    const name = columnNameOf(call);
    return name === null ? call.arguments.flatMap((given) => columnsNamed(given.value)) : [name];
  };
  switch (value.kind) {
    case 'expression': {
      const root = value.root.kind === 'call' ? inCall(value.root.call) : [];
      return [...root, ...value.methods.flatMap(inCall)];
    }
    case 'list':
      return value.items.flatMap(columnsNamed);
    case 'pairs':
      return value.pairs.flatMap((entry) => [
        ...columnsNamed(entry.key),
        ...columnsNamed(entry.value),
      ]);
    case 'columns':
    case 'field':
    case 'integer':
    case 'float':
    case 'string':
    case 'boolean':
    case 'choice':
    case 'dtype':
    case 'duration':
    case 'pattern':
    case 'timeZone':
    case 'table':
    case 'path':
    case 'pythonNone':
      return [];
    default:
      return value satisfies never;
  }
}

/**
 * Returns the kind of the root `root` of an expression, which says whether the editor can add a
 * method after it.
 */
function rootKindOf(root: RootView, inputs: readonly InputView[]): RootKind | null {
  switch (root.kind) {
    case 'hole':
      return null;
    case 'input': {
      const input = inputs.find((held) => held.name === root.name);
      if (input?.kind === 'value') return 'connectedValue';
      return input?.kind === 'list' ? 'connectedList' : null;
    }
    case 'call': {
      if (columnNameOf(root.call) !== null) return 'column';
      if (root.call.entry === 'polars.lit') {
        switch (root.call.arguments[0]?.value.kind) {
          case 'integer':
            return 'literalInteger';
          case 'float':
            return 'literalFloat';
          case 'string':
            return 'literalString';
          case 'boolean':
            return 'literalBoolean';
          case 'list':
            return 'literalList';
          default:
            return 'function';
        }
      }
      return 'function';
    }
    default:
      return root satisfies never;
  }
}

/** The engine's answer for one entry at a position, as a list is built from it. */
function offersFor(insertionPoint: InsertionPointView, entry: string, verdict: VerdictView) {
  return {
    insertionPoint,
    entries: [{ entry, verdict, argument: null, leftOut: null, unsetParameters: [] }],
  };
}

/** The verdict a part is given where the walk was not asked: it stands. */
const ALLOWED: VerdictView = {
  kind: 'allowed',
  result: null,
  resultLength: 'scalar',
  ending: { kind: 'allowed' },
};

/** Rebuilds the documents of the corpus. */
class Rebuild {
  readonly gaps = new Map<string, { cover: Cover; pieces: string[] }>();
  readonly failures: string[] = [];
  readonly withoutContext: string[] = [];
  pieces = 0;
  /** The entry of the step being rebuilt. */
  private stepEntry = '';

  constructor(
    private readonly using: Catalogue,
    private readonly inputs: readonly InputView[],
  ) {}

  /** Notes a gap, with the part that showed it. */
  private gap(cover: Cover, piece: string): void {
    const key = coverKey(cover);
    const held = this.gaps.get(key);
    if (held === undefined) this.gaps.set(key, { cover, pieces: [piece] });
    else held.pieces.push(piece);
  }

  /** Notes a failure that no gap can declare. */
  private fail(piece: string, why: string): void {
    this.failures.push(`${piece}: ${why}`);
  }

  /** Rebuilds `document`. */
  document(held: CorpusDocument): void {
    const { start, steps, writer } = held.document;
    if (start !== null) this.gap({ kind: 'start', start: start.kind }, held.name);
    if (writer !== null) this.gap({ kind: 'writer' }, held.name);
    const prepared = prepareRun(steps, held.run);
    for (const [index, step] of steps.entries()) {
      const report = held.run.steps[index];
      const result = prepared.steps[index];
      if (report === undefined || result === undefined) {
        this.fail(held.name, `no report of step ${step.id}`);
        continue;
      }
      this.step(held.name, step.call, result, report);
    }
  }

  /** What the editor says of a step, and the step's own part and parameters. */
  private step(name: string, call: CallView, result: PreparedStep, report: StepReportView): void {
    const piece = `${name} › step ${report.id}`;
    this.stepEntry = call.entry;
    this.pieces += 1;
    if (sayingOf(result).says === 'nothing') {
      this.fail(piece, 'the editor says nothing of the step');
    }
    const entry = this.using.entries.get(call.entry);
    if (entry === undefined) {
      this.fail(piece, `the catalogue has no ${call.entry}`);
      return;
    }
    const verb = verbOf(call.entry);
    const route = routeOf(entry);
    const offered = offeredSteps(this.using);
    if (
      ![...offered.headed, ...offered.plain].includes(call.entry) ||
      route.route !== 'group' ||
      !listsOf({ word: 'newStep' }).includes(route.group)
    ) {
      // A step no list adds, though a document may hold it.
      this.gap({ kind: 'step', entry: call.entry }, piece);
      return;
    }
    const head =
      verb === null ? headNames(entry, call) : new Set(Object.values<string>(HEAD[verb]));
    const options = new Set(stepOptionParameters(this.using, call.entry).map((held) => held.name));
    for (const given of call.arguments) {
      const parameter = entry.parameters.find((held) => held.name === given.parameter);
      const at = `${piece} › ${given.parameter}`;
      if (parameter === undefined) {
        this.fail(at, 'the catalogue gives the step no such parameter');
        continue;
      }
      if (!head.has(given.parameter) && !options.has(given.parameter)) {
        this.gap({ kind: 'stepParameter', entry: call.entry, parameter: given.parameter }, at);
        continue;
      }
      this.secondTable(at, call, parameter, given.value, result.before);
      const line = given.parameter === CONDITION_PREDICATES && head.has(given.parameter);
      this.argument(
        at,
        parameter,
        given.value,
        under([], parameterSegment(given.parameter)),
        report,
        line,
      );
    }
  }

  /** Returns the columns of the connected table `name`. */
  private columnsOf(name: string): Schema {
    const table = this.inputs.find((input) => input.name === name);
    return table?.kind === 'table' ? table.columns : [];
  }

  /**
   * Notes a gap where an expression of an argument of the step `call` reads a column of the second
   * table that the step names, under its name or with the suffix after it, and the editor does not
   * offer it there. `before` is the columns the step is given.
   */
  private secondTable(
    piece: string,
    call: CallView,
    parameter: ParameterView,
    value: ArgumentView,
    before: Schema,
  ): void {
    const named = namedArgumentOf(call, 'other');
    if (named?.kind !== 'table') return;
    const second = this.columnsOf(named.name);
    const read = tableReadBy(parameter, call, null);
    const offered = read === null ? before : this.columnsOf(read);
    const given = namedArgumentOf(call, 'suffix');
    const suffix = given?.kind === 'string' ? given.value : '_right';
    const unoffered = columnsNamed(value).some(
      (name) =>
        !offered.some((column) => column.name === name) &&
        second.some((column) => column.name === name || `${column.name}${suffix}` === name),
    );
    if (unoffered) {
      this.gap({ kind: 'secondTable', entry: call.entry, parameter: parameter.name }, piece);
    }
  }

  /** An argument that fills a parameter the editor draws with a control: the kind it holds and the expressions inside it. */
  private argument(
    piece: string,
    parameter: ParameterView,
    value: ArgumentView,
    path: Path,
    report: StepReportView,
    line = false,
  ): void {
    this.pieces += 1;
    const control = controlOf(parameter);
    if (!isDrawn(control)) {
      this.gap({ kind: 'parameterKind', of: undrawnKind(parameter) }, piece);
      return;
    }
    const problem = argumentFits(control, value);
    if (problem !== null) this.fail(piece, `the control does not draw ${problem}`);
    this.inside(piece, value, path, report, line);
  }

  /**
   * The expressions inside an argument, in the list or the pairs that hold them. `line` says that
   * they are the tests of a condition, which a line draws as a column, a comparison and a value.
   */
  private inside(
    piece: string,
    value: ArgumentView,
    path: Path,
    report: StepReportView,
    line = false,
  ): void {
    switch (value.kind) {
      case 'expression':
        this.expression(piece, value, path, report, line);
        return;
      case 'list':
        for (const [at, item] of value.items.entries()) {
          this.inside(`${piece}[${String(at)}]`, item, under(path, itemSegment(at)), report, line);
        }
        return;
      case 'pairs':
        for (const [at, entry] of value.pairs.entries()) {
          const where = `${piece}[${String(at)}]`;
          this.inside(`${where} key`, entry.key, under(path, keySegment(at)), report);
          this.inside(`${where} value`, entry.value, under(path, valueSegment(at)), report);
        }
        return;
      case 'columns':
      case 'field':
      case 'integer':
      case 'float':
      case 'string':
      case 'boolean':
      case 'choice':
      case 'dtype':
      case 'duration':
      case 'pattern':
      case 'timeZone':
      case 'table':
      case 'path':
      case 'pythonNone':
        return;
      default:
        value satisfies never;
    }
  }

  /** The walk of the expression at `path`, which is the first where a join key is walked twice. */
  private walked(report: StepReportView, path: Path): WalkedExpressionView | null {
    const key = pathKey(path);
    return report.walk.expressions.find((held) => pathKey(held.location.path) === key) ?? null;
  }

  /**
   * Rebuilds an expression: its root, each method after the part before it, and what each is
   * given.
   */
  private expression(
    piece: string,
    expression: ExpressionView,
    path: Path,
    report: StepReportView,
    line = false,
  ): void {
    const walked = this.walked(report, path);
    const context = walked?.context ?? null;
    if (walked === null) {
      // The step was not run, so nothing of it was walked.
      this.withoutContext.push(piece);
    } else if (context === null) {
      // The walk reached the expression and named no position that holds it.
      const first = path[0];
      const parameter = first?.kind === 'parameter' ? first.name : '';
      this.gap({ kind: 'noContext', entry: this.stepEntry, parameter }, piece);
    }
    // The model's own preparation of the report gives the position of each method.
    const insertionPoints = walked?.insertionPoints ?? [];
    const calls = walked?.calls ?? [];
    this.pieces += 1;

    // A group is a line of a condition drawn as the word over its own lines, which are lines of a
    // condition too, groups included, and not as the function it is made with.
    const grouped = line ? lineDrawing(expression, this.using.comparisons) : null;
    if (grouped?.drawn === 'group') {
      if (grouped.group.lines !== undefined) {
        this.inside(`${piece} › lines`, grouped.group.lines, linesPath(path), report, true);
      }
      return;
    }

    // The root of the expression, from the list at the position of the root.
    const rootInsertionPoint: InsertionPointView | null =
      context === null ? null : { context, after: AT_ROOT, scalarAtSchemaResolution: false };
    const { root } = expression;
    switch (root.kind) {
      case 'hole':
        break;
      case 'input': {
        const input = this.inputs.find((held) => held.name === root.name);
        const offered = OFFERED_INPUTS.some((kind) => kind === input?.kind);
        const listed =
          rootInsertionPoint === null ||
          wordsAt(this.using, rootInsertionPoint.context, 'root').some((word) =>
            listsOf(word).includes('inputs'),
          );
        // An input that no list offers, a table, is one the engine refuses as the root of an
        // expression.
        const refused = report.outcome.status === 'refused' ? report.outcome.cause : null;
        const saidSo = refused?.kind === 'unknownInput' && refused.name === root.name;
        if ((!offered && !saidSo) || !listed) {
          this.fail(`${piece} › root`, `no list offers the input ${root.name}`);
        }
        break;
      }
      case 'call':
        // What a function that no list offers as a root is given cannot be set either.
        if (
          this.rootCall(`${piece} › root`, root.call, rootInsertionPoint, calls[0]?.verdict ?? null)
        ) {
          this.callArguments(`${piece} › root`, root.call, under(path, ROOT_SEGMENT), report);
        }
        break;
      default:
        root satisfies never;
    }

    // A test of a condition is drawn as a line: a column, a comparison and what it is compared
    // with.
    const drawing = line ? lineDrawing(expression, this.using.comparisons) : null;
    if (drawing?.drawn === 'condition') {
      this.pieces += 1;
      const [comparison] = expression.methods;
      if (comparison === undefined || !this.using.comparisons.has(comparison.entry)) {
        this.fail(
          `${piece} › comparison`,
          'a line of a condition holds no comparison the engine lists',
        );
        return;
      }
      this.callArguments(
        `${piece} › comparison`,
        comparison,
        under(path, methodSegment(0)),
        report,
      );
      return;
    }

    // Each method, by adding after the part before it.
    const made = whenOf(expression);
    for (const [at, method] of expression.methods.entries()) {
      const where = `${piece} › method ${String(at)} ${method.entry}`;
      this.pieces += 1;
      const comesWithWhen = made !== null && at < made.before;
      if (!comesWithWhen) this.addedAfterPrevious(where, expression, at);
      if (
        this.methodCall(where, method, insertionPoints[at] ?? null, calls[at + 1]?.verdict ?? null)
      ) {
        this.callArguments(where, method, under(path, methodSegment(at)), report);
      }
    }
  }

  /** Whether the editor can add a method after the part that stands before the method `at`. */
  private addedAfterPrevious(piece: string, expression: ExpressionView, at: number): void {
    if (at > 0) {
      if (!isOffered('method', 'add')) this.fail(piece, 'no method can be added after a method');
      return;
    }
    // The root of an expression, with no method after it, is drawn as the slot of a value draws it.
    const alone: ExpressionView = { ...expression, methods: [] };
    if (!isOffered(partOfSlot(alone), 'extend')) {
      const kind = rootKindOf(expression.root, this.inputs);
      if (kind === null) this.fail(piece, 'a method follows a root of no kind');
      else this.gap({ kind: 'root', root: kind }, piece);
    }
  }

  /**
   * The root call: its entry is picked from the list at the position of the root.
   */
  private rootCall(
    piece: string,
    call: CallView,
    insertionPoint: InsertionPointView | null,
    verdict: VerdictView | null,
  ): boolean {
    const entry = this.using.entries.get(call.entry);
    if (entry === undefined) {
      this.fail(piece, `the catalogue has no ${call.entry}`);
      return false;
    }
    if (insertionPoint === null) return true;
    if (!canPick(this.using, entry, insertionPoint)) {
      this.gap({ kind: 'entry', entry: call.entry }, piece);
      return false;
    }
    const rows = rootOffers(this.using, offersFor(insertionPoint, call.entry, verdict ?? ALLOWED));
    return this.rowIsRight(piece, entry, rows, verdict);
  }

  /**
   * The method: its entry is picked from the list that adds a method at the position the engine
   * reports.
   */
  private methodCall(
    piece: string,
    call: CallView,
    insertionPoint: InsertionPointView | null,
    verdict: VerdictView | null,
  ): boolean {
    const entry = this.using.entries.get(call.entry);
    if (entry === undefined) {
      this.fail(piece, `the catalogue has no ${call.entry}`);
      return false;
    }
    if (insertionPoint === null) return true;
    if (!canPick(this.using, entry, insertionPoint)) {
      this.gap({ kind: 'entry', entry: call.entry }, piece);
      return false;
    }
    const rows = methodFamilies(
      this.using,
      offersFor(insertionPoint, call.entry, verdict ?? ALLOWED),
    ).flatMap((family) => family.offers);
    return this.rowIsRight(piece, entry, rows, verdict);
  }

  /**
   * Whether a list has a row for an entry that the engine's verdict decides the state of. An entry
   * with no row is one no list offers, which is a gap.
   */
  private rowIsRight(
    piece: string,
    entry: EntryView,
    rows: readonly PreparedOffer[],
    verdict: VerdictView | null,
  ): boolean {
    // A call picked with another, as `then` and `otherwise` are with `when`, has no row of its own,
    // and a column and a literal are picked from `fields` and `values`, not from rows the engine
    // offers.
    const picked = routeOf(entry);
    if (picked.route !== 'group' || !['functions', 'methods'].includes(picked.group)) return true;
    const row = rows.find((held) => held.id === entry.id);
    if (row === undefined) {
      this.gap({ kind: 'entry', entry: entry.id }, piece);
      return false;
    }
    const refused = verdict?.kind === 'refused';
    if (refused !== (row.stoppedBy === 'engine')) {
      this.fail(piece, `the row of ${entry.id} is stopped by ${row.stoppedBy ?? 'no one'}`);
    }
    return true;
  }

  /** What a call is given: each argument, from the control its parameter gets. */
  private callArguments(piece: string, call: CallView, path: Path, report: StepReportView): void {
    const entry = this.using.entries.get(call.entry);
    if (entry === undefined) return;
    for (const given of call.arguments) {
      const parameter = entry.parameters.find((held) => held.name === given.parameter);
      const at = `${piece} › ${given.parameter}`;
      if (parameter === undefined) {
        this.fail(at, `the catalogue gives ${call.entry} no such parameter`);
        continue;
      }
      const setting = settingOf(entry, parameter);
      const inside = under(path, parameterSegment(given.parameter));
      switch (setting.by) {
        case 'entry':
          // The entry's own word sets it, as a column's name, a literal or a condition's tests.
          this.pieces += 1;
          this.inside(at, given.value, inside, report, given.parameter === CONDITION_PREDICATES);
          break;
        case 'unset':
          this.gap({ kind: 'parameter', entry: call.entry, parameter: given.parameter }, at);
          break;
        case 'unoffered':
          this.fail(at, 'the engine does not offer a parameter that the document holds');
          break;
        case 'argument':
        case 'option':
          this.argument(at, parameter, given.value, inside, report);
          break;
        default:
          setting satisfies never;
      }
    }
  }
}

/** Rebuilds `documents` from what the model offers, with the catalogue `using` and the `inputs` the documents are run with. */
export function rebuildCorpus(
  documents: readonly CorpusDocument[],
  inputs: readonly InputView[],
  using: Catalogue,
): CorpusFound {
  const rebuild = new Rebuild(using, inputs);
  for (const held of documents) rebuild.document(held);
  return {
    gaps: rebuild.gaps,
    failures: rebuild.failures,
    pieces: rebuild.pieces,
    withoutContext: rebuild.withoutContext,
  };
}

/**
 * Returns the gaps found that `declared` lacks, and the gaps declared of a kind the corpus finds
 * that were not found, by cover key. A gap of a kind that another test finds is accepted for a part
 * the corpus cannot build, and is not asked to be found.
 */
export function compareCorpus(
  found: CorpusFound,
  declared: readonly Gap[],
): { readonly undeclared: string[]; readonly stale: string[] } {
  const declaredKeys = new Set(declared.map((gap) => coverKey(gap.cover)));
  const ownKeys = declared
    .filter((gap) => FOUND_BY[gap.cover.kind] === 'corpus')
    .map((gap) => coverKey(gap.cover));
  return {
    undeclared: sorted([...found.gaps.keys()].filter((key) => !declaredKeys.has(key))),
    stale: sorted(ownKeys.filter((key) => !found.gaps.has(key))),
  };
}

/** The word the census uses for the root of an expression. */
function rootWord(root: RootView, inputs: readonly InputView[]): string {
  switch (root.kind) {
    case 'hole':
      return 'hole';
    case 'input': {
      const input = inputs.find((held) => held.name === root.name);
      if (input?.kind === 'value') return 'connectedValue';
      return input?.kind === 'list' ? 'connectedList' : `input ${root.name}`;
    }
    case 'call': {
      if (columnNameOf(root.call) !== null) return 'column';
      if (root.call.entry === 'polars.lit') {
        const kind = root.call.arguments[0]?.value.kind;
        if (kind === 'integer') return 'literal integer';
        if (kind === 'float') return 'literal float';
        if (kind === 'string') return 'literal string';
        if (kind === 'boolean') return 'literal boolean';
        if (kind === 'list') return 'literal list';
      }
      return `function ${root.call.entry}`;
    }
    default:
      return root satisfies never;
  }
}

/** What a corpus holds, in the words the checks of it use. */
export interface Held {
  /** Every entry any call of any document is of, a step, a root call or a method. */
  readonly entries: ReadonlySet<string>;
  /** Every step, by its entry. */
  readonly steps: ReadonlySet<string>;
  /** Every parameter given to a call, as the entry and the parameter. */
  readonly parameters: ReadonlySet<string>;
  /** The root of each expression, in the words of the census. */
  readonly roots: ReadonlySet<string>;
  /** The contexts the walk places an expression in, as `outer nested` or `outer alone`. */
  readonly contexts: ReadonlySet<string>;
  /** How many calls the documents hold, counting each step, root call and method. */
  readonly calls: number;
  /** The outcomes of a step the reports give. */
  readonly outcomes: ReadonlySet<string>;
  /** The causes of a refusal the reports give. */
  readonly causes: ReadonlySet<string>;
}

/** Reads what `documents` hold, from the documents and their reports alone. */
export function heldBy(documents: readonly CorpusDocument[], inputs: readonly InputView[]): Held {
  const entries = new Set<string>();
  const steps = new Set<string>();
  const parameters = new Set<string>();
  const roots = new Set<string>();
  const contexts = new Set<string>();
  const outcomes = new Set<string>();
  const causes = new Set<string>();

  let calls = 0;
  function inCall(call: CallView): void {
    calls += 1;
    entries.add(call.entry);
    for (const given of call.arguments) {
      parameters.add(`${call.entry} ${given.parameter}`);
      inValue(given.value);
    }
  }
  function inValue(value: ArgumentView): void {
    switch (value.kind) {
      case 'expression': {
        roots.add(rootWord(value.root, inputs));
        if (value.root.kind === 'call') inCall(value.root.call);
        value.methods.forEach(inCall);
        return;
      }
      case 'list':
        value.items.forEach(inValue);
        return;
      case 'pairs':
        for (const entry of value.pairs) {
          inValue(entry.key);
          inValue(entry.value);
        }
        return;
      default:
    }
  }

  for (const held of documents) {
    for (const step of held.document.steps) {
      steps.add(step.call.entry);
      inCall(step.call);
      // The calls on a group by that follow the call that groups hold what such a step is made of.
      step.methods.forEach(inCall);
    }
    for (const report of held.run.steps) {
      outcomes.add(report.outcome.status);
      if (report.outcome.status === 'refused') causes.add(report.outcome.cause.kind);
      for (const walked of report.walk.expressions) {
        const { context } = walked;
        if (context !== null) contexts.add(`${context.outer} ${context.nested ?? 'alone'}`);
      }
    }
  }
  return { entries, steps, parameters, roots, contexts, calls, outcomes, causes };
}

/** What the engine and the host list that a corpus is to hold. */
export interface Wanted {
  /** The entries that stand in an expression, which the grid lists. */
  readonly expressionEntries: readonly string[];
  /** The catalogue's entries, with their parameters. */
  readonly catalogue: Catalogue;
  /** The contexts of the grid. */
  readonly contexts: ReadonlyArray<{ readonly outer: string; readonly nested: string | null }>;
  /** The roots of an expression, in the census's words. */
  readonly roots: readonly string[];
  readonly outcomes: readonly string[];
  readonly causes: readonly string[];
}

/** Returns what `wanted` lists that `held` lacks, each as words that name it, sorted. */
export function missingFrom(held: Held, wanted: Wanted): string[] {
  const missing: string[] = [];
  for (const entry of wanted.expressionEntries) {
    if (!held.entries.has(entry)) missing.push(`entry ${entry}`);
  }
  for (const entry of wanted.catalogue.entries.values()) {
    if (entry.applies === 'frame' && !held.steps.has(entry.id)) missing.push(`step ${entry.id}`);
    for (const parameter of entry.parameters) {
      if (parameter.offered && !held.parameters.has(`${entry.id} ${parameter.name}`)) {
        missing.push(`parameter ${entry.id} ${parameter.name}`);
      }
    }
  }
  for (const context of wanted.contexts) {
    if (!held.contexts.has(`${context.outer} ${context.nested ?? 'alone'}`)) {
      missing.push(`context ${context.outer} ${context.nested ?? 'alone'}`);
    }
  }
  for (const root of wanted.roots) {
    if (!held.roots.has(root)) missing.push(`root ${root}`);
  }
  for (const outcome of wanted.outcomes) {
    if (!held.outcomes.has(outcome)) missing.push(`outcome ${outcome}`);
  }
  for (const cause of wanted.causes) {
    if (!held.causes.has(cause)) missing.push(`cause ${cause}`);
  }
  return sorted(missing);
}
