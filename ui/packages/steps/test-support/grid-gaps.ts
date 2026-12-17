/**
 * @file Test support: runs the model's functions over every cell of the grid the host wrote and
 * returns the gaps it finds, which a test compares with the declared gaps. It is not part of the
 * package's front door.
 */

import type {
  AfterView,
  ArgumentView,
  ContextView,
  EntryView,
  LiteralView,
  InsertionPointView,
  OffersView,
  ParameterView,
} from '@dageist/host';
import { decodeCatalogue, decodeNode, decodeReadings } from '@dageist/host';

import catalogueFixture from '../../host/fixtures/catalogue.json';
import censusFixture from '../../host/fixtures/census.json';
import gridFixture from '../../host/fixtures/offers-grid.json';
import nodeInputsFixture from '../../host/fixtures/node-inputs.json';
import literalDateFixture from '../../host/fixtures/literal-date.json';
import literalExpressionFixture from '../../host/fixtures/literal-expression.json';
import literalBooleanFixture from '../../host/fixtures/literal-boolean.json';
import literalListFixture from '../../host/fixtures/literal-list.json';
import literalSampleValuesFixture from '../../host/fixtures/literal-sample-values.json';
import literalIntegerFixture from '../../host/fixtures/literal-integer.json';
import { decodeCensus } from '../../host/test-support/census';
import { allowedAt, decodeGrid } from '../../host/test-support/grid';
import type { Grid } from '../../host/test-support/grid';
import { indexCatalogue } from '../src/model/catalogue';
import type { Catalogue } from '../src/model/catalogue';
import { offersFields, settingOf } from '../src/model/controls';
import type { ExpressionView } from '../src/model/doc';
import type { Cover, Gap, RootKind } from '../src/model/limits';
import { FOUND_BY, coverKey } from '../src/model/limits';
import { methodFamilies, rootOffers } from '../src/model/offers';
import { valueDrawing } from '../src/model/words';
import { bare, calls, expressionFrom, col, input, lit } from './expressions';
import { actionsOfSlot, canPick, isDrawn, routeOf, wordsAt } from './insertionPoints';
import { sorted } from './sorted';

export const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));
export const census = decodeCensus(censusFixture);
export const grid = decodeGrid(gridFixture);
const node = decodeNode(nodeInputsFixture);

/** What an expression begins with, and which positions of the grid it leads to. */
export interface Root {
  readonly kind: RootKind;
  readonly name: string;
  readonly expression: ExpressionView;
  /**
   * Whether the position right after what the expression begins with is `after`: a value of this
   * class and shape, or a condition.
   */
  readonly leads: (after: AfterView) => boolean;
}

/**
 * A value position of one of the classes `dtypes` and of result length `resultLength`, or of any class where
 * `dtypes` is `null`.
 */
function valueAfter(
  dtypes: ReadonlySet<string> | null,
  resultLength: 'scalar' | 'frameLength' | 'counted',
): (after: AfterView) => boolean {
  return (after) =>
    after.kind === 'value' &&
    after.resultLength === resultLength &&
    (dtypes === null || dtypes.has(after.dtype));
}

/**
 * What the engine parses typed input as, by the kind it makes an expression begin with: the
 * parsings the host wrote for an integer, for a float, for a string, a date, a Boolean and a list,
 * each with the class of dtype the engine gave it and the string typed to make it.
 */
const LITERALS: ReadonlyMap<
  RootKind,
  { readonly literal: LiteralView; readonly dtypes: ReadonlySet<string> }
> = literalReadings();

/**
 * Reads the parsings of every `literal-*.json` the host wrote, by the kind each makes an expression
 * begin with.
 */
function literalReadings(): ReadonlyMap<
  RootKind,
  { readonly literal: LiteralView; readonly dtypes: ReadonlySet<string> }
> {
  const made = new Map<RootKind, { literal: LiteralView; dtypes: Set<string> }>();
  const fixtures: unknown[] = [
    literalIntegerFixture,
    literalExpressionFixture,
    literalDateFixture,
    literalBooleanFixture,
    literalListFixture,
    ...Object.values(literalSampleValuesFixture),
  ];
  for (const fixture of fixtures) {
    for (const reading of decodeReadings(fixture).readings) {
      if (reading.kind !== 'read' || reading.dtype === null) continue;
      const kind = literalRootKindOf(reading.literal);
      const held = made.get(kind) ?? { literal: reading.literal, dtypes: new Set<string>() };
      held.dtypes.add(reading.dtype);
      made.set(kind, held);
    }
  }
  return made;
}

/** Returns the kind a numeric, string, Boolean or list literal makes an expression begin with. */
function literalRootKindOf(literal: LiteralView): RootKind {
  switch (literal.kind) {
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
      return literal satisfies never;
  }
}

/** Returns the argument a document holds for a literal the engine parsed. */
function argumentOf(literal: LiteralView): ArgumentView {
  switch (literal.kind) {
    case 'integer':
    case 'float':
      return { kind: literal.kind, shown: literal.shown };
    case 'string':
      return { kind: 'string', value: literal.value };
    case 'boolean':
      return { kind: 'boolean', value: literal.value };
    case 'list':
      return { kind: 'list', items: literal.items.map(argumentOf) };
    default:
      return literal satisfies never;
  }
}

/**
 * Returns what an expression begins with that holds what was typed as `kind` parses, which the
 * host's parsings say.
 */
function literalRoot(kind: RootKind): Root {
  const found = LITERALS.get(kind);
  if (found === undefined) throw new Error(`the host wrote no reading of ${kind}`);
  const { literal, dtypes } = found;
  const value = argumentOf(literal);
  return {
    kind,
    name: literal.shown,
    expression: expressionFrom(calls(lit(value))),
    leads: valueAfter(dtypes, 'scalar'),
  };
}

/**
 * The first column of the table the steps begin from, the connected single value and the connected
 * list.
 */
const COLUMN = node.source.columns[0];
const VALUE = node.inputs.find((connected) => connected.kind === 'value');
const LIST = node.inputs.find((connected) => connected.kind === 'list');
if (COLUMN === undefined || VALUE === undefined || LIST === undefined) {
  throw new Error('the node fixture holds no field, no connected value or no connected list');
}

/**
 * Every function an expression begins with but `col` and `lit`, which are the column and the
 * literal.
 */
export const FUNCTIONS = [...catalogue.entries.values()].filter(
  (entry) => entry.applies === 'function' && entry.id !== 'polars.col' && entry.id !== 'polars.lit',
);

/**
 * Every kind of what an expression begins with that the editor has, as an expression with no
 * method after it.
 */
export const ROOTS: readonly Root[] = [
  {
    kind: 'column',
    name: COLUMN.name,
    expression: expressionFrom(calls(col(COLUMN.name))),
    leads: valueAfter(null, 'frameLength'),
  },
  {
    kind: 'connectedValue',
    name: VALUE.name,
    expression: expressionFrom(input(VALUE.name)),
    leads: valueAfter(null, 'scalar'),
  },
  {
    kind: 'connectedList',
    name: LIST.name,
    expression: expressionFrom(input(LIST.name)),
    // The values of another table: a count of their own, and not the rows of this one.
    leads: valueAfter(null, 'counted'),
  },
  literalRoot('literalInteger'),
  literalRoot('literalFloat'),
  literalRoot('literalString'),
  literalRoot('literalBoolean'),
  literalRoot('literalList'),
  // What a function gives is the engine's to say, so a function leads to every value position.
  ...FUNCTIONS.map((entry): Root => ({
    kind: 'function',
    name: entry.id,
    expression: expressionFrom(calls(bare(entry.id))),
    leads: (after) => after.kind === 'value',
  })),
  {
    kind: 'function',
    name: 'polars.when',
    expression: expressionFrom(calls(bare('polars.when'))),
    leads: (after) => after.kind === 'condition',
  },
];

/** What a run of the model over the grid found. */
export interface Found {
  /** The gaps found, by cover key, each with how many positions showed it. */
  readonly gaps: ReadonlyMap<string, { readonly cover: Cover; readonly cells: number }>;
  /** How many positions the grid holds. */
  readonly cells: number;
}

/** The engine's answer to `insertionPoint` as far as the grid says: every entry of `allowed` is allowed. */
function offersAt(insertionPoint: InsertionPointView, allowed: readonly string[]): OffersView {
  return {
    insertionPoint,
    entries: allowed.map((entry) => ({
      entry,
      verdict: {
        kind: 'allowed',
        result: null,
        resultLength: 'scalar',
        ending: { kind: 'allowed' },
      },
      argument: null,
      leftOut: null,
      unsetParameters: [],
    })),
  };
}

/** The entry the catalogue has under `id`; one it lacks is a gap of the grid itself. */
export function entryOf(id: string): EntryView {
  const found = catalogue.entries.get(id);
  if (found === undefined) throw new Error(`the catalogue lacks ${id}`);
  return found;
}

/** Returns a description of a parameter's control that is not drawn, as a kind of parameter. */
export function undrawnKind(parameter: ParameterView): string {
  return `${parameter.shape.shape} of ${parameter.kind.kind}`;
}

/**
 * Runs the model's functions for every cell of `grid`, everything an expression begins with that
 * leads to it and every entry allowed there, and returns the gaps it found.
 */
export function findGaps(
  over: Grid,
  using: Catalogue,
  roots: readonly Root[],
  contexts: readonly ContextView[],
): Found {
  const gaps = new Map<string, { cover: Cover; cells: number }>();
  const note = (cover: Cover): void => {
    const key = coverKey(cover);
    gaps.set(key, { cover, cells: (gaps.get(key)?.cells ?? 0) + 1 });
  };
  let cells = 0;

  // A position no word of the editor stands at is one gap, which covers every entry the engine
  // allows there: its cells are run and counted, and not asked entry by entry.
  const undrawn = new Set<ContextView>();
  for (const context of contexts) {
    if (wordsAt(using, context, 'root').length === 0) {
      note({ kind: 'context', outer: context.outer, nested: context.nested });
      undrawn.add(context);
    }
  }

  for (const [at, context] of over.contexts.entries()) {
    if (undrawn.has(context)) {
      cells += over.afters.length;
      continue;
    }
    const rootsHere = allowedAt(over, at, 0);
    for (const [kind, after] of over.afters.entries()) {
      cells += 1;
      const allowed = allowedAt(over, at, kind);
      if (allowed.length === 0) continue;
      const insertionPoint: InsertionPointView = { context, after };
      // Which entries a list has a row for here, which the engine allows.
      const view = offersAt(insertionPoint, allowed);
      const methods = new Set(
        methodFamilies(using, view)
          .flatMap((family) => family.offers)
          .flatMap((row) => (row.stoppedBy !== 'engine' ? [row.id] : [])),
      );
      // A function the editor declares no expression can begin with has a row that is disabled
      // with the editor's reason, which is no way to pick it.
      const functions = new Set(
        rootOffers(using, view).flatMap((row) => (row.stoppedBy === null ? [row.id] : [])),
      );

      // Whatever an expression begins with that leads here must have a way to add what the engine
      // allows after it.
      const leading = after.kind === 'root' ? [] : roots.filter((root) => root.leads(after));
      for (const root of leading) {
        if (!actionsOfSlot(valueDrawing(root.expression, true), false).add) {
          note({ kind: 'root', root: root.kind });
        }
      }

      // Every entry the engine allows must be one that can be picked, or made, here.
      for (const id of allowed) {
        const entry = using.entries.get(id);
        if (entry === undefined) {
          note({ kind: 'entry', entry: id });
          continue;
        }
        const route = routeOf(entry);
        let reached = canPick(using, entry, insertionPoint);
        if (reached && route.route === 'group' && route.group === 'methods') {
          reached = methods.has(id);
        }
        if (reached && route.route === 'group' && route.group === 'functions') {
          reached = functions.has(id);
        }
        // A method made with `when` is there only where the expression can begin with `when`.
        if (reached && route.route === 'with') reached = rootsHere.includes('polars.when');
        if (!reached) note({ kind: 'entry', entry: id });
      }
    }
  }

  // Every parameter of every entry the editor can pick must get a control.
  for (const entry of using.entries.values()) {
    if (!over.entries.includes(entry.id) || routeOf(entry).route === 'none') continue;
    for (const parameter of entry.parameters) {
      const setting = settingOf(entry, parameter);
      if (setting.by === 'unset') {
        note({ kind: 'parameter', entry: entry.id, parameter: parameter.name });
      } else if (
        (setting.by === 'argument' || setting.by === 'option') &&
        !isDrawn(setting.control)
      ) {
        note({ kind: 'parameterKind', of: undrawnKind(parameter) });
      } else if (
        (setting.by === 'argument' || setting.by === 'option') &&
        offersFields(setting.control)
      ) {
        // The names are those of the struct the walk reports at the method's position, which no
        // cell of the grid holds: a position has a class, and the fields are what the expression
        // before it carries.
        note({ kind: 'parameter', entry: entry.id, parameter: parameter.name });
      }
    }
  }
  return { gaps, cells };
}

/**
 * Returns the gaps found that `declared` lacks, and the gaps declared that were not found, by cover
 * key. The grid finds the gaps of an entry, a position, what an expression begins with, a
 * parameter and a kind of parameter; the other kinds are found by the tests that name them in
 * `FOUND_BY`.
 */
export function compare(
  discovered: Found,
  declared: readonly Gap[],
): { readonly undeclared: string[]; readonly stale: string[] } {
  const declaredKeys = new Set(
    declared.filter((gap) => FOUND_BY[gap.cover.kind] === 'grid').map((gap) => coverKey(gap.cover)),
  );
  return {
    undeclared: sorted([...discovered.gaps.keys()].filter((key) => !declaredKeys.has(key))),
    stale: sorted([...declaredKeys].filter((key) => !discovered.gaps.has(key))),
  };
}
