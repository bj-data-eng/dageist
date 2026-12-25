import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView, DocumentView, RootView } from '@dageist/host';
import { decodeDocumentState } from '@dageist/host';

import documentFixture from '../../../host/fixtures/node-document.json';
import type { ExpressionView, Path } from './doc';
import {
  argumentShapeOf,
  callAt,
  expressionOf,
  isWithin,
  itemSegment,
  keySegment,
  methodSegment,
  listedOf,
  parameterSegment,
  pathKey,
  shapeOf,
  rootCall,
  comparisonLineOf,
  valueSegment,
  whenOf,
} from './doc';

const held = decodeDocumentState(documentFixture);

/** The call of the step `id` of the document-timing steps. */
function callOf(id: string): CallView {
  const found = held.document.steps.find((step) => step.id === id);
  if (found === undefined) throw new Error(`no step ${id}`);
  return found.call;
}

/** The expression the first column of a `with_columns` step is made from. */
function columnOf(id: string): ExpressionView {
  const pairs = callOf(id).arguments.find((given) => given.parameter === 'named_exprs')?.value;
  const value = pairs?.kind === 'pairs' ? pairs.pairs[0]?.value : undefined;
  const expression = expressionOf(value);
  if (expression === null) throw new Error(`step ${id} makes no expression`);
  return expression;
}

/** An expression with the root `root`, followed by the methods `methods`. */
function expressionFrom(root: RootView, methods: CallView[] = []): ExpressionView {
  return { kind: 'expression', root, methods };
}

/** A call of `polars.col` that reads `names`. */
function col(...names: string[]): CallView {
  return {
    entry: 'polars.col',
    arguments: [{ parameter: 'name', value: { kind: 'columns', names } }],
  };
}

/** A call of `polars.lit` that holds `value`. */
function lit(value: ArgumentView): CallView {
  return { entry: 'polars.lit', arguments: [{ parameter: 'value', value }] };
}

describe('what an expression is, as the editor draws it', () => {
  it('is unset for a hole with no method after it', () => {
    expect(shapeOf(expressionFrom({ kind: 'hole' }))).toEqual({ kind: 'unset' });
  });

  it('is a column for the one column read alone', () => {
    expect(shapeOf(expressionFrom({ kind: 'call', call: col('document_id') }))).toEqual({
      kind: 'column',
      name: 'document_id',
    });
  });

  it('is `expression` when more than one column is read, or a column is followed by a method', () => {
    expect(shapeOf(expressionFrom({ kind: 'call', call: col('a', 'b') }))).toEqual({
      kind: 'expression',
    });
    expect(
      shapeOf(
        expressionFrom({ kind: 'call', call: col('a') }, [
          { entry: 'Expr.cum_count', arguments: [] },
        ]),
      ),
    ).toEqual({ kind: 'expression' });
  });

  it('is an input for a connected input alone', () => {
    expect(shapeOf(expressionFrom({ kind: 'input', name: 'holidays' }))).toEqual({
      kind: 'input',
      name: 'holidays',
    });
  });

  it('is a literal, with the words the engine shows it as, for a numeric or string literal alone', () => {
    expect(
      shapeOf(expressionFrom({ kind: 'call', call: lit({ kind: 'integer', shown: '1' }) })),
    ).toEqual({
      kind: 'literal',
      shown: '1',
      isString: false,
    });
    expect(
      shapeOf(expressionFrom({ kind: 'call', call: lit({ kind: 'float', shown: '1.5' }) })),
    ).toEqual({
      kind: 'literal',
      shown: '1.5',
      isString: false,
    });
    expect(
      shapeOf(expressionFrom({ kind: 'call', call: lit({ kind: 'string', value: 'Company A' }) })),
    ).toEqual({ kind: 'literal', shown: 'Company A', isString: true });
  });

  it('is a literal, with the word of the Boolean or the values of the list, for a Boolean or a list alone', () => {
    expect(
      shapeOf(expressionFrom({ kind: 'call', call: lit({ kind: 'boolean', value: true }) })),
    ).toEqual({
      kind: 'literal',
      shown: 'True',
      isString: false,
    });
    expect(
      shapeOf(
        expressionFrom({
          kind: 'call',
          call: lit({
            kind: 'list',
            items: [
              { kind: 'integer', shown: '1' },
              { kind: 'integer', shown: '2' },
            ],
          }),
        }),
      ),
    ).toEqual({ kind: 'literal', shown: '[1, 2]', isString: false });
  });

  it('is `chain` for a Boolean that is unset, a list that holds more than literals, or a literal with another argument', () => {
    expect(
      shapeOf(expressionFrom({ kind: 'call', call: lit({ kind: 'boolean', value: null }) })),
    ).toEqual({
      kind: 'expression',
    });
    expect(
      shapeOf(
        expressionFrom({
          kind: 'call',
          call: lit({ kind: 'list', items: [{ kind: 'columns', names: ['a'] }] }),
        }),
      ),
    ).toEqual({ kind: 'expression' });
    expect(
      shapeOf(
        expressionFrom({
          kind: 'call',
          call: {
            entry: 'polars.lit',
            arguments: [
              { parameter: 'value', value: { kind: 'integer', shown: '1' } },
              {
                parameter: 'dtype',
                value: { kind: 'dtype', dtype: { kind: 'simple', name: 'Int8' } },
              },
            ],
          },
        }),
      ),
    ).toEqual({ kind: 'expression' });
  });

  it('is read off the document-timing steps the same way', () => {
    expect(shapeOf(columnOf('received_at'))).toEqual({ kind: 'column', name: 'timestamp' });
    expect(shapeOf(columnOf('step_index'))).toEqual({ kind: 'expression' });
  });
});

describe('the column a call reads', () => {
  it('is `null` for a call that is not polars.col', () => {
    expect(rootCall({ kind: 'input', name: 'x' })).toBeNull();
    expect(rootCall({ kind: 'hole' })).toBeNull();
  });
});

/** A call of `entry` with no arguments. */
function method(entry: string): CallView {
  return { entry, arguments: [] };
}

describe('a condition drawn as when, then and otherwise', () => {
  it('is the layout of a when with its then and otherwise', () => {
    const layout = whenOf(columnOf('a_days'));

    expect(layout?.before).toBe(2);
    expect(layout?.cases).toMatchObject([
      {
        whenIndex: null,
        whenCall: {
          entry: 'polars.when',
          arguments: [{ parameter: 'predicates', value: { kind: 'list' } }],
        },
        value: 0,
      },
    ]);
    expect(layout?.otherwise).toBe(1);
  });

  it('is `null` for an expression whose root is not when, or lacks the otherwise', () => {
    expect(whenOf(columnOf('step_index'))).toBeNull();
    const when = columnOf('a_days');
    expect(whenOf({ ...when, methods: when.methods.slice(0, 1) })).toBeNull();
    expect(whenOf({ ...when, methods: [] })).toBeNull();
  });

  it('holds each further case after the first, each a test and a value, and the otherwise last', () => {
    const when = columnOf('a_days');
    const methods = when.methods.slice(2);
    const layout = whenOf({
      ...when,
      methods: [
        method('When.then'),
        method('Then.when'),
        method('ChainedWhen.then'),
        method('ChainedThen.when'),
        method('ChainedWhen.then'),
        method('ChainedThen.otherwise'),
        ...methods,
      ],
    });

    expect(layout?.cases).toMatchObject([
      { whenIndex: null, value: 0 },
      { whenIndex: 1, value: 2 },
      { whenIndex: 3, value: 4 },
    ]);
    expect(layout?.otherwise).toBe(5);
    expect(layout?.before).toBe(6);
  });

  it('is `null` for a further case that has no value or that no otherwise ends', () => {
    const when = columnOf('a_days');
    const base = [method('When.then'), method('Then.when')];
    expect(whenOf({ ...when, methods: [...base, method('Then.otherwise')] })).toBeNull();
    expect(
      whenOf({ ...when, methods: [...base, method('ChainedWhen.then'), method('Expr.abs')] }),
    ).toBeNull();
  });
});

describe('a test of a condition', () => {
  const comparisons = new Set(['Expr.eq', 'Expr.le']);
  const other: ArgumentView = { kind: 'integer', shown: '3' };

  it('is a column and one comparison, with what it is compared with', () => {
    const comparison: CallView = {
      entry: 'Expr.eq',
      arguments: [{ parameter: 'other', value: other }],
    };

    expect(
      comparisonLineOf(
        expressionFrom({ kind: 'call', call: col('owner') }, [comparison]),
        comparisons,
      ),
    ).toEqual({
      column: 'owner',
      comparison,
      other,
    });
  });

  it('is still a test where the column is yet to be picked', () => {
    const comparison: CallView = { entry: 'Expr.le', arguments: [] };

    expect(comparisonLineOf(expressionFrom({ kind: 'hole' }, [comparison]), comparisons)).toEqual({
      column: null,
      comparison,
      other: undefined,
    });
  });

  it('is not a test when more than one method follows the root or the method is not a comparison', () => {
    const eq: CallView = { entry: 'Expr.eq', arguments: [] };
    const root: RootView = { kind: 'call', call: col('owner') };

    expect(comparisonLineOf(expressionFrom(root, [eq, eq]), comparisons)).toBeNull();
    expect(comparisonLineOf(expressionFrom(root, []), comparisons)).toBeNull();
    expect(
      comparisonLineOf(
        expressionFrom(root, [{ entry: 'Expr.cum_sum', arguments: [] }]),
        comparisons,
      ),
    ).toBeNull();
  });

  it('is not a test when the comparison holds an argument other than `other`, or the root is not a column', () => {
    const odd: CallView = {
      entry: 'Expr.eq',
      arguments: [{ parameter: 'mystery', value: { kind: 'integer', shown: '1' } }],
    };
    const eq: CallView = { entry: 'Expr.eq', arguments: [] };

    expect(
      comparisonLineOf(expressionFrom({ kind: 'call', call: col('a') }, [odd]), comparisons),
    ).toBeNull();
    expect(
      comparisonLineOf(expressionFrom({ kind: 'input', name: 'x' }, [eq]), comparisons),
    ).toBeNull();
    expect(
      comparisonLineOf(expressionFrom({ kind: 'call', call: col('a', 'b') }, [eq]), comparisons),
    ).toBeNull();
    expect(
      comparisonLineOf(
        expressionFrom({ kind: 'call', call: lit({ kind: 'integer', shown: '1' }) }, [eq]),
        comparisons,
      ),
    ).toBeNull();
  });
});

describe('a way within another', () => {
  const by: Path = [parameterSegment('by'), itemSegment(1)];

  it('is within itself and within any way it goes further down from', () => {
    expect(isWithin(by, by)).toBe(true);
    expect(isWithin(by, [parameterSegment('by')])).toBe(true);
    expect(isWithin(by, [])).toBe(true);
  });

  it('is not within a way that goes further, or a different one', () => {
    expect(isWithin([parameterSegment('by')], by)).toBe(false);
    expect(isWithin(by, [parameterSegment('by'), itemSegment(0)])).toBe(false);
    expect(isWithin(by, [parameterSegment('other')])).toBe(false);
  });

  it('tells a key from a value of the same index, and an item from a method', () => {
    expect(pathKey([keySegment(0)])).not.toBe(pathKey([valueSegment(0)]));
    expect(pathKey([itemSegment(0)])).not.toBe(pathKey([methodSegment(0)]));
    expect(isWithin([keySegment(0)], [valueSegment(0)])).toBe(false);
  });
});

describe('the call a way reaches in a step', () => {
  const document: DocumentView = held.document;
  const stepIndex = document.steps.find((step) => step.id === 'step_index')?.call;
  const column: Path = [parameterSegment('named_exprs'), valueSegment(0)];

  it('is the step’s own call for the empty way', () => {
    if (stepIndex === undefined) throw new Error('no step');
    expect(callAt(stepIndex, [])).toBe(stepIndex);
  });

  it('is a method of an expression, or the root call of an expression', () => {
    if (stepIndex === undefined) throw new Error('no step');

    expect(callAt(stepIndex, [...column, methodSegment(0)])?.entry).toBe('Expr.cum_count');
    expect(callAt(stepIndex, [...column, methodSegment(1)])?.entry).toBe('Expr.over');
    expect(callAt(stepIndex, [...column, { kind: 'root' }])?.entry).toBe('polars.col');
  });

  it('is a call inside an argument of a method', () => {
    if (stepIndex === undefined) throw new Error('no step');
    const inside: Path = [
      ...column,
      methodSegment(1),
      parameterSegment('partition_by'),
      itemSegment(0),
      { kind: 'root' },
    ];

    expect(callAt(stepIndex, inside)?.entry).toBe('polars.col');
  });

  it('is `null` where the document has nothing, or what is there is not a call', () => {
    if (stepIndex === undefined) throw new Error('no step');

    expect(callAt(stepIndex, [parameterSegment('nope')])).toBeNull();
    expect(callAt(stepIndex, [...column, methodSegment(9)])).toBeNull();
    // The argument itself is not a call.
    expect(callAt(stepIndex, column)).toBeNull();
    expect(callAt(stepIndex, [parameterSegment('named_exprs'), itemSegment(0)])).toBeNull();
  });
});

describe('a list a parameter that takes an expression holds itself', () => {
  it('is the one word of its values, as the indices of a gather are held', () => {
    expect(
      listedOf({
        kind: 'list',
        items: [
          { kind: 'integer', shown: '0' },
          { kind: 'integer', shown: '2' },
        ],
      }),
    ).toEqual({ kind: 'literal', shown: '[0, 2]', isString: false });
  });

  it('is `null` for an expression, a missing argument or a list of more than values', () => {
    expect(listedOf(undefined)).toBeNull();
    expect(listedOf({ kind: 'integer', shown: '1' })).toBeNull();
    expect(listedOf({ kind: 'list', items: [{ kind: 'columns', names: ['a'] }] })).toBeNull();
  });
});

describe('what the argument of a method is, which is drawn as one word', () => {
  it('is the list that the argument holds itself, as the edges of a histogram are held', () => {
    expect(
      argumentShapeOf({
        kind: 'list',
        items: [
          { kind: 'integer', shown: '0' },
          { kind: 'float', shown: '2.5' },
        ],
      }),
    ).toEqual({ kind: 'literal', shown: '[0, 2.5]', isString: false });
  });

  it('is what its expression is', () => {
    const column: CallView = {
      entry: 'polars.col',
      arguments: [{ parameter: 'name', value: { kind: 'columns', names: ['quantity'] } }],
    };
    expect(
      argumentShapeOf({ kind: 'expression', root: { kind: 'call', call: column }, methods: [] }),
    ).toEqual({ kind: 'column', name: 'quantity' });
    expect(argumentShapeOf({ kind: 'expression', root: { kind: 'hole' }, methods: [] })).toEqual({
      kind: 'unset',
    });
  });

  it('is `null` where the argument is not given', () => {
    expect(argumentShapeOf(undefined)).toBeNull();
  });
});
