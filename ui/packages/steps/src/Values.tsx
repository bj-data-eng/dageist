/**
 * @file Values and the conditions made of them. A value is a column, a connected input, a literal,
 * or an expression of its own, written where it stands. A comparison is a column, a comparison and
 * a value as three words. A condition is a list of them on lines beneath its word, which says
 * whether all of them must hold or any one is enough; a line can be a group of lines of its own,
 * set in again with a word of its own. One comparison is a list of one. What is drawn is what the
 * document holds, and each pick is sent as an edit.
 */

import { useCallback, useContext, useState } from 'react';

import type { Look, Offer, OfferGroup, SideAction, Tone } from '@dageist/design';
import {
  FreshContext,
  Hint,
  Line,
  Lines,
  OfferList,
  SyntaxUnit,
  Popover,
  Picker,
} from '@dageist/design';
import type {
  ArgumentRequest,
  ArgumentView,
  LiteralView,
  ContextPositionView,
  ValueRequest,
} from '@dageist/host';

import type { FitSlot } from './ask';
import { useCandidateFits, useOffers, useReadLiteral } from './ask';
import type { ExpressionBlocksProps, MethodInsertionProps } from './expressionDrawing';
import { useExpressionDrawing } from './expressionDrawing';
import { useStepAt, useStepEdits } from './editor';
import { useCatalogue, useNode } from './EngineProvider';
import { usePreparedStep } from './engine';
import {
  columnGroup,
  inputGroup,
  listedGroups,
  refusalOf,
  rootFunctions,
  valueGroup,
} from './engineLists';
import { markOpening } from './RootFunction';
import { anyColumn, counted, columnOffers, matches, offer, titled } from './offers';
import { useColumnHint } from './origins';
import { ContextPositionsContext, useListState, useContextPositions } from './contextPositions';
import type { ConditionGroup, GroupWord, LineKind } from './model/conditions';
import {
  GROUP_WORDS,
  conditionLayoutOf,
  groupChange,
  groupId,
  groupOfKind,
  groupWording,
  headChange,
  itemsOf,
  lineChoices,
  linesPath,
  removalOf,
} from './model/conditions';
import type { ExpressionView, Path, ComparisonLine, LiteralShape } from './model/doc';
import {
  expressionOf,
  isWithin,
  itemSegment,
  methodSegment,
  parameterSegment,
  pathKey,
  under,
} from './model/doc';
import type { Schema } from './model/schema';
import { findColumn } from './model/schema';
import { findInput, inputLines } from './model/inputs';
import { lineIntoNewListAction } from './model/actions';
import { comparisonOption, comparisonOptions } from './model/catalogue';
import { NO_CONTEXT_POSITIONS, insertionPointRequest, rootRequest } from './model/insertionPoint';
import {
  HOLE,
  columnArgument,
  inputArgument,
  listArgument,
  literalExpression,
} from './model/requests';
import type { ValueDrawing, WordShape } from './model/words';
import {
  OFFERED_INPUTS,
  actionsOf,
  columnInsertion,
  lineDrawing,
  listsExpressionRow,
  noAddition,
  valueDrawing,
} from './model/words';

/**
 * Draws an expression, which the list of steps supplies, so that this file does not import the
 * expression's drawing.
 */
function ExpressionBlocks(props: ExpressionBlocksProps): React.JSX.Element {
  const { ExpressionBlocks: Drawn } = useExpressionDrawing();
  return <Drawn {...props} />;
}

/** Draws the list that adds a method, which the list of steps supplies. */
function MethodInsertion(props: MethodInsertionProps): React.JSX.Element {
  const { MethodInsertion: Drawn } = useExpressionDrawing();
  return <Drawn {...props} />;
}

/** Returns whether the engine's report puts what is wrong with the step in or at `path`. */
export function useIsWrongAt(): (path: Path) => boolean {
  const at = usePreparedStep()?.problemAt ?? null;
  return (path) => at !== null && isWithin(at, path);
}

/** What a value slot shows and reports. */
export interface ValueSlotProps {
  /** What the document holds, or `null` where it holds no value there yet. */
  readonly expression: ExpressionView | null;
  /**
   * What the document holds there when it is a list, which a parameter that takes a list of
   * integers holds itself and not as an expression; it is drawn as the one word it is shown by.
   */
  readonly listed?: LiteralShape | null | undefined;
  /** The way to the value in the step, or `null` for one that is not in the document yet. */
  readonly path: Path | null;
  readonly schema: Schema;
  /** What the value is for, for assistive technology. */
  readonly label: string;
  /**
   * The positions that hold an expression picked here, which is where the engine's tables are
   * asked what it may begin with; `null` where no named position does.
   */
  readonly contextPositions: readonly ContextPositionView[] | null;
  /** The argument of a method that is picked here, which the engine says what fits; `null` where it is not one. */
  readonly argument: ArgumentRequest | null;
  /** The id that, when it is what was just added, opens the slot's list as soon as it is shown. */
  readonly openId?: string | undefined;
  /** Takes the value away from where it stands, when it is one of several; otherwise it can only be unset. */
  readonly onRemove?: (() => void) | undefined;
  /** Says what the person picked for it. */
  readonly onSet: (request: ValueRequest) => void;
}

/**
 * Returns how a literal is shown as a block: in the words the engine gave it, a string between
 * quotation marks the block draws.
 */
function literalToken(shown: string, isString: boolean): { label: string; look: Look } {
  return { label: shown, look: isString ? 'quoted' : 'plain' };
}

/**
 * Draws a value as a word in the colour of what it is, which opens the list it is picked from: an
 * expression of its own, a literal, a connected input, or a column. The list never offers the
 * values a column holds: a column can hold millions of them. An expression is written where the
 * value stands.
 */
export function ValueSlot({
  expression,
  listed = null,
  path,
  schema,
  label,
  contextPositions,
  argument,
  openId,
  onRemove,
  onSet,
}: ValueSlotProps): React.JSX.Element {
  const catalogue = useCatalogue();
  const node = useNode();
  const fresh = useContext(FreshContext);
  const columnHint = useColumnHint();
  const edits = useStepEdits();
  const step = useStepAt();
  const list = useListState();
  // A list the parameter holds itself is one word, after which no method can be added.
  const drawing: ValueDrawing =
    expression === null && listed !== null
      ? { drawn: 'word', shape: listed }
      : valueDrawing(expression, path !== null);
  // The word a method is being added after, while the list of methods is open.
  const [inserting, setInserting] = useState<HTMLElement | null>(null);
  // What may stand here, as the engine says of the position: the functions an expression may begin
  // with, and which of the columns, inputs and literals fit.
  const rootKnown = contextPositions !== null && contextPositions.length > 0;
  const rootOffers = useOffers(list.open && rootKnown ? rootRequest(contextPositions) : null);
  const slot: FitSlot | null =
    !rootKnown && argument === null
      ? null
      : { rootContextPositions: rootKnown ? contextPositions : null, argument };
  const fits = useCandidateFits(slot, list.open, schema, node);
  const readings = useReadLiteral(
    list.open ? { text: list.typed, target: { kind: 'expression' }, slot } : null,
  );
  const offers = (typed: string): OfferGroup[] => {
    const rows = {
      schema,
      node,
      typed,
      fits,
      readings,
      inputs: OFFERED_INPUTS,
      onLiteral: (picked: LiteralView) => {
        onSet(literalExpression(picked));
      },
      onInput: (name: string) => {
        onSet(inputArgument(name));
      },
      onColumn: (name: string) => {
        onSet(columnArgument(name));
      },
    };
    // An expression of its own begins with a column, which the engine says may stand here or not.
    const expressionRefusal = refusalOf(rootOffers, 'polars.col');
    const expressionOffer = offer(
      '…',
      'function',
      'an expression of its own',
      () => {
        onSet(HOLE);
        if (openId !== undefined) fresh.mark(openId);
      },
      { id: 'expression', look: 'dots', act: true, reason: expressionRefusal },
    );
    // The groups go from the shortest to the longest, so a long one never hides a short one.
    return listedGroups(
      { word: 'value', fromPath: path !== null },
      {
        expression: () => [titled(null, listsExpressionRow(typed) ? [expressionOffer] : [])],
        values: () => [valueGroup({ ...rows, readings })],
        inputs: () => [inputGroup(rows)],
        columns: () => [columnGroup(rows)],
        // A function begins the expression that is in the document, so it has a location to begin
        // at.
        functions: () =>
          path === null
            ? []
            : rootFunctions(catalogue, rootOffers, rootKnown, typed, (id) => {
                markOpening(fresh, step.id, path, catalogue.entries.get(id) ?? null);
                void edits.setRootFunction(path, id);
              }),
      },
    );
  };

  if (drawing.drawn === 'expression' && expression !== null && path !== null) {
    // An expression is written where it stands. What it begins with takes the whole expression
    // away.
    return (
      <ContextPositionsContext.Provider value={contextPositions ?? NO_CONTEXT_POSITIONS}>
        <ExpressionBlocks
          expression={expression}
          path={path}
          schema={schema}
          onRemove={
            onRemove ??
            (() => {
              onSet(HOLE);
            })
          }
        />
      </ContextPositionsContext.Provider>
    );
  }

  // An expression that is not in the document cannot be written where it stands, so it says no
  // value is picked.
  const shape: WordShape = drawing.drawn === 'expression' ? { kind: 'unset' } : drawing.shape;
  const removable = onRemove !== undefined;
  // A method can follow a connected input or a literal that stands in the document.
  const adding =
    drawing.drawn === 'root' && path !== null ? actionsOf('rootWord', removable) : null;
  const word = actionsOf('word', removable);
  const actions = adding ?? word;
  let shown: { label: string; tone: Tone; look: Look; wrong: boolean; lines: string[] };
  if (shape.kind === 'input') {
    const input = findInput(node, shape.name);
    shown = {
      label: shape.name,
      tone: 'input',
      look: 'plain',
      wrong: input === null,
      lines: input === null ? [] : inputLines(input),
    };
  } else if (shape.kind === 'column') {
    const column = findColumn(schema, shape.name);
    shown = {
      label: shape.name,
      tone: 'column',
      look: 'plain',
      wrong: column === null,
      lines: columnHint(column),
    };
  } else if (shape.kind === 'literal') {
    shown = {
      ...literalToken(shape.shown, shape.isString),
      tone: 'value',
      wrong: false,
      lines: [],
    };
  } else {
    // No value is picked yet, so the slot says what goes there, in the colour of what is missing.
    shown = { label: 'value', tone: 'value', look: 'none', wrong: true, lines: [] };
  }
  return (
    <>
      <SyntaxUnit
        remove={
          actions.remove && onRemove !== undefined
            ? {
                label: `Remove ${shown.label}`,
                onPress: onRemove,
              }
            : null
        }
        add={
          adding === null
            ? noAddition(word)
            : { label: `Add a method after ${shown.label}`, onPress: setInserting }
        }
      >
        <Hint lines={shown.lines} code={false}>
          <Picker
            label={shown.label}
            tone={shown.tone}
            look={shown.look}
            wrong={shown.wrong}
            openNow={openId !== undefined && fresh.id === openId}
            names
            describedAs={label}
            placeholder="Type a value, or search"
            offers={offers}
            onOpenChange={list.onOpenChange}
            onType={list.onType}
          />
        </Hint>
      </SyntaxUnit>
      {inserting !== null && path !== null && (
        <MethodInsertion
          path={path}
          at={0}
          anchor={inserting}
          onDone={() => {
            setInserting(null);
          }}
        />
      )}
    </>
  );
}

/** What a comparison shows and reports. */
interface ComparisonLineBlocksProps {
  readonly comparisonLine: ComparisonLine;
  /** The way to the expression that is the comparison line. */
  readonly path: Path;
  readonly schema: Schema;
  /** Takes the line away, which each of the three words offers. */
  readonly remove: SideAction | null;
  /** Adds a line after this one, which the comparison and the value offer. */
  readonly add: SideAction | null;
}

/**
 * Draws a comparison as three blocks: a column, a comparison and a value. The column also adds a
 * method after it, which makes the line an expression of its own.
 */
function ComparisonLineBlocks({
  comparisonLine,
  path,
  schema,
  remove,
  add,
}: ComparisonLineBlocksProps): React.JSX.Element {
  const fresh = useContext(FreshContext);
  const catalogue = useCatalogue();
  const prepared = usePreparedStep();
  const edits = useStepEdits();
  const step = useStepAt();
  const columnHint = useColumnHint();
  const contextPositions = useContextPositions();
  const wrongAt = useIsWrongAt();
  const column = comparisonLine.column === null ? null : findColumn(schema, comparisonLine.column);
  const methodPath = under(path, methodSegment(0));
  const valuePath = under(methodPath, parameterSegment('other'));
  // The value is the argument of the method the comparison is written as, which follows the
  // column: the engine says what fits it.
  const argument: ArgumentRequest | null =
    column === null || contextPositions.length === 0
      ? null
      : {
          entry: comparisonLine.comparison.entry,
          parameter: 'other',
          insertionPoint: {
            contextPositions: contextPositions,
            after: { kind: 'value', dtype: column.dtype, resultLength: 'frameLength' },
          },
        };
  const insertionPoint = prepared?.expressionDtypes.get(pathKey(path))?.insertionPoints[0] ?? null;
  const [inserting, setInserting] = useState<HTMLElement | null>(null);
  const insertion = columnInsertion(comparisonLine);

  // What each comparison is written as and means is the engine's, as the catalogue lists it.
  const held = comparisonOption(catalogue, comparisonLine.comparison.entry);
  return (
    <>
      <SyntaxUnit
        remove={remove}
        add={insertion === null ? null : { label: insertion.label, onPress: setInserting }}
      >
        <Hint lines={columnHint(column)} code={false}>
          <Picker
            label={comparisonLine.column ?? 'column'}
            tone={comparisonLine.column === null ? 'value' : 'column'}
            look={comparisonLine.column === null ? 'none' : 'plain'}
            wrong={
              comparisonLine.column === null ||
              column === null ||
              wrongAt(under(path, { kind: 'root' }))
            }
            openNow={fresh.id === `${step.id}:${pathKey(path)}`}
            names
            describedAs="The column that is compared"
            placeholder="Search the columns"
            offers={(typed) => [
              counted(
                'Columns',
                columnOffers(
                  schema,
                  typed,
                  anyColumn((name) => {
                    void edits.setRoot(path, { kind: 'column', name });
                  }),
                ),
              ),
            ]}
          />
        </Hint>
      </SyntaxUnit>
      {inserting !== null && insertion !== null && (
        <MethodInsertion
          path={path}
          at={insertion.at}
          anchor={inserting}
          onDone={() => {
            setInserting(null);
          }}
        />
      )}
      <SyntaxUnit remove={remove} add={add}>
        <Picker
          label={held.sign}
          tone="compare"
          look="compare"
          wrong={wrongAt(methodPath)}
          names
          describedAs={`Comparison: ${held.hint}`}
          placeholder="Search the comparisons"
          offers={(typed) => [
            titled(
              'Comparison',
              comparisonOptions(catalogue)
                .filter((option) => matches(typed, option.entry, option.sign, option.hint))
                .map((option) =>
                  offer(
                    option.sign,
                    'compare',
                    option.hint,
                    () => {
                      void edits.swapMethod(
                        methodPath,
                        option.entry,
                        insertionPoint === null ? null : insertionPointRequest(insertionPoint),
                      );
                    },
                    { id: option.entry, look: 'compare' },
                  ),
                ),
            ),
          ]}
        />
        <ValueSlot
          expression={expressionOf(comparisonLine.other)}
          path={valuePath}
          schema={schema}
          label={
            comparisonLine.column === null
              ? 'The value the column is compared with'
              : `Value compared with ${comparisonLine.column}`
          }
          contextPositions={contextPositions.length === 0 ? null : contextPositions}
          argument={argument}
          onSet={(request) => {
            void edits.setArgument(valuePath, request);
          }}
        />
      </SyntaxUnit>
    </>
  );
}

/** What the lines of a condition show and report. */
interface ConditionProps {
  /** The way to the list of conditions in the step. */
  readonly path: Path;
  /** What the document holds for the list, or `undefined` where it is not given. */
  readonly argument: ArgumentView | undefined;
  readonly schema: Schema;
  /** The positions that hold the condition: a filter's predicates, or a `when`'s. */
  readonly contextPositions: readonly ContextPositionView[];
  /** The colour of the word that heads the list: that of the step, or a function's under a `when`. */
  readonly tone: Tone;
}

/** What goes where a line is added: a comparison, a group, or an expression. */
function lineOffers(typed: string, onKind: (kind: LineKind) => void): OfferGroup[] {
  return [
    titled(
      'Add a predicate',
      lineChoices()
        .map((choice) => {
          const group = groupOfKind(choice.kind);
          const onPick = (): void => {
            onKind(choice.kind);
          };
          if (choice.kind === 'expression') {
            return offer(choice.label, 'function', choice.note, onPick, {
              id: 'expression',
              look: 'dots',
              act: true,
            });
          }
          return group === null
            ? offer(choice.label, 'value', choice.note, onPick, { look: 'none', act: true })
            : offer(choice.label, 'function', choice.note, onPick, {
                id: `group:${group}`,
                look: 'plain',
                act: true,
              });
        })
        .filter((row) => matches(typed, row.label, row.note)),
    ),
  ];
}

/** What adds a line to a list of conditions: the list that offers the kinds, and what each kind does. */
interface LineAdding {
  /** Opens the list that adds a line at `at` against `anchor`. */
  readonly open: (at: number, anchor: HTMLElement) => void;
  /** Adds a line of `kind` at `at`, without asking. */
  readonly add: (kind: LineKind, at: number) => void;
  /** The list while it is open, to be drawn beside the lines. */
  readonly list: React.JSX.Element | null;
}

/**
 * Returns how a line is added to the list of conditions at `listPath`, which holds `lines`, or
 * no line yet where `lines` is `undefined`. A list that is not in the document yet is made first,
 * and the line goes into it.
 */
function useLineAdding(listPath: Path, lines: ArgumentView | undefined): LineAdding {
  const edits = useStepEdits();
  const fresh = useContext(FreshContext);
  const step = useStepAt();
  const [adding, setAdding] = useState<{ at: number; anchor: HTMLElement } | null>(null);
  const closeList = useCallback(() => {
    setAdding(null);
  }, []);
  const add = (kind: LineKind, at: number): void => {
    const itemPath = under(listPath, itemSegment(at));
    const group = groupOfKind(kind);
    // A new group opens at its first test, and any other line at itself.
    const opens = group === null ? itemPath : under(linesPath(itemPath), itemSegment(0));
    fresh.mark(`${step.id}:${pathKey(opens)}`);
    if (kind === 'expression') {
      if (lines === undefined) void edits.setArgument(listPath, listArgument([HOLE]));
      else void edits.insertItem(listPath, at, HOLE);
      return;
    }
    if (lines === undefined) {
      // The list is not in the document yet, so it is made first, and the line goes into it: one
      // action.
      const entry = group === null ? null : groupId(group);
      void edits.together((make) => lineIntoNewListAction(make, listPath, at, entry));
    } else if (group === null) {
      void edits.insertPredicate(listPath, at);
    } else {
      void edits.insertGroup(listPath, at, groupId(group));
    }
  };
  return {
    open: (at, anchor) => {
      setAdding({ at, anchor });
    },
    add,
    list:
      adding === null ? null : (
        <Popover anchor={adding.anchor} onDismiss={closeList}>
          <OfferList
            placeholder="Search the predicates to add"
            groups={(typed) =>
              lineOffers(typed, (kind) => {
                add(kind, adding.at);
              })
            }
            keepOpen={false}
            wide={false}
            onDone={closeList}
          />
        </Popover>
      ),
  };
}

/** What the word that heads a group shows and does. */
interface GroupWordProps {
  readonly word: GroupWord;
  readonly tone: Tone;
  /** Says what the person picked for the word. */
  readonly onPick: (picked: GroupWord) => void;
  /** What the list ends with besides the two words: things to do to the group. */
  readonly more: readonly Offer[];
}

/** Draws `all of` or `any of`, the word over the lines of a group, which opens the list that changes it. */
function GroupWordSlot({ word, tone, onPick, more }: GroupWordProps): React.JSX.Element {
  const wording = groupWording(word);
  return (
    <Picker
      label={wording.text}
      tone={tone}
      look="plain"
      names
      describedAs={`${wording.text}: ${wording.hint}`}
      placeholder="Search all of and any of"
      offers={(typed) => [
        titled(
          'The predicates below',
          GROUP_WORDS.map((held) => ({ held, shown: groupWording(held) }))
            .filter(({ shown }) => matches(typed, shown.text, shown.hint))
            .map(({ held, shown }) =>
              offer(
                shown.text,
                'function',
                shown.hint,
                () => {
                  onPick(held);
                },
                { id: `group:${held}`, ticked: held === word },
              ),
            ),
        ),
        ...(more.length === 0 || typed !== '' ? [] : [titled(null, more)]),
      ]}
    />
  );
}

/** What the lines of a condition or of a group show and report. */
interface LineItemsProps {
  /** The way to the list the lines are in. */
  readonly listPath: Path;
  readonly items: readonly ArgumentView[];
  readonly schema: Schema;
  readonly tone: Tone;
  /** The group the lines make, which decides the word that joins one line to the next. */
  readonly word: GroupWord;
  /** What adds a line to the list. */
  readonly adding: LineAdding;
  /** Whether the lines are those of a group, which is taken away with its last line. */
  readonly inGroup: boolean;
  /** Takes the group the lines belong to away. */
  readonly removeOwner: () => void;
}

/**
 * Draws the lines of a list of conditions, each a comparison, a group of lines of its own, or an
 * expression.
 */
function LineItems({
  listPath,
  items,
  schema,
  tone,
  word,
  adding,
  inGroup,
  removeOwner,
}: LineItemsProps): React.JSX.Element {
  const { joiner } = groupWording(word);
  const catalogue = useCatalogue();
  const edits = useStepEdits();
  return (
    <Lines>
      {items.map((item, at) => {
        const itemPath = under(listPath, itemSegment(at));
        const expression = expressionOf(item);
        if (expression === null) return null;
        const drawing = lineDrawing(expression, catalogue.comparisons);
        const lineActions = actionsOf('conditionLine');
        const removeLine = (): void => {
          if (removalOf(items.length, inGroup) === 'group') removeOwner();
          else void edits.removeItem(itemPath);
        };
        const remove = lineActions.remove
          ? { label: `Remove predicate ${String(at + 1)}`, onPress: removeLine }
          : null;
        const addAfter = (anchor: HTMLElement): void => {
          adding.open(at + 1, anchor);
        };
        const add = lineActions.add
          ? {
              label: `Add a predicate after predicate ${String(at + 1)}, joined by ${joiner}`,
              onPress: addAfter,
            }
          : null;
        switch (drawing.drawn) {
          case 'expression':
            // An expression is a line of its own, and what it begins with takes the line away.
            return (
              <Line key={at}>
                <ExpressionBlocks
                  expression={expression}
                  path={itemPath}
                  schema={schema}
                  onRemove={removeLine}
                />
              </Line>
            );
          case 'group':
            return (
              <Line key={at}>
                <GroupLine
                  group={drawing.group}
                  path={itemPath}
                  schema={schema}
                  tone={tone}
                  onRemove={removeLine}
                  onAddAfter={addAfter}
                />
              </Line>
            );
          case 'condition':
            return (
              <Line key={at}>
                <ComparisonLineBlocks
                  comparisonLine={drawing.comparisonLine}
                  path={itemPath}
                  schema={schema}
                  remove={remove}
                  add={add}
                />
              </Line>
            );
          default:
            return drawing satisfies never;
        }
      })}
    </Lines>
  );
}

/** What a group that is a line of a condition shows and reports. */
interface GroupLineProps {
  readonly group: ConditionGroup;
  /** The colour of the word that heads the group: the condition's own. */
  readonly tone: Tone;
  /** The way to the group in the step. */
  readonly path: Path;
  readonly schema: Schema;
  /** Takes the group away from the list it is a line of. */
  readonly onRemove: () => void;
  /** Opens the list that adds a line after the group in the list it is a line of. */
  readonly onAddAfter: (anchor: HTMLElement) => void;
}

/**
 * Draws a group that is a line of a condition: the word `all of` or `any of`, and its lines set in
 * one step beneath it, which are drawn as the lines of any condition are, groups included.
 */
function GroupLine({
  group,
  path,
  schema,
  tone,
  onRemove,
  onAddAfter,
}: GroupLineProps): React.JSX.Element {
  const edits = useStepEdits();
  const headActions = actionsOf('conditionHead');
  const listPath = linesPath(path);
  const adding = useLineAdding(listPath, group.lines);
  const wording = groupWording(group.word);
  // The group's word, which the list that adds a line at the top of its lines opens beside.
  const [head, setHead] = useState<HTMLSpanElement | null>(null);
  const pick = (picked: GroupWord): void => {
    const change = groupChange(group.word, picked);
    if (change.change === 'swap') void edits.swapGroup(path, change.entry);
  };
  return (
    <>
      <SyntaxUnit
        remove={
          headActions.remove
            ? { label: `Remove the ${wording.text} group`, onPress: onRemove }
            : null
        }
        add={
          headActions.add
            ? { label: `Add a predicate after the ${wording.text} group`, onPress: onAddAfter }
            : null
        }
      >
        <span ref={setHead}>
          <GroupWordSlot
            word={group.word}
            tone={tone}
            onPick={pick}
            more={[
              offer(
                `Add a predicate to ${wording.text}`,
                'ink',
                'as its first predicate',
                () => {
                  if (head !== null) adding.open(0, head);
                },
                { id: 'add-first', act: true },
              ),
              offer(
                'Take the group apart',
                'ink',
                'its predicates join the predicates around the group',
                () => {
                  void edits.ungroupItem(path);
                },
                { id: 'apart', act: true },
              ),
            ]}
          />
        </span>
      </SyntaxUnit>
      <LineItems
        listPath={listPath}
        items={itemsOf(group.lines)}
        schema={schema}
        tone={tone}
        word={group.word}
        adding={adding}
        inGroup
        removeOwner={onRemove}
      />
      {adding.list}
    </>
  );
}

/**
 * Draws a condition where it stands: the word `all of` or `any of`, which heads the lines set in
 * beneath it, each a comparison, a group of lines of its own, or an expression of its own. The
 * word's list chooses between the two and ends with adding a line and with taking the whole
 * condition away, and removing its last line leaves a condition with no line in it, which is an
 * empty slot that offers how to begin one again.
 */
export function ConditionBlocks({
  path,
  argument,
  schema,
  contextPositions,
  tone,
}: ConditionProps): React.JSX.Element {
  const edits = useStepEdits();
  const layout = conditionLayoutOf(argument);
  // The lines are the list's own, or those of the one group it holds, which is its head.
  const listPath = under(path, ...layout.within);
  const adding = useLineAdding(listPath, layout.lines);
  const headActions = actionsOf('conditionHead');
  const items = itemsOf(layout.lines);
  // A condition with no line at all offers how to begin one; a group with none shows its word
  // alone.
  const empty = itemsOf(argument).length === 0;
  const wording = groupWording(layout.word);

  const pick = (picked: GroupWord): void => {
    const change = headChange(layout, picked);
    switch (change.change) {
      case 'keep':
        return;
      case 'group':
        void edits.groupItems(path, change.entry);
        return;
      case 'ungroup':
        void edits.ungroupItem(under(path, itemSegment(0)));
        return;
      case 'swap':
        void edits.swapGroup(under(path, itemSegment(0)), change.entry);
        return;
      default:
        change satisfies never;
    }
  };
  const clear = (): void => {
    void edits.setArgument(path, listArgument([]));
  };

  const body = empty ? (
    <Picker
      label="condition"
      tone="value"
      look="none"
      wrong
      describedAs="The condition is not set"
      placeholder="Search the kinds of condition"
      offers={(typed) => [
        titled(
          'A list of comparisons',
          GROUP_WORDS.map((word) => ({ word, shown: groupWording(word) }))
            .map(({ word, shown }) =>
              offer(
                shown.text,
                'function',
                shown.hint,
                () => {
                  adding.add(word === 'all' ? 'comparison' : word, 0);
                },
                { id: `group:${word}`, act: true },
              ),
            )
            .filter((row) => matches(typed, row.label, row.note)),
        ),
        titled(
          'An expression',
          [
            offer(
              '…',
              'function',
              'an expression of its own, ending in a comparison',
              () => {
                adding.add('expression', 0);
              },
              { id: 'expression', look: 'dots', act: true },
            ),
          ].filter((row) => matches(typed, row.label, row.note)),
        ),
      ]}
    />
  ) : (
    <>
      <SyntaxUnit
        remove={headActions.remove ? { label: 'Remove the condition', onPress: clear } : null}
        add={
          headActions.add
            ? {
                label: `Add a predicate to ${wording.text}`,
                onPress: (anchor: HTMLElement) => {
                  adding.open(0, anchor);
                },
              }
            : null
        }
      >
        <GroupWordSlot word={layout.word} tone={tone} onPick={pick} more={[]} />
      </SyntaxUnit>
      <LineItems
        listPath={listPath}
        items={items}
        schema={schema}
        tone={tone}
        word={layout.word}
        adding={adding}
        inGroup={layout.held === 'group'}
        removeOwner={() => {
          void edits.removeItem(under(path, itemSegment(0)));
        }}
      />
      {adding.list}
    </>
  );
  return (
    <ContextPositionsContext.Provider value={contextPositions}>
      {body}
    </ContextPositionsContext.Provider>
  );
}
