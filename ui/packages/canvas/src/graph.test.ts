import { describe, expect, it } from 'vitest';

import { decodeGraph } from '@dageist/host';

import graphFixture from '../../host/fixtures/graph.json';
import { NEW_INPUT_PIN, canvasGraph, connectEdit, guessedHeight, positionsOf } from './graph';

// What the host writes of the graph the application opens on.
const graph = canvasGraph(decodeGraph(graphFixture));

// The ids the host gives the starting graph's nodes, in the order it adds them.
const DOCUMENTS = '00000000-0000-7000-8000-000000000001';
const SLA = '00000000-0000-7000-8000-000000000002';
const NAMES = '00000000-0000-7000-8000-000000000003';
const CALENDAR = '00000000-0000-7000-8000-000000000004';
const PARAMETERS = '00000000-0000-7000-8000-000000000005';
const TIMING = '00000000-0000-7000-8000-000000000006';
const OUTPUT = '00000000-0000-7000-8000-000000000007';

describe('the graph the application opens on', () => {
  it('has one box for each node, each after the boxes it reads', () => {
    expect(graph.boxes.map((box) => box.id)).toEqual([
      DOCUMENTS,
      SLA,
      NAMES,
      CALENDAR,
      PARAMETERS,
      TIMING,
      OUTPUT,
    ]);
  });

  it('gives a Parameters node an output for each value', () => {
    const parameters = graph.boxes.find((box) => box.kind === 'parameters');
    expect(parameters?.outputs).toEqual([
      { kind: 'value', pin: 'parameter:as_of', name: 'as_of', dtype: 'Date', value: '2026-03-02' },
      {
        kind: 'value',
        pin: 'parameter:sla_cutoff',
        name: 'sla_cutoff',
        dtype: 'Int64',
        value: '1',
      },
    ]);
  });

  it('gives the transform a pin for the table it begins from and for each input', () => {
    const transform = graph.boxes.find((box) => box.id === TIMING);
    expect(transform?.slots.map((slot) => [slot.pin, slot.label, slot.takes])).toEqual([
      ['table', 'starts from', 'table'],
      ['input:as_of', 'as_of', 'value'],
      ['input:holidays', 'holidays', 'list'],
      ['input:sla_cutoff', 'sla_cutoff', 'value'],
      ['input:step_names', 'step_names', 'table'],
      ['input:step_sla', 'step_sla', 'table'],
    ]);
  });

  it('draws a wire for each reference, a list from its table with the column it reads', () => {
    expect(graph.wires).toHaveLength(7);
    expect(graph.wires).toContainEqual({
      id: `${CALENDAR}/table->${TIMING}/input:holidays`,
      source: CALENDAR,
      sourcePin: 'table',
      target: TIMING,
      targetPin: 'input:holidays',
      column: 'date',
    });
    expect(graph.wires).toContainEqual({
      id: `${PARAMETERS}/parameter:as_of->${TIMING}/input:as_of`,
      source: PARAMETERS,
      sourcePin: 'parameter:as_of',
      target: TIMING,
      targetPin: 'input:as_of',
      column: null,
    });
  });
});

describe('a dragged connection', () => {
  it('connects a table to a table slot the host says it fits', () => {
    expect(
      connectEdit(graph, {
        source: NAMES,
        sourcePin: 'table',
        target: TIMING,
        targetPin: 'table',
      }),
    ).toEqual({
      edit: 'connect',
      node: TIMING,
      slot: { kind: 'table' },
      from: { kind: 'table', node: NAMES },
    });
  });

  it('connects a parameter to a value slot, and not to a table slot', () => {
    const value = {
      source: PARAMETERS,
      sourcePin: 'parameter:sla_cutoff',
      target: TIMING,
      targetPin: 'input:as_of',
    };
    expect(connectEdit(graph, value)).toMatchObject({ edit: 'connect' });
    expect(connectEdit(graph, { ...value, targetPin: 'table' })).toBeNull();
  });

  it('does not connect a table to a list, which is read from a column', () => {
    expect(
      connectEdit(graph, {
        source: CALENDAR,
        sourcePin: 'table',
        target: TIMING,
        targetPin: 'input:holidays',
      }),
    ).toBeNull();
  });

  it('does not connect what the host did not offer, such as the transform to its own source', () => {
    expect(
      connectEdit(graph, {
        source: TIMING,
        sourcePin: 'table',
        target: TIMING,
        targetPin: NEW_INPUT_PIN,
      }),
    ).toBeNull();
  });

  it('adds an input when a wire is dropped on the new-input pin', () => {
    expect(
      connectEdit(graph, {
        source: NAMES,
        sourcePin: 'table',
        target: TIMING,
        targetPin: NEW_INPUT_PIN,
      }),
    ).toEqual({
      edit: 'connectNew',
      node: TIMING,
      from: { kind: 'table', node: NAMES },
    });
  });

  it('is `null` while either end is missing', () => {
    expect(
      connectEdit(graph, { source: null, sourcePin: null, target: DOCUMENTS, targetPin: 'table' }),
    ).toBeNull();
  });
});

describe('where the boxes stand', () => {
  it('puts each box no further left than the boxes it reads, in columns by depth', () => {
    const positions = positionsOf(graph, () => 100);
    expect(positions.get(DOCUMENTS)).toEqual({ x: 0, y: 0 });
    expect(positions.get(SLA)).toEqual({ x: 0, y: 132 });
    expect(positions.get(TIMING)).toEqual({ x: 400, y: 0 });
    expect(positions.get(OUTPUT)).toEqual({ x: 800, y: 0 });
  });

  it('keeps a box where the host set its bounds', () => {
    const view = decodeGraph(graphFixture);
    const positioned = canvasGraph({
      ...view,
      nodes: view.nodes.map((node) =>
        node.id === DOCUMENTS
          ? { ...node, bounds: { x: -40, y: 12, width: null, height: null } }
          : node,
      ),
    });
    expect(positionsOf(positioned, () => 100).get(DOCUMENTS)).toEqual({ x: -40, y: 12 });
  });

  it('guesses a taller box for more lines', () => {
    const [documents, calendar] = graph.boxes;
    expect(documents !== undefined && calendar !== undefined).toBe(true);
    if (documents === undefined || calendar === undefined) return;
    expect(guessedHeight(documents)).toBeGreaterThan(guessedHeight(calendar));
  });
});
