/**
 * @file The one table of the parts the step editor draws and of what a person can do to each. A
 * part has a form, which says what can be done to what it holds, a place, which says what can be
 * done to it where it stands, or both. Its row says of every action of its form and its place
 * whether the editor offers it, does not offer it yet, or has nothing to offer, and TypeScript
 * refuses a row that leaves one out. An action the editor does not offer yet says why, and is a gap
 * that `limits.ts` declares from here.
 *
 * The components draw a part that has side actions in a `PartUnit`, which asks for exactly those
 * that the row of the part it is given offers.
 */

import type { ExpressionBody, ListedWord } from './words';

/** The actions on what each form of part holds. */
const ACTIONS_OF_FORM = {
  /** One value, picked from a list. */
  word: ['choose'],
  /** A root with the methods that follow it. */
  expression: ['choose', 'set', 'extend', 'wrap', 'unwrap'],
  /** A step or a method, with its parameters. */
  call: ['choose', 'set'],
  /** The predicates that `all of` or `any of` heads. */
  group: ['choose', 'extend', 'unwrap'],
} as const;

/** The actions on a part where it stands. */
const ACTIONS_OF_PLACE = {
  /** Alone, where one thing goes. */
  slot: ['fill', 'remove'],
  /** One of several, in an order. */
  item: ['append', 'add', 'remove', 'move'],
} as const;

type Form = keyof typeof ACTIONS_OF_FORM;
type Place = keyof typeof ACTIONS_OF_PLACE;

/**
 * What a person can do to a part:
 *
 * - `choose` puts another thing where it stands.
 * - `set` gives it an option, or takes one away.
 * - `extend` adds the first thing to what it heads: a method after a root, a predicate in a group.
 * - `wrap` puts it inside a function.
 * - `unwrap` takes away what is around its contents, and leaves the contents.
 * - `fill` puts something in its slot while that is empty.
 * - `append` puts another thing after all of those it is one of.
 * - `add` puts another thing after it, among the things it is one of.
 * - `remove` takes it away, or leaves its slot empty.
 * - `move` puts it at another index among the things it is one of.
 */
export type Action =
  | (typeof ACTIONS_OF_FORM)[Form][number]
  | (typeof ACTIONS_OF_PLACE)[Place][number];

/** What the editor has for one action on one part. */
export type Cell =
  /** The editor offers it in the list of the word that names the part, or at the foot of it. */
  | { readonly state: 'offered' }
  /** The editor offers it there too, but not at the time that `unless` says. */
  | { readonly state: 'sometimes'; readonly unless: string }
  /** The editor offers it by other means than the list of the part's own word. */
  | { readonly state: 'elsewhere'; readonly by: string }
  /** The editor does not offer it yet, or offers it to a pointer alone. */
  | { readonly state: 'missing'; readonly reason: string }
  /** There is nothing to offer. */
  | { readonly state: 'none'; readonly why: string };

const OFFERED = { state: 'offered' } as const satisfies Cell;

/** The actions of a form or a place, or none where there is no form or no place. */
type ActionOf<Of> = Of extends Form
  ? (typeof ACTIONS_OF_FORM)[Of][number]
  : Of extends Place
    ? (typeof ACTIONS_OF_PLACE)[Of][number]
    : never;

/**
 * The row of a part of the form `OfForm` in the place `InPlace`: a cell for each action of the form
 * and each action of the place.
 */
interface RowOf<OfForm extends Form | null, InPlace extends Place | null> {
  readonly form: OfForm;
  readonly place: InPlace;
  /**
   * The word whose list makes `choose` and `set`, as `words.ts` names it, or `null` where the part
   * has no such word: the component then makes the list itself, or there is none.
   */
  readonly word: ListedWord['word'] | null;
  readonly actions: Readonly<Record<ActionOf<OfForm> | ActionOf<InPlace>, Cell>>;
}

/** A row of any form in any place, told apart by both. */
type Row =
  | {
      [OfForm in Form]: RowOf<OfForm, null> | { [InPlace in Place]: RowOf<OfForm, InPlace> }[Place];
    }[Form]
  | { [InPlace in Place]: RowOf<null, InPlace> }[Place];

/** Why a part takes no option. */
const NO_OPTION = { state: 'none', why: 'it has no parameter to set' } as const satisfies Cell;

/** Why the options of a column, a literal and a `when` are not set. An input has none to set. */
const OPTIONS_NOT_DRAWN = {
  state: 'missing',
  reason:
    'the list of a column, a literal or a `when` sets none of its other parameters, such as the dtype of a literal',
} as const satisfies Cell;

/** When an expression cannot be put inside a function. */
const WRAPS_A_VALUE = {
  state: 'sometimes',
  unless: 'the engine reports no value there, as where no column is picked yet',
} as const satisfies Cell;

/** When a method cannot be added or put in place of another. */
const POSITION_REPORTED = {
  state: 'sometimes',
  unless:
    'the engine reports no position there, as where no column is picked yet and after a refused method',
} as const satisfies Cell;

/** What fills a slot that a word waits in. */
const WORD_WAITS = {
  state: 'elsewhere',
  by: 'the word that waits in it and opens the same list',
} as const satisfies Cell;

/** What puts a thing after the others of a list. */
const FAINT_PLUS = {
  state: 'elsewhere',
  by: 'the faint `+` after the last one',
} as const satisfies Cell;

/** What puts a line after the others of a condition. */
const LAST_LINE = {
  state: 'elsewhere',
  by: 'the last line, whose list adds one after it',
} as const satisfies Cell;

/** What puts a case after the others of a `when`. */
const FAINT_WHEN = {
  state: 'elsewhere',
  by: 'the faint `+ when` before `otherwise`',
} as const satisfies Cell;

/** Why only the first item of a list that is the first argument of a method is edited. */
const FIRST_ITEM_ONLY = {
  state: 'missing',
  reason:
    'where the first argument of a method is a list, only its first item is drawn: the others do not show and none can be added',
} as const satisfies Cell;

/** Why nothing can be taken from around a part. */
const NOTHING_AROUND = { state: 'none', why: 'nothing is around it' } as const satisfies Cell;

/** Why a function cannot be taken away from around its first value. */
const KEEPS_FUNCTION = {
  state: 'missing',
  reason:
    'a function around a value is taken away with the value: the engine has no edit that leaves the value',
} as const satisfies Cell;

/** Why a thing cannot be put between two others. */
const ADDS_AT_THE_END = {
  state: 'missing',
  reason: 'a faint word adds one at the end; no list adds one after another',
} as const satisfies Cell;

/** Why a thing that is dragged by the pointer has no other way to be moved. */
const MOVES_BY_POINTER = {
  state: 'missing',
  reason: 'it is dragged by the pointer; its list has no move, so the keyboard cannot move it',
} as const satisfies Cell;

/** Why a line of a condition is not moved. */
const LINE_STAYS = {
  state: 'missing',
  reason: 'the lines of a condition cannot be put in another order, though the engine can move one',
} as const satisfies Cell;

/** Why a case of a `when` is not moved. */
const CASE_STAYS = {
  state: 'missing',
  reason: 'the engine has no edit that moves a case of a `when`',
} as const satisfies Cell;

/** Why a new case goes last. */
const CASE_GOES_LAST = {
  state: 'missing',
  reason: 'a new case goes before `otherwise`; no list adds one after another case',
} as const satisfies Cell;

/** Why no method follows the comparison of a line. */
const NOTHING_AFTER_COMPARISON = {
  state: 'missing',
  reason:
    'the sign of a comparison adds no method after it: a method goes between the column and the comparison',
} as const satisfies Cell;

/** Why no method follows a group of predicates, and no function goes around it. */
const NOTHING_AFTER_GROUP = {
  state: 'missing',
  reason:
    'no list adds a method after a group of predicates, such as `not_`, or a function around it',
} as const satisfies Cell;

/** Why no predicate goes beside a group that is a whole condition. */
const NOTHING_BESIDE_GROUP = {
  state: 'missing',
  reason:
    'the word over a condition that is one group adds a predicate in the group, and none beside it',
} as const satisfies Cell;

/** Why an expression that is the argument of a method is not edited where it stands. */
const ARGUMENT_IS_ONE_WORD = {
  state: 'missing',
  reason:
    'the first argument of a method is drawn as one word: an expression in it shows as `…` and is only replaced',
} as const satisfies Cell;

/** Why a named expression is not changed as an item. */
const NAMED_STAYS = {
  state: 'missing',
  reason:
    'once a step has a named expression, no list adds, removes or moves one; the engine has the edits',
} as const satisfies Cell;

/** The parts the editor draws. */
export const PARTS = {
  // The root word of an expression, by how the expression is laid out.

  /** A column, a connected input or no value yet, at the root of an expression. */
  root: {
    form: 'expression',
    place: null,
    word: 'root',
    actions: {
      choose: OFFERED,
      set: OPTIONS_NOT_DRAWN,
      extend: POSITION_REPORTED,
      wrap: WRAPS_A_VALUE,
      unwrap: NOTHING_AROUND,
    },
  },
  /** A numeric or string literal at the root of an expression with methods. */
  literal: {
    form: 'expression',
    place: null,
    word: 'literalRoot',
    actions: {
      choose: OFFERED,
      set: OPTIONS_NOT_DRAWN,
      extend: POSITION_REPORTED,
      wrap: WRAPS_A_VALUE,
      unwrap: NOTHING_AROUND,
    },
  },
  /** A function at the root of an expression. */
  function: {
    form: 'expression',
    place: null,
    word: 'rootFunction',
    actions: {
      choose: OFFERED,
      set: OFFERED,
      extend: POSITION_REPORTED,
      wrap: WRAPS_A_VALUE,
      unwrap: KEEPS_FUNCTION,
    },
  },
  /** The first `when` of a condition with its values, which is the root of its expression. */
  when: {
    form: 'expression',
    place: null,
    word: null,
    actions: {
      choose: {
        state: 'missing',
        reason: 'the list of `when` offers only `when`; another root is chosen once it is removed',
      },
      set: OPTIONS_NOT_DRAWN,
      extend: POSITION_REPORTED,
      wrap: WRAPS_A_VALUE,
      unwrap: KEEPS_FUNCTION,
    },
  },
  /** `element`, which stands for the values of one cell of a pivot. */
  element: {
    form: 'expression',
    place: null,
    word: null,
    actions: {
      choose: {
        state: 'missing',
        reason:
          'the list of `element` offers only `element`; another root is chosen once it is removed',
      },
      set: NO_OPTION,
      extend: POSITION_REPORTED,
      wrap: WRAPS_A_VALUE,
      unwrap: NOTHING_AROUND,
    },
  },

  // An expression that is drawn as words of its own.

  /** A connected input or a numeric or string literal, alone in the document. */
  single: {
    form: 'expression',
    place: null,
    word: 'value',
    actions: {
      choose: OFFERED,
      set: OPTIONS_NOT_DRAWN,
      extend: POSITION_REPORTED,
      wrap: WRAPS_A_VALUE,
      unwrap: NOTHING_AROUND,
    },
  },
  /** A line that compares as the expression it is: its column, its comparison and its value. */
  comparison: {
    form: 'expression',
    place: null,
    word: null,
    actions: {
      choose: { state: 'elsewhere', by: 'its column, its sign and its value, each its own part' },
      set: NO_OPTION,
      extend: {
        state: 'elsewhere',
        by: 'its column, whose list adds a method before the sign where the engine reports the position',
      },
      wrap: {
        state: 'missing',
        reason:
          'no list puts a function around a whole comparison: the list of its column puts one around the column',
      },
      unwrap: NOTHING_AROUND,
    },
  },
  /** The column of a line that compares. */
  comparedColumn: {
    form: 'expression',
    place: null,
    word: null,
    actions: {
      choose: OFFERED,
      set: OPTIONS_NOT_DRAWN,
      extend: POSITION_REPORTED,
      wrap: WRAPS_A_VALUE,
      unwrap: NOTHING_AROUND,
    },
  },
  /** The sign of a line that compares, which is the last method of the line. */
  comparisonSign: {
    form: 'call',
    place: 'item',
    word: null,
    actions: {
      choose: OFFERED,
      set: NO_OPTION,
      append: NOTHING_AFTER_COMPARISON,
      add: NOTHING_AFTER_COMPARISON,
      remove: { state: 'none', why: 'a line that compares needs its comparison' },
      move: { state: 'none', why: 'it is the only method of its line' },
    },
  },
  /** A group of predicates as the expression it is, which a method could follow. */
  groupExpression: {
    form: 'expression',
    place: null,
    word: null,
    actions: {
      choose: { state: 'elsewhere', by: 'the word over the group, which is another part' },
      set: NO_OPTION,
      extend: NOTHING_AFTER_GROUP,
      wrap: NOTHING_AFTER_GROUP,
      unwrap: { state: 'elsewhere', by: 'the word over the group, whose list takes it apart' },
    },
  },
  /** The first argument of a method that takes an expression, or the first item of its list. */
  argument: {
    form: 'expression',
    place: 'slot',
    word: 'argument',
    actions: {
      choose: OFFERED,
      set: ARGUMENT_IS_ONE_WORD,
      extend: ARGUMENT_IS_ONE_WORD,
      wrap: ARGUMENT_IS_ONE_WORD,
      unwrap: ARGUMENT_IS_ONE_WORD,
      fill: WORD_WAITS,
      remove: {
        state: 'missing',
        reason: 'the list of the first argument of a method replaces it and cannot leave it empty',
      },
    },
  },

  /** An item of a list that is the first argument of a method, such as the keys of `over`. */
  argumentItem: {
    form: null,
    place: 'item',
    word: null,
    actions: {
      append: FIRST_ITEM_ONLY,
      add: FIRST_ITEM_ONLY,
      remove: FIRST_ITEM_ONLY,
      move: FIRST_ITEM_ONLY,
    },
  },

  // One value.

  /**
   * A value that is drawn as one word which no method can follow: one that is not picked yet or
   * that the document does not hold yet, and a list literal that its parameter holds itself.
   */
  unset: { form: 'word', place: null, word: 'value', actions: { choose: OFFERED } },
  /** A value of a kind with a list of its own, such as a dtype, a choice, a column or a Boolean. */
  kindValue: {
    form: 'word',
    place: 'slot',
    word: null,
    actions: {
      choose: {
        state: 'sometimes',
        unless: 'it is a field of a Struct whose fields the engine does not report',
      },
      fill: WORD_WAITS,
      remove: {
        state: 'none',
        why: 'what can be left out is the parameter it is the value of, which has a row of its own',
      },
    },
  },
  /** The value a parameter holds for one item of another, such as `descending` for a sort key. */
  valueForItem: { form: 'word', place: null, word: null, actions: { choose: OFFERED } },
  /** Such a value where the parameter is an option of a method, as `descending` of `sort_by` is. */
  valueForMethodItem: {
    form: 'word',
    place: null,
    word: null,
    actions: {
      choose: {
        state: 'missing',
        reason:
          'the list of such an option of a method sets one value for every item, and none for one',
      },
    },
  },
  /** The name of a named expression. */
  expressionName: {
    form: 'word',
    place: null,
    word: null,
    actions: { choose: { state: 'elsewhere', by: 'the box that it is typed in' } },
  },
  /** The word that says whether one dtype is for every column or each column has its own. */
  dtypesForm: { form: 'word', place: null, word: null, actions: { choose: OFFERED } },

  // A call.

  /** A step. */
  step: {
    form: 'call',
    place: 'item',
    word: 'step',
    actions: {
      choose: OFFERED,
      set: OFFERED,
      append: { state: 'elsewhere', by: 'the faint `step` after the last one' },
      add: OFFERED,
      remove: OFFERED,
      move: { state: 'elsewhere', by: 'its number, which the pointer and the keyboard drag' },
    },
  },
  /** A method of an expression. */
  method: {
    form: 'call',
    place: 'item',
    word: 'method',
    actions: {
      choose: POSITION_REPORTED,
      set: OFFERED,
      append: {
        state: 'elsewhere',
        by: 'the last method, or the root, whose list adds one after it',
      },
      add: POSITION_REPORTED,
      remove: OFFERED,
      move: OFFERED,
    },
  },
  /** The `having` of a step that groups. */
  having: {
    form: 'call',
    place: 'slot',
    word: null,
    actions: {
      choose: { state: 'none', why: 'no other method keeps groups' },
      set: NO_OPTION,
      fill: { state: 'elsewhere', by: 'the faint `+ having` after the keys' },
      remove: OFFERED,
    },
  },
  /** The method that finishes a step that groups, such as `agg`. */
  finishing: {
    form: 'call',
    place: 'slot',
    word: 'step',
    actions: {
      choose: OFFERED,
      set: OFFERED,
      fill: { state: 'none', why: 'a step that groups always has one' },
      remove: { state: 'none', why: 'a step that groups is finished by one method' },
    },
  },

  // A condition.

  /** The word over all the predicates of a condition. */
  condition: {
    form: 'group',
    place: 'slot',
    word: null,
    actions: {
      choose: OFFERED,
      extend: OFFERED,
      unwrap: {
        state: 'elsewhere',
        by: 'the list of its word, where `all of` takes an `any of` group apart',
      },
      fill: {
        state: 'elsewhere',
        by: 'the word `condition`, which waits where it has no predicate',
      },
      remove: OFFERED,
    },
  },
  /** The word over a group of predicates that is one line of a condition. */
  group: {
    form: 'group',
    place: 'item',
    word: null,
    actions: {
      choose: OFFERED,
      extend: OFFERED,
      unwrap: OFFERED,
      append: LAST_LINE,
      add: OFFERED,
      remove: OFFERED,
      move: LINE_STAYS,
    },
  },

  /** A group of predicates that is the only line of its condition, which its word heads. */
  soleGroup: {
    form: null,
    place: 'item',
    word: null,
    actions: {
      append: NOTHING_BESIDE_GROUP,
      add: NOTHING_BESIDE_GROUP,
      remove: { state: 'elsewhere', by: 'its word, whose list removes the condition' },
      move: { state: 'none', why: 'it is the only line of its condition' },
    },
  },

  // Where a part stands.

  /** An expression alone in its slot. */
  expressionSlot: {
    form: null,
    place: 'slot',
    word: null,
    actions: { fill: WORD_WAITS, remove: OFFERED },
  },
  /** A value drawn as one word, alone in its slot. */
  valueSlot: {
    form: null,
    place: 'slot',
    word: null,
    actions: {
      fill: WORD_WAITS,
      remove: {
        state: 'elsewhere',
        by: 'the `…` in its list, which leaves an expression with no value, but not where the engine takes no column, as in the aggregate of a pivot',
      },
    },
  },
  /** An expression of a list, such as a key of a sort. */
  item: {
    form: null,
    place: 'item',
    word: null,
    actions: { append: FAINT_PLUS, add: ADDS_AT_THE_END, remove: OFFERED, move: MOVES_BY_POINTER },
  },
  /** A value after the first of a function that takes any number, such as `concat_list`. */
  functionItem: {
    form: null,
    place: 'item',
    word: null,
    actions: {
      append: FAINT_PLUS,
      add: ADDS_AT_THE_END,
      remove: OFFERED,
      move: {
        state: 'missing',
        reason: 'the values of a function cannot be put in another order',
      },
    },
  },
  /** A value of a list that takes no expressions, such as a field name of `list.to_struct`. */
  kindItem: {
    form: null,
    place: 'item',
    word: null,
    actions: {
      append: FAINT_PLUS,
      add: ADDS_AT_THE_END,
      remove: OFFERED,
      move: MOVES_BY_POINTER,
    },
  },
  /** A column of a list of columns that folds to the room on the line. */
  column: {
    form: null,
    place: 'item',
    word: null,
    actions: {
      append: { state: 'elsewhere', by: 'its row, which is ticked in the list of the columns' },
      add: {
        state: 'missing',
        reason: 'a column that is ticked goes after the others; no list adds one after another',
      },
      remove: { state: 'elsewhere', by: 'its row, whose tick is taken away' },
      move: MOVES_BY_POINTER,
    },
  },
  /** An entry of pairs. */
  entry: {
    form: null,
    place: 'item',
    word: null,
    actions: {
      append: FAINT_PLUS,
      add: ADDS_AT_THE_END,
      remove: {
        state: 'sometimes',
        unless: 'the engine has still to answer the edit that adds it',
      },
      move: MOVES_BY_POINTER,
    },
  },
  /** A named expression of a step, such as a new column or a named aggregate. */
  namedExpression: {
    form: null,
    place: 'item',
    word: null,
    actions: { append: NAMED_STAYS, add: NAMED_STAYS, remove: NAMED_STAYS, move: NAMED_STAYS },
  },
  /**
   * A parameter that may be left out and that a head written for its step always draws: `index`,
   * `values` and `aggregate_function` of a pivot, and the keys of a join.
   */
  headOption: {
    form: null,
    place: 'slot',
    word: null,
    actions: {
      fill: { state: 'elsewhere', by: 'the word or the faint `+` that waits in it' },
      remove: {
        state: 'missing',
        reason:
          'no list leaves out `index`, `values` or `aggregate_function` of a pivot, or the keys of a join, as a cross join needs; the engine can',
      },
    },
  },
  /** The expressions of an `Add column` step that have no name of their own. */
  unnamedColumns: {
    form: null,
    place: 'slot',
    word: null,
    actions: {
      fill: {
        state: 'missing',
        reason:
          'an `Add column` step draws expressions without a name only where the document holds some: no list adds the first',
      },
      remove: { state: 'elsewhere', by: 'each expression, whose root word takes it away' },
    },
  },
  /** An option that is set. */
  option: {
    form: null,
    place: 'slot',
    word: null,
    actions: {
      fill: { state: 'elsewhere', by: 'its row in the list of the call that it is an option of' },
      remove: { state: 'elsewhere', by: 'its row in the list of the call that it is an option of' },
    },
  },
  /** A line of a condition that compares a column with a value. */
  comparisonLine: {
    form: null,
    place: 'item',
    word: null,
    actions: { append: LAST_LINE, add: OFFERED, remove: OFFERED, move: LINE_STAYS },
  },
  /** A line of a condition that is an expression of its own. */
  expressionLine: {
    form: null,
    place: 'item',
    word: null,
    actions: { append: LAST_LINE, add: OFFERED, remove: OFFERED, move: LINE_STAYS },
  },
  /** The first case of a `when`. */
  firstCase: {
    form: null,
    place: 'item',
    word: null,
    actions: {
      append: FAINT_WHEN,
      add: CASE_GOES_LAST,
      remove: {
        state: 'missing',
        reason:
          'the first `when` is the root of the expression, and removing it removes every case',
      },
      move: CASE_STAYS,
    },
  },
  /** A further case of a `when`. */
  furtherCase: {
    form: null,
    place: 'item',
    word: null,
    actions: { append: FAINT_WHEN, add: CASE_GOES_LAST, remove: OFFERED, move: CASE_STAYS },
  },
} as const satisfies Readonly<Record<string, Row>> &
  // Each way an expression is laid out has a row of its name.
  Readonly<Record<ExpressionBody['body'], Row>>;

export type Part = keyof typeof PARTS;

/** The actions that the row of the part `Of` has a cell for. */
type ActionOn<Of extends Part> = keyof (typeof PARTS)[Of]['actions'];

/**
 * How each action that a part's own word offers is made: `side`, as something to press that a
 * component gives, or `rows`, as the rows of the list. `fill` and `append` are of no word of a part
 * that is there, so they are neither.
 */
const MADE_AS = {
  choose: 'rows',
  set: 'rows',
  wrap: 'rows',
  extend: 'side',
  unwrap: 'side',
  add: 'side',
  move: 'side',
  remove: 'side',
  fill: null,
  append: null,
} as const satisfies Readonly<Record<Action, 'rows' | 'side' | null>>;

/** The actions a component gives a part as something to press. */
export type SideActionName = {
  [Name in Action]: (typeof MADE_AS)[Name] extends 'side' ? Name : never;
}[Action];

/** The side actions, in the order a list ends with them. */
export const SIDE_ACTIONS: readonly SideActionName[] = [
  'extend',
  'unwrap',
  'add',
  'move',
  'remove',
];

/** The side actions of the part `Of` whose cell is in the state `State`. */
type SideActionIn<Of extends Part, State extends Cell['state']> = {
  [Name in ActionOn<Of>]: (typeof PARTS)[Of]['actions'][Name] extends { readonly state: State }
    ? Name & SideActionName
    : never;
}[ActionOn<Of>];

/**
 * What a component gives the part `Of`: a `Press` for each side action its row offers, and nothing
 * for any other. A move is a list of them, one for each index the part can go to, and an action
 * offered only sometimes is `null` while it is not.
 */
export type SideActionsOf<Of extends Part, Press> = {
  readonly [Name in SideActionIn<Of, 'offered'>]: Name extends 'move' ? readonly Press[] : Press;
} & {
  readonly [Name in SideActionIn<Of, 'sometimes'>]:
    | (Name extends 'move' ? readonly Press[] : Press)
    | null;
} & {
  readonly [Name in Exclude<SideActionName, SideActionIn<Of, 'offered' | 'sometimes'>>]?: never;
};

/** The parts whose row has the form `OfForm` and the place `InPlace`. */
type PartWhere<OfForm extends Form | null, InPlace extends Place | null> = {
  [Of in Part]: (typeof PARTS)[Of] extends { readonly form: OfForm; readonly place: InPlace }
    ? Of
    : never;
}[Part];

/** The parts that say what a word holds and not where it stands. */
export type FormPart = PartWhere<Form, null>;

/** The parts that say where a word stands and not what it holds. */
export type PlacePart = PartWhere<null, Place>;

/** The parts that say both. */
export type WholePart = PartWhere<Form, Place>;

/**
 * Returns what the editor has for `action` on `part`, or `null` where neither its form nor its
 * place has the action.
 */
export function cellOf(part: Part, action: Action): Cell | null {
  const actions: Partial<Record<Action, Cell>> = PARTS[part].actions;
  return actions[action] ?? null;
}

/** Returns whether the editor offers `action` on `part`, at any time and by any means. */
export function isOffered(part: Part, action: Action): boolean {
  const state = cellOf(part, action)?.state;
  return state === 'offered' || state === 'sometimes' || state === 'elsewhere';
}

/** An action the editor does not offer yet on a part, and why. */
export interface MissingAction {
  readonly part: Part;
  readonly action: Action;
  readonly reason: string;
}

/** Returns whether the table has a part called `name`. */
function isPart(name: string): name is Part {
  return Object.hasOwn(PARTS, name);
}

/** Every part, in the order of the table. */
export const PART_NAMES: readonly Part[] = Object.keys(PARTS).filter(isPart);

/** Every action, those of the forms before those of the places. */
export const ACTIONS: readonly Action[] = [
  ...new Set([...Object.values(ACTIONS_OF_FORM), ...Object.values(ACTIONS_OF_PLACE)].flat()),
];

/** Returns every action the editor does not offer yet, in the order of the table. */
export function missingActions(): readonly MissingAction[] {
  return PART_NAMES.flatMap((part) =>
    ACTIONS.flatMap((action) => {
      const cell = cellOf(part, action);
      return cell?.state === 'missing' ? [{ part, action, reason: cell.reason }] : [];
    }),
  );
}
