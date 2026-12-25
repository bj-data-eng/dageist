import { describe, expect, it } from 'vitest';

import { decodeCatalogue, decodeNode } from '@dageist/host';
import type { CallView } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import nodeFixture from '../../../host/fixtures/node-inputs.json';
import {
  columnHint,
  columnsReadBy,
  findInput,
  inputDetail,
  inputLines,
  originWords,
  tableReadBy,
  sourceLines,
} from './inputs';

// What the host writes of the document-timing node.
const node = decodeNode(nodeFixture);

/** The input of the node called `name`. */
function inputNamed(name: string): NonNullable<ReturnType<typeof findInput>> {
  const found = findInput(node, name);
  if (found === null) throw new Error(`no input ${name}`);
  return found;
}

/** A `join` whose `other` is the table `table`. */
function joining(table: string): CallView {
  return {
    entry: 'LazyFrame.join',
    arguments: [{ parameter: 'other', value: { kind: 'table', name: table } }],
  };
}

describe('the columns a parameter is picked from', () => {
  const given = [{ name: 'order_id', dtype: 'Int64' }];
  const names = (columnsOf: string | null, table: string) =>
    columnsReadBy({ columnsOf }, joining(table), node, given).map((column) => column.name);

  it('are those of the step for a parameter that reads no other table', () => {
    expect(names(null, 'step_sla')).toEqual(['order_id']);
  });

  it('are those of the table the call names in the parameter that `columnsOf` says', () => {
    expect(names('other', 'step_sla')).toEqual(['step', 'sla_days']);
  });

  it('are none where the table named there is not connected, or no table is named', () => {
    expect(names('other', 'absent')).toEqual([]);
    expect(names('on_columns', 'step_sla')).toEqual([]);
  });
});

describe('the parameters of `join_asof` that are picked from the second table', () => {
  const entry = decodeCatalogue(catalogueFixture).entries.find(
    (candidate) => candidate.id === 'LazyFrame.join_asof',
  );
  const given = [{ name: 'order_id', dtype: 'Int64' }];
  const picked = (name: string) => {
    const parameter = entry?.parameters.find((candidate) => candidate.name === name);
    if (parameter === undefined) throw new Error(`no parameter ${name}`);
    return columnsReadBy(parameter, joining('step_sla'), node, given).map((column) => column.name);
  };

  it('are `right_on` and `by_right`', () => {
    expect(picked('right_on')).toEqual(['step', 'sla_days']);
    expect(picked('by_right')).toEqual(['step', 'sla_days']);
  });

  it('are not the others, which are picked from the columns of the step', () => {
    for (const name of ['left_on', 'on', 'by_left', 'by']) {
      expect(picked(name)).toEqual(['order_id']);
    }
  });
});

describe('the table a parameter reads other than the step’s', () => {
  it('is the one the call names in the parameter that `columnsOf` says', () => {
    expect(tableReadBy({ columnsOf: 'other' }, joining('step_sla'), null)).toBe('step_sla');
  });

  it('is that of what it stands in for a parameter that reads no other table', () => {
    expect(tableReadBy({ columnsOf: null }, joining('step_sla'), 'products')).toBe('products');
    expect(tableReadBy({ columnsOf: null }, joining('step_sla'), null)).toBeNull();
  });

  it('is none where no table is named in the parameter that `columnsOf` says', () => {
    expect(tableReadBy({ columnsOf: 'on_columns' }, joining('step_sla'), 'products')).toBeNull();
  });
});

describe('the hint of a column', () => {
  const column = { name: 'order_id', dtype: 'Int64' };
  const made = new Map([['order_id', 2]]);

  it('says the other table it is picked from, whatever step made a column of its name', () => {
    expect(columnHint(column, 'products', made, 'orders')).toBe('order_id · Int64 · from products');
  });

  it('says the step that last made a column of the step’s table, or else its source', () => {
    expect(columnHint(column, null, made, 'orders')).toBe('order_id · Int64 · from step 2');
    expect(columnHint(column, null, new Map(), 'orders')).toBe('order_id · Int64 · from orders');
  });
});

describe('what supplies an input', () => {
  it('is said as the node, as a column of a node, or as parameters', () => {
    expect(originWords({ kind: 'node', name: 'SLA by step' })).toBe('SLA by step');
    expect(originWords({ kind: 'column', node: 'Holiday calendar', column: 'date' })).toBe(
      'Holiday calendar · column "date"',
    );
    expect(originWords({ kind: 'parameter' })).toBe('Parameters');
  });
});

describe('the lines that describe the node’s inputs', () => {
  it('give a table its source and its columns', () => {
    expect(inputLines(inputNamed('step_sla'))).toEqual([
      'step_sla · table',
      'from SLA by step',
      'step · String',
      'sla_days · Int64',
    ]);
  });

  it('give a value its dtype, its source and the value the engine wrote', () => {
    expect(inputLines(inputNamed('as_of'))).toEqual([
      'as_of · Date',
      'from Parameters',
      '2026-03-02',
    ]);
    expect(inputLines(inputNamed('sla_cutoff'))).toEqual([
      'sla_cutoff · Int64',
      'from Parameters',
      '1',
    ]);
  });

  it('give a list its dtype, its source and its values', () => {
    expect(inputLines(inputNamed('holidays'))).toEqual([
      'holidays · list of Date',
      'from Holiday calendar · column "date"',
      '2026-03-03, 2026-03-05',
    ]);
  });

  it('write a value the engine gave as null, and the values that follow a list’s, as the contract allows', () => {
    expect(
      inputLines({
        kind: 'value',
        name: 'nothing',
        from: { kind: 'parameter' },
        dtype: 'Int64',
        value: null,
      }),
    ).toEqual(['nothing · Int64', 'from Parameters', '—']);
    expect(
      inputLines({
        kind: 'list',
        name: 'many',
        from: { kind: 'node', name: 'Calendar' },
        dtype: 'Int64',
        values: { shown: ['1', null], more: 5 },
      }),
    ).toEqual(['many · list of Int64', 'from Calendar', '1, —, …']);
  });

  it('say the table the first step is given, with where it comes from', () => {
    const { source } = node;
    if (source === null) throw new Error('the node fixture holds no table');
    expect(sourceLines(source)).toEqual([
      'documents · table · the first step is given its rows',
      'from Documents',
      'document_id · String',
      'timestamp · Datetime(us)',
      'step_to · String',
      'owner · String',
      'row_days · Int64',
    ]);
  });
});

describe('the short description beside an input’s name', () => {
  it('is the number of columns of a table, the dtype of a value and the inner dtype of a list', () => {
    expect(inputDetail(inputNamed('step_sla'))).toBe('2 columns');
    expect(inputDetail(inputNamed('as_of'))).toBe('Date');
    expect(inputDetail(inputNamed('holidays'))).toBe('list of Date');
  });
});
