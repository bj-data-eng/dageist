/**
 * @file The requests of the view, as both of its transports send them. The test calls every
 * function of the host contract that sends a command, with one request of every kind in the
 * contract. It writes what the transports sent to `fixtures/requests.json`, and the tests of the
 * host read each request there with the types that serve it.
 *
 * The type check refuses this file while a command, a kind of a union in an `everyKind` list or a
 * field has no request. It does not find a new union by itself. Give each union that the contract
 * gains a list of its own, and send an object that can be null at least once as an object.
 */

import { afterEach, describe, expect, it, vi } from 'vitest';

import { bridgeHost } from './bridge';
import { browserWindows } from './browser-windows';
import {
  CONDITION_STATES,
  NESTED_CONTEXT_POSITIONS,
  OUTER_CONTEXT_POSITIONS,
  RESULT_LENGTHS,
  VALUE_TYPES,
} from './contract';
import type {
  AfterView,
  ArgumentRequest,
  CandidateRequest,
  ContextPositionView,
  EditLocation,
  DtypeView,
  EditRequest,
  ExpressionRequest,
  FilePurpose,
  FileView,
  FrameRequest,
  GraphEdit,
  Host,
  InsertionPointRequest,
  LiteralRequest,
  LiteralTargetKind,
  NodeKind,
  ReferenceView,
  RootRequest,
  SegmentView,
  SlotView,
  Takes,
  ValueRequest,
  WindowName,
} from './contract';
import { tauriHost } from './tauri';

/** What tells one request of a union from another: its tag, or the word itself. */
type KindOf<Request> = Request extends { readonly edit: infer Edit }
  ? Edit
  : Request extends { readonly kind: infer Kind }
    ? Kind
    : Request;

/** A request that leaves out none of its fields, so that the host reads each one. */
type Complete<Request> = { readonly [Field in keyof Request]-?: Complete<Request[Field]> };

/**
 * Returns a function that gives back the requests it is called with. The type check refuses the
 * call when a kind of `Request` is in none of them. It names the kind when the requests written out
 * come before the ones spread from another list.
 */
function everyKind<Request>() {
  return <const Listed extends ReadonlyArray<Complete<Request>>>(
    listed: Listed &
      ([Exclude<KindOf<Request>, KindOf<Listed[number]>>] extends [never]
        ? unknown
        : { readonly missing: Exclude<KindOf<Request>, KindOf<Listed[number]>> }),
  ): ReadonlyArray<Complete<Request>> => listed;
}

// No node of the host has this id, so the host reads a request and then refuses it.
const NODE = '00000000-0000-7000-8000-0000000000ff';

const SEGMENTS = everyKind<SegmentView>()([
  { kind: 'start' },
  { kind: 'writer' },
  { kind: 'parameter', name: 'exprs' },
  { kind: 'item', index: 0 },
  { kind: 'key', index: 0 },
  { kind: 'value', index: 0 },
  { kind: 'root' },
  { kind: 'method', index: 0 },
]);

const LOCATION: EditLocation = { stepIndex: 0, stepId: 'select', path: SEGMENTS };

const CONTEXT_POSITIONS = everyKind<ContextPositionView>()([
  ...OUTER_CONTEXT_POSITIONS.map((name) => ({ kind: 'outer', name }) as const),
  ...NESTED_CONTEXT_POSITIONS.map((name) => ({ kind: 'nested', name }) as const),
]);

const AFTER = everyKind<AfterView>()([
  { kind: 'root' },
  ...RESULT_LENGTHS.map(
    (resultLength) => ({ kind: 'value', dtype: 'Int64', resultLength }) as const,
  ),
  ...CONDITION_STATES.map((state) => ({ kind: 'condition', state }) as const),
]);

const INSERTION_POINT: InsertionPointRequest = {
  contextPositions: [{ kind: 'outer', name: 'select' }],
  after: { kind: 'root' },
  scalarAtSchemaResolution: false,
};

const INSERTION_POINTS: readonly InsertionPointRequest[] = [
  { ...INSERTION_POINT, contextPositions: CONTEXT_POSITIONS },
  ...AFTER.map((after) => ({ ...INSERTION_POINT, after })),
];

const FRAME: FrameRequest = { columns: ['quantity'], tables: ['products'] };

const LITERALS = everyKind<LiteralRequest>()([
  { kind: 'integer', value: 1 },
  { kind: 'float', value: 1.5 },
  { kind: 'string', value: 'open' },
  { kind: 'boolean', value: true },
  { kind: 'list', items: [{ kind: 'integer', value: 1 }] },
]);

const EXPRESSIONS = everyKind<ExpressionRequest>()([
  { kind: 'hole' },
  { kind: 'column', name: 'quantity' },
  { kind: 'input', name: 'rate' },
  ...LITERALS.map((literal) => ({ kind: 'literal', literal }) as const),
]);

const ROOTS = everyKind<RootRequest>()([
  { kind: 'hole' },
  { kind: 'input', name: 'rate' },
  { kind: 'column', name: 'quantity' },
  { kind: 'literal', literal: { kind: 'integer', value: 1 } },
]);

const VALUE: ValueRequest = { kind: 'integer', value: 1 };

const DTYPES = everyKind<DtypeView>()([
  { kind: 'simple', name: 'Int64' },
  { kind: 'datetime', timeUnit: 'us', timeZone: 'UTC' },
  { kind: 'datetime', timeUnit: 'ns', timeZone: null },
  { kind: 'duration', timeUnit: 'ms' },
  { kind: 'enum', categories: ['open', 'closed'] },
  { kind: 'list', inner: { kind: 'simple', name: 'Int64' } },
]);

const VALUES = everyKind<ValueRequest>()([
  { kind: 'columns', names: ['quantity'] },
  { kind: 'field', name: 'city' },
  VALUE,
  { kind: 'float', value: 1.5 },
  { kind: 'string', value: 'open' },
  { kind: 'boolean', value: true },
  { kind: 'boolean', value: null },
  { kind: 'choice', word: 'left' },
  ...DTYPES.map((dtype) => ({ kind: 'dtype', dtype }) as const),
  { kind: 'duration', value: '1d' },
  { kind: 'pattern', value: '[0-9]+' },
  { kind: 'timeZone', zone: 'UTC' },
  { kind: 'timeZone', zone: null },
  { kind: 'table', name: 'products' },
  { kind: 'path', value: '/orders.parquet' },
  { kind: 'pairs', pairs: [{ key: VALUE, value: VALUE }] },
  { kind: 'list', items: [VALUE] },
  { kind: 'pythonNone' },
  ...EXPRESSIONS.map((expression) => ({ kind: 'expression', expression }) as const),
]);

const EDITS = everyKind<EditRequest>()([
  { kind: 'addStep', at: 0, entry: 'LazyFrame.select', frame: FRAME },
  { kind: 'swapStep', step: LOCATION, entry: 'LazyFrame.select', frame: FRAME },
  { kind: 'removeStep', step: LOCATION },
  { kind: 'moveStep', step: LOCATION, to: 1 },
  { kind: 'clearArgument', location: LOCATION },
  { kind: 'addOption', call: LOCATION, parameter: 'descending' },
  { kind: 'setForItem', call: LOCATION, parameter: 'descending', item: 0, value: VALUE },
  { kind: 'insertItem', list: LOCATION, at: 0, item: VALUE },
  { kind: 'removeItem', item: LOCATION },
  { kind: 'moveItem', item: LOCATION, to: 1 },
  { kind: 'insertPredicate', list: LOCATION, at: 0 },
  { kind: 'insertGroup', list: LOCATION, at: 0, entry: 'polars.any_horizontal' },
  { kind: 'groupItems', list: LOCATION, entry: 'polars.any_horizontal' },
  { kind: 'ungroupItem', item: LOCATION },
  { kind: 'swapGroup', group: LOCATION, entry: 'polars.all_horizontal' },
  { kind: 'insertCase', condition: LOCATION, at: 0 },
  { kind: 'removeCase', condition: LOCATION, at: 0 },
  { kind: 'insertPair', pairs: LOCATION, at: 0, key: VALUE, value: VALUE },
  { kind: 'removePair', pair: LOCATION },
  { kind: 'movePair', pair: LOCATION, to: 1 },
  { kind: 'setRootFunction', expression: LOCATION, entry: 'polars.coalesce' },
  { kind: 'wrapExpression', location: LOCATION, entry: 'polars.coalesce' },
  { kind: 'removeMethod', method: LOCATION },
  { kind: 'moveMethod', method: LOCATION, to: 1 },
  { kind: 'insertGroupCall', step: LOCATION, at: 0, entry: 'GroupBy.having' },
  { kind: 'swapGroupCall', call: LOCATION, entry: 'GroupBy.agg' },
  { kind: 'removeGroupCall', call: LOCATION },
  ...VALUES.map((value) => ({ kind: 'setArgument', location: LOCATION, value }) as const),
  ...ROOTS.map((root) => ({ kind: 'setRoot', expression: LOCATION, root }) as const),
  ...[INSERTION_POINT, null].flatMap(
    (insertionPoint) =>
      [
        { kind: 'insertMethod', expression: LOCATION, at: 0, entry: 'Expr.abs', insertionPoint },
        { kind: 'swapMethod', method: LOCATION, entry: 'Expr.abs', insertionPoint },
      ] as const,
  ),
]);

const NODE_KINDS = everyKind<NodeKind>()(['source', 'transform', 'output', 'parameters']);
const TAKES = everyKind<Takes>()(['table', 'value', 'list']);
const FORMATS = everyKind<FileView['format']>()(['parquet', 'csv']);
const PURPOSES = everyKind<FilePurpose>()(['open', 'save']);
const WINDOWS = everyKind<WindowName>()(['steps']);

const SLOTS = everyKind<SlotView>()([
  { kind: 'table' },
  { kind: 'input', name: 'rate' },
  { kind: 'written' },
]);

const REFERENCE: ReferenceView = { kind: 'table', node: NODE };

const REFERENCES = everyKind<ReferenceView>()([
  REFERENCE,
  { kind: 'column', node: NODE, column: 'quantity' },
  { kind: 'parameter', node: NODE, name: 'rate' },
]);

const GRAPH_EDITS = everyKind<GraphEdit>()([
  { edit: 'add', kind: 'source', follows: null, name: null },
  { edit: 'remove', node: NODE },
  { edit: 'rename', node: NODE, name: 'orders' },
  { edit: 'setFile', node: NODE, file: null },
  { edit: 'disconnect', node: NODE, slot: { kind: 'table' } },
  { edit: 'removeInput', node: NODE, name: 'rate' },
  { edit: 'setParameter', node: NODE, name: 'rate', dtype: 'Int64', value: '1' },
  { edit: 'removeParameter', node: NODE, name: 'rate' },
  ...NODE_KINDS.map((kind) => ({ edit: 'add', kind, follows: NODE, name: 'orders' }) as const),
  ...FORMATS.map(
    (format) => ({ edit: 'setFile', node: NODE, file: { path: '/orders', format } }) as const,
  ),
  ...SLOTS.map((slot) => ({ edit: 'connect', node: NODE, slot, from: REFERENCE }) as const),
  ...REFERENCES.map((from) => ({ edit: 'connectNew', node: NODE, from }) as const),
  ...TAKES.map((takes) => ({ edit: 'addInput', node: NODE, name: 'rate', takes }) as const),
]);

const ARGUMENT: ArgumentRequest = {
  entry: 'Expr.shift',
  parameter: 'n',
  insertionPoint: INSERTION_POINT,
};

const CANDIDATES = everyKind<CandidateRequest>()([
  { kind: 'column', dtype: 'Int64' },
  { kind: 'input', dtype: 'Int64', list: false },
]);

const TARGETS = everyKind<LiteralTargetKind>()([
  { kind: 'expression' },
  { kind: 'duration' },
  { kind: 'pattern' },
  { kind: 'timeZone' },
  { kind: 'path' },
  ...VALUE_TYPES.map((type) => ({ kind: 'value', type }) as const),
]);

/** The functions of the host that send a command. The windows of the view exchange the messages. */
type Commands = Omit<Host, 'broadcast' | 'listen'>;

/** The arguments of each function that sends a command. */
type Arguments = { readonly [Name in keyof Commands]: Complete<Parameters<Commands[Name]>> };

/** The functions that send a command, by their arguments alone. */
type Senders = {
  readonly [Name in keyof Arguments]: (...sent: Arguments[Name]) => Promise<unknown>;
};

/** The arguments of each call that the test makes of a function, which are at least one call's. */
type Calls = {
  readonly [Name in keyof Arguments]: readonly [Arguments[Name], ...ReadonlyArray<Arguments[Name]>];
};

const BOUNDS = { x: 0, y: 0, width: null, height: null };

const CALLS: Calls = {
  coreIdentity: [[]],
  operationCatalogue: [[]],
  graph: [[]],
  retryEngine: [[]],
  engineMemory: [[]],
  editGraph: calls(GRAPH_EDITS, (edit) => [1, edit]),
  setNodeBounds: [
    [1, NODE, BOUNDS],
    [1, NODE, { ...BOUNDS, width: 200, height: 100 }],
  ],
  chooseFile: calls(PURPOSES, (purpose) => [purpose]),
  chooseFolder: [[]],
  openWorkspace: [['/no-such-workspace']],
  nodeInputs: [[NODE]],
  nodeDocument: [[NODE]],
  editDocument: calls(EDITS, (edit) => [NODE, 1, [edit]]),
  rowsAfterStep: [[NODE, 1, 'select', 1]],
  offersAt: calls(INSERTION_POINTS, (insertionPoint) => [insertionPoint]),
  wrapsAt: calls(INSERTION_POINTS, (insertionPoint) => [insertionPoint]),
  candidateFits: [
    [
      {
        rootContextPositions: INSERTION_POINT.contextPositions,
        argument: ARGUMENT,
        candidates: CANDIDATES,
      },
    ],
    [{ rootContextPositions: null, argument: null, candidates: CANDIDATES }],
  ],
  readLiteral: [
    [
      {
        text: '1',
        target: { kind: 'expression' },
        rootContextPositions: INSERTION_POINT.contextPositions,
        argument: ARGUMENT,
      },
    ],
    ...calls(TARGETS, (target): Arguments['readLiteral'] => [
      { text: '1', target, rootContextPositions: null, argument: null },
    ]),
  ],
  optionOffers: [['LazyFrame.join', [{ parameter: 'how', word: 'left' }]]],
  stepEntries: [[FRAME]],
  openSampleWorkingWindow: [[1]],
  openSampleResult: [[]],
  fetchTableBlock: [[{ offset: 0, length: 1, columns: ['quantity'] }]],
  openWindow: calls(WINDOWS, (name) => [name]),
};

/** The call that `argumentsOf` makes of each request of `requests`, which holds at least one. */
function calls<Request, Given>(
  requests: readonly Request[],
  argumentsOf: (request: Request) => Given,
): readonly [Given, ...Given[]] {
  const [first, ...rest] = requests.map(argumentsOf);
  if (first === undefined) throw new Error('there is no request to send');
  return [first, ...rest];
}

/** A command as a transport sends it. */
interface Sent {
  readonly command: string;
  readonly arguments: unknown;
}

function isFunction(name: string): name is keyof Arguments {
  return name in CALLS;
}

const FUNCTIONS = Object.keys(CALLS).filter(isFunction);

/** Makes each call of the function `name` on `host`. The stand-ins answer nothing it can decode. */
async function send<Name extends keyof Arguments>(
  host: Pick<Senders, Name>,
  name: Name,
): Promise<void> {
  const made: ReadonlyArray<Arguments[Name]> = CALLS[name];
  for (const sent of made) {
    // The order of the calls is the order of the requests in the file.
    await host[name](...sent).catch(() => undefined);
  }
}

/** What the function `name` sends through the bridge. */
async function sentThroughBridge(name: keyof Arguments): Promise<readonly Sent[]> {
  const sent: Sent[] = [];
  vi.stubGlobal('window', { open: () => null });
  vi.stubGlobal('fetch', async (path: string, init: { readonly body: string }) => {
    const body: unknown = JSON.parse(init.body);
    sent.push({ command: path.replace('/bridge/', ''), arguments: body });
    return Promise.resolve(new Response('null'));
  });
  await send(bridgeHost(), name);
  return sent;
}

/** What the function `name` sends through Tauri, whose arguments cross to the host as JSON. */
async function sentThroughTauri(name: keyof Arguments): Promise<readonly Sent[]> {
  const sent: Sent[] = [];
  const invoke = async (command: string, given: unknown = {}): Promise<unknown> => {
    const crossed: unknown = JSON.parse(JSON.stringify(given));
    sent.push({ command, arguments: crossed });
    return Promise.resolve(null);
  };
  vi.stubGlobal('window', { __TAURI__: { core: { invoke }, event: {} } });
  const host = tauriHost();
  if (host === null) throw new Error('the stand-in for Tauri is absent');
  await send(host, name);
  return sent;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('the requests of the view', () => {
  it.each(FUNCTIONS)('are the same through both transports from %s', async (name) => {
    const throughTauri = await sentThroughTauri(name);

    expect(throughTauri).toHaveLength(CALLS[name].length);
    // A browser opens its windows itself, so the bridge gets no command for them.
    expect(await sentThroughBridge(name)).toEqual(name in browserWindows() ? [] : throughTauri);
  });

  it('are the ones in the file that the host reads', async () => {
    const lines: string[] = [];
    for (const name of FUNCTIONS) {
      // The stand-in for Tauri is one global, so one function sends at a time.
      const sent = await sentThroughTauri(name);
      lines.push(...sent.map((request) => JSON.stringify(request)));
    }

    // Each request has a line of its own, and the formatter leaves the file as it is.
    await expect(
      `[\n${lines.join(',\n')}\n]\n`,
      'the view sends other requests than the file holds; docs/reference/host-snapshots.md says how to refresh it',
    ).toMatchFileSnapshot('../fixtures/requests.json');
  });
});
