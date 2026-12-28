/**
 * @file A root function of an expression, drawn as a call: its name, and in round brackets what it is
 * given. A function that takes several values owns a list of them, with a faint word waiting to add
 * one; a function whose values are named parameters shows each by its Polars name with an expression
 * of its own; its other options come after these. Which parameter is drawn how, and whether each has a
 * line of its own, is decided in `model/rootFunctions.ts`, and this only draws what that says.
 */

import { useContext } from 'react';

import type { Fresh } from '@dageist/design';
import { Argument, Enclosed, FreshContext, Token } from '@dageist/design';
import type { CallView, EntryView, ParameterView } from '@dageist/host';

import { draftKey, useDrafts } from './drafts';
import { useStepAt, useStepEdits } from './editor';
import { useCatalogue } from './EngineProvider';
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
  hasBrackets,
  openingAfterWrap,
  openingOf,
  rootFunctionLayoutOf,
  standsOnLines,
  valueLabels,
  valueOf,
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

interface ValueArgumentsProps {
  readonly list: ValueList;
  /** The function's call. */
  readonly call: CallView;
  /** The way to the call in the step. */
  readonly callPath: Path;
  readonly schema: Schema;
  /** Whether the function is given something after the list. */
  readonly followed: boolean;
}

/** Draws the values of a list, each as an expression, and a faint word that adds another. */
function ValueArguments({
  list,
  call,
  callPath,
  schema,
  followed,
}: ValueArgumentsProps): React.JSX.Element {
  const fresh = useContext(FreshContext);
  const edits = useStepEdits();
  const step = useStepAt();
  const outer = useContextPositions();
  const { rest } = list;
  const restPath = under(callPath, parameterSegment(rest.name));
  const held = namedArgumentOf(call, rest.name);
  const count = held?.kind === 'list' ? held.items.length : 0;
  const values = valuesOf(list, call);
  return (
    <>
      {values.map((value, at) => {
        const { parameter, item } = value;
        const parameterPath = under(callPath, parameterSegment(parameter.name));
        const path = item === null ? parameterPath : under(parameterPath, itemSegment(item));
        // The values stand where the expression stands, unless the catalogue names a position for
        // them.
        const contextPositionsOfParameter = within(outer, parameter.contextPosition);
        return (
          <Argument key={pathKey(path)} comma={at < values.length - 1}>
            <ValueSlot
              expression={expressionOf(valueOf(call, value))}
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
          </Argument>
        );
      })}
      <Argument comma={followed}>
        <Token
          label="+ value"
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
      </Argument>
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
}

/**
 * Draws a root function of an expression as a call: its name and, in round brackets, the parts that it
 * must be given, its values and its options. One that is given nothing has no brackets.
 */
export function RootFunction({
  entry,
  call,
  callPath,
  schema,
  name,
}: RootFunctionProps): React.JSX.Element {
  const drafts = useDrafts();
  const step = useStepAt();
  const catalogue = useCatalogue();
  const layout = rootFunctionLayoutOf(entry);
  const around = { schema, items: (of: string) => valueLabels(entry, call, of) };
  // An option that waits for its value is not in the document yet.
  const isWaiting = (parameter: ParameterView): boolean =>
    drafts.get(
      draftKey('option', step.id, pathKey(under(callPath, parameterSegment(parameter.name)))),
    ) !== undefined;
  const hasOptions = layout.options.some(
    (parameter) => namedArgumentOf(call, parameter.name) !== undefined || isWaiting(parameter),
  );
  return (
    <>
      {name}
      <Enclosed
        kind="call"
        onLines={standsOnLines(layout, call, catalogue)}
        bare={!hasBrackets(layout, call) && !hasOptions}
      >
        <OptionRows
          entry={entry}
          call={call}
          callPath={callPath}
          parameters={layout.required}
          around={around}
          layout="arguments"
          waits={layout.required.map((parameter) => parameter.name)}
          followed={layout.lists.length > 0 || hasOptions}
        />
        {layout.lists.map((list) => (
          <ValueArguments
            key={list.rest.name}
            list={list}
            call={call}
            callPath={callPath}
            schema={schema}
            followed={hasOptions}
          />
        ))}
        <OptionRows
          entry={entry}
          call={call}
          callPath={callPath}
          parameters={layout.options}
          around={around}
          layout="arguments"
        />
      </Enclosed>
    </>
  );
}
