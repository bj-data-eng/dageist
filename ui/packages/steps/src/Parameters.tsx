/**
 * @file The drawing of every kind of parameter the catalogue has, so that a new operation needs
 * data and not a new look. Each kind is written in the colour of what it names. One click opens
 * one searched list, and what is typed goes into that list's search box: a numeric or string
 * literal for a value, a path, a duration. What is still to be given is written in the colour of a
 * mistake as soon as it exists.
 *
 * A parameter holds one of its kind, an ordered list of them, or one for each item of another
 * parameter. A method or a step shows the parameters it was given. The others are added from the
 * list its name opens and taken away again from the same list, which puts them back to their
 * default. What is drawn is what the document holds; each pick is sent as an edit, and the window
 * draws the document the host answers with. What has no value yet, such as an option that needs
 * a string typed into its search box, is held as a draft until it has one.
 */

import { useContext, useEffect, useState } from 'react';

import type {
  ArgumentRequest,
  ArgumentView,
  CallView,
  ChoiceView,
  DtypeView,
  EntryView,
  NamedDtypeView,
  ParameterKindView,
  LiteralView,
  NoneView,
  InsertionPointView,
  ParameterView,
  LiteralTargetKind,
  TimeUnitView,
  ValueRequest,
} from '@dageist/host';
import { TIME_UNITS } from '@dageist/host';
import type { BracketKind, Entry, Offer, OfferGroup } from '@dageist/design';
import {
  ArgumentName,
  Assigned,
  CloseBracket,
  Colon,
  Comma,
  OpenBracket,
  Paired,
  Token,
  entriesInView,
  FreshContext,
  GivenSelect,
  Hint,
  Line,
  Lines,
  MultiPicker,
  Argument,
  Picker,
  Word,
  Remark,
} from '@dageist/design';

import { PartUnit } from './PartUnit';
import type { Asked } from './ask';
import { useReadLiteral } from './ask';
import { useDrafts, draftKey } from './drafts';
import { useStepAt, useStepEdits } from './editor';
import type { Sent } from './editSession';
import {
  DraggableColumn,
  DraggableRow,
  DraggableRowsContext,
  DraggableThing,
  Ordered,
  sendReordering,
} from './Ordered';
import { useCatalogue, useNode } from './EngineProvider';
import type { ItemPlace } from './Values';
import { ValueSlot } from './Values';
import { readingRows } from './engineLists';
import { anyColumn, counted, columnOffers, matches, offer, titled } from './offers';
import { ReadTableContext, useColumnHint } from './origins';
import { useListState, useContextPositions } from './contextPositions';
import { usePreparedStep } from './engine';
import { addingWord, bracketsOf, isByPosition, isForEvery, openingPathOf } from './model/arguments';
import type { ColumnFollower, ColumnsChange } from './model/columns';
import { columnFollowers, columnsAction, columnsHeld, goesAwayEmpty } from './model/columns';
import { countedWords } from './model/counted';
import type { LiteralType, NewColumnKey } from './model/controls';
import {
  controlOf,
  defaultWordOf,
  isRequired,
  isWrongColumn,
  itemOffers,
  newColumnKeyOf,
  oneControlOf,
  pairsJoiner,
  startsWithEngineWord,
  typedNewColumn,
} from './model/controls';
import type { Path } from './model/doc';
import {
  expressionOf,
  itemSegment,
  keySegment,
  listedOf,
  namedArgumentOf,
  pathKey,
  under,
  valueSegment,
} from './model/doc';
import { parameterSegment } from './model/doc';
import { TIME_UNIT_NOTES, dtypeName, dtypeText, pickedDtype } from './model/dtypes';
import { handlingOf } from './model/edits';
import { formChoices, formName, formOf, takesBothForms } from './model/forms';
import { findColumn } from './model/schema';
import type { Dtype, Schema } from './model/schema';
import { columnsReadBy, findInput, tableReadBy } from './model/inputs';
import type { LabelledItem } from './model/items';
import type { Layout } from './model/ordering';
import {
  dragInBlock,
  draggableRows,
  landing,
  openingLayout,
  reorderingOf,
  shownRows,
} from './model/ordering';
import type { PreparedOption, PreparedReading } from './model/offers';
import { insertionPointRequest, within } from './model/insertionPoint';
import type { Shown } from './model/values';
import { booleanWord, shownOf } from './model/values';
import {
  HOLE,
  canBeLeftUnpicked,
  booleanArgument,
  dtypeArgument,
  listArgument,
  literalArgument,
  wordArgument,
} from './model/requests';
import type { ReadyEntry, Side, WaitingEntry } from './model/waiting';
import {
  beginEntry,
  dropEntry,
  markSending,
  nextToSend,
  pickSide,
  settleEntry,
  waitingArgument,
} from './model/waiting';

/** Returns what a parameter is for, for assistive technology: its name, and its hint when that adds to it. */
export function describe(parameter: ParameterView): string {
  return parameter.hint === parameter.shown
    ? parameter.shown
    : `${parameter.shown}: ${parameter.hint}`;
}

/** What a drawing is drawn against. */
export interface Surroundings {
  /** The rows the parameter's columns are picked from. */
  readonly schema: Schema;
  /** Returns the items of the parameter named `of`, for a parameter that holds one value for each. */
  readonly items: (of: string) => readonly LabelledItem[];
  /** The parameters that hold a value for each column of the parameter that is drawn. */
  readonly followers?: readonly ColumnFollower[] | undefined;
  /** What a key of the pairs may name besides the columns of the table, where it may name more. */
  readonly newColumnKey?: NewColumnKey | null | undefined;
  /**
   * The method whose parameters these are, and where the engine reported it stands, when they
   * are a method's: an expression one of them holds is the argument of that method.
   */
  readonly method?:
    | {
        readonly entry: string;
        readonly insertionPoint: InsertionPointView | null;
        /** The fields of the struct the method follows, where the engine knows them. */
        readonly fields: readonly NamedDtypeView[] | null;
      }
    | undefined;
}

/** The key a fresh thing at `path` of the step being drawn is known by, which a drawing opens at. */
export function freshKey(stepId: string, path: Path): string {
  return `${stepId}:${pathKey(path)}`;
}

/** Returns the one word a column, choice or table argument holds, or `null`. */
function wordOf(argument: ArgumentView | undefined): string | null {
  switch (argument?.kind) {
    case 'columns':
      return argument.names[0] ?? null;
    case 'choice':
      return argument.word;
    case 'table':
      return argument.name;
    default:
      return null;
  }
}

/** Returns the dtype an argument is, or `null`. */
function dtypeOf(argument: ArgumentView | undefined): DtypeView | null {
  return argument?.kind === 'dtype' ? argument.dtype : null;
}

interface DrawingProps<V> {
  /** What the drawing is for, for assistive technology. */
  readonly describedAs: string;
  /**
   * Whether the word names the part it stands in, so that its list ends with what can be done to
   * it.
   */
  readonly names?: boolean | undefined;
  /** The id that, when it is what was just added, opens the list as soon as the drawing is shown. */
  readonly openId?: string | undefined;
  readonly value: V;
  readonly onChange: (value: NonNullable<V>) => void;
}

/** Returns whether the thing with `id` was just added. */
function useIsFresh(id: string | undefined): boolean {
  const fresh = useContext(FreshContext);
  return id !== undefined && fresh.id === id;
}

/** Draws a Boolean: True or False. */
export function BooleanDrawing({
  describedAs,
  names,
  openId,
  value,
  onChange,
}: DrawingProps<boolean | null>): React.JSX.Element {
  const choose = (chosen: boolean): (() => void) => {
    return () => {
      onChange(chosen);
    };
  };
  return (
    <Picker
      label={value === null ? 'Boolean' : booleanWord(value)}
      tone="value"
      look={value === null ? 'none' : 'plain'}
      wrong={value === null}
      names={names ?? false}
      openNow={useIsFresh(openId)}
      describedAs={describedAs}
      placeholder="Search True and False"
      offers={(typed) => [
        titled(
          null,
          [
            offer(booleanWord(true), 'value', '', choose(true)),
            offer(booleanWord(false), 'value', '', choose(false)),
          ].filter((row) => matches(typed, row.label)),
        ),
      ]}
    />
  );
}

/**
 * Draws the name of a field of the struct the method follows, among the fields the engine says the
 * struct has, each with its dtype. Where the engine does not know them, none is offered.
 */
export function FieldDrawing({
  fields,
  describedAs,
  names,
  openId,
  value,
  onChange,
}: DrawingProps<string | null> & {
  readonly fields: readonly NamedDtypeView[] | null;
}): React.JSX.Element {
  const known = fields ?? [];
  return (
    <Picker
      label={value ?? 'field'}
      tone="column"
      look={value === null ? 'none' : 'plain'}
      wrong={value === null || (fields !== null && !known.some((field) => field.name === value))}
      names={names ?? false}
      openNow={useIsFresh(openId)}
      describedAs={describedAs}
      placeholder="Search the fields of the Struct"
      offers={(typed) => [
        titled(
          null,
          known
            .filter((field) => matches(typed, field.name, field.dtype))
            .map((field) =>
              offer(
                field.name,
                'column',
                field.dtype,
                () => {
                  onChange(field.name);
                },
                { id: field.name },
              ),
            ),
        ),
      ]}
    />
  );
}

/** Draws a choice of one word of a closed set, in the words the catalogue gives. */
export function ChoiceDrawing({
  words,
  describedAs,
  names,
  openId,
  value,
  onChange,
}: DrawingProps<string | null> & { readonly words: readonly ChoiceView[] }): React.JSX.Element {
  const picked = words.find((choice) => choice.word === value);
  return (
    <Picker
      label={value === null ? 'choice' : (picked?.shown ?? value)}
      tone="value"
      look={value === null ? 'none' : 'plain'}
      wrong={value === null || picked === undefined}
      names={names ?? false}
      openNow={useIsFresh(openId)}
      describedAs={describedAs}
      placeholder="Search the choices"
      offers={(typed) => [
        titled(
          null,
          words
            .filter((choice) => matches(typed, choice.shown, choice.word))
            .map((choice) =>
              offer(
                choice.shown,
                'value',
                choice.word === choice.shown ? '' : choice.word,
                () => {
                  onChange(choice.word);
                },
                { id: choice.word },
              ),
            ),
        ),
      ]}
    />
  );
}

/** Draws one column of the rows. */
export function ColumnDrawing({
  schema,
  newColumnKey,
  describedAs,
  names,
  openId,
  value,
  onChange,
}: DrawingProps<string | null> & {
  readonly schema: Schema;
  /** What the column may be besides a column of the rows, where it may be more. */
  readonly newColumnKey?: NewColumnKey | null | undefined;
}): React.JSX.Element {
  const columnHint = useColumnHint();
  const column = value === null ? null : findColumn(schema, value);
  const fields = (typed: string): OfferGroup => {
    const offers = columnOffers(schema, typed, anyColumn(onChange));
    const added = typedNewColumn(schema, typed, newColumnKey ?? null);
    if (added !== null) {
      offers.push(
        offer(
          added,
          'column',
          'not in the table',
          () => {
            onChange(added);
          },
          { id: `new:${added}` },
        ),
      );
    }
    return counted('Columns', offers);
  };
  return (
    <Hint lines={columnHint(column)} code={false}>
      <Picker
        label={value === null || value === '' ? 'column' : value}
        tone={value === null || value === '' ? 'value' : 'column'}
        look={value === null || value === '' ? 'none' : 'plain'}
        wrong={isWrongColumn(schema, value, newColumnKey ?? null)}
        names={names ?? false}
        openNow={useIsFresh(openId)}
        describedAs={describedAs}
        placeholder="Search the columns"
        offers={(typed) => [fields(typed)]}
      />
    </Hint>
  );
}

/** What a list of columns shows and reports. */
interface ColumnsDrawingProps {
  /** The rows the columns are picked from. */
  readonly schema: Schema;
  readonly names: readonly string[];
  /** What the slot says while it is empty. */
  readonly empty: string;
  /** Whether it holds no column where it must. */
  readonly wrong?: boolean;
  readonly describedAs: string;
  /** Whether the list is wide enough for a control at the end of its rows. */
  readonly wide?: boolean;
  readonly openId?: string;
  /** Returns why a column of `dtype` cannot be picked, or `null` when it can. */
  readonly reasonFor?: (dtype: Dtype) => string | null;
  /** Picks the column `name`, which the list has not, or takes it away, which it has. */
  readonly onToggle: (name: string, held: boolean) => void;
  /** Moves the column at `from` among those held to the index `to`. */
  readonly onMove: (from: number, to: number) => Promise<boolean>;
  /** Tells the list from every other, for the columns that are dragged within it. */
  readonly list: string;
  /** The brackets the columns stand in, or `null` for none. */
  readonly brackets: BracketKind | null;
}

function noReason(): null {
  return null;
}

/**
 * Draws several columns of the rows, in the order they are picked, folded to
 * the room on the line with a count of the rest.
 */
function ColumnsDrawing({
  schema,
  names,
  empty,
  wrong = false,
  describedAs,
  wide = false,
  openId,
  reasonFor = noReason,
  onToggle,
  onMove,
  list,
  brackets,
}: ColumnsDrawingProps): React.JSX.Element {
  const entries: Entry[] = names.map((name) => ({
    id: name,
    wrong: findColumn(schema, name) === null,
    blocks: [{ label: name, tone: 'column', look: 'plain' }],
  }));
  // What is typed into the list narrows the rows it shows, which a drop among them is counted in.
  const [narrowed, setNarrowed] = useState('');
  // The rows stand as they did when the list opened, however they are ticked while it is open.
  const columnNames = schema.map((column) => column.name);
  const [kept, setKept] = useState<Layout | null>(null);
  const layout = kept ?? openingLayout(columnNames, names);
  const rowsFor = (typed: string): readonly string[] =>
    shownRows(layout, columnNames, names, (name) => matches(typed, name));
  return (
    <Ordered
      list={list}
      onDrop={(dropped) => {
        if (dropped.part === 'line') {
          // The columns folded away behind a count are not among those a column is dropped among.
          const shown = entriesInView(dropped.element) ?? names.length;
          const to = landing(dropped.from, dropped.to, shown);
          return to === null ? null : onMove(dropped.from, to);
        }
        if (dropped.part === 'row') {
          const dragged = dragInBlock(layout, names, rowsFor(narrowed), dropped.from, dropped.to);
          if (dragged !== null) {
            // The row moves, and goes back if the engine did not make the move.
            const before = kept;
            setKept(dragged.layout);
            const restore = (): void => {
              setKept((now) => (now === dragged.layout ? before : now));
            };
            // The rows are drawn in the order of the layout, which moves them back by itself, so
            // the open list is not drawn again.
            return onMove(dragged.move.from, dragged.move.to).then(
              (made) => {
                if (!made) restore();
                return true;
              },
              () => {
                restore();
                return true;
              },
            );
          }
        }
        return null;
      }}
    >
      <DraggableRowsContext.Provider value={draggableRows(layout, names)}>
        <MultiPicker
          entries={entries}
          brackets={brackets}
          entryWrap={DraggableColumn}
          empty={empty}
          wrong={wrong}
          describedAs={describedAs}
          placeholder="Search the columns"
          wide={wide}
          openNow={useIsFresh(openId)}
          onOpenChange={(open) => {
            setKept(open ? openingLayout(columnNames, names) : null);
            if (!open) setNarrowed('');
          }}
          onType={setNarrowed}
          offers={(typed) => [
            {
              ...counted(
                'Columns',
                columnOffers(schema, typed, {
                  reasonFor,
                  chosen: names,
                  rows: rowsFor(typed),
                  renderExtra: () => null,
                  onPick: (name) => {
                    onToggle(name, names.includes(name));
                  },
                }),
              ),
              rowWrap: DraggableRow,
            },
          ]}
        />
      </DraggableRowsContext.Provider>
    </Ordered>
  );
}

/** Draws a table connected to the node. */
export function TableDrawing({
  describedAs,
  names,
  openId,
  value,
  onChange,
}: DrawingProps<string | null>): React.JSX.Element {
  const node = useNode();
  const table = value === null ? null : findInput(node, value);
  const found = table?.kind === 'table' ? table : null;
  const lines =
    found === null
      ? []
      : [
          `${found.name} · table`,
          ...found.columns.map((column) => `${column.name} · ${column.dtype}`),
        ];
  return (
    <Hint lines={lines} code>
      <Picker
        label={value ?? 'table'}
        tone={value === null ? 'value' : 'table'}
        look={value === null ? 'none' : 'plain'}
        wrong={value === null || found === null}
        names={names ?? false}
        openNow={useIsFresh(openId)}
        describedAs={describedAs}
        placeholder="Search the tables"
        offers={(typed) => [
          counted(
            'Tables',
            node.inputs
              .flatMap((input) => (input.kind === 'table' ? [input] : []))
              .filter((input) => matches(typed, input.name))
              .map((input) =>
                offer(input.name, 'table', countedWords(input.columns.length, 'column'), () => {
                  onChange(input.name);
                }),
              ),
          ),
        ]}
      />
    </Hint>
  );
}

/** What the word `None` says in the place of a time zone. */
const NO_TIME_ZONE: NoneView = { shown: 'None', hint: 'naive Datetime' };

/** Draws the unit of a datetime or a duration, among those Polars has. */
function TimeUnitDrawing({
  describedAs,
  value,
  onChange,
}: {
  readonly describedAs: string;
  readonly value: TimeUnitView;
  readonly onChange: (unit: TimeUnitView) => void;
}): React.JSX.Element {
  return (
    <Picker
      label={value}
      tone="value"
      look="quoted"
      describedAs={`${describedAs}, the time unit`}
      placeholder="Search the time units"
      offers={(typed) => [
        titled(
          null,
          TIME_UNITS.filter((unit) => matches(typed, unit, TIME_UNIT_NOTES[unit])).map((unit) =>
            offer(
              unit,
              'value',
              TIME_UNIT_NOTES[unit],
              () => {
                onChange(unit);
              },
              { look: 'quoted' },
            ),
          ),
        ),
      ]}
    />
  );
}

/** Draws the parameters of `dtype`, each a word that is changed on its own; one without has none. */
function DtypeParameters({
  describedAs,
  dtype,
  onChange,
}: {
  readonly describedAs: string;
  readonly dtype: DtypeView;
  readonly onChange: (dtype: DtypeView) => void;
}): React.JSX.Element | null {
  switch (dtype.kind) {
    case 'simple':
      return null;
    case 'datetime':
      return (
        <>
          <TimeUnitDrawing
            describedAs={describedAs}
            value={dtype.timeUnit}
            onChange={(timeUnit) => {
              onChange({ ...dtype, timeUnit });
            }}
          />
          <Comma />
          <TimeZoneDrawing
            describedAs={`${describedAs}, the time zone`}
            argument={{ kind: 'timeZone', zone: dtype.timeZone }}
            none={NO_TIME_ZONE}
            onPick={(request) => {
              if (request.kind === 'timeZone') onChange({ ...dtype, timeZone: request.zone });
            }}
          />
        </>
      );
    case 'duration':
      return (
        <TimeUnitDrawing
          describedAs={describedAs}
          value={dtype.timeUnit}
          onChange={(timeUnit) => {
            onChange({ ...dtype, timeUnit });
          }}
        />
      );
    // The categories are part of the dtype, which the text form of the step writes and changes.
    // They take the room of a word on each side, which the brackets around them are drawn in, and
    // closing brackets stand after them, as they do after a remark.
    case 'enum':
      return (
        <span className="dg-remark px-[7px]">{`[${dtype.categories.map((category) => JSON.stringify(category)).join(', ')}]`}</span>
      );
    case 'list':
      return (
        <DtypeDrawing
          describedAs={`${describedAs}, the inner dtype`}
          value={dtype.inner}
          onChange={(inner) => {
            onChange({ ...dtype, inner });
          }}
        />
      );
    default:
      return dtype satisfies never;
  }
}

/**
 * Draws a Polars dtype, from the dtypes a document can name: its name, and its parameters between
 * round brackets, as Python writes them.
 */
export function DtypeDrawing({
  describedAs,
  names,
  openId,
  value,
  onChange,
}: DrawingProps<DtypeView | null>): React.JSX.Element {
  const { listedDtypes } = useCatalogue().view;
  const name = (
    <Picker
      label={value === null ? 'dtype' : dtypeName(value)}
      tone="value"
      look={value === null ? 'none' : 'plain'}
      wrong={value === null}
      names={names ?? false}
      openNow={useIsFresh(openId)}
      describedAs={describedAs}
      placeholder="Search the dtypes"
      offers={(typed) => [
        counted(
          'Dtypes',
          listedDtypes
            .filter((listed) => matches(typed, dtypeName(listed)))
            .map((listed) => {
              const picked = pickedDtype(listed, value);
              return offer(
                dtypeName(listed),
                'value',
                listed.kind === 'simple' ? '' : dtypeText(picked),
                () => {
                  onChange(picked);
                },
              );
            }),
        ),
      ]}
    />
  );
  const parameters = value === null || value.kind === 'simple' ? null : value;
  // The name stands in the same element with parameters and without, so that the button that was
  // pressed stays, and focus with it, where a pick gives or takes the parameters.
  return (
    <>
      <span className="whitespace-nowrap">
        {name}
        {parameters !== null && <OpenBracket kind="call" />}
      </span>
      {parameters !== null && (
        <>
          <DtypeParameters describedAs={describedAs} dtype={parameters} onChange={onChange} />
          <CloseBracket kind="call" />
        </>
      )}
    </>
  );
}

/** Returns what the engine is asked to parse typed input as, for a literal of `type`. */
function literalTargetOf(type: LiteralType): LiteralTargetKind {
  switch (type) {
    case 'duration':
      return { kind: 'duration' };
    case 'pattern':
      return { kind: 'pattern' };
    case 'timeZone':
      return { kind: 'timeZone' };
    case 'path':
      return { kind: 'path' };
    default:
      return { kind: 'value', type };
  }
}

/** What the search box says for each type of literal. */
const LITERAL_PLACEHOLDERS: Readonly<Record<LiteralType, string>> = {
  integer: 'Type an integer',
  float: 'Type a float',
  string: 'Type a string',
  date: 'Type a Date, such as 2026-03-10',
  any: 'Type an integer, float, string, True or False',
  anyorlist: 'Type a value, or a list such as [1, 2]',
  duration: 'Type a duration string, such as 1mo',
  pattern: 'Type a pattern, such as [aeiou]',
  timeZone: 'Type a time zone, such as Europe/Berlin',
  path: 'Type a path',
};

/** What is waiting to be typed, for each type of literal. */
const LITERAL_WAITING: Readonly<Record<LiteralType, string>> = {
  integer: 'integer',
  float: 'float',
  string: 'string',
  date: 'Date',
  any: 'integer, float, string or Boolean',
  anyorlist: 'value or list',
  duration: 'duration',
  pattern: 'pattern',
  timeZone: 'time zone',
  path: 'path',
};

/**
 * Returns the rows that offer what was typed as the engine parsed it for a
 * literal of `type`, with why one is not taken. No input is typed yet, so the
 * list says what goes in the search box.
 */
function literalOffers(
  type: LiteralType,
  typed: string,
  readings: Asked<readonly PreparedReading[]>,
  onPick: (literal: LiteralView) => void,
): Offer[] {
  if (typed === '') {
    return [
      offer(LITERAL_WAITING[type], 'value', '', () => undefined, {
        id: 'type',
        look: 'none',
        reason: 'type it in the search box',
      }),
    ];
  }
  return readingRows(typed, readings, onPick);
}

/** Draws something typed into the search box of its list: a value, a duration, a pattern or a path. */
export function LiteralDrawing({
  type,
  describedAs,
  names,
  openId,
  value,
  onChange,
}: Omit<DrawingProps<Shown | null>, 'onChange'> & {
  readonly type: LiteralType;
  readonly onChange: (literal: LiteralView) => void;
}): React.JSX.Element {
  const placeholder = LITERAL_PLACEHOLDERS[type];
  const waiting = type === 'duration' || type === 'pattern' || type === 'path' ? type : 'value';
  const list = useListState();
  // The engine parses what is typed, only while the list is open.
  const readings = useReadLiteral(
    list.open ? { text: list.typed, target: literalTargetOf(type), slot: null } : null,
  );
  const shown: { label: string; look: 'plain' | 'quoted' | 'none' } =
    value === null
      ? { label: waiting, look: 'none' }
      : { label: value.shown, look: value.isString ? 'quoted' : 'plain' };
  return (
    <Picker
      label={shown.label}
      tone="value"
      look={shown.look}
      wrong={value === null}
      names={names ?? false}
      openNow={useIsFresh(openId)}
      describedAs={describedAs}
      placeholder={placeholder}
      offers={(typed) => [titled('Value', literalOffers(type, typed, readings, onChange))]}
      onOpenChange={list.onOpenChange}
      onType={list.onType}
    />
  );
}

/**
 * Draws a time zone typed into the search box of its list, or, where the parameter may be given
 * `None`, the word `None`, which is no time zone at all: it makes a `Datetime` naive.
 */
function TimeZoneDrawing({
  describedAs,
  names,
  openId,
  argument,
  none,
  onPick,
}: {
  readonly describedAs: string;
  readonly names?: boolean | undefined;
  readonly openId?: string | undefined;
  readonly argument: ArgumentView | undefined;
  readonly none: NoneView | null;
  readonly onPick: (request: ValueRequest) => void;
}): React.JSX.Element {
  const list = useListState();
  // The engine parses what is typed, only while the list is open.
  const readings = useReadLiteral(
    list.open ? { text: list.typed, target: literalTargetOf('timeZone'), slot: null } : null,
  );
  const value = shownOf(argument);
  const isNone = none !== null && argument?.kind === 'timeZone' && argument.zone === null;
  let shown: { label: string; look: 'plain' | 'quoted' | 'none' };
  if (isNone) shown = { label: none.shown, look: 'plain' };
  else if (value === null) shown = { label: LITERAL_WAITING.timeZone, look: 'none' };
  else shown = { label: value.shown, look: 'quoted' };
  return (
    <Picker
      label={shown.label}
      tone="value"
      look={shown.look}
      wrong={value === null && !isNone}
      names={names ?? false}
      openNow={useIsFresh(openId)}
      describedAs={describedAs}
      placeholder={LITERAL_PLACEHOLDERS.timeZone}
      offers={(typed) => [
        titled(
          'Value',
          literalOffers('timeZone', typed, readings, (literal) => {
            const request = literalArgument({ kind: 'timeZone', none }, literal);
            if (request !== null) onPick(request);
          }),
        ),
        ...(none === null
          ? []
          : [
              titled('No time zone', [
                offer(none.shown, 'value', none.hint, () => {
                  onPick({ kind: 'timeZone', zone: null });
                }),
              ]),
            ]),
      ]}
      onOpenChange={list.onOpenChange}
      onType={list.onType}
    />
  );
}

/** What drawing an argument of one kind needs to know. */
interface OneProps {
  readonly kind: ParameterKindView;
  /** The parameter that holds the argument, which says where an expression it holds stands. */
  readonly parameter: ParameterView;
  /** What the document holds there, or `undefined` where it holds no argument yet. */
  readonly argument: ArgumentView | undefined;
  /** What a column drawn here may be besides a column of the rows, where it may be more. */
  readonly newColumnKey?: NewColumnKey | null | undefined;
  /** The way to the argument in the step, or `null` for one that is not in the document yet. */
  readonly path: Path | null;
  readonly describedAs: string;
  readonly around: Surroundings;
  readonly names?: boolean | undefined;
  readonly openId?: string | undefined;
  /** What an expression is one of, where it is one of several, and what takes it from there. */
  readonly item?: ItemPlace | undefined;
  /** Whether the slot of an expression may stay empty. */
  readonly optional?: boolean | undefined;
  /** Says what the person picked for it. */
  readonly onSet: (request: ValueRequest) => void;
}

/** What drawing an argument that is an item of a list needs to know besides. */
interface ItemProps {
  /** Whether the item can be taken out of the list. An expression always can. */
  readonly removable: boolean;
  /** Takes the item out of the list. */
  readonly onRemove: () => void;
}

/** Draws an item of a list, whose word offers what can be done to the item. */
function ItemDrawing({ removable, onRemove, ...one }: OneProps & ItemProps): React.JSX.Element {
  // An expression says itself what can be done to it, in the words of what it is.
  if (oneControlOf(one.kind).control === 'expression') {
    return <OneDrawing {...one} item={{ part: 'item', onRemove }} />;
  }
  return (
    <PartUnit
      parts={[
        {
          part: 'kindItem',
          made: {
            remove: removable
              ? { label: `Remove the item of ${one.parameter.shown}`, onPress: onRemove }
              : null,
          },
        },
      ]}
    >
      <OneDrawing {...one} names />
    </PartUnit>
  );
}

/** Draws one argument of one kind, as the model says the kind is drawn. `pairs` and the shapes are drawn around these. */
function OneDrawing({
  kind,
  parameter,
  argument,
  path,
  describedAs,
  around,
  names,
  openId,
  newColumnKey,
  item,
  optional,
  onSet,
}: OneProps): React.JSX.Element {
  const common = { describedAs, names, openId };
  const outer = useContextPositions();
  // An expression a parameter holds stands where its position says, or else where the expression
  // that holds the parameter stands, and is the argument of the method the parameter is of.
  const contextPositionsOfParameter = within(outer, parameter.contextPosition);
  const asked: ArgumentRequest | null =
    around.method?.insertionPoint == null
      ? null
      : {
          entry: around.method.entry,
          parameter: parameter.name,
          insertionPoint: insertionPointRequest(around.method.insertionPoint),
        };
  const drawn = oneControlOf(kind);
  switch (drawn.control) {
    case 'expression':
      return (
        <ValueSlot
          expression={expressionOf(argument)}
          listed={listedOf(argument)}
          path={path}
          schema={around.schema}
          label={describedAs}
          contextPositions={
            contextPositionsOfParameter.length === 0 ? null : contextPositionsOfParameter
          }
          argument={asked}
          openId={openId}
          item={item}
          optional={optional}
          inMethod={around.method !== undefined}
          onSet={onSet}
        />
      );
    case 'column':
      return (
        <ColumnDrawing
          {...common}
          schema={around.schema}
          newColumnKey={newColumnKey}
          value={wordOf(argument)}
          onChange={(name) => {
            onSet(wordArgument(kind, name));
          }}
        />
      );
    case 'field':
      return (
        <FieldDrawing
          {...common}
          fields={around.method?.fields ?? null}
          value={argument?.kind === 'field' ? argument.name : null}
          onChange={(name) => {
            onSet(wordArgument(kind, name));
          }}
        />
      );
    case 'literal':
      return (
        <LiteralDrawing
          {...common}
          type={drawn.type}
          value={shownOf(argument)}
          onChange={(literal) => {
            const request = literalArgument(kind, literal);
            if (request !== null) onSet(request);
          }}
        />
      );
    case 'boolean':
      return (
        <BooleanDrawing
          {...common}
          value={argument?.kind === 'boolean' ? argument.value : null}
          onChange={(value) => {
            onSet(booleanArgument(value));
          }}
        />
      );
    case 'choice':
      return (
        <ChoiceDrawing
          {...common}
          words={drawn.words}
          value={wordOf(argument)}
          onChange={(word) => {
            onSet(wordArgument(kind, word));
          }}
        />
      );
    case 'dtype':
      return (
        <DtypeDrawing
          {...common}
          value={dtypeOf(argument)}
          onChange={(dtype) => {
            onSet(dtypeArgument(dtype));
          }}
        />
      );
    case 'timeZone':
      return <TimeZoneDrawing {...common} argument={argument} none={drawn.none} onPick={onSet} />;
    case 'table':
      return (
        <TableDrawing
          {...common}
          value={wordOf(argument)}
          onChange={(name) => {
            onSet(wordArgument(kind, name));
          }}
        />
      );
    case 'none':
      return <Remark wrong>{drawn.why}</Remark>;
    default:
      return drawn satisfies never;
  }
}

/** What a list or pairs shows and reports. */
interface ListProps {
  readonly parameter: ParameterView;
  /** What the document holds for the parameter, or `undefined` where it is not given. */
  readonly argument: ArgumentView | undefined;
  /** The way to the argument in the step. */
  readonly path: Path;
  readonly around: Surroundings;
  /** The brackets that what it holds stands in, or `null` for none. */
  readonly brackets: BracketKind | null;
  /** Whether another argument follows on the line: the comma stands before the faint `+`, if there is one. */
  readonly comma: boolean;
}

/**
 * Draws several of one kind, in order: each can be taken away, and a faint word adds another, except
 * where a list of a fixed length is full.
 */
function ManyDrawing({
  parameter,
  argument,
  path,
  around,
  brackets,
  comma,
}: ListProps): React.JSX.Element {
  const fresh = useContext(FreshContext);
  const edits = useStepEdits();
  const step = useStepAt();
  const drafts = useDrafts();
  const catalogue = useCatalogue();
  const { kind } = parameter;
  const items = argument?.kind === 'list' ? argument.items : [];
  const draftAt = draftKey('item', step.id, pathKey(path));
  const drafting = drafts.get(draftAt) !== undefined;
  if (controlOf(parameter).shape === 'columns' && kind.kind === 'column') {
    // Columns stand on the line and fold to the room there is.
    const names = columnsHeld(argument);
    // An option that is given with no column is not one that is not given, so it says so.
    const isEmptyOption = argument !== undefined && names.length === 0 && goesAwayEmpty(parameter);
    const change = async (made: ColumnsChange): Promise<boolean> => {
      const sent = await edits.together((make) =>
        columnsAction(make, path.slice(0, -1), parameter, argument, around.followers ?? [], made),
      );
      return sent.status === 'edited';
    };
    return (
      <ColumnsDrawing
        schema={around.schema}
        names={names}
        empty={isEmptyOption ? '[]' : 'column'}
        describedAs={describe(parameter)}
        openId={freshKey(step.id, path)}
        list={`fields:${step.id}:${pathKey(path)}`}
        brackets={names.length === 0 ? null : brackets}
        wrong={parameter.shape.shape === 'one' && isRequired(parameter) && names.length === 0}
        onMove={async (from, to) => change({ change: 'move', from, to })}
        onToggle={(name, held) => {
          void change(
            held ? { change: 'remove', at: names.indexOf(name) } : { change: 'add', name },
          );
        }}
      />
    );
  }
  const open = (at: number): string => freshKey(step.id, under(path, itemSegment(at)));
  // A list that is given with no item says so; a starred parameter with none is one not given.
  const isEmptyList =
    argument !== undefined && items.length === 0 && parameter.default.kind !== 'empty';
  const drawnBrackets = isEmptyList ? 'list' : brackets;
  const adds = addingWord(
    {
      parameter,
      argument,
      inMethod: around.method !== undefined,
      closed: drawnBrackets !== null || comma,
      waiting: drafting ? { value: undefined } : null,
    },
    catalogue,
  );
  // An item that waits for its value counts as one that the list holds.
  const { add, remove } = itemOffers(parameter, items.length + (drafting ? 1 : 0));
  return (
    <Ordered
      list={`items:${step.id}:${pathKey(path)}`}
      byIndex
      onDrop={(dropped) => {
        const to = landing(dropped.from, dropped.to, items.length);
        return to === null
          ? null
          : sendReordering(edits, reorderingOf('items', path, dropped.from, to));
      }}
    >
      {drawnBrackets !== null && <OpenBracket kind={drawnBrackets} />}
      {items.map((item, at) => (
        // The entries keep their indices: only the last can be added and any can be taken away.
        <DraggableThing key={at} index={at}>
          {at > 0 && <Comma />}
          <ItemDrawing
            kind={kind}
            parameter={parameter}
            argument={item}
            path={under(path, itemSegment(at))}
            describedAs={describe(parameter)}
            around={around}
            openId={open(at)}
            removable={remove}
            onRemove={() => {
              // The last item of an option takes the option with it, as the last column does.
              if (items.length === 1 && goesAwayEmpty(parameter)) void edits.clearArgument(path);
              else void edits.removeItem(under(path, itemSegment(at)));
            }}
            onSet={(request) => {
              void edits.setArgument(under(path, itemSegment(at)), request);
            }}
          />
        </DraggableThing>
      ))}
      {drafting && (
        // An item that has no value yet is not in the document: it waits here until it has one.
        <span>
          {items.length > 0 && <Comma />}
          <ItemDrawing
            kind={kind}
            parameter={parameter}
            argument={undefined}
            path={null}
            describedAs={describe(parameter)}
            around={around}
            openId={open(items.length)}
            removable
            onRemove={() => {
              drafts.clear(draftAt);
            }}
            onSet={(request) => {
              drafts.clear(draftAt);
              if (argument === undefined) void edits.setArgument(path, listArgument([request]));
              else void edits.insertItem(path, items.length, request);
            }}
          />
        </span>
      )}
      {drawnBrackets !== null && <CloseBracket kind={drawnBrackets} />}
      {comma && <Comma />}
      {add && (
        <Token
          label={adds}
          tone="ink"
          look="plain"
          waits
          describedAs={`Add an item to ${parameter.shown}`}
          onPress={() => {
            fresh.mark(open(items.length));
            // An expression with no value picked is in the document; any other kind waits for its
            // value.
            if (canBeLeftUnpicked(kind)) {
              if (argument === undefined) void edits.setArgument(path, listArgument([HOLE]));
              else void edits.insertItem(path, items.length, HOLE);
            } else {
              drafts.set(draftAt, { kind: 'item', location: { step: step.id, path } });
            }
          }}
        />
      )}
    </Ordered>
  );
}

/**
 * Draws the word that names which form a parameter of pairs that also takes one argument holds,
 * such as `every column` for a cast of one dtype. Its list turns the parameter into the other form.
 */
function FormSlot({
  parameter,
  argument,
  path,
}: {
  readonly parameter: ParameterView;
  readonly argument: ArgumentView | undefined;
  readonly path: Path;
}): React.JSX.Element {
  const edits = useStepEdits();
  const { listedDtypes } = useCatalogue().view;
  const choices = formChoices(argument, listedDtypes);
  return (
    <Picker
      label={formName(formOf(argument))}
      tone="ink"
      look="plain"
      describedAs={`${describe(parameter)}: one dtype for every column, or a dtype for each column`}
      placeholder="Search the forms"
      offers={(typed) => [
        titled(
          null,
          choices
            .filter((choice) => matches(typed, choice.label, choice.note))
            .map((choice) =>
              offer(
                choice.label,
                'ink',
                choice.note,
                () => {
                  if (!choice.held && choice.request !== null) {
                    void edits.setArgument(path, choice.request);
                  }
                },
                { id: `form:${choice.form}`, ticked: choice.held, reason: choice.reason },
              ),
            ),
        ),
      ]}
    />
  );
}

/** Draws the one dtype a parameter holds for every entry: after the word that says so, a dtype chosen from the list. */
function EveryDrawing({
  parameter,
  argument,
  path,
}: {
  readonly parameter: ParameterView;
  readonly argument: ArgumentView | undefined;
  readonly path: Path;
}): React.JSX.Element {
  const edits = useStepEdits();
  const step = useStepAt();
  return (
    <>
      <FormSlot parameter={parameter} argument={argument} path={path} />
      <Colon />
      <DtypeDrawing
        describedAs={`${describe(parameter)}, the dtype of every column`}
        openId={freshKey(step.id, path)}
        value={dtypeOf(argument)}
        onChange={(dtype) => {
          void edits.setArgument(path, dtypeArgument(dtype));
        }}
      />
    </>
  );
}

/** Draws the two sides of an entry of pairs, with what joins them and the comma before the next entry. */
function EntrySides({
  joiner,
  comma,
  keySide,
  valueSide,
}: {
  readonly joiner: ReturnType<typeof pairsJoiner>;
  /** Whether another entry follows. */
  readonly comma: boolean;
  readonly keySide: React.ReactNode;
  readonly valueSide: React.ReactNode;
}): React.JSX.Element {
  const value = (
    <>
      {valueSide}
      {comma && <Comma />}
    </>
  );
  // A keyword argument is written as a new column is: a name, an equals sign and an expression.
  if (joiner === '=') {
    return (
      <Assigned
        name={
          <>
            {keySide}
            <Word>=</Word>
          </>
        }
      >
        {value}
      </Assigned>
    );
  }
  return (
    <Paired
      lead={
        <>
          {keySide}
          <Colon />
        </>
      }
    >
      {value}
    </Paired>
  );
}

/** Draws the entries of a `pairs` parameter: the key of each beside its value. */
function PairsDrawing({
  parameter,
  argument,
  path,
  around,
  brackets,
  comma,
}: ListProps): React.JSX.Element {
  const fresh = useContext(FreshContext);
  const edits = useStepEdits();
  const step = useStepAt();
  const drafts = useDrafts();
  const catalogue = useCatalogue();
  const { kind } = parameter;
  const entries = argument?.kind === 'pairs' ? argument.pairs : [];
  const draftAt = draftKey('entry', step.id, pathKey(path));
  const draft = drafts.get(draftAt);
  // The entries begun and not finished, which the document does not hold yet.
  const waiting = draft?.kind === 'entry' ? draft.waiting : [];
  // An expression may go into the document as a hole; any other value is picked first.
  const hole = kind.kind === 'pairs' && canBeLeftUnpicked(kind.value) ? HOLE : null;
  /**
   * Changes the entries that wait by `alter`, applied to those held when the change is made, so
   * that picks made one after another before a draw all hold. The draft goes once none waits.
   */
  const change = (alter: (before: readonly WaitingEntry[]) => readonly WaitingEntry[]): void => {
    drafts.update(draftAt, (held) => {
      const after = alter(held?.kind === 'entry' ? held.waiting : []);
      return after.length === 0
        ? undefined
        : { kind: 'entry', waiting: after, location: { step: step.id, path } };
    });
  };
  /** Puts an entry whose sides are both known in the document, after the entries it holds. */
  const insert = async (entry: ReadyEntry): Promise<Sent> =>
    argument === undefined
      ? edits.setArgument(path, {
          kind: 'pairs',
          pairs: [{ key: entry.key, value: entry.value }],
        })
      : edits.insertPair(path, entries.length, entry.key, entry.value);
  // An entry whose sides are both known is sent once it is drawn so, one at a time: it waits,
  // showing what it picked, until the engine answers, and an edit the engine refuses loses nothing.
  const next = nextToSend(waiting, hole);
  useEffect(() => {
    if (next === null) return;
    const { id } = next;
    change((before) => markSending(before, id));
    void insert(next).then(
      (sent) => {
        change((before) => settleEntry(before, id, sent.status === 'edited'));
      },
      () => {
        change((before) => settleEntry(before, id, false));
      },
    );
  });
  if (kind.kind !== 'pairs') return <></>;
  // Keyword arguments are named; a dictionary maps one thing to another.
  const joiner = pairsJoiner(parameter);
  const last = waiting.at(-1);
  const adds = addingWord(
    {
      parameter,
      argument,
      inMethod: around.method !== undefined,
      closed: brackets !== null || comma,
      waiting: last === undefined ? null : { value: waitingArgument(last.value) },
    },
    catalogue,
  );
  const described = describe(parameter);
  /** Picks `request` for `side` of the entry numbered `id`. */
  const pick = (id: number, side: Side, request: ValueRequest): void => {
    change((before) => pickSide(before, id, side, request));
  };
  return (
    <Ordered
      list={`entries:${step.id}:${pathKey(path)}`}
      byIndex
      onDrop={(dropped) => {
        const to = landing(dropped.from, dropped.to, entries.length);
        return to === null
          ? null
          : sendReordering(edits, reorderingOf('entries', path, dropped.from, to));
      }}
    >
      {brackets !== null && <OpenBracket kind={brackets} />}
      {entries.map((entry, at) => {
        const keyPath = under(path, keySegment(at));
        const valuePath = under(path, valueSegment(at));
        const number = String(at + 1);
        return (
          <DraggableThing key={at} index={at}>
            <PartUnit
              parts={[
                {
                  part: 'entry',
                  made: {
                    remove: {
                      label: `Remove entry ${number} of ${parameter.shown}`,
                      onPress: () => {
                        void edits.removePair(keyPath);
                      },
                    },
                  },
                },
              ]}
            >
              <EntrySides
                joiner={joiner}
                comma={at < entries.length + waiting.length - 1}
                keySide={
                  <OneDrawing
                    kind={kind.key}
                    parameter={parameter}
                    argument={entry.key}
                    newColumnKey={around.newColumnKey}
                    path={keyPath}
                    describedAs={`${described}, key of entry ${number}`}
                    around={around}
                    names
                    openId={freshKey(step.id, keyPath)}
                    onSet={(request) => {
                      void edits.setArgument(keyPath, request);
                    }}
                  />
                }
                valueSide={
                  <OneDrawing
                    kind={kind.value}
                    parameter={parameter}
                    argument={entry.value}
                    path={valuePath}
                    describedAs={`${described}, value of entry ${number}`}
                    around={around}
                    onSet={(request) => {
                      void edits.setArgument(valuePath, request);
                    }}
                  />
                }
              />
            </PartUnit>
          </DraggableThing>
        );
      })}
      {waiting.map((entry, at) => {
        const index = entries.length + at;
        const number = String(index + 1);
        return (
          // An entry with a side still to be picked is not in the document: it waits here, and
          // shows what has been picked on it.
          <PartUnit
            key={`waiting-${entry.id}`}
            parts={[
              {
                part: 'entry',
                made: {
                  // One sent stays until the engine answers, since the document may yet take it.
                  remove:
                    entry.state === 'sending'
                      ? null
                      : {
                          label: `Remove entry ${number} of ${parameter.shown}`,
                          onPress: () => {
                            change((before) => dropEntry(before, entry.id));
                          },
                        },
                },
              },
            ]}
          >
            <EntrySides
              joiner={joiner}
              comma={at < waiting.length - 1}
              keySide={
                <OneDrawing
                  kind={kind.key}
                  parameter={parameter}
                  argument={waitingArgument(entry.key)}
                  newColumnKey={around.newColumnKey}
                  path={null}
                  describedAs={`${described}, key of entry ${number}`}
                  around={around}
                  names
                  openId={freshKey(step.id, under(path, keySegment(index)))}
                  onSet={(request) => {
                    pick(entry.id, 'key', request);
                  }}
                />
              }
              valueSide={
                <OneDrawing
                  kind={kind.value}
                  parameter={parameter}
                  argument={waitingArgument(entry.value)}
                  path={null}
                  describedAs={`${described}, value of entry ${number}`}
                  around={around}
                  onSet={(request) => {
                    pick(entry.id, 'value', request);
                  }}
                />
              }
            />
          </PartUnit>
        );
      })}
      {brackets !== null && <CloseBracket kind={brackets} />}
      {comma && <Comma />}
      <Token
        label={adds}
        tone="ink"
        look="plain"
        waits
        describedAs={`Add an entry to ${parameter.shown}`}
        onPress={() => {
          fresh.mark(freshKey(step.id, under(path, keySegment(entries.length + waiting.length))));
          change(beginEntry);
        }}
      />
    </Ordered>
  );
}

/** The control at the end of a row that sets one item of a parameter that holds one value for each. */
function EachControl({
  parameter,
  item,
  value,
  onChange,
}: {
  readonly parameter: ParameterView;
  readonly item: string;
  readonly value: string;
  readonly onChange: (request: ValueRequest) => void;
}): React.JSX.Element {
  const { kind } = parameter;
  const label = `${parameter.shown} for ${item}`;
  const control = controlOf(parameter);
  const chosen = control.shape === 'perItem' && control.each === 'choose';
  if (chosen && (kind.kind === 'boolean' || kind.kind === 'choice')) {
    // A setting with a few fixed answers is chosen from a list inside the list.
    const options =
      kind.kind === 'boolean'
        ? [
            { word: 'true', shown: booleanWord(true) },
            { word: 'false', shown: booleanWord(false) },
          ]
        : kind.words;
    return (
      <GivenSelect
        aria-label={label}
        value={value}
        onChange={(event) => {
          const word = event.currentTarget.value;
          onChange(
            kind.kind === 'boolean' ? booleanArgument(word === 'true') : wordArgument(kind, word),
          );
        }}
      >
        {value === '' && <option value="">{'—'}</option>}
        {options.map((choice) => (
          <option key={choice.word} value={choice.word}>
            {choice.shown}
          </option>
        ))}
      </GivenSelect>
    );
  }
  return (
    <span className="font-sans text-xs text-wrong">
      {control.shape === 'perItem' && control.each === 'none'
        ? control.why
        : `the editor does not draw ${parameter.shown} for each item`}
    </span>
  );
}

/**
 * Returns the word a Boolean or choice argument is, as the controls hold it, or the empty string.
 */
function heldWord(argument: ArgumentView | undefined): string {
  if (argument?.kind === 'boolean') return argument.value === null ? '' : String(argument.value);
  return argument?.kind === 'choice' ? argument.word : '';
}

/**
 * Draws a parameter that holds one value for each item of another, such as the way each column of
 * a sort is ordered. Its list sets one value for every item, or a value for each.
 */
function EachDrawing({
  parameter,
  argument,
  path,
  around,
  brackets,
}: Omit<ListProps, 'comma'>): React.JSX.Element {
  const edits = useStepEdits();
  const { kind, shape } = parameter;
  // The parameter whose items this one holds a value for.
  const of = shape.shape === 'perItem' ? shape.of : parameter.shown;
  const items = shape.shape === 'perItem' ? around.items(shape.of) : [];
  // The path of the call the parameter is of: the way to the parameter, without it.
  const callPath = path.slice(0, -1);
  const fallback = defaultWordOf(parameter);
  const valueFor = (index: number): string => {
    // A list of one stands for every item: `set_sorted` takes it so, and the engine refuses it
    // beside several items elsewhere.
    const at = argument?.kind === 'list' && argument.items.length === 1 ? 0 : index;
    const own = argument?.kind === 'list' ? argument.items[at] : argument;
    const held = heldWord(own);
    return held === '' ? fallback : held;
  };
  const shownWord = (word: string): string => {
    if (word === '') return 'default';
    if (kind.kind === 'boolean') return booleanWord(word === 'true');
    const shown =
      kind.kind === 'choice' ? kind.words.find((choice) => choice.word === word)?.shown : undefined;
    return shown ?? word;
  };
  // One value for every item is written once, and values of their own beside their items.
  const entries: Entry[] =
    argument !== undefined && isForEvery(argument)
      ? [
          {
            id: 'every',
            wrong: false,
            blocks: [{ label: shownWord(valueFor(0)), tone: 'value', look: 'plain' }],
          },
        ]
      : items.map(({ label, index }) => ({
          // A column can be named twice, so the index is part of the id.
          id: `${String(index)}:${label}`,
          wrong: false,
          blocks: [
            { label, tone: 'column', look: 'plain' },
            { label: shownWord(valueFor(index)), tone: 'value', look: 'plain' },
          ],
        }));
  const all: Offer[] =
    kind.kind === 'boolean'
      ? [true, false].map((value) =>
          offer(
            booleanWord(value),
            'value',
            '',
            () => {
              void edits.setArgument(path, booleanArgument(value));
            },
            { id: `all:${String(value)}` },
          ),
        )
      : kind.kind === 'choice'
        ? kind.words.map((choice) =>
            offer(
              choice.shown,
              'value',
              '',
              () => {
                void edits.setArgument(path, wordArgument(kind, choice.word));
              },
              { id: `all:${choice.word}` },
            ),
          )
        : [];
  return (
    <MultiPicker
      entries={entries}
      brackets={brackets}
      empty={`no items of ${of}`}
      describedAs={describe(parameter)}
      placeholder={`Search the items of ${of}`}
      wide
      offers={(typed): OfferGroup[] => [
        titled(
          `${parameter.shown} for every item of ${of}`,
          all.filter((row) => matches(typed, row.label)),
        ),
        counted(
          `${parameter.shown} for each item of ${of}`,
          items
            .filter(({ label }) => matches(typed, label))
            .map(({ label, index }) => {
              const word = valueFor(index);
              return offer(
                label,
                'column',
                shownWord(word),
                () => {
                  // A Boolean turns over when its row is pressed; anything else is set in the
                  // control.
                  if (kind.kind === 'boolean' && word !== '') {
                    void edits.setForItem(
                      callPath,
                      parameter.name,
                      index,
                      booleanArgument(word !== 'true'),
                    );
                  }
                },
                {
                  id: `each:${String(index)}:${label}`,
                  act: true,
                  extra: (
                    <EachControl
                      parameter={parameter}
                      item={label}
                      value={word}
                      onChange={(request) => {
                        void edits.setForItem(callPath, parameter.name, index, request);
                      }}
                    />
                  ),
                },
              );
            }),
        ),
      ]}
    />
  );
}

/** What a parameter shows and reports. */
export interface ParameterDrawingProps {
  readonly parameter: ParameterView;
  /** What the document holds for the parameter, or `undefined` where it is not given. */
  readonly argument: ArgumentView | undefined;
  /** The way to the argument in the step. */
  readonly path: Path;
  readonly around: Surroundings;
  /** Whether its name stands before it, so that several things it holds stand in brackets. */
  readonly named?: boolean;
  /** Whether another argument follows on the line, after a comma. */
  readonly comma?: boolean;
  /** What is said of the argument after it, or `null` for nothing. */
  readonly note?: React.ReactNode;
}

/**
 * Draws a parameter by its kind and shape: the kind's own drawing for one,
 * a list of them for many, or a value for each item of the parameter it
 * follows.
 */
export function ParameterDrawing({
  parameter,
  argument,
  path,
  around,
  named = false,
  comma = false,
  note = null,
}: ParameterDrawingProps): React.JSX.Element {
  const edits = useStepEdits();
  const step = useStepAt();
  const { kind } = parameter;
  const several = {
    parameter,
    argument,
    path,
    around,
    brackets: bracketsOf(parameter, argument, { named, followed: comma }),
  };
  // What can end in a faint `+` draws the comma itself, before the `+`, unless a note follows it.
  const inside = comma && note === null;
  let endsInPlus = false;
  const notes = [`${parameter.shown} · ${parameter.hint}`];
  const control = controlOf(parameter);
  let drawing: React.JSX.Element;
  switch (control.shape) {
    case 'perItem':
      drawing = <EachDrawing {...several} />;
      break;
    case 'pairs':
      endsInPlus = !takesBothForms(parameter) || formOf(argument) === 'pairs';
      drawing = !takesBothForms(parameter) ? (
        <PairsDrawing {...several} comma={inside} />
      ) : formOf(argument) === 'one' ? (
        <EveryDrawing parameter={parameter} argument={argument} path={path} />
      ) : (
        <>
          <FormSlot parameter={parameter} argument={argument} path={path} />
          <PairsDrawing {...several} comma={inside} />
        </>
      );
      break;
    case 'columns':
    case 'many':
      endsInPlus = control.shape === 'many';
      drawing = <ManyDrawing {...several} comma={inside} />;
      break;
    case 'one':
      drawing = (
        <OneDrawing
          kind={kind}
          parameter={parameter}
          argument={argument}
          path={path}
          describedAs={describe(parameter)}
          around={around}
          openId={freshKey(step.id, path)}
          optional={argument === undefined && !isRequired(parameter)}
          onSet={(request) => {
            void edits.setArgument(path, request);
          }}
        />
      );
      break;
    default:
      return control satisfies never;
  }
  return (
    <>
      <Hint lines={notes} code={false}>
        {drawing}
      </Hint>
      {note}
      {comma && !(endsInPlus && inside) && <Comma />}
    </>
  );
}

/**
 * Returns why `parameter` cannot be added yet, or `null` where it can. A Boolean or a choice that is
 * no list waits until the engine says which word it is first set to, and cannot be added where Polars
 * refuses every word but the default. Any other parameter is added by asking the engine for its first
 * value.
 */
function reasonToWait(
  parameter: ParameterView,
  engine: Asked<ReadonlyMap<string, PreparedOption>>,
): string | null {
  if (!startsWithEngineWord(parameter)) return null;
  if (engine.state === 'failed') return engine.reason;
  if (engine.state !== 'ready') return 'waiting for the engine';
  const option = engine.answer.get(parameter.name);
  if (option === undefined) return null;
  return option.starter === null ? option.stuck : null;
}

/**
 * Lists the parameters that can be added, with those that are given ticked: picking one adds it or
 * takes it away. A Boolean or a choice parameter that is no list is first set to the word the engine
 * says it may have beside what is already set, and cannot be added where Polars refuses every other
 * word.
 */
export function optionOffers(
  parameters: readonly ParameterView[],
  given: ReadonlySet<string>,
  typed: string,
  onToggle: (parameter: ParameterView, given: boolean) => void,
  engine: Asked<ReadonlyMap<string, PreparedOption>>,
): OfferGroup {
  return counted(
    'Parameters',
    parameters
      .filter((parameter) => matches(typed, parameter.shown, parameter.hint, parameter.name))
      .map((parameter) => {
        const set = given.has(parameter.name);
        return offer(
          parameter.shown,
          'ink',
          parameter.hint,
          () => {
            onToggle(parameter, set);
          },
          {
            id: `option:${parameter.name}`,
            ticked: set,
            reason: set ? null : reasonToWait(parameter, engine),
          },
        );
      }),
  );
}

/**
 * Returns what toggles an option of the call at `callPath`: a given one is taken away, and one that
 * is not is added with the first value the engine gives it. An option whose first value a document
 * cannot hold, such as a string still to be typed, waits as a draft until it has its value.
 */
export function useOptionToggle(
  callPath: Path,
): (parameter: ParameterView, given: boolean) => void {
  const edits = useStepEdits();
  const step = useStepAt();
  const drafts = useDrafts();
  const fresh = useContext(FreshContext);
  return (parameter, given) => {
    const path = under(callPath, parameterSegment(parameter.name));
    const draftAt = draftKey('option', step.id, pathKey(path));
    if (given || drafts.get(draftAt) !== undefined) {
      drafts.clear(draftAt);
      if (given) void edits.clearArgument(path);
      return;
    }
    fresh.mark(freshKey(step.id, openingPathOf(parameter, path)));
    void edits.addOption(callPath, parameter.name).then((sent) => {
      if (sent.status === 'refused' && handlingOf(sent.problem) === 'askForValue') {
        drafts.set(draftAt, { kind: 'option', location: { step: step.id, path } });
      }
    });
  };
}

/** What the parameters that are set show and report. */
export interface OptionRowsProps {
  readonly entry: EntryView | null;
  /** The call the parameters are of. */
  readonly call: CallView;
  /** The way to the call in the step. */
  readonly callPath: Path;
  /** The parameters that may be added: the entry's, less those the owner draws itself. */
  readonly parameters: readonly ParameterView[];
  readonly around: Surroundings;
  /**
   * Whether each parameter stands on a line of its own beneath the owner, as `lines` that the rows
   * themselves make, all follow it on its line, or each is one of the `arguments` in the brackets that
   * the owner makes.
   */
  readonly layout: 'inline' | 'lines' | 'arguments';
  /** Whether another argument of the call stands before them on their line. */
  readonly follows?: boolean | undefined;
  /** Whether the owner is given another thing after them, where they are `arguments`. */
  readonly followed?: boolean | undefined;
  /** The parameters drawn waiting for their value where the document does not hold one: those the owner must be given. */
  readonly waits?: readonly string[] | undefined;
}

/** Draws every parameter of an owner that is set, and any that is waiting for its value. */
export function OptionRows({
  entry,
  call,
  callPath,
  parameters,
  around,
  layout,
  follows = false,
  followed = false,
  waits = [],
}: OptionRowsProps): React.JSX.Element | null {
  // Whether a parameter is at what Polars holds when it is not given is the engine's to say.
  const atDefault = usePreparedStep()?.atDefault;
  const drafts = useDrafts();
  const step = useStepAt();
  const edits = useStepEdits();
  const node = useNode();
  // The other table of what these options stand in, such as an expression of `right_on`.
  const readTable = useContext(ReadTableContext);
  if (entry === null) return null;
  const isWaiting = ({ name }: ParameterView): boolean =>
    waits.includes(name) ||
    drafts.get(draftKey('option', step.id, pathKey(under(callPath, parameterSegment(name))))) !==
      undefined;
  // The parameters stand in the order of the entry, those that wait for a value among those that
  // are given.
  const drawn = entry.parameters
    .filter((parameter) => parameters.some((offered) => offered.name === parameter.name))
    .map((parameter) => ({ parameter, argument: namedArgumentOf(call, parameter.name) }))
    .filter(({ parameter, argument }) => argument !== undefined || isWaiting(parameter));
  // A parameter that reads the columns of another table is drawn against that table's.
  const surroundingsOf = (parameter: ParameterView): Surroundings => ({
    ...around,
    schema: columnsReadBy(parameter, call, node, around.schema),
    newColumnKey: newColumnKeyOf(call, parameter.name),
    followers: columnFollowers(entry, call, parameter.name),
  });
  const rows = drawn.map(({ parameter, argument }, at, all) => {
    const path = under(callPath, parameterSegment(parameter.name));
    // On a line of its own and in the brackets of a function each of these arguments has its name, and
    // so has one that waits for its value, which says what is waited for.
    const named =
      layout !== 'inline' || argument === undefined || !isByPosition(entry, call, parameter);
    const comma = layout === 'inline' && at < all.length - 1;
    return (
      <Row
        key={parameter.name}
        layout={layout}
        comma={layout === 'arguments' && (at < all.length - 1 || followed)}
        label={named ? <NameOf parameter={parameter} /> : null}
      >
        <ReadTableContext.Provider value={tableReadBy(parameter, call, readTable)}>
          {argument === undefined ? (
            // An option that has no value yet is not in the document: it waits here until it has one.
            <>
              <OneDrawing
                kind={parameter.kind}
                parameter={parameter}
                argument={undefined}
                path={null}
                describedAs={describe(parameter)}
                around={surroundingsOf(parameter)}
                openId={freshKey(step.id, openingPathOf(parameter, path))}
                onSet={(request) => {
                  drafts.clear(draftKey('option', step.id, pathKey(path)));
                  // What is picked for a parameter that holds a list is the first item of it.
                  void edits.setArgument(
                    path,
                    parameter.shape.shape === 'many' ? listArgument([request]) : request,
                  );
                }}
              />
              {comma && <Comma />}
            </>
          ) : (
            <ParameterDrawing
              parameter={parameter}
              argument={argument}
              path={path}
              around={surroundingsOf(parameter)}
              named={named}
              comma={comma}
              note={
                atDefault?.has(pathKey(path)) === true ? <Remark>same as the default</Remark> : null
              }
            />
          )}
        </ReadTableContext.Provider>
      </Row>
    );
  });
  if (rows.length === 0) return null;
  if (layout === 'lines') return <Lines>{rows}</Lines>;
  return (
    <>
      {layout === 'inline' && follows && <Comma />}
      {rows}
    </>
  );
}

/** Draws the name of `parameter` before its argument: with `=`, or alone before keyword arguments, which have names of their own. */
export function NameOf({ parameter }: { readonly parameter: ParameterView }): React.JSX.Element {
  return parameter.kind.kind === 'pairs' && pairsJoiner(parameter) === '=' ? (
    <Word>{parameter.shown}</Word>
  ) : (
    <ArgumentName>{parameter.shown}</ArgumentName>
  );
}

function Row({
  layout,
  comma,
  label,
  children,
}: {
  readonly layout: 'inline' | 'lines' | 'arguments';
  /** Whether another of the `arguments` follows it. */
  readonly comma: boolean;
  /** The parameter's name, or `null` where it has none. */
  readonly label: React.ReactNode;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  const drawn = label === null ? <>{children}</> : <Paired lead={label}>{children}</Paired>;
  switch (layout) {
    case 'inline':
      return drawn;
    case 'lines':
      return <Line>{drawn}</Line>;
    case 'arguments':
      return <Argument comma={comma}>{drawn}</Argument>;
    default:
      return layout satisfies never;
  }
}
