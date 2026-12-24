/**
 * @file An expression: its root, then its methods, each behind a caret, written out as a line of
 * code. The root is a column, a connected input, or a function such as `when`, which is set out on
 * lines of its own: each case's condition and the value it gives after
 * the word `then`, a faint word that adds a case, the value after `otherwise`, and the expression's
 * methods carrying on from it on a last line. The word that names a thing, a method's name or the
 * root, opens the list it is swapped from and ends that list with adding a method after it and
 * taking it away. A method's name also drags it to another index among the expression's methods.
 * Taking away the root of an expression takes the whole expression away.
 *
 * What is drawn is the expression the document holds, and every pick is sent as an edit at the
 * location of what was picked, which the engine makes.
 */

import type { Plugins } from '@dnd-kit/abstract';
import {
  Accessibility,
  PointerActivationConstraints,
  PointerSensor,
  StyleInjector,
} from '@dnd-kit/dom';
import { DragDropProvider } from '@dnd-kit/react';
import { isSortable, useSortable } from '@dnd-kit/react/sortable';
import { Fragment, createContext, useCallback, useContext, useMemo, useState } from 'react';

import type { Look, OfferGroup, Tone } from '@dageist/design';
import type {
  ArgumentView,
  CallView,
  LiteralView,
  InsertionPointView,
  ValueRequest,
} from '@dageist/host';
import {
  Token,
  FreshContext,
  Hint,
  Line,
  Lines,
  Method,
  OfferList,
  SyntaxUnit,
  Popover,
  Seam,
  Picker,
  Word,
} from '@dageist/design';

import { useCandidateFits, useOffers, useOptions, useReadLiteral, useWraps } from './ask';
import type { FitSlot } from './ask';
import { useStepAt, useStepEdits } from './editor';
import { useCatalogue, useNode } from './EngineProvider';
import { usePreparedStep } from './engine';
import {
  columnGroup,
  inputGroup,
  listedGroups,
  methodGroups,
  rootFunctions,
  valueGroup,
  wrapFunctions,
} from './engineLists';
import { OptionRows, freshKey, optionOffers, useOptionToggle } from './Parameters';
import { RootFunction, markOpening, markOpeningAfterWrap } from './RootFunction';
import { useListState, useContextPositions } from './contextPositions';
import type { ExpressionBlocksProps, MethodInsertionProps } from './expressionDrawing';
import { ConditionBlocks, ValueSlot, useIsWrongAt } from './Values';
import { matches, offer, titled } from './offers';
import { useColumnHint } from './origins';
import type { Catalogue, ConditionWord } from './model/catalogue';
import {
  CONDITION_PREDICATES,
  argumentRule,
  conditionEntry,
  conditionId,
  elementEntry,
  methodId,
  methodNameOf,
  contextPositionOfParameter,
} from './model/catalogue';
import { addedCase, casesOf, predicatesPathOf } from './model/cases';
import { methodOptionParameters } from './model/controls';
import type { ExpressionView } from './model/doc';
import {
  ROOT_SEGMENT,
  expressionOf,
  columnNameOf,
  namedArgumentOf,
  itemSegment,
  methodSegment,
  parameterSegment,
  pathKey,
  shapeOf,
  under,
} from './model/doc';
import type { Path } from './model/doc';
import type { Schema } from './model/schema';
import { assertNever, findColumn } from './model/schema';
import { findInput, inputLines } from './model/inputs';
import type { PreparedOffer } from './model/offers';
import { chosenOptions } from './model/offers';
import { insertionPointRequest, rootRequest, within } from './model/insertionPoint';
import type { ExpressionDtypes } from './model/report';
import { methodHint } from './model/report';
import {
  columnArgument,
  inputArgument,
  listArgument,
  literalExpression,
  literalRoot,
} from './model/requests';
import { ROOT_FUNCTION_TONE, rootFunctionLayoutOf } from './model/rootFunctions';
import { dropOf, movesOf } from './model/moves';
import type { MoveOffer } from './model/moves';
import { holdsValue, wrapPathOf, wrapRequest } from './model/wraps';
import { OFFERED_INPUTS, actionsOf, expressionBodyOf, rootWordOf } from './model/words';

/** How every drag-and-drop area in the editor is set up. */
export interface DragSettings {
  readonly plugins?: (defaults: Plugins) => Plugins;
}

/**
 * Returns how dragging is set up for a page whose content security policy
 * accepts `styleNonce` for injected styles, or has no policy when it is
 * `null`. Dragging injects a few style rules; without a policy dnd kit's
 * defaults are right.
 */
export function dragSettingsFor(styleNonce: string | null): DragSettings {
  if (styleNonce === null) return {};
  return {
    plugins: (defaults: Plugins): Plugins => [
      ...defaults,
      StyleInjector.configure({ nonce: styleNonce }),
    ],
  };
}

/**
 * Returns `settings` for lists that are dragged by pointer alone. The accessibility plugin
 * announces keyboard drag instructions and writes `aria-roledescription` and `aria-describedby`
 * onto the button a thing is picked up by, and a list with no keyboard sensor cannot keep that
 * promise, so the plugin is left out: the buttons keep their own attributes. Such a list offers
 * its moves in a menu as well.
 */
export function pointerOnly(settings: DragSettings): DragSettings {
  return {
    ...settings,
    plugins: (defaults: Plugins): Plugins =>
      (settings.plugins?.(defaults) ?? defaults).filter((plugin) => plugin !== Accessibility),
  };
}

/** The drag-and-drop settings the editor's expressions share. */
export const DragSettingsContext = createContext<DragSettings>({});

/**
 * A method is dragged by its name, which is also the block that opens its
 * list. Dragging starts only after the pointer has moved, so a plain click
 * still opens the list.
 */
const METHOD_SENSORS = [
  PointerSensor.configure({
    activationConstraints: [new PointerActivationConstraints.Distance({ value: 6 })],
    preventActivation: () => false,
  }),
];

/**
 * The word of each method now drawn, by its group and index, for putting focus on a method that was
 * moved.
 */
const METHOD_BUTTONS = new Map<string, HTMLButtonElement>();

/** Returns what the methods of an expression are called where the person sees them. */
function methodNames(catalogue: Catalogue, calls: readonly CallView[]): readonly string[] {
  return calls.map(
    (call) => catalogue.entries.get(call.entry)?.name ?? methodNameOf(call.entry) ?? call.entry,
  );
}

/** Takes the word of a button that nothing places a list against. */
function keepNothing(): void {}

/**
 * Returns the position a call would stand at as the engine's request for it, or `null` where it is
 * not known.
 */
function insertionPointRequestOf(
  insertionPoint: InsertionPointView | null | undefined,
): ReturnType<typeof insertionPointRequest> | null {
  return insertionPoint === undefined || insertionPoint === null
    ? null
    : insertionPointRequest(insertionPoint);
}

/** Returns how an argument that is an expression, or that is not given, is shown as a word. */
function shownArgument(
  expression: ExpressionView | null,
  given: boolean,
  label: string,
): { label: string; tone: Tone; look: Look; wrong: boolean } {
  if (expression === null) {
    // An argument that is not given holds what Polars gives it, which is complete as it is.
    return { label, tone: 'value', look: 'none', wrong: given };
  }
  const shape = shapeOf(expression);
  switch (shape.kind) {
    case 'unset':
      return { label, tone: 'value', look: 'none', wrong: true };
    case 'column':
      return { label: shape.name, tone: 'column', look: 'plain', wrong: false };
    case 'input':
      return { label: shape.name, tone: 'input', look: 'plain', wrong: false };
    case 'literal':
      return {
        label: shape.shown,
        tone: 'value',
        look: shape.isString ? 'quoted' : 'plain',
        wrong: false,
      };
    case 'expression':
      return { label: '…', tone: 'function', look: 'plain', wrong: false };
    default:
      return assertNever(shape);
  }
}

interface ArgumentSlotProps {
  readonly call: CallView;
  /** What the catalogue says the method's argument is. */
  readonly rule: NonNullable<ReturnType<typeof argumentRule>>;
  /** The way to the call. */
  readonly callPath: Path;
  /** Where the method stands, as the engine reported it, or `null` where it did not. */
  readonly insertionPoint: InsertionPointView | null;
  readonly schema: Schema;
  /** Whether the engine refused the method. */
  readonly wrong: boolean;
}

/**
 * Draws an argument that takes an expression: a column, an input, or a literal. It opens the list
 * it is picked from, which offers what fits the method's parameter, as the engine says it does.
 * Every method's argument of this kind is drawn here.
 */
function ArgumentSlot({
  call,
  rule,
  callPath,
  insertionPoint,
  schema,
  wrong,
}: ArgumentSlotProps): React.JSX.Element {
  const node = useNode();
  const fresh = useContext(FreshContext);
  const columnHint = useColumnHint();
  const outer = useContextPositions();
  const list = useListState();
  const edits = useStepEdits();
  const step = useStepAt();
  const { parameter } = rule;
  const parameterPath = under(callPath, parameterSegment(parameter.name));
  const given = namedArgumentOf(call, parameter.name);
  const many = parameter.shape.shape === 'many';
  // The expression the argument is: a list of them holds the one the editor draws first.
  const held = many ? (given?.kind === 'list' ? given.items[0] : undefined) : given;
  const expression = expressionOf(held);
  const argumentPath = many ? under(parameterPath, itemSegment(0)) : parameterPath;
  const shown = shownArgument(expression, given !== undefined, parameter.shown);
  const column =
    expression === null
      ? null
      : (() => {
          const shape = shapeOf(expression);
          return shape.kind === 'column' ? findColumn(schema, shape.name) : null;
        })();
  // The argument stands in the context of the expression, and is the argument of the method where
  // the engine has reported where the method stands.
  const atRoot = within(outer, parameter.contextPosition);
  const slot: FitSlot | null =
    atRoot.length === 0 && insertionPoint === null
      ? null
      : {
          rootContextPositions: atRoot.length === 0 ? null : atRoot,
          argument:
            insertionPoint === null
              ? null
              : {
                  entry: call.entry,
                  parameter: parameter.name,
                  insertionPoint: insertionPointRequest(insertionPoint),
                },
        };
  const fits = useCandidateFits(slot, list.open, schema, node);
  const readings = useReadLiteral(
    list.open ? { text: list.typed, target: { kind: 'expression' }, slot } : null,
  );
  /** Puts what was picked where the argument is, or makes the argument if it was not given. */
  const set = (request: ValueRequest): void => {
    if (given === undefined) {
      void edits.setArgument(parameterPath, many ? listArgument([request]) : request);
    } else if (many && given.kind === 'list' && given.items.length === 0) {
      void edits.insertItem(parameterPath, 0, request);
    } else {
      void edits.setArgument(argumentPath, request);
    }
  };
  const offers = (typed: string): OfferGroup[] => {
    const rows = {
      schema,
      node,
      typed,
      fits,
      readings,
      inputs: OFFERED_INPUTS,
      onLiteral: (picked: LiteralView) => {
        set(literalExpression(picked));
      },
      onInput: (name: string) => {
        set(inputArgument(name));
      },
      onColumn: (name: string) => {
        set(columnArgument(name));
      },
    };
    return listedGroups(
      { word: 'argument' },
      {
        values: () => [valueGroup(rows)],
        inputs: () => [inputGroup(rows)],
        columns: () => [columnGroup(rows)],
      },
    );
  };
  return (
    <Hint lines={columnHint(column)} code={false}>
      <Picker
        label={shown.label}
        tone={shown.tone}
        look={shown.look}
        wrong={wrong || shown.wrong}
        openNow={fresh.id === freshKey(step.id, callPath)}
        describedAs={`${rule.shown} ${parameter.name}: ${parameter.hint}`}
        placeholder="Type a value, or search the columns"
        offers={offers}
        onOpenChange={list.onOpenChange}
        onType={list.onType}
      />
    </Hint>
  );
}

interface MethodTokenProps {
  /** The way to the call of the method in the step. */
  readonly path: Path;
  /** Where the method is among the methods of its expression. */
  readonly index: number;
  /** Where the method is among the methods of its group, counted from 0 as a drag counts them. */
  readonly groupIndex: number;
  readonly call: CallView;
  /**
   * The dtypes after the root of the expression and after each of its methods, when the engine has
   * reported them.
   */
  readonly dtypes: ExpressionDtypes | undefined;
  readonly schema: Schema;
  /** Opens the list of methods to put one after this one. */
  readonly onAddAfter: (syntaxUnit: HTMLElement) => void;
  /** The group the method may be dragged within. */
  readonly group: string;
  /**
   * The moves its list offers, to the indices they put it at among the methods of its expression.
   */
  readonly moves: readonly MoveOffer[];
}

/** Draws one method of an expression as a word behind its caret. */
function MethodToken({
  path,
  index,
  groupIndex,
  call,
  dtypes,
  schema,
  onAddAfter,
  group,
  moves,
}: MethodTokenProps): React.JSX.Element {
  const catalogue = useCatalogue();
  const edits = useStepEdits();
  const wrongAt = useIsWrongAt();
  const toggle = useOptionToggle(path);
  const entry = catalogue.entries.get(call.entry) ?? null;
  const rule = argumentRule(entry);
  // What the catalogue calls the method; a method it lacks keeps its Polars name.
  const shown = entry?.name ?? methodNameOf(call.entry) ?? call.entry;
  const dtypeHint = methodHint(dtypes, index);
  // Where the method stands, as the engine reported it: what may follow what comes before it.
  const insertionPoint = dtypes?.insertionPoints[index] ?? null;
  const wrong = wrongAt(path);
  const list = useListState();
  const offered = useOffers(
    list.open && insertionPoint !== null ? insertionPointRequest(insertionPoint) : null,
  );
  const optionsAsked = useOptions(
    list.open && entry !== null
      ? {
          entry: entry.id,
          chosen: chosenOptions(entry, call.arguments),
        }
      : null,
  );
  const { ref, handleRef, isDragSource } = useSortable({
    id: pathKey(path),
    index: groupIndex,
    group,
    type: `part:${group}`,
    accept: `part:${group}`,
    sensors: METHOD_SENSORS,
  });
  const moveActions = moves.map((move) => ({
    label: move.label,
    onPress: () => {
      // The method's word stays where it is while the methods around it change indices, so focus
      // is put on the word now at the index the method moved to once the edit is made, and
      // stays where it is when the edit was refused or did not go through.
      void edits.moveMethod(path, move.to).then((sent) => {
        if (sent.status !== 'edited') return;
        requestAnimationFrame(() => {
          METHOD_BUTTONS.get(`${group}:${String(move.to)}`)?.focus();
        });
      });
    },
  }));
  const keepWord = (element: HTMLButtonElement | null): void => {
    handleRef(element);
    const key = `${group}:${String(index)}`;
    if (element === null) METHOD_BUTTONS.delete(key);
    else METHOD_BUTTONS.set(key, element);
  };
  const swap = (picked: PreparedOffer): void => {
    void edits.swapMethod(path, picked.id, insertionPointRequestOf(insertionPoint));
  };
  const parameters = methodOptionParameters(entry);
  const given = new Set(call.arguments.map((held) => held.parameter));
  const actions = actionsOf('method');
  return (
    <Method ref={ref}>
      <Seam />
      <SyntaxUnit
        dragged={isDragSource}
        moves={moveActions}
        remove={
          actions.remove
            ? {
                label: `Remove ${shown}`,
                onPress: () => {
                  void edits.removeMethod(path);
                },
              }
            : null
        }
        add={actions.add ? { label: `Add a method after ${shown}`, onPress: onAddAfter } : null}
      >
        <Hint
          lines={[
            `${shown} · ${entry?.hint ?? 'not in the catalogue'}`,
            ...(dtypeHint === null ? [] : [dtypeHint]),
          ]}
          code={false}
        >
          <Picker
            label={shown}
            tone="function"
            look="plain"
            wrong={wrong}
            names
            describedAs={`Method ${shown}: swap it for another method, or move it`}
            placeholder="Search the methods"
            offers={(typed) =>
              // The parameters the method can be given, then the methods it can be swapped for.
              listedGroups(
                { word: 'method', options: parameters.length > 0 },
                {
                  options: () => [optionOffers(parameters, given, typed, toggle, optionsAsked)],
                  methods: () =>
                    methodGroups(
                      catalogue,
                      offered,
                      insertionPoint !== null,
                      typed,
                      (_name, picked) => {
                        swap(picked);
                      },
                    ),
                },
              )
            }
            onOpenChange={list.onOpenChange}
            onType={list.onType}
            buttonRef={keepWord}
          />
        </Hint>
        {rule !== null && (
          <ArgumentSlot
            call={call}
            rule={rule}
            callPath={path}
            insertionPoint={insertionPoint}
            schema={schema}
            wrong={wrong}
          />
        )}
        <OptionRows
          entry={entry}
          call={call}
          callPath={path}
          parameters={parameters}
          around={{
            schema,
            items: () => [],
            method:
              entry === null
                ? undefined
                : {
                    entry: entry.id,
                    insertionPoint,
                    fields: dtypes?.fields[index]?.fields ?? null,
                  },
          }}
          layout="inline"
        />
        {entry === null && (
          <span className="font-sans text-xs text-wrong">{`not in the catalogue as ${methodId(shown)}`}</span>
        )}
      </SyntaxUnit>
    </Method>
  );
}

/**
 * Where a method is about to be added: its index among the methods and the word its list opens
 * from.
 */
interface Insertion {
  readonly at: number;
  readonly anchor: HTMLElement;
}

/**
 * Draws the list of methods that may follow what stands before the index `at` of the expression
 * at `path`, as the engine says of the position its walk reported, and adds the one that is picked.
 */
export function MethodInsertion({
  path,
  at,
  anchor,
  onDone,
}: MethodInsertionProps): React.JSX.Element {
  const catalogue = useCatalogue();
  const fresh = useContext(FreshContext);
  const edits = useStepEdits();
  const step = useStepAt();
  const dtypes = usePreparedStep()?.expressionDtypes.get(pathKey(path));
  // What may stand where a method would be added, as the engine says of the position it reported.
  const insertionPoint = dtypes?.insertionPoints[at] ?? null;
  const inserting = useOffers(
    insertionPoint === null ? null : insertionPointRequest(insertionPoint),
  );
  // Where the expression so far has a value, the functions that may hold it are asked of the engine
  // too.
  const wrapping = useWraps(wrapRequest(insertionPoint));
  return (
    <Popover anchor={anchor} onDismiss={onDone}>
      <OfferList
        placeholder="Search the methods"
        groups={(typed) =>
          listedGroups(
            { word: 'insertion', wraps: holdsValue(insertionPoint) },
            {
              methods: () =>
                methodGroups(
                  catalogue,
                  inserting,
                  insertionPoint !== null,
                  typed,
                  (_name, picked) => {
                    fresh.mark(freshKey(step.id, under(path, methodSegment(at))));
                    void edits.insertMethod(
                      path,
                      at,
                      picked.id,
                      insertionPointRequestOf(insertionPoint),
                    );
                  },
                ),
              wraps: () =>
                wrapFunctions(catalogue, wrapping, insertionPoint !== null, typed, (id) => {
                  markOpeningAfterWrap(fresh, step.id, path, catalogue.entries.get(id) ?? null);
                  void edits.wrapExpression(wrapPathOf(path, at), id);
                }),
            },
          )
        }
        keepOpen={false}
        wide={false}
        onDone={onDone}
      />
    </Popover>
  );
}

/** Returns the word a condition's entry is shown by, with its hint, and whether the catalogue lacks it. */
function wordOfCondition(
  catalogue: Catalogue,
  which: ConditionWord,
): { text: string; hint: string; lacking: boolean } {
  const found = conditionEntry(catalogue, which);
  return {
    text: found?.name ?? which,
    hint: found?.hint ?? 'not in the catalogue',
    lacking: found === null,
  };
}

/**
 * Draws `expression` as its root and its methods. The parts sit directly in their row, so a long
 * expression breaks before a caret and never drops to a new line as a whole.
 */
export function ExpressionBlocks({
  expression,
  path,
  schema,
  onRemove,
}: ExpressionBlocksProps): React.JSX.Element {
  const settings = useContext(DragSettingsContext);
  const partSettings = useMemo(() => pointerOnly(settings), [settings]);
  const catalogue = useCatalogue();
  const node = useNode();
  const fresh = useContext(FreshContext);
  const columnHint = useColumnHint();
  const prepared = usePreparedStep();
  const edits = useStepEdits();
  const step = useStepAt();
  const wrongAt = useIsWrongAt();
  const contextPositions = useContextPositions();
  const dtypes = prepared?.expressionDtypes.get(pathKey(path));
  const [insertion, setInsertion] = useState<Insertion | null>(null);
  // How many drags have ended in a move: the methods are drawn again from scratch after each.
  const [round, setRound] = useState(0);
  const redraw = useCallback(() => {
    setRound((last) => last + 1);
  }, []);
  // An expression whose function must be given nothing opens its list of methods as soon as it is
  // shown.
  const [opensMethods, setOpensMethods] = useState(
    () => fresh.id === `${freshKey(step.id, path)}:method`,
  );
  const closeList = useCallback(() => {
    setInsertion(null);
    setOpensMethods(false);
  }, []);
  const { root, methods } = expression;
  const expressionBody = expressionBodyOf(expression);
  const when = expressionBody.body === 'when' ? expressionBody.layout : null;
  // The methods of the condition (its `then`, further `when`/`then` pairs and `otherwise`) come
  // first, and the other methods after them.
  const before = when?.before ?? 0;
  const otherMethods = methods.slice(before);
  const rootPath = under(path, ROOT_SEGMENT);
  const rootWrong = wrongAt(rootPath);
  const rootCall = root.kind === 'call' ? root.call : null;
  const name = rootCall === null ? null : columnNameOf(rootCall);
  const rootName = name ?? (root.kind === 'input' ? root.name : '');
  const unset = root.kind === 'hole';
  const rootInput = root.kind === 'input' ? findInput(node, root.name) : null;
  const column = name === null ? null : findColumn(schema, name);
  // The root word of the expression, which that first list of methods opens against.
  const [rootWord, setRootWord] = useState<HTMLElement | null>(null);
  const adding: Insertion | null =
    insertion ??
    (opensMethods && rootWord !== null ? { at: methods.length, anchor: rootWord } : null);
  // What may be the root of the expression: the functions, the connected inputs and the columns
  // the engine allows.
  const rootList = useListState();
  const rootKnown = contextPositions.length > 0;
  // A root function has options, which are set from the word it is named by.
  const rootEntry = rootCall === null ? null : (catalogue.entries.get(rootCall.entry) ?? null);
  const rootFunctionLayout = rootFunctionLayoutOf(rootEntry);
  const toggleRootOption = useOptionToggle(rootPath);
  const rootOptionsAsked = useOptions(
    rootList.open && expressionBody.body === 'function' && rootEntry !== null && rootCall !== null
      ? { entry: rootEntry.id, chosen: chosenOptions(rootEntry, rootCall.arguments) }
      : null,
  );
  const rootOffers = useOffers(rootList.open && rootKnown ? rootRequest(contextPositions) : null);
  const rootFits = useCandidateFits(
    rootKnown ? { rootContextPositions: contextPositions, argument: null } : null,
    rootList.open,
    schema,
    node,
  );
  // What is typed into the list of a root literal is parsed as the literal it is retyped as.
  const rootReadings = useReadLiteral(
    rootList.open && expressionBody.body === 'literal'
      ? {
          text: rootList.typed,
          target: { kind: 'expression' },
          slot: rootKnown ? { rootContextPositions: contextPositions, argument: null } : null,
        }
      : null,
  );
  const addAt = (at: number): ((anchor: HTMLElement) => void) => {
    return (anchor) => {
      setOpensMethods(false);
      setInsertion({ at, anchor });
    };
  };
  // An expression is taken away by its root word, and a method is added after it.
  const expressionActions = actionsOf('root');
  const removeExpression = expressionActions.remove
    ? { label: 'Remove the expression', onPress: onRemove }
    : null;
  const addAfter = (
    label: string,
    at: number,
  ): { label: string; onPress: (anchor: HTMLElement) => void } | null =>
    expressionActions.add ? { label, onPress: addAt(at) } : null;
  const rootOffer = (typed: string): OfferGroup[] => {
    const rows = {
      schema,
      node,
      typed,
      fits: rootFits,
      readings: rootReadings,
      inputs: OFFERED_INPUTS,
      onLiteral: (picked: LiteralView) => {
        void edits.setRoot(path, literalRoot(picked));
      },
      onInput: (picked: string) => {
        void edits.setRoot(path, { kind: 'input', name: picked });
      },
      onColumn: (picked: string) => {
        void edits.setRoot(path, { kind: 'column', name: picked });
      },
    };
    return listedGroups(rootWordOf(expressionBody, rootFunctionLayout.options.length > 0), {
      options: () =>
        rootCall === null
          ? []
          : [
              optionOffers(
                rootFunctionLayout.options,
                new Set(rootCall.arguments.map((held) => held.parameter)),
                typed,
                toggleRootOption,
                rootOptionsAsked,
              ),
            ],
      values: () => [valueGroup(rows)],
      functions: () =>
        rootFunctions(catalogue, rootOffers, rootKnown, typed, (id) => {
          markOpening(fresh, step.id, path, catalogue.entries.get(id) ?? null);
          void edits.setRootFunction(path, id);
        }),
      inputs: () => [inputGroup(rows)],
      columns: () => [columnGroup(rows)],
    });
  };

  // Each expression sorts its own methods, so a method cannot leave its expression.
  const group = `expression:${step.id}:${pathKey(path)}`;
  const names = methodNames(catalogue, otherMethods);
  const methodsDrawn = (
    <DragDropProvider
      key={round}
      {...partSettings}
      onDragEnd={(event) => {
        const dragged = event.operation.source;
        if (event.canceled || !isSortable(dragged)) return;
        const drop = dropOf(before, dragged.initialIndex, dragged.index);
        if (drop === null) return;
        // The drag moves the elements itself, and React, which draws the methods by their indices,
        // does not move them back, whether the edit was made or refused.
        void edits.moveMethod(under(path, methodSegment(drop.from)), drop.to).then(redraw, redraw);
      }}
    >
      {otherMethods.map((call, at) => {
        const index = before + at;
        return (
          <MethodToken
            key={index}
            path={under(path, methodSegment(index))}
            index={index}
            groupIndex={at}
            call={call}
            dtypes={dtypes}
            schema={schema}
            group={group}
            onAddAfter={addAt(index + 1)}
            moves={movesOf(names, at).map((move) => ({ ...move, to: before + move.to }))}
          />
        );
      })}
    </DragDropProvider>
  );
  // What a condition holds stands in a position inside the expression: its predicates in one, its
  // values in another.
  const given = (method: number, call: CallView, label: string): React.JSX.Element => {
    const valuePath = under(path, methodSegment(method), parameterSegment('statement'));
    return (
      <ValueSlot
        expression={expressionOf(namedArgumentOf(call, 'statement'))}
        path={valuePath}
        schema={schema}
        label={label}
        contextPositions={within(
          contextPositions,
          contextPositionOfParameter(catalogue.entries.get(call.entry) ?? null, 'statement'),
        )}
        argument={null}
        onSet={(request) => {
          void edits.setArgument(valuePath, request);
        }}
      />
    );
  };
  // The word `element` comes from the catalogue; one it lacks keeps its Polars name and says so.
  const elementRoot = elementEntry(catalogue);
  const elementWord = elementRoot?.name ?? 'element';
  const elementHint = elementRoot?.hint ?? 'not in the catalogue';
  const [whenWord, thenWord, otherwiseWord] = [
    wordOfCondition(catalogue, 'when'),
    wordOfCondition(catalogue, 'then'),
    wordOfCondition(catalogue, 'otherwise'),
  ];
  const lacking = (['when', 'then', 'otherwise'] as const)
    .filter((which) => conditionEntry(catalogue, which) === null)
    .map((which) => conditionId(which));
  const rootSlot = (
    label: string,
    tone: Tone,
    look: Look,
    lines: string[],
    describedAs: string,
  ): React.JSX.Element => (
    <SyntaxUnit
      remove={removeExpression}
      add={addAfter(
        unset ? 'Add a method after the column' : `Add a method after ${label}`,
        before,
      )}
    >
      <Hint lines={lines} code={false}>
        <Picker
          label={label}
          tone={tone}
          look={look}
          wrong={rootWrong}
          names
          openNow={fresh.id === freshKey(step.id, path)}
          buttonRef={setRootWord}
          describedAs={describedAs}
          placeholder="Search the functions, inputs and columns"
          offers={rootOffer}
          onOpenChange={rootList.onOpenChange}
          onType={rootList.onType}
        />
      </Hint>
    </SyntaxUnit>
  );

  let body: React.JSX.Element;
  if (when !== null) {
    // A when is set out on lines: each case's condition and value, the word that adds a case, what
    // it gives otherwise, and the expression carrying on.
    const added = addedCase(when);
    body = (
      <Lines>
        {casesOf(when).map((held, caseIndex) => {
          const entry = catalogue.entries.get(held.whenCall.entry) ?? null;
          const shownName = entry?.name ?? whenWord.text;
          const hint = entry?.hint ?? whenWord.hint;
          const first = held.further === null;
          const caseAt = held.further;
          const predicatesPath = predicatesPathOf(path, held);
          // Each when/then is named by its index, counted from 1.
          const pair = `${whenWord.text}/${thenWord.text} ${String(caseIndex + 1)}`;
          return (
            <Fragment key={held.thenIndex}>
              <Line>
                <SyntaxUnit
                  remove={
                    first
                      ? removeExpression
                      : caseAt === null
                        ? null
                        : {
                            label: `Remove ${pair}`,
                            onPress: () => {
                              void edits.removeCase(path, caseAt);
                            },
                          }
                  }
                  add={first ? addAfter(`Add a method after ${whenWord.text}`, before) : null}
                >
                  <Hint lines={[`${shownName} · ${hint}`]} code={false}>
                    <Picker
                      label={shownName}
                      tone="function"
                      look="plain"
                      names
                      buttonRef={first ? setRootWord : keepNothing}
                      describedAs={
                        first
                          ? `Function ${shownName}, the root of the expression`
                          : `Method ${shownName} of ${pair}`
                      }
                      placeholder={first ? 'Search the functions' : 'Search the methods'}
                      offers={(typed) => [
                        titled(
                          first ? 'Functions' : 'Methods',
                          matches(typed, shownName, hint)
                            ? [offer(shownName, 'function', hint, () => undefined)]
                            : [],
                        ),
                      ]}
                    />
                  </Hint>
                </SyntaxUnit>
                <ConditionBlocks
                  path={predicatesPath}
                  argument={namedArgumentOf(held.whenCall, CONDITION_PREDICATES)}
                  schema={schema}
                  contextPositions={within(
                    contextPositions,
                    contextPositionOfParameter(entry, CONDITION_PREDICATES),
                  )}
                  tone="function"
                />
              </Line>
              <Line>
                <Word title={thenWord.hint}>{thenWord.text}</Word>
                {given(
                  held.thenIndex,
                  held.thenCall,
                  `Value of ${pair}, where its condition is true`,
                )}
              </Line>
            </Fragment>
          );
        })}
        <Line>
          <Token
            label={`+ ${whenWord.text}`}
            tone="ink"
            look="plain"
            waits
            describedAs={`Add a ${whenWord.text}/${thenWord.text} before ${otherwiseWord.text}`}
            onPress={() => {
              fresh.mark(
                `${step.id}:${pathKey(
                  under(
                    path,
                    methodSegment(added.whenIndex),
                    parameterSegment(CONDITION_PREDICATES),
                    itemSegment(0),
                  ),
                )}`,
              );
              void edits.insertCase(path, added.at);
            }}
          />
        </Line>
        <Line>
          <Word title={otherwiseWord.hint}>{otherwiseWord.text}</Word>
          {given(
            when.otherwise,
            when.otherwiseCall,
            `Value of ${otherwiseWord.text}, where no condition is true`,
          )}
        </Line>
        {lacking.length > 0 && (
          <Line>
            <span className="font-sans text-xs text-wrong">{`not in the catalogue as ${lacking.join(', ')}`}</span>
          </Line>
        )}
        {otherMethods.length > 0 && <Line>{methodsDrawn}</Line>}
      </Lines>
    );
  } else if (expressionBody.body === 'element') {
    body = (
      <>
        <SyntaxUnit
          remove={removeExpression}
          add={addAfter(`Add a method after ${elementWord}`, 0)}
        >
          <Hint lines={[`${elementWord} · ${elementHint}`]} code={false}>
            <Picker
              label={elementWord}
              tone="function"
              look="plain"
              wrong={rootWrong || elementRoot === null}
              names
              buttonRef={setRootWord}
              describedAs={`Function ${elementWord}, the root of the expression`}
              placeholder="Search the functions"
              offers={(typed) => [
                titled(
                  'Functions',
                  matches(typed, elementWord, elementHint)
                    ? [offer(elementWord, 'function', elementHint, () => undefined)]
                    : [],
                ),
              ]}
            />
          </Hint>
        </SyntaxUnit>
        {methodsDrawn}
      </>
    );
  } else if (expressionBody.body === 'function' && rootCall !== null) {
    // A function the editor has no word of its own for is drawn as its name, with what it was given.
    body = (
      <RootFunction
        entry={rootEntry}
        call={rootCall}
        callPath={rootPath}
        schema={schema}
        name={rootSlot(
          rootEntry?.name ?? rootCall.entry,
          ROOT_FUNCTION_TONE,
          'plain',
          [`${rootEntry?.name ?? rootCall.entry} · ${rootEntry?.hint ?? 'not in the catalogue'}`],
          `Function ${rootEntry?.name ?? rootCall.entry}, the root of the expression`,
        )}
        methods={otherMethods.length > 0 ? methodsDrawn : null}
      />
    );
  } else if (expressionBody.body === 'literal') {
    // A literal is drawn as the word it is shown by, with its methods after it.
    body = (
      <>
        {rootSlot(
          expressionBody.shown,
          'value',
          expressionBody.isString ? 'quoted' : 'plain',
          [],
          `Literal ${expressionBody.shown}, the root of the expression`,
        )}
        {methodsDrawn}
      </>
    );
  } else {
    body = (
      <>
        {rootSlot(
          unset ? 'column' : rootName,
          unset ? 'value' : root.kind === 'input' ? 'input' : 'column',
          unset ? 'none' : 'plain',
          rootInput === null ? columnHint(column) : inputLines(rootInput),
          unset
            ? 'The root of the expression, a column, an input or a function, is not set'
            : `${root.kind === 'input' ? 'Input' : 'Column'} ${rootName}, the root of the expression`,
        )}
        {methodsDrawn}
      </>
    );
  }

  return (
    <>
      {body}
      {adding !== null && (
        <MethodInsertion path={path} at={adding.at} anchor={adding.anchor} onDone={closeList} />
      )}
    </>
  );
}

/** Returns the argument of a call as an expression, which the `when` layout draws, or `null`. */
export function argumentExpression(call: CallView, parameter: string): ExpressionView | null {
  const held: ArgumentView | undefined = namedArgumentOf(call, parameter);
  return expressionOf(held);
}
