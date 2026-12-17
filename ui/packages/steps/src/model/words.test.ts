import { describe, expect, it } from 'vitest';

import type { ArgumentView, CallView } from '@dageist/host';

import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../../host/fixtures/catalogue.json';
import {
  HOLE_ROOT,
  bare,
  calls,
  expressionFrom,
  col,
  input,
  lit,
} from '../../test-support/expressions';
import { indexCatalogue } from './catalogue';
import type { ExpressionView, ComparisonLine } from './doc';
import type { Group, ListedWord, ActionTarget } from './words';
import {
  GROUPS_OF_WORD,
  actionsOf,
  expressionBodyOf,
  columnInsertion,
  lineDrawing,
  listsExpressionRow,
  listsOf,
  noAddition,
  rootWordOf,
  valueDrawing,
} from './words';

/**
 * `true` for a kind of part the model says nothing can be added after, so that `noAddition` takes
 * its actions.
 */
type TakesNoAddition<Kind extends ActionTarget> =
  ReturnType<typeof actionsOf<Kind>> extends Parameters<typeof noAddition>[0] ? true : false;

// What the editor does with each part, written from what the editor draws: no earlier version of
// these functions existed to fail first, because the components decided all of this inline.
const catalogue = indexCatalogue(decodeCatalogue(catalogueFixture));

/** Every word of the editor that opens a list, in each form it takes. */
const WORDS: readonly ListedWord[] = [
  { word: 'root' },
  { word: 'rootFunction', options: true },
  { word: 'rootFunction', options: false },
  { word: 'literalRoot' },
  { word: 'method', options: true },
  { word: 'method', options: false },
  { word: 'insertion', wraps: true },
  { word: 'insertion', wraps: false },
  { word: 'value', fromPath: true },
  { word: 'value', fromPath: false },
  { word: 'argument' },
  { word: 'step', options: true },
  { word: 'step', options: false },
  { word: 'newStep' },
];

describe('the groups each kind of word may list', () => {
  it('are those of the table the components’ lists are made from, less what a form of the word lacks', () => {
    for (const word of WORDS) {
      const table = GROUPS_OF_WORD[word.word];
      const lacks: readonly Group[] =
        (word.word === 'method' || word.word === 'step' || word.word === 'rootFunction') &&
        !word.options
          ? ['options']
          : word.word === 'value' && !word.fromPath
            ? ['functions']
            : word.word === 'insertion' && !word.wraps
              ? ['wraps']
              : [];
      expect(listsOf(word), JSON.stringify(word)).toEqual(
        table.filter((group: Group) => !lacks.includes(group)),
      );
    }
  });

  it('are the whole table for the form of each word that has every group', () => {
    for (const word of WORDS) {
      const full =
        !('options' in word && !word.options) &&
        !('fromPath' in word && !word.fromPath) &&
        !('wraps' in word && !word.wraps);
      if (full) expect(listsOf(word), JSON.stringify(word)).toEqual(GROUPS_OF_WORD[word.word]);
    }
  });
});

describe('the groups a word lists', () => {
  it('are the functions, inputs and columns for the word an expression begins with', () => {
    expect(listsOf({ word: 'root' })).toEqual(['functions', 'inputs', 'columns']);
  });

  it('are the options, where the function has some, then the functions, inputs and columns, for the word a function call begins with', () => {
    expect(listsOf({ word: 'rootFunction', options: true })).toEqual([
      'options',
      'functions',
      'inputs',
      'columns',
    ]);
    expect(listsOf({ word: 'rootFunction', options: false })).toEqual([
      'functions',
      'inputs',
      'columns',
    ]);
  });

  it('are the literals first, then the functions, inputs and columns, for the word a literal begins with', () => {
    // The literal is retyped where it stands, so its list offers what a literal is parsed as.
    expect(listsOf({ word: 'literalRoot' })).toEqual(['values', 'functions', 'inputs', 'columns']);
  });

  it('are the options, where the method has some, then the methods, for the name of a method', () => {
    expect(listsOf({ word: 'method', options: true })).toEqual(['options', 'methods']);
    expect(listsOf({ word: 'method', options: false })).toEqual(['methods']);
  });

  it('are the methods, then the functions that may hold the expression so far where it has a value, for the list that adds one after a part', () => {
    expect(listsOf({ word: 'insertion', wraps: true })).toEqual(['methods', 'wraps']);
    expect(listsOf({ word: 'insertion', wraps: false })).toEqual(['methods']);
  });

  it('are the expression row, literals, inputs and columns for a value, and functions where it is in the document', () => {
    expect(listsOf({ word: 'value', fromPath: false })).toEqual([
      'expression',
      'values',
      'inputs',
      'columns',
    ]);
    expect(listsOf({ word: 'value', fromPath: true })).toEqual([
      'expression',
      'values',
      'inputs',
      'columns',
      'functions',
    ]);
  });

  it('are the literals, inputs and columns for the argument of a method', () => {
    expect(listsOf({ word: 'argument' })).toEqual(['values', 'inputs', 'columns']);
  });

  it('are the options, where there are some, then the steps for the name of a step, and the steps for a new one', () => {
    expect(listsOf({ word: 'step', options: true })).toEqual(['options', 'steps']);
    expect(listsOf({ word: 'step', options: false })).toEqual(['steps']);
    expect(listsOf({ word: 'newStep' })).toEqual(['steps']);
  });

  it('hold the row that begins an expression only while nothing is typed', () => {
    expect(listsExpressionRow('')).toBe(true);
    expect(listsExpressionRow('a')).toBe(false);
  });
});

describe('the groups a kind of word may list', () => {
  it('hold every group the list of a word of that kind lists', () => {
    const words = [
      { word: 'root' },
      { word: 'rootFunction', options: true },
      { word: 'rootFunction', options: false },
      { word: 'method', options: true },
      { word: 'method', options: false },
      { word: 'insertion', wraps: true },
      { word: 'insertion', wraps: false },
      { word: 'value', fromPath: true },
      { word: 'value', fromPath: false },
      { word: 'argument' },
      { word: 'step', options: true },
      { word: 'step', options: false },
      { word: 'newStep' },
    ] as const;
    for (const word of words) {
      const may: readonly string[] = GROUPS_OF_WORD[word.word];
      for (const group of listsOf(word)) {
        expect(may, `${word.word} ${group}`).toContain(group);
      }
    }
  });
});

describe('the adding of a part that has none', () => {
  it('is none for a word and an entry of pairs, which nothing can be added after', () => {
    expect(noAddition(actionsOf('word'))).toBeNull();
    expect(noAddition(actionsOf('entry'))).toBeNull();
  });

  it('is accepted by the type of its actions for those kinds and refused for a part that has some', () => {
    // The assignments below do not compile where the model says otherwise.
    const word: TakesNoAddition<'word'> = true;
    const entry: TakesNoAddition<'entry'> = true;
    const method: TakesNoAddition<'method'> = false;
    const root: TakesNoAddition<'root'> = false;
    const rootWord: TakesNoAddition<'rootWord'> = false;
    const step: TakesNoAddition<'step'> = false;
    expect([word, entry, method, root, rootWord, step]).toEqual([
      true,
      true,
      false,
      false,
      false,
      false,
    ]);
  });
});

describe('how a slot draws the value it holds', () => {
  it('is as a word for no value, and for a connected input or a numeric or string literal that is not in the document', () => {
    expect(valueDrawing(null, true)).toEqual({ drawn: 'word', shape: { kind: 'unset' } });
    expect(valueDrawing(expressionFrom(HOLE_ROOT), true)).toEqual({
      drawn: 'word',
      shape: { kind: 'unset' },
    });
    expect(valueDrawing(expressionFrom(input('as_of')), false)).toEqual({
      drawn: 'word',
      shape: { kind: 'input', name: 'as_of' },
    });
    expect(
      valueDrawing(expressionFrom(calls(lit({ kind: 'integer', shown: '5' }))), false),
    ).toEqual({
      drawn: 'word',
      shape: { kind: 'literal', shown: '5', isString: false },
    });
  });

  it('is as a word that a method can follow for a connected input, and a numeric or string literal, in the document', () => {
    expect(valueDrawing(expressionFrom(input('as_of')), true)).toEqual({
      drawn: 'root',
      shape: { kind: 'input', name: 'as_of' },
    });
    expect(valueDrawing(expressionFrom(calls(lit({ kind: 'integer', shown: '5' }))), true)).toEqual(
      {
        drawn: 'root',
        shape: { kind: 'literal', shown: '5', isString: false },
      },
    );
    expect(valueDrawing(expressionFrom(calls(lit({ kind: 'string', value: 'a' }))), true)).toEqual({
      drawn: 'root',
      shape: { kind: 'literal', shown: 'a', isString: true },
    });
  });

  it('is as an expression for a column and for anything with methods, once it is in the document', () => {
    expect(valueDrawing(expressionFrom(calls(col('document_id'))), true)).toEqual({
      drawn: 'expression',
    });
    expect(
      valueDrawing(expressionFrom(calls(col('document_id')), [bare('Expr.abs')]), true),
    ).toEqual({
      drawn: 'expression',
    });
    expect(valueDrawing(expressionFrom(input('as_of'), [bare('Expr.abs')]), true)).toEqual({
      drawn: 'expression',
    });
  });

  it('is as a word for a column not in the document yet, and as no value for an expression not in it', () => {
    expect(valueDrawing(expressionFrom(calls(col('document_id'))), false)).toEqual({
      drawn: 'word',
      shape: { kind: 'column', name: 'document_id' },
    });
    expect(
      valueDrawing(expressionFrom(calls(col('document_id')), [bare('Expr.abs')]), false),
    ).toEqual({
      drawn: 'word',
      shape: { kind: 'unset' },
    });
  });
});

describe('how an expression is laid out', () => {
  const when = expressionFrom(calls(bare('polars.when')), [
    bare('When.then'),
    bare('Then.otherwise'),
  ]);

  it('is as lines for a `when` with its `then` and `otherwise`', () => {
    expect(expressionBodyOf(when)).toMatchObject({ body: 'when', layout: { before: 2 } });
  });

  it('is as one word for `element`', () => {
    expect(expressionBodyOf(expressionFrom(calls(bare('polars.element'))))).toEqual({
      body: 'element',
    });
  });

  it('is as a name with what it was given for a function with no word of its own, and for a `when` with no case', () => {
    expect(expressionBodyOf(expressionFrom(calls(bare('polars.int_range'))))).toEqual({
      body: 'function',
    });
    expect(expressionBodyOf(expressionFrom(calls(bare('polars.when'))))).toEqual({
      body: 'function',
    });
  });

  it('is as the word it begins with for a column, an input and no value yet', () => {
    expect(expressionBodyOf(expressionFrom(calls(col('document_id'))))).toEqual({ body: 'root' });
    expect(expressionBodyOf(expressionFrom(input('as_of')))).toEqual({ body: 'root' });
    expect(expressionBodyOf(expressionFrom(HOLE_ROOT))).toEqual({ body: 'root' });
  });

  it('is as the numeric or string literal it begins with, not as the function that holds it', () => {
    expect(expressionBodyOf(expressionFrom(calls(lit({ kind: 'integer', shown: '5' }))))).toEqual({
      body: 'literal',
      shown: '5',
      isString: false,
    });
    expect(
      expressionBodyOf(
        expressionFrom(calls(lit({ kind: 'string', value: 'a' })), [bare('Expr.abs')]),
      ),
    ).toEqual({ body: 'literal', shown: 'a', isString: true });
  });
});

describe('the word an expression begins with', () => {
  it('lists the literals where the expression begins with a numeric or string literal, so it can be retyped', () => {
    const literalBody = expressionBodyOf(
      expressionFrom(calls(lit({ kind: 'integer', shown: '5' })), [bare('Expr.abs')]),
    );

    expect(rootWordOf(literalBody)).toEqual({ word: 'literalRoot' });
    expect(listsOf(rootWordOf(literalBody))).toContain('values');
  });

  it('is the word that lists the options of a function for an expression that begins with one, where it has some', () => {
    const body = expressionBodyOf(expressionFrom(calls(bare('polars.datetime'))));

    expect(rootWordOf(body, true)).toEqual({ word: 'rootFunction', options: true });
    expect(rootWordOf(body, false)).toEqual({ word: 'rootFunction', options: false });
    expect(listsOf(rootWordOf(body, true))).toEqual(['options', 'functions', 'inputs', 'columns']);
    expect(listsOf(rootWordOf(body, false))).not.toContain('options');
    // The options a column or an input has are none, whatever is asked.
    expect(rootWordOf(expressionBodyOf(expressionFrom(calls(col('document_id')))), true)).toEqual({
      word: 'root',
    });
  });

  it('is the word that lists no literal for a column, an input and no value yet', () => {
    for (const body of [
      expressionBodyOf(expressionFrom(calls(col('document_id')))),
      expressionBodyOf(expressionFrom(input('as_of'))),
      expressionBodyOf(expressionFrom(HOLE_ROOT)),
    ]) {
      expect(rootWordOf(body)).toEqual({ word: 'root' });
      expect(listsOf(rootWordOf(body))).not.toContain('values');
    }
  });
});

describe('how a line of a condition is drawn', () => {
  it('is as a comparison for a column and one comparison of the entries that compare', () => {
    const line = expressionFrom(calls(col('document_id')), [bare('Expr.eq')]);
    expect(lineDrawing(line, catalogue.comparisons)).toMatchObject({
      drawn: 'condition',
      comparisonLine: { column: 'document_id' },
    });
  });

  it('is as a group for a call of any_horizontal or all_horizontal alone, with the lines it holds', () => {
    const lines: ArgumentView = {
      kind: 'list',
      items: [expressionFrom(calls(col('document_id')), [bare('Expr.eq')])],
    };
    const call = (entry: string): CallView => ({
      entry,
      arguments: [{ parameter: 'exprs', value: lines }],
    });
    expect(
      lineDrawing(expressionFrom(calls(call('polars.any_horizontal'))), catalogue.comparisons),
    ).toMatchObject({
      drawn: 'group',
      group: { word: 'any', lines },
    });
    expect(
      lineDrawing(expressionFrom(calls(call('polars.all_horizontal'))), catalogue.comparisons),
    ).toMatchObject({
      drawn: 'group',
      group: { word: 'all' },
    });
    // With a method after it, it is an expression.
    expect(
      lineDrawing(
        expressionFrom(calls(call('polars.any_horizontal')), [bare('Expr.not_')]),
        catalogue.comparisons,
      ),
    ).toEqual({ drawn: 'expression' });
  });

  it('is as an expression for anything else', () => {
    expect(lineDrawing(expressionFrom(calls(col('document_id'))), catalogue.comparisons)).toEqual({
      drawn: 'expression',
    });
    expect(
      lineDrawing(
        expressionFrom(calls(col('document_id')), [bare('Expr.abs')]),
        catalogue.comparisons,
      ),
    ).toEqual({ drawn: 'expression' });
  });
});

describe('adding a method after the column of a comparison line', () => {
  const comparisons = catalogue.comparisons;

  /** The comparison `line` is drawn as, which the line must be. */
  const comparisonLineOf = (line: ExpressionView): ComparisonLine => {
    const drawing = lineDrawing(line, comparisons);
    if (drawing.drawn !== 'condition') throw new Error('the line is not drawn as a comparison');
    return drawing.comparisonLine;
  };

  it('is offered after the column, before the comparison, worded as the first part of an expression words it', () => {
    expect(
      columnInsertion(
        comparisonLineOf(expressionFrom(calls(col('document_id')), [bare('Expr.eq')])),
      ),
    ).toEqual({
      label: 'Add a method after document_id',
      at: 0,
    });
  });

  it('is offered where the column is not set, saying so', () => {
    expect(columnInsertion(comparisonLineOf(expressionFrom(HOLE_ROOT, [bare('Expr.eq')])))).toEqual(
      {
        label: 'Add a method after the column',
        at: 0,
      },
    );
  });

  it('makes the line an expression once the method is in, and three words again once it is taken out', () => {
    const added = expressionFrom(calls(col('document_id')), [bare('Expr.abs'), bare('Expr.eq')]);
    expect(lineDrawing(added, comparisons)).toEqual({ drawn: 'expression' });
    const removed = expressionFrom(calls(col('document_id')), [bare('Expr.eq')]);
    expect(lineDrawing(removed, comparisons)).toMatchObject({
      drawn: 'condition',
      comparisonLine: { column: 'document_id' },
    });
  });
});

describe('what can be done to a part', () => {
  it('is adding after it and taking it away for what an expression begins with, a method, a step and a line', () => {
    for (const kind of ['root', 'method', 'step', 'conditionHead', 'conditionLine'] as const) {
      expect(actionsOf(kind), kind).toEqual({ add: true, remove: true });
    }
  });

  it('is taking it away only, where the word is one of several, for a value drawn as one word', () => {
    expect(actionsOf('word', true)).toEqual({ add: false, remove: true });
    expect(actionsOf('word', false)).toEqual({ add: false, remove: false });
  });

  it('is adding a method after it, and taking it away where the word is one of several, for a connected input or a literal in the document', () => {
    expect(actionsOf('rootWord', true)).toEqual({ add: true, remove: true });
    expect(actionsOf('rootWord', false)).toEqual({ add: true, remove: false });
  });

  it('is taking it away only for an entry of pairs', () => {
    expect(actionsOf('entry')).toEqual({ add: false, remove: true });
  });
});
