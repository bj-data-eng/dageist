/**
 * @file One step of the list, written as a line of code: its number, its name, what it takes, and
 * at the end of the row what it returns. Nothing about the row changes when it is pointed at. The
 * step's name is the word that names it: its list changes what the step does, and ends with adding
 * a step after it and removing it. The number drags the step to another index. What a step takes
 * that is more than one thing is set out on lines beneath it. What is drawn is the step the
 * document holds, and each change is sent as an edit.
 */

import { useSortable } from '@dnd-kit/react/sortable';
import { Fragment, useCallback, useContext, useMemo, useRef, useState } from 'react';

import type { Offer, OfferGroup, SideAction } from '@dageist/design';
import type { CallView, DocumentStepView, EntryView, FrameRequest } from '@dageist/host';
import {
  Assigned,
  Token,
  cx,
  Comment,
  Dtype,
  FixedWord,
  Ended,
  FreshContext,
  Ground,
  Hint,
  Line,
  Note,
  Notes,
  OfferList,
  Paired,
  Peek,
  Popover,
  Picker,
  TokenInput,
  Word,
} from '@dageist/design';

import { StepProvider, useListEdits, useStepAt, useStepEdits } from './editor';
import { useCatalogue, useNode } from './EngineProvider';
import { listedGroups } from './engineLists';
import type { Surroundings } from './Parameters';
import {
  NameOf,
  OptionRows,
  ParameterDrawing,
  TableDrawing,
  freshKey,
  optionOffers,
  useOptionToggle,
} from './Parameters';
import { ConditionBlocks, ValueSlot } from './Values';
import { matches, offer, titled } from './offers';
import { DraggableThing, Ordered, sendReordering } from './Ordered';
import { PartUnit } from './PartUnit';
import type { Asked } from './ask';
import { useOptions, useStepEntries } from './ask';
import { useListState } from './contextPositions';
import { stepColour, stepHead, stepNote } from './verbs';
import type { Catalogue } from './model/catalogue';
import {
  CONDITION_PREDICATES,
  HEAD,
  finishingEntries,
  groupedHeadOf,
  havingEntry,
  optionParameters,
  contextPositionOfParameter,
  stepOptionParameters,
  verbOf,
} from './model/catalogue';
import { columnFollowers } from './model/columns';
import { newColumnKeyOf } from './model/controls';
import type { Path } from './model/doc';
import {
  NO_PATH,
  expressionOf,
  namedArgumentOf,
  keySegment,
  methodSegment,
  parameterSegment,
  pathKey,
  under,
  valueSegment,
} from './model/doc';
import { groupLayoutOf } from './model/group';
import type { Schema } from './model/schema';
import { joinTableAction } from './model/actions';
import { columnsReadBy, findTable, tableReadBy, tablesOf } from './model/inputs';
import { keyLabels } from './model/items';
import { movesOf } from './model/moves';
import type { NamedEntry } from './model/named';
import { calledBy, freeName, insertNamed, namedEntries, namesGiven } from './model/named';
import { ReadTableContext } from './origins';
import { chosenOptions } from './model/offers';
import { landing, reorderingOf } from './model/ordering';
import type { SideActionsOf } from './model/parts';
import type { PreparedStep, ProblemPart, ProblemSaid } from './model/report';
import { countedWords } from './model/counted';
import { outputDtypeOf, rowEndOf, sayingOf } from './model/report';
import { NO_CONTEXT_POSITIONS, within } from './model/insertionPoint';
import { headParameters, offeredSteps, optionRowsOf } from './model/steps';
import { PreparedStepProvider, usePreparedStep } from './engine';

/** The sortable group every step row belongs to. */
export const STEP_GROUP = 'steps';

/**
 * Says why the step of `entry` cannot be picked yet, or `null` when it can: the engine has not said
 * the form it is added in, or has none to say.
 */
function stepEntryReason(
  catalogue: Catalogue,
  entry: string,
  starts: Asked<ReadonlySet<string>>,
): string | null {
  // A step the editor has and the catalogue lacks cannot be chosen.
  if (!catalogue.entries.has(entry)) return 'not in the catalogue';
  switch (starts.state) {
    case 'failed':
      return starts.reason;
    case 'ready':
      return starts.answer.has(entry) ? null : 'the engine gives the step no initial arguments';
    default:
      return 'waiting for the engine';
  }
}

/**
 * Lists the steps that can be added or changed to, in the words of the catalogue. A step is picked
 * in the form the engine says it is added in, so it waits for the engine's answer.
 */
export function stepOffers(
  catalogue: Catalogue,
  typed: string,
  starts: Asked<ReadonlySet<string>>,
  onPick: (entry: string) => void,
): OfferGroup[] {
  const { headed, plain } = offeredSteps(catalogue);
  const rows = (entries: readonly string[]): Offer[] =>
    entries
      .filter((entry) => matches(typed, stepHead(catalogue, entry), stepNote(catalogue, entry)))
      .map((entry) =>
        offer(
          stepHead(catalogue, entry),
          'ink',
          stepNote(catalogue, entry),
          () => {
            if (starts.state === 'ready' && starts.answer.has(entry)) onPick(entry);
          },
          // Two steps can share their words, so each row is known by its step's identifier.
          { id: `step:${entry}`, look: 'verb', reason: stepEntryReason(catalogue, entry, starts) },
        ),
      );
  // The steps with a head written for them come first; the rest of the catalogue's steps follow.
  const groups = [titled('Step', rows(headed)), titled('More steps', rows(plain))];
  return groups.filter((group) => group.offers.length > 0);
}

/**
 * Returns what the engine needs to know to add a step on `schema`: its columns, and the tables to
 * bring in.
 */
export function frameRequest(
  schema: Schema,
  tables: ReadonlyArray<{ readonly name: string }>,
): FrameRequest {
  return {
    columns: schema.map((column) => column.name),
    tables: tables.map((table) => table.name),
  };
}

interface HeadProps {
  readonly call: CallView;
  readonly schema: Schema;
}

/** Draws the parameter `name` of the step by its kind and shape, as the catalogue gives them. */
function StepParameter({
  call,
  name,
  schema,
  named = false,
  comma = false,
}: HeadProps & {
  readonly name: string;
  /** Whether the name of the parameter stands before what it holds. */
  readonly named?: boolean;
  /** Whether another parameter follows on the line, after a comma. */
  readonly comma?: boolean;
}): React.JSX.Element {
  const catalogue = useCatalogue();
  const node = useNode();
  const entry = catalogue.entries.get(call.entry);
  const parameter = entry?.parameters.find((candidate) => candidate.name === name);
  if (entry === undefined || parameter === undefined) {
    return (
      <span className="font-sans text-xs text-wrong">
        {`The catalogue has no parameter ${name} of ${call.entry}.`}
      </span>
    );
  }
  const drawing = (
    <ParameterDrawing
      parameter={parameter}
      argument={namedArgumentOf(call, name)}
      path={[parameterSegment(name)]}
      around={{
        schema: columnsReadBy(parameter, call, node, schema),
        items: (of) => keyLabels(call, of),
        newColumnKey: newColumnKeyOf(call, name),
        followers: columnFollowers(entry, call, name),
      }}
      named={named}
      comma={comma}
    />
  );
  return (
    <ReadTableContext.Provider value={tableReadBy(parameter, call, null)}>
      {named ? <Paired lead={<NameOf parameter={parameter} />}>{drawing}</Paired> : drawing}
    </ReadTableContext.Provider>
  );
}

/** What the named expressions of a parameter are called in a step. */
interface NamedWords {
  /** What one is called in its lists. */
  readonly named: string;
  /** What its name names: the new column, the key or the aggregate. */
  readonly names: string;
  /** The faint line that adds one after the others. */
  readonly adds: string;
  /** The name a new one begins with, where that name is free. */
  readonly begins: string;
  /** What the expression holds, said of `name`, which is empty where it is not typed yet. */
  readonly holds: (name: string) => string;
  /** Whether the dtype of its column shows the hint of the call, which says what that dtype can be. */
  readonly hinted: boolean;
}

/**
 * Draws one named expression of a step: its name, `=` and what it holds. The `=` stands for the
 * whole of it, as the sign of a comparison stands for its line: its list adds one after it, moves
 * it and removes it, and it is dragged by the `=`.
 */
function NamedExpression({
  call,
  namedPath,
  parameter,
  words,
  schema,
  at,
  entry,
  fresh,
  made,
  signRef,
}: HeadProps & {
  /** The way to the argument that holds the named expressions. */
  readonly namedPath: Path;
  /** The parameter of the call that holds them. */
  readonly parameter: string;
  readonly words: NamedWords;
  readonly at: number;
  readonly entry: NamedEntry;
  /** Whether it was just added, so that its name is typed straight away. */
  readonly fresh: boolean;
  /** What is done to it where it stands among the others. */
  readonly made: SideActionsOf<'namedExpression', SideAction>;
  /** Receives the `=`, for putting focus on it. */
  readonly signRef: (element: HTMLButtonElement | null) => void;
}): React.JSX.Element {
  const catalogue = useCatalogue();
  const edits = useStepEdits();
  const { name } = entry;
  // What the expression holds is an item of what the step selects.
  const called = catalogue.entries.get(call.entry);
  const holds = contextPositionOfParameter(called ?? null, parameter);
  const valuePath = under(namedPath, valueSegment(at));
  // What the step gives the column, as the engine reports it: of an aggregate that does not
  // aggregate it is a list of each group's values, which the hint of the call says.
  const prepared = usePreparedStep();
  const dtype = prepared === null || name === '' ? null : outputDtypeOf(prepared, name);
  const first = prepared?.first.get(name) ?? null;
  return (
    <Assigned
      name={
        <>
          <TokenInput
            value={name}
            kind="name"
            label={`Name of the ${words.names}`}
            wrong={name.trim() === ''}
            focusNow={fresh}
            accepts={(typed) => typed.trim() !== ''}
            onCommit={(typed) => {
              void edits.rename(under(namedPath, keySegment(at)), typed.trim());
            }}
          />
          <PartUnit parts={[{ part: 'namedExpression', made }]}>
            <Picker
              label="="
              tone="ink"
              look="plain"
              names
              describedAs={`The ${words.named} ${name === '' ? String(at + 1) : name}: add one after it${made.move.length === 0 ? '' : ', move it'} or remove it`}
              placeholder=""
              offers={() => []}
              actionsOnly
              buttonRef={signRef}
            />
          </PartUnit>
        </>
      }
    >
      <ValueSlot
        expression={expressionOf(entry.value)}
        path={valuePath}
        schema={schema}
        label={words.holds(name)}
        contextPositions={within(NO_CONTEXT_POSITIONS, holds)}
        argument={null}
        onSet={(request) => {
          void edits.setArgument(valuePath, request);
        }}
      />
      {dtype !== null && (
        <Hint lines={words.hinted && called !== undefined ? [called.hint] : []} code={false}>
          {first === null ? (
            <Comment>{dtype}</Comment>
          ) : (
            <Peek
              describedAs={`${name} is ${dtype}: show its first values`}
              lines={[first]}
              code
              quiet
            >
              <Comment>{dtype}</Comment>
            </Peek>
          )}
        </Hint>
      )}
    </Assigned>
  );
}

/**
 * Draws the named expressions of the parameter `parameter` of the call at `callPath`, each on a line
 * of its own, and the faint line that adds one after them. An `Add column` step holds its new
 * columns so, and a step that groups holds its named keys and its named aggregates so.
 */
function NamedExpressions({
  call,
  callPath,
  parameter,
  words,
  schema,
  given,
  onHeadLine = false,
  children,
}: HeadProps & {
  /** The way to the call that holds the named expressions. */
  readonly callPath: Path;
  readonly parameter: string;
  readonly words: NamedWords;
  /** The names given in the step, none of which a new expression begins with. */
  readonly given: readonly string[];
  /** Whether the first stands on the line of the step's name. */
  readonly onHeadLine?: boolean;
  /** What stands after the last one, before the faint line. */
  readonly children?: React.ReactNode;
}): React.JSX.Element {
  const edits = useStepEdits();
  const fresh = useContext(FreshContext);
  const step = useStepAt();
  const signs = useRef(new Map<number, HTMLButtonElement>());
  const argument = namedArgumentOf(call, parameter);
  const entries = namedEntries(argument);
  const names = calledBy(entries, words.named);
  const namedPath = under(callPath, parameterSegment(parameter));
  const idOf = (at: number): string => freshKey(step.id, under(namedPath, keySegment(at)));
  const add = (at: number): void => {
    const name = freeName(words.begins, [...given, ...schema.map((column) => column.name)]);
    void edits
      .together((make) => [insertNamed(make, namedPath, argument, at, name)])
      .then((sent) => {
        // The expressions are drawn by their indices: until the edit is made, the one at `at` is
        // another, whose name is not to be typed over.
        if (sent.status === 'edited') fresh.mark(idOf(at));
      });
  };
  const move = async (from: number, to: number): Promise<boolean> =>
    sendReordering(edits, reorderingOf('entries', namedPath, from, to));
  const drawn = entries.map((entry, at) => {
    const called = names[at] ?? words.named;
    const expression = (
      <NamedExpression
        call={call}
        namedPath={namedPath}
        parameter={parameter}
        words={words}
        schema={schema}
        at={at}
        entry={entry}
        fresh={fresh.id === idOf(at) || (onHeadLine && at === 0 && fresh.id === step.id)}
        signRef={(element) => {
          if (element === null) signs.current.delete(at);
          else signs.current.set(at, element);
        }}
        made={{
          add: {
            label: `Add a ${words.named} after ${called}`,
            onPress: () => {
              add(at + 1);
            },
          },
          move: movesOf(names, at).map(({ label, to }) => ({
            label,
            onPress: () => {
              // The `=` that was pressed stays at its index, so focus goes to the one at the index
              // that the expression moved to, once the edit is made.
              void move(at, to).then((moved) => {
                if (!moved) return;
                requestAnimationFrame(() => {
                  signs.current.get(to)?.focus();
                });
              });
            },
          })),
          remove: {
            label: `Remove ${called}`,
            onPress: () => {
              void edits.removePair(under(namedPath, keySegment(at)));
            },
          },
        }}
      />
    );
    return (
      <DraggableThing key={at} index={at}>
        {onHeadLine && at === 0 ? expression : <Line>{expression}</Line>}
      </DraggableThing>
    );
  });
  const adding = (
    <Token
      label={words.adds}
      tone="ink"
      look="plain"
      waits
      describedAs={`Add a ${words.named}${entries.length === 0 ? '' : ' after the others'}`}
      onPress={() => {
        add(entries.length);
      }}
    />
  );
  return (
    <>
      <Ordered
        list={`named:${step.id}:${pathKey(namedPath)}`}
        byIndex
        onDrop={(dropped) => {
          const to = landing(dropped.from, dropped.to, entries.length);
          return to === null ? null : move(dropped.from, to);
        }}
      >
        {drawn}
      </Ordered>
      {children}
      {onHeadLine && entries.length === 0 && children === undefined ? (
        adding
      ) : (
        <Line>{adding}</Line>
      )}
    </>
  );
}

/** The words of the new columns of an `Add column` step. */
const NEW_COLUMN: NamedWords = {
  named: 'new column',
  names: 'new column',
  adds: '+ column',
  begins: 'new_column',
  holds: (name) => `Expression of ${name === '' ? 'the new column' : name}`,
  hinted: false,
};

function AddColumnHead({ call, schema }: HeadProps): React.JSX.Element {
  const unnamed =
    namedArgumentOf(call, HEAD.with_columns.exprs) === undefined ? undefined : (
      <StepParameter call={call} name={HEAD.with_columns.exprs} schema={schema} />
    );
  // Expressions without a name stand on a line of their own under those with one.
  const hasNamed = namedEntries(namedArgumentOf(call, HEAD.with_columns.named)).length > 0;
  const exprs = unnamed !== undefined && hasNamed ? <Line>{unnamed}</Line> : unnamed;
  return (
    <NamedExpressions
      call={call}
      callPath={NO_PATH}
      parameter={HEAD.with_columns.named}
      words={NEW_COLUMN}
      schema={schema}
      given={namesGiven([call])}
      onHeadLine
    >
      {exprs}
    </NamedExpressions>
  );
}

function SortHead({ call, schema }: HeadProps): React.JSX.Element {
  return (
    <>
      <Word>by</Word>
      <StepParameter call={call} name={HEAD.sort.by} schema={schema} />
    </>
  );
}

function FilterHead({ call, schema }: HeadProps): React.JSX.Element {
  const catalogue = useCatalogue();
  return (
    <ConditionBlocks
      path={[parameterSegment(HEAD.filter.predicates)]}
      argument={namedArgumentOf(call, HEAD.filter.predicates)}
      schema={schema}
      contextPositions={within(
        NO_CONTEXT_POSITIONS,
        contextPositionOfParameter(
          catalogue.entries.get(call.entry) ?? null,
          HEAD.filter.predicates,
        ),
      )}
      call={call}
      tone="verb"
    />
  );
}

function JoinHead({ call, schema }: HeadProps): React.JSX.Element {
  const node = useNode();
  const edits = useStepEdits();
  const other = namedArgumentOf(call, HEAD.join.other);
  const name = other?.kind === 'table' ? other.name : null;
  return (
    <>
      <TableDrawing
        describedAs="The table that is joined"
        value={name}
        onChange={(picked) => {
          const joined = findTable(node, picked);
          const first = joined?.columns[0]?.name;
          // The keys belonged to the old table, so begin from the new table's first column: the two
          // edits are made as one.
          void edits.together((make) => joinTableAction(make, HEAD.join, picked, first));
        }}
      />
      <Word>on</Word>
      <StepParameter call={call} name={HEAD.join.leftOn} schema={schema} />
      <FixedWord tone="compare" look="compare">
        ==
      </FixedWord>
      <StepParameter call={call} name={HEAD.join.rightOn} schema={schema} />
    </>
  );
}

function PivotHead({ call, schema }: HeadProps): React.JSX.Element {
  return (
    <>
      <StepParameter call={call} name={HEAD.pivot.on} schema={schema} comma />
      <StepParameter call={call} name={HEAD.pivot.index} schema={schema} named comma />
      <StepParameter call={call} name={HEAD.pivot.values} schema={schema} named comma />
      <StepParameter call={call} name={HEAD.pivot.aggregate} schema={schema} named />
    </>
  );
}

/** The words of the named keys of a step that groups. */
const NAMED_KEY: NamedWords = {
  named: 'named key',
  names: 'key',
  adds: '+ named key',
  begins: 'new_key',
  holds: (name) => (name === '' ? 'Expression of the key' : `Expression of the key ${name}`),
  hinted: false,
};

/** The words of the named aggregates of an `agg`. */
const NAMED_AGGREGATE: NamedWords = {
  named: 'named aggregate',
  names: 'aggregate',
  adds: '+ named aggregate',
  begins: 'new_column',
  holds: (name) => `Expression of ${name === '' ? 'the aggregate' : `the aggregate ${name}`}`,
  hinted: true,
};

/** Draws the predicate of a `having` that keeps the groups it holds, and what takes it away. */
function HavingLine({ call, at, schema }: HeadProps & { readonly at: number }): React.JSX.Element {
  const catalogue = useCatalogue();
  const edits = useStepEdits();
  const callPath = [methodSegment(at)];
  const entry = catalogue.entries.get(call.entry) ?? null;
  const name = entry?.name ?? call.entry;
  // The parameter that holds the predicates, which the catalogue says by its position.
  const predicates =
    entry === null
      ? null
      : (groupedHeadOf(entry).find((parameter) => parameter.kind.kind === 'expression') ?? null);
  return (
    <Line>
      <PartUnit
        parts={[
          {
            part: 'having',
            made: {
              remove: {
                label: `Remove ${name}`,
                onPress: () => {
                  void edits.removeGroupCall(callPath);
                },
              },
            },
          },
        ]}
      >
        {/* The word opens a list that has nothing to offer but what takes it away. */}
        <Picker
          label={name}
          tone="verb"
          look="verb"
          names
          describedAs={`Method ${name}: keeps the groups for which its predicates are true`}
          placeholder={`Remove ${name}`}
          offers={() => []}
          actionsOnly
        />
      </PartUnit>
      {predicates !== null && (
        <ConditionBlocks
          path={under(callPath, parameterSegment(predicates.name))}
          argument={namedArgumentOf(call, predicates.name)}
          schema={schema}
          contextPositions={within(
            NO_CONTEXT_POSITIONS,
            contextPositionOfParameter(entry, predicates.name),
          )}
          call={call}
          tone="verb"
        />
      )}
    </Line>
  );
}

/** Draws the call that finishes a grouping: its name, which a list changes, and what it takes. */
function FinishingLine({
  call,
  at,
  schema,
  given: names,
}: HeadProps & {
  readonly at: number;
  /** The names given in the step. */
  readonly given: readonly string[];
}): React.JSX.Element {
  const catalogue = useCatalogue();
  const edits = useStepEdits();
  const list = useListState();
  const callPath = [methodSegment(at)];
  const toggle = useOptionToggle(callPath);
  const entry = catalogue.entries.get(call.entry) ?? null;
  const optionsAsked = useOptions(
    list.open && entry !== null
      ? { entry: entry.id, chosen: chosenOptions(entry, call.arguments) }
      : null,
  );
  // The parameters of the call that a list can add, which the call itself draws once they are set.
  const head = entry === null ? [] : groupedHeadOf(entry);
  const parameters =
    entry === null
      ? []
      : optionParameters(
          entry,
          head.map((parameter) => parameter.name),
        );
  const given = new Set(call.arguments.map((held) => held.parameter));
  const around = { schema, items: () => [] };
  // The aggregates the call is given as a list, and as named ones, where it takes any.
  const listed = head.find((parameter) => parameter.kind.kind === 'expression') ?? null;
  const named = head.find((parameter) => parameter.kind.kind === 'pairs') ?? null;
  return (
    <Line>
      <Hint lines={entry === null ? [] : [entry.hint]} code={false}>
        <Picker
          label={entry?.name ?? call.entry}
          tone="verb"
          look="verb"
          names
          describedAs={`Method ${entry?.name ?? call.entry} of the grouping: swap it for another method, or set its parameters`}
          placeholder="Search the methods"
          offers={(typed) =>
            listedGroups(
              { word: 'step', options: parameters.length > 0 },
              {
                options: () => [optionOffers(parameters, given, typed, toggle, optionsAsked)],
                steps: () => [
                  titled(
                    'GroupBy methods',
                    finishingEntries(catalogue)
                      .filter((candidate) => matches(typed, candidate.name, candidate.hint))
                      .map((candidate) =>
                        offer(candidate.name, 'ink', candidate.hint, () => {
                          if (candidate.id !== call.entry) {
                            void edits.swapGroupCall(callPath, candidate.id);
                          }
                        }),
                      ),
                  ),
                ],
              },
            )
          }
          onOpenChange={list.onOpenChange}
        />
      </Hint>
      {entry !== null && listed !== null && (
        <ParameterOf entry={entry} call={call} name={listed.name} path={callPath} around={around} />
      )}
      {named !== null && (
        <NamedExpressions
          call={call}
          callPath={callPath}
          parameter={named.name}
          words={NAMED_AGGREGATE}
          given={names}
          schema={schema}
        />
      )}
      <OptionRows
        entry={entry}
        call={call}
        callPath={callPath}
        parameters={parameters}
        around={around}
        layout="inline"
        follows={listed !== null && named === null}
      />
    </Line>
  );
}

/** Draws the parameter `name` of `call` by its kind. */
function ParameterOf({
  entry,
  call,
  name,
  path,
  around,
}: {
  readonly entry: EntryView;
  readonly call: CallView;
  readonly name: string;
  readonly path: Path;
  readonly around: Surroundings;
}): React.JSX.Element {
  const parameter = entry.parameters.find((candidate) => candidate.name === name);
  if (parameter === undefined) return <></>;
  return (
    <ParameterDrawing
      parameter={parameter}
      argument={namedArgumentOf(call, name)}
      path={under(path, parameterSegment(name))}
      around={around}
    />
  );
}

/** Draws a step that groups by `group_by`: its keys, and the calls on its group by. */
function GroupHead({
  step,
  schema,
}: {
  readonly step: DocumentStepView;
  readonly schema: Schema;
}): React.JSX.Element {
  const { call } = step;
  const given = namesGiven([call, ...step.methods]);
  return (
    <>
      <Word>by</Word>
      <StepParameter call={call} name={HEAD.group_by.by} schema={schema} />
      <NamedExpressions
        call={call}
        callPath={NO_PATH}
        parameter={HEAD.group_by.named}
        words={NAMED_KEY}
        given={given}
        schema={schema}
      />
      <GroupedCalls step={step} schema={schema} />
    </>
  );
}

/** Draws the calls on the group by of a step: the predicate that keeps some groups, and the call that finishes it. */
function GroupedCalls({
  step,
  schema,
}: {
  readonly step: DocumentStepView;
  readonly schema: Schema;
}): React.JSX.Element {
  const catalogue = useCatalogue();
  const edits = useStepEdits();
  const layout = groupLayoutOf(catalogue, step);
  const having = havingEntry(catalogue);
  const given = namesGiven([step.call, ...step.methods]);
  return (
    <>
      {layout.having === null && having !== null && (
        <Line>
          <Token
            label="+ having"
            tone="ink"
            look="plain"
            waits
            describedAs={`Add ${having.name}: keep the groups for which a predicate is true`}
            onPress={() => {
              // The having stands before the call that finishes the grouping, which is the last.
              void edits.insertGroupCall(0, having.id);
            }}
          />
        </Line>
      )}
      {layout.having !== null && (
        <HavingLine call={layout.having.call} at={layout.having.at} schema={schema} />
      )}
      {layout.finishing !== null && (
        <FinishingLine
          call={layout.finishing.call}
          at={layout.finishing.at}
          schema={schema}
          given={given}
        />
      )}
    </>
  );
}

/**
 * Draws the head of a step that has none written for it: the parameters that are its structure,
 * each after the word the catalogue gives it, drawn by its kind.
 */
function PlainHead({
  entry,
  call,
  schema,
}: HeadProps & { readonly entry: EntryView }): React.JSX.Element {
  return (
    <>
      {headParameters(entry, call).map(({ parameter, label }, at, all) => (
        <Fragment key={parameter.name}>
          {parameter.name === CONDITION_PREDICATES ? (
            // The tests of a condition are drawn as a filter draws them, on lines of their own.
            <>
              {label !== null && <Word>{label}</Word>}
              <FilterHead call={call} schema={schema} />
            </>
          ) : (
            <StepParameter
              call={call}
              name={parameter.name}
              schema={schema}
              named={label !== null}
              comma={at < all.length - 1}
            />
          )}
        </Fragment>
      ))}
    </>
  );
}

/** Draws what a step takes, by the step it is. */
function Head({
  step,
  schema,
}: {
  readonly step: DocumentStepView;
  readonly schema: Schema;
}): React.JSX.Element | null {
  const { call } = step;
  const catalogue = useCatalogue();
  const verb = verbOf(call.entry);
  switch (verb) {
    case 'with_columns':
      return <AddColumnHead call={call} schema={schema} />;
    case 'filter':
      return <FilterHead call={call} schema={schema} />;
    case 'sort':
      return <SortHead call={call} schema={schema} />;
    case 'group_by':
      return <GroupHead step={step} schema={schema} />;
    case 'select':
      return <StepParameter call={call} name={HEAD.select.exprs} schema={schema} />;
    case 'rename':
      return <StepParameter call={call} name={HEAD.rename.mapping} schema={schema} />;
    case 'join':
      return <JoinHead call={call} schema={schema} />;
    case 'pivot':
      return <PivotHead call={call} schema={schema} />;
    case null: {
      const entry = catalogue.entries.get(call.entry);
      if (entry === undefined) return null;
      return (
        <>
          <PlainHead entry={entry} call={call} schema={schema} />
          {entry.grouped === 'begins' && <GroupedCalls step={step} schema={schema} />}
        </>
      );
    }
    default:
      return verb satisfies never;
  }
}

/** What the band above step `number` says when the engine collects the rows so far before it. */
function collectNote(number: string): string {
  return `The lazy query is collected before step ${number}: the rows so far are loaded into memory.`;
}

interface OutcomeProps {
  readonly call: CallView;
  readonly result: PreparedStep;
}

/** Draws what stands at the end of a step's row: the table it gives, what it adds, or the rows it keeps. */
function Outcome({ call, result }: OutcomeProps): React.JSX.Element | null {
  const end = rowEndOf(call, result);
  if (end === null) return null;
  switch (end.kind) {
    case 'table': {
      const given = countedWords(end.columns, 'column');
      const table = end.rows === null ? given : `${countedWords(end.rows, 'row')}, ${given}`;
      const words = (
        <span className="text-xs text-muted">
          gives <Dtype>{table}</Dtype>
        </span>
      );
      if (end.changes.length === 0) return words;
      return (
        <Peek
          describedAs={`The step gives ${table}: show the columns it changes`}
          lines={end.changes.map(({ change, names }) => `${change}: ${names.join(', ')}`)}
          code={false}
        >
          {words}
        </Peek>
      );
    }
    case 'join': {
      const [only] = end.added;
      return (
        <Peek
          describedAs="The columns the join adds: show their first values"
          lines={end.added.flatMap((column) => [
            `${column.name} · ${column.dtype}`,
            ...(column.first === null ? [] : [column.first]),
          ])}
          code
        >
          <span className="text-xs text-muted">
            adds{' '}
            <Dtype>
              {end.added.length === 1 && only !== undefined
                ? only.name
                : countedWords(end.added.length, 'column')}
            </Dtype>
          </span>
        </Peek>
      );
    }
    case 'kept':
      return (
        <span className="text-xs text-muted">
          keeps <Dtype>{`${String(end.kept)} of ${countedWords(end.received, 'row')}`}</Dtype>
        </span>
      );
    case 'grouped':
      return (
        <span className="text-xs text-muted">
          gives{' '}
          <Dtype>
            {`${countedWords(end.groups, 'group')} of ${countedWords(end.received, 'row')}`}
          </Dtype>
        </span>
      );
    default:
      return end satisfies never;
  }
}

/** What a step row shows and reports. */
export interface StepRowProps {
  readonly step: DocumentStepView;
  readonly index: number;
  /** The columns this step is given. */
  readonly schema: Schema;
  readonly result: PreparedStep;
  readonly selected: boolean;
  readonly onSelect: () => void;
  /** Adds a step of `entry` as the `at`th, given the columns of `schema`. */
  readonly onAdd: (at: number, entry: string, schema: FrameRequest) => void;
}

/** Draws one step as a row that can be edited, selected, dragged and removed. */
export function StepRow({
  step,
  index,
  schema,
  result,
  selected,
  onSelect,
  onAdd,
}: StepRowProps): React.JSX.Element {
  const at = useMemo(() => ({ index, id: step.id }), [index, step.id]);
  return (
    <StepProvider value={at}>
      <PreparedStepProvider value={result}>
        <Row
          step={step}
          index={index}
          schema={schema}
          result={result}
          selected={selected}
          onSelect={onSelect}
          onAdd={onAdd}
        />
      </PreparedStepProvider>
    </StepProvider>
  );
}

function Row({
  step,
  index,
  schema,
  result,
  selected,
  onSelect,
  onAdd,
}: StepRowProps): React.JSX.Element {
  const catalogue = useCatalogue();
  const node = useNode();
  const list = useListState();
  const listEdits = useListEdits();
  const toggle = useOptionToggle(NO_PATH);
  const { ref, handleRef, isDragSource } = useSortable({
    id: step.id,
    index,
    group: STEP_GROUP,
    type: 'step',
    accept: 'step',
  });
  const [adding, setAdding] = useState<HTMLElement | null>(null);
  const closeList = useCallback(() => {
    setAdding(null);
  }, []);
  const number = String(index + 1);
  const { call } = step;
  const name = stepHead(catalogue, call.entry);
  const entry = catalogue.entries.get(call.entry) ?? null;
  const missing = entry === null;
  // What the step's options may be set to, asked of the engine while the step's list is open.
  const optionsAsked = useOptions(
    list.open && entry !== null
      ? {
          entry: entry.id,
          chosen: chosenOptions(entry, call.arguments),
        }
      : null,
  );
  // The entries of the steps that can be added, asked of the engine while the list of steps is
  // open, to change this step into another, or to add one after it.
  const changeEntries = useStepEntries(list.open, schema, node);
  const addEntries = useStepEntries(adding !== null, result.after, node);
  const parameters = stepOptionParameters(catalogue, call.entry);
  // What the head of a step with none of its own draws is not drawn again among the options set.
  const optionRows = entry === null ? parameters : optionRowsOf(parameters, entry, call);
  const given = new Set(call.arguments.map((held) => held.parameter));
  const tables = tablesOf(node);
  const saying = sayingOf(result);
  return (
    <Ground
      ref={ref}
      data-step-id={step.id}
      className={cx(
        'border-b border-line bg-panel first:rounded-t-lg last:rounded-b-lg last:border-b-0',
        stepColour(call.entry),
        selected && 'bg-row [--ground:var(--color-row)]',
        isDragSource && 'opacity-60',
      )}
      onPointerDownCapture={onSelect}
      onFocusCapture={onSelect}
    >
      {!result.lazy && (
        <div className="flex items-center gap-2 border-b border-dashed border-operator px-3 py-0.5 text-[11px] text-muted">
          <span className="rounded-sm bg-invalid px-1.5 font-mono font-semibold text-operator">
            collect
          </span>
          {collectNote(number)}
        </div>
      )}
      <div className="flex items-baseline gap-3 py-1 pr-4 pl-2">
        <button
          ref={handleRef}
          type="button"
          title={`Drag to move step ${number}`}
          aria-label={`Drag step ${number} to another position`}
          className="w-6 shrink-0 cursor-grab touch-none text-right font-mono text-[11px] text-muted select-none active:cursor-grabbing"
        >
          {number}
        </button>
        <Ended end={<Outcome call={call} result={result} />}>
          {/* The step's name is the word that names it: its list adds a step after and removes it. */}
          <PartUnit
            parts={[
              {
                part: 'step',
                made: {
                  add: { label: `Add a step after ${name}`, onPress: setAdding },
                  remove: {
                    label: `Remove ${name}`,
                    onPress: () => {
                      void listEdits.removeStep({ index, id: step.id });
                    },
                  },
                },
              },
            ]}
          >
            <Hint lines={result.summary === '' ? [] : [result.summary]} code={false}>
              <Picker
                label={name}
                tone="verb"
                look="verb"
                names
                describedAs={`Step ${number}: ${name}. Change what the step does`}
                placeholder="Search the steps"
                offers={(typed) =>
                  // The parameters the step can be given, then the steps it can be changed to.
                  listedGroups(
                    { word: 'step', options: parameters.length > 0 },
                    {
                      options: () => [optionOffers(parameters, given, typed, toggle, optionsAsked)],
                      steps: () =>
                        stepOffers(catalogue, typed, changeEntries, (picked) => {
                          if (picked !== call.entry) {
                            void listEdits.swapStep(
                              { index, id: step.id },
                              picked,
                              frameRequest(schema, tables),
                            );
                          }
                        }),
                    },
                  )
                }
                onOpenChange={list.onOpenChange}
              />
            </Hint>
          </PartUnit>
          <Head step={step} schema={schema} />
          <OptionRows
            entry={entry}
            call={call}
            callPath={NO_PATH}
            parameters={optionRows}
            around={{ schema, items: (of) => keyLabels(call, of) }}
            layout="lines"
          />
          {missing && (
            <Line problem>
              {`The catalogue has no entry ${call.entry}, so step ${number} cannot be drawn.`}
            </Line>
          )}
          {saying.says === 'problem' &&
            saying.lines.map((said) => <Problem key={said.text} said={said} />)}
        </Ended>
      </div>
      {adding !== null && (
        <Popover anchor={adding} onDismiss={closeList}>
          <OfferList
            placeholder="Search the steps"
            groups={(typed) =>
              listedGroups(
                { word: 'newStep' },
                {
                  steps: () =>
                    stepOffers(catalogue, typed, addEntries, (picked) => {
                      onAdd(index + 1, picked, frameRequest(result.after, tables));
                    }),
                },
              )
            }
            keepOpen={false}
            wide={false}
            onDone={closeList}
          />
        </Popover>
      )}
    </Ground>
  );
}

/** The label of each line that says more of a problem; a detail goes on from the line before it. */
function partLabel(part: ProblemPart): string | null {
  switch (part.kind) {
    case 'case':
      return 'At:';
    case 'detail':
      return null;
    case 'polars':
      return 'Polars:';
    default:
      return part satisfies never;
  }
}

/** What one line that says more of a problem holds: the case's expression and its dtype, or words. */
function NoteText({ part }: { readonly part: ProblemPart }): React.JSX.Element {
  if (part.kind !== 'case') return <>{part.text}</>;
  return (
    <>
      <span className="font-mono text-ink">{part.text}</span>
      {part.dtype !== null && <span className="font-mono text-dtype">{` (${part.dtype})`}</span>}
    </>
  );
}

/**
 * One thing that is the matter with a step: what it is, as the prominent line, then quieter lines
 * set in beneath it, each in the order a screen reader reads them: where it is and its dtype, the
 * words of the case, and Polars' own error.
 */
function Problem({ said }: { readonly said: ProblemSaid }): React.JSX.Element {
  return (
    <>
      <Line problem>{said.text}</Line>
      {said.parts.length > 0 && (
        <Notes>
          {said.parts.map((part) => (
            <Note key={part.kind} label={partLabel(part)}>
              <NoteText part={part} />
            </Note>
          ))}
        </Notes>
      )}
    </>
  );
}
