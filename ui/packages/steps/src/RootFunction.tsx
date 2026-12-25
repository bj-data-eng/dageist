/**
 * @file A root function of an expression, drawn as the editor draws `when`: its name, and under
 * it what it is given on lines of its own. A function that takes several values owns a list of
 * them, one expression to a line, with a faint word waiting to add one; a function whose values
 * are named parameters shows each by its Polars name with an expression of its own; its other
 * options follow its name as a method's options follow the method's. Which parameter is drawn how
 * is decided in `model/rootFunctions.ts`, and this only draws what that says.
 */

import { useContext } from 'react';

import type { Fresh } from '@dageist/design';
import {
  Token,
  FreshContext,
  Line,
  Lines,
  ParameterName,
  ParameterGrid,
  ArgumentCell,
} from '@dageist/design';
import type { CallView, EntryView } from '@dageist/host';

import { useStepAt, useStepEdits } from './editor';
import { OptionRows, describe, freshKey } from './Parameters';
import { useContextPositions } from './contextPositions';
import { ValueSlot } from './Values';
import type { Path } from './model/doc';
import {
  ROOT_SEGMENT,
  expressionOf,
  namedArgumentOf,
  itemSegment,
  parameterSegment,
  pathKey,
  under,
} from './model/doc';
import type { Schema } from './model/schema';
import { within } from './model/insertionPoint';
import { HOLE, listArgument } from './model/requests';
import type { Opening, ValueList } from './model/rootFunctions';
import {
  hasLines,
  inlineOptions,
  lineOptions,
  openingAfterWrap,
  openingOf,
  rootFunctionLayoutOf,
  valueLabels,
  valuesOf,
} from './model/rootFunctions';

/**
 * Marks what opens as soon as the function `entry` has been made the root of the expression at
 * `path` of the step `stepId`: the first thing it must be given, or the list of methods after it
 * where it must be given nothing.
 */
export function markOpening(
  fresh: Fresh,
  stepId: string,
  path: Path,
  entry: EntryView | null,
): void {
  mark(fresh, stepId, path, openingOf(entry));
}

/**
 * Marks what opens as soon as the expression at `path` of the step `stepId` has been put inside the
 * function `entry` as its first value: the next thing the function must be given, or nothing.
 */
export function markOpeningAfterWrap(
  fresh: Fresh,
  stepId: string,
  path: Path,
  entry: EntryView | null,
): void {
  mark(fresh, stepId, path, openingAfterWrap(entry));
}

/**
 * Marks `opening`, which is of the root function of the expression at `path` of the step `stepId`.
 */
function mark(fresh: Fresh, stepId: string, path: Path, opening: Opening): void {
  switch (opening.kind) {
    case 'parameter': {
      const part = under(path, ROOT_SEGMENT, parameterSegment(opening.parameter));
      fresh.mark(
        freshKey(stepId, opening.item === null ? part : under(part, itemSegment(opening.item))),
      );
      return;
    }
    case 'methods':
      fresh.mark(`${freshKey(stepId, path)}:method`);
      return;
    case 'nothing':
      return;
    default:
      opening satisfies never;
  }
}

/** Sets what a row of a list holds in the column of the values, with no name before it. */
function Cells({ children }: { readonly children: React.ReactNode }): React.JSX.Element {
  return (
    <>
      <ParameterName />
      <ArgumentCell>{children}</ArgumentCell>
    </>
  );
}

interface ValueLinesProps {
  readonly list: ValueList;
  /** The function's call. */
  readonly call: CallView;
  /** The way to the call in the step. */
  readonly callPath: Path;
  readonly schema: Schema;
}

/**
 * Draws the values of a list, each as an expression on a line of its own, and a faint word that
 * adds another.
 */
function ValueLines({ list, call, callPath, schema }: ValueLinesProps): React.JSX.Element {
  const fresh = useContext(FreshContext);
  const edits = useStepEdits();
  const step = useStepAt();
  const outer = useContextPositions();
  const { rest } = list;
  const restPath = under(callPath, parameterSegment(rest.name));
  const held = namedArgumentOf(call, rest.name);
  const count = held?.kind === 'list' ? held.items.length : 0;
  return (
    <>
      {valuesOf(list, call).map(({ parameter, item }) => {
        const parameterPath = under(callPath, parameterSegment(parameter.name));
        const path = item === null ? parameterPath : under(parameterPath, itemSegment(item));
        const given = namedArgumentOf(call, parameter.name);
        const value =
          item === null ? given : given?.kind === 'list' ? given.items[item] : undefined;
        // The values stand where the expression stands, unless the catalogue names a position for
        // them.
        const contextPositionsOfParameter = within(outer, parameter.contextPosition);
        return (
          <Cells key={pathKey(path)}>
            <ValueSlot
              expression={expressionOf(value)}
              path={path}
              schema={schema}
              label={describe(parameter)}
              contextPositions={
                contextPositionsOfParameter.length === 0 ? null : contextPositionsOfParameter
              }
              argument={null}
              openId={freshKey(step.id, path)}
              // The first value is the one the function must be given, so it is only unset.
              item={
                item === null
                  ? undefined
                  : {
                      part: 'functionItem',
                      onRemove: () => {
                        void edits.removeItem(path);
                      },
                    }
              }
              onSet={(request) => {
                void edits.setArgument(path, request);
              }}
            />
          </Cells>
        );
      })}
      <Cells>
        <Token
          label="+"
          tone="ink"
          look="plain"
          waits
          describedAs={`Add an item to ${rest.shown}`}
          onPress={() => {
            fresh.mark(freshKey(step.id, under(restPath, itemSegment(count))));
            if (held === undefined) void edits.setArgument(restPath, listArgument([HOLE]));
            else void edits.insertItem(restPath, count, HOLE);
          }}
        />
      </Cells>
    </>
  );
}

/** What a root function of an expression shows and reports. */
export interface RootFunctionProps {
  /** The function's entry, or `null` where the catalogue lacks it. */
  readonly entry: EntryView | null;
  /** The root call of the expression. */
  readonly call: CallView;
  /** The way to the call in the step. */
  readonly callPath: Path;
  readonly schema: Schema;
  /** The function's name as a word, with what can be done to it. */
  readonly name: React.JSX.Element;
  /** The methods that carry on from the function, or `null` where there are none. */
  readonly methods: React.JSX.Element | null;
}

/**
 * Draws a root function of an expression: its name, with the options that are not expressions
 * after it, then what it is given on lines of its own beneath, and the methods that carry on from
 * it on a last line. A function that is given nothing on lines of its own is drawn on one line.
 */
export function RootFunction({
  entry,
  call,
  callPath,
  schema,
  name,
  methods,
}: RootFunctionProps): React.JSX.Element {
  const layout = rootFunctionLayoutOf(entry);
  const around = { schema, items: (of: string) => valueLabels(entry, call, of) };
  const options = (
    <OptionRows
      entry={entry}
      call={call}
      callPath={callPath}
      parameters={inlineOptions(layout)}
      around={around}
      layout="inline"
    />
  );
  if (!hasLines(layout, call)) {
    return (
      <>
        {name}
        {options}
        {methods}
      </>
    );
  }
  return (
    <>
      {name}
      {options}
      <ParameterGrid>
        <OptionRows
          entry={entry}
          call={call}
          callPath={callPath}
          parameters={layout.required}
          around={around}
          layout="cells"
          waits={layout.required.map((parameter) => parameter.name)}
        />
        {layout.lists.map((list) => (
          <ValueLines
            key={list.rest.name}
            list={list}
            call={call}
            callPath={callPath}
            schema={schema}
          />
        ))}
        <OptionRows
          entry={entry}
          call={call}
          callPath={callPath}
          parameters={lineOptions(layout)}
          around={around}
          layout="cells"
        />
      </ParameterGrid>
      {methods !== null && (
        <Lines>
          <Line>{methods}</Line>
        </Lines>
      )}
    </>
  );
}
