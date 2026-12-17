import { describe, expect, it } from 'vitest';

import { DecodeError } from './decode';
import { decodeIdentity, decodeTable } from './decode-sample';
import resultFixture from '../fixtures/table-result.json';
import workingWindowFixture from '../fixtures/table-working-window.json';
import { replaced, withProperty, without } from '../test-support/tamper';

function refusal(decode: (value: unknown) => unknown, value: unknown): DecodeError {
  try {
    decode(value);
  } catch (error) {
    if (error instanceof DecodeError) return error;
    throw error;
  }
  throw new Error('the value was not refused');
}

describe('the identity of the core', () => {
  it('is its name and its version', () => {
    expect(decodeIdentity({ name: 'dageist', version: '0.1.0' })).toEqual({
      name: 'dageist',
      version: '0.1.0',
    });
  });

  it('is refused where a field is missing, another kind, or one the contract lacks', () => {
    expect(refusal(decodeIdentity, { name: 'dageist' }).message).toBe(
      '$: is missing the key "version"',
    );
    expect(refusal(decodeIdentity, { name: 'dageist', version: 1 }).message).toBe(
      '$.version: must be a string, not a number',
    );
    expect(refusal(decodeIdentity, { name: 'dageist', version: '0.1.0', build: 3 }).message).toBe(
      '$: has the key "build", which the contract lacks',
    );
  });
});

describe('the shape of an opened table', () => {
  it('is its row count, its columns and its figures as the host wrote them', () => {
    const workingWindow = decodeTable(workingWindowFixture);
    expect(workingWindow.rows).toBe(46);
    expect(workingWindow).toMatchObject({
      figures: { rows: '46 rows', columns: '12 columns', opened: '12.0 ms' },
    });
    expect(workingWindow.columns).toHaveLength(12);
    expect(workingWindow.columns[0]).toEqual({ name: 'document_id', dtype: 'str', numeric: false });
    expect(workingWindow.columns[1]).toEqual({
      name: 'timestamp',
      dtype: 'datetime[μs]',
      numeric: false,
    });
    expect(workingWindow.columns[8]).toEqual({ name: 'measure_001', dtype: 'f64', numeric: true });
    expect(workingWindow.columns[9]).toEqual({ name: 'measure_002', dtype: 'i32', numeric: true });

    const result = decodeTable(resultFixture);
    expect(result.rows).toBe(192);
    expect(result).toMatchObject({
      figures: { rows: '192 rows', columns: '12 columns', opened: '12.0 ms' },
    });
  });

  it('is an empty table with no columns', () => {
    const empty = {
      rows: 0,
      columns: [],
      figures: { rows: '0 rows', columns: '0 columns', opened: '0 µs' },
    };
    expect(decodeTable(empty)).toEqual(empty);
  });

  it('is refused for a row count that is not a non-negative integer, and a malformed column', () => {
    expect(refusal(decodeTable, replaced(workingWindowFixture, ['rows'], -1)).message).toBe(
      '$.rows: must be a non-negative integer, not -1',
    );
    expect(refusal(decodeTable, replaced(workingWindowFixture, ['rows'], '3')).message).toBe(
      '$.rows: must be an integer, not a string',
    );
    expect(
      refusal(decodeTable, without(workingWindowFixture, ['columns', 0], 'dtype')).message,
    ).toBe('$.columns[0]: is missing the key "dtype"');
    expect(
      refusal(decodeTable, without(workingWindowFixture, ['columns', 0], 'numeric')).message,
    ).toBe('$.columns[0]: is missing the key "numeric"');
    expect(
      refusal(decodeTable, replaced(workingWindowFixture, ['columns', 0, 'numeric'], 'no')).message,
    ).toBe('$.columns[0].numeric: must be a Boolean, not a string');
  });

  it('is refused where the figures are missing, another kind, or more than the contract has', () => {
    expect(refusal(decodeTable, without(workingWindowFixture, [], 'figures')).message).toBe(
      '$: is missing the key "figures"',
    );
    expect(refusal(decodeTable, without(workingWindowFixture, ['figures'], 'opened')).message).toBe(
      '$.figures: is missing the key "opened"',
    );
    expect(
      refusal(decodeTable, replaced(workingWindowFixture, ['figures', 'rows'], 46)).message,
    ).toBe('$.figures.rows: must be a string, not a number');
    expect(
      refusal(decodeTable, withProperty(workingWindowFixture, ['figures'], 'closed', '1 ms'))
        .message,
    ).toBe('$.figures: has the key "closed", which the contract lacks');
  });
});
