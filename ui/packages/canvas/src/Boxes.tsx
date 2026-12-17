/**
 * @file The box each node of the graph is drawn as, built on React Flow UI's
 * node and pins. Its slots have pins on the left edge and its outputs on the
 * right; its header names it, and double-clicking the name renames it. What
 * the host reported of it is shown as it came: what it is set to, the columns
 * it gives, its values and what it still lacks. Its buttons ask the canvas for
 * an edit: a file chosen, a node added after it, a value set, a list read from
 * a column, a slot emptied, the node removed, or a transform's steps opened.
 * Any edge or corner resizes it.
 */

import { NodeResizer, Position } from '@xyflow/react';
import type { Node, NodeProps } from '@xyflow/react';
import { useState } from 'react';

import { Popover, cn } from '@dageist/design';
import type { NodeKind, SlotView, Takes } from '@dageist/host';

import { useGraphActions } from './actions';
import { ColumnList } from './ColumnList';
import type { BoxOutput, BoxSlot, CanvasBox } from './graph';
import { NEW_INPUT_PIN } from './graph';
import {
  BaseNode,
  BaseNodeContent,
  BaseNodeFooter,
  BaseNodeHeader,
  BaseNodeHeaderTitle,
} from './react-flow-ui/base-node';
import { LabeledHandle } from './react-flow-ui/labeled-handle';

// React Flow requires a node's data to be an object type that has an index
// signature, which an interface does not, so this is a type alias.

/** A node's box, as React Flow holds it. */
export type GraphBoxNode = Node<{ readonly box: CanvasBox }, 'box'>;

/** The least size a box can be resized to. */
export const BOX_LEAST = { width: 260, height: 120 } as const;

/** The glyph beside a node's name, by its kind. */
const GLYPHS: Readonly<Record<NodeKind, string>> = {
  source: '▦',
  transform: 'ƒx',
  output: '⇥',
  parameters: '≔',
};

/** A small button in a box, which neither drags the box nor pans the canvas. */
function BoxButton({
  label,
  onPress,
  title,
  className,
  ref,
}: {
  readonly label: React.ReactNode;
  readonly onPress: () => void;
  readonly title: string;
  readonly className?: string;
  readonly ref?: React.Ref<HTMLButtonElement>;
}): React.JSX.Element {
  return (
    <button
      ref={ref}
      type="button"
      title={title}
      aria-label={title}
      onClick={onPress}
      className={cn(
        'nodrag cursor-pointer rounded-md border border-line-strong bg-panel px-2 py-0.5 font-mono text-[11px] text-muted hover:bg-hover hover:text-ink',
        className,
      )}
    >
      {label}
    </button>
  );
}

/** A name and its dtype on one line, as code is written. */
function NamedDtype({
  name,
  dtype,
  ink,
}: {
  readonly name: string;
  readonly dtype: string;
  readonly ink: string;
}): React.JSX.Element {
  return (
    <span className="flex min-w-0 items-baseline gap-2 font-mono text-[12px]">
      <span className={cn('truncate', ink)}>{name}</span>
      <span className="shrink-0 text-dtype">{dtype}</span>
    </span>
  );
}

/** The node's name, which double-clicking turns into an input that renames it. */
function Name({ box }: { readonly box: CanvasBox }): React.JSX.Element {
  const { rename } = useGraphActions();
  const [editing, setEditing] = useState(false);
  if (!editing) {
    return (
      <BaseNodeHeaderTitle
        title={`Double-click to rename ${box.name}`}
        onDoubleClick={() => {
          setEditing(true);
        }}
      >
        {box.name}
      </BaseNodeHeaderTitle>
    );
  }
  const finish = (field: HTMLInputElement, keep: boolean): void => {
    setEditing(false);
    const name = field.value.trim();
    if (keep && name !== '' && name !== box.name) rename(box.id, name);
  };
  return (
    <input
      // The input is shown because the name was double-clicked, so it takes the keys at once.
      // oxlint-disable-next-line jsx-a11y/no-autofocus
      autoFocus
      aria-label="Node name"
      defaultValue={box.name}
      // The whole name is selected, so that typing replaces it.
      onFocus={(event) => {
        event.currentTarget.select();
      }}
      className="nodrag min-w-0 flex-1 rounded border border-line-strong bg-canvas px-1 text-[13px] font-semibold text-ink outline-none"
      onBlur={(event) => {
        finish(event.currentTarget, true);
      }}
      onKeyDown={(event) => {
        if (event.key === 'Enter') finish(event.currentTarget, true);
        if (event.key === 'Escape') finish(event.currentTarget, false);
      }}
    />
  );
}

/** What fills a slot, in words: the node it reads, and the column or value. */
function fromText(slot: BoxSlot, nameOf: (node: string) => string): string {
  const { from } = slot;
  if (from === null) return 'Not connected';
  switch (from.kind) {
    case 'table':
      return nameOf(from.node);
    case 'column':
      return `${nameOf(from.node)} · ${from.column}`;
    case 'parameter':
      return `${nameOf(from.node)} · ${from.name}`;
    default:
      return from satisfies never;
  }
}

/** What a slot takes, as its pin says it. */
function takesWords(takes: Takes): string {
  switch (takes) {
    case 'table':
      return 'a table';
    case 'value':
      return 'a value';
    case 'list':
      return 'the values of a column';
    default:
      return takes satisfies never;
  }
}

/**
 * What a slot takes, in a word or two for its line. It is not styled as a dtype,
 * since `list` here means the values of a column, not Polars' List dtype.
 */
function takesShort(takes: Takes): string {
  switch (takes) {
    case 'table':
      return 'table';
    case 'value':
      return 'value';
    case 'list':
      return 'column values';
    default:
      return takes satisfies never;
  }
}

/** What a slot's pin is called: the table it takes, or the input and what it takes. */
function slotTitle(slot: BoxSlot): string {
  switch (slot.slot.kind) {
    case 'table':
      return 'Table the steps start from';
    case 'input':
      return `Input ${slot.label}, which takes ${takesWords(slot.takes)}`;
    case 'written':
      return 'Table the output writes';
    default:
      return slot.slot satisfies never;
  }
}

/** What a slot is called as the object of an action on it, such as disconnecting it. */
function slotObject(slot: BoxSlot): string {
  switch (slot.slot.kind) {
    case 'table':
      return 'the table the steps start from';
    case 'input':
      return `the input ${slot.label}`;
    case 'written':
      return 'the table the output writes';
    default:
      return slot.slot satisfies never;
  }
}

/** The columns a list slot may be read from, each table that fits it by its columns. */
function ColumnPicker({
  box,
  slot,
  anchor,
  onDismiss,
}: {
  readonly box: CanvasBox;
  readonly slot: BoxSlot;
  readonly anchor: HTMLElement;
  readonly onDismiss: () => void;
}): React.JSX.Element {
  const { connectColumn, columnsOf, nameOf } = useGraphActions();
  const tables = slot.feeds.flatMap((feed) => (feed.kind === 'table' ? [feed.node] : []));
  return (
    <Popover anchor={anchor} onDismiss={onDismiss}>
      <div className="flex max-h-(--popover-room) min-w-56 flex-col overflow-y-auto rounded-lg border border-line bg-panel py-1 text-[12px] shadow-lg">
        {tables.length === 0 && (
          <p className="m-0 px-3 py-1.5 text-muted">No table has a column for {slot.label}</p>
        )}
        {tables.map((table) => (
          <div key={table} className="flex flex-col">
            <p className="m-0 px-3 pt-1.5 pb-0.5 text-muted">{nameOf(table)}</p>
            {(columnsOf(table) ?? []).map((column) => (
              <button
                key={column.name}
                type="button"
                className="cursor-pointer px-5 py-1 text-left hover:bg-hover"
                onClick={() => {
                  connectColumn(box.id, slot.slot, table, column.name);
                  onDismiss();
                }}
              >
                <NamedDtype name={column.name} dtype={column.dtype} ink="text-column-ink" />
              </button>
            ))}
          </div>
        ))}
      </div>
    </Popover>
  );
}

/** A slot's line: its pin on the left edge, its name, what fills it, and its buttons. */
function SlotLine({
  box,
  slot,
}: {
  readonly box: CanvasBox;
  readonly slot: BoxSlot;
}): React.JSX.Element {
  const { disconnect, removeInput, nameOf } = useGraphActions();
  // The button the column picker opens against, kept as state so that drawing never reads a ref.
  const [picker, setPicker] = useState<HTMLButtonElement | null>(null);
  const [picking, setPicking] = useState(false);
  const input: SlotView = slot.slot;
  return (
    <LabeledHandle
      type="target"
      position={Position.Left}
      id={slot.pin}
      title={slotTitle(slot)}
      className="min-h-[24px]"
      labelClassName="flex flex-1 min-w-0 items-center gap-2 pr-3"
      label={
        <>
          <span className="flex min-w-0 items-baseline gap-2 font-mono text-[12px]">
            <span className="truncate text-input-ink">{slot.label}</span>
            <span className="shrink-0 font-sans text-[11px] text-muted">
              {takesShort(slot.takes)}
            </span>
          </span>
          <span
            className={cn(
              'min-w-0 flex-1 truncate text-right text-[11px]',
              slot.from === null ? 'text-danger' : 'text-muted',
            )}
          >
            {fromText(slot, nameOf)}
          </span>
          {slot.takes === 'list' && (
            <BoxButton
              ref={setPicker}
              label="Column…"
              title={`Read ${slot.label} from a column`}
              onPress={() => {
                setPicking(true);
              }}
            />
          )}
          {slot.from !== null && (
            <BoxButton
              label="×"
              title={`Disconnect ${slotObject(slot)}`}
              onPress={() => {
                disconnect(box.id, input);
              }}
            />
          )}
          {input.kind === 'input' && slot.from === null && (
            <BoxButton
              label="−"
              title={`Remove the input ${slot.label}`}
              onPress={() => {
                removeInput(box.id, input.name);
              }}
            />
          )}
          {picking && picker !== null && (
            <ColumnPicker
              box={box}
              slot={slot}
              anchor={picker}
              onDismiss={() => {
                setPicking(false);
              }}
            />
          )}
        </>
      }
    />
  );
}

/** An output's line: what it gives, with its pin on the right edge. */
function OutputLine({ output }: { readonly output: BoxOutput }): React.JSX.Element {
  if (output.kind === 'table') {
    return (
      <LabeledHandle
        type="source"
        position={Position.Right}
        id={output.pin}
        title="Table the node gives"
        className="min-h-[22px] pl-3"
        // The table's pin stays level with its first line, the header of its columns.
        handleClassName="top-[11px]!"
        labelClassName="flex-1 px-0 pr-3"
        label={
          output.columns === null ? (
            <span className="text-[12px] text-muted">Table · schema not resolved yet</span>
          ) : (
            <ColumnList columns={output.columns} />
          )
        }
      />
    );
  }
  return (
    <LabeledHandle
      type="source"
      position={Position.Right}
      id={output.pin}
      title={`Value ${output.name}`}
      className="min-h-[22px] pl-3"
      labelClassName="flex-1 px-0 pr-3"
      label={<NamedDtype name={output.name} dtype={output.dtype} ink="text-input-ink" />}
    />
  );
}

/** A Parameters node's values, each editable where it stands, and a line that adds one. */
function ParameterEditor({ box }: { readonly box: CanvasBox }): React.JSX.Element {
  const { setParameter, removeParameter, parameterDtypes } = useGraphActions();
  const [adding, setAdding] = useState(false);
  return (
    <div className="nodrag flex flex-col gap-1 px-3 py-2 text-[12px]">
      {box.parameters.map((parameter) => (
        <div key={parameter.name} className="flex items-center gap-2">
          <span className="w-24 truncate font-mono text-input-ink">{parameter.name}</span>
          <input
            // A literal the host changed is drawn afresh.
            key={parameter.value}
            aria-label={`Literal of ${parameter.name}`}
            defaultValue={parameter.value}
            className="min-w-0 flex-1 rounded border border-line bg-canvas px-1 font-mono text-value outline-none"
            onBlur={(event) => {
              const entered = event.currentTarget.value;
              if (entered !== parameter.value) {
                setParameter(box.id, parameter.name, parameter.dtype, entered);
              }
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter') event.currentTarget.blur();
            }}
          />
          <span className="shrink-0 font-mono text-dtype">{parameter.dtype}</span>
          <BoxButton
            label="×"
            title={`Remove the value ${parameter.name}`}
            onPress={() => {
              removeParameter(box.id, parameter.name);
            }}
          />
        </div>
      ))}
      {adding ? (
        <form
          className="flex items-center gap-1"
          onSubmit={(event) => {
            event.preventDefault();
            const form = new FormData(event.currentTarget);
            const stringOf = (field: string): string => {
              const value = form.get(field);
              return typeof value === 'string' ? value : '';
            };
            const name = stringOf('name').trim();
            if (name === '') return;
            setParameter(box.id, name, stringOf('dtype'), stringOf('value'));
            setAdding(false);
          }}
        >
          <input
            name="name"
            aria-label="Name of the new value"
            placeholder="name"
            className="w-20 rounded border border-line bg-canvas px-1 font-mono outline-none"
          />
          <select
            name="dtype"
            aria-label="Dtype of the new value"
            className="rounded border border-line bg-canvas font-mono text-dtype"
          >
            {parameterDtypes.map((dtype) => (
              <option key={dtype}>{dtype}</option>
            ))}
          </select>
          <input
            name="value"
            aria-label="Literal of the new value"
            placeholder="literal"
            className="w-20 min-w-0 flex-1 rounded border border-line bg-canvas px-1 font-mono outline-none"
          />
          <button
            type="submit"
            title="Add the value"
            className="nodrag rounded-md border border-line-strong px-2 text-muted hover:text-ink"
          >
            Add
          </button>
        </form>
      ) : (
        <BoxButton
          label="+ Value"
          title={`Add a value to ${box.name}`}
          className="self-start"
          onPress={() => {
            setAdding(true);
          }}
        />
      )}
    </div>
  );
}

/** Draws a node of the graph. */
export function GraphBox({ data, selected }: NodeProps<GraphBoxNode>): React.JSX.Element {
  const { box } = data;
  const actions = useGraphActions();
  const hasFile = box.kind === 'source' || box.kind === 'output';
  return (
    <>
      <NodeResizer
        isVisible
        minWidth={BOX_LEAST.width}
        minHeight={BOX_LEAST.height}
        onResizeEnd={(_event, params) => {
          actions.resized(box.id, {
            x: Math.round(params.x),
            y: Math.round(params.y),
            width: Math.round(params.width),
            height: Math.round(params.height),
          });
        }}
      />
      <BaseNode
        className={cn(
          'flex h-full min-w-[260px] flex-col text-[13px]',
          selected && 'ring-1 ring-accent',
        )}
      >
        <BaseNodeHeader>
          <span aria-hidden="true" className="text-accent">
            {GLYPHS[box.kind]}
          </span>
          <Name box={box} />
          <BoxButton
            label="×"
            title={`Remove the node ${box.name}`}
            onPress={() => {
              actions.remove(box.id);
            }}
          />
        </BaseNodeHeader>
        <p
          className="m-0 truncate border-b px-3 py-1.5 text-[12px] text-muted"
          title={box.file?.path}
        >
          {box.summary}
        </p>
        {box.problems.length > 0 && (
          <ul className="m-0 list-none border-b px-3 py-1.5 text-[12px] text-danger">
            {box.problems.map((problem) => (
              <li key={problem}>{problem}</li>
            ))}
          </ul>
        )}
        {box.slots.length > 0 && (
          <BaseNodeContent className="gap-y-0.5 px-0 py-2">
            {box.slots.map((slot) => (
              <SlotLine key={slot.pin} box={box} slot={slot} />
            ))}
            {box.newInput !== null && (
              <LabeledHandle
                type="target"
                position={Position.Left}
                id={NEW_INPUT_PIN}
                title="Drop a wire to add an input"
                className="min-h-[22px]"
                label={<span className="text-[12px] text-muted">+ Input</span>}
              />
            )}
          </BaseNodeContent>
        )}
        {box.kind === 'parameters' && <ParameterEditor box={box} />}
        {box.outputs.length > 0 && (
          <BaseNodeContent className="nowheel nodrag min-h-0 flex-1 gap-y-0.5 overflow-y-auto border-t px-0 py-2">
            {box.outputs.map((output) => (
              <OutputLine key={output.pin} output={output} />
            ))}
          </BaseNodeContent>
        )}
        {box.kind === 'output' && box.columns !== null && (
          <div className="nowheel nodrag min-h-0 flex-1 overflow-y-auto border-t px-3 py-2">
            <ColumnList columns={box.columns} />
          </div>
        )}
        <BaseNodeFooter className="flex-row flex-wrap gap-1.5 py-2">
          {hasFile && (
            <BoxButton
              label={box.file === null ? 'Choose file…' : 'Change file…'}
              title={box.kind === 'source' ? 'Choose the file to read' : 'Choose the file to write'}
              onPress={() => {
                actions.chooseFile(box.id, box.kind === 'source' ? 'open' : 'save');
              }}
            />
          )}
          {box.kind === 'transform' && (
            <BoxButton
              label="Edit steps"
              title={`Edit the steps of ${box.name}`}
              className="text-accent"
              onPress={() => {
                actions.editSteps(box.id);
              }}
            />
          )}
          {(box.kind === 'source' || box.kind === 'transform') && (
            <>
              <BoxButton
                label="+ Transform"
                title={`Add a transform that reads the table of ${box.name}`}
                onPress={() => {
                  actions.addFollowing(box.id, 'transform');
                }}
              />
              <BoxButton
                label="+ Output"
                title={`Add an output that writes the table of ${box.name}`}
                onPress={() => {
                  actions.addFollowing(box.id, 'output');
                }}
              />
            </>
          )}
        </BaseNodeFooter>
      </BaseNode>
    </>
  );
}
