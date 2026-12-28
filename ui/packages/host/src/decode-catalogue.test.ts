import { describe, expect, it } from 'vitest';

import { DecodeError } from './decode';
import { decodeCatalogue } from './decode-catalogue';
import catalogueFixture from '../fixtures/catalogue.json';
import { at, replaced, withProperty, without } from '../test-support/tamper';

// The fixture is the host's catalogue, written from Rust by its snapshot test. It is read as
// `unknown`, as the host's answer is, and the decoder is what says what it is.
const catalogue: unknown = catalogueFixture;

/** The entry `id` of `value`, which is not decoded: where it is among the entries. */
function entryAt(value: unknown, id: string): number {
  const entries = at(value, ['entries']);
  if (!Array.isArray(entries)) throw new Error('no entries');
  const found = entries.findIndex(
    (entry: unknown) =>
      typeof entry === 'object' && entry !== null && 'id' in entry && entry.id === id,
  );
  if (found < 0) throw new Error(`no entry ${id}`);
  return found;
}

/** The path to the parameter `name` of the entry `id`. */
function parameterPath(value: unknown, id: string, name: string): Array<string | number> {
  const entry = entryAt(value, id);
  const parameters = at(value, ['entries', entry, 'parameters']);
  if (!Array.isArray(parameters)) throw new Error('no parameters');
  const found = parameters.findIndex(
    (parameter: unknown) =>
      typeof parameter === 'object' &&
      parameter !== null &&
      'name' in parameter &&
      parameter.name === name,
  );
  if (found < 0) throw new Error(`no parameter ${name} of ${id}`);
  return ['entries', entry, 'parameters', found];
}

function refusal(value: unknown): DecodeError {
  try {
    decodeCatalogue(value);
  } catch (error) {
    if (error instanceof DecodeError) return error;
    throw error;
  }
  throw new Error('the value was not refused');
}

/** The dtype with no parameters called `name`, as the host sends it. */
function simple(name: string): unknown {
  return { kind: 'simple', name };
}

/** The catalogue with `dtype` as the only dtype it lists. */
function withDtype(dtype: unknown): unknown {
  return { ...catalogueFixture, listedDtypes: [dtype] };
}

describe('the catalogue the host sends', () => {
  it('is read with its families in the order they are offered', () => {
    const decoded = decodeCatalogue(catalogue);
    expect(decoded.families.map((family) => family.key)).toEqual([
      'steps',
      'rows',
      'order',
      'cumulative',
      'rolling',
      'arithmetic',
      'maths',
      'trigonometry',
      'rounding',
      'aggregate',
      'temporal',
      'structs',
      'strings',
      'substrings',
      'search',
      'window',
      'grouped',
      'compare',
      'checks',
      'logic',
      'nulls',
      'conversion',
      'names',
      'functions',
      'condition',
    ]);
  });

  it('is read with the parameters of an entry as Polars gives them', () => {
    // `Expr.shift(n=1, *, fill_value=None)`.
    const shift = decodeCatalogue(catalogue).entries.find((entry) => entry.id === 'Expr.shift');
    expect(shift).toEqual({
      id: 'Expr.shift',
      applies: 'expression',
      grouped: null,
      family: 'rows',
      name: 'shift',
      hint: 'values shifted by n indices',
      head: null,
      lazy: true,
      parameters: [
        {
          name: 'n',
          shown: 'n',
          hint: 'number of indices to shift forward; negative shifts the other way',
          kind: { kind: 'expression' },
          shape: { shape: 'one' },
          default: { kind: 'integer', value: 1 },
          defaultSetting: { kind: 'integer', value: 1, shown: '1' },
          contextPosition: null,
          columnsOf: null,
          keywordOnly: false,
          offered: true,
        },
        {
          name: 'fill_value',
          shown: 'fill_value',
          hint: 'value to fill the resulting nulls with',
          kind: { kind: 'expression' },
          shape: { shape: 'one' },
          default: { kind: 'pythonNone' },
          defaultSetting: null,
          contextPosition: null,
          columnsOf: null,
          keywordOnly: true,
          offered: true,
        },
      ],
    });
  });

  it('is read with what each call of a grouping is there, and nothing of that for any other entry', () => {
    const entries = decodeCatalogue(catalogue).entries;
    const roles = (grouped: string | null) =>
      entries.filter((entry) => entry.grouped === grouped).map((entry) => entry.id);
    expect(roles('begins')).toEqual([
      'LazyFrame.group_by',
      'LazyFrame.group_by_dynamic',
      'LazyFrame.rolling',
    ]);
    expect(roles('having')).toEqual(['LazyGroupBy.having']);
    expect(roles('finishes')).toContain('LazyGroupBy.agg');
    expect(roles('finishes')).not.toContain('LazyGroupBy.having');
    // A call on a group by keeps its groups or finishes it, and no other entry does either.
    const onGroupBy = ['having', 'finishes'];
    expect(
      entries.filter(
        (entry) => onGroupBy.includes(entry.grouped ?? '') !== (entry.applies === 'grouped'),
      ),
    ).toEqual([]);
  });

  it('is refused where the role of a call on a group by is not one of the contract', () => {
    const index = decodeCatalogue(catalogue).entries.findIndex((entry) => entry.grouped !== null);
    expect(refusal(replaced(catalogue, ['entries', index, 'grouped'], 'keeps')).path).toBe(
      `$.entries[${String(index)}].grouped`,
    );
  });

  it('is read with the pattern of a method as a kind of its own and the Boolean parameter that makes it a literal string', () => {
    const entries = decodeCatalogue(catalogue).entries;
    const kindOf = (id: string, name: string) =>
      entries
        .find((entry) => entry.id === id)
        ?.parameters.find((parameter) => parameter.name === name)?.kind;
    // `contains`, `replace_all` and the others that take `literal` say it; the others take a
    // regular expression always.
    expect(kindOf('Expr.str.contains', 'pattern')).toEqual({
      kind: 'pattern',
      literalParameter: 'literal',
    });
    expect(kindOf('Expr.str.replace_all', 'pattern')).toEqual({
      kind: 'pattern',
      literalParameter: 'literal',
    });
    expect(kindOf('Expr.str.extract_groups', 'pattern')).toEqual({
      kind: 'pattern',
      literalParameter: null,
    });
    // The Boolean parameter is a parameter of the same entry, which the editor draws as it draws
    // any Boolean.
    expect(kindOf('Expr.str.contains', 'literal')).toEqual({ kind: 'boolean' });
  });

  it('is read with which parameters the editor offers, and those it does not offer left out of its options', () => {
    const entries = decodeCatalogue(catalogue).entries;
    const offered = (id: string, name: string) =>
      entries
        .find((entry) => entry.id === id)
        ?.parameters.find((parameter) => parameter.name === name)?.offered;
    // A pattern literal that is `None` is refused whatever `strict` says, so the editor does not
    // list it for `contains` and `find`, and a split's separator may be a column, which it decides
    // for.
    expect(offered('Expr.str.contains', 'strict')).toBe(false);
    expect(offered('Expr.str.find', 'strict')).toBe(false);
    expect(offered('Expr.str.contains', 'literal')).toBe(true);
    expect(offered('Expr.str.split', 'strict')).toBe(true);
  });

  it('is read with the time zone of a method as a kind of its own and whether it may be `None`', () => {
    const entries = decodeCatalogue(catalogue).entries;
    const kindOf = (id: string, name: string) =>
      entries
        .find((entry) => entry.id === id)
        ?.parameters.find((parameter) => parameter.name === name)?.kind;
    // Python's `replace_time_zone` takes `None` to take the zone off, and `convert_time_zone` a zone.
    expect(kindOf('Expr.dt.replace_time_zone', 'time_zone')).toEqual({
      kind: 'timeZone',
      none: { shown: 'None', hint: 'naive Datetime, with the time zone unset' },
    });
    expect(kindOf('Expr.dt.convert_time_zone', 'time_zone')).toEqual({
      kind: 'timeZone',
      none: null,
    });
    // How an ambiguous local time is resolved is a choice of Polars' words.
    expect(kindOf('Expr.dt.replace_time_zone', 'ambiguous')).toMatchObject({ kind: 'choice' });
  });

  it('is read with the context position of an expression parameter that a named context position holds', () => {
    const entries = decodeCatalogue(catalogue).entries;
    const contextPosition = (id: string, name: string) =>
      entries.find((entry) => entry.id === id)?.parameters.find((found) => found.name === name)
        ?.contextPosition;
    expect(contextPosition('LazyFrame.join', 'right_on')).toEqual({
      kind: 'outer',
      name: 'join_right',
    });
    expect(contextPosition('Expr.over', 'partition_by')).toEqual({
      kind: 'nested',
      name: 'over.partition_by',
    });
    expect(contextPosition('Expr.shift', 'n')).toBeNull();
    expect(contextPosition('LazyFrame.join', 'how')).toBeNull();
  });

  it('is read with each dtype a document can name, by its parts', () => {
    expect(decodeCatalogue(catalogue).listedDtypes).toEqual([
      ...['Boolean', 'Date', 'Time'].map(simple),
      { kind: 'datetime', timeUnit: 'us', timeZone: null },
      { kind: 'duration', timeUnit: 'us' },
      ...['Null', 'String', 'Binary', 'Categorical', 'Float16', 'Float32', 'Float64'].map(simple),
      ...['Int8', 'Int16', 'Int32', 'Int64', 'Int128'].map(simple),
      ...['UInt8', 'UInt16', 'UInt32', 'UInt64', 'UInt128'].map(simple),
      { kind: 'list', inner: simple('String') },
    ]);
  });

  it('is read with an enum and its categories', () => {
    const dtype = { kind: 'enum', categories: ['open', 'closed'] };
    expect(decodeCatalogue(withDtype(dtype)).listedDtypes).toEqual([dtype]);
    expect(refusal(withDtype({ kind: 'enum', categories: [1] })).message).toContain('categories');
  });

  it('is refused where a dtype has a unit or a kind the contract lacks', () => {
    expect(refusal(withDtype({ kind: 'duration', timeUnit: 's' })).message).toContain('timeUnit');
    expect(refusal(withDtype({ kind: 'list', inner: { kind: 'decimal' } })).message).toContain(
      'inner',
    );
  });

  it('is read with a choice, a per-item shape and the kinds of a pair', () => {
    const entries = decodeCatalogue(catalogue).entries;
    const parameter = (id: string, name: string) =>
      entries.find((entry) => entry.id === id)?.parameters.find((found) => found.name === name);
    expect(parameter('LazyFrame.join', 'how')?.kind).toEqual({
      kind: 'choice',
      words: ['inner', 'left', 'right', 'full', 'semi', 'anti', 'cross'].map((word) => ({
        word,
        shown: word,
      })),
    });
    expect(parameter('LazyFrame.sort', 'descending')?.shape).toEqual({
      shape: 'perItem',
      of: 'by',
    });
    expect(parameter('LazyFrame.with_columns', 'named_exprs')?.kind).toEqual({
      kind: 'pairs',
      key: { kind: 'column' },
      value: { kind: 'expression' },
      orOne: null,
    });
    // `cast` takes pairs of a column and a dtype, or one dtype for every column.
    expect(parameter('LazyFrame.cast', 'dtypes')?.kind).toEqual({
      kind: 'pairs',
      key: { kind: 'column' },
      value: { kind: 'dtype' },
      orOne: { kind: 'dtype' },
    });
    // `LazyFrame.join(other, ...)` has no default, which Python writes as nothing.
    expect(parameter('LazyFrame.join', 'other')).toMatchObject({
      kind: { kind: 'table' },
      default: { kind: 'required' },
    });
  });

  it('is refused where an entry names an applies the engine does not have', () => {
    const at0 = entryAt(catalogue, 'Expr.shift');
    expect(refusal(replaced(catalogue, ['entries', at0, 'applies'], 'method')).message).toBe(
      `$.entries[${String(at0)}].applies: must be one of "expression", "frame", "grouped", "function", "condition", not "method"`,
    );
  });

  it('is refused where a parameter has a kind the view does not draw', () => {
    const shift = entryAt(catalogue, 'Expr.shift');
    const refused = refusal(
      replaced(catalogue, ['entries', shift, 'parameters', 0, 'kind'], { kind: 'map' }),
    );
    expect(refused.path).toBe(`$.entries[${String(shift)}].parameters[0].kind.kind`);
    expect(refused.problem).toBe(
      'must be one of "expression", "column", "field", "value", "boolean", "choice", "dtype", "duration", "pattern", "timeZone", "table", "path", "pairs", not "map"',
    );
  });

  it('is refused where a parameter names a context position the tables do not', () => {
    const over = parameterPath(catalogue, 'Expr.over', 'partition_by');
    const refused = refusal(
      replaced(catalogue, [...over, 'contextPosition'], { kind: 'nested', name: 'over.by' }),
    );
    expect(refused.path).toBe(
      `$.entries[${String(over[1])}].parameters[${String(over[3])}].contextPosition.name`,
    );
    expect(refused.problem).toContain('must be one of "over.partition_by"');
  });

  it('is refused where the kind of a pair is wrong inside the pair', () => {
    const named = parameterPath(catalogue, 'LazyFrame.with_columns', 'named_exprs');
    const found = refusal(
      replaced(catalogue, [...named, 'kind', 'key'], { kind: 'column', extra: 1 }),
    );
    expect(found.path).toBe(
      `$.entries[${String(named[1])}].parameters[${String(named[3])}].kind.key`,
    );
    expect(found.problem).toBe('has the key "extra", which the contract lacks');
  });

  it('is refused where a field is missing, has another kind or is one the contract lacks', () => {
    const shift = entryAt(catalogue, 'Expr.shift');
    const base = ['entries', shift];
    expect(refusal(without(catalogue, base, 'hint')).message).toBe(
      `$.entries[${String(shift)}]: is missing the key "hint"`,
    );
    expect(refusal(replaced(catalogue, [...base, 'lazy'], 'yes')).message).toBe(
      `$.entries[${String(shift)}].lazy: must be a Boolean, not a string`,
    );
    expect(refusal(withProperty(catalogue, [], 'version', 1)).message).toBe(
      '$: has the key "version", which the contract lacks',
    );
    expect(refusal(replaced(catalogue, ['entries'], {})).message).toBe(
      '$.entries: must be an array, not an object',
    );
  });

  it('is refused where a parameter has no hint', () => {
    const n = parameterPath(catalogue, 'Expr.shift', 'n');
    const refused = refusal(without(catalogue, n, 'hint'));
    expect(refused.path).toBe(`$.entries[${String(n[1])}].parameters[${String(n[3])}]`);
    expect(refused.problem).toBe('is missing the key "hint"');
  });

  it('is refused where a default carries a value of another kind', () => {
    const shift = entryAt(catalogue, 'Expr.shift');
    const found = refusal(
      replaced(catalogue, ['entries', shift, 'parameters', 0, 'default'], {
        kind: 'integer',
        value: 1.5,
      }),
    );
    expect(found.problem).toBe('must be an integer, not 1.5');
  });
});

describe('the comparisons of a test', () => {
  it('are the entries that compare, with the signs of the language file, in the order they are offered', () => {
    // The signs are written as on paper: `≠`, `≥` and `≤` take one character each.
    expect(decodeCatalogue(catalogue).comparisons).toEqual([
      { entry: 'Expr.eq', sign: '==' },
      { entry: 'Expr.ne', sign: '≠' },
      { entry: 'Expr.gt', sign: '>' },
      { entry: 'Expr.ge', sign: '≥' },
      { entry: 'Expr.lt', sign: '<' },
      { entry: 'Expr.le', sign: '≤' },
    ]);
  });

  it('are refused with the path of what is wrong', () => {
    expect(refusal(without(catalogue, [], 'comparisons')).message).toBe(
      '$: is missing the key "comparisons"',
    );
    expect(refusal(without(catalogue, ['comparisons', 1], 'sign')).message).toBe(
      '$.comparisons[1]: is missing the key "sign"',
    );
    expect(refusal(replaced(catalogue, ['comparisons', 0, 'sign'], 1)).message).toBe(
      '$.comparisons[0].sign: must be a string, not a number',
    );
  });
});

describe('the default setting of a parameter', () => {
  const decoded = decodeCatalogue(catalogue);
  const parameterOf = (id: string, name: string) => {
    const found = decoded.entries
      .find((entry) => entry.id === id)
      ?.parameters.find((parameter) => parameter.name === name);
    if (found === undefined) throw new Error(`no parameter ${name} of ${id}`);
    return found;
  };

  it('are the engine’s: Polars’ default as a setting', () => {
    // Worked out from Python Polars: `join(how="inner", suffix="_right", coalesce=None)`.
    const how = parameterOf('LazyFrame.join', 'how');
    expect(how.defaultSetting).toEqual({ kind: 'word', value: 'inner' });
    expect(parameterOf('LazyFrame.join', 'suffix').defaultSetting).toEqual({
      kind: 'string',
      value: '_right',
      shown: '_right',
    });
    expect(parameterOf('Expr.shift', 'n').defaultSetting).toEqual({
      kind: 'integer',
      value: 1,
      shown: '1',
    });
    expect(parameterOf('LazyFrame.join', 'coalesce').defaultSetting).toBeNull();
    // `is_business_day(week_mask=(True, True, True, True, True, False, False))`.
    const days = [true, true, true, true, true, false, false];
    const mask = parameterOf('Expr.dt.is_business_day', 'week_mask');
    expect(mask.default).toEqual({ kind: 'booleans', values: days });
    expect(mask.defaultSetting).toEqual({
      kind: 'list',
      items: days.map((value) => ({ kind: 'boolean', value })),
    });
  });

  it('are refused where a setting is of a kind the contract lacks or holds another kind of value', () => {
    const how = parameterPath(catalogue, 'LazyFrame.join', 'how');
    const here = `$.entries[${String(how[1])}].parameters[${String(how[3])}]`;
    expect(
      refusal(replaced(catalogue, [...how, 'defaultSetting'], { kind: 'text-ish' })).message,
    ).toContain(`${here}.defaultSetting.kind`);
    expect(
      refusal(replaced(catalogue, [...how, 'defaultSetting'], { kind: 'boolean', value: 'yes' }))
        .message,
    ).toBe(`${here}.defaultSetting.value: must be a Boolean, not a string`);
    // A numeric or string value the engine reports comes with the words it is shown as.
    expect(
      refusal(replaced(catalogue, [...how, 'defaultSetting'], { kind: 'integer', value: 1 }))
        .message,
    ).toBe(`${here}.defaultSetting: is missing the key "shown"`);
    expect(refusal(without(catalogue, how, 'defaultSetting')).message).toBe(
      `${here}: is missing the key "defaultSetting"`,
    );
    expect(
      refusal(
        replaced(catalogue, [...how, 'defaultSetting'], {
          kind: 'list',
          items: [{ kind: 'nope' }],
        }),
      ).message,
    ).toContain(`${here}.defaultSetting.items[0].kind`);
    expect(
      refusal(replaced(catalogue, [...how, 'default'], { kind: 'booleans', values: [true, 'no'] }))
        .message,
    ).toBe(`${here}.default.values[1]: must be a Boolean, not a string`);
  });
});
