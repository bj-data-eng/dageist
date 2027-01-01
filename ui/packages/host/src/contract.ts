/**
 * @file What the view may ask of the host, and the shapes the host answers
 * in. Features depend on this contract, never on Tauri.
 */

/** Mirrors `IdentityView` in crates/dageist-tauri/src/identity.rs. */
export interface IdentityView {
  readonly name: string;
  readonly version: string;
}

/**
 * Mirrors `MemoryView` in crates/dageist-tauri/src/memory.rs. Every figure is the host's string.
 */
export interface MemoryView {
  /** What the machine uses of the memory the application may use. */
  readonly machine: MachineMemoryView;
  /** The engine worker, or `null` while none is running. */
  readonly engine: EngineMemoryView | null;
}

/** Mirrors `MachineView` in crates/dageist-tauri/src/memory.rs. */
export interface MachineMemoryView {
  /** The memory in use. */
  readonly used: string;
  /** The memory the application may use. */
  readonly total: string;
  /** What is in use, as an integer percentage of the total, from 0 to 100. */
  readonly percent: number;
}

/** Mirrors `EngineView` in crates/dageist-tauri/src/memory.rs. */
export interface EngineMemoryView {
  /** The worker process's size in physical memory, or `null` when the system did not say. */
  readonly size: string | null;
  /**
   * What the engine counts as its own, or `null` when the worker did not answer in time or an
   * earlier question of its memory has no answer yet.
   */
  readonly counted: string | null;
  /** The memory past which the engine stops, or `null` when none is set. */
  readonly limit: string | null;
}

/** Mirrors `ColumnView` in crates/dageist-tauri/src/sample_table.rs. */
export interface ColumnView {
  readonly name: string;
  /** The column's type, as Polars prints it. */
  readonly dtype: string;
  /** Whether the column has a numeric dtype, which is drawn against the right of a cell. */
  readonly numeric: boolean;
}

/** The figures of an opened table, written by the host to be shown as they are. Mirrors `FiguresView` in crates/dageist-tauri/src/sample_table.rs. */
export interface FiguresView {
  /** The row count and what it counts, such as `2,552 rows`. */
  readonly rows: string;
  /** The column count and what it counts, such as `300 columns`. */
  readonly columns: string;
  /** How long the host took to open the table, such as `12.3 ms`. */
  readonly opened: string;
}

/** Mirrors `TableView` in crates/dageist-tauri/src/sample_table.rs. */
export interface TableView {
  /** The number of rows, for placing them. A person is shown `figures.rows`. */
  readonly rows: number;
  readonly columns: readonly ColumnView[];
  readonly figures: FiguresView;
}

/** A block of rows and columns to fetch from the open table. */
export interface BlockRequest {
  readonly offset: number;
  readonly length: number;
  readonly columns: readonly string[];
}

/**
 * A block of the open table: the cells of the columns asked for, each written
 * by the host as a string, with the numbers of the rows and a report of the block
 * also written by it. The host sends them as the frame in crates/dageist-tauri/src/block.rs.
 */
export interface BlockView {
  /** The number of each row, counting from 1, such as `1,234`. */
  readonly numbers: readonly string[];
  /** The block in a line, such as `7 rows × 5 columns · 1.6 KB · built in 850 µs`. */
  readonly report: string;
  /** The cells of each column asked for, in the order asked, a null as `null`. Each column has a cell for every number. */
  readonly columns: ReadonlyArray<ReadonlyArray<string | null>>;
}

/**
 * What a parameter holds, mirroring `ParameterKindView` in
 * crates/dageist-tauri/src/catalogue.rs. Each kind has one drawing.
 */
export type ParameterKindView =
  /** An expression. What may stand in it is the engine's to say through its offers. */
  | { readonly kind: 'expression' }
  | { readonly kind: 'column' }
  /** The name of a field of the struct the method follows. */
  | { readonly kind: 'field' }
  /** A literal; `type` is the type of literal it takes. */
  | { readonly kind: 'value'; readonly type: ValueTypeView }
  | { readonly kind: 'boolean' }
  | { readonly kind: 'choice'; readonly words: readonly ChoiceView[] }
  | { readonly kind: 'dtype' }
  | { readonly kind: 'duration' }
  /**
   * A regular expression, as Polars parses one. `literalParameter` names the Boolean parameter of the
   * same entry that makes the pattern a literal string where it is true, such as `literal`, or is
   * `null`.
   */
  | { readonly kind: 'pattern'; readonly literalParameter: string | null }
  /**
   * A time zone, as Polars reads one. `none` is set where the parameter may also be given no zone at
   * all, which is Python's `None`: the word for it and what it does, as the language file gives them.
   */
  | { readonly kind: 'timeZone'; readonly none: NoneView | null }
  | { readonly kind: 'table' }
  | { readonly kind: 'path' }
  | {
      readonly kind: 'pairs';
      readonly key: ParameterKindView;
      readonly value: ParameterKindView;
      /** The kind of the one argument that may stand for every entry, where the parameter takes one. */
      readonly orOne: ParameterKindView | null;
    };

/** The types of literal a parameter takes, mirroring `ValueType` in the engine's catalogue. */
export const VALUE_TYPES = ['integer', 'float', 'string', 'date', 'any', 'anyorlist'] as const;

/** The type of a literal. */
export type ValueTypeView = (typeof VALUE_TYPES)[number];

/** The word for `None` and what it does, for a parameter that may be given `None`. */
export interface NoneView {
  readonly shown: string;
  readonly hint: string;
}

/** One word of a choice: as Polars spells it, and as it is shown. */
export interface ChoiceView {
  readonly word: string;
  readonly shown: string;
}

/** How many of its kind a parameter holds; `of` names the parameter a per-item one follows. */
export type ShapeView =
  | { readonly shape: 'one' }
  | { readonly shape: 'many' }
  | { readonly shape: 'perItem'; readonly of: string };

/**
 * What a parameter holds when it is not given, mirroring `DefaultView` in
 * crates/dageist-tauri/src/catalogue.rs. `none` is Python's `None`: unset,
 * which leaves the choice to Polars. `booleans` is a tuple of Booleans, as
 * that of `week_mask` is. `empty` is an empty `*` or `**` parameter. `other`
 * is a default the engine does not parse as a value.
 */
export type DefaultView =
  | { readonly kind: 'required' }
  | { readonly kind: 'pythonNone' }
  | { readonly kind: 'boolean'; readonly value: boolean }
  | { readonly kind: 'integer'; readonly value: number }
  | { readonly kind: 'float'; readonly value: number }
  | { readonly kind: 'string'; readonly value: string }
  | { readonly kind: 'booleans'; readonly values: readonly boolean[] }
  | { readonly kind: 'empty' }
  | { readonly kind: 'other' };

/** The kinds of setting the engine reports, mirroring `Setting` in the engine's catalogue. */
export const SETTING_KINDS = [
  'unset',
  'boolean',
  'integer',
  'float',
  'string',
  'word',
  'column',
  'element',
  'comparison',
  'list',
  'pairs',
] as const;

/**
 * What a parameter holds, in the one shape every kind of parameter is drawn from. The engine
 * decides every setting it reports, such as what a parameter holds when it is not given. A numeric
 * or string value comes with the words the engine shows it as. Mirrors `SettingView` in
 * crates/dageist-tauri/src/catalogue.rs.
 */
export type SettingView =
  /** Still to be given. */
  | { readonly kind: 'unset' }
  | { readonly kind: 'boolean'; readonly value: boolean }
  | { readonly kind: 'integer'; readonly value: number; readonly shown: string }
  /** A float, which stays a float though its value is an integer. */
  | { readonly kind: 'float'; readonly value: number; readonly shown: string }
  /** A string that is typed: a string literal, a duration or a path. */
  | { readonly kind: 'string'; readonly value: string; readonly shown: string }
  /** A name picked from a list: a choice's word, a dtype, a column or a table. */
  | { readonly kind: 'word'; readonly value: string }
  /** An expression that reads this column. */
  | { readonly kind: 'column'; readonly column: string }
  /**
   * An expression whose root is `polars.element` and that calls this method, named without its
   * owner.
   */
  | { readonly kind: 'element'; readonly method: string }
  /**
   * A comparison of a column with something else, by the entry that compares, such as `Expr.eq`.
   */
  | {
      readonly kind: 'comparison';
      readonly entry: string;
      readonly column: SettingView;
      readonly other: SettingView;
    }
  | { readonly kind: 'list'; readonly items: readonly SettingView[] }
  | { readonly kind: 'pairs'; readonly entries: readonly PairView[] };

/** One entry of pairs. */
export interface PairView {
  readonly key: SettingView;
  readonly value: SettingView;
}

/**
 * A position that holds an expression, as the engine's tables name it: of a
 * step, or inside an expression. Mirrors `ContextPositionView` in
 * crates/dageist-tauri/src/catalogue.rs.
 */
export type ContextPositionView =
  | { readonly kind: 'outer'; readonly name: OuterContextPosition }
  | { readonly kind: 'nested'; readonly name: NestedContextPosition };

/** Mirrors `ParameterView` in crates/dageist-tauri/src/catalogue.rs. */
export interface ParameterView {
  /** Python's name, which identifies the parameter. */
  readonly name: string;
  /** The name shown for it. */
  readonly shown: string;
  /** The hint the language file gives it, shown beside its name as a note. */
  readonly hint: string;
  readonly kind: ParameterKindView;
  readonly shape: ShapeView;
  /** Polars' default, parsed by the engine. */
  readonly default: DefaultView;
  /**
   * What the parameter holds when it is not given, as a setting, or `null` where it must be
   * given, Polars decides or the default is not a value.
   */
  readonly defaultSetting: SettingView | null;
  /**
   * The context of the expression the parameter holds, when a named position
   * holds it; the engine's tables are asked at that position.
   */
  readonly contextPosition: ContextPositionView | null;
  /**
   * The table parameter of the same entry whose columns the parameter is picked from, or `null`
   * where it is picked from the columns the step is given.
   */
  readonly columnsOf: string | null;
  /**
   * Whether Python takes the parameter only by its name. A starred or double-starred parameter is
   * not one.
   */
  readonly keywordOnly: boolean;
  /**
   * Whether the editor offers the parameter among a method's options. One that is not is in
   * Python's signature and changes nothing here.
   */
  readonly offered: boolean;
}

/**
 * What an entry is applied to, mirroring `Applies` in the engine's catalogue; `condition` is one
 * method of `when`, `then` and `otherwise`, and `grouped` one call on a group by, after the call
 * that begins a step that groups.
 */
export const APPLIES = ['expression', 'frame', 'grouped', 'function', 'condition'] as const;

/** What an entry is applied to. */
export type AppliesView = (typeof APPLIES)[number];

/**
 * What an entry is on a group by: the call that begins a step that groups, or one on the group by,
 * the predicate of the groups it keeps or the call that finishes the grouping.
 */
export const GROUPED_ROLES = ['begins', 'having', 'finishes'] as const;

/** What an entry is on a group by. */
export type GroupedRoleView = (typeof GROUPED_ROLES)[number];

/** Mirrors `EntryView` in crates/dageist-tauri/src/catalogue.rs. */
export interface EntryView {
  /** The stable identifier saved steps keep, such as `Expr.shift`. */
  readonly id: string;
  /** `condition` is one method of `when`, `then` and `otherwise`. */
  readonly applies: AppliesView;
  /** What the entry is on a group by; `null` for an entry that is not of one. */
  readonly grouped: GroupedRoleView | null;
  /** The key of the family it is swapped within. */
  readonly family: string;
  /** The name shown for it; in English, Polars' own name. */
  readonly name: string;
  readonly hint: string;
  /** The plain head of a step, such as "Add column"; `null` for anything but a step. */
  readonly head: string | null;
  /** Whether it works on a lazy frame without a collect. */
  readonly lazy: boolean;
  readonly parameters: readonly ParameterView[];
}

/** A family: its key and the words shown for it. */
export interface WordsView {
  readonly key: string;
  readonly title: string;
}

/**
 * A comparison of a column with a value: the entry that makes it, such as `Expr.eq`, and its sign
 * as the language file writes it. Mirrors `ComparisonView` in
 * crates/dageist-tauri/src/catalogue.rs.
 */
export interface ComparisonView {
  readonly entry: string;
  readonly sign: string;
}

/** The units that a datetime or a duration counts its ticks in, mirroring `TimeUnitView` in crates/dageist-tauri/src/dtype.rs. */
export const TIME_UNITS = ['ns', 'us', 'ms'] as const;

/** The unit that a datetime or a duration counts its ticks in, by its abbreviation in Python. */
export type TimeUnitView = (typeof TIME_UNITS)[number];

/** A dtype that a document can hold, by its parts. Mirrors `DtypeView` in crates/dageist-tauri/src/dtype.rs. */
export type DtypeView =
  /** A dtype with no parameters, by its name. */
  | { readonly kind: 'simple'; readonly name: string }
  /** `Datetime`, with a time zone or none. */
  | {
      readonly kind: 'datetime';
      readonly timeUnit: TimeUnitView;
      readonly timeZone: string | null;
    }
  | { readonly kind: 'duration'; readonly timeUnit: TimeUnitView }
  /** `Enum`, with its categories in order. */
  | { readonly kind: 'enum'; readonly categories: readonly string[] }
  /** `List`, with the dtype of its values. */
  | { readonly kind: 'list'; readonly inner: DtypeView };

/** Mirrors `CatalogueView` in crates/dageist-tauri/src/catalogue.rs. */
export interface CatalogueView {
  /** Every family, in the order they are offered. */
  readonly families: readonly WordsView[];
  /**
   * The dtypes a document can name, in the order a list gives them, each as a list sets it when it
   * is picked.
   */
  readonly listedDtypes: readonly DtypeView[];
  /** The comparisons a test makes, in the order they are offered. */
  readonly comparisons: readonly ComparisonView[];
  /** Every entry, ordered by identifier. */
  readonly entries: readonly EntryView[];
}

/** A name and the short name of its dtype, such as `Datetime(us)`: a column of a table or a field of a `Struct`. Mirrors `NamedDtypeView` in crates/dageist-tauri/src/report.rs. */
export interface NamedDtypeView {
  readonly name: string;
  readonly dtype: string;
}

/**
 * What supplies an input to a node. Mirrors `OriginView` in
 * crates/dageist-tauri/src/node.rs.
 */
export type OriginView =
  /** The table a node gives, by the node's name. */
  | { readonly kind: 'node'; readonly name: string }
  /** One column of the table a node gives. */
  | { readonly kind: 'column'; readonly node: string; readonly column: string }
  /** A value set on the graph itself, which no node gives. */
  | { readonly kind: 'parameter' };

/**
 * The first values of a column or a list, each written by the engine as a string
 * and a null as `null`, and how many more follow them. Mirrors `ValuesView` in
 * crates/dageist-tauri/src/report.rs.
 */
export interface ValuesView {
  readonly shown: ReadonlyArray<string | null>;
  readonly more: number;
}

/**
 * The table a node's steps begin from. Mirrors `SourceView` in crates/dageist-tauri/src/node.rs.
 */
export interface SourceView {
  readonly name: string;
  readonly from: OriginView;
  readonly columns: readonly NamedDtypeView[];
}

/** One input of a node, by the name a step document uses for it. Mirrors `InputView` in crates/dageist-tauri/src/node.rs. */
export type InputView =
  | {
      readonly kind: 'table';
      readonly name: string;
      readonly from: OriginView;
      readonly columns: readonly NamedDtypeView[];
    }
  /** A connected value, as the engine writes it, or `null` where it is null. */
  | {
      readonly kind: 'value';
      readonly name: string;
      readonly from: OriginView;
      readonly dtype: string;
      readonly value: string | null;
    }
  | {
      readonly kind: 'list';
      readonly name: string;
      readonly from: OriginView;
      readonly dtype: string;
      readonly values: ValuesView;
    };

/** What a node of the graph is. Mirrors `NodeKindView` in crates/dageist-tauri/src/graph.rs. */
export type NodeKind = 'source' | 'transform' | 'output' | 'parameters';

/** What an input takes. Mirrors `TakesView` in crates/dageist-tauri/src/graph.rs. */
export type Takes = 'table' | 'value' | 'list';

/**
 * A slot on a node that a reference fills. Mirrors `SlotView` in crates/dageist-tauri/src/graph.rs.
 */
export type SlotView =
  /** A transform's connected table. */
  | { readonly kind: 'table' }
  /** A named input of a transform. */
  | { readonly kind: 'input'; readonly name: string }
  /** The table an output writes. */
  | { readonly kind: 'written' };

/** What a node reads. Mirrors `ReferenceView` in crates/dageist-tauri/src/graph.rs. */
export type ReferenceView =
  /** The table a node gives. */
  | { readonly kind: 'table'; readonly node: string }
  /** The values of one column of the table a node gives. */
  | { readonly kind: 'column'; readonly node: string; readonly column: string }
  /** One value of a Parameters node. */
  | { readonly kind: 'parameter'; readonly node: string; readonly name: string };

/**
 * An output a slot can be filled from: a node's table, whole or by one of its columns, or one
 * value. Mirrors `FitView` in crates/dageist-tauri/src/graph.rs.
 */
export type GraphFeedView =
  | { readonly kind: 'table'; readonly node: string }
  | { readonly kind: 'parameter'; readonly node: string; readonly name: string };

/** One slot of a node. Mirrors `SlotStateView` in crates/dageist-tauri/src/graph.rs. */
export interface SlotStateView {
  readonly slot: SlotView;
  readonly takes: Takes;
  /** What fills it, or `null` while it is not connected. */
  readonly from: ReferenceView | null;
  /** Every output that could fill it without closing a cycle. */
  readonly feeds: readonly GraphFeedView[];
}

/** A file a source reads or an output writes. Mirrors `FileView` in crates/dageist-tauri/src/graph.rs. */
export interface FileView {
  readonly path: string;
  readonly format: 'parquet' | 'csv';
}

/** One value of a Parameters node. Mirrors `ParameterView` in crates/dageist-tauri/src/graph.rs. */
export interface GraphParameterView {
  readonly name: string;
  readonly dtype: string;
  readonly value: string;
}

/**
 * The bounds of a node's box: where it is and, once resized, its size, in canvas units. Mirrors `BoundsView` in
 * crates/dageist-tauri/src/graph.rs.
 */
export interface BoundsView {
  readonly x: number;
  readonly y: number;
  readonly width: number | null;
  readonly height: number | null;
}

/** One node as the canvas draws it. Mirrors `NodeBoxView` in crates/dageist-tauri/src/graph.rs. */
export interface NodeBoxView {
  readonly id: string;
  readonly name: string;
  readonly kind: NodeKind;
  /** What the node is set to, in a few words. */
  readonly summary: string;
  readonly slots: readonly SlotStateView[];
  /** For a transform, what may feed a new input; `null` for other kinds. */
  readonly newInput: readonly GraphFeedView[] | null;
  /** The columns of the table the node gives or would write, or `null` while they are not known. */
  readonly columns: readonly NamedDtypeView[] | null;
  /** A Parameters node's values; empty for other kinds. */
  readonly parameters: readonly GraphParameterView[];
  readonly file: FileView | null;
  /** What keeps the node from being worked out, in words. */
  readonly problems: readonly string[];
  /** The bounds of its box, or `null` while it has none. */
  readonly bounds: BoundsView | null;
}

/** The graph as the canvas draws it. Mirrors `GraphView` in crates/dageist-tauri/src/graph.rs. */
export interface GraphView {
  readonly revision: number;
  readonly layoutRevision: number;
  /** Every node, each after the nodes it reads. */
  readonly nodes: readonly NodeBoxView[];
  /** The dtypes a parameter may have. */
  readonly parameterDtypes: readonly string[];
}

/** One edit of the graph. Mirrors `GraphEditRequest` in crates/dageist-tauri/src/graph.rs. */
export type GraphEdit =
  | {
      readonly edit: 'add';
      readonly kind: NodeKind;
      readonly follows: string | null;
      readonly name: string | null;
    }
  | { readonly edit: 'remove'; readonly node: string }
  | { readonly edit: 'rename'; readonly node: string; readonly name: string }
  | { readonly edit: 'setFile'; readonly node: string; readonly file: FileView | null }
  | {
      readonly edit: 'connect';
      readonly node: string;
      readonly slot: SlotView;
      readonly from: ReferenceView;
    }
  | { readonly edit: 'connectNew'; readonly node: string; readonly from: ReferenceView }
  | { readonly edit: 'disconnect'; readonly node: string; readonly slot: SlotView }
  | {
      readonly edit: 'addInput';
      readonly node: string;
      readonly name: string;
      readonly takes: Takes;
    }
  | { readonly edit: 'removeInput'; readonly node: string; readonly name: string }
  | {
      readonly edit: 'setParameter';
      readonly node: string;
      readonly name: string;
      readonly dtype: string;
      readonly value: string;
    }
  | { readonly edit: 'removeParameter'; readonly node: string; readonly name: string };

/** What an edit of the graph came to. Mirrors `GraphEditAnswerView` in crates/dageist-tauri/src/graph.rs. */
export type GraphEditAnswerView =
  /** The edit was made: the graph at its new revision, and the node it added, if any. */
  | { readonly kind: 'edited'; readonly graph: GraphView; readonly added: string | null }
  /** The graph refused the edit and is still at `revision`. */
  | { readonly kind: 'refused'; readonly revision: number; readonly message: string };

/** The revision the layout is at after the bounds of a box were set. Mirrors `LayoutRevisionView` in crates/dageist-tauri/src/graph.rs. */
export interface LayoutRevisionView {
  readonly layoutRevision: number;
}

/** What a file is chosen for. Mirrors `Purpose` in crates/dageist-tauri/src/dialog.rs. */
export type FilePurpose = 'open' | 'save';

/** What a node is connected to. Mirrors `NodeView` in crates/dageist-tauri/src/node.rs. */
export interface NodeView {
  /** The table the steps start from, or `null` where the query starts from no connected table. */
  readonly source: SourceView | null;
  /** Every other input, in the order of their names. */
  readonly inputs: readonly InputView[];
}

/**
 * The rows after a step, every cell written by the engine as a string, and a null
 * as `null`. Each row has one cell for each column. Mirrors `RowsView` in
 * crates/dageist-tauri/src/node.rs.
 */
export interface RowsView {
  readonly columns: readonly NamedDtypeView[];
  readonly rows: ReadonlyArray<ReadonlyArray<string | null>>;
}

/**
 * One step of the way from a step of a document to the thing inside it, or from the document to
 * the start or the writer of its query.
 */
export type SegmentView =
  /** The start of the query. A way that begins with it stands in no step. */
  | { readonly kind: 'start' }
  /** The writer of the query. A way that begins with it stands in no step. */
  | { readonly kind: 'writer' }
  /** The argument for a parameter, by Python's name for it. */
  | { readonly kind: 'parameter'; readonly name: string }
  /** An item of a list. */
  | { readonly kind: 'item'; readonly index: number }
  /** The key of an entry of pairs. */
  | { readonly kind: 'key'; readonly index: number }
  /** The value of an entry of pairs. */
  | { readonly kind: 'value'; readonly index: number }
  /** The root of an expression. */
  | { readonly kind: 'root' }
  /** A method of an expression, counted from the first one. */
  | { readonly kind: 'method'; readonly index: number };

/**
 * A location in a document: a step, then the way down through its arguments.
 * The step is absent for a location in the document outside its steps.
 */
export interface LocationView {
  /** Where the step is in the document, counted from zero. */
  readonly stepIndex: number | null;
  readonly stepId: string | null;
  readonly path: readonly SegmentView[];
}

/**
 * A location an edit is asked at: the step by its index and its identifier, which the host checks
 * against each other, then the way down through its arguments. An edit works inside a step, so
 * neither is absent. Mirrors `EditLocation` in crates/dageist-tauri/src/report.rs.
 */
export interface EditLocation {
  /** Where the step is in the document, counted from zero. */
  readonly stepIndex: number;
  readonly stepId: string;
  readonly path: readonly SegmentView[];
}

/** What an expression has, up to one of its methods. */
export type ResolutionView =
  /** A single column of this dtype. */
  | { readonly kind: 'dtype'; readonly dtype: string }
  /** More than one column, with their dtypes. */
  | { readonly kind: 'several'; readonly dtypes: readonly string[] }
  /** A condition that still lacks its `then`. */
  | { readonly kind: 'unfinished' }
  /** An expression whose root is `element`, which has no dtype outside a pivot. */
  | { readonly kind: 'noContext' }
  /** Polars refuses the expression up to here, with this reason. */
  | { readonly kind: 'refused'; readonly reason: string };

/** The dtype of an expression's root, and of the expression after each of its methods. */
export interface ExpressionDtypesView {
  readonly location: LocationView;
  readonly root: ResolutionView;
  readonly methods: readonly ResolutionView[];
}

/**
 * How many values an expression gives, mirroring `ResultLength` in the engine: `scalar` as an aggregate does,
 * `frameLength` as the table has rows, or `counted`, another number that the data or the arguments decide.
 */
export const RESULT_LENGTHS = ['scalar', 'frameLength', 'counted'] as const;

/** How many values an expression gives. */
export type ResultLengthView = (typeof RESULT_LENGTHS)[number];

/** How far a condition has come, mirroring `ConditionState` in the engine: the call that was last made. */
export const CONDITION_STATES = ['when', 'then', 'chainedWhen', 'chainedThen'] as const;

/** How far a condition has come. */
export type ConditionStateView = (typeof CONDITION_STATES)[number];

/** What an expression has so far, where a call would follow it. */
export type AfterView =
  /** No value yet: the call is the root of an expression. */
  | { readonly kind: 'root' }
  /** A value, which an expression method follows. `dtype` is the class of its dtype. */
  | { readonly kind: 'value'; readonly dtype: string; readonly resultLength: ResultLengthView }
  /** A condition that is not finished. */
  | { readonly kind: 'condition'; readonly state: ConditionStateView };

/** The positions of a step that hold an expression, as the engine's tables name them. */
export const OUTER_CONTEXT_POSITIONS = [
  'select',
  'filter',
  'sort',
  'join_left',
  'join_right',
  'pivot_aggregate',
  'group_key',
  'aggregate',
  'having',
] as const;

/** The position of a step that holds an expression. */
export type OuterContextPosition = (typeof OUTER_CONTEXT_POSITIONS)[number];

/** The positions inside an expression that hold another one, as the engine's tables name them. */
export const NESTED_CONTEXT_POSITIONS = [
  'over.partition_by',
  'over.order_by',
  'condition.predicate',
  'condition.value',
] as const;

/** A position inside an expression that holds another one. */
export type NestedContextPosition = (typeof NESTED_CONTEXT_POSITIONS)[number];

/** The context of an expression. */
export interface ContextView {
  readonly outer: OuterContextPosition;
  readonly nested: NestedContextPosition | null;
}

/**
 * The insertion point of a call: in which context, after what, and whether the expression there is
 * a scalar at schema resolution.
 */
export interface InsertionPointView {
  readonly context: ContextView;
  readonly after: AfterView;
  readonly scalarAtSchemaResolution: boolean;
}

/** Where Polars refused a combination, as the tables record it. */
export const STAGES = ['schemaResolution', 'execution', 'emptyExecution'] as const;

/** Where Polars refused a combination. */
export type StageView = (typeof STAGES)[number];

/** The rules the engine holds that Polars does not, by the name the tables give them. */
export const RULE_NAMES = [
  'pivot-aggregate-gives-one-value',
  'condition-predicate-is-boolean',
  'decimal-scale-is-in-range',
  'duration-is-valid',
  'element-dtype-is-implemented',
  'element-dtype-is-measured',
  'cast-gives-the-named-dtype',
  'dtype-of-each-value-is-read',
  'nested-structs-share-fields',
  'element-only-in-a-body',
  'aggregated-body-is-no-constant',
  'list-filter-predicate-is-boolean',
  'body-gives-one-column',
  'array-eval-body-is-length-preserving',
  'column-in-a-body-meets-the-rows',
  'rolling-stands-in-no-element-body',
  'arg-sort-by-names-its-first-key',
  'filter-predicate-is-boolean',
  'folded-function-is-no-join-key',
  'group-keys-depend-on-the-table',
  'join-key-names-are-not-repeated',
  'join-where-predicate-is-elementwise',
  'join-where-predicate-is-no-selection',
  'join-where-takes-a-predicate',
  'key-flags-are-one-for-each-key',
  'key-is-elementwise',
  'key-matches-the-values',
  'literal-beside-values-in-a-group',
  'moments-share-a-zone',
  'parameter-takes-one-value',
  'pattern-is-valid',
  'range-is-valid',
  'replacement-values-match-in-number',
  'time-zone-is-valid',
  'values-meet-in-count',
  'vertical-concat-columns-match',
  'window-input-is-not-counted',
  'window-input-is-not-widened',
  'arrays-meet-at-one-width',
  'field-index-is-in-the-struct',
  'field-is-of-the-struct',
  'field-names-fit-the-struct',
  'one-column-is-needed',
  'written-names-are-distinct',
  'struct-is-filled-forward-or-backward',
  'time-format-is-readable',
  'struct-arithmetic-needs-numbers',
  'to-struct-names-are-distinct',
  'is-in-takes-a-list',
  'item-takes-one-value',
  'having-gives-one-value',
  'integer-base-is-in-range',
  'having-casts-to-boolean',
  'grouped-names-are-distinct',
  'kept-order-needs-keys-of-the-rows',
  'nanosecond-moment-is-held',
  'zfill-width-fits',
  'lookup-list-is-typed',
  'group-window-reads-the-table',
  'open-number-floor-divisor-becomes-numeric',
  'moment-is-not-shifted-in-an-open-number',
  'struct-is-no-bound-of-a-literal',
  'struct-key-is-not-filled-with-a-number',
  'array-cut-is-of-a-constant',
  'place-is-not-a-struct',
  'array-place-is-in-the-width',
  'array-cut-keeps-its-dtype',
  'array-interpolate-keeps-its-dtype',
  'rolling-key-matches-the-values',
  'rolling-min-samples-fits-the-window',
  'rolling-values-are-not-a-struct',
  'strptime-dtype-is-a-time',
  'ewm-decay-is-valid',
  'nanosecond-moment-has-a-year',
  'seed-is-unsigned',
  'json-path-is-valid',
  'json-encode-takes-no-binary',
  'bound-needs-a-dtype',
  'angle-is-not-of-a-struct',
  'append-without-upcast-meets-one-dtype',
  'concat-arr-meets-one-dtype',
  'align-shared-columns-are-keys',
  'align-takes-a-common-column',
  'concat-casts-to-the-supertype',
  'concat-decimals-are-one-dtype',
  'concat-takes-no-strict',
  'format-places-are-the-arguments',
  'typed-list-elements-fit-their-dtype',
  'typed-list-is-given-a-list-dtype',
  'typed-list-meets-one-dtype',
  'unique-keys-are-not-empty',
  'unique-key-is-not-a-bare-value',
  'fill-null-takes-a-value-or-a-strategy',
  'fill-null-limit-needs-a-direction',
  'shift-fill-meets-the-shifted-dtype',
  'categories-are-the-same',
  'enum-literal-is-a-category',
  'enum-fill-takes-no-string-literal',
  'bin-argument-is-valid',
  'bin-breaks-are-valid',
  'bin-count-is-within-bounds',
  'bin-count-takes-numeric',
  'bin-labels-are-one-for-each-bin',
  'cat-method-takes-categories',
  'cat-to-takes-categories',
  'cat-to-takes-codes',
  'gather-indices-are-whole-numbers',
  'exclude-follows-a-selection',
  'explode-takes-a-column',
  'explode-takes-lists-and-arrays',
  'unnest-takes-structs',
  'unnest-fields-meet-no-column',
  'unpivot-names-meet-no-column',
  'unpivot-values-share-a-dtype',
  'update-columns-share-a-dtype',
  'update-keys-are-paired',
  'update-key-names-are-not-repeated',
  'asof-by-column-is-not-nested-alone',
  'asof-by-columns-share-a-dtype',
  'asof-by-is-not-empty',
  'asof-by-names-are-paired-once',
  'asof-key-is-ordered',
  'asof-keys-are-paired',
  'asof-nearest-needs-a-distance',
  'asof-tolerance-fits-the-key',
  'asof-tolerance-is-a-distance',
  'asof-tolerance-is-not-scaled',
  'hist-bins-are-no-string-or-struct',
  'hist-bins-increase',
  'hist-takes-bins-or-a-bin-count',
  'holidays-are-a-list-of-dates',
  'week-mask-has-a-business-day',
  'week-mask-is-seven-flags',
  'flat-number-is-no-list',
  'overlapping-is-not-leftmost',
  'replacement-list-meets-the-patterns',
  'replacement-lists-hold-no-null',
  'reshape-dimensions-are-valid',
  'alias-is-no-join-key',
  'name-keep-needs-a-column',
  'column-place-is-in-the-table',
  'one-or-zero-fits-the-dtype',
  'pivot-aggregate-reads-no-column',
  'reinterpret-takes-signed-or-a-dtype',
  'open-number-is-not-reinterpreted',
  'sample-takes-n-or-a-fraction',
  'first-sorted-column-is-in-the-table',
  'date-diff-takes-dates-or-times',
  'array-width-is-a-literal',
  'time-range-bound-is-no-struct',
  'matched-column-casts-to-its-dtype',
  'schema-columns-are-in-the-table',
  'table-columns-are-in-the-schema',
  'path-is-not-empty',
  'path-is-not-a-url',
  'path-does-not-begin-with-a-tilde',
  'path-has-no-parent-part',
  'relative-path-has-plain-parts',
  'relative-path-needs-a-workspace',
  'row-count-is-unsigned',
  'row-index-offset-fits-the-index',
  'schema-columns-are-named-once',
  'row-index-name-is-no-schema-column',
  'csv-byte-is-one-byte',
  'quote-char-differs',
  'comment-prefix-is-not-empty',
  'infer-schema-length-is-bounded',
  'new-columns-are-named-once',
  'new-columns-beside-schema-need-a-header',
  'schema-overrides-stand-without-schema',
  'ignored-extra-columns-are-truncated',
  'reader-reads-the-dtype',
  'row-index-name-is-no-line-column',
  'window-index-is-a-column',
  'window-index-is-a-date-or-integer',
  'window-key-gives-each-row-a-value',
  'weekday-start-needs-a-date',
  'infer-schema-length-is-positive',
  'compression-level-fits-the-compression',
  'size-in-rows-fits-the-index',
  'data-page-size-is-unsigned',
  'metadata-keys-are-named-once',
  'metadata-keeps-arrow-schema',
  'parquet-struct-has-a-field',
  'json-lines-hold-no-binary',
  'csv-byte-stands-apart-from-values',
  'csv-column-dtype-is-written',
  'external-compression-level-fits-the-compression',
  'csv-table-has-a-column',
  'csv-writer-byte-is-one-byte',
  'csv-writer-quote-char-differs',
  'cumulative-eval-body-is-scalar',
  'cumulative-eval-body-keeps-its-dtype',
  'cumulative-eval-body-reads-no-column-in-a-group',
  'cumulative-eval-follows-no-scalar-in-a-group',
  'field-stands-in-a-struct-body',
  'field-stands-in-no-element-body',
  'struct-body-meets-the-rows',
  'literal-struct-in-a-group-takes-literals',
  'struct-body-follows-no-field-of-one-value-in-a-group',
  'struct-body-keeps-its-dtype-over-no-group',
  'struct-of-one-value-takes-operators-in-a-group',
  'cumulative-eval-min-samples-is-unsigned',
  'cumulative-eval-window-reads-no-column',
  'extension-fits-the-compression',
  'float-precision-fits',
  'line-terminator-ends-a-row',
  'null-value-needs-no-quotes',
  'scientific-decimal-comma-needs-a-precision',
  'temporal-format-needs-no-quotes',
] as const;

/** The name of a rule the engine holds that Polars does not. */
export type RuleName = (typeof RULE_NAMES)[number];

/** Who refused a call. */
export type RefusalSourceView =
  | { readonly by: 'polars'; readonly stage: StageView }
  | { readonly by: 'rule'; readonly rule: RuleName }
  /** The shape of an expression: a step is not part of one, a method needs a value before it. */
  | { readonly by: 'structure' };

/**
 * Why a call may not stand somewhere: the whole reason, which a list shows the first line of, and
 * its parts, which the step editor draws each on a line of its own. A part is `null` where the
 * reason has none.
 */
export interface RefusalView {
  readonly source: RefusalSourceView;
  readonly reason: string;
  /**
   * The rule's statement, or dageist's own words that begin a reason of Polars; `null` for a
   * refusal of the shape of an expression and for Polars' error alone.
   */
  readonly statement: string | null;
  /** dageist's own words of the case after the statement, such as a rule's clause. */
  readonly detail: string | null;
  /** Polars' or Python's own error, as it said it. */
  readonly polars: string | null;
}

/**
 * What a refused call was applied to: an expression as the text form writes it and its dtype, or
 * the name of a parameter that holds no expression, which has no dtype. Mirrors `CaseView` in
 * crates/dageist-tauri/src/report/case.rs.
 */
export interface CaseView {
  readonly text: string;
  readonly dtype: string | null;
}

/** Whether an expression may end where it does. */
export type EndingView =
  | { readonly kind: 'allowed' }
  | { readonly kind: 'refused'; readonly refusal: RefusalView }
  /** The tables do not say, for this reason. */
  | { readonly kind: 'notKnown'; readonly because: string };

/** Whether a call may stand where it does. */
export type VerdictView =
  | {
      readonly kind: 'allowed';
      /** The dtype the expression has after it, where the call decides it. */
      readonly result: string | null;
      readonly resultLength: ResultLengthView;
      readonly ending: EndingView;
    }
  | { readonly kind: 'refused'; readonly refusal: RefusalView };

/** A call of an expression: what it follows, and whether it may stand there. Both are `null` where the tables were not asked. */
export interface WalkedCallView {
  readonly follows: AfterView | null;
  readonly verdict: VerdictView | null;
}

/** An expression of a step, as the tables of allowed combinations see it. */
export interface WalkedExpressionView {
  readonly location: LocationView;
  /** `null` where no named position holds the expression. */
  readonly context: ContextView | null;
  /** The root of the expression, then each method. */
  readonly calls: readonly WalkedCallView[];
  /**
   * The position of each method, and after them the position a method added at the end
   * would have; `null` where the context or what comes before is not known.
   */
  readonly insertionPoints: ReadonlyArray<InsertionPointView | null>;
  /**
   * The struct each of the positions follows, in the same order, as the engine writes it; `null`
   * where the value there is no struct.
   */
  readonly fields: ReadonlyArray<StructView | null>;
  readonly ending: EndingView | null;
}

/**
 * A struct a position follows. `dtype` is the dtype as the engine writes it, `Struct` alone where
 * the walk does not know what it holds, and `fields` its fields, `null` where the walk does not
 * know them. Mirrors `StructView` in crates/dageist-tauri/src/report.rs.
 */
export interface StructView {
  readonly dtype: string;
  readonly fields: readonly NamedDtypeView[] | null;
}

/** A refusal the tables found, and where. */
export interface WalkRefusalView {
  readonly location: LocationView;
  readonly refusal: RefusalView;
  /** Whether the expression there may not end where it does, and not that a call may not stand. */
  readonly atEnd: boolean;
  /**
   * What the refused call was applied to, with its dtype; `null` where the location is the step
   * itself.
   */
  readonly case: CaseView | null;
}

/** What the tables of allowed combinations say of a step. */
export interface WalkView {
  readonly expressions: readonly WalkedExpressionView[];
  readonly refusal: WalkRefusalView | null;
  /** Why the tables could not be asked past a point, where they could not. */
  readonly notKnown: string | null;
}

/** Why a step was refused. */
export type CauseView =
  /** The step names a table that is not connected. */
  | { readonly kind: 'unknownTable'; readonly name: string }
  /** The root of an expression is an input that is not a connected value or list. */
  | { readonly kind: 'unknownInput'; readonly name: string }
  /** The catalogue could not build the call. */
  | { readonly kind: 'build'; readonly reason: string }
  /** A named rule does not let a call stand where it does. */
  | { readonly kind: 'notAllowed'; readonly refusal: RefusalView }
  /** Polars refused, with this reason. */
  | { readonly kind: 'polars'; readonly reason: string };

/** How a step changed a column of the table it was given, mirroring `Change` in the engine. */
export const CHANGES = ['added', 'replaced'] as const;

/** How a step changed a column: `added` where the table before it lacked the column, `replaced` where it had it and the step wrote it or gave it another dtype. */
export type ChangeView = (typeof CHANGES)[number];

/** A column a step added or replaced. */
export interface ColumnChangeView {
  readonly name: string;
  readonly change: ChangeView;
}

/** The first values of one column a step changed. */
export interface ColumnValuesView {
  readonly name: string;
  readonly values: ValuesView;
}

/** What running a step on the rows of the working window came to. */
export type CountView =
  /** The step was not run on rows: the run read none, or a step before it was refused or incomplete, or it was itself. */
  | { readonly kind: 'notCounted' }
  /** Polars accepts the step, and it was not run on the rows because the step `failed` before it could not be. */
  | { readonly kind: 'notReached'; readonly failed: string }
  /** The step was given `received` rows and kept `kept`, with the first values of each column it changed. */
  | {
      readonly kind: 'counted';
      readonly received: number;
      readonly kept: number;
      readonly first: readonly ColumnValuesView[];
    }
  /** Polars accepted the step and could not run it on the rows, for this reason. */
  | { readonly kind: 'failed'; readonly reason: string };

/** What running one step came to. */
export type OutcomeView =
  /** Polars accepts the step, and its table has these columns, of which the step added or replaced `changes`. */
  | {
      readonly status: 'valid';
      readonly columns: readonly NamedDtypeView[];
      readonly changes: readonly ColumnChangeView[];
    }
  /**
   * The step was refused, here, for this reason. `case` is what the refused call was applied to,
   * with its dtype; `null` where the location is the step itself.
   */
  | {
      readonly status: 'refused';
      readonly location: LocationView;
      readonly cause: CauseView;
      readonly case: CaseView | null;
    }
  /**
   * The step holds something still to be picked, at this location, which is
   * the root of the expression that is a hole. It was walked up to it and
   * not built.
   */
  | { readonly status: 'incomplete'; readonly location: LocationView }
  /** A step before it was refused or incomplete, so it was not run. */
  | { readonly status: 'notRun'; readonly blockedBy: string };

/** What running one step reported. Mirrors `StepReportView` in crates/dageist-tauri/src/report.rs. */
export interface StepReportView {
  readonly id: string;
  /** What the step works on, in a few words written by the engine, such as `by document_id, timestamp`. */
  readonly summary: string;
  /** Whether the step stays in a lazy plan; a step that does not collected the data it needs when it was built. */
  readonly lazy: boolean;
  readonly outcome: OutcomeView;
  /** How many rows the step kept of those it received, and the first values of what it changed, where the engine ran the rows. */
  readonly count: CountView;
  /** The dtypes of every expression in the step's arguments, as far as they could be built. */
  readonly expressions: readonly ExpressionDtypesView[];
  readonly walk: WalkView;
  /**
   * The locations of the step's arguments that are what their parameter holds when it is not
   * given: its own, and those of the calls inside its expressions. The engine decides which, and
   * says so whether or not the step ran.
   */
  readonly atDefault: readonly LocationView[];
}

/**
 * What running a document came to: its steps reported one by one. Mirrors `RunView` in
 * crates/dageist-tauri/src/report.rs.
 */
export interface RunView {
  /** The columns of the table the steps begin from. */
  readonly source: readonly NamedDtypeView[];
  /** One report for each step, in the document's order. */
  readonly steps: readonly StepReportView[];
}

/** One call of the document: the entry of the catalogue it uses, and the arguments it was given. */
export interface CallView {
  /** The identifier the catalogue gives the entry, such as `Expr.shift`. */
  readonly entry: string;
  /** The arguments, each by Python's name for its parameter, in the order they were given. */
  readonly arguments: readonly NamedArgumentView[];
}

/** The argument given for one parameter of a call. */
export interface NamedArgumentView {
  readonly parameter: string;
  readonly value: ArgumentView;
}

/** The root of an expression. */
export type RootView =
  /** A call of a function that makes an expression, or `polars.when`. */
  | { readonly kind: 'call'; readonly call: CallView }
  /** A connected value or list, by name. */
  | { readonly kind: 'input'; readonly name: string }
  /** No value picked yet. */
  | { readonly kind: 'hole' };

/** One entry of pairs. */
export interface ArgumentPairView {
  readonly key: ArgumentView;
  readonly value: ArgumentView;
}

/**
 * What an argument is, as the document holds it. A numeric literal is not sent as a number but as
 * the words the engine shows it as, so that the view draws it and formats nothing. Mirrors
 * `ArgumentView` in crates/dageist-tauri/src/document.rs.
 */
export type ArgumentView =
  /** An expression: its root, then the methods after it. */
  | {
      readonly kind: 'expression';
      readonly root: RootView;
      readonly methods: readonly CallView[];
    }
  | { readonly kind: 'columns'; readonly names: readonly string[] }
  | { readonly kind: 'field'; readonly name: string }
  | { readonly kind: 'integer'; readonly shown: string }
  | { readonly kind: 'float'; readonly shown: string }
  | { readonly kind: 'string'; readonly value: string }
  /** True, false, or unset, which leaves the choice to Polars. */
  | { readonly kind: 'boolean'; readonly value: boolean | null }
  | { readonly kind: 'choice'; readonly word: string }
  | { readonly kind: 'dtype'; readonly dtype: DtypeView }
  | { readonly kind: 'duration'; readonly value: string }
  | { readonly kind: 'pattern'; readonly value: string }
  | { readonly kind: 'timeZone'; readonly zone: string | null }
  | { readonly kind: 'table'; readonly name: string }
  | { readonly kind: 'path'; readonly value: string }
  | { readonly kind: 'pairs'; readonly pairs: readonly ArgumentPairView[] }
  | { readonly kind: 'list'; readonly items: readonly ArgumentView[] }
  /** Python's `None`, of a parameter that takes it as a value of its own. */
  | { readonly kind: 'pythonNone' };

/**
 * One step of the document: its name, and the call it makes. A step that groups, such as one of
 * `group_by`, holds the calls on the group by that follow that call as its `methods`, as an expression holds its
 * methods: at most one `having`, then the call that finishes the grouping. A step that does not
 * group has none. A location in one of those calls begins with a `method` segment.
 */
export interface DocumentStepView {
  readonly id: string;
  readonly call: CallView;
  readonly methods: readonly CallView[];
}

/** What a query starts from where it is not the connected table. Mirrors `StartView` in the host. */
export type StartView =
  /** An empty table. */
  | { readonly kind: 'empty' }
  /** A reader of a file, by its identifier and its call. */
  | { readonly kind: 'reader'; readonly id: string; readonly call: CallView };

/** The writer of a query, by its identifier and its call. Mirrors `WriterView` in the host. */
export interface WriterView {
  readonly id: string;
  readonly call: CallView;
}

/** The start of a query, its steps, in the order they run, and its writer. */
export interface DocumentView {
  /** The start of the query, or `null` where it starts from the connected table. */
  readonly start: StartView | null;
  readonly steps: readonly DocumentStepView[];
  /** The writer of the query, or `null` where it ends in none. */
  readonly writer: WriterView | null;
}

/**
 * What a window needs to draw the node's steps: the document the host holds, the revision it is
 * at, the graph revision its report was made at, and what running it reported. Mirrors `DocumentStateView` in
 * crates/dageist-tauri/src/document.rs.
 */
export interface DocumentStateView {
  /** Goes up by one with each edit, from the milliseconds since the Unix epoch when the host started. An edit carries the revision it was made against. */
  readonly revision: number;
  /** The revision of the graph whose inputs the report was made from. A report made at an older one than a window has seen is not drawn. */
  readonly graphRevision: number;
  readonly document: DocumentView;
  readonly run: RunView;
}

/** What a value is, by the engine's word for it. Mirrors `ValueKind` in the engine. */
export const VALUE_KINDS = [
  'expression',
  'columns',
  'field',
  'integer',
  'float',
  'string',
  'boolean',
  'choice',
  'dtype',
  'duration',
  'pattern',
  'timeZone',
  'table',
  'path',
  'pairs',
  'list',
  'pythonNone',
] as const;

/** What an argument is, in the words of a refusal. */
export type ValueKindView = (typeof VALUE_KINDS)[number];

/**
 * The kinds of thing a location can name, other than an argument. Mirrors `Thing` in the engine.
 */
export const THING_KINDS = [
  'step',
  'start',
  'writer',
  'call',
  'parameter',
  'item',
  'key',
  'pairValue',
  'root',
  'method',
  'expressionWithoutCall',
  'value',
] as const;

/** What a location names, for a refusal that says what was there. */
export type ThingView =
  | {
      readonly kind: Exclude<(typeof THING_KINDS)[number], 'value'>;
    }
  /** An argument of this kind. */
  | { readonly kind: 'value'; readonly of: ValueKindView };

/** What an edit needs the location to name. Mirrors `Wanted` in the engine. */
export const WANTED = [
  'call',
  'argument',
  'parameter',
  'item',
  'pairPart',
  'method',
  'groupCall',
  'expression',
  'list',
  'pairs',
  'partOfStep',
] as const;

/** What an edit needs the location it is made at to name. */
export type WantedView = (typeof WANTED)[number];

/** The kinds of reason the engine has for refusing an edit. Mirrors `EditProblem` in the engine. */
export const PROBLEM_KINDS = [
  'noStep',
  'stepChanged',
  'absent',
  'doesNotFit',
  'wrongLocation',
  'notPerItem',
  'noDefault',
  'outOfBounds',
  'unknownEntry',
  'notAStep',
  'takesNoExpression',
  'notAGroup',
  'notACondition',
  'cannotAdd',
  'needsValue',
  'refused',
] as const;

/** Why the engine refused an edit. */
export type ProblemView =
  /** The location names a step the document does not have. */
  | { readonly kind: 'noStep'; readonly steps: number }
  /** The location names a step by an identifier the step at its index does not have. */
  | { readonly kind: 'stepChanged'; readonly found: string }
  /** Nothing is at the location. */
  | { readonly kind: 'absent' }
  /** What is there has no such part. */
  | { readonly kind: 'doesNotFit'; readonly found: ThingView }
  /** The location names another kind of thing than the edit needs. */
  | { readonly kind: 'wrongLocation'; readonly needs: WantedView; readonly found: ThingView }
  /** The parameter holds no value for each item of another. */
  | { readonly kind: 'notPerItem' }
  /** The parameter has no default for the items it has no value for. */
  | { readonly kind: 'noDefault' }
  /** An index out of bounds. */
  | { readonly kind: 'outOfBounds'; readonly index: number; readonly length: number }
  /** An entry the catalogue lacks. */
  | { readonly kind: 'unknownEntry'; readonly entry: string }
  /** An entry that adds no step. */
  | { readonly kind: 'notAStep'; readonly entry: string }
  /** A function that takes no expression an expression could be the first value of. */
  | { readonly kind: 'takesNoExpression'; readonly entry: string }
  /**
   * An entry or an expression that is no group of conditions; `entry` is `null` for one whose root
   * is not a call.
   */
  | { readonly kind: 'notAGroup'; readonly entry: string | null }
  /** An expression whose root is not `when`, as a condition's is. */
  | { readonly kind: 'notACondition'; readonly entry: string | null }
  /** An option that Polars refuses every other word of, for this reason. */
  | { readonly kind: 'cannotAdd'; readonly reason: string }
  /** An option whose first value is none a document holds: it needs its value. */
  | { readonly kind: 'needsValue'; readonly parameter: string }
  /** The model refuses the result, for this reason. */
  | { readonly kind: 'refused'; readonly reason: string };

/**
 * What a list of edits came to. Mirrors `EditAnswerView` in crates/dageist-tauri/src/document.rs.
 */
export type EditAnswerView =
  /** Every edit of the list was made: the document as it is now, at its new revision. */
  | ({ readonly status: 'edited' } & DocumentStateView)
  /** The engine refused one edit of the list, here, for this reason. Nothing of the list was made: the document is as it was. */
  | {
      readonly status: 'refused';
      /** The revision the document stays at. */
      readonly revision: number;
      /** Which edit of the list was refused, counting from zero. */
      readonly index: number;
      readonly location: LocationView;
      readonly problem: ProblemView;
      /** The engine's words for the refusal. */
      readonly message: string;
    };

/**
 * A numeric, string, Boolean or list literal that an expression is made of, as an edit sends it. A
 * list holds items that are none of them a list.
 */
export type LiteralRequest =
  | { readonly kind: 'integer'; readonly value: number }
  | { readonly kind: 'float'; readonly value: number }
  | { readonly kind: 'string'; readonly value: string }
  | { readonly kind: 'boolean'; readonly value: boolean }
  | { readonly kind: 'list'; readonly items: readonly LiteralRequest[] };

/** An expression of one word, which an edit puts at a location. */
export type ExpressionRequest =
  | { readonly kind: 'hole' }
  | { readonly kind: 'column'; readonly name: string }
  | { readonly kind: 'input'; readonly name: string }
  | { readonly kind: 'literal'; readonly literal: LiteralRequest };

/** The root of an expression, for an edit that changes only the root. */
export type RootRequest =
  | { readonly kind: 'hole' }
  | { readonly kind: 'input'; readonly name: string }
  | { readonly kind: 'column'; readonly name: string }
  | { readonly kind: 'literal'; readonly literal: LiteralRequest };

/**
 * An argument an edit gives a parameter. Its kind is the kind of the parameter it is for, as the
 * catalogue gives it; the model refuses an argument of another kind.
 */
export type ValueRequest =
  | { readonly kind: 'expression'; readonly expression: ExpressionRequest }
  | { readonly kind: 'columns'; readonly names: readonly string[] }
  | { readonly kind: 'field'; readonly name: string }
  | { readonly kind: 'integer'; readonly value: number }
  | { readonly kind: 'float'; readonly value: number }
  | { readonly kind: 'string'; readonly value: string }
  | { readonly kind: 'boolean'; readonly value: boolean | null }
  | { readonly kind: 'choice'; readonly word: string }
  | { readonly kind: 'dtype'; readonly dtype: DtypeView }
  | { readonly kind: 'duration'; readonly value: string }
  | { readonly kind: 'pattern'; readonly value: string }
  | { readonly kind: 'timeZone'; readonly zone: string | null }
  | { readonly kind: 'table'; readonly name: string }
  | { readonly kind: 'path'; readonly value: string }
  | {
      readonly kind: 'pairs';
      readonly pairs: ReadonlyArray<{ readonly key: ValueRequest; readonly value: ValueRequest }>;
    }
  | { readonly kind: 'list'; readonly items: readonly ValueRequest[] }
  | { readonly kind: 'pythonNone' };

/** The table a new step is added on, and the tables it can bring in. */
export interface FrameRequest {
  readonly columns: readonly string[];
  readonly tables: readonly string[];
}

/**
 * One edit of the document, which the engine makes. The locations are those the report gives.
 * Mirrors `EditRequest` in crates/dageist-tauri/src/document.rs.
 */
export type EditRequest =
  | {
      readonly kind: 'addStep';
      readonly at: number;
      readonly entry: string;
      readonly frame: FrameRequest;
    }
  | {
      readonly kind: 'swapStep';
      readonly step: EditLocation;
      readonly entry: string;
      readonly frame: FrameRequest;
    }
  | { readonly kind: 'removeStep'; readonly step: EditLocation }
  | { readonly kind: 'moveStep'; readonly step: EditLocation; readonly to: number }
  | { readonly kind: 'setArgument'; readonly location: EditLocation; readonly value: ValueRequest }
  | { readonly kind: 'clearArgument'; readonly location: EditLocation }
  | { readonly kind: 'addOption'; readonly call: EditLocation; readonly parameter: string }
  | {
      readonly kind: 'setForItem';
      readonly call: EditLocation;
      readonly parameter: string;
      readonly item: number;
      readonly value: ValueRequest;
    }
  | {
      readonly kind: 'insertItem';
      readonly list: EditLocation;
      readonly at: number;
      readonly item: ValueRequest;
    }
  | { readonly kind: 'removeItem'; readonly item: EditLocation }
  /** The item at `item` moved to the position `to` among the items of its list. */
  | { readonly kind: 'moveItem'; readonly item: EditLocation; readonly to: number }
  | { readonly kind: 'insertPredicate'; readonly list: EditLocation; readonly at: number }
  /** A new group of the function `entry`, holding one test, put into the list of conditions at `list`. */
  | {
      readonly kind: 'insertGroup';
      readonly list: EditLocation;
      readonly at: number;
      readonly entry: string;
    }
  /** Every test of the list of conditions at `list` made the tests of one group of the function `entry`. */
  | { readonly kind: 'groupItems'; readonly list: EditLocation; readonly entry: string }
  /** The group at `item` taken apart into the list of conditions it stands in. */
  | { readonly kind: 'ungroupItem'; readonly item: EditLocation }
  /** The group at `group` made a group of the function `entry`, with the tests it held. */
  | { readonly kind: 'swapGroup'; readonly group: EditLocation; readonly entry: string }
  /** A further case put into the condition at `condition`, as the `at`th after the first, before its `otherwise`. */
  | { readonly kind: 'insertCase'; readonly condition: EditLocation; readonly at: number }
  /** The `at`th further case of the condition at `condition` taken away. */
  | { readonly kind: 'removeCase'; readonly condition: EditLocation; readonly at: number }
  | {
      readonly kind: 'insertPair';
      readonly pairs: EditLocation;
      readonly at: number;
      readonly key: ValueRequest;
      readonly value: ValueRequest;
    }
  | { readonly kind: 'removePair'; readonly pair: EditLocation }
  /** The entry of pairs whose key or value is at `entry` moved to the position `to`. */
  | { readonly kind: 'movePair'; readonly pair: EditLocation; readonly to: number }
  | { readonly kind: 'setRoot'; readonly expression: EditLocation; readonly root: RootRequest }
  | { readonly kind: 'setRootFunction'; readonly expression: EditLocation; readonly entry: string }
  /**
   * The expression up to and including the method at `location`, or its root where `location`
   * is that, made the first value of the function `entry`, which is the root of the expression
   * instead; the methods after `location` follow it.
   */
  | { readonly kind: 'wrapExpression'; readonly location: EditLocation; readonly entry: string }
  | {
      readonly kind: 'insertMethod';
      readonly expression: EditLocation;
      readonly at: number;
      readonly entry: string;
      readonly insertionPoint: InsertionPointRequest | null;
    }
  | {
      readonly kind: 'swapMethod';
      readonly method: EditLocation;
      readonly entry: string;
      readonly insertionPoint: InsertionPointRequest | null;
    }
  | { readonly kind: 'removeMethod'; readonly method: EditLocation }
  | { readonly kind: 'moveMethod'; readonly method: EditLocation; readonly to: number }
  /** A call of a group by, such as `having`, put into a step that groups, as the `at`th after the call that groups. */
  | {
      readonly kind: 'insertGroupCall';
      readonly step: EditLocation;
      readonly at: number;
      readonly entry: string;
    }
  /** A call after the call that groups made a call of another entry. */
  | { readonly kind: 'swapGroupCall'; readonly call: EditLocation; readonly entry: string }
  /** A call after the call that groups taken away. */
  | { readonly kind: 'removeGroupCall'; readonly call: EditLocation };

/**
 * Where a call would stand, as a request names it: the named positions that hold
 * the expression, outermost first, and what it has so far. The engine works
 * out the context from the positions. A walk's `InsertionPointView` is the same
 * position, whose context is its outer position and the nested one if it has one.
 */
export interface InsertionPointRequest {
  readonly contextPositions: readonly ContextPositionView[];
  readonly after: AfterView;
  readonly scalarAtSchemaResolution: boolean;
}

/**
 * A numeric, string, Boolean or list literal the engine parses from what is typed, as a step
 * document writes it, with the words the engine shows it as: an integer as its digits, a float as
 * Python writes it, a string as it is, which the view draws between quotation marks of its own, a
 * Boolean as `True` or `False`, and a list in square brackets with its strings quoted. A list holds
 * the literals of its items, none of which is a list. Mirrors `LiteralView` in
 * crates/dageist-tauri/src/offers.rs.
 */
export type LiteralView =
  | { readonly kind: 'integer'; readonly value: number; readonly shown: string }
  | { readonly kind: 'float'; readonly value: number; readonly shown: string }
  | { readonly kind: 'string'; readonly value: string; readonly shown: string }
  | { readonly kind: 'boolean'; readonly value: boolean; readonly shown: string }
  | { readonly kind: 'list'; readonly items: readonly LiteralView[]; readonly shown: string };

/**
 * A value a list holds, which may be picked for a slot: the short name of the dtype of a column or
 * an input. What is typed is parsed by the engine instead, which `readLiteral` asks.
 */
export type CandidateRequest =
  | { readonly kind: 'column'; readonly dtype: string }
  | { readonly kind: 'input'; readonly dtype: string; readonly list: boolean };

/** The argument a candidate would be given: a parameter of a method at an insertion point. */
export interface ArgumentRequest {
  /** The method, by the identifier the catalogue gives it. */
  readonly entry: string;
  /** The parameter, by Python's name. */
  readonly parameter: string;
  /** The insertion point of the method. */
  readonly insertionPoint: InsertionPointRequest;
}

/** Which candidates are asked about, and where they would be given. */
export interface FitsRequest {
  /**
   * The positions that hold the expression whose root a candidate would be, or `null` when it is
   * only an argument.
   */
  readonly rootContextPositions: readonly ContextPositionView[] | null;
  /** The argument a candidate would be given, or `null` when it is only a root. */
  readonly argument: ArgumentRequest | null;
  readonly candidates: readonly CandidateRequest[];
}

/**
 * What a string is typed into, as the catalogue writes the kind of a parameter that takes a
 * literal: an expression, a literal of a type, a duration, a pattern, a time zone or a path. The
 * engine parses the string as that slot takes it.
 */
export type LiteralTargetKind =
  | { readonly kind: 'expression' }
  | { readonly kind: 'value'; readonly type: ValueTypeView }
  | { readonly kind: 'duration' }
  | { readonly kind: 'pattern' }
  | { readonly kind: 'timeZone' }
  | { readonly kind: 'path' };

/**
 * A string typed into a literal target, to be parsed by the engine. `rootContextPositions` and `argument` name the
 * target, as for `FitsRequest`, and the engine says what the tables
 * allow of each parsing there; where neither is given, the string is only parsed.
 */
export interface LiteralTargetRequest {
  readonly text: string;
  readonly target: LiteralTargetKind;
  readonly rootContextPositions: readonly ContextPositionView[] | null;
  readonly argument: ArgumentRequest | null;
}

/** An option of an entry that is already chosen. */
export interface ChosenOption {
  /** The parameter, by Python's name. */
  readonly parameter: string;
  /** The word as the option table writes it: `true`, `false`, `unset`, or the word of a choice. */
  readonly word: string;
}

/** What a method is given for its first parameter when it is added, where the tables allow Polars' default there. */
export interface DefaultArgumentView {
  readonly parameter: string;
  readonly literal: LiteralView;
}

/**
 * An entry and whether it may stand at a position. Mirrors `EntryOfferView` in
 * crates/dageist-tauri/src/offers.rs.
 */
export interface EntryOfferView {
  /** The identifier the catalogue gives the entry. */
  readonly entry: string;
  readonly verdict: VerdictView;
  /** What a method that may stand is given when it is added, or `null`. */
  readonly argument: DefaultArgumentView | null;
  /**
   * The first parameter a method that may stand is added without giving, which then holds what
   * Polars gives it when it is not given, or `null`. The method is complete as it is added.
   */
  readonly leftOut: string | null;
  /**
   * The parameters a method that may stand is added with as parameters to give, besides its argument:
   * those a step must give and Polars gives no default, such as a pattern. They are options the
   * method is added with already set to what is still to be given.
   */
  readonly unsetParameters: readonly string[];
}

/**
 * Every call, offered or refused at an insertion point. Mirrors `OffersView`
 * in crates/dageist-tauri/src/offers.rs.
 */
export interface OffersView {
  /** The position that was asked about, as the engine took it. */
  readonly insertionPoint: InsertionPointView;
  /** One for each entry, ordered by identifier. */
  readonly entries: readonly EntryOfferView[];
}

/**
 * A function and whether it may hold, as its first value, the expression that has come to a
 * position.
 */
export interface WrapOfferView {
  readonly entry: string;
  readonly verdict: VerdictView;
}

/**
 * Every root function of an expression, offered or refused as the one that holds an expression.
 * Mirrors `WrapsView` in crates/dageist-tauri/src/offers.rs.
 */
export interface WrapsView {
  /** The position of the expression so far, as the engine took it. */
  readonly insertionPoint: InsertionPointView;
  /** One for each root function of an expression, ordered by identifier. */
  readonly entries: readonly WrapOfferView[];
}

/** What the tables say of a candidate in a slot. */
export type FitView =
  /** The candidate has this class of dtype, and the tables judged it. */
  | { readonly kind: 'judged'; readonly dtype: string; readonly verdict: VerdictView }
  /** The candidate has no class of dtype the tables cover. */
  | { readonly kind: 'unjudged'; readonly reason: string };

/** What the tables say of each candidate, in the order they were asked. Mirrors `FitsView` in crates/dageist-tauri/src/offers.rs. */
export interface FitsView {
  readonly fits: readonly FitView[];
}

/** One way a typed string parses. */
export type ReadingView =
  /**
   * The string parses as `literal`, which has the dtype `dtype` where Polars gives it one. `fit` is
   * what the tables say of it in the slot that was asked about, or `null` where none was. The
   * slot judges the literal the document would hold, which is a string where the document holds
   * no date, so a date has the `dtype` `Date` and is judged as the `String` that carries it.
   */
  | {
      readonly kind: 'read';
      readonly literal: LiteralView;
      readonly dtype: string | null;
      readonly fit: FitView | null;
    }
  /** The string is not what it was typed into, for this reason. */
  | { readonly kind: 'unread'; readonly reason: string };

/**
 * How a typed string parses, each way in the order the slot offers it; none for a string that was
 * not typed. Mirrors `ReadingsView` in crates/dageist-tauri/src/offers.rs.
 */
export interface ReadingsView {
  readonly readings: readonly ReadingView[];
}

/** One word an option may be set to, and why Polars refuses it, if it does. */
export interface OptionWordView {
  readonly word: string;
  readonly refusal: RefusalView | null;
}

/** An option of an entry: its default, and the words it may be set to. */
export interface OptionView {
  readonly parameter: string;
  /** The word the option has when it is not set. */
  readonly default: string | null;
  /**
   * The word the option is first set to when it is added: the first that is not the default and
   * that Polars allows beside the options chosen, or `null` where there is none.
   */
  readonly starter: string | null;
  /** Why the option cannot be added, where it has no starter: the refusal that stops it. */
  readonly stuck: RefusalView | null;
  readonly words: readonly OptionWordView[];
}

/**
 * The Boolean options and choices of an entry that have one word. Mirrors
 * `OptionsView` in crates/dageist-tauri/src/offers.rs.
 */
export interface OptionsView {
  readonly options: readonly OptionView[];
}

/** The table a new step works on, and the tables connected to the node. */
export interface StepEntriesRequest {
  /** The names of the columns of the table, in its order. */
  readonly columns: readonly string[];
  /** The names of the connected tables, in the order the first is taken from. */
  readonly tables: readonly string[];
}

/**
 * An entry of the list that adds a step. Mirrors `StepEntryView` in
 * crates/dageist-tauri/src/offers.rs.
 */
export interface StepEntryView {
  /** The identifier the catalogue gives the entry. */
  readonly entry: string;
}

/** Which steps of the list can be added to a table. Mirrors `StepEntriesView` in crates/dageist-tauri/src/offers.rs. */
export interface StepEntriesView {
  /** One for each step that can, ordered by identifier. */
  readonly entries: readonly StepEntryView[];
}

/**
 * What a failed command ended in, mirroring `ErrorKind` in
 * crates/dageist-tauri/src/failure.rs. The view decides on the kind and
 * never on the message, which is for a person to read.
 */
export const ERROR_KINDS = [
  /** The document has no step of the name asked for. */
  'noSuchStep',
  /** A step before the one asked for was refused, so it was not run. */
  'notRun',
  /** The step asked for was refused. */
  'refused',
  /** More was asked for than the window of a command holds. */
  'limit',
  /** The document is at another revision than the one the request was made for. */
  'stale',
  /**
   * The request names an entry or a parameter the catalogue lacks, or a way down to an expression
   * that is at no named position of a step.
   */
  'unknownName',
  /** Anything else. */
  'failed',
  /**
   * The engine stopped, or a handle it held belonged to an engine that ended. Asking again, after
   * the engine is started again, can succeed.
   */
  'engineStopped',
  /**
   * The engine ran out of memory: its worker passed the memory it is launched to stop at, and
   * ended. Asking again, after the engine is started again, can succeed, and the same work can run
   * out of memory again.
   */
  'engineOutOfMemory',
  /**
   * Polars panicked on the command's work. The worker answered with Polars' message and finished,
   * and the next request meets another worker, so there is nothing to start again; the same work
   * panics Polars again.
   */
  'enginePanicked',
  /** The engine cannot be started: it is incompatible with the application. Asking again cannot help. */
  'engineUnavailable',
] as const;

/** What a failed command ended in. */
export type ErrorKind = (typeof ERROR_KINDS)[number];

/** Mirrors `ViewWindow` in crates/dageist-tauri/src/windows.rs. */
export type WindowName = 'steps';

/** Every command the view can send to the host. */
export interface Host {
  /** Asks the core who it is. */
  readonly coreIdentity: () => Promise<IdentityView>;
  /** Fetches the catalogue of operations the step editor offers, with its English words. */
  readonly operationCatalogue: () => Promise<CatalogueView>;
  /** Reports the graph, worked out: every node with its slots, columns and problems. */
  readonly graph: () => Promise<GraphView>;
  /**
   * Starts the engine again after it stopped, and resolves once it is ready. It rejects with
   * `engineStopped` when it stopped again, with `engineOutOfMemory` when it ran out of memory
   * again, and with `engineUnavailable` when it cannot be started.
   */
  readonly retryEngine: () => Promise<void>;
  /**
   * Reads the memory of the machine and of the engine worker, now. It starts no worker and does
   * not wait for a query, so it can be asked again and again at a steady interval.
   */
  readonly engineMemory: () => Promise<MemoryView>;
  /**
   * Makes `edit` on the graph, which must be at `revision`, and reports the edited graph, or why
   * the graph refused the edit. It rejects with `stale` when the graph is at another revision.
   */
  readonly editGraph: (revision: number, edit: GraphEdit) => Promise<GraphEditAnswerView>;
  /**
   * Sets the bounds of the box of `node` on the layout, which must be at `revision`. It rejects with `stale`
   * when the layout is at another revision.
   */
  readonly setNodeBounds: (
    revision: number,
    node: string,
    bounds: BoundsView,
  ) => Promise<LayoutRevisionView>;
  /** Opens the system's file dialog and reports the file chosen, or `null`. */
  readonly chooseFile: (purpose: FilePurpose) => Promise<FileView | null>;
  /** Opens the system's folder dialog and reports the folder chosen, or `null`. */
  readonly chooseFolder: () => Promise<string | null>;
  /**
   * Opens the workspace in `folder` in place of the one the host holds, and reports its graph.
   * Every view of the workspace let go is stale after it.
   */
  readonly openWorkspace: (folder: string) => Promise<GraphView>;
  /**
   * Reports what the transform `node` is connected to: the table its steps begin from, where that
   * is a connected table, and every other input.
   */
  readonly nodeInputs: (node: string) => Promise<NodeView>;
  /**
   * Reports the document of the transform `node`, the revision it is at, and what running it
   * reported.
   */
  readonly nodeDocument: (node: string) => Promise<DocumentStateView>;
  /**
   * Makes `edits` in order on the document of the transform `node`, which must be at `revision`,
   * as one edit: the document is edited whole at one new revision, or the engine refuses the edit
   * at some index of the list and none of them is made. A single edit is a list of one, and a list
   * is never empty. It rejects with `stale` when the document is at another revision.
   */
  readonly editDocument: (
    node: string,
    revision: number,
    edits: readonly EditRequest[],
  ) => Promise<EditAnswerView>;
  /**
   * Gives the rows after the step `step` of the document of the transform `node` at `revision`,
   * at most `limit` of them, as strings. It rejects with `stale` when the document is at another
   * revision, when the step is not in it or was refused, or when `limit` is over what a preview
   * may hold.
   */
  readonly rowsAfterStep: (
    node: string,
    revision: number,
    step: string,
    limit: number,
  ) => Promise<RowsView>;
  /**
   * Asks which calls may be added at `insertionPoint`: every entry,
   * offered or refused, with whether the expression may end there.
   * It rejects with `unknownName` for a position the engine does not know.
   */
  readonly offersAt: (insertionPoint: InsertionPointRequest) => Promise<OffersView>;
  /**
   * Asks which functions may hold, as their first value, the expression that has come to `insertionPoint`:
   * every root function of an expression, offered or refused, with the engine's reason. It
   * rejects with `unknownName` for a position the engine does not know.
   */
  readonly wrapsAt: (insertionPoint: InsertionPointRequest) => Promise<WrapsView>;
  /**
   * Asks which of the candidates fit a slot: as the root of an expression,
   * as the argument of a method, or both. It rejects with `unknownName` for an
   * entry, a parameter or a position the engine does not know.
   */
  readonly candidateFits: (request: FitsRequest) => Promise<FitsView>;
  /**
   * Asks how the engine parses a string typed into a slot: as an integer or a float, a date, a duration or a
   * string, as the slot takes it, with the literal and the dtype each parsing has or why the string
   * is not that. It rejects with `unknownName` for an entry, a parameter or a position the engine
   * does not know.
   */
  readonly readLiteral: (request: LiteralTargetRequest) => Promise<ReadingsView>;
  /**
   * Asks what the Boolean options and choices of the entry `entry` that have one
   * word may be set to, beside the options already `chosen`. A list, as `week_mask`
   * is, has no one word and is not in the answer. It rejects with `unknownName` for an
   * entry or a parameter the catalogue lacks.
   */
  readonly optionOffers: (entry: string, chosen: readonly ChosenOption[]) => Promise<OptionsView>;
  /**
   * Asks which entries of the list of steps can be added to a table with the columns and the
   * connected tables of `request`.
   */
  readonly stepEntries: (request: StepEntriesRequest) => Promise<StepEntriesView>;
  /** Opens a working window of `keys` whole keys of the sample table, held in memory. */
  readonly openSampleWorkingWindow: (keys: number) => Promise<TableView>;
  /** Opens the whole sample table where it is stored, without loading it. */
  readonly openSampleResult: () => Promise<TableView>;
  /** Fetches a block of the open table, its cells written as strings. */
  readonly fetchTableBlock: (request: BlockRequest) => Promise<BlockView>;
  /** Opens the window called `name`, or brings it forward when it is already open. */
  readonly openWindow: (name: WindowName) => Promise<void>;
  /**
   * Sends `message` to every other window of the application that listens to
   * `topic`. The window that sends it does not receive it.
   */
  readonly broadcast: (topic: string, message: unknown) => void;
  /**
   * Calls `listener` with every message another window sends on `topic`.
   * Returns a function that stops listening.
   */
  readonly listen: (topic: string, listener: (message: unknown) => void) => () => void;
}
