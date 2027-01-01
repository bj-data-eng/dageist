//! Making a case from entropy: a step document that holds one expression, a root and its
//! methods, in a position of a step, with the nestings the tables cover, and the options its calls
//! are given.
//!
//! Every document is valid as a document: the catalogue allows each call at its insertion point,
//! its arguments are accepted, and the methods of a condition follow one another. What is left to
//! chance is what the tables are about: which dtypes are operands of one operation, which methods
//! follow which, the context of an expression and which options are set together. A call that the
//! tables refuse is as likely to be chosen as one they allow after a few tries that look for one
//! they allow, so that expressions go several methods deep and refusals are covered too.
//!
//! The generator asks [`allowed::offer`] only to steer; the verdict on a case
//! is [`super::predict`]'s, and Polars' is [`super::observe`]'s.

use dageist_catalog::allowed::table::is_of_nested_dtypes;
use dageist_catalog::allowed::{
    Context, ContextPosition as Slot, Inner, Outer, Representative, ResultLength,
};
use dageist_catalog::binning::bin_parameter;
use dageist_catalog::{
    Applies, Body, BodyGives, Counting, Decay, EXPR_ROLLING, Entry, Kind, ListItems,
    ParameterDefault, Shape as ParamShape, ValueType,
};
use dageist_editor::allowed::{
    self, After, Chosen, ConditionState, Fields, InsertionPoint, StructArgument,
    Verdict as OfferVerdict,
};
use dageist_editor::document::{Document, Step};
use dageist_editor::document::{checked_call, checked_expression};
use dageist_engine_contract::DocumentDtype;
use dageist_engine_contract::{Call, Expression, Root, StepId, TimeZonePolicy, Value};
use dageist_fuzz::generation::Entropy;
use dageist_polars_fuzz::entry_of;
use dageist_polars_fuzz::with_questions;

use super::case::{Case, STEP};
use super::frames::{ON_COLUMNS, OTHER, SAME, key_column};
use super::structs::{Field, FieldDtype, Fieldset, Structs};

/// Fewest bytes of entropy a case is made from. A shorter input is discarded,
/// for what it lacks would be read as zeros, the same choice every time.
pub const LEAST_ENTROPY: usize = 96;

/// Draws integers from entropy, each below a count that may be of any size. Past its end, or
/// too near it to hold the bytes a draw needs, it gives zeros, the first choice of everything.
struct Draw<'a> {
    entropy: Entropy<'a>,
}

impl<'a> Draw<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            entropy: Entropy::new(bytes),
        }
    }

    /// An integer below `count`, each as likely as any other. It reads as many bytes as `count`
    /// needs, as one integer, and reads again where that integer is at or above the largest
    /// multiple of `count` that the bytes can hold, since reducing it would give the integers
    /// below the remainder once more than the rest. A count of one or of a power of two that a
    /// byte holds reads one byte and keeps its low bits.
    fn below(&mut self, count: usize) -> usize {
        debug_assert!(count > 0);
        let width = (usize::BITS - (count - 1).leading_zeros())
            .div_ceil(8)
            .max(1) as usize;
        let span = 1_u128 << (8 * width);
        let count = count as u128;
        let limit = span - span % count;
        loop {
            let Ok(bytes) = self.entropy.take(width) else {
                return 0;
            };
            let value = bytes
                .iter()
                .fold(0_u128, |number, byte| number << 8 | u128::from(*byte));
            if value < limit {
                return (value % count) as usize;
            }
        }
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    /// One of `items`, the first more often: the weights say how often.
    fn weighted<T: Copy>(&mut self, items: &[(usize, T)]) -> T {
        let total: usize = items.iter().map(|(weight, _)| weight).sum();
        let mut left = self.below(total);
        for (weight, item) in items {
            if left < *weight {
                return *item;
            }
            left -= weight;
        }
        items[0].1
    }
}

/// The context of the expression under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawnContext {
    Select,
    WithColumns,
    Filter,
    /// `remove`, which holds the predicates of a filter and removes the rows they are true of.
    Remove,
    /// `select_seq`, which holds the expressions of a select.
    SelectSeq,
    /// `with_columns_seq`, which holds the expressions of a with_columns.
    WithColumnsSeq,
    Sort,
    JoinLeft,
    JoinRight,
    /// A join's `on`, which both tables read.
    JoinOn,
    Pivot,
    /// A key of `group_by`, finished by an `agg` given no aggregation.
    GroupKey,
    /// An aggregate of `agg`, in a grouping by the column `k`.
    Aggregate,
    /// A predicate of `having`, in a grouping by the column `k` that an `agg` given no aggregation
    /// finishes.
    Having,
    /// A grouping finished by a shortcut, which aggregates every column that is not a key: the
    /// step itself is what is under test, with the keys and the options it is given.
    Shortcut,
    /// A step that holds no expression: the step itself is what is under test.
    Plain(Plain),
}

/// The steps that are drawn for themselves: they hold values and the names of columns, not
/// expressions, so what is left to chance is the arguments and the dtypes of the table they run
/// on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plain {
    Reverse,
    Head,
    Limit,
    Tail,
    Slice,
    First,
    Last,
    GatherEvery,
    Drop,
    DropNulls,
    DropNans,
    FillNan,
    WithRowIndex,
    Max,
    Min,
    Mean,
    Median,
    Sum,
    Std,
    Var,
    Quantile,
    NullCount,
    Count,
    Shift,
    FillNull,
    Clear,
    Unique,
    Cast,
    Explode,
    Unnest,
    Unpivot,
    Gather,
    SetSorted,
    MergeSorted,
    Update,
    MatchToSchema,
    Interpolate,
    Concat,
    Union,
}

impl Plain {
    const ALL: [Self; 39] = [
        Self::Reverse,
        Self::Head,
        Self::Limit,
        Self::Tail,
        Self::Slice,
        Self::First,
        Self::Last,
        Self::GatherEvery,
        Self::Drop,
        Self::DropNulls,
        Self::DropNans,
        Self::FillNan,
        Self::WithRowIndex,
        Self::Max,
        Self::Min,
        Self::Mean,
        Self::Median,
        Self::Sum,
        Self::Std,
        Self::Var,
        Self::Quantile,
        Self::NullCount,
        Self::Count,
        Self::Shift,
        Self::FillNull,
        Self::Clear,
        Self::Unique,
        Self::Cast,
        Self::Explode,
        Self::Unnest,
        Self::Unpivot,
        Self::Gather,
        Self::SetSorted,
        Self::MergeSorted,
        Self::Update,
        Self::MatchToSchema,
        Self::Interpolate,
        Self::Concat,
        Self::Union,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Reverse => "LazyFrame.reverse",
            Self::Head => "LazyFrame.head",
            Self::Limit => "LazyFrame.limit",
            Self::Tail => "LazyFrame.tail",
            Self::Slice => "LazyFrame.slice",
            Self::First => "LazyFrame.first",
            Self::Last => "LazyFrame.last",
            Self::GatherEvery => "LazyFrame.gather_every",
            Self::Drop => "LazyFrame.drop",
            Self::DropNulls => "LazyFrame.drop_nulls",
            Self::DropNans => "LazyFrame.drop_nans",
            Self::FillNan => "LazyFrame.fill_nan",
            Self::WithRowIndex => "LazyFrame.with_row_index",
            Self::Max => "LazyFrame.max",
            Self::Min => "LazyFrame.min",
            Self::Mean => "LazyFrame.mean",
            Self::Median => "LazyFrame.median",
            Self::Sum => "LazyFrame.sum",
            Self::Std => "LazyFrame.std",
            Self::Var => "LazyFrame.var",
            Self::Quantile => "LazyFrame.quantile",
            Self::NullCount => "LazyFrame.null_count",
            Self::Count => "LazyFrame.count",
            Self::Shift => "LazyFrame.shift",
            Self::FillNull => "LazyFrame.fill_null",
            Self::Clear => "LazyFrame.clear",
            Self::Unique => "LazyFrame.unique",
            Self::Cast => "LazyFrame.cast",
            Self::Explode => "LazyFrame.explode",
            Self::Unnest => "LazyFrame.unnest",
            Self::Unpivot => "LazyFrame.unpivot",
            Self::Gather => "LazyFrame.gather",
            Self::SetSorted => "LazyFrame.set_sorted",
            Self::MergeSorted => "LazyFrame.merge_sorted",
            Self::Update => "LazyFrame.update",
            Self::MatchToSchema => "LazyFrame.match_to_schema",
            Self::Interpolate => "LazyFrame.interpolate",
            Self::Concat => "polars.concat",
            Self::Union => "polars.union",
        }
    }
}

/// The weight of each step that is drawn for itself, beside the hundred and eight that the
/// drawn_contexts of an expression weigh together.
const PLAIN_WEIGHT: usize = 2;

impl DrawnContext {
    /// The drawn_contexts a case is drawn for where no focus names a step: the grouping is drawn
    /// only where `DAGEIST_FUZZ_FOCUS` names `LazyFrame.group_by`, for a campaign without a
    /// focus finds disagreements that the grids and the limits of the grouping do not settle. The
    /// step `set_sorted` is drawn only where a focus names it, as `Expr.set_sorted` is: a
    /// campaign's random rows make its claim false. So is the step `interpolate`, as
    /// `Expr.interpolate` is: Polars panics where it reads the values of such a call of a
    /// `Boolean` or of an array of temporal values as the dtype of its schema, such as beside a
    /// null that stands before a value; whether it does depends on the engine and the count of
    /// threads. A campaign's random rows hold such values.
    const ALL: [(usize, Self); 48] = [
        (22, Self::Select),
        (8, Self::WithColumns),
        (16, Self::Filter),
        (14, Self::Sort),
        (12, Self::JoinLeft),
        (10, Self::JoinRight),
        (8, Self::JoinOn),
        (18, Self::Pivot),
        (PLAIN_WEIGHT, Self::Plain(Plain::Reverse)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Head)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Limit)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Tail)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Slice)),
        (PLAIN_WEIGHT, Self::Plain(Plain::First)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Last)),
        (PLAIN_WEIGHT, Self::Plain(Plain::GatherEvery)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Drop)),
        (PLAIN_WEIGHT, Self::Plain(Plain::DropNulls)),
        (PLAIN_WEIGHT, Self::Plain(Plain::DropNans)),
        (PLAIN_WEIGHT, Self::Plain(Plain::FillNan)),
        (PLAIN_WEIGHT, Self::Plain(Plain::WithRowIndex)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Max)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Min)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Mean)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Median)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Sum)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Std)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Var)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Quantile)),
        (PLAIN_WEIGHT, Self::Plain(Plain::NullCount)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Count)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Shift)),
        (PLAIN_WEIGHT, Self::Plain(Plain::FillNull)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Clear)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Unique)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Cast)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Explode)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Unnest)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Unpivot)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Gather)),
        (PLAIN_WEIGHT, Self::Plain(Plain::MergeSorted)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Update)),
        (PLAIN_WEIGHT, Self::Plain(Plain::MatchToSchema)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Concat)),
        (PLAIN_WEIGHT, Self::Plain(Plain::Union)),
        (PLAIN_WEIGHT, Self::Remove),
        (PLAIN_WEIGHT, Self::SelectSeq),
        (PLAIN_WEIGHT, Self::WithColumnsSeq),
    ];

    fn step(self) -> &'static str {
        match self {
            Self::Plain(plain) => plain.id(),
            Self::Select => "LazyFrame.select",
            Self::WithColumns => "LazyFrame.with_columns",
            Self::Filter => "LazyFrame.filter",
            Self::Remove => "LazyFrame.remove",
            Self::SelectSeq => "LazyFrame.select_seq",
            Self::WithColumnsSeq => "LazyFrame.with_columns_seq",
            Self::Sort => "LazyFrame.sort",
            Self::JoinLeft | Self::JoinRight | Self::JoinOn => "LazyFrame.join",
            Self::Pivot => "LazyFrame.pivot",
            Self::GroupKey | Self::Shortcut => "LazyFrame.group_by",
            Self::Aggregate => "LazyGroupBy.agg",
            Self::Having => "LazyGroupBy.having",
        }
    }

    /// The parameter of the step that holds the expression.
    fn parameter(self) -> &'static str {
        match self {
            Self::Select | Self::WithColumns | Self::SelectSeq | Self::WithColumnsSeq => "exprs",
            Self::Filter | Self::Remove => "predicates",
            Self::Sort => "by",
            Self::JoinLeft => "left_on",
            Self::JoinRight => "right_on",
            Self::JoinOn => "on",
            Self::Pivot => "aggregate_function",
            Self::GroupKey => "by",
            Self::Aggregate => "aggs",
            Self::Having => "predicates",
            Self::Shortcut => unreachable!("a shortcut holds no expression"),
            Self::Plain(plain) => unreachable!("{} holds no expression", plain.id()),
        }
    }

    /// The names of the columns an expression reads here: the left table's,
    /// the other table's for `right_on`, and none for a pivot's group. `on`
    /// reads both tables, which share only `u`; a column of the left table alone
    /// is one the other table lacks, which is Polars' to refuse, and is drawn
    /// for the few cases that check it.
    fn columns(self) -> &'static [&'static str] {
        match self {
            Self::JoinRight => &["ra", "rb", "rf", "rk", "rg", "rh"],
            Self::JoinOn => &["u", "u", "u", "u", "u", "u", "u", "a", "k"],
            Self::Pivot | Self::Shortcut | Self::Plain(_) => &[],
            // The aggregates and the predicates are of the columns the grouping is not by.
            Self::Aggregate | Self::Having => &["a", "b", "f", "g", "h"],
            _ => &["a", "b", "f", "k", "g", "h"],
        }
    }
}

/// What an expression must give in its context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Anything,
    Boolean,
}

/// What an expression has after a call the tables allowed: its dtype class and result length;
/// `None` where they refused the call.
type Next = Option<(Option<Representative>, ResultLength)>;

/// The dtype class of each expression a call was given, by its parameter.
type Operands = Vec<(String, Option<Representative>)>;

/// An expression built, and what the tables say it has.
struct Built {
    expression: Expression,
    class: Option<Representative>,
}

struct Gen<'a> {
    draw: Draw<'a>,
    /// The methods a focused campaign draws more often.
    focus: Option<&'a Focus>,
    receiver: Representative,
    argument: Representative,
    /// The fields of the struct columns `a` and `b` where the case names them.
    structs: Structs,
    context: DrawnContext,
    /// How many more calls may be added.
    budget: usize,
    /// Whether a numeric literal without an explicit dtype may be drawn. It is not among the
    /// values of a condition, whose dtype the tables, measured with one dtype for both values,
    /// cannot say.
    numeric_literals_without_dtype: bool,
    /// What the tables said of the temporal root function that an expression just got: its result
    /// length, or `None` where they refused the call.
    root_shape: Option<Option<ResultLength>>,
    /// The fields of the struct the call just judged gives, where they are known.
    next_fields: Option<Fields>,
    /// What the function that makes a struct, which an expression just began with, was made of.
    made_of: Vec<MadeOf>,
    /// The class of the value the method being drawn follows, where it is known.
    following: Option<Representative>,
}

/// One input of a call that makes a struct of expressions: the name it is written under, its class
/// and, where it is a struct, its fields, as far as the generator knows them.
struct MadeOf {
    name: Option<String>,
    class: Option<Representative>,
    fields: Option<Fields>,
}

fn entry(id: &str) -> &'static Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has no entry {id}"))
}

/// The expression of the literal `value`, as a parameter that takes an expression is given one.
fn literal_of(value: Value) -> Value {
    let literal = checked_expression(
        Root::Call(call("polars.lit", vec![("value", value)])),
        Vec::new(),
    )
    .expect("a literal");
    Value::Expression(literal)
}

/// The expression of the column `name`.
fn column_of(name: &str) -> Value {
    let column = checked_expression(
        Root::Call(call(
            "polars.col",
            vec![("name", Value::Columns(vec![name.to_owned()]))],
        )),
        Vec::new(),
    )
    .expect("a column");
    Value::Expression(column)
}

fn call(id: &str, given: Vec<(&str, Value)>) -> Call {
    checked_call(entry(id), given).unwrap_or_else(|refusal| {
        panic!("the generator built a call of {id} the document refuses: {refusal}")
    })
}

fn column(name: &str) -> Call {
    call(
        "polars.col",
        vec![("name", Value::Columns(vec![name.to_owned()]))],
    )
}

fn dtype_value(class: Representative) -> Option<Value> {
    DocumentDtype::new(class.example_dtype(), TimeZonePolicy::Validate)
        .ok()
        .map(Value::Dtype)
}

/// The integers at the edges of a numeric dtype that the document can write as an integer literal:
/// its lowest and highest value, zero, and for the floats the integers around the limit below which
/// an integer casts to a float exactly, 2^24 and 2^53.
fn edge_integers(class: Representative) -> Vec<i64> {
    match class {
        Representative::Int8 => vec![i64::from(i8::MIN), i64::from(i8::MAX), 0, -1],
        Representative::Int16 => vec![i64::from(i16::MIN), i64::from(i16::MAX), 0, -1],
        Representative::Int32 => vec![i64::from(i32::MIN), i64::from(i32::MAX), 0, -1],
        Representative::Int64 => vec![i64::MIN, i64::MAX, 0, -1],
        Representative::UInt8 => vec![0, i64::from(u8::MAX)],
        Representative::UInt16 => vec![0, i64::from(u16::MAX)],
        Representative::UInt32 => vec![0, i64::from(u32::MAX)],
        Representative::UInt64 => vec![0, i64::MAX],
        Representative::Int128 => vec![i64::MIN, i64::MAX, 0, -1],
        Representative::UInt128 => vec![0, i64::MAX],
        Representative::Float16 => vec![2048, 2049, 65_504, 0, -1],
        Representative::Float32 => vec![1 << 24, (1 << 24) + 1, 1 << 53, 0, -1],
        Representative::Float64 => vec![1 << 53, (1 << 53) + 1, (1 << 24) + 1, 0, -1],
        _ => vec![0, 1],
    }
}

/// The integers one past the edges of a numeric dtype, which no value of the dtype is: the step
/// engine casts a literal's value to its dtype strictly, so a document that writes one is refused
/// when the step is built.
fn out_of_bounds_integers(class: Representative) -> Vec<i64> {
    match class {
        Representative::Int8 => vec![i64::from(i8::MIN) - 1, i64::from(i8::MAX) + 1],
        Representative::Int16 => vec![i64::from(i16::MIN) - 1, i64::from(i16::MAX) + 1],
        Representative::Int32 => vec![i64::from(i32::MIN) - 1, i64::from(i32::MAX) + 1],
        Representative::UInt8 => vec![-1, i64::from(u8::MAX) + 1],
        Representative::UInt16 => vec![-1, i64::from(u16::MAX) + 1],
        Representative::UInt32 => vec![-1, i64::from(u32::MAX) + 1],
        Representative::UInt64 | Representative::UInt128 => vec![-1],
        Representative::Float16 => vec![65_520, 70_000],
        _ => vec![300],
    }
}

/// The classes a document can hold as a dtype, which a literal may be given.
fn literal_classes() -> Vec<Representative> {
    Representative::MEASURED
        .into_iter()
        .filter(|class| DocumentDtype::new(class.example_dtype(), TimeZonePolicy::Validate).is_ok())
        .collect()
}

/// How many cases in a hundred write the value of a literal of a dtype at an edge or as another
/// value type than its dtype, where a case has one.
const EDGE_PERCENT: usize = 25;

/// How many of the first of the [`NUMBERED`] classes are numeric.
const NUMERIC_CLASSES: usize = 13;

/// The classes the integer 1 is cast to as a literal, the numeric dtypes first.
const NUMBERED: [Representative; 20] = [
    Representative::Int8,
    Representative::Int16,
    Representative::Int32,
    Representative::Int64,
    Representative::UInt8,
    Representative::UInt16,
    Representative::UInt32,
    Representative::UInt64,
    Representative::Float32,
    Representative::Float64,
    Representative::Float16,
    Representative::Int128,
    Representative::UInt128,
    Representative::Boolean,
    Representative::String,
    Representative::Date,
    Representative::Datetime,
    Representative::DatetimeZoned,
    Representative::Duration,
    Representative::Time,
];

/// The methods of an expression, which the generator draws an expression's methods from.
fn methods() -> Vec<&'static Entry> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
        .collect()
}

/// Whether a method gives a count of values that the data or the arguments decide, or a function a
/// range for each row, which a campaign draws only where a focus names it. Such a result length is
/// the first of several that the catalogue gains. The campaigns that check them are not a gate of
/// the engine's tests until all of them exist. [`Counting`](dageist_catalog::Counting) says which
/// methods, and `is_in`, whose count follows the dtype of the values it is given, is one too, and
/// so is `implode`, which gives a list of the values that a campaign not focused on lists does not
/// follow. `set_sorted` is one too: Polars checks no claim of an order, and what a call after it
/// does of rows that the claim is false of is the data's, which a campaign's random rows make
/// false, so that some calls panic where a build asserts the claim and a key of a rolling method
/// slices past its window; the grids of `set_sorted` cross each such call on rows the claim is true
/// of and false of. `exclude` is one as well: it follows a selection of columns alone, which the
/// grids of the selections cross. `json_decode` is one too: the strings of a campaign's rows hold
/// no JSON value of most dtypes, so that the rows refuse nearly every case, and Polars joins the
/// strings before it reads them; the grids of `json_decode` cross it on strings of their own.
/// `item` is one as well: the rows of a campaign decide whether it follows one value, and three
/// rows are not one, so that the rows refuse nearly every case; the grids of `item` cross it on
/// tables of each count. `list.item` is held back with the other methods of nested dtypes.
/// `interpolate` is one too: the rows, the engine and the count of threads decide whether Polars
/// panics, such as on a `Boolean` with a null that stands before a value, which a campaign's rows
/// hold; the grids of `interpolate` cross it on each kind of rows.
/// So is `interpolate_by`: Polars refuses a null in its key where the values hold one, which a
/// campaign's rows do; the grids of `interpolate_by` cross it on each kind of rows.
fn is_held_back(entry: &Entry) -> bool {
    dageist_catalog::Counting::of(entry, &[]).is_some()
        || is_a_range_for_each_row(entry.id().as_str())
        || matches!(
            entry.id().as_str(),
            "Expr.is_in"
                | "Expr.implode"
                | "Expr.set_sorted"
                | "Expr.exclude"
                | "Expr.str.json_decode"
                | "Expr.item"
                | "Expr.interpolate"
                | "Expr.interpolate_by"
        )
        || is_of_nested_dtypes(entry.id().as_str())
        || makes_or_reads_structs(entry)
}

/// Whether a function gives a range for each row, whose size the rows decide. A campaign draws it
/// only where its focus names it, as it does the functions of one range.
fn is_a_range_for_each_row(id: &str) -> bool {
    matches!(
        id,
        "polars.date_ranges"
            | "polars.datetime_ranges"
            | "polars.int_ranges"
            | "polars.linear_spaces"
            | "polars.time_ranges"
    )
}

/// Whether a call reads, names or makes a struct: the methods of the `struct` namespace, the calls
/// that give a struct of what they are given, `value_counts` and `rle`, and `to_physical`, which
/// gives a struct the dtypes its fields are stored as. A campaign draws them only where a
/// focus names them: what they say depends on the fields of a struct, which the walk carries, and
/// the campaigns that check them are those that focus on them.
fn makes_or_reads_structs(entry: &Entry) -> bool {
    let id = entry.id().as_str();
    id.starts_with("Expr.struct.")
        || matches!(
            id,
            "Expr.value_counts"
                | "Expr.rle"
                | "Expr.to_physical"
                | "Expr.str.split_exact"
                | "Expr.str.splitn"
                | "polars.struct"
                | "polars.field"
                | "Expr.name.prefix_fields"
                | "Expr.name.suffix_fields"
        )
}

/// The classes a column under test may have: the measured ones, and where the focus holds a method
/// of lists or arrays, the lists and arrays of every inner dtype too. Where it holds a method that
/// reads, names or makes a struct, the struct is among them often: twice as often as every other
/// class together where the method reads one, and twice as often as another class where it does
/// not.
fn receivers(focus: Option<&Focus>) -> Vec<Representative> {
    let mut classes = if focus.is_some_and(|focus| {
        focus
            .methods
            .iter()
            .any(|entry| is_of_nested_dtypes(entry.id().as_str()))
    }) {
        Representative::ALL
            .into_iter()
            .filter(|class| class.is_nested())
            .collect()
    } else {
        Representative::MEASURED.to_vec()
    };
    if focus.is_some_and(Focus::is_on_structs) {
        let own = classes.len();
        let copies = if focus.is_some_and(Focus::is_on_reading_structs) {
            2 * own
        } else {
            2
        };
        // The nested classes hold no struct: a focus on both gives the struct an entry of its own.
        classes.retain(|class| *class != Representative::Struct);
        classes.extend(std::iter::repeat_n(Representative::Struct, copies));
    }
    classes
}

/// The classes the column `b` may have, which stands for an argument: the measured ones, with the
/// struct among them more often where the focus is on structs, for a struct is made of columns and
/// is what a column that is one is read by.
fn arguments(focus: Option<&Focus>) -> Vec<Representative> {
    let mut classes = Representative::MEASURED.to_vec();
    if focus.is_some_and(Focus::is_on_structs) {
        classes.extend(std::iter::repeat_n(Representative::Struct, 12));
    }
    classes
}

/// The functions that take expressions and can be the root of an expression, beside a column, a
/// literal, `element` and a condition: the ones that make a `Date`, a `Time`, a `Datetime`, a
/// `Duration` or a range of them.
fn root_functions() -> Vec<&'static Entry> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| {
            entry.applies() == Applies::Function
                && entry
                    .parameters()
                    .iter()
                    .any(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
        })
        .collect()
}

/// The name of a root function as Polars gives it, which is its identifier
/// without `polars.`: `date_range`.
fn root_output_name(entry: &Entry) -> &str {
    let id = entry.id().as_str();
    id.strip_prefix("polars.").unwrap_or(id)
}

/// The name of a method as Polars gives it, which is its identifier without `Expr.`:
/// `dt.replace`.
fn method_name(entry: &Entry) -> &str {
    let id = entry.id().as_str();
    id.strip_prefix("Expr.").unwrap_or(id)
}

/// How often, in a hundred, a focused campaign puts back a method out of its focus for one in it.
const FOCUS_PERCENT: usize = 25;

/// How often, in a hundred, a campaign focused on steps draws one of them for the case.
const FOCUS_STEP_PERCENT: usize = 60;

/// The steps drawn for themselves that the catalogue holds, which are all of [`Plain::ALL`] once
/// the catalogue holds each, and the ones before a step is catalogued, so that the generator stands
/// at a commit that has not catalogued a step it knows.
fn plains() -> Vec<Plain> {
    Plain::ALL
        .into_iter()
        .filter(|plain| dageist_catalog::entry(plain.id()).is_some())
        .collect()
}

/// The drawn_contexts a case is drawn for, of the steps the catalogue holds, as [`plains`] keeps
/// them.
fn drawn_contexts() -> Vec<(usize, DrawnContext)> {
    DrawnContext::ALL
        .into_iter()
        .filter(|(_, context)| match context {
            DrawnContext::Plain(plain) => dageist_catalog::entry(plain.id()).is_some(),
            _ => true,
        })
        .collect()
}

/// The steps a case may be drawn for, which a focus names by their identifiers: the steps that hold
/// no expression, which `LazyFrame.` names together, the pivot, whose aggregate has the values
/// of a group as its root, and the grouping, whose keys, aggregates and predicates are expressions
/// and whose shortcuts are steps of their own: each of the two is named by its own identifier
/// alone. No campaign draws `LazyFrame.rolling` or `LazyFrame.group_by_dynamic`: the generator
/// draws no `index_column` and no window duration for them, and the grids of the window groupings
/// cross the two steps.
fn focus_steps() -> Vec<&'static Entry> {
    plains()
        .iter()
        .map(|plain| entry(plain.id()))
        .chain([
            entry(DrawnContext::Pivot.step()),
            entry(DrawnContext::GroupKey.step()),
        ])
        .collect()
}

/// The methods of an expression and the root functions that a campaign focuses on. Where an
/// expression draws a method that is not one of them, it draws one that is, one time in four, as it
/// does where it draws a root, and the rest of the case is drawn as without a focus. A focus
/// on every method changes nothing. The target draws again a case that holds none of them.
#[derive(Debug, Clone)]
pub struct Focus {
    /// In the catalogue's order, each once.
    methods: Vec<&'static Entry>,
    /// The steps that are drawn for themselves and the pivot, in the order of [`focus_steps`],
    /// each once.
    steps: Vec<&'static Entry>,
    /// The root functions, in the catalogue's order, each once.
    roots: Vec<&'static Entry>,
}

impl Focus {
    /// The focus that the string `text` names: methods, root functions and steps, separated by
    /// commas, each by its name, `dt.replace` or `date_range`, or by the catalogue's identifier,
    /// `Expr.dt.replace` or `polars.date_range`; a name that ends in a dot, `dt.`, names every
    /// method whose name it begins. A step that is drawn for itself is named by its identifier,
    /// `LazyFrame.head`, or by `LazyFrame.` for all of them, as a method of a table has the name of
    /// a method of an expression; the pivot, whose aggregate has the values of a group as its root,
    /// is named by `LazyFrame.pivot` alone. A string that names nothing is no focus.
    ///
    /// # Errors
    ///
    /// Where a name is of no method of an expression, of no function that makes a temporal value
    /// and of no step that is drawn for itself in the catalogue, it says which.
    pub fn parse(text: &str) -> Result<Option<Self>, String> {
        let methods = methods();
        let roots = root_functions();
        let steps = focus_steps();
        let mut chosen: Vec<&'static Entry> = Vec::new();
        for name in text
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            let short = name.strip_prefix("Expr.").unwrap_or(name);
            let mut named: Vec<&'static Entry> = methods
                .iter()
                .copied()
                .filter(|entry| {
                    if short.ends_with('.') {
                        method_name(entry).starts_with(short)
                    } else {
                        method_name(entry) == short
                    }
                })
                .collect();
            let function = name.strip_prefix("polars.").unwrap_or(name);
            named.extend(
                roots.iter().copied().filter(|entry| {
                    !function.ends_with('.') && root_output_name(entry) == function
                }),
            );
            named.extend(steps.iter().copied().filter(|entry| {
                let id = entry.id().as_str();
                if name == "LazyFrame." {
                    id != DrawnContext::Pivot.step() && id != DrawnContext::GroupKey.step()
                } else {
                    id == name
                }
            }));
            if named.is_empty() {
                return Err(format!(
                    "DAGEIST_FUZZ_FOCUS names `{name}`, which is no method of an expression, no \
                     function that makes a datetime and no step in the catalogue: name a method as \
                     `dt.replace`, the methods of a namespace as `dt.`, a function as \
                     `date_range` and a step as `LazyFrame.head`"
                ));
            }
            chosen.extend(named);
        }
        if chosen.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            methods: methods
                .into_iter()
                .filter(|entry| chosen.iter().any(|named| named.id() == entry.id()))
                .collect(),
            steps: steps
                .into_iter()
                .filter(|entry| chosen.iter().any(|named| named.id() == entry.id()))
                .collect(),
            roots: roots
                .into_iter()
                .filter(|entry| chosen.iter().any(|named| named.id() == entry.id()))
                .collect(),
        }))
    }

    /// The names of the methods and the functions in focus, separated by commas.
    pub fn names(&self) -> String {
        self.methods
            .iter()
            .map(|entry| method_name(entry))
            .chain(self.roots.iter().map(|entry| root_output_name(entry)))
            .chain(self.steps.iter().map(|entry| entry.id().as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Whether the focus names a call that reads, names or makes a struct: the case then has struct
    /// columns of fields of their own.
    fn is_on_structs(&self) -> bool {
        self.methods
            .iter()
            .chain(&self.roots)
            .any(|entry| makes_or_reads_structs(entry))
    }

    /// Whether the focus names a method of the `struct` namespace, which reads a struct.
    fn is_on_reading_structs(&self) -> bool {
        self.methods
            .iter()
            .any(|entry| entry.id().as_str().starts_with("Expr.struct."))
    }

    fn holds(&self, entry: &Entry) -> bool {
        self.methods
            .iter()
            .chain(&self.roots)
            .chain(&self.steps)
            .any(|held| held.id() == entry.id())
    }

    /// Whether `document` calls a method in focus anywhere: in a step, an expression or what a call
    /// is given.
    pub fn is_held_by(&self, document: &Document) -> bool {
        document
            .steps()
            .iter()
            .any(|step| step.calls().any(|call| self.is_in_call(call)))
    }

    fn is_in_call(&self, call: &Call) -> bool {
        self.holds(entry_of(call))
            || call
                .arguments()
                .iter()
                .any(|given| self.is_in_value(given.value()))
    }

    fn is_in_value(&self, value: &Value) -> bool {
        match value {
            Value::Expression(expression) => {
                matches!(expression.root(), Root::Call(root) if self.is_in_call(root))
                    || expression
                        .methods()
                        .iter()
                        .any(|method| self.is_in_call(method))
            }
            Value::List(items) => items.iter().any(|item| self.is_in_value(item)),
            Value::Pairs(pairs) => pairs
                .iter()
                .any(|(key, value)| self.is_in_value(key) || self.is_in_value(value)),
            _ => false,
        }
    }
}

pub fn generate(bytes: &[u8], focus: Option<&Focus>) -> Option<Case> {
    if bytes.len() < LEAST_ENTROPY {
        return None;
    }
    let mut draw = Draw::new(bytes);
    let receiver = draw.pick(&receivers(focus));
    let argument = draw.pick(&arguments(focus));
    // A struct column of a campaign focused on structs has fields of its own, drawn for each.
    let mut structs = Structs::default();
    if focus.is_some_and(Focus::is_on_structs) {
        if receiver == Representative::Struct {
            structs.receiver = Some(draw_fieldset(&mut draw, 0));
        }
        if argument == Representative::Struct {
            structs.argument = Some(draw_fieldset(&mut draw, 0));
        }
    }
    let context = draw.weighted(&drawn_contexts());
    // A campaign focused on steps draws one of them for most cases, and nothing more is drawn
    // for one that is focused on methods only.
    let context = match focus.filter(|focus| !focus.steps.is_empty()) {
        Some(focus) if draw.chance(FOCUS_STEP_PERCENT) => {
            let step = draw.pick(&focus.steps);
            if step.id().as_str() == DrawnContext::Pivot.step() {
                DrawnContext::Pivot
            } else if step.id().as_str() == DrawnContext::GroupKey.step() {
                draw.pick(&[
                    DrawnContext::GroupKey,
                    DrawnContext::Aggregate,
                    DrawnContext::Having,
                    DrawnContext::Shortcut,
                ])
            } else {
                plains()
                    .into_iter()
                    .find(|plain| plain.id() == step.id().as_str())
                    .map_or(context, DrawnContext::Plain)
            }
        }
        _ => context,
    };
    // An explode takes a list or an array. Polars refuses any other column only where the table has
    // a row, and the walk refuses it for every table, as stricter than Polars by design, so the
    // case is drawn for a list or an array and is a select where the column is another dtype.
    // An unnest of a column that is no struct is refused by Polars as the walk refuses it,
    // whatever the rows, and is drawn as it is.
    let context = match context {
        DrawnContext::Plain(Plain::Explode)
            if !matches!(receiver, Representative::List(_) | Representative::Array(_)) =>
        {
            DrawnContext::Select
        }
        other => other,
    };
    let mut generator = Gen {
        draw,
        focus,
        receiver,
        argument,
        structs: structs.clone(),
        context,
        budget: 18,
        numeric_literals_without_dtype: true,
        root_shape: None,
        next_fields: None,
        made_of: Vec::new(),
        following: None,
    };
    let document = generator.document();
    Some(Case {
        receiver,
        argument,
        structs,
        document,
    })
}

/// The names of the fields a struct column is drawn with: the names of the columns of the sample
/// tables, so that a field and a column of one name meet, and names a count and a literal are
/// given, so that those meet a field too.
const FIELD_NAMES: [&str; 18] = [
    "x", "y", "z", "a", "b", "c", "k", "n", "v", "id", "name", "value", "count", "field_0",
    "field_1", "literal", "s", "t",
];

/// Names that are no field of any struct column, which a read or a drop is given where it is given
/// a name that names no field.
const ABSENT_NAMES: [&str; 6] = ["nope", "zz", "missing", "X", "x ", "field_9"];

/// The dtype of a field that a struct column of a campaign is drawn with: the scalars, the common
/// ones more often.
fn draw_scalar(draw: &mut Draw<'_>) -> Inner {
    // A struct field is a struct of fields of its own, which [`draw_fieldset`] draws.
    let weighted: Vec<(usize, Inner)> = Inner::ALL
        .into_iter()
        .filter(|inner| *inner != Inner::Struct)
        .map(|inner| {
            let weight = match inner {
                Inner::Int64 | Inner::String => 4,
                Inner::Boolean | Inner::Float64 | Inner::Int32 => 2,
                _ => 1,
            };
            (weight, inner)
        })
        .collect();
    draw.weighted(&weighted)
}

/// The fields of a struct column: none, one, or up to five, of scalars, lists of scalars and
/// structs of fields of their own up to two deep, each under a name of [`FIELD_NAMES`].
fn draw_fieldset(draw: &mut Draw<'_>, depth: usize) -> Fieldset {
    let count = if depth == 0 {
        draw.weighted(&[(6, 0_usize), (22, 1), (30, 2), (24, 3), (12, 4), (6, 5)])
    } else {
        draw.weighted(&[(3, 0_usize), (40, 1), (40, 2), (17, 3)])
    };
    let mut pool: Vec<&str> = FIELD_NAMES.to_vec();
    let mut fields = Vec::new();
    for _ in 0..count {
        let name = pool.remove(draw.below(pool.len()));
        let kind = match draw.below(100) {
            0..=69 => FieldDtype::Scalar(draw_scalar(draw)),
            70..=87 => FieldDtype::List(draw_scalar(draw)),
            _ if depth < 2 => FieldDtype::Struct(draw_fieldset(draw, depth + 1)),
            _ => FieldDtype::Scalar(draw_scalar(draw)),
        };
        fields.push(Field::new(name, kind));
    }
    Fieldset::new(fields).expect("names drawn from a pool without putting one back are distinct")
}

impl Gen<'_> {
    fn document(&mut self) -> Document {
        if let DrawnContext::Plain(plain) = self.context {
            return self.plain_document(plain);
        }
        if self.context == DrawnContext::Shortcut {
            return self.shortcut_document();
        }
        let context = self.context;
        let step_id = context.step();
        let mut slots = vec![
            Slot::of_parameter(step_id, context.parameter())
                .expect("a context holds a named position"),
        ];
        let goal = if matches!(
            context,
            DrawnContext::Filter | DrawnContext::Remove | DrawnContext::Having
        ) {
            Goal::Boolean
        } else {
            Goal::Anything
        };
        let first = self.expression_from(&mut slots, 0, goal);
        let as_list = |expression: Expression| Value::List(vec![Value::Expression(expression)]);
        let many = |expressions: Vec<Expression>| {
            Value::List(expressions.into_iter().map(Value::Expression).collect())
        };
        let (held, others) = match context {
            DrawnContext::JoinLeft | DrawnContext::JoinRight | DrawnContext::JoinOn => {
                self.join_keys(first, &mut slots, context == DrawnContext::JoinOn)
            }
            // A filter, and a having, may hold a predicate beside another, which Polars judges as
            // it does not judge one alone. A grouping may be by more than one key.
            DrawnContext::Filter
            | DrawnContext::Remove
            | DrawnContext::Having
            | DrawnContext::GroupKey
                if self.draw.chance(30) =>
            {
                self.budget = 6;
                let second = self.expression_from(&mut slots, 0, goal).expression;
                (vec![first.expression, second], Vec::new())
            }
            _ => (vec![first.expression], Vec::new()),
        };
        let held_one = || held[0].clone();
        let others = || {
            many(
                others
                    .iter()
                    .map(|name| {
                        checked_expression(Root::Call(column(name)), Vec::new()).expect("a column")
                    })
                    .collect(),
            )
        };
        let mut given: Vec<(&str, Value)> = match context {
            DrawnContext::Select
            | DrawnContext::WithColumns
            | DrawnContext::SelectSeq
            | DrawnContext::WithColumnsSeq => {
                vec![("exprs", many(held.clone()))]
            }
            DrawnContext::Filter | DrawnContext::Remove => vec![("predicates", many(held.clone()))],
            DrawnContext::Sort => vec![("by", as_list(held_one()))],
            DrawnContext::JoinLeft => vec![
                ("other", Value::Table(OTHER.to_owned())),
                ("left_on", many(held.clone())),
                ("right_on", others()),
            ],
            DrawnContext::JoinRight => vec![
                ("other", Value::Table(OTHER.to_owned())),
                ("left_on", others()),
                ("right_on", many(held.clone())),
            ],
            DrawnContext::JoinOn => vec![
                ("other", Value::Table(OTHER.to_owned())),
                ("on", many(held.clone())),
            ],
            DrawnContext::Pivot => vec![
                ("on", Value::Columns(vec!["h".to_owned()])),
                ("on_columns", Value::Table(ON_COLUMNS.to_owned())),
                ("index", Value::Columns(vec!["k".to_owned()])),
                ("values", Value::Columns(vec!["a".to_owned()])),
                ("aggregate_function", Value::Expression(held_one())),
            ],
            // The calls of a group by, which `grouped_document` makes of what they hold.
            DrawnContext::GroupKey | DrawnContext::Aggregate | DrawnContext::Having => {
                return self.grouped_document(context, held);
            }
            DrawnContext::Shortcut | DrawnContext::Plain(_) => {
                unreachable!("a step without an expression is drawn apart")
            }
        };
        given.extend(self.options(entry(step_id)));
        let step = Step::new(
            StepId::new(STEP).expect("an identifier"),
            call(step_id, given),
        )
        .expect("a step of a lazy frame");
        Document::new(vec![step]).expect("one step")
    }

    // -----------------------------------------------------------------------
    // A step that groups

    /// The document of a grouping whose expressions are `held`, in the position `context` names:
    /// its keys, or its aggregates, or its predicates, in a grouping that is by `k` and
    /// finished by an `agg` that holds no expression where the expressions are not the
    /// aggregates.
    fn grouped_document(&mut self, context: DrawnContext, held: Vec<Expression>) -> Document {
        let many = |expressions: Vec<Expression>| {
            Value::List(expressions.into_iter().map(Value::Expression).collect())
        };
        let key = |name: &str| {
            checked_expression(Root::Call(column(name)), Vec::new()).expect("a column")
        };
        let (keys, methods) = match context {
            DrawnContext::GroupKey => (many(held), vec![call("LazyGroupBy.agg", Vec::new())]),
            DrawnContext::Aggregate => (
                many(vec![key("k")]),
                vec![call("LazyGroupBy.agg", vec![("aggs", many(held))])],
            ),
            _ => (
                many(vec![key("k")]),
                vec![
                    call("LazyGroupBy.having", vec![("predicates", many(held))]),
                    call("LazyGroupBy.agg", Vec::new()),
                ],
            ),
        };
        let mut given: Vec<(&str, Value)> = vec![("by", keys)];
        given.extend(self.options(entry(DrawnContext::GroupKey.step())));
        let step = Step::with_methods(
            StepId::new(STEP).expect("an identifier"),
            call(DrawnContext::GroupKey.step(), given),
            methods,
        )
        .expect("a step that groups");
        Document::new(vec![step]).expect("one step")
    }

    /// The document of a grouping finished by a shortcut: one key or two, a column or the same
    /// twice, and the shortcut with the options Polars takes of it, which are the share of a
    /// quantile, how it is read between two values, whether a first or a last ignores nulls,
    /// the name of a count and the number of rows of a head and of a tail.
    fn shortcut_document(&mut self) -> Document {
        let columns = ["a", "b", "f", "k", "g", "h"];
        let key = |name: &str| {
            Value::Expression(
                checked_expression(Root::Call(column(name)), Vec::new()).expect("a column"),
            )
        };
        let first = self.draw.pick(&columns);
        let mut keys = vec![key(first)];
        if self.draw.chance(25) {
            let second = self.draw.pick(&columns);
            keys.push(key(second));
        }
        let mut given: Vec<(&str, Value)> = vec![("by", Value::List(keys))];
        given.extend(self.options(entry(DrawnContext::GroupKey.step())));
        let shortcuts = [
            "LazyGroupBy.len",
            "LazyGroupBy.sum",
            "LazyGroupBy.mean",
            "LazyGroupBy.median",
            "LazyGroupBy.min",
            "LazyGroupBy.max",
            "LazyGroupBy.n_unique",
            "LazyGroupBy.first",
            "LazyGroupBy.last",
            "LazyGroupBy.quantile",
            "LazyGroupBy.all",
            "LazyGroupBy.head",
            "LazyGroupBy.tail",
        ];
        let id = self.draw.pick(&shortcuts);
        let mut finishing: Vec<(&str, Value)> = Vec::new();
        match id {
            "LazyGroupBy.len" if self.draw.chance(50) => {
                let name = self.draw.pick(&["len", "rows", "a", "k", "n"]);
                finishing.push(("name", Value::String(name.to_owned())));
            }
            "LazyGroupBy.first" | "LazyGroupBy.last" if self.draw.chance(50) => {
                finishing.push(("ignore_nulls", Value::Boolean(Some(self.draw.chance(50)))));
            }
            "LazyGroupBy.quantile" => {
                let share = self.draw.pick(&[0.0, 0.25, 0.5, 0.75, 1.0, 1.5, -0.5]);
                finishing.push(("quantile", Value::Float(share)));
                if self.draw.chance(70) {
                    let how = self.draw.pick(&[
                        "nearest",
                        "higher",
                        "lower",
                        "midpoint",
                        "linear",
                        "equiprobable",
                    ]);
                    finishing.push(("interpolation", Value::Choice(how.to_owned())));
                }
            }
            "LazyGroupBy.head" | "LazyGroupBy.tail" if self.draw.chance(70) => {
                let rows = self.draw.pick(&[0_i64, 1, 2, 5, 9]);
                finishing.push(("n", Value::Integer(rows)));
            }
            _ => {}
        }
        let step = Step::with_methods(
            StepId::new(STEP).expect("an identifier"),
            call(DrawnContext::GroupKey.step(), given),
            vec![call(id, finishing)],
        )
        .expect("a step that groups");
        Document::new(vec![step]).expect("one step")
    }

    // -----------------------------------------------------------------------
    // Steps drawn for themselves

    /// The document of a step that holds no expression: its options, as the option table reads
    /// them, and arguments that Polars takes, drawn from the columns of the sample tables. A column
    /// the table lacks is drawn only where Polars is told to leave it: that a name is no column is
    /// Polars' to refuse, and no table says it.
    fn plain_document(&mut self, plain: Plain) -> Document {
        let id = plain.id();
        let mut options = self.options(entry(id));
        let strict = options
            .iter()
            .find(|(name, _)| *name == "strict")
            .and_then(|(_, value)| match value {
                Value::Boolean(boolean) => *boolean,
                _ => None,
            })
            .unwrap_or(true);
        let mut given: Vec<(&str, Value)> = Vec::new();
        match plain {
            Plain::Reverse
            | Plain::First
            | Plain::Last
            | Plain::Max
            | Plain::Min
            | Plain::Mean
            | Plain::Median
            | Plain::Sum
            | Plain::NullCount
            | Plain::Count
            | Plain::Interpolate => {}
            Plain::Std | Plain::Var => {
                if self.draw.chance(60) {
                    let ddof = self.draw.pick(&[0_i64, 1, 2, 3, 255]);
                    given.push(("ddof", Value::Integer(ddof)));
                }
            }
            Plain::Quantile => {
                // A share between 0 and 1, which the option table of the share cannot hold: the
                // value of a share is the grids', and a campaign asks the shares Polars takes.
                let share = self.draw.pick(&[0.0_f64, 0.25, 0.5, 0.75, 1.0]);
                let literal = checked_expression(
                    Root::Call(call("polars.lit", vec![("value", Value::Float(share))])),
                    Vec::new(),
                )
                .expect("a literal");
                given.push(("quantile", Value::Expression(literal)));
            }
            Plain::Shift => {
                // The counts Polars takes either way, and a fill of one literal.
                if self.draw.chance(70) {
                    let count = self.draw.pick(&[-2_i64, -1, 0, 1, 2, 5]);
                    given.push(("n", literal_of(Value::Integer(count))));
                }
                if self.draw.chance(40) {
                    let fill = self.draw.pick(&[0_i64, 1, -1, 100]);
                    given.push(("fill_value", literal_of(Value::Integer(fill))));
                }
            }
            Plain::FillNull => {
                if self.draw.chance(50) {
                    // The strategies `mean` and `one` are left out: a column of strings or of
                    // Booleans refuses them only where it holds a null to fill, which the tables
                    // were measured on and the columns `f`, `g` and `h` of the sample do not hold,
                    // so that Polars allows the step where the walk, which asks the tables, refuses
                    // it. The grid `frame-fill-null-strategies` holds them, on columns of every
                    // class with a null.
                    let strategy = self
                        .draw
                        .pick(&["forward", "backward", "min", "max", "zero"]);
                    given.push(("strategy", Value::Choice(strategy.to_owned())));
                    // A limit is Python's only beside the strategy `forward` or `backward`.
                    if matches!(strategy, "forward" | "backward") && self.draw.chance(40) {
                        let limit = self.draw.pick(&[0_i64, 1, 2, 5]);
                        given.push(("limit", Value::Integer(limit)));
                    }
                } else {
                    let value = match self.draw.below(4) {
                        0 => Value::Integer(0),
                        1 => Value::Float(0.5),
                        2 => Value::String("x".to_owned()),
                        _ => Value::Boolean(Some(true)),
                    };
                    given.push(("value", literal_of(value)));
                }
            }
            Plain::Clear => {
                // A table of `n` rows of nulls is as many rows as the harness holds a table to.
                if self.draw.chance(70) {
                    let rows = self.draw.pick(&[0_i64, 1, 2, 3, 10]);
                    given.push(("n", Value::Integer(rows)));
                }
            }
            Plain::Unique => {
                if self.draw.chance(60) {
                    let names = self.names(false);
                    let keys = names.iter().map(|name| column_of(name)).collect();
                    given.push(("subset", Value::List(keys)));
                }
            }
            Plain::Cast => {
                // The column `k` holds integers, which every dtype below takes of the rows the
                // tables hold, so that what is asked is the pair and its strictness.
                let word = self
                    .draw
                    .pick(&["Float64", "Float32", "Int32", "UInt8", "String", "Boolean"]);
                let dtype = DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype");
                given.push((
                    "dtypes",
                    Value::Pairs(vec![(
                        Value::Columns(vec!["k".to_owned()]),
                        Value::Dtype(dtype),
                    )]),
                ));
            }
            Plain::Explode => given.push(("columns", Value::Columns(vec!["a".to_owned()]))),
            Plain::Concat | Plain::Union => {
                // `how` is drawn here, beside the tables it takes. `strict` is not drawn: the walk
                // refuses it by the rule of a form the catalogue omits, where Polars takes it, and
                // the grids of the options hold it.
                options.retain(|(name, _)| !matches!(*name, "how" | "strict"));
                // A table of the same schema, whose columns the vertical and diagonal forms take,
                // or the other table, whose columns have other names but for `key` and `u`, for
                // the diagonal and align forms. No horizontal form is drawn: each of the two tables
                // has a column name of the step's table, which those forms refuse.
                let how = self.draw.pick(&[
                    "vertical",
                    "vertical_relaxed",
                    "diagonal",
                    "diagonal_relaxed",
                    "align",
                    "align_full",
                    "align_inner",
                    "align_left",
                    "align_right",
                ]);
                let table = if how.starts_with("diagonal") {
                    self.draw.pick(&[SAME, OTHER])
                } else if how.starts_with("align") {
                    OTHER
                } else {
                    SAME
                };
                let mut items = vec![Value::Table(table.to_owned())];
                // A second table would give some columns to two tables of the three.
                if !how.starts_with("align") && self.draw.chance(30) {
                    items.push(Value::Table(SAME.to_owned()));
                }
                given.push(("items", Value::List(items)));
                given.push(("how", Value::Choice(how.to_owned())));
            }
            Plain::MergeSorted => {
                // A table of the same schema, and a key of the columns every case holds: the
                // columns of the case can be of the dtype Null, which alone as the key Polars
                // panics on, which the grids of `merge_sorted` hold.
                given.push(("other", Value::Table(SAME.to_owned())));
                let name = self.draw.pick(&["k", "g", "u", "f"]);
                let mut key = vec![Value::Columns(vec![name.to_owned()])];
                if self.draw.chance(30) {
                    key.push(Value::Columns(vec!["h".to_owned()]));
                }
                given.push(("key", Value::List(key)));
            }
            Plain::SetSorted => {
                given.push(("column", Value::Columns(self.names(false))));
                let more: Vec<Value> = self
                    .names(false)
                    .into_iter()
                    .map(|name| Value::Columns(vec![name]))
                    .collect();
                if !more.is_empty() {
                    given.push(("more_columns", Value::List(more)));
                }
            }
            Plain::Update => {
                // The other table holds the column `u` and the join keys of the left table, and
                // `rk` beside `k`: a key on each of them, or the row index.
                given.push(("other", Value::Table(OTHER.to_owned())));
                let named = |name: &str| Value::List(vec![Value::Columns(vec![name.to_owned()])]);
                match self.draw.below(3) {
                    0 => {}
                    1 => given.push(("on", named("u"))),
                    _ => {
                        given.push(("left_on", named("k")));
                        given.push(("right_on", named("rk")));
                    }
                }
            }
            Plain::MatchToSchema => {
                // Some of the columns whose dtype every case holds, each at its own dtype, and
                // a column the table lacks only where Polars is told to insert it. The columns of
                // the case are left out, so Polars is told to leave them: a column of another
                // dtype, and a column left out where `extra_columns` raises, are the grids'.
                options.retain(|(name, _)| *name != "extra_columns");
                options.push(("extra_columns", Value::Choice("ignore".to_owned())));
                let inserts = options.iter().any(|(name, value)| {
                    *name == "missing_columns"
                        && matches!(value, Value::Choice(word) if word == "insert")
                });
                let dtype = |word: &str| {
                    Value::Dtype(
                        DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype"),
                    )
                };
                let mut pairs: Vec<(Value, Value)> = [
                    ("u", "Int64"),
                    ("k", "Int64"),
                    ("g", "String"),
                    ("f", "Boolean"),
                ]
                .into_iter()
                .filter(|_| self.draw.chance(50))
                .map(|(name, word)| (Value::Columns(vec![name.to_owned()]), dtype(word)))
                .collect();
                if inserts && self.draw.chance(50) {
                    pairs.push((Value::Columns(vec!["zz".to_owned()]), dtype("Date")));
                }
                given.push(("schema", Value::Pairs(pairs)));
            }
            Plain::Unnest => {
                if self.draw.chance(70) {
                    given.push(("columns", Value::Columns(vec!["a".to_owned()])));
                }
                if self.draw.chance(50) {
                    let separator = self.draw.pick(&[".", "_", "::"]);
                    given.push(("separator", Value::String(separator.to_owned())));
                }
            }
            Plain::Unpivot => {
                // The columns `k` and `u` hold integers, so that the values of the rows have a
                // dtype whatever the columns of the case are, which the tables hold to what
                // `coalesce` of them says.
                if self.draw.chance(70) {
                    given.push(("on", Value::Columns(vec!["k".to_owned(), "u".to_owned()])));
                    if self.draw.chance(60) {
                        given.push(("index", Value::Columns(vec!["g".to_owned()])));
                    }
                } else {
                    given.push(("on", Value::Columns(vec!["k".to_owned()])));
                    given.push(("index", Value::Columns(vec!["u".to_owned()])));
                }
                if self.draw.chance(40) {
                    let name = self.draw.pick(&["which", "name", "u"]);
                    given.push(("variable_name", Value::String(name.to_owned())));
                }
                if self.draw.chance(40) {
                    let name = self.draw.pick(&["what", "number", "k"]);
                    given.push(("value_name", Value::String(name.to_owned())));
                }
            }
            Plain::Gather => {
                // The indices are those of a list literal, held to the rows the tables have, none
                // among them, by the option that gives a row of nulls for an index past them: an
                // index past the rows is Polars' to refuse as the rows decide, and the grids hold
                // it.
                let count = self.draw.pick(&[0_usize, 1, 2, 3]);
                let indices = (0..count)
                    .map(|_| Value::Integer(self.draw.pick(&[0_i64, 1, 2, -1, -2, 7])))
                    .collect();
                given.push(("indices", Value::List(indices)));
                given.push(("null_on_oob", Value::Boolean(Some(true))));
            }
            Plain::GatherEvery => {
                // Polars refuses an `n` of zero, which no table says.
                let every = self.draw.pick(&[1_i64, 2, 3, 9]);
                given.push(("n", Value::Integer(every)));
                if self.draw.chance(50) {
                    let offset = self.draw.pick(&[0_i64, 1, 2, 9]);
                    given.push(("offset", Value::Integer(offset)));
                }
            }
            Plain::Head | Plain::Limit | Plain::Tail => {
                if self.draw.chance(70) {
                    let count = self.draw.pick(&[0_i64, 1, 2, 3, 10]);
                    given.push(("n", Value::Integer(count)));
                }
            }
            Plain::Slice => {
                let offset = self.draw.pick(&[-5_i64, -3, -1, 0, 1, 2, 5]);
                given.push(("offset", Value::Integer(offset)));
                if self.draw.chance(60) {
                    let length = self.draw.pick(&[0_i64, 1, 2, 10]);
                    given.push(("length", Value::Integer(length)));
                }
            }
            Plain::Drop => {
                let items = self.draw.below(4);
                let mut columns = Vec::new();
                for _ in 0..items {
                    let names = self.names(!strict);
                    columns.push(Value::Columns(names));
                }
                given.push(("columns", Value::List(columns)));
            }
            Plain::DropNulls | Plain::DropNans => {
                if self.draw.chance(65) {
                    let names = self.names(false);
                    given.push(("subset", Value::Columns(names)));
                }
            }
            Plain::FillNan => {
                let value = match self.draw.below(6) {
                    0 => Value::Integer(0),
                    1 => Value::Integer(-1),
                    2 => Value::Float(0.5),
                    3 => Value::String("x".to_owned()),
                    4 => Value::Boolean(Some(true)),
                    _ => Value::Boolean(None),
                };
                given.push(("value", value));
            }
            Plain::WithRowIndex => {
                if self.draw.chance(50) {
                    let name = self.draw.pick(&["i", "row_number", "n"]);
                    given.push(("name", Value::String(name.to_owned())));
                }
                if self.draw.chance(50) {
                    let offset = self.draw.pick(&[0_i64, 1, 7, 1000]);
                    given.push(("offset", Value::Integer(offset)));
                }
            }
        }
        given.extend(
            options
                .into_iter()
                .filter(|(name, _)| !(plain == Plain::Gather && *name == "null_on_oob")),
        );
        let step = Step::new(StepId::new(STEP).expect("an identifier"), call(id, given))
            .expect("a step of a lazy frame");
        Document::new(vec![step]).expect("one step")
    }

    /// Up to three names of columns of the sample table, each once. A name the table lacks may be
    /// among them where `missing` is true, which is where Polars is told to leave such a column.
    /// The dtype of a column is no reason to leave it out: the engine's walk says which columns
    /// `drop_nans` is refused for.
    fn names(&mut self, missing: bool) -> Vec<String> {
        let mut pool: Vec<&str> = vec!["a", "b", "f", "k", "g", "h", "u"];
        if missing {
            pool.push("zz");
        }
        let count = self.draw.below(4).min(pool.len());
        let mut names = Vec::new();
        for _ in 0..count {
            let at = self.draw.below(pool.len());
            names.push(pool.remove(at).to_owned());
        }
        names
    }

    // -----------------------------------------------------------------------
    // Join keys

    /// The keys a join holds on the side under test, the `first` and sometimes a
    /// second, and the names of the other table's columns they are paired with.
    /// The second is made to give the first's output name often, so that the
    /// pair of names repeats where the other side repeats its column too. A
    /// column of the other table is shared by two keys only where the dtypes of
    /// the keys are the same, for Polars refuses a join of different ones, which
    /// is no matter of the tables. `on` has no other side: it pairs each key with
    /// itself.
    fn join_keys(
        &mut self,
        first: Built,
        slots: &mut Vec<Slot>,
        on: bool,
    ) -> (Vec<Expression>, Vec<String>) {
        let mut held = vec![first.expression.clone()];
        let mut others = vec![key_column(0)];
        if self.draw.chance(30) {
            let (second, same_dtype) = self.sibling(&first, slots);
            held.push(second);
            let shared = same_dtype && self.draw.chance(70);
            others.push(if shared { key_column(0) } else { key_column(1) });
        }
        (held, if on { Vec::new() } else { others })
    }

    /// A key beside `first`: a copy of it, its root column taken as a scalar, or its
    /// test for a null, which are named as it is; or an expression of its own. Whether it has the
    /// dtype `first` has, where the tables say so.
    fn sibling(&mut self, first: &Built, slots: &mut Vec<Slot>) -> (Expression, bool) {
        let named = match first.expression.root() {
            Root::Call(root) if matches!(root.entry_id(), "polars.col" | "polars.lit") => {
                Some(root.clone())
            }
            _ => None,
        };
        let same_class = first.class.is_some();
        match (self.draw.below(10), named) {
            (0..=2, _) => (first.expression.clone(), same_class),
            (3..=5, Some(root)) if first.expression.methods().is_empty() => {
                let method = if self.draw.chance(50) {
                    "Expr.first"
                } else {
                    "Expr.last"
                };
                let expression =
                    checked_expression(Root::Call(root), vec![call(method, Vec::new())])
                        .expect("a column taken as a scalar");
                (expression, same_class)
            }
            (6, Some(start)) => {
                let expression = checked_expression(
                    Root::Call(start),
                    first
                        .expression
                        .methods()
                        .iter()
                        .cloned()
                        .chain([call("Expr.is_null", Vec::new())])
                        .collect(),
                )
                .expect("a test for a null");
                (expression, first.class == Some(Representative::Boolean))
            }
            _ => {
                self.budget = 6;
                let built = self.expression_from(slots, 0, Goal::Anything);
                let same = built.class.is_some() && built.class == first.class;
                (built.expression, same)
            }
        }
    }

    // -----------------------------------------------------------------------
    // Options

    /// The options an entry is given: those it must be given, and none or, as the option table
    /// reads them, one when the entry has only one that it need not be given, and two or more
    /// otherwise.
    fn options(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        let mut given = self.drawn_options(entry);
        // A parse of a string reads the strings of the rows, which the sample does not make a date,
        // a time or an integer: with its strictness set it refuses the rows, whatever the tables
        // say, as the rows decide it, so a campaign asks it lenient, as the tables measured
        // it, and the strict parse is what the grids of the settings hold.
        if reads_strings(entry.id().as_str()) {
            given.retain(|(name, _)| *name != "strict");
            given.push(("strict", Value::Boolean(Some(false))));
        }
        given
    }

    fn drawn_options(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        let parameters: Vec<_> = entry
            .parameters()
            .iter()
            .filter(|parameter| matches!(parameter.kind(), Kind::Boolean | Kind::Choice(_)))
            // Whether a join's keys fulfil `validate` depends on the rows' keys,
            // which the option table was measured with one way.
            .filter(|parameter| {
                !(entry.id().as_str() == "LazyFrame.join" && parameter.name() == "validate")
            })
            // A fill takes a strategy in place of a value, which `method_call` decides.
            .filter(|parameter| parameter.in_place_of().is_none())
            // A step is always lazy, so it refuses the series that `eager` makes before it asks
            // Polars, which says nothing of the tables: a struct is made with `eager` unset.
            .filter(|parameter| {
                !(entry.id().as_str() == "polars.struct" && parameter.name() == "eager")
            })
            .collect();
        if !matches!(entry.applies(), Applies::Expression | Applies::Frame)
            && !root_functions().iter().any(|root| root.id() == entry.id())
        {
            return Vec::new();
        }
        // An option that a call must be given, as `cast_time_unit` its unit, is always given.
        let (needed, parameters): (
            Vec<&dageist_catalog::Parameter>,
            Vec<&dageist_catalog::Parameter>,
        ) = parameters
            .into_iter()
            .partition(|parameter| parameter.is_needed());
        let mut given: Vec<(&'static str, Value)> = needed
            .into_iter()
            .map(|parameter| (parameter.name(), self.option_value(parameter)))
            .collect();
        if parameters.is_empty() || !self.draw.chance(45) {
            return given;
        }
        let mut chosen: Vec<usize> = Vec::new();
        if parameters.len() == 1 {
            chosen.push(0);
        } else {
            let count = if self.draw.chance(70) {
                2
            } else {
                2 + self.draw.below(parameters.len() - 1)
            };
            let mut pool: Vec<usize> = (0..parameters.len()).collect();
            while chosen.len() < count.min(parameters.len()) {
                let at = self.draw.below(pool.len());
                chosen.push(pool.remove(at));
            }
        }
        chosen.sort_unstable();
        for at in chosen {
            let parameter = parameters[at];
            let value = self.option_value(parameter);
            // A difference that drops the values with no value before them is a count that the data
            // decide, which a campaign draws only where a focus names the method.
            let held_back = entry.id().as_str() == "Expr.diff"
                && matches!(&value, Value::Choice(word) if word == "drop")
                && !self.focus.is_some_and(|focus| focus.holds(entry));
            let value = if held_back {
                Value::Choice("ignore".to_owned())
            } else {
                value
            };
            given.push((parameter.name(), value));
        }
        given
    }

    /// A word of a choice, or a setting of a Boolean parameter, drawn for the option `parameter`.
    fn option_value(&mut self, parameter: &dageist_catalog::Parameter) -> Value {
        match parameter.kind() {
            Kind::Choice(words) => Value::Choice((*self.draw.pick(words)).to_owned()),
            _ => {
                let unsettable = parameter.default() == ParameterDefault::Python("None");
                match self.draw.below(if unsettable { 3 } else { 2 }) {
                    0 => Value::Boolean(Some(true)),
                    1 => Value::Boolean(Some(false)),
                    _ => Value::Boolean(None),
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Operands

    /// A literal of a class: the integer 1, or a null, of a dtype, a string of a `Categorical` or
    /// an `Enum`, or a string, a Boolean or a null of its own.
    fn literal(&mut self) -> (Call, Option<Representative>) {
        let classes = literal_classes();
        match self.draw.below(11) {
            0..=3 => {
                let class = self.draw.pick(&NUMBERED);
                match dtype_value(class) {
                    Some(dtype) => {
                        let value = self.written_as_a_number_of(class);
                        (
                            call("polars.lit", vec![("value", value), ("dtype", dtype)]),
                            Some(class),
                        )
                    }
                    None => self.literal_without_dtype(),
                }
            }
            // A category of the column's strings, or a string that is none.
            10 => {
                let class = self
                    .draw
                    .pick(&[Representative::Categorical, Representative::Enum]);
                let string = self.draw.pick(&["1d", "2d", "a", "zz"]);
                (
                    call(
                        "polars.lit",
                        vec![
                            ("value", Value::String(string.to_owned())),
                            (
                                "dtype",
                                dtype_value(class).expect("a class of the document"),
                            ),
                        ],
                    ),
                    Some(class),
                )
            }
            4..=5 => {
                let class = self.draw.pick(&classes);
                let dtype = dtype_value(class).expect("a class of the document");
                (
                    call(
                        "polars.lit",
                        vec![("value", Value::Boolean(None)), ("dtype", dtype)],
                    ),
                    Some(class),
                )
            }
            _ => self.literal_without_dtype(),
        }
    }

    /// What a literal of the numeric class is written as: the integer 1 as a rule, and otherwise a
    /// value at an edge of the dtype, the same written as another value type than the dtype (a
    /// float with no fractional part, or a string of the integer), and now and then a value the
    /// cast to the dtype refuses, which the step engine refuses when it builds the step. The
    /// tables were measured with the integer 1, so these are what the rules that read a
    /// literal's value must settle.
    fn written_as_a_number_of(&mut self, class: Representative) -> Value {
        if !self.draw.chance(EDGE_PERCENT) {
            return Value::Integer(1);
        }
        if class == Representative::Boolean {
            // A Boolean is the integer 0 or 1, a string of one or of a word, and a numeric value
            // that is neither.
            return match self.draw.below(9) {
                0 => Value::Integer(0),
                1 => Value::Integer(2),
                2 => Value::Float(0.5),
                3 => Value::Float(1.0),
                4 => Value::String("true".to_owned()),
                5 => Value::String("1".to_owned()),
                6 => Value::String(String::new()),
                7 => Value::String("abc".to_owned()),
                _ => Value::Boolean(Some(true)),
            };
        }
        if !NUMBERED[..NUMERIC_CLASSES].contains(&class) {
            return Value::Integer(1);
        }
        // A 128-bit integer above 64 bits can be written only as a string or a float.
        if matches!(class, Representative::Int128 | Representative::UInt128) && self.draw.chance(40)
        {
            let wide: &[&str] = if class == Representative::Int128 {
                &[
                    "170141183460469231731687303715884105727",
                    "-170141183460469231731687303715884105728",
                    "170141183460469231731687303715884105728",
                ]
            } else {
                &[
                    "340282366920938463463374607431768211455",
                    "170141183460469231731687303715884105728",
                    "340282366920938463463374607431768211456",
                ]
            };
            return Value::String(self.draw.pick(wide).to_owned());
        }
        let number = if self.draw.chance(8) {
            self.draw.pick(&out_of_bounds_integers(class))
        } else {
            self.draw.pick(&edge_integers(class))
        };
        match self.draw.below(10) {
            // A float that is the integer, which the cast to an integer dtype takes, where it is
            // exact.
            0..=2 if number.unsigned_abs() <= 1 << 53 => Value::Float(number as f64),
            // A string of the integer.
            3..=4 => Value::String(number.to_string()),
            // A float with a fractional part, which the cast truncates where the dtype is an
            // integer dtype, a string of one, which it refuses, and a word and an empty string,
            // which it refuses.
            5 if self.draw.chance(30) => match self.draw.below(4) {
                0 => Value::Float(1.5),
                1 => Value::String("1.5".to_owned()),
                2 => Value::String("abc".to_owned()),
                _ => Value::String(String::new()),
            },
            _ => Value::Integer(number),
        }
    }

    fn literal_without_dtype(&mut self) -> (Call, Option<Representative>) {
        match self.draw.below(if self.numeric_literals_without_dtype {
            5
        } else {
            3
        }) {
            // A numeric literal without an explicit dtype adapts to the operand it is used with, so
            // its class is not one the generator names: the walk says what it gives beside a
            // column, and the case is held to what Polars gives. The values are ones that fit a
            // narrow column and ones that do not.
            3 => {
                let number = self.draw.pick(&[
                    1_i64,
                    1,
                    300,
                    -1,
                    70_000,
                    0,
                    128,
                    255,
                    1 << 24,
                    (1 << 24) + 1,
                    1 << 53,
                    (1 << 53) + 1,
                    i64::MAX,
                ]);
                (
                    call("polars.lit", vec![("value", Value::Integer(number))]),
                    None,
                )
            }
            4 => {
                let number = self.draw.pick(&[
                    1.5_f64,
                    1.5,
                    1e40,
                    0.0,
                    -0.0,
                    1.0,
                    300.0,
                    16_777_216.0,
                    9_007_199_254_740_992.0,
                    0.999_999_9,
                ]);
                (
                    call("polars.lit", vec![("value", Value::Float(number))]),
                    None,
                )
            }
            0 => {
                // A string that a rule may parse as a numeric value or as a null: a numeric one, an
                // empty one and a word, besides the duration the rules that read one are given.
                let string = self
                    .draw
                    .pick(&["1d", "1d", "1d", "", "0", "-1", "1.5", "255", "abc"]);
                (
                    call(
                        "polars.lit",
                        vec![("value", Value::String(string.to_owned()))],
                    ),
                    Some(Representative::String),
                )
            }
            1 => (
                call("polars.lit", vec![("value", Value::Boolean(Some(true)))]),
                Some(Representative::Boolean),
            ),
            _ => (
                call("polars.lit", vec![("value", Value::Boolean(None))]),
                Some(Representative::Null),
            ),
        }
    }

    fn class_of(&self, name: &str) -> Option<Representative> {
        super::frames::column_class(name, self.receiver, self.argument)
    }

    /// A column the context can read, with its class.
    fn column(&mut self) -> (Call, Option<Representative>) {
        let names = self.context.columns();
        if names.is_empty() {
            return (call("polars.element", Vec::new()), Some(self.receiver));
        }
        let name: &str = self.draw.pick(names);
        (column(name), self.class_of(name))
    }

    /// An argument for a parameter of a method that follows a value: a column, a literal or a short
    /// expression.
    fn operand(&mut self, slots: &mut Vec<Slot>, depth: usize) -> Built {
        let single = |root: (Call, Option<Representative>)| Built {
            expression: checked_expression(Root::Call(root.0), Vec::new()).expect("an expression"),
            class: root.1,
        };
        if self.context == DrawnContext::Pivot || self.context.columns().is_empty() {
            let literal = self.literal();
            return single(literal);
        }
        match self.draw.below(10) {
            0..=4 => {
                let column = self.column();
                single(column)
            }
            5..=6 => {
                let literal = self.literal();
                single(literal)
            }
            _ if depth < 2 && self.budget > 2 => {
                self.expression_from(slots, depth + 1, Goal::Anything)
            }
            _ => {
                let column = self.column();
                single(column)
            }
        }
    }

    /// The values `is_in` looks up in, nested more deeply than the value it follows: an operand
    /// that is a list or an array where it follows a value that is no list or array, and otherwise
    /// the operand imploded as often as it takes to be nested more deeply, which gives one list.
    /// What it follows is known where the method is drawn, and the operand's class is known or the
    /// operand is taken for a value that is no list.
    fn collection(&mut self, slots: &mut Vec<Slot>, depth: usize) -> Built {
        let level =
            |class: Option<Representative>| usize::from(class.is_some_and(|c| c.is_nested()));
        let following = level(self.following);
        let mut built = self.operand(slots, depth);
        let mut nesting = level(built.class);
        while nesting <= following {
            let mut methods = built.expression.methods().to_vec();
            methods.push(call("Expr.implode", Vec::new()));
            let class = match (nesting, built.class) {
                (0, Some(class)) => Inner::of_class(class).map(Representative::List),
                _ => None,
            };
            built = Built {
                expression: checked_expression(built.expression.root().clone(), methods)
                    .expect("an expression"),
                class,
            };
            nesting += 1;
        }
        built
    }

    /// A literal for a parameter that Polars takes only as a scalar, such as the shift of
    /// `shift`: the integer 1 of a dtype, as the tables measured it. With `back`, a signed dtype
    /// sometimes has the integer -1 instead, a shift back: the tables measured the dtype, which
    /// the sign does not change. An unsigned dtype has no negative value.
    fn scalar(&mut self, back: bool) -> Built {
        self.scalar_among(&NUMBERED, back)
    }

    /// The same, of one of the `classes`.
    fn scalar_among(&mut self, classes: &[Representative], back: bool) -> Built {
        let class = self.draw.pick(classes);
        let signed = [
            Representative::Int8,
            Representative::Int16,
            Representative::Int32,
            Representative::Int64,
        ]
        .contains(&class);
        let integer = if back && signed && self.draw.chance(35) {
            -1
        } else {
            1
        };
        let literal = match dtype_value(class) {
            Some(dtype) => call(
                "polars.lit",
                vec![("value", Value::Integer(integer)), ("dtype", dtype)],
            ),
            None => call("polars.lit", vec![("value", Value::Boolean(Some(true)))]),
        };
        Built {
            expression: checked_expression(Root::Call(literal), Vec::new()).expect("an expression"),
            class: Some(if dtype_value(class).is_some() {
                class
            } else {
                Representative::Boolean
            }),
        }
    }

    /// What `parameter` of `method` that slices a column is given: a count or an offset, as a
    /// numeric literal without an explicit dtype or with one. An offset may be counted from the
    /// end, which a signed dtype takes.
    fn slice_argument(&mut self, method: &str, parameter: &str) -> Built {
        let from_the_end = method == "Expr.slice" && parameter == "offset";
        let number = if from_the_end && self.draw.chance(25) {
            -1
        } else {
            self.draw.pick(&[
                0_i64,
                1,
                1,
                2,
                2,
                3,
                5,
                i64::from(u32::MAX),
                i64::from(u32::MAX) + 1,
                i64::MAX,
            ])
        };
        let with_dtype = !from_the_end || number >= 0;
        // A dtype that holds the integer: a cast to one that does not is refused when the step is
        // built, which the grid of the slices settles.
        let first = if number > i64::from(i32::MAX) {
            3
        } else if number > i64::from(i16::MAX) {
            2
        } else if number > i64::from(i8::MAX) {
            1
        } else {
            0
        };
        let class = NUMBERED[first + self.draw.below(4 - first)];
        let literal = match dtype_value(class) {
            Some(dtype) if with_dtype && self.draw.chance(50) => call(
                "polars.lit",
                vec![("value", Value::Integer(number)), ("dtype", dtype)],
            ),
            _ => call("polars.lit", vec![("value", Value::Integer(number))]),
        };
        let has_a_dtype = literal.argument("dtype").is_some();
        Built {
            expression: checked_expression(Root::Call(literal), Vec::new()).expect("an expression"),
            class: has_a_dtype.then_some(class),
        }
    }

    /// What `parameter` of a sample is given: a count of at most 12 or a fraction of at most 3.0,
    /// as a literal without an explicit dtype. A document of two samples with replacement may
    /// still draw more than the guard of the harness holds, and is drawn again.
    fn sample_size(&mut self, parameter: &str) -> Built {
        let value = if parameter == "n" {
            Value::Integer(self.draw.pick(&SAMPLED_COUNTS))
        } else {
            Value::Float(self.draw.pick(&SAMPLED_FRACTIONS))
        };
        Built {
            expression: checked_expression(
                Root::Call(call("polars.lit", vec![("value", value)])),
                Vec::new(),
            )
            .expect("an expression"),
            class: None,
        }
    }

    /// A share a quantile reads: the integer 1 of a numeric dtype, which is the share of the
    /// largest value, or a float literal from 0 to 1 without an explicit dtype, which Polars
    /// reads as its value. A share is numeric, which is all the editor offers: Polars reads
    /// strings and `Datetime` values as numeric shares in a select and refuses them where a
    /// window or a pivot's aggregate evaluates the values of a group.
    fn share(&mut self) -> Built {
        if self.draw.chance(35) {
            return self.scalar_among(&NUMBERED[..NUMERIC_CLASSES], false);
        }
        let number = self.draw.pick(&[0.0_f64, 0.25, 0.5, 0.9, 1.0]);
        Built {
            expression: checked_expression(
                Root::Call(call("polars.lit", vec![("value", Value::Float(number))])),
                Vec::new(),
            )
            .expect("an expression"),
            class: Some(Representative::Float64),
        }
    }

    // -----------------------------------------------------------------------
    // Expressions

    fn root(
        &mut self,
        slots: &mut Vec<Slot>,
        host_is_group: bool,
        depth: usize,
    ) -> (Call, Option<Representative>, bool) {
        // A focused campaign draws a root function in focus, one time in four.
        let focused = self
            .focus
            .filter(|focus| !focus.roots.is_empty())
            .is_some_and(|_| self.draw.chance(FOCUS_PERCENT));
        // The third element says whether the root is the `when` of a condition.
        let choice = if focused {
            5
        } else if host_is_group {
            self.draw
                .weighted(&[(70, 0_usize), (8, 1), (12, 2), (10, 3), (6, 5)])
        } else {
            self.draw
                .weighted(&[(52, 1_usize), (20, 2), (18, 3), (3, 0), (3, 4), (6, 5)])
        };
        // A condition inside a condition inside a condition is deeper than the
        // tables go, and than a test thread's stack takes in a debug build.
        let choice = if choice == 3 && depth >= 2 { 1 } else { choice };
        match choice {
            0 => (
                call("polars.element", Vec::new()),
                Some(self.receiver),
                false,
            ),
            1 => {
                let (call, class) = self.column();
                (call, class, false)
            }
            2 => {
                let (call, class) = self.literal();
                (call, class, false)
            }
            3 => (call("polars.when", Vec::new()), None, true),
            5 => {
                // A function that gives a count the arguments decide is drawn only where a focus
                // names it, as the methods that give one are.
                let roots = match self.focus {
                    Some(focus) if !focus.roots.is_empty() => focus.roots.clone(),
                    _ => root_functions()
                        .into_iter()
                        .filter(|entry| !is_held_back(entry))
                        .collect(),
                };
                let entry = self.draw.pick(&roots);
                match self.root_function(entry, slots, depth) {
                    Some((root, class)) => (root, class, false),
                    None => {
                        let (call, class) = self.column();
                        (call, class, false)
                    }
                }
            }
            _ => (
                call("polars.element", Vec::new()),
                Some(self.receiver),
                false,
            ),
        }
    }

    /// A function that makes a temporal value, given what it needs, with the class of what it gives
    /// where the tables say it. What it gives is for the expression to carry on from, and whether
    /// the tables allowed the call, and its result length, are left in `root_shape`.
    fn root_function(
        &mut self,
        entry: &'static Entry,
        slots: &mut Vec<Slot>,
        depth: usize,
    ) -> Option<(Call, Option<Representative>)> {
        let counted_by_arguments = Counting::of(entry, &[]) == Some(Counting::TheArguments);
        let (call, operands) = if counted_by_arguments {
            self.range_call(entry)
        } else {
            self.method_call(entry, slots, depth, None)?
        };
        let context =
            Context::from_context_positions(slots).expect("a position of a step comes first");
        let given: Vec<(&str, Representative)> = operands
            .iter()
            .filter_map(|(name, class)| class.map(|class| (name.as_str(), class)))
            .collect();
        let words = option_words(&call);
        let words: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let zones: Vec<(&str, Option<&str>)> = entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.kind() == Kind::TimeZone)
            .filter_map(|parameter| match call.argument(parameter.name())? {
                Value::TimeZone(zone) => Some((parameter.name(), zone.as_deref())),
                _ => None,
            })
            .collect();
        // The result is a scalar where every argument is a literal, which is a scalar. Where an
        // argument is another expression, which may or may not be a scalar, the result has one
        // value per row.
        let one = call.arguments().iter().all(|given| match given.value() {
            Value::Expression(expression) => {
                expression.methods().is_empty()
                    && matches!(expression.root(), Root::Call(root)
                        if root.entry_id() == "polars.lit")
            }
            _ => true,
        });
        let made = std::mem::take(&mut self.made_of);
        let inputs: Vec<StructArgument<'_>> = made
            .iter()
            .map(|input| {
                StructArgument::new(input.name.as_deref(), input.class, input.fields.as_ref())
            })
            .collect();
        let chosen = Chosen::default()
            .with_arguments(&given)
            .with_options(&words)
            .with_time_zones(&zones)
            .with_struct_arguments(&inputs);
        let chosen = if counted_by_arguments {
            chosen.giving_result_length(ResultLength::Counted)
        } else if one {
            chosen.giving_one()
        } else {
            chosen.giving_many()
        };
        let verdict = with_questions(|questions| {
            allowed::offer(
                entry,
                &InsertionPoint::new(context, After::Root),
                &chosen,
                questions,
            )
        })
        .expect("the in-process offer");
        self.root_shape = Some(match &verdict {
            OfferVerdict::Allowed(allowance) => Some(allowance.result_length()),
            OfferVerdict::Refused(_) => None,
        });
        self.next_fields = None;
        let class = match verdict {
            OfferVerdict::Allowed(allowance) => {
                self.next_fields = allowance.fields().cloned();
                allowance
                    .result()
                    .and_then(dageist_catalog::allowed::ResultDtype::class)
            }
            OfferVerdict::Refused(_) => None,
        };
        Some((call, class))
    }

    /// A numeric literal without an explicit dtype.
    fn integer_literal(number: i64) -> Expression {
        checked_expression(
            Root::Call(call("polars.lit", vec![("value", Value::Integer(number))])),
            Vec::new(),
        )
        .expect("an expression")
    }

    /// A function that makes a `Date`, a `Datetime` or a `Time` of numeric literals: the values a
    /// range is counted from.
    fn made_of(id: &str, subexpressions: &[(&'static str, i64)]) -> Expression {
        let given = subexpressions
            .iter()
            .map(|(name, number)| (*name, Value::Expression(Self::integer_literal(*number))))
            .collect();
        checked_expression(Root::Call(call(id, given)), Vec::new()).expect("an expression")
    }

    /// What a range or a repeat is given for the parameter `name` that holds an expression: a
    /// literal of the dtype the parameter takes, mostly, which fixes the count of the range, and,
    /// as often as a method is given what it refuses, an aggregate of a column, whose count is not
    /// known, the rows, a count of values and a value of a dtype it does not take.
    fn range_argument(&mut self, id: &str, name: &str) -> Built {
        let built =
            |expression: Expression, class: Option<Representative>| Built { expression, class };
        match self
            .draw
            .weighted(&[(62, 0_u8), (10, 1), (12, 2), (6, 3), (5, 4), (5, 5)])
        {
            0 | 1 => {
                let odd = self.draw.below(8) == 0;
                let year = self.draw.pick(&[2024_i64, 2023, 1970, 2000]);
                let month = self.draw.pick(&[1_i64, 2, 3, 6, 10, 12]);
                let day = self.draw.pick(&[1_i64, 5, 10, 28, 31]);
                let hour = self.draw.pick(&[0_i64, 1, 2, 5, 23]);
                let date = || [("year", year), ("month", month), ("day", day)];
                match (id, name) {
                    ("polars.int_range", _) => {
                        let bound = if odd {
                            self.draw.pick(&[-1_i64, 300, 256, 70_000])
                        } else {
                            self.draw.pick(&[0_i64, 1, 2, 3, 5, 10, 100])
                        };
                        built(Self::integer_literal(bound), None)
                    }
                    ("polars.linear_space", "num_samples")
                    | ("polars.repeat" | "polars.ones" | "polars.zeros", "n") => {
                        let count = if odd {
                            -1_i64
                        } else {
                            self.draw.pick(&[0_i64, 1, 2, 3, 5, 10, 1000])
                        };
                        built(Self::integer_literal(count), None)
                    }
                    ("polars.linear_space", _) => match self.draw.below(6) {
                        0 => built(
                            Self::made_of("polars.date", &date()),
                            Some(Representative::Date),
                        ),
                        1 => built(
                            Self::made_of(
                                "polars.datetime",
                                &[
                                    ("year", year),
                                    ("month", month),
                                    ("day", day),
                                    ("hour", hour),
                                ],
                            ),
                            Some(Representative::Datetime),
                        ),
                        _ => built(
                            Self::integer_literal(self.draw.pick(&[0, 1, 2, 10, -5])),
                            None,
                        ),
                    },
                    ("polars.repeat", _) => match self.draw.below(6) {
                        0 => built(
                            Self::made_of("polars.date", &date()),
                            Some(Representative::Date),
                        ),
                        1 => built(
                            checked_expression(
                                Root::Call(call(
                                    "polars.lit",
                                    vec![("value", Value::String("a".to_owned()))],
                                )),
                                Vec::new(),
                            )
                            .expect("an expression"),
                            Some(Representative::String),
                        ),
                        2 => built(
                            checked_expression(
                                Root::Call(call(
                                    "polars.lit",
                                    vec![("value", Value::Boolean(None))],
                                )),
                                Vec::new(),
                            )
                            .expect("an expression"),
                            Some(Representative::Null),
                        ),
                        _ => built(Self::integer_literal(self.draw.pick(&[0, 1, 7])), None),
                    },
                    ("polars.time_range", _) => {
                        if odd {
                            built(
                                Self::made_of("polars.date", &date()),
                                Some(Representative::Date),
                            )
                        } else {
                            built(
                                Self::made_of(
                                    "polars.time",
                                    &[("hour", hour), ("minute", self.draw.pick(&[0_i64, 30]))],
                                ),
                                Some(Representative::Time),
                            )
                        }
                    }
                    ("polars.datetime_range", _) if self.draw.chance(70) => built(
                        Self::made_of(
                            "polars.datetime",
                            &[
                                ("year", year),
                                ("month", month),
                                ("day", day),
                                ("hour", hour),
                            ],
                        ),
                        Some(Representative::Datetime),
                    ),
                    // A date is the bound of a range of dates, and of `Datetime` values too.
                    _ if odd => built(Self::integer_literal(0), None),
                    _ => built(
                        Self::made_of("polars.date", &date()),
                        Some(Representative::Date),
                    ),
                }
            }
            2 => {
                let (root, class) = self.column();
                Built {
                    // The greatest value of the column, which is no null where the column holds
                    // one: the tables know no null, and the first value of a column may be one.
                    expression: checked_expression(
                        Root::Call(root),
                        vec![call("Expr.max", Vec::new())],
                    )
                    .expect("an expression"),
                    class,
                }
            }
            3 => {
                let (root, class) = self.column();
                Built {
                    expression: checked_expression(Root::Call(root), Vec::new())
                        .expect("an expression"),
                    class,
                }
            }
            4 => {
                let (root, class) = self.column();
                Built {
                    expression: checked_expression(
                        Root::Call(root),
                        vec![call(
                            "Expr.head",
                            vec![("n", Value::Expression(Self::integer_literal(2)))],
                        )],
                    )
                    .expect("an expression"),
                    class,
                }
            }
            _ => {
                let string = checked_expression(
                    Root::Call(call(
                        "polars.lit",
                        vec![("value", Value::String("1".to_owned()))],
                    )),
                    Vec::new(),
                )
                .expect("an expression");
                built(string, Some(Representative::String))
            }
        }
    }

    /// The call of a function that makes a range or a repeat: each bound, the number of samples or
    /// of times and the value given as [`Self::range_argument`] says, and the step, the interval,
    /// the words and the dtype it takes, drawn from what Polars takes and what it refuses.
    fn range_call(&mut self, entry: &'static Entry) -> (Call, Operands) {
        let id = entry.id().as_str();
        let mut given: Vec<(&'static str, Value)> = Vec::new();
        let mut operands: Operands = Vec::new();
        for parameter in entry.parameters() {
            let name = parameter.name();
            match parameter.kind() {
                Kind::Expression(_) => {
                    if !parameter.is_needed() && self.draw.chance(30) {
                        continue;
                    }
                    let built = self.range_argument(id, name);
                    operands.push((name.to_owned(), built.class));
                    given.push((name, Value::Expression(built.expression)));
                }
                Kind::Value(ValueType::Integer) if self.draw.chance(50) => {
                    given.push((name, Value::Integer(self.draw.pick(&[1, 2, 3, -1, -2, 0]))));
                }
                Kind::Duration if self.draw.chance(70) => {
                    let strings: &[&str] = match id {
                        "polars.date_range" => &[
                            "1d", "2d", "1w", "1mo", "1y", "1q", "12h", "-1d", "0d", "1d1h",
                        ],
                        "polars.time_range" => &["1h", "30m", "15m", "1h30m", "1d", "-1h"],
                        _ => &["1d", "6h", "1h30m", "1mo", "2d12h", "xyz", "-1h", "1w"],
                    };
                    given.push((name, Value::Duration(self.draw.pick(strings).to_owned())));
                }
                Kind::Choice(words) if self.draw.chance(40) => {
                    given.push((name, Value::Choice((*self.draw.pick(words)).to_owned())));
                }
                Kind::TimeZone if self.draw.chance(35) => {
                    for (zone, value) in self.time_zones(entry) {
                        given.push((zone, value));
                    }
                }
                Kind::Dtype if self.draw.chance(35) => {
                    let classes = if id == "polars.int_range" {
                        vec![
                            Representative::Int8,
                            Representative::UInt8,
                            Representative::Int32,
                            Representative::Int64,
                            Representative::UInt64,
                            Representative::Float64,
                        ]
                    } else {
                        literal_classes()
                    };
                    let class = self.draw.pick(&classes);
                    given.push((name, dtype_value(class).expect("a class of the document")));
                }
                // A parameter that is not drawn this time, and the series that no step makes.
                _ => {}
            }
        }
        (call(id, given), operands)
    }

    /// The body over `over` of a call that follows a value of the class the call is drawn after:
    /// most often of its elements alone, drawn as the aggregate of a `pivot` is, and now and then
    /// of a column of the table too, drawn as an aggregate of a group by is. The elements of a
    /// prefix are the values that the call follows.
    fn body(&mut self, over: Body, depth: usize) -> Built {
        let element = match (over, self.following) {
            (Body::PrefixElements, Some(followed)) => followed,
            (_, Some(Representative::List(inner) | Representative::Array(inner))) => inner.class(),
            _ => self.receiver,
        };
        let (context, receiver) = (self.context, self.receiver);
        let reads_a_column = self.draw.chance(15);
        (self.context, self.receiver) = if reads_a_column {
            (DrawnContext::Aggregate, element)
        } else {
            (DrawnContext::Pivot, element)
        };
        let mut slots = vec![Slot::Outer(if reads_a_column {
            Outer::Aggregate
        } else {
            Outer::PivotAggregate
        })];
        let built = self.expression_from(&mut slots, depth + 1, Goal::Anything);
        (self.context, self.receiver) = (context, receiver);
        built
    }

    /// An expression in the position `slots` end in, `depth` levels inside others.
    fn expression_from(&mut self, slots: &mut Vec<Slot>, depth: usize, goal: Goal) -> Built {
        let context =
            Context::from_context_positions(slots).expect("a position of a step comes first");
        self.budget = self.budget.saturating_sub(1);
        let group = self.context == DrawnContext::Pivot;
        let (root, class, is_condition) = if self.budget == 0 {
            let (call, class) = if group {
                (call("polars.element", Vec::new()), Some(self.receiver))
            } else {
                self.column()
            };
            (call, class, false)
        } else {
            self.root_shape = None;
            self.root(slots, group, depth)
        };
        let mut methods: Vec<Call> = Vec::new();
        let mut cur_class = class;
        // What the expression holds of a struct, as far as the generator knows: its fields, and the
        // name the values are written under.
        let mut cur_fields = if is_condition {
            None
        } else {
            self.next_fields
                .take()
                .or_else(|| self.fields_of_root(&root))
        };
        let mut cur_name = if is_condition {
            None
        } else {
            output_name_of_root(&root)
        };
        let mut shape = ResultLength::FrameLength;
        let mut alive = true;
        let mut values: Vec<Option<Representative>> = Vec::new();
        let mut root = root;
        if is_condition {
            // `when(predicate).then(value)`, further `when`s, then maybe
            // `otherwise(value)`; a condition left at its `then` is one too.
            let mut condition = self.condition(slots, depth, &mut values);
            root = condition.remove(0);
            methods = condition;
            cur_class = unify(&values);
        } else if let Some(root_shape) = self.root_shape.take() {
            // A function that makes a temporal value was judged for what it was given.
            match root_shape {
                Some(given) => shape = given,
                None => alive = false,
            }
        } else {
            match with_questions(|questions| {
                allowed::offer(
                    entry_of(&root),
                    &InsertionPoint::new(context, After::Root),
                    &Chosen::default(),
                    questions,
                )
            })
            .expect("the in-process offer")
            {
                OfferVerdict::Allowed(allowance) => shape = allowance.result_length(),
                OfferVerdict::Refused(_) => alive = false,
            }
        }
        let ended_condition = is_condition
            && methods
                .last()
                .is_some_and(|method| method.entry_id().ends_with("otherwise"));
        if is_condition && !ended_condition {
            alive = false;
        }
        let count = if self.budget == 0 {
            0
        } else {
            self.draw
                .weighted(&[(15, 0_usize), (25, 1), (25, 2), (20, 3), (10, 4), (5, 5)])
        };
        for _ in 0..count {
            if !alive || cur_class.is_none() || self.budget == 0 {
                break;
            }
            let Some((method, next)) = self.method(
                slots,
                depth,
                context,
                cur_class.expect("a class"),
                shape,
                (cur_fields.as_ref(), cur_name.as_deref()),
            ) else {
                break;
            };
            cur_fields = self.next_fields.take();
            if method.entry_id() == "Expr.struct.field"
                && let Some(Value::Field(read)) = method.argument("name")
            {
                cur_name = Some(read.clone());
            }
            methods.push(method);
            match next {
                Some((next_class, next_shape)) => {
                    cur_class = next_class;
                    shape = next_shape;
                }
                None => alive = false,
            }
            // The groups of a pattern are a struct that is often tested for unique values, which a
            // struct with no fields, as the groups of a pattern with none are, cannot be.
            if alive
                && methods
                    .last()
                    .is_some_and(|method| method.entry_id() == "Expr.str.extract_groups")
                && self.draw.chance(35)
            {
                methods.push(call(
                    self.draw.pick(&["Expr.is_unique", "Expr.is_duplicated"]),
                    Vec::new(),
                ));
                cur_class = Some(Representative::Boolean);
                shape = ResultLength::FrameLength;
            }
        }
        if goal == Goal::Boolean
            && alive
            && cur_class.is_some_and(|class| class != Representative::Boolean)
            && self.budget > 0
            && self.draw.chance(80)
            && let Some((method, next)) =
                self.compare(slots, depth, context, cur_class.expect("a class"), shape)
        {
            methods.push(method);
            cur_class = next.and_then(|(class, _)| class);
        }
        Built {
            expression: checked_expression(Root::Call(root), methods).unwrap_or_else(|refusal| {
                panic!("the generator built an expression the document refuses: {refusal}")
            }),
            class: cur_class,
        }
    }

    /// `polars.when` and the calls that make a condition, with the dtypes of
    /// its values in `values`.
    fn condition(
        &mut self,
        slots: &mut Vec<Slot>,
        depth: usize,
        values: &mut Vec<Option<Representative>>,
    ) -> Vec<Call> {
        let mut calls = Vec::new();
        let predicate = |this: &mut Self, slots: &mut Vec<Slot>| {
            slots.push(Slot::Nested(
                dageist_catalog::allowed::Nested::ConditionPredicate,
            ));
            let built = this.expression_from(slots, depth + 1, Goal::Boolean);
            slots.pop();
            Value::List(vec![Value::Expression(built.expression)])
        };
        // The tables measured a condition whose values are the same
        // expression, so the values here are of one class: a copy of the first,
        // or an expression that has its class, which is looked for a few times.
        let mut model: Option<(Expression, Option<Representative>)> = None;
        let mut value = |this: &mut Self, slots: &mut Vec<Slot>, values: &mut Vec<_>| {
            slots.push(Slot::Nested(
                dageist_catalog::allowed::Nested::ConditionValue,
            ));
            let kept = std::mem::replace(&mut this.numeric_literals_without_dtype, false);
            let chosen = match &model {
                None => {
                    let built = this.expression_from(slots, depth + 1, Goal::Anything);
                    model = Some((built.expression.clone(), built.class));
                    (built.expression, built.class)
                }
                Some((expression, class)) => {
                    // A copy of the first would leave Polars to see that both
                    // values are one expression, and to drop the predicates.
                    let mut found = (expression.clone(), *class);
                    if class.is_some() {
                        for _ in 0..5 {
                            let built = this.expression_from(slots, depth + 1, Goal::Anything);
                            if built.class == *class {
                                found = (built.expression, built.class);
                                break;
                            }
                        }
                    }
                    found
                }
            };
            this.numeric_literals_without_dtype = kept;
            slots.pop();
            values.push(chosen.1);
            Value::Expression(chosen.0)
        };
        let first = predicate(self, slots);
        calls.push(call("polars.when", vec![("predicates", first)]));
        let statement = value(self, slots, values);
        calls.push(call("When.then", vec![("statement", statement)]));
        let mut state = ConditionState::Then;
        while self.budget > 2 && self.draw.chance(25) {
            let next = predicate(self, slots);
            let (when, then) = match state {
                ConditionState::Then => ("Then.when", "ChainedWhen.then"),
                _ => ("ChainedThen.when", "ChainedWhen.then"),
            };
            calls.push(call(when, vec![("predicates", next)]));
            let statement = value(self, slots, values);
            calls.push(call(then, vec![("statement", statement)]));
            state = ConditionState::ChainedThen;
        }
        if self.draw.chance(90) {
            let statement = value(self, slots, values);
            let otherwise = match state {
                ConditionState::Then => "Then.otherwise",
                _ => "ChainedThen.otherwise",
            };
            calls.push(call(otherwise, vec![("statement", statement)]));
        }
        calls
    }

    /// A method that follows a value of `class`, asked of the tables a few times for one they
    /// allow. It gives the call and what the expression has after it, or `None` for that when the
    /// tables refused the call.
    fn method(
        &mut self,
        slots: &mut Vec<Slot>,
        depth: usize,
        context: Context,
        class: Representative,
        shape: ResultLength,
        held: (Option<&Fields>, Option<&str>),
    ) -> Option<(Call, Next)> {
        let (fields, output_name) = held;
        // The methods of lists and arrays, `json_decode`, `item`, `interpolate`, `interpolate_by`,
        // `struct.eval` and `struct.with_fields` are drawn only where a focus names them, and are
        // not in the pool otherwise, so that they take no draw from the cases of a campaign without
        // one.
        let methods: Vec<&Entry> = methods()
            .into_iter()
            .filter(|entry| {
                let id = entry.id().as_str();
                !(is_of_nested_dtypes(id)
                    || matches!(
                        id,
                        "Expr.str.json_decode"
                            | "Expr.item"
                            | "Expr.interpolate"
                            | "Expr.interpolate_by"
                            | "Expr.struct.eval"
                            | "Expr.struct.with_fields"
                    ))
                    || self.focus.is_some_and(|focus| focus.holds(entry))
            })
            .collect();
        for attempt in 0..6 {
            let mut chosen = methods[self.draw.below(methods.len())];
            if is_held_back(chosen) && !self.focus.is_some_and(|focus| focus.holds(chosen)) {
                continue;
            }
            // Without a focus, or with the method drawn in it, nothing more is drawn: the case is
            // the one drawn without a focus.
            if let Some(focus) = self.focus
                && !focus.methods.is_empty()
                && !focus.holds(chosen)
                && self.draw.chance(FOCUS_PERCENT)
            {
                chosen = self.draw.pick(&focus.methods);
            }
            self.following = Some(class);
            let drawn = self.method_call(chosen, slots, depth, fields);
            self.following = None;
            let (call, arguments) = drawn?;
            let given: Vec<(&str, Representative)> = arguments
                .iter()
                .filter_map(|(name, class)| class.map(|class| (name.as_str(), class)))
                .collect();
            let words = option_words(&call);
            let words: Vec<(&str, &str)> = words
                .iter()
                .map(|(name, word)| (name.as_str(), word.as_str()))
                .collect();
            let names = names_of(&call);
            let numbers = integers_of(&call);
            let verdict = with_questions(|questions| {
                allowed::offer(
                    chosen,
                    &InsertionPoint::new(
                        context,
                        After::Value {
                            dtype: class,
                            result_length: shape,
                        },
                    ),
                    &Chosen::default()
                        .with_arguments(&given)
                        .with_options(&words)
                        .following_fields(fields)
                        .with_names(&names)
                        .with_integers(&numbers)
                        .named(output_name),
                    questions,
                )
            })
            .expect("the in-process offer");
            match verdict {
                OfferVerdict::Allowed(allowance) => {
                    let next = allowance
                        .result()
                        .and_then(dageist_catalog::allowed::ResultDtype::class);
                    self.next_fields = allowance.fields().cloned();
                    return Some((call, Some((next, allowance.result_length()))));
                }
                OfferVerdict::Refused(_) if attempt == 5 || self.draw.chance(15) => {
                    self.next_fields = None;
                    return Some((call, None));
                }
                OfferVerdict::Refused(_) => {}
            }
        }
        None
    }

    /// A comparison or a test for null, which gives a `Boolean`, where one is
    /// wanted.
    fn compare(
        &mut self,
        slots: &mut Vec<Slot>,
        depth: usize,
        context: Context,
        class: Representative,
        shape: ResultLength,
    ) -> Option<(Call, Next)> {
        let ids = [
            "Expr.is_null",
            "Expr.is_not_null",
            "Expr.eq",
            "Expr.ne",
            "Expr.gt",
            "Expr.ge",
            "Expr.lt",
            "Expr.le",
        ];
        let chosen = entry(self.draw.pick(&ids));
        let (call, arguments) = self.method_call(chosen, slots, depth, None)?;
        let given: Vec<(&str, Representative)> = arguments
            .iter()
            .filter_map(|(name, class)| class.map(|class| (name.as_str(), class)))
            .collect();
        let words = option_words(&call);
        let words: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        match with_questions(|questions| {
            allowed::offer(
                chosen,
                &InsertionPoint::new(
                    context,
                    After::Value {
                        dtype: class,
                        result_length: shape,
                    },
                ),
                &Chosen::default()
                    .with_arguments(&given)
                    .with_options(&words),
                questions,
            )
        })
        .expect("the in-process offer")
        {
            OfferVerdict::Allowed(allowance) => Some((
                call,
                Some((
                    allowance
                        .result()
                        .and_then(dageist_catalog::allowed::ResultDtype::class),
                    allowance.result_length(),
                )),
            )),
            OfferVerdict::Refused(_) => Some((call, None)),
        }
    }

    /// A call of the method `entry` with the arguments its parameters take,
    /// and the dtype of each expression among them.
    fn method_call(
        &mut self,
        entry: &'static Entry,
        slots: &mut Vec<Slot>,
        depth: usize,
        receiver_fields: Option<&Fields>,
    ) -> Option<(Call, Operands)> {
        let id = entry.id().as_str();
        let mut given: Vec<(&'static str, Value)> = Vec::new();
        let mut dtypes: Vec<(String, Option<Representative>)> = Vec::new();
        if id == "polars.struct" {
            self.made_of.clear();
        }
        // Whether a window is given `partition_by`, which Polars takes without
        // `order_by` and `order_by` without it, and refuses neither.
        let mut partitioned = true;
        // Which bounds a `clip` is given: one of them, or both, for a step gives at least one and
        // Polars builds each alone differently.
        let bounds = self.draw.below(3);
        // Whether a fill is given a strategy, in place of a value: Python takes one of them and
        // refuses both and neither.
        let fill_by_strategy = id == "Expr.fill_null" && self.draw.chance(45);
        // Whether a reinterpretation is given a dtype, in place of `signed`: Python takes one of
        // them and refuses both and neither, which the grid of the forms holds.
        let reinterpret_by_dtype = id == "Expr.reinterpret" && self.draw.chance(45);
        // Whether a sample is given a fraction, in place of a count: Python takes one of them and
        // refuses both, which the grid of the forms holds, so the rule is not drawn as a refusal of
        // its own.
        let sample_by_fraction =
            matches!(id, "Expr.sample" | "Expr.list.sample") && self.draw.chance(45);
        // Whether what a replacement replaces is a literal, which is a scalar, so what it is
        // replaced by must be a scalar too: Polars refuses values of two other lengths.
        let mut replaces_a_literal = self.context == DrawnContext::Pivot;
        for parameter in entry.parameters() {
            if !matches!(parameter.kind(), Kind::Expression(_)) {
                continue;
            }
            let name = parameter.name();
            // A body is no operand, and no class of it is told to the offer. The predicate of
            // `list.filter` is most often one that is a `Boolean`.
            if let Some(over) = parameter.body() {
                let mut body = self.body(over, depth).expression;
                // The predicate of `list.filter` is a `Boolean`, and the body of
                // `cumulative_eval` a scalar, most often.
                let ended = match parameter.body_gives() {
                    BodyGives::Filtered => Some("Expr.is_not_null"),
                    BodyGives::ValuePerPrefix => Some("Expr.last"),
                    BodyGives::Listed | BodyGives::Aggregated | BodyGives::Arrayed => None,
                };
                if let Some(ending) = ended
                    && !self.draw.chance(10)
                {
                    let mut methods = body.methods().to_vec();
                    methods.push(call(ending, Vec::new()));
                    body = Expression::from_parts(body.root().clone(), methods);
                }
                given.push((name, Value::Expression(body)));
                continue;
            }
            let required = parameter.is_needed();
            let given_it = match (id, name) {
                ("Expr.clip", "lower_bound") => bounds != 1,
                ("Expr.clip", "upper_bound") => bounds != 0,
                ("polars.struct", "exprs") => true,
                ("Expr.fill_null", "value") => !fill_by_strategy,
                ("Expr.sample" | "Expr.list.sample", "n") => {
                    !sample_by_fraction && self.draw.chance(70)
                }
                ("Expr.sample" | "Expr.list.sample", "fraction") => sample_by_fraction,
                // A strict replacement without a default is refused where a value is not listed,
                // which depends on the rows, so one is sometimes given none and a limit holds the
                // refusal.
                ("Expr.replace_strict", "default") => !self.draw.chance(12),
                (_, _) if required => true,
                ("Expr.over", "partition_by") => {
                    partitioned = self.draw.chance(80);
                    partitioned
                }
                // A window that is not partitioned is ordered, and `*more_exprs` extends
                // `partition_by` and has no effect without it.
                ("Expr.over", "order_by") => !partitioned || self.draw.chance(35),
                ("Expr.over", "more_exprs") => partitioned && self.draw.chance(6),
                _ => self.draw.chance(30),
            };
            if !given_it {
                continue;
            }
            // The edges of `hist` written as a list, which increase or not, hold a null or not and
            // type as one dtype or not.
            if parameter.list_items() == Some(ListItems::Numeric) && self.draw.chance(40) {
                let edges: &[Value] = self.draw.pick(&[
                    &[],
                    &[Value::Integer(0), Value::Integer(2), Value::Integer(4)],
                    &[Value::Float(0.5), Value::Float(2.5)],
                    &[Value::Float(0.5), Value::Integer(3)],
                    &[Value::Integer(0), Value::Float(2.5)],
                    &[Value::Integer(2), Value::Integer(1)],
                    &[Value::Integer(1), Value::Boolean(None)],
                ]);
                given.push((name, Value::List(edges.to_vec())));
                continue;
            }
            let position = Slot::of_parameter(id, name);
            slots.extend(position);
            let built: Vec<Built> = match (id, name) {
                ("Expr.shift" | "Expr.diff" | "Expr.pct_change", _) => {
                    vec![self.scalar(name == "n")]
                }
                // The values a struct is made of: one to three, of columns, literals and the fields
                // of structs, which are each a field of the struct under the name they are written.
                ("polars.struct", "exprs") => {
                    let count = self.draw.weighted(&[(35, 1_usize), (40, 2), (25, 3)]);
                    (0..count)
                        .map(|_| self.struct_input(slots, depth))
                        .collect()
                }
                // How many values a method keeps, or its offset: a numeric literal, of a dtype or
                // not, which fixes the count that the walk states for the call.
                (
                    "Expr.head" | "Expr.limit" | "Expr.tail" | "Expr.top_k" | "Expr.bottom_k"
                    | "Expr.slice",
                    _,
                ) => vec![self.slice_argument(id, name)],
                // How many values a sample draws, or what share of them: a numeric literal that is
                // small whether or not it draws with replacement, which Polars draws at once and
                // refuses no size of first. The methods that slice take counts far larger.
                ("Expr.sample" | "Expr.list.sample", "n" | "fraction") => {
                    vec![self.sample_size(name)]
                }
                // A quantile is one share from 0 to 1, which Polars refuses a column of for the
                // exact quantile, and a column of numeric values outside the range or holding a
                // null for the approximate one: it is numeric, and the tables
                // measure it as such.
                ("Expr.quantile" | "Expr.approx_quantile", "quantile") => vec![self.share()],
                // Polars builds a string of as many characters as the length casts to, which for a
                // `Datetime` is the microseconds since the Unix epoch: a length that is an
                // expression of any dtype can fill the memory, so it is the integer 1 of a dtype,
                // as a shift's.
                ("Expr.str.pad_start" | "Expr.str.pad_end" | "Expr.str.zfill", "length") => {
                    vec![self.scalar(false)]
                }
                ("Expr.replace" | "Expr.replace_strict", "old") => {
                    let built = self.replaced();
                    replaces_a_literal = built.expression.methods().is_empty()
                        && matches!(built.expression.root(), Root::Call(root)
                            if root.entry_id() == "polars.lit");
                    vec![built]
                }
                ("Expr.replace" | "Expr.replace_strict", "new") if replaces_a_literal => {
                    let literal = self.literal();
                    vec![Built {
                        expression: checked_expression(Root::Call(literal.0), Vec::new())
                            .expect("an expression"),
                        class: literal.1,
                    }]
                }
                ("Expr.dt.offset_by", "by") => {
                    // The durations are strings of the table's: `b`, whose rows are durations where
                    // it is a string column, as the tables measured it.
                    let (literal, class) = if self.draw.chance(70)
                        || matches!(self.context, DrawnContext::Pivot | DrawnContext::JoinOn)
                    {
                        self.string_literal_without_dtype()
                    } else {
                        let name = if self.context == DrawnContext::JoinRight {
                            "rb"
                        } else {
                            "b"
                        };
                        (column(name), self.class_of(name))
                    };
                    vec![Built {
                        expression: checked_expression(Root::Call(literal), Vec::new())
                            .expect("an expression"),
                        class,
                    }]
                }
                // A separator is often a string literal: a pattern where `literal` is false, which
                // is then one Polars cannot compile now and then, and a literal string where it is
                // not.
                ("Expr.str.split" | "Expr.str.split_exact" | "Expr.str.splitn", "by")
                    if self.draw.chance(50) =>
                {
                    let string = if self.draw.chance(40) {
                        self.draw.pick(&INVALID_PATTERNS)
                    } else {
                        self.draw.pick(&VALID_PATTERNS)
                    };
                    let literal = call(
                        "polars.lit",
                        vec![("value", Value::String(string.to_owned()))],
                    );
                    vec![Built {
                        expression: checked_expression(Root::Call(literal), Vec::new())
                            .expect("an expression"),
                        class: Some(Representative::String),
                    }]
                }
                // A duration is often a string literal, which Polars parses as a duration string:
                // one it parses for the period of a truncation or the amount of an offset, or one
                // it does not. Where it is a column it is the one that stands for an argument,
                // whose strings are the durations the tables were measured with: the strings of the
                // other columns are no duration, which Polars refuses at execution, and is no
                // mistake of the tables but of what a duration is given.
                _ if parameter.duration_string().is_some() => {
                    let argument = match self.context {
                        DrawnContext::JoinRight => Some("rb"),
                        DrawnContext::Pivot | DrawnContext::JoinOn => None,
                        _ => Some("b"),
                    };
                    match argument {
                        Some(name) if !self.draw.chance(55) => {
                            vec![Built {
                                expression: checked_expression(
                                    Root::Call(column(name)),
                                    Vec::new(),
                                )
                                .expect("an expression"),
                                class: self.class_of(name),
                            }]
                        }
                        _ => {
                            let string = if self.draw.chance(25) {
                                self.draw.pick(&INVALID_DURATIONS)
                            } else {
                                self.draw.pick(&VALID_DURATIONS)
                            };
                            let literal = call(
                                "polars.lit",
                                vec![("value", Value::String(string.to_owned()))],
                            );
                            vec![Built {
                                expression: checked_expression(Root::Call(literal), Vec::new())
                                    .expect("an expression"),
                                class: Some(Representative::String),
                            }]
                        }
                    }
                }
                // What a replacement puts in place of a match is often a string, with the
                // references to a group of the match that a pattern gives it meaning for.
                ("Expr.str.replace" | "Expr.str.replace_all", "value") if self.draw.chance(50) => {
                    let string = self.draw.pick(&["_", "$1", "${g}", "<$0>", "$$", ""]);
                    let literal = call(
                        "polars.lit",
                        vec![("value", Value::String(string.to_owned()))],
                    );
                    vec![Built {
                        expression: checked_expression(Root::Call(literal), Vec::new())
                            .expect("an expression"),
                        class: Some(Representative::String),
                    }]
                }
                ("Expr.over", "partition_by" | "order_by" | "more_exprs") => {
                    let count = if name == "more_exprs" {
                        1
                    } else {
                        1 + self.draw.below(2)
                    };
                    (0..count).map(|_| self.operand(slots, depth)).collect()
                }
                // The values `is_in` looks up in: a list or an array, or a collection imploded. A
                // collection nested as the value it follows is, a column of its own dtype, is the
                // form Polars deprecates, which the engine refuses and the target does not draw.
                ("Expr.is_in", "other") => vec![self.collection(slots, depth)],
                _ => vec![self.operand(slots, depth)],
            };
            if position.is_some() {
                slots.pop();
            }
            let many = matches!(parameter.shape(), ParamShape::Many);
            for item in &built {
                dtypes.push((name.to_owned(), item.class));
            }
            let value = if many {
                Value::List(
                    built
                        .into_iter()
                        .map(|item| Value::Expression(item.expression))
                        .collect(),
                )
            } else {
                Value::Expression(built.into_iter().next().expect("an operand").expression)
            };
            given.push((name, value));
        }
        if id == "polars.struct" && self.draw.chance(30) {
            // Values given a name of their own, which a field is named by.
            let count = 1 + self.draw.below(2);
            let mut pairs = Vec::new();
            for _ in 0..count {
                let name = (*self.draw.pick(&NAMED_VALUES)).to_owned();
                let built = self.struct_input(slots, depth);
                if let Some(input) = self.made_of.last_mut() {
                    input.name = Some(name.clone());
                }
                dtypes.push(("named_exprs".to_owned(), built.class));
                pairs.push((
                    Value::Columns(vec![name]),
                    Value::Expression(built.expression),
                ));
            }
            given.push(("named_exprs", Value::Pairs(pairs)));
        }
        given.extend(self.options(entry));
        if fill_by_strategy
            && let Some(Kind::Choice(words)) = entry
                .parameters()
                .iter()
                .find(|parameter| parameter.name() == "strategy")
                .map(dageist_catalog::Parameter::kind)
        {
            given.push((
                "strategy",
                Value::Choice((*self.draw.pick(words)).to_owned()),
            ));
        }
        given.extend(self.dtype_arguments(entry));
        if id == "Expr.reinterpret" {
            // The Boolean a step always gives is drawn as true or false, never as `None`, and the
            // dtype is given instead, so that the call gives exactly one of the two.
            given.retain(|(name, _)| !matches!(*name, "signed" | "dtype"));
            if reinterpret_by_dtype {
                let class = self.draw.pick(&literal_classes());
                given.push((
                    "dtype",
                    dtype_value(class).expect("a class of the document"),
                ));
            } else {
                given.push(("signed", Value::Boolean(Some(self.draw.chance(50)))));
            }
        }
        given.extend(self.struct_arguments(entry, receiver_fields));
        given.extend(self.numbers(entry, &given));
        given.extend(self.windows(entry));
        given.extend(self.rolled(entry));
        given.extend(self.strings(entry));
        given.extend(self.patterns(entry));
        given.extend(self.excluded_names(entry));
        given.extend(self.time_zones(entry));
        given.extend(self.bins(entry));
        if id == "Expr.over" {
            let ordered = given.iter().any(|(name, _)| *name == "order_by");
            let optioned = given
                .iter()
                .any(|(name, _)| matches!(*name, "descending" | "nulls_last" | "mapping_strategy"));
            // The option table measures `over`'s options with something to
            // order by.
            if optioned && !ordered {
                let key = if self.context == DrawnContext::Pivot {
                    call(
                        "polars.lit",
                        vec![
                            ("value", Value::Integer(1)),
                            ("dtype", dtype_value(Representative::Int64).expect("Int64")),
                        ],
                    )
                } else if self.context == DrawnContext::JoinRight {
                    column("rk")
                } else if self.context == DrawnContext::JoinOn {
                    column("u")
                } else {
                    column("k")
                };
                given.push((
                    "order_by",
                    Value::List(vec![Value::Expression(
                        checked_expression(Root::Call(key), Vec::new()).expect("an expression"),
                    )]),
                ));
                dtypes.push(("order_by".to_owned(), Some(Representative::Int64)));
            }
        }
        let call = checked_call(entry, given).ok()?;
        Some((call, dtypes))
    }

    /// The numeric values a method is given for its integer and float parameters: the decimal
    /// places a rounding keeps and the significant figures it keeps, how many nulls in a row a fill
    /// fills, and the tolerances of a comparison. The values are those that Polars accepts: a
    /// number of significant figures below one is refused at execution, for every dtype alike,
    /// and so is a tolerance below zero, which the tables, measured with two figures and the
    /// defaults, do not say. The decimal places include those from which Polars leaves a float
    /// as it is, which differ for each width of float. A limit is given only to a fill that
    /// takes one: a fill by a strategy that moves along the rows, which Python refuses it
    /// beside any other.
    fn numbers(
        &mut self,
        entry: &'static Entry,
        given: &[(&'static str, Value)],
    ) -> Vec<(&'static str, Value)> {
        let moves_along = given.iter().any(|(name, value)| {
            *name == "strategy"
                && matches!(value, Value::Choice(word) if word == "forward" || word == "backward")
        });
        let mut numbers = Vec::new();
        // The four ways of giving a decay are exclusive: exactly one is given, with a value in its
        // own range, which Python takes. The refusals of no decay, of several and of a value out
        // of range are held by the grid of the decays.
        let decays: Vec<_> = entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.decay().is_some() && parameter.offered())
            .collect();
        if !decays.is_empty() {
            let parameter = self.draw.pick(&decays);
            let value = match parameter.decay().expect("a decay") {
                Decay::Com => self.draw.pick(&[0.0, 0.5, 1.0, 3.0]),
                Decay::Span => self.draw.pick(&[1.0, 2.0, 3.0, 10.0]),
                Decay::HalfLife => self.draw.pick(&[0.5, 1.0, 2.5]),
                Decay::Alpha => self.draw.pick(&[0.1, 0.5, 1.0]),
            };
            numbers.push((parameter.name(), Value::Float(value)));
        }
        for parameter in entry.parameters() {
            let kind = parameter.kind();
            if kind != Kind::Value(ValueType::Integer) && kind != Kind::Value(ValueType::Float) {
                continue;
            }
            if !parameter.offered() || parameter.decay().is_some() {
                continue;
            }
            if !parameter.is_needed() && !self.draw.chance(40) {
                continue;
            }
            let name = parameter.name();
            if entry.id().as_str() == "Expr.fill_null" && name == "limit" && !moves_along {
                continue;
            }
            let value = match name {
                "digits" => Value::Integer(self.draw.pick(&[1, 2, 3, 6, 15, 40])),
                "decimals" => Value::Integer(self.draw.pick(&[0, 1, 2, 3, 5, 12, 50, 310, 400])),
                "limit" => Value::Integer(self.draw.pick(&[0, 1, 2, 5])),
                // The index of the group `extract` takes: the whole match, a group, or one the
                // pattern lacks, which Polars gives a null for.
                "group_index" => Value::Integer(self.draw.pick(&[0, 1, 2, 5])),
                // Every nth value from an offset that `gather_every` takes: Polars refuses every
                // 0th.
                "n" if entry.id().as_str() == "Expr.gather_every" => {
                    Value::Integer(self.draw.pick(&[1, 2, 2, 3, 5]))
                }
                "offset" if entry.id().as_str() == "Expr.gather_every" => {
                    Value::Integer(self.draw.pick(&[0, 0, 1, 2, 4]))
                }
                // How many parts a string is split into: zero, some, and many, which
                // Polars refuses below zero as a number of parts.
                "n" if matches!(
                    entry.id().as_str(),
                    "Expr.str.split_exact" | "Expr.str.splitn"
                ) =>
                {
                    Value::Integer(self.draw.pick(&[0, 0, 1, 1, 2, 2, 3, 4, 7]))
                }
                // How many matches `replace` replaces: zero, some, or, below zero, all of them.
                "n" => Value::Integer(self.draw.pick(&[-1, 0, 1, 1, 2, 3])),
                // The width of the arrays `to_array` makes of lists: zero, some, and more than a
                // list holds, which Polars refuses where a list has another number of values.
                "width" => Value::Integer(self.draw.pick(&[0, 1, 2, 2, 3, 5])),
                // The shapes of `reshape`: inferred and fixed dimensions that the three rows fill
                // or not, a zero, and none, which the rule refuses.
                "dimensions" => {
                    let shape: &[i64] = self.draw.pick(&[
                        &[-1],
                        &[3],
                        &[1],
                        &[-1, 1],
                        &[-1, 3],
                        &[3, 1],
                        &[-1, 0],
                        &[3, 0],
                        &[],
                    ]);
                    Value::List(shape.iter().copied().map(Value::Integer).collect())
                }
                // The bins `hist` counts into: none, some, and a negative count, which the rule
                // refuses.
                "bin_count" => Value::Integer(self.draw.pick(&[-1, 0, 1, 3, 3, 10])),
                // The seed of a random rank: Polars takes any unsigned integer.
                "seed" => Value::Integer(self.draw.pick(&[0, 1, 7, 12345])),
                "abs_tol" | "rel_tol" => Value::Float(self.draw.pick(&[0.0, 0.5, 1e-9, 1.0])),
                // The delta degrees of freedom of a variance: zero, the default, and counts that
                // leave no value to divide by, up to the largest an unsigned byte holds.
                "ddof" => Value::Integer(self.draw.pick(&[0, 1, 1, 2, 3, 255])),
                // The count of values of a rolling window: one value or more, which Polars takes
                // for every statistic. The rank of a window of no values panics where the values
                // hold a null, which the grid of the settings holds, so it is not drawn here.
                "window_size" if entry.id().as_str() == "Expr.rolling_rank" => {
                    Value::Integer(self.draw.pick(&[1, 2, 2, 3, 5]))
                }
                "window_size" => Value::Integer(self.draw.pick(&[0, 1, 2, 2, 3, 5])),
                // The samples a window needs to give a value: zero, some, and more than a short
                // window holds, which Polars refuses and the rule of the samples names.
                "min_samples" => Value::Integer(self.draw.pick(&[0, 1, 1, 2, 3, 5])),
                // The share a rolling quantile takes, from 0 to 1.
                "quantile" => Value::Float(self.draw.pick(&[0.0, 0.25, 0.5, 0.9, 1.0])),
                // The base of an entropy's logarithm.
                "base" => Value::Float(self.draw.pick(&[2.0, 10.0, std::f64::consts::E, 0.5])),
                // The rank error of an approximate quantile, as a share of the rows: Polars takes
                // one from 2^-32 up to but not including 1.
                "error" => Value::Float(self.draw.pick(&[0.001, 0.01, 0.1, 0.5])),
                // The digits a decimal parse of a string holds after the point, of the 38 it holds:
                // Polars refuses one past them, and Python one below zero, which the grid of the
                // settings holds.
                "scale" => Value::Integer(self.draw.pick(&[0, 1, 2, 10, 38])),
                // The characters that `cat.slice` takes from either end, and a negative length,
                // which Python refuses.
                "offset" if entry.id().as_str() == "Expr.cat.slice" => {
                    Value::Integer(self.draw.pick(&[-9, -1, 0, 1, 9]))
                }
                "length" if entry.id().as_str() == "Expr.cat.slice" => {
                    Value::Integer(self.draw.pick(&[-1, 0, 1, 2, 9]))
                }
                // The index of a field of a struct, counted from either end: within a struct of
                // one or two fields, and past it.
                "item" => Value::Integer(self.draw.pick(&[0, 0, 1, -1, -2, 2, -3])),
                other => panic!("the generator does not know what to give {other}"),
            };
            numbers.push((name, value));
        }
        numbers
    }

    /// The length of the window of a rolling method of a key: a count of rows, which an integer key
    /// takes, and a duration, which a `Date` and a `Datetime` take, and a string that is no
    /// duration. The key decides which Polars reads, and the draw does not know the key's class.
    /// The half life of an exponentially weighted method of a key is a duration, which it must be
    /// given.
    fn windows(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        entry
            .parameters()
            .iter()
            .filter(|parameter| {
                parameter.kind() == Kind::Duration
                    && matches!(parameter.name(), "window_size" | "half_life")
            })
            .map(|parameter| {
                // The length in which a weight falls to a half is a duration that is no month, and
                // no count of rows.
                let text = if parameter.name() == "half_life" {
                    self.draw
                        .pick(&["1d", "2d", "6h", "1h", "1h30m", "1w", "0d"])
                } else {
                    self.draw.pick(&[
                        "1i", "2i", "2i", "3i", "1d", "2d", "2d", "1h", "1w", "1mo", "0d", "xyz",
                    ])
                };
                (parameter.name(), Value::Duration(text.to_owned()))
            })
            .collect()
    }

    /// The index column and the durations of `Expr.rolling`: an integer column of the case that
    /// is sorted and holds no null, a `period` of counts of it, one that is zero and one that an
    /// integer index refuses, and at times an `offset`. The guard holds back a `period` of zero
    /// where Polars does not check it.
    fn rolled(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        if entry.id().as_str() != EXPR_ROLLING {
            return Vec::new();
        }
        let index = if self.context == DrawnContext::JoinRight {
            "rk"
        } else {
            self.draw.pick(&["u", "k"])
        };
        let mut given = vec![
            ("index_column", Value::Columns(vec![index.to_owned()])),
            (
                "period",
                Value::Duration(
                    self.draw
                        .pick(&["1i", "2i", "2i", "3i", "0i", "2d"])
                        .to_owned(),
                ),
            ),
        ];
        if self.draw.chance(30) {
            let offset = self.draw.pick(&["0i", "-1i", "1i", "-2i"]);
            given.push(("offset", Value::Duration(offset.to_owned())));
        }
        given
    }

    /// The strings a method is given for the parameters that take one: what `join` puts between the
    /// values it joins, and the one character that `pad_start` and `pad_end` add. A fill character
    /// is one character, as Python's binding takes it, and the others, which differ in how many
    /// bytes they take, show the lengths in characters and in bytes apart.
    fn strings(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        let mut strings = Vec::new();
        for parameter in entry.parameters() {
            if parameter.kind() != Kind::Value(ValueType::String)
                || is_named_by_struct_arguments(entry.id().as_str(), parameter.name())
                || (!parameter.is_needed() && !self.draw.chance(50))
            {
                continue;
            }
            let name = parameter.name();
            let value = match name {
                "delimiter" | "separator" => self.draw.pick(&["", "-", ", ", "é", "ab"]),
                "fill_char" => self.draw.pick(&["*", "0", " ", "é", "-"]),
                // How a `Datetime` is formatted: ISO in its two forms, and the formats of the
                // calendar and of the clock, some of which a `Date` or a `Time` has no
                // part for.
                "format" => self.draw.pick(&FORMATS),
                // The path of a JSON match: paths Polars reads, and some it cannot compile, which
                // it refuses whatever the string.
                "json_path" => self.draw.pick(&["$.a", "$", "$[0]", "$..a", "a", "", "$."]),
                // What `format` writes: placeholders for the expressions it is given, which the
                // draw does not know the number of, and the braces that are no placeholder, which
                // Polars reads as the doubled one and refuses as the lone one.
                "f_string" => self.draw.pick(&[
                    "{}", "{}", "{} {}", "[{}]", "{}-{}-{}", "{{}}", "{{}} {}", "text", "{", "}",
                    "{} }", "",
                ]),
                // The name `alias` gives and the string that the methods of `name` add, strip or
                // put in place of a match: letters, some that a name may hold, one that changes
                // with the case and the empty string.
                "name" | "prefix" | "suffix" | "value" => self
                    .draw
                    .pick(&["a", "b", "k", "p_", "_s", "zz", "A", "É", "", "$1"]),
                other => panic!("the generator does not know what to give {other}"),
            };
            strings.push((name, Value::String(value.to_owned())));
        }
        strings
    }

    /// The patterns a method is given for the parameters that take one, drawn from a small fixed
    /// set: regular expressions with groups, named groups, classes, anchors and flags, and some
    /// that Polars cannot compile, so that the refusal of a pattern is checked as the pattern is.
    /// One that is no regular expression is a literal string where `literal` is set, which is drawn
    /// apart from it.
    fn patterns(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.kind() == Kind::Pattern)
            .map(|parameter| {
                let text = if self.draw.chance(25) {
                    self.draw.pick(&INVALID_PATTERNS)
                } else {
                    self.draw.pick(&VALID_PATTERNS)
                };
                (parameter.name(), Value::Pattern(text.to_owned()))
            })
            .collect()
    }

    /// Where the bins of a binning method are, a count or a list, and its labels: `False`, or
    /// as many as the bins or one fewer, which the rule refuses. The counts are within the bounds
    /// and past them, and the breakpoints and the fractions in order and out of order.
    fn bins(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        let Some(parameter) = bin_parameter(entry.id().as_str()) else {
            return Vec::new();
        };
        let (given, bins) = if self.draw.chance(40) {
            let count = self.draw.pick(&[0, 1, 2, 2, 3, 100_001]);
            (Value::Integer(count), count)
        } else if parameter == "intervals" {
            let breaks: &[i64] =
                self.draw
                    .pick(&[&[], &[1], &[1, 3], &[3, 1], &[1, 1], &[0, 2, 4]]);
            let strings = self.draw.chance(25);
            let items = breaks
                .iter()
                .map(|value| {
                    if strings {
                        Value::String(value.to_string())
                    } else {
                        Value::Integer(*value)
                    }
                })
                .collect();
            (Value::List(items), breaks.len() as i64 + 1)
        } else {
            let fractions: &[f64] = self.draw.pick(&[
                &[],
                &[0.5],
                &[0.25, 0.75],
                &[0.75, 0.25],
                &[0.0, 1.0],
                &[1.5],
            ]);
            let items = fractions.iter().copied().map(Value::Float).collect();
            (Value::List(items), fractions.len() as i64 + 1)
        };
        let labels = if self.draw.chance(50) || bins > 4 {
            Value::Boolean(Some(false))
        } else {
            let count = if self.draw.chance(15) { bins - 1 } else { bins };
            Value::List(
                ["a", "b", "c", "d"]
                    .iter()
                    .take(usize::try_from(count).unwrap_or(0))
                    .map(|label| Value::String((*label).to_owned()))
                    .collect(),
            )
        };
        vec![(parameter, given), ("labels", labels)]
    }

    /// The names `exclude` is given: one that the table may or may not hold.
    fn excluded_names(&mut self, entry: &'static Entry) -> Option<(&'static str, Value)> {
        (entry.id().as_str() == "Expr.exclude").then(|| {
            let name: &str = self.draw.pick(&["a", "b", "k", "zz"]);
            ("columns", Value::Columns(vec![name.to_owned()]))
        })
    }

    /// The time zones a method is given for the parameters that take one, which it must be given:
    /// names of the database and fixed offsets that Polars reads, strings that it does not, and
    /// `None`, for a method that takes it off.
    fn time_zones(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.kind() == Kind::TimeZone)
            .map(|parameter| {
                let value = if parameter.takes_no_time_zone() && self.draw.chance(15) {
                    Value::TimeZone(None)
                } else if self.draw.chance(18) {
                    Value::TimeZone(Some(self.draw.pick(&INVALID_TIME_ZONES).to_owned()))
                } else {
                    Value::TimeZone(Some(self.draw.pick(&VALID_TIME_ZONES).to_owned()))
                };
                (parameter.name(), value)
            })
            .collect()
    }

    /// The dtypes a method is given for the parameters that take one: the dtype a cast gives,
    /// which it must be given, and the dtype a replacement is asked to give, which it sometimes is.
    fn dtype_arguments(&mut self, entry: &'static Entry) -> Vec<(&'static str, Value)> {
        let mut dtypes = Vec::new();
        for parameter in entry.parameters() {
            if parameter.kind() != Kind::Dtype {
                continue;
            }
            if !parameter.is_needed() && !self.draw.chance(25) {
                continue;
            }
            let class = self.draw.pick(&literal_classes());
            dtypes.push((
                parameter.name(),
                dtype_value(class).expect("a class of the document"),
            ));
        }
        dtypes
    }

    /// What a replacement replaces: a column of the table whose values are all different, or a
    /// literal, which is a scalar. Polars accepts no other column as what is replaced. A column
    /// that holds a value twice is refused at execution, which depends on the rows.
    fn replaced(&mut self) -> Built {
        let names: &[&str] = match self.context {
            DrawnContext::JoinRight => &["ra", "rb"],
            DrawnContext::JoinOn => &["u", "a"],
            DrawnContext::Pivot => &[],
            _ => &["a", "b", "u"],
        };
        if names.is_empty() || self.draw.chance(40) {
            let literal = self.literal();
            return Built {
                expression: checked_expression(Root::Call(literal.0), Vec::new())
                    .expect("an expression"),
                class: literal.1,
            };
        }
        let name: &str = self.draw.pick(names);
        Built {
            expression: checked_expression(Root::Call(column(name)), Vec::new()).expect("a column"),
            class: self.class_of(name).or(Some(Representative::Int64)),
        }
    }

    // -----------------------------------------------------------------------
    // Structs

    /// The fields of the struct column `name` of the sample tables, as the walk reads them from the
    /// schema, or `None` for a column that is no struct: the fields the case names, or the ones the
    /// tables measured.
    fn column_fields(&self, name: &str) -> Option<Fieldset> {
        if self.class_of(name) != Some(Representative::Struct) {
            return None;
        }
        let drawn = match name {
            "a" | "ra" => &self.structs.receiver,
            _ => &self.structs.argument,
        };
        Some(drawn.clone().unwrap_or_else(measured_fields))
    }

    /// The fields of the struct that an expression has, where its root `root` is a column or the
    /// values of a group that are one.
    fn fields_of_root(&self, root: &Call) -> Option<Fields> {
        let set = match root.entry_id() {
            "polars.col" => match root.argument("name") {
                Some(Value::Columns(names)) => self.column_fields(names.first()?)?,
                _ => return None,
            },
            "polars.element" if self.receiver == Representative::Struct => self
                .structs
                .receiver
                .clone()
                .unwrap_or_else(measured_fields),
            _ => return None,
        };
        set.as_walked()
    }

    /// The fields of the struct that `expression` gives, where it is a column or a field of a
    /// column that holds a struct of fields of its own.
    fn fields_of(&self, expression: &Expression) -> Option<Fields> {
        let Root::Call(root) = expression.root() else {
            return None;
        };
        let mut set = match root.argument("name") {
            Some(Value::Columns(names)) if root.entry_id() == "polars.col" => {
                self.column_fields(names.first()?)?
            }
            _ => return None,
        };
        for method in expression.methods() {
            if method.entry_id() != "Expr.struct.field" {
                return None;
            }
            let Some(Value::Field(name)) = method.argument("name") else {
                return None;
            };
            let FieldDtype::Struct(inner) = set.iter().find(|field| field.name() == name)?.dtype()
            else {
                return None;
            };
            set = inner.clone();
        }
        set.as_walked()
    }

    /// The name of a field a call reads or drops: one of the fields where they are known, mostly,
    /// and a name that is none of them otherwise.
    fn field_name(&mut self, fields: Option<&Fields>) -> String {
        let names: Vec<&str> = fields
            .map(|fields| fields.names().collect())
            .unwrap_or_default();
        let real = if names.is_empty() {
            self.draw.chance(30)
        } else {
            self.draw.chance(72)
        };
        if real {
            if names.is_empty() {
                (*self.draw.pick(&FIELD_NAMES)).to_owned()
            } else {
                (*self.draw.pick(&names)).to_owned()
            }
        } else {
            (*self.draw.pick(&ABSENT_NAMES)).to_owned()
        }
    }

    /// `count` names for fields: new ones or those that a field has, no two alike, unless `repeats`
    /// in a hundred times one is given twice, as Polars refuses.
    fn field_names(
        &mut self,
        count: usize,
        fields: Option<&Fields>,
        repeats: usize,
    ) -> Vec<String> {
        let own: Vec<&str> = fields
            .map(|fields| fields.names().collect())
            .unwrap_or_default();
        let mut pool: Vec<&str> = FIELD_NAMES.to_vec();
        let mut names: Vec<String> = Vec::new();
        for _ in 0..count {
            let taken = |name: &&str| !names.iter().any(|before| before == name);
            let name = if !own.is_empty() && self.draw.chance(25) {
                let available: Vec<&str> = own.iter().copied().filter(taken).collect();
                (!available.is_empty()).then(|| self.draw.pick(&available))
            } else {
                None
            };
            let name = name.unwrap_or_else(|| {
                if pool.is_empty() {
                    "extra"
                } else {
                    pool.remove(self.draw.below(pool.len()))
                }
            });
            pool.retain(|left| *left != name);
            names.push(name.to_owned());
        }
        if repeats > 0 && names.len() >= 2 && self.draw.chance(repeats) {
            let from = self.draw.below(names.len());
            let to = self.draw.below(names.len());
            names[to] = names[from].clone();
        }
        names
    }

    /// An expression a struct is made of: a column, a literal, an expression, or a field of a
    /// struct that is read, which gives a field its own name.
    fn struct_input(&mut self, slots: &mut Vec<Slot>, depth: usize) -> Built {
        let in_group =
            self.context == DrawnContext::Pivot && self.receiver == Representative::Struct;
        let columns: Vec<&str> = self
            .context
            .columns()
            .iter()
            .copied()
            .filter(|name| self.class_of(name) == Some(Representative::Struct))
            .collect();
        let built = if (in_group || !columns.is_empty()) && self.draw.chance(40) {
            let (root, set) = if in_group {
                (
                    call("polars.element", Vec::new()),
                    self.structs
                        .receiver
                        .clone()
                        .unwrap_or_else(measured_fields),
                )
            } else {
                let name = self.draw.pick(&columns);
                (column(name), self.column_fields(name).expect("a struct"))
            };
            let names: Vec<&str> = set.names();
            let name = if names.is_empty() || self.draw.chance(15) {
                (*self.draw.pick(&ABSENT_NAMES)).to_owned()
            } else {
                // Only the fields of the struct itself are read of it, not those inside its fields.
                let own: Vec<&Field> = set.iter().collect();
                own[self.draw.below(own.len())].name().to_owned()
            };
            let class =
                set.iter()
                    .find(|field| field.name() == name)
                    .map(|field| match field.dtype() {
                        FieldDtype::Scalar(inner) => inner.class(),
                        FieldDtype::List(inner) => Representative::List(*inner),
                        FieldDtype::Struct(_) => Representative::Struct,
                    });
            Built {
                expression: checked_expression(
                    Root::Call(root),
                    vec![call(
                        "Expr.struct.field",
                        vec![("name", Value::Field(name))],
                    )],
                )
                .expect("a field read"),
                class,
            }
        } else if self.draw.chance(70) {
            self.operand(slots, depth)
        } else {
            let literal = self.literal();
            Built {
                expression: checked_expression(Root::Call(literal.0), Vec::new())
                    .expect("an expression"),
                class: literal.1,
            }
        };
        self.made_of.push(MadeOf {
            name: output_name_of(&built.expression),
            class: built.class,
            fields: self.fields_of(&built.expression),
        });
        built
    }

    /// What a call that reads, names or makes the fields of a struct is given beside its
    /// expressions: the names, drawn as the fields it is judged against are, and the names of a
    /// count of values. `fields` are those of the struct it follows, where they are known.
    fn struct_arguments(
        &mut self,
        entry: &'static Entry,
        fields: Option<&Fields>,
    ) -> Vec<(&'static str, Value)> {
        match entry.id().as_str() {
            "Expr.struct.field" => {
                vec![("name", Value::Field(self.field_name(fields)))]
            }
            "Expr.struct.drop" => {
                let count = self
                    .draw
                    .weighted(&[(12, 0_usize), (40, 1), (30, 2), (18, 3)]);
                let mut names: Vec<String> = (0..count).map(|_| self.field_name(fields)).collect();
                if names.len() >= 2 && self.draw.chance(10) {
                    names[1] = names[0].clone();
                }
                vec![(
                    "names",
                    Value::List(names.into_iter().map(Value::Field).collect()),
                )]
            }
            "Expr.struct.rename_fields" => {
                let known = fields.map(Fields::len);
                let count = match known {
                    Some(known) => match self.draw.below(100) {
                        0..=54 => known,
                        55..=69 => known + 1,
                        70..=84 => known.saturating_sub(1),
                        85..=92 => 0,
                        _ => known + 2,
                    },
                    None => self
                        .draw
                        .weighted(&[(5, 0_usize), (30, 1), (35, 2), (20, 3), (10, 4)]),
                };
                let names = self.field_names(count, fields, 14);
                vec![(
                    "names",
                    Value::List(names.into_iter().map(Value::String).collect()),
                )]
            }
            "Expr.value_counts" if self.draw.chance(45) => {
                // The name of the count, or one that a column or the count has already.
                let name =
                    self.draw
                        .pick(&["count", "proportion", "a", "b", "n", "x", "total", "count"]);
                vec![("name", Value::String(name.to_owned()))]
            }
            "Expr.list.to_struct" => {
                let count = self
                    .draw
                    .weighted(&[(4, 0_usize), (25, 1), (35, 2), (25, 3), (11, 4)]);
                // A name given twice is never drawn: Polars' schema resolution makes one field of
                // it and execution makes two of one name, which no column can hold, where the
                // editor refuses it.
                let names = self.field_names(count, None, 0);
                vec![(
                    "fields",
                    Value::List(names.into_iter().map(Value::String).collect()),
                )]
            }
            "Expr.arr.to_struct" if self.draw.chance(55) => {
                // The arrays of the sample are two wide: names of the width, fewer and more.
                let count = self
                    .draw
                    .weighted(&[(20, 1_usize), (45, 2), (25, 3), (10, 4)]);
                let names = self.field_names(count, None, 0);
                vec![(
                    "fields",
                    Value::List(names.into_iter().map(Value::String).collect()),
                )]
            }
            _ => Vec::new(),
        }
    }

    fn string_literal_without_dtype(&mut self) -> (Call, Option<Representative>) {
        (
            call(
                "polars.lit",
                vec![("value", Value::String("1d".to_owned()))],
            ),
            Some(Representative::String),
        )
    }
}

/// The counts a sample is drawn given, of at most 12.
const SAMPLED_COUNTS: [i64; 8] = [0, 1, 1, 2, 3, 5, 7, 12];

/// The fractions a sample is drawn given, of at most 3.0.
const SAMPLED_FRACTIONS: [f64; 9] = [-0.5, 0.0, 0.25, 0.5, 0.9, 1.0, 1.5, 2.0, 3.0];

/// The names a value that a struct is made of is given: those of the columns and of the fields of
/// the sample, and a word.
const NAMED_VALUES: [&str; 7] = ["a", "b", "x", "literal", "n", "total", "k"];

/// The fields of the struct that the tables were measured on, which a column of the class `Struct`
/// has where a case names no others.
fn measured_fields() -> Fieldset {
    Fieldset::new(vec![
        Field::new("x", FieldDtype::Scalar(Inner::Int64)),
        Field::new("y", FieldDtype::Scalar(Inner::String)),
    ])
    .expect("two names")
}

/// Whether the parameter `name` of the entry `id` is given its names where the arguments of a call
/// that names fields are drawn, and not where the strings of the others are.
fn is_named_by_struct_arguments(id: &str, name: &str) -> bool {
    matches!(
        (id, name),
        ("Expr.struct.rename_fields", "names")
            | ("Expr.list.to_struct" | "Expr.arr.to_struct", "fields")
            | ("Expr.value_counts", "name")
    )
}

/// The name the values of an expression with the root `root` are written under, as Polars names
/// the output: a column's, the literal's `literal`, and `None` for what an expression does not
/// name.
fn output_name_of_root(root: &Call) -> Option<String> {
    match root.entry_id() {
        "polars.col" => match root.argument("name") {
            Some(Value::Columns(names)) => names.first().cloned(),
            _ => None,
        },
        "polars.lit" => Some("literal".to_owned()),
        _ => None,
    }
}

/// The name an expression's values are written under: that of its root, or of the last field
/// it reads, then what the calls of `alias` and of `name` do to it. What a pattern and the column
/// `keep` finds decide is not told.
fn output_name_of(expression: &Expression) -> Option<String> {
    let Root::Call(root) = expression.root() else {
        return None;
    };
    let mut name = output_name_of_root(root);
    for method in expression.methods() {
        let string_argument = |parameter: &str| match method.argument(parameter) {
            Some(Value::String(string)) => Some(string.clone()),
            _ => None,
        };
        name = match method.entry_id() {
            "Expr.struct.field" => match method.argument("name") {
                Some(Value::Field(read)) => Some(read.clone()),
                _ => name,
            },
            "Expr.alias" => string_argument("name"),
            "Expr.name.prefix" => name
                .zip(string_argument("prefix"))
                .map(|(name, string)| string + &name),
            "Expr.name.suffix" => name
                .zip(string_argument("suffix"))
                .map(|(name, string)| name + &string),
            "Expr.name.strip_prefix" => {
                name.zip(string_argument("prefix")).map(|(name, string)| {
                    name.strip_prefix(string.as_str())
                        .unwrap_or(&name)
                        .to_owned()
                })
            }
            "Expr.name.strip_suffix" => {
                name.zip(string_argument("suffix")).map(|(name, string)| {
                    name.strip_suffix(string.as_str())
                        .unwrap_or(&name)
                        .to_owned()
                })
            }
            "Expr.name.to_lowercase" => name.map(|name| name.to_lowercase()),
            "Expr.name.to_uppercase" => name.map(|name| name.to_uppercase()),
            "Expr.name.keep" | "Expr.name.replace" => None,
            _ => name,
        };
    }
    name
}

/// The names a call is given, each by its parameter, as the walk tells the tables of them: the
/// fields it reads or drops, the names it gives fields and a count.
fn names_of(call: &Call) -> Vec<(&'static str, &str)> {
    let mut names = Vec::new();
    for parameter in entry_of(call).parameters() {
        if !matches!(
            parameter.kind(),
            Kind::Field | Kind::Value(ValueType::String)
        ) {
            continue;
        }
        let Some(value) = call.argument(parameter.name()) else {
            continue;
        };
        let items: Vec<&Value> = match value {
            Value::List(items) => items.iter().collect(),
            one => vec![one],
        };
        for item in items {
            if let Value::Field(name) | Value::String(name) = item {
                names.push((parameter.name(), name.as_str()));
            }
        }
    }
    names
}

/// The integers a call is given, each by its parameter.
fn integers_of(call: &Call) -> Vec<(&'static str, i64)> {
    entry_of(call)
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == Kind::Value(ValueType::Integer))
        .filter_map(|parameter| match call.argument(parameter.name())? {
            Value::Integer(number) => Some((parameter.name(), *number)),
            _ => None,
        })
        .collect()
}

/// Patterns Polars compiles: with and without groups, named groups in both of Rust's spellings,
/// classes, anchors, alternation, flags, an empty pattern and a literal string.
const VALID_PATTERNS: [&str; 14] = [
    "a",
    "(a)",
    "(?<g>a)",
    r"(\d)(\w)?",
    "[a-z]+",
    "^1",
    "d$",
    r"\d+",
    ".",
    "(?i)D",
    "(?P<x>\\d)(?P<y>d)",
    "a|d",
    "",
    "x*",
];

/// Patterns Polars cannot compile, each for a reason of its own: an unclosed group and class, a
/// repetition that ends before it begins, a name that is no name, a group named twice, a flag and
/// a property that do not exist, an escape at the end, and a repetition with nothing to repeat.
const INVALID_PATTERNS: [&str; 10] = [
    "(",
    "[a",
    "a{2,1}",
    "(?<1>a)",
    "(?<n>a)(?<n>d)",
    "(?z)a",
    r"\p{Nothing}",
    "\\",
    "*a",
    "a)",
];

/// Durations Polars parses: strings with one unit, with two units or with a sign. A method that
/// truncates or rounds refuses some of them for a reason of its own, which a limit holds.
const VALID_DURATIONS: [&str; 12] = [
    "1d", "1h", "30m", "1mo", "1w", "1y", "1q", "500ms", "1s", "2d12h", "+1d", "-1d",
];

/// Durations Polars does not read, each for a reason of its own: no amount, no unit, a float
/// amount, a unit that does not exist and one in the wrong case, a second sign, a space, and an
/// amount too large to hold.
const INVALID_DURATIONS: [&str; 9] = [
    "d",
    "1",
    "1.5d",
    "1x",
    "1D",
    "1d-1h",
    "1 d",
    "1d ",
    "99999999999y",
];

/// Time zones Polars reads: with and without daylight saving, with a half hour, as a fixed offset
/// and as the zone of the database that has it.
const VALID_TIME_ZONES: [&str; 8] = [
    "UTC",
    "Europe/Berlin",
    "America/New_York",
    "Asia/Kolkata",
    "Australia/Lord_Howe",
    "Etc/GMT+5",
    "+01:00",
    "EST",
];

/// Time zones Polars does not read: a name that is no time zone, one in the wrong case, one with a
/// space and one that is the letter of an offset.
const INVALID_TIME_ZONES: [&str; 4] = ["Not/AZone", "europe/berlin", "America/New_York ", "Z"];

/// Whether the entry parses a string as a time or an integer, which the rows decide.
fn reads_strings(id: &str) -> bool {
    matches!(
        id,
        "Expr.str.strptime"
            | "Expr.str.to_date"
            | "Expr.str.to_datetime"
            | "Expr.str.to_integer"
            | "Expr.str.to_time"
    )
}

/// Formats a `Datetime` is formatted by: the two ISO forms, the date, the clock, the names of the
/// day and of the month, the day of the year, a string with no format specifier, and two that
/// Polars parses none in: a percent sign at the end and a specifier that does not exist.
const FORMATS: [&str; 11] = [
    "iso",
    "iso:strict",
    "%Y-%m-%d",
    "%H:%M:%S",
    "%A %d %B %Y",
    "%j",
    "%F %T%.f",
    "text",
    "%Y",
    "%",
    "%Q",
];

/// The class every value of a condition has, when they have the same one.
fn unify(values: &[Option<Representative>]) -> Option<Representative> {
    let first = (*values.first()?)?;
    values
        .iter()
        .all(|value| *value == Some(first))
        .then_some(first)
}

/// The options `call` was given, each by the parameter and its word as the option table writes it,
/// which `offer` is asked with: a Boolean, a choice, and a dtype by the name of its class.
fn option_words(call: &Call) -> Vec<(String, String)> {
    let entry = entry_of(call);
    call.arguments()
        .iter()
        .filter(|given| {
            entry.parameters().iter().any(|parameter| {
                parameter.name() == given.parameter()
                    && matches!(
                        parameter.kind(),
                        Kind::Boolean | Kind::Choice(_) | Kind::Dtype
                    )
            })
        })
        .filter_map(|given| {
            let word = match given.value() {
                Value::Boolean(Some(true)) => "true".to_owned(),
                Value::Boolean(Some(false)) => "false".to_owned(),
                Value::Boolean(None) => "unset".to_owned(),
                Value::Choice(word) => word.clone(),
                Value::Dtype(dtype) => Representative::of(dtype.as_dtype())?.name().to_owned(),
                _ => return None,
            };
            Some((given.parameter().to_owned(), word))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 512 bytes of entropy for each `offset`, as the output of a mixing function of the offset
    /// and the position, so that the bytes of one input are not a pattern the size of the
    /// catalogue's list of methods can hide a choice in.
    fn entropy(offset: u64) -> Vec<u8> {
        (0..512_u64)
            .map(|at| {
                let mut mixed = (offset << 16 | at).wrapping_add(0x9e37_79b9_7f4a_7c15);
                mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                (mixed ^ (mixed >> 31)) as u8
            })
            .collect()
    }

    /// `length` bytes from a mixing function of the position, so that no pattern the size of a
    /// count can hide in them.
    fn stream(length: usize) -> Vec<u8> {
        (0..length as u64)
            .map(|at| {
                let mut mixed = at.wrapping_add(0x9e37_79b9_7f4a_7c15);
                mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                (mixed ^ (mixed >> 31)) as u8
            })
            .collect()
    }

    /// How many of `draws` integers below `count`, drawn from a long stream, fall in each of `bins`
    /// equal ranges of `0..count`, which `bins` divides. Sixteen bytes of stream for each draw is
    /// more than a draw that rejects some of what it reads comes to, so a stream that ran out
    /// would show as the zeros it is read as.
    fn tally(count: usize, bins: usize, draws: usize) -> Vec<usize> {
        assert_eq!(count % bins, 0, "{bins} bins do not divide {count}");
        let bytes = stream(draws * 16);
        let mut draw = Draw::new(&bytes);
        let mut tally = vec![0; bins];
        for _ in 0..draws {
            let number = draw.below(count);
            assert!(number < count, "{number} is not below {count}");
            tally[number / (count / bins)] += 1;
        }
        tally
    }

    /// Asserts that `tally` of `draws` draws is even: the chance of each bin is one over the
    /// number of bins, so a bin holds `draws / bins` on average with the standard deviation of a
    /// binomial count, and five of them is how far a bin of a fair draw is allowed to stray.
    fn assert_even(tally: &[usize], draws: usize) {
        let bins = tally.len() as f64;
        let chance = 1.0 / bins;
        let mean = draws as f64 * chance;
        let deviation = (draws as f64 * chance * (1.0 - chance)).sqrt();
        for (bin, &found) in tally.iter().enumerate() {
            assert!(
                (found as f64 - mean).abs() <= 5.0 * deviation,
                "bin {bin} of {} holds {found} of {draws} draws, where {mean:.0} +- {:.0} is even",
                tally.len(),
                5.0 * deviation
            );
        }
    }

    #[test]
    fn a_draw_below_a_count_that_does_not_divide_256_gives_every_integer_as_often() {
        // 157 is a count of methods the catalogue has held; 256 mod 157 is 99, so a draw that
        // reduces a byte gives each of the first 99 integers twice as often as the others.
        let draws = 157 * 2000;
        assert_even(&tally(157, 157, draws), draws);
    }

    #[test]
    fn a_draw_reads_again_where_its_bytes_are_at_or_above_the_largest_multiple_of_the_count() {
        // One byte holds 256 integers and one copy of 157, so 157 to 255 are read again.
        assert_eq!(Draw::new(&[156]).below(157), 156);
        assert_eq!(Draw::new(&[157, 3]).below(157), 3);
        assert_eq!(Draw::new(&[255, 200, 0]).below(157), 0);
        // Two bytes hold 65536 integers and 218 copies of 300, which end at 65400.
        assert_eq!(Draw::new(&[0xff, 0x77]).below(300), 299);
        assert_eq!(Draw::new(&[0xff, 0x78, 0x01, 0x2c]).below(300), 0);
    }

    #[test]
    fn a_draw_below_a_count_above_256_reaches_every_integer_and_gives_each_as_often() {
        for count in [257, 300, 600] {
            let draws = count * 1000;
            let tally = tally(count, count, draws);
            assert!(tally[0] > 0, "0 is never drawn below {count}");
            assert!(
                tally[count - 1] > 0,
                "{} is never drawn below {count}",
                count - 1
            );
            assert_even(&tally, draws);
        }
    }

    #[test]
    fn a_draw_below_a_count_of_many_bytes_is_even_across_the_whole_range() {
        // 1_000_000 takes three bytes and 4_000_000_000 four, the size of a count of a `u32`.
        for count in [1_000_000, 4_000_000_000] {
            let draws = 100 * 2000;
            assert_even(&tally(count, 100, draws), draws);
        }
    }

    #[test]
    fn a_pick_from_a_list_of_more_than_256_items_draws_the_first_and_the_last_as_often_as_any() {
        let items: Vec<usize> = (0..300).collect();
        let draws = 300 * 1000;
        let bytes = stream(draws * 16);
        let mut draw = Draw::new(&bytes);
        let mut tally = vec![0; items.len()];
        for _ in 0..draws {
            tally[draw.pick(&items)] += 1;
        }
        assert!(
            tally[0] > 0 && tally[299] > 0,
            "{} and {}",
            tally[0],
            tally[299]
        );
        assert_even(&tally, draws);
    }

    #[test]
    fn a_weighted_pick_keeps_its_weights_for_a_total_above_256() {
        // Weights of 1000 and 3000 give the first a quarter of the draws, of which there are
        // 40_000: the count of a binomial with that chance, which has a standard deviation of
        // the square root of 40_000 * 1/4 * 3/4.
        let draws = 40_000;
        let bytes = stream(draws * 16);
        let mut draw = Draw::new(&bytes);
        let first = (0..draws)
            .filter(|_| draw.weighted(&[(1000, 'a'), (3000, 'b')]) == 'a')
            .count();
        let deviation = (40_000.0_f64 * 0.25 * 0.75).sqrt();
        assert!(
            (first as f64 - 10_000.0).abs() <= 5.0 * deviation,
            "{first} of {draws} draws are the first, where 10000 +- {:.0} is a quarter",
            5.0 * deviation
        );
        // Every one of 300 weights of one is drawn, the last among them.
        let items: Vec<(usize, usize)> = (0..300).map(|at| (1, at)).collect();
        let draws = 300 * 1000;
        let bytes = stream(draws * 16);
        let mut draw = Draw::new(&bytes);
        let mut tally = vec![0; items.len()];
        for _ in 0..draws {
            tally[draw.weighted(&items)] += 1;
        }
        assert!(
            tally[0] > 0 && tally[299] > 0,
            "{} and {}",
            tally[0],
            tally[299]
        );
        assert_even(&tally, draws);
    }

    #[test]
    fn the_same_entropy_gives_the_same_integers_and_past_its_end_a_draw_gives_zero() {
        let bytes = stream(400);
        let (mut one, mut other) = (Draw::new(&bytes), Draw::new(&bytes));
        for count in (1..200).cycle().take(300) {
            assert_eq!(one.below(count), other.below(count));
        }
        // Too few bytes for a draw below a count of three bytes, or none at all, is zero, the
        // first choice of everything, whatever the count.
        for count in [1, 7, 157, 300, 1_000_000] {
            assert_eq!(Draw::new(&[]).below(count), 0, "{count}");
        }
        assert_eq!(Draw::new(&[200]).below(1_000_000), 0);
    }

    /// The identifiers of the methods `focus` holds, in the catalogue's order.
    fn focused_ids(focus: &Focus) -> Vec<&'static str> {
        focus
            .methods
            .iter()
            .map(|entry| entry.id().as_str())
            .collect()
    }

    /// The identifiers of the catalogue's methods of an expression that begin with `prefix`.
    fn ids_beginning(prefix: &str) -> Vec<&'static str> {
        dageist_catalog::entries()
            .iter()
            .filter(|entry| entry.applies() == Applies::Expression)
            .map(|entry| entry.id().as_str())
            .filter(|id| id.starts_with(prefix))
            .collect()
    }

    #[test]
    fn a_focus_names_methods_by_name_or_identifier_and_namespaces_by_a_name_that_ends_in_a_dot() {
        let one = Focus::parse("dt.replace").unwrap().unwrap();
        assert_eq!(focused_ids(&one), ["Expr.dt.replace"]);
        let by_id = Focus::parse("Expr.dt.replace").unwrap().unwrap();
        assert_eq!(focused_ids(&by_id), ["Expr.dt.replace"]);
        let namespace = Focus::parse("dt.").unwrap().unwrap();
        let dates = ids_beginning("Expr.dt.");
        assert!(dates.len() > 1, "the catalogue has methods of `dt`");
        assert_eq!(focused_ids(&namespace), dates);
        // Names are separated by commas, and a method named twice is in focus once.
        let several = Focus::parse(" over , replace_strict,over ")
            .unwrap()
            .unwrap();
        assert_eq!(focused_ids(&several), ["Expr.over", "Expr.replace_strict"]);
        assert_eq!(several.names(), "over, replace_strict");
    }

    #[test]
    fn a_string_that_names_nothing_is_no_focus() {
        for text in ["", "   ", " , "] {
            assert!(Focus::parse(text).unwrap().is_none(), "{text:?}");
        }
    }

    #[test]
    fn a_focus_refuses_a_name_that_is_of_no_method_of_an_expression() {
        // A method the catalogue lacks, a namespace named without its dot, a namespace it lacks, a
        // root function, a method of a condition and a step are no methods.
        for name in [
            "dt.no_such_method",
            "dt",
            "nowhere.",
            "col",
            "polars.when",
            "Then.otherwise",
            "LazyFrame.join",
        ] {
            let refusal = Focus::parse(&format!("over, {name}")).unwrap_err();
            assert!(
                refusal.contains("DAGEIST_FUZZ_FOCUS") && refusal.contains(&format!("`{name}`")),
                "{name}: {refusal}"
            );
        }
    }

    #[test]
    fn a_focus_names_a_root_function_by_name_or_identifier() {
        for name in ["date", "polars.date", "from_epoch"] {
            let focus = Focus::parse(name)
                .unwrap_or_else(|refusal| panic!("{name}: {refusal}"))
                .unwrap_or_else(|| panic!("{name} names a function"));
            assert_eq!(focus.names(), name.strip_prefix("polars.").unwrap_or(name));
        }
        // Methods and functions are named together, each once.
        let both = Focus::parse("dt.replace, datetime, polars.datetime")
            .unwrap()
            .unwrap();
        assert_eq!(both.names(), "dt.replace, datetime");
        // A function that takes no expression stays no focus: a column and a literal are drawn
        // evenly as they were, and a function is not named as a namespace.
        for name in ["col", "polars.lit", "date."] {
            assert!(Focus::parse(name).is_err(), "{name}");
        }
    }

    #[test]
    fn a_focus_on_a_function_draws_it_as_the_root_of_an_expression_more_often() {
        let focus = Focus::parse("duration").unwrap().unwrap();
        let holding = |focus: Option<&Focus>| {
            (0..2000_u64)
                .filter_map(|offset| generate(&entropy(offset), focus))
                .filter(|case| {
                    case.document
                        .write()
                        .contains("\"entry\":\"polars.duration\"")
                })
                .count()
        };
        let (without, with) = (holding(None), holding(Some(&focus)));
        assert!(without > 0, "no case has a function as its root");
        assert!(
            with > 4 * without.max(10),
            "{with} focused cases against {without}"
        );
    }

    #[test]
    fn every_root_function_that_takes_expressions_is_drawn_without_a_focus() {
        let mut drawn = std::collections::BTreeSet::new();
        for offset in 0..6000_u64 {
            let Some(case) = generate(&entropy(offset), None) else {
                continue;
            };
            let written = case.document.write();
            for name in ["date", "time", "datetime", "duration", "from_epoch"] {
                if written.contains(&format!("\"entry\":\"polars.{name}\"")) {
                    drawn.insert(name);
                }
            }
        }
        assert_eq!(
            drawn.len(),
            5,
            "the roots of the cases are {drawn:?}, which is not every function"
        );
    }

    #[test]
    fn a_range_for_each_row_is_drawn_only_where_a_focus_names_it() {
        let ranges = [
            "date_ranges",
            "datetime_ranges",
            "int_ranges",
            "linear_spaces",
            "time_ranges",
        ];
        for name in ranges {
            assert!(
                is_held_back(entry(&format!("polars.{name}"))),
                "{name} is not held back"
            );
        }
        // `date_diff` gives one value for each row and is drawn without a focus.
        assert!(!is_held_back(entry("polars.date_diff")));
    }

    #[test]
    fn a_function_that_gives_a_count_the_arguments_decide_is_drawn_only_where_a_focus_names_it() {
        let ranges = [
            "int_range",
            "date_range",
            "datetime_range",
            "time_range",
            "linear_space",
            "repeat",
        ];
        for name in ranges {
            assert!(
                is_held_back(entry(&format!("polars.{name}"))),
                "{name} is not held back"
            );
        }
        let calls =
            |written: &str, name: &str| written.contains(&format!("\"entry\":\"polars.{name}\""));
        let focus = Focus::parse("int_range,repeat,date_range")
            .unwrap()
            .unwrap();
        let (mut without, mut with) = (0, 0);
        let mut with_dtype = 0;
        for offset in 0..3000_u64 {
            let bytes = entropy(offset);
            if let Some(case) = generate(&bytes, None) {
                let written = case.document.write();
                without += ranges.iter().filter(|name| calls(&written, name)).count();
            }
            if let Some(case) = generate(&bytes, Some(&focus)) {
                let written = case.document.write();
                let drawn = ["int_range", "repeat", "date_range"]
                    .iter()
                    .any(|name| calls(&written, name));
                with += usize::from(drawn);
                // A range that is given literals has a count that the walk states.
                with_dtype += usize::from(
                    drawn && written.contains("\"entry\":\"polars.lit\"")
                        || written.contains("\"entry\":\"polars.date\""),
                );
                // Only the functions named are drawn of those held back.
                for name in ["datetime_range", "time_range", "linear_space"] {
                    assert!(!calls(&written, name), "{name} drawn at offset {offset}");
                }
            }
        }
        assert_eq!(without, 0, "a function held back was drawn without a focus");
        assert!(with > 500, "{with} cases of 3000 hold a function in focus");
        assert!(
            with_dtype > 200,
            "{with_dtype} cases give a range literals, which fix its count"
        );
    }

    #[test]
    fn a_focus_on_every_method_leaves_each_case_as_it_is_drawn_without_one() {
        // A method held back is drawn only where it is named, so a focus on it is not the same as
        // no focus, and nor is a case that calls `diff`, whose form that drops values is held back
        // too.
        let drawn: Vec<&'static str> = ids_beginning("")
            .into_iter()
            .filter(|id| !is_held_back(entry(id)))
            .collect();
        let every = drawn
            .iter()
            .map(|id| id.strip_prefix("Expr.").unwrap_or(id))
            .collect::<Vec<_>>()
            .join(",");
        let every = Focus::parse(&every).unwrap().unwrap();
        assert_eq!(focused_ids(&every), drawn);
        let mut compared = 0;
        for offset in 0..2000_u64 {
            let bytes = entropy(offset);
            let unfocused = generate(&bytes, None);
            let diffs = unfocused
                .as_ref()
                .is_some_and(|case| case.document.write().contains("Expr.diff"));
            if !diffs {
                assert_eq!(generate(&bytes, Some(&every)), unfocused, "offset {offset}");
            }
            compared += usize::from(unfocused.is_some() && !diffs);
        }
        assert!(compared > 1800, "{compared} cases compared");
    }

    #[test]
    fn a_method_that_gives_a_count_the_data_decide_is_drawn_only_where_a_focus_names_it() {
        let held_back: Vec<&'static str> = ids_beginning("")
            .into_iter()
            .filter(|id| is_held_back(entry(id)))
            .collect();
        assert!(held_back.len() >= 10, "{held_back:?}");
        let calls = |written: &str, id: &str| written.contains(&format!("\"entry\":\"{id}\""));
        let focus = Focus::parse("head,filter").unwrap().unwrap();
        let (mut without, mut with) = (0, 0);
        for offset in 0..3000_u64 {
            let bytes = entropy(offset);
            if let Some(case) = generate(&bytes, None) {
                let written = case.document.write();
                without += held_back.iter().filter(|id| calls(&written, id)).count();
            }
            if let Some(case) = generate(&bytes, Some(&focus)) {
                let written = case.document.write();
                with += usize::from(calls(&written, "Expr.head") || calls(&written, "Expr.filter"));
                // Only the methods named are drawn of those held back.
                for id in held_back
                    .iter()
                    .filter(|id| !matches!(**id, "Expr.head" | "Expr.filter"))
                {
                    assert!(!calls(&written, id), "{id} drawn at offset {offset}");
                }
            }
        }
        assert_eq!(without, 0, "a method held back was drawn without a focus");
        assert!(
            with > 100,
            "{with} cases draw a method that the focus names"
        );
    }

    #[test]
    fn a_drawn_sample_is_never_given_a_size_past_the_caps_of_the_generator() {
        // The generator alone is asked, with the focus that names both entries (`sample` names
        // `Expr.sample` alone), so that the guard of the target is no layer that this test reads
        // through: a document of two samples with replacement whose product the guard holds is
        // drawn again by the target, as the tally "drawn again: a sample that is no cell to run"
        // counts. No Polars is asked.
        fn visit(value: &serde_json::Value, found: &mut Vec<(String, serde_json::Value)>) {
            match value {
                serde_json::Value::Object(map) => {
                    let entry = map.get("entry").and_then(serde_json::Value::as_str);
                    if let (Some(entry @ ("Expr.sample" | "Expr.list.sample")), Some(arguments)) =
                        (entry, map.get("arguments"))
                    {
                        for parameter in ["n", "fraction"] {
                            if let Some(size) = arguments.get(parameter) {
                                found.push((parameter.to_owned(), size.clone()));
                            }
                        }
                        assert!(
                            arguments.get("n").is_none() || arguments.get("fraction").is_none(),
                            "{entry} is given both a count and a fraction: {arguments}"
                        );
                    }
                    map.values().for_each(|inside| visit(inside, found));
                }
                serde_json::Value::Array(items) => {
                    items.iter().for_each(|inside| visit(inside, found))
                }
                _ => {}
            }
        }
        let focus = Focus::parse("sample,list.sample").unwrap().unwrap();
        let (mut counts, mut fractions) = (0, 0);
        for offset in 0..10_000_u64 {
            let Some(case) = generate(&entropy(offset), Some(&focus)) else {
                continue;
            };
            let mut found = Vec::new();
            for line in case.document.write().lines() {
                visit(
                    &serde_json::from_str(line).expect("a line of JSON"),
                    &mut found,
                );
            }
            for (parameter, size) in found {
                let expression = &size["expression"];
                let literal = &expression["root"];
                assert!(
                    expression["methods"].as_array().is_some_and(Vec::is_empty)
                        && literal["entry"] == "polars.lit",
                    "{parameter} is no numeric literal at offset {offset}: {size}"
                );
                let number = dageist_polars_fuzz::doc::numeric_values_written(
                    &literal["arguments"]["value"],
                )
                .into_iter()
                .fold(f64::MIN, f64::max);
                if parameter == "n" {
                    assert!(number <= 12.0, "n {number} at offset {offset}");
                    counts += 1;
                } else {
                    assert!(number <= 3.0, "fraction {number} at offset {offset}");
                    fractions += 1;
                }
            }
        }
        assert!(
            counts > 100 && fractions > 100,
            "{counts} counts, {fractions} fractions"
        );
    }

    /// The identifiers of the steps drawn for themselves, as the generator knows them.
    const ALL_STEPS: [&str; 39] = [
        "LazyFrame.reverse",
        "LazyFrame.head",
        "LazyFrame.limit",
        "LazyFrame.tail",
        "LazyFrame.slice",
        "LazyFrame.first",
        "LazyFrame.last",
        "LazyFrame.gather_every",
        "LazyFrame.drop",
        "LazyFrame.drop_nulls",
        "LazyFrame.drop_nans",
        "LazyFrame.fill_nan",
        "LazyFrame.with_row_index",
        "LazyFrame.max",
        "LazyFrame.min",
        "LazyFrame.mean",
        "LazyFrame.median",
        "LazyFrame.sum",
        "LazyFrame.std",
        "LazyFrame.var",
        "LazyFrame.quantile",
        "LazyFrame.null_count",
        "LazyFrame.count",
        "LazyFrame.shift",
        "LazyFrame.fill_null",
        "LazyFrame.clear",
        "LazyFrame.unique",
        "LazyFrame.cast",
        "LazyFrame.explode",
        "LazyFrame.unnest",
        "LazyFrame.unpivot",
        "LazyFrame.gather",
        "LazyFrame.set_sorted",
        "LazyFrame.merge_sorted",
        "LazyFrame.update",
        "LazyFrame.match_to_schema",
        "LazyFrame.interpolate",
        "polars.concat",
        "polars.union",
    ];

    /// The steps of [`ALL_STEPS`] that the catalogue holds, which the generator draws.
    fn steps() -> Vec<&'static str> {
        ALL_STEPS
            .into_iter()
            .filter(|id| dageist_catalog::entry(id).is_some())
            .collect()
    }

    #[test]
    fn a_focus_names_a_step_by_its_identifier_and_all_of_them_by_the_owner_and_a_dot() {
        let one = Focus::parse("LazyFrame.head").unwrap().unwrap();
        assert_eq!(one.names(), "LazyFrame.head");
        let all = Focus::parse("LazyFrame.").unwrap().unwrap();
        assert_eq!(all.names().split(", ").collect::<Vec<_>>(), steps());
        // A step is named with methods and functions, each once.
        let mixed = Focus::parse("over, LazyFrame.head, LazyFrame.head, date")
            .unwrap()
            .unwrap();
        assert_eq!(mixed.names(), "over, date, LazyFrame.head");
        // The name of a method of an expression that a step shares is of the method alone.
        let method = Focus::parse("reverse").unwrap().unwrap();
        assert_eq!(method.names(), "reverse");
        assert_eq!(focused_ids(&method), ["Expr.reverse"]);
    }

    #[test]
    fn every_step_that_is_drawn_for_itself_but_those_a_focus_names_is_drawn_without_one() {
        let mut drawn = std::collections::BTreeSet::new();
        for offset in 0..4000_u64 {
            let Some(case) = generate(&entropy(offset), None) else {
                continue;
            };
            let written = case.document.write();
            for id in steps() {
                if written.contains(&format!("\"entry\":\"{id}\"")) {
                    drawn.insert(id);
                }
            }
        }
        assert_eq!(drawn.into_iter().collect::<Vec<_>>(), {
            let mut every = steps();
            every.retain(|id| !["LazyFrame.set_sorted", "LazyFrame.interpolate"].contains(id));
            every.sort_unstable();
            every
        });
    }

    #[test]
    fn a_focus_on_set_sorted_draws_it() {
        let focus = Focus::parse("LazyFrame.set_sorted").unwrap().unwrap();
        let drawn = (0..200_u64)
            .filter_map(|offset| generate(&entropy(offset), Some(&focus)))
            .filter(|case| {
                case.document
                    .write()
                    .contains("\"entry\":\"LazyFrame.set_sorted\"")
            })
            .count();
        assert!(drawn > 50, "{drawn} of 200 focused cases");
    }

    #[test]
    fn a_focus_on_the_step_interpolate_draws_it() {
        let focus = Focus::parse("LazyFrame.interpolate").unwrap().unwrap();
        let drawn = (0..200_u64)
            .filter_map(|offset| generate(&entropy(offset), Some(&focus)))
            .filter(|case| {
                case.document
                    .write()
                    .contains("\"entry\":\"LazyFrame.interpolate\"")
            })
            .count();
        assert!(drawn > 50, "{drawn} of 200 focused cases");
    }

    #[test]
    fn a_focus_on_a_step_draws_it_more_often_and_the_case_holds_it() {
        let focus = Focus::parse("LazyFrame.slice").unwrap().unwrap();
        let holding = |focus: Option<&Focus>| {
            (0..2000_u64)
                .filter_map(|offset| generate(&entropy(offset), focus))
                .filter(|case| {
                    case.document
                        .write()
                        .contains("\"entry\":\"LazyFrame.slice\"")
                })
                .count()
        };
        let (without, with) = (holding(None), holding(Some(&focus)));
        assert!(
            with > 4 * without.max(10),
            "{with} focused cases against {without}"
        );
        for offset in 0..200_u64 {
            if let Some(case) = generate(&entropy(offset), Some(&focus)) {
                // A case that holds the step is judged to hold the focus.
                assert_eq!(
                    focus.is_held_by(&case.document),
                    case.document.write().contains("LazyFrame.slice"),
                    "offset {offset}"
                );
            }
        }
    }

    #[test]
    fn a_focus_on_a_pivot_draws_a_pivot_for_most_cases_and_the_group_as_its_root() {
        let focus = Focus::parse("LazyFrame.pivot").unwrap().unwrap();
        assert_eq!(focus.names(), "LazyFrame.pivot");
        // The owner and a dot name the steps that hold no expression, as they did.
        let all = Focus::parse("LazyFrame.").unwrap().unwrap();
        assert_eq!(all.names().split(", ").collect::<Vec<_>>(), steps());
        let (mut cases, mut pivots, mut from_the_group) = (0, 0, 0);
        for offset in 0..2000_u64 {
            let Some(case) = generate(&entropy(offset), Some(&focus)) else {
                continue;
            };
            let written = case.document.write();
            cases += 1;
            if written.contains("\"entry\":\"LazyFrame.pivot\"") {
                pivots += 1;
                from_the_group += usize::from(written.contains("\"entry\":\"polars.element\""));
                // A case that holds the step is judged to hold the focus.
                assert!(focus.is_held_by(&case.document), "offset {offset}");
            }
        }
        assert!(cases > 1500, "{cases} cases");
        assert!(
            pivots * 100 > cases * 55,
            "{pivots} pivots of {cases} cases"
        );
        assert!(
            from_the_group * 100 > pivots * 60,
            "{from_the_group} aggregates of {pivots} pivots have the group as their root"
        );
    }

    #[test]
    fn a_focus_draws_its_methods_more_often() {
        let focus = Focus::parse("dt.replace").unwrap().unwrap();
        let holding = |focus: Option<&Focus>| {
            (0..2000_u64)
                .filter_map(|offset| generate(&entropy(offset), focus))
                .filter(|case| {
                    case.document
                        .write()
                        .contains("\"entry\":\"Expr.dt.replace\"")
                })
                .count()
        };
        let (without, with) = (holding(None), holding(Some(&focus)));
        assert!(
            with > 4 * without.max(10),
            "{with} focused cases against {without}"
        );
    }

    /// Whether the document of `case` holds a `shift` by a negative integer, which is written as a
    /// literal.
    fn shifts_back(case: &Case) -> bool {
        let written = case.document.write();
        written.contains("\"Expr.shift\"") && written.contains("\"integer\":-")
    }

    /// Whether every call of `id` in the JSON `value` is given as `length` a literal alone.
    fn lengths_are_literals(value: &serde_json::Value, ids: &[&str], found: &mut usize) -> bool {
        match value {
            serde_json::Value::Object(map) => {
                let mut fine = true;
                if map
                    .get("entry")
                    .and_then(|entry| entry.as_str())
                    .is_some_and(|entry| ids.contains(&entry))
                    && let Some(length) = map.get("arguments").and_then(|given| given.get("length"))
                {
                    *found += 1;
                    let expression = &length["expression"];
                    fine = expression["methods"].as_array().is_some_and(Vec::is_empty)
                        && expression["root"]["entry"] == "polars.lit";
                }
                fine && map
                    .values()
                    .all(|inside| lengths_are_literals(inside, ids, found))
            }
            serde_json::Value::Array(items) => items
                .iter()
                .all(|inside| lengths_are_literals(inside, ids, found)),
            _ => true,
        }
    }

    #[test]
    fn the_length_a_string_is_padded_to_is_a_literal_that_cannot_be_huge() {
        // A `Date`, a `Time` or a `Datetime` that is a length casts to the integer it counts, which
        // for a `Datetime` is the microseconds since the Unix epoch, and Polars builds a string of
        // that many characters: a case that never ends and fills the memory, which is no table's
        // business. The generator gives a length as a literal of the integer 1, as it gives the
        // shift of `shift`.
        let mut found = 0;
        for offset in 0..8000_u64 {
            let Some(case) = generate(&entropy(offset), None) else {
                continue;
            };
            let document: serde_json::Value =
                serde_json::from_str(case.document.write().as_str()).expect("a document");
            assert!(
                lengths_are_literals(
                    &document,
                    &["Expr.str.pad_start", "Expr.str.pad_end", "Expr.str.zfill"],
                    &mut found
                ),
                "{}",
                case.document.write()
            );
        }
        assert!(found > 5, "the cases pad a string only {found} times");
    }

    /// Whether every share a quantile is given in the JSON `value` is a literal alone of a numeric
    /// dtype, or of no dtype, which is a numeric literal without an explicit dtype.
    fn shares_are_numeric(value: &serde_json::Value, found: &mut usize) -> bool {
        const NUMERIC: [&str; 13] = [
            "Int8", "Int16", "Int32", "Int64", "Int128", "UInt8", "UInt16", "UInt32", "UInt64",
            "UInt128", "Float16", "Float32", "Float64",
        ];
        match value {
            serde_json::Value::Object(map) => {
                let mut fine = true;
                if map
                    .get("entry")
                    .and_then(|entry| entry.as_str())
                    .is_some_and(|entry| {
                        entry == "Expr.quantile" || entry == "Expr.approx_quantile"
                    })
                    && let Some(share) =
                        map.get("arguments").and_then(|given| given.get("quantile"))
                {
                    *found += 1;
                    let expression = &share["expression"];
                    let literal = &expression["root"];
                    fine = expression["methods"].as_array().is_some_and(Vec::is_empty)
                        && literal["entry"] == "polars.lit"
                        && literal["arguments"]["dtype"]["dtype"]
                            .as_str()
                            .is_none_or(|dtype| NUMERIC.contains(&dtype));
                }
                fine && map.values().all(|inside| shares_are_numeric(inside, found))
            }
            serde_json::Value::Array(items) => {
                items.iter().all(|inside| shares_are_numeric(inside, found))
            }
            _ => true,
        }
    }

    #[test]
    fn the_share_of_a_quantile_is_numeric_as_the_editor_offers_it() {
        // Polars reads a string or a `Datetime` as the share it writes in a select and refuses it
        // where a window or a pivot's aggregate evaluates the values of a group, so the generator
        // gives the share the editor offers: a numeric literal without an explicit dtype or the
        // integer 1 of a numeric dtype.
        let mut found = 0;
        for offset in 0..8000_u64 {
            let Some(case) = generate(&entropy(offset), None) else {
                continue;
            };
            let document: serde_json::Value =
                serde_json::from_str(case.document.write().as_str()).expect("a document");
            assert!(
                shares_are_numeric(&document, &mut found),
                "{}",
                case.document.write()
            );
        }
        assert!(found > 5, "the cases take a quantile only {found} times");
    }

    #[test]
    fn the_cases_include_a_shift_back_and_a_shift_forward() {
        // The limit for what a shift leaves null follows the direction of the
        // shift, so the target must reach both for a campaign to check it.
        let cases: Vec<Case> = (0..12000_u64)
            .filter_map(|offset| generate(&entropy(offset), None))
            .collect();
        let back = cases.iter().filter(|case| shifts_back(case)).count();
        let forward = cases
            .iter()
            .filter(|case| {
                let written = case.document.write();
                written.contains("\"Expr.shift\"") && !shifts_back(case)
            })
            .count();
        assert!(back > 0, "no case of {} shifts back", cases.len());
        assert!(forward > 0, "no case of {} shifts forward", cases.len());
    }

    /// The argument names of every `over` in `value`, one list for each.
    fn windows(value: &serde_json::Value, found: &mut Vec<Vec<String>>) {
        match value {
            serde_json::Value::Object(object) => {
                if object.get("entry").and_then(serde_json::Value::as_str) == Some("Expr.over") {
                    found.push(
                        object
                            .get("arguments")
                            .and_then(serde_json::Value::as_object)
                            .map(|arguments| arguments.keys().cloned().collect())
                            .unwrap_or_default(),
                    );
                }
                object.values().for_each(|inner| windows(inner, found));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|inner| windows(inner, found)),
            _ => {}
        }
    }

    #[test]
    fn the_cases_include_windows_with_no_partition_by_and_none_with_nothing_to_group_or_order_by() {
        // Polars gives a window ordered by a column and given no `partition_by` a
        // dtype, with options or without, and refuses a window given neither, so a
        // campaign checks the first and never draws the second.
        let mut all = Vec::new();
        for case in (0..6000_u64).filter_map(|offset| generate(&entropy(offset), None)) {
            let document: serde_json::Value =
                serde_json::from_str(case.document.write().lines().last().expect("a document"))
                    .expect("a document is JSON");
            windows(&document, &mut all);
        }
        let has = |window: &[String], name: &str| window.iter().any(|given| given == name);
        let options = ["descending", "nulls_last", "mapping_strategy"];
        let unpartitioned: Vec<_> = all
            .iter()
            .filter(|window| !has(window, "partition_by"))
            .collect();
        assert!(
            unpartitioned.iter().any(|window| has(window, "order_by")
                && !options.iter().any(|option| has(window, option))),
            "no window is ordered without a partition or options, of {}",
            all.len()
        );
        for option in options {
            assert!(
                unpartitioned
                    .iter()
                    .any(|window| has(window, "order_by") && has(window, option)),
                "no window is ordered with {option} and without a partition, of {}",
                all.len()
            );
        }
        assert!(
            all.iter()
                .all(|window| has(window, "partition_by") || has(window, "order_by")),
            "a window is given neither partition_by nor order_by"
        );
        assert!(
            all.iter()
                .all(|window| !has(window, "more_exprs") || has(window, "partition_by")),
            "a window is given more_exprs without partition_by"
        );
    }

    // -----------------------------------------------------------------------
    // Structs

    /// The methods and functions a campaign focused on structs names.
    const STRUCT_FOCUS: &str = "struct.,value_counts,rle,to_physical,str.split_exact,str.splitn,list.to_struct,arr.to_struct,struct";

    /// The first line of the case, which says what its columns are.
    fn header_of(case: &Case) -> serde_json::Value {
        let text = String::from_utf8(case.encode()).expect("a case is text");
        serde_json::from_str(text.lines().next().expect("a first line")).expect("a header")
    }

    /// The document of the case as JSON.
    fn document_of(case: &Case) -> serde_json::Value {
        serde_json::from_str(case.document.write().as_str()).expect("a document")
    }

    /// Every call of the entry `id` in `value`, at any depth.
    fn calls_of<'v>(
        value: &'v serde_json::Value,
        id: &str,
        found: &mut Vec<&'v serde_json::Value>,
    ) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("entry").and_then(serde_json::Value::as_str) == Some(id) {
                    found.push(value);
                }
                map.values().for_each(|inside| calls_of(inside, id, found));
            }
            serde_json::Value::Array(items) => {
                items.iter().for_each(|inside| calls_of(inside, id, found));
            }
            _ => {}
        }
    }

    /// The calls of `id` in the case, with the arguments each is given.
    fn arguments_of(case: &Case, id: &str) -> Vec<serde_json::Value> {
        let document = document_of(case);
        let mut found = Vec::new();
        calls_of(&document, id, &mut found);
        found
            .into_iter()
            .map(|call| call["arguments"].clone())
            .collect()
    }

    /// The name and the dtype of each field a header says of a struct column: the dtype is the name
    /// of a dtype, or the fields of a struct that the field is.
    fn fields_in(
        header: &serde_json::Value,
        key: &str,
    ) -> Option<Vec<(String, serde_json::Value)>> {
        header.get(key).map(|fields| {
            fields
                .as_array()
                .expect("the fields are a list")
                .iter()
                .map(|field| {
                    let pair = field.as_array().expect("a field is a name and a dtype");
                    assert_eq!(pair.len(), 2, "{field}");
                    (
                        pair[0].as_str().expect("a name").to_owned(),
                        pair[1].clone(),
                    )
                })
                .collect()
        })
    }

    /// Every name of a field in `fields`, at any depth.
    fn names_in(fields: &[(String, serde_json::Value)], names: &mut Vec<String>) {
        for (name, kind) in fields {
            names.push(name.clone());
            if let Some(inner) = kind.as_array() {
                let inner: Vec<(String, serde_json::Value)> = inner
                    .iter()
                    .map(|field| {
                        (
                            field[0].as_str().expect("a name").to_owned(),
                            field[1].clone(),
                        )
                    })
                    .collect();
                names_in(&inner, names);
            }
        }
    }

    /// The names of the fields of the struct columns of the case, at any depth.
    fn field_names_of(case: &Case) -> Vec<String> {
        let header = header_of(case);
        let mut names = Vec::new();
        for key in ["a_struct", "b_struct"] {
            if let Some(fields) = fields_in(&header, key) {
                names_in(&fields, &mut names);
            }
        }
        names
    }

    /// What the tables say of the rows of a call that is allowed, for the check of what `is_in`
    /// looks up in.
    #[derive(Clone, Copy, Default)]
    struct Collections {
        /// An allowed row of the call, whose receiver and argument are neither a list nor an
        /// array, gives a list or an array; for `str.find_many` and `str.extract_many`,
        /// whose rows are of strings and a list of patterns, the argument may be that
        /// list. `OVER_JOINED` makes one too.
        makes: bool,
        /// An allowed row of the call takes a list or an array as its receiver and gives what is
        /// neither.
        gives_up: bool,
    }

    /// Whether a list or an array is a dtype of a table.
    fn is_a_collection(dtype: &str) -> bool {
        dtype.starts_with("List(") || dtype.starts_with("Array(")
    }

    /// `over` with `mapping_strategy="join"`, which gives a list of the values of each group
    /// where the expression before it holds more than one value per group. The tables hold no
    /// row of it, because `mapping_strategy` keys none. The walk says which of the two a case
    /// is, and this check takes each `join` for a list.
    const OVER_JOINED: &str = "Expr.over, mapping_strategy=join";

    /// What `makes_a_collection` reads a call of a written document by: its entry, or
    /// `OVER_JOINED`.
    fn read_as(call: &serde_json::Value) -> Option<&str> {
        let entry = call["entry"].as_str()?;
        let joined =
            entry == "Expr.over" && call["arguments"]["mapping_strategy"]["choice"] == "join";
        Some(if joined { OVER_JOINED } else { entry })
    }

    /// What every call's allowed rows say, whatever parameter they are keyed by. A call with no
    /// row, as a step of a frame and a subexpression of a condition are, makes nothing and
    /// gives nothing up.
    fn collections_of(id: &str) -> Collections {
        static COLLECTIONS: std::sync::LazyLock<
            std::collections::HashMap<&'static str, Collections>,
        > = std::sync::LazyLock::new(|| {
            let mut found = std::collections::HashMap::<&str, Collections>::new();
            let tables = dageist_catalog::allowed::table::Tables::committed();
            for ((id, _, receiver, argument), outcome) in tables.dtypes.iter() {
                let dageist_catalog::allowed::Outcome::Allowed(Some(gives)) = outcome else {
                    continue;
                };
                let gives = gives.result.to_string();
                let is_one = |class: Option<Representative>| class.is_some_and(|c| c.is_nested());
                let of_patterns = matches!(
                    id,
                    "Expr.str.find_many" | "Expr.str.extract_many" | "Expr.bin.find_many"
                ) && matches!(
                    argument,
                    Some(Representative::List(Inner::String | Inner::Binary))
                );
                let row = found.entry(id).or_default();
                row.makes |= !is_one(receiver)
                    && (of_patterns || !is_one(argument))
                    && is_a_collection(&gives);
                row.gives_up |= is_one(receiver) && !is_a_collection(&gives);
            }
            found.entry(OVER_JOINED).or_default().makes = true;
            found
        });
        COLLECTIONS.get(id).copied().unwrap_or_default()
    }

    /// Whether the calls of an expression, given as `read_as` reads them, give a list or an
    /// array that no column says: a call makes one of what is neither, and each call after it keeps
    /// it.
    fn makes_a_collection(calls: &[&str]) -> bool {
        calls.iter().enumerate().any(|(at, call)| {
            collections_of(call).makes
                && calls[at + 1..]
                    .iter()
                    .all(|later| !collections_of(later).gives_up)
        })
    }

    #[test]
    fn an_expression_makes_a_collection_where_a_call_gives_one_of_what_is_none_and_each_later_call_keeps_it()
     {
        // `col(text).str.split(by)`, whose rows are keyed by the parameter `by`.
        assert!(makes_a_collection(&["Expr.str.split"]));
        // `col(text).str.find_many(patterns)` and `str.extract_many(patterns)`, of a list of
        // patterns.
        assert!(makes_a_collection(&["Expr.str.find_many"]));
        assert!(makes_a_collection(&["Expr.str.extract_many"]));
        assert!(makes_a_collection(&["Expr.bin.find_many"]));
        // `col(text).str.extract_all(p)`, whose rows are keyed by no parameter, and `implode`.
        assert!(makes_a_collection(&["Expr.str.extract_all"]));
        assert!(makes_a_collection(&["Expr.implode"]));
        // `col(text).str.extract_all(p).add(x)`: an `add` of a list keeps a list.
        assert!(makes_a_collection(&["Expr.str.extract_all", "Expr.add"]));
        // `col(text).str.split(by).otherwise`: a subexpression of a condition has no row and keeps
        // it.
        assert!(makes_a_collection(&["Expr.str.split", "Then.otherwise"]));
        // A call that gives up a list after a maker: a Boolean, and the values of the lists.
        assert!(!makes_a_collection(&[
            "Expr.str.extract_all",
            "Expr.list.contains"
        ]));
        assert!(!makes_a_collection(&["Expr.str.split", "Expr.eq"]));
        assert!(!makes_a_collection(&["Expr.implode", "Expr.len"]));
        // A call that makes it again after one that gives it up.
        assert!(makes_a_collection(&[
            "Expr.str.extract_all",
            "Expr.list.contains",
            "Expr.implode"
        ]));
        // Calls that make none, those keyed by a parameter included.
        assert!(!makes_a_collection(&["Expr.add"]));
        assert!(!makes_a_collection(&["Expr.eq"]));
        assert!(!makes_a_collection(&["Expr.list.contains"]));
        assert!(!makes_a_collection(&[]));
        // `over` of each group's values joined makes one, and `over` alone none.
        assert!(makes_a_collection(&[OVER_JOINED]));
        assert!(!makes_a_collection(&["Expr.over"]));
        assert!(!makes_a_collection(&[OVER_JOINED, "Expr.eq"]));
    }

    #[test]
    fn a_call_of_over_is_read_as_a_maker_of_a_collection_where_its_mapping_strategy_is_join() {
        let over = |arguments| serde_json::json!({"entry": "Expr.over", "arguments": arguments});
        let strategy = |word: &str| over(serde_json::json!({"mapping_strategy": {"choice": word}}));
        assert_eq!(read_as(&strategy("join")), Some(OVER_JOINED));
        for other in [
            strategy("group_to_rows"),
            strategy("explode"),
            over(serde_json::json!({})),
        ] {
            assert_eq!(read_as(&other), Some("Expr.over"), "{other}");
        }
        assert_eq!(
            read_as(&serde_json::json!({"entry": "Expr.implode", "arguments": {}})),
            Some("Expr.implode")
        );
    }

    /// The cases that a campaign focused on `text` makes of the first `offsets` entropies.
    fn focused_cases(text: &str, offsets: u64) -> Vec<Case> {
        let focus = Focus::parse(text).unwrap().unwrap();
        (0..offsets)
            .filter_map(|offset| generate(&entropy(offset), Some(&focus)))
            .collect()
    }

    #[test]
    fn a_focus_on_is_in_draws_it_only_looking_up_in_a_collection_nested_more_deeply_than_its_value()
    {
        // Polars deprecates a collection nested as the value `is_in` follows is, a column of its
        // own dtype, which the engine refuses: what is looked up in is a list or an array column or
        // the operand imploded.
        let mut asked = 0;
        for case in focused_cases("is_in", 400) {
            // The columns of a join's other table are classed as the walk has them, which the
            // generator may take for another class than Polars gives a call on them, so a join is
            // asked by the campaigns and not here.
            if case.document.write().contains("\"LazyFrame.join\"") {
                continue;
            }
            let header = header_of(&case);
            // The other table's columns have the dtypes of `a` and `b`.
            let nested = |name: &str| {
                let name = match name {
                    "ra" => "a",
                    "rb" => "b",
                    other => other,
                };
                header[name]
                    .as_str()
                    .and_then(Representative::from_name)
                    .is_some_and(Representative::is_nested)
            };
            for arguments in arguments_of(&case, "Expr.is_in") {
                let then = arguments["other"]["expression"]["methods"]
                    .as_array()
                    .expect("methods");
                let root = &arguments["other"]["expression"]["root"];
                let imploded = then
                    .last()
                    .is_some_and(|method| method["entry"] == "Expr.implode");
                // A list or an array column, or one that an expression of the methods that keep a
                // collection's shape reads from it, as `arccos` over an array: the generator tracks
                // the class through the expression and implodes what it does not know to nest. The
                // list or array may come by an operand of the expression, as `mod` of a Boolean
                // column by an array column does, so every column the expression reads counts.
                let mut named = Vec::new();
                columns_read(&arguments["other"], &mut named);
                // Or a literal given the dtype of a list or an array, which is one such value.
                let literal_with_dtype = root["entry"] == "polars.lit"
                    && root["arguments"]["dtype"]["dtype"]
                        .as_str()
                        .and_then(Representative::from_name)
                        .is_some_and(Representative::is_nested);
                // Or the element of a body or of a pivot's aggregate, alone: it stands for the
                // values of a group or of a list and names no column whose class
                // the header could say.
                let element = root["entry"] == "polars.element" && then.is_empty();
                // Or an expression that makes a list or an array of what is neither at some call,
                // which the generator tracks as the class it gives and no column of the header
                // says: an allowed row of the tables gives a list or an array for the call on a
                // receiver and an argument that are neither. Each call after it keeps the
                // collection: the tables hold no allowed row of it that takes a list or an array
                // and gives something else, as `len` and `list.contains` do.
                let calls = then.iter().filter_map(read_as).collect::<Vec<_>>();
                let makes_a_list = makes_a_collection(&calls);
                assert!(
                    imploded
                        || literal_with_dtype
                        || element
                        || makes_a_list
                        || named.iter().any(|name| nested(name)),
                    "is_in looks up in a collection that is neither imploded nor a list or an array: {arguments}\n{}",
                    String::from_utf8_lossy(&case.encode())
                );
                asked += 1;
            }
        }
        assert!(asked > 50, "only {asked} calls of is_in were drawn");
    }

    /// The name of every column that `value` reads, at any depth.
    fn columns_read(value: &serde_json::Value, found: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("entry").and_then(serde_json::Value::as_str) == Some("polars.col") {
                    found.extend(
                        value["arguments"]["name"]["columns"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|name| name.as_str().map(str::to_owned)),
                    );
                }
                map.values().for_each(|inside| columns_read(inside, found));
            }
            serde_json::Value::Array(items) => {
                items.iter().for_each(|inside| columns_read(inside, found));
            }
            _ => {}
        }
    }

    /// The strings of the list a call is given for `parameter`, whatever the value type of each.
    fn listed(arguments: &serde_json::Value, parameter: &str) -> Option<Vec<String>> {
        let items = arguments.get(parameter)?["list"].as_array()?;
        Some(
            items
                .iter()
                .map(|item| {
                    item.as_object()
                        .and_then(|object| object.values().next())
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                })
                .collect(),
        )
    }

    #[test]
    fn a_focus_on_structs_draws_struct_columns_of_several_field_sets() {
        let cases = focused_cases(STRUCT_FOCUS, 4000);
        let mut sets = std::collections::BTreeSet::new();
        let mut counts = std::collections::BTreeSet::new();
        let mut kinds = std::collections::BTreeSet::new();
        let (mut nested, mut lists, mut of_the_argument) = (0, 0, 0);
        for case in &cases {
            let header = header_of(case);
            for key in ["a_struct", "b_struct"] {
                let column = if key == "a_struct" {
                    case.receiver
                } else {
                    case.argument
                };
                let Some(fields) = fields_in(&header, key) else {
                    continue;
                };
                assert_eq!(
                    column,
                    Representative::Struct,
                    "{key} of a column that is none"
                );
                sets.insert(serde_json::to_string(&header[key]).expect("JSON"));
                counts.insert(fields.len());
                of_the_argument += usize::from(key == "b_struct");
                for (_, kind) in &fields {
                    match kind {
                        serde_json::Value::String(name) => {
                            kinds.insert(name.clone());
                            lists += usize::from(name.starts_with("List("));
                        }
                        _ => nested += 1,
                    }
                }
            }
        }
        assert!(
            sets.len() >= 40,
            "{} field sets in {} cases",
            sets.len(),
            cases.len()
        );
        assert!(
            counts.contains(&0)
                && counts.contains(&1)
                && counts.contains(&2)
                && counts.contains(&3),
            "struct columns of {counts:?} fields"
        );
        assert!(kinds.len() >= 12, "fields of only {kinds:?}");
        assert!(nested > 20, "{nested} fields are a struct");
        assert!(lists > 20, "{lists} fields are a list");
        assert!(
            of_the_argument > 20,
            "{of_the_argument} columns `b` are structs"
        );
    }

    #[test]
    fn a_campaign_without_a_focus_draws_only_the_struct_that_the_tables_measured() {
        for offset in 0..3000_u64 {
            let Some(case) = generate(&entropy(offset), None) else {
                continue;
            };
            let header = header_of(&case);
            assert!(
                header.get("a_struct").is_none() && header.get("b_struct").is_none(),
                "offset {offset}: {header}"
            );
        }
    }

    #[test]
    fn a_focus_on_a_field_read_draws_names_that_are_fields_and_names_that_are_not() {
        let (mut fields, mut absent, mut read) = (0, 0, 0);
        for case in focused_cases("struct.field", 3000) {
            let names = field_names_of(&case);
            for arguments in arguments_of(&case, "Expr.struct.field") {
                let name = arguments["name"]["field"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a field is read by no name: {arguments}"));
                read += 1;
                if names.iter().any(|field| field == name) {
                    fields += 1;
                } else {
                    absent += 1;
                }
            }
        }
        assert!(read > 500, "{read} fields read");
        assert!(fields > 100, "{fields} names are fields");
        assert!(absent > 40, "{absent} names are no field");
    }

    #[test]
    fn a_focus_on_naming_fields_draws_names_of_each_number_repeated_names_and_both_strictnesses() {
        let (mut counts, mut repeated, mut absent) = (std::collections::BTreeSet::new(), 0, 0);
        let (mut strict, mut lenient, mut unset) = (0, 0, 0);
        let mut dropped = 0;
        for case in focused_cases("struct.rename_fields,struct.drop", 6000) {
            let names = field_names_of(&case);
            for arguments in arguments_of(&case, "Expr.struct.rename_fields") {
                let given = listed(&arguments, "names")
                    .unwrap_or_else(|| panic!("a call with no names: {arguments}"));
                counts.insert(given.len());
                repeated +=
                    usize::from((1..given.len()).any(|at| given[..at].contains(&given[at])));
            }
            for arguments in arguments_of(&case, "Expr.struct.drop") {
                let given = listed(&arguments, "names")
                    .unwrap_or_else(|| panic!("a call with no names: {arguments}"));
                dropped += 1;
                absent += given.iter().filter(|name| !names.contains(name)).count();
                match &arguments.get("strict").map(|boolean| &boolean["boolean"]) {
                    Some(serde_json::Value::Bool(true)) => strict += 1,
                    Some(serde_json::Value::Bool(false)) => lenient += 1,
                    _ => unset += 1,
                }
            }
        }
        assert!(
            counts.contains(&1) && counts.contains(&2) && counts.contains(&3) && counts.len() >= 4,
            "renames of {counts:?} names"
        );
        assert!(repeated > 10, "{repeated} renames repeat a name");
        assert!(dropped > 100, "{dropped} drops");
        assert!(absent > 20, "{absent} dropped names are no field");
        assert!(
            strict > 10 && lenient > 10 && unset > 10,
            "{strict} {lenient} {unset}"
        );
    }

    #[test]
    fn a_focus_on_value_counts_draws_it_with_each_option() {
        let (mut sorted, mut unsorted, mut normalized, mut counted) = (0, 0, 0, 0);
        let (mut named, mut named_as_the_column, mut named_as_the_count, mut unnamed) =
            (0, 0, 0, 0);
        for case in focused_cases("value_counts", 2000) {
            for arguments in arguments_of(&case, "Expr.value_counts") {
                match arguments.get("sort").map(|boolean| &boolean["boolean"]) {
                    Some(serde_json::Value::Bool(true)) => sorted += 1,
                    Some(serde_json::Value::Bool(false)) => unsorted += 1,
                    _ => {}
                }
                match arguments
                    .get("normalize")
                    .map(|boolean| &boolean["boolean"])
                {
                    Some(serde_json::Value::Bool(true)) => normalized += 1,
                    Some(serde_json::Value::Bool(false)) => counted += 1,
                    _ => {}
                }
                match arguments
                    .get("name")
                    .and_then(|name| name["string"].as_str())
                {
                    Some("a" | "b") => {
                        named += 1;
                        named_as_the_column += 1;
                    }
                    Some("count" | "proportion") => {
                        named += 1;
                        named_as_the_count += 1;
                    }
                    Some(_) => named += 1,
                    None => unnamed += 1,
                }
            }
        }
        assert!(
            sorted > 30 && unsorted > 30,
            "{sorted} sorted, {unsorted} not"
        );
        assert!(
            normalized > 30 && counted > 30,
            "{normalized} normalized, {counted} not"
        );
        assert!(named > 50 && unnamed > 50, "{named} named, {unnamed} not");
        assert!(
            named_as_the_column > 5,
            "{named_as_the_column} named as the column"
        );
        assert!(
            named_as_the_count > 5,
            "{named_as_the_count} named as the count"
        );
    }

    #[test]
    fn a_focus_on_the_splits_into_fields_draws_every_small_number_of_parts_from_nought() {
        for method in ["Expr.str.split_exact", "Expr.str.splitn"] {
            let mut subexpressions = std::collections::BTreeSet::new();
            let mut inclusive = 0;
            for case in focused_cases("str.split_exact,str.splitn", 2000) {
                for arguments in arguments_of(&case, method) {
                    subexpressions.insert(
                        arguments["n"]["integer"]
                            .as_i64()
                            .expect("a number of parts"),
                    );
                    inclusive += usize::from(arguments.get("inclusive").is_some());
                }
            }
            assert!(
                [0, 1, 2, 3].iter().all(|n| subexpressions.contains(n)),
                "{method} splits into {subexpressions:?} parts"
            );
            assert!(method.ends_with("splitn") || inclusive > 10, "{inclusive}");
        }
    }

    #[test]
    fn a_focus_on_the_conversions_to_a_struct_draws_names_of_the_width_of_an_array_and_of_others() {
        let mut lists = std::collections::BTreeSet::new();
        let mut arrays = std::collections::BTreeSet::new();
        let (mut repeated, mut unnamed) = (0, 0);
        for case in focused_cases("list.to_struct,arr.to_struct", 3000) {
            for arguments in arguments_of(&case, "Expr.list.to_struct") {
                let given = listed(&arguments, "fields")
                    .unwrap_or_else(|| panic!("a call with no names: {arguments}"));
                lists.insert(given.len());
                repeated +=
                    usize::from((1..given.len()).any(|at| given[..at].contains(&given[at])));
            }
            for arguments in arguments_of(&case, "Expr.arr.to_struct") {
                match listed(&arguments, "fields") {
                    Some(given) => {
                        arrays.insert(given.len());
                        repeated += usize::from(
                            (1..given.len()).any(|at| given[..at].contains(&given[at])),
                        );
                    }
                    None => unnamed += 1,
                }
            }
        }
        assert!(
            lists.contains(&1) && lists.contains(&2) && lists.contains(&3),
            "{lists:?}"
        );
        // The arrays of the sample are two wide: the width, narrower names and wider ones.
        assert!(
            arrays.contains(&1) && arrays.contains(&2) && arrays.contains(&3),
            "{arrays:?}"
        );
        assert!(unnamed > 20, "{unnamed} arrays are named by their indices");
        // Polars' schema resolution makes one field of a name given twice and execution makes two
        // of one name, which no column can hold: the editor refuses it, and a campaign does not
        // draw it.
        assert_eq!(repeated, 0, "{repeated} casts are given a name twice");
    }

    #[test]
    fn a_focus_on_polars_struct_draws_columns_literals_fields_of_structs_and_named_values() {
        let (mut made, mut several, mut columns, mut literals, mut fields, mut named) =
            (0, 0, 0, 0, 0, 0);
        for case in focused_cases("struct", 3000) {
            for arguments in arguments_of(&case, "polars.struct") {
                made += 1;
                let written = arguments.to_string();
                several += usize::from(
                    arguments["exprs"]["list"]
                        .as_array()
                        .is_some_and(|items| items.len() >= 2),
                );
                columns += usize::from(written.contains("polars.col"));
                literals += usize::from(written.contains("polars.lit"));
                fields += usize::from(written.contains("Expr.struct.field"));
                named += usize::from(
                    arguments["named_exprs"]["pairs"]
                        .as_array()
                        .is_some_and(|pairs| !pairs.is_empty()),
                );
            }
        }
        assert!(made > 300, "{made} structs made");
        assert!(several > 100, "{several} are made of several");
        assert!(
            columns > 100 && literals > 50,
            "{columns} columns, {literals} literals"
        );
        assert!(fields > 30, "{fields} hold the field of a struct");
        assert!(named > 30, "{named} hold a named value");
    }

    #[test]
    fn a_focus_on_structs_makes_most_cases_with_a_struct_to_read() {
        // The methods that read a struct follow one, so most of the cases of a focus on them have a
        // column that is.
        let cases = focused_cases("struct.", 1500);
        let with = cases
            .iter()
            .filter(|case| case.receiver == Representative::Struct)
            .count();
        assert!(
            with * 100 > cases.len() * 40,
            "{with} of {} cases",
            cases.len()
        );
    }

    #[test]
    fn a_filter_is_drawn_with_several_predicates_where_polars_judges_them_beside_one_another() {
        // Polars refuses an expression that expands to no column or to several as the one predicate
        // of a filter, and takes it beside others, so a campaign needs both forms of filter.
        let mut alone = 0;
        let mut several = 0;
        for offset in 0..3000 {
            let Some(case) = generate(&entropy(offset), None) else {
                continue;
            };
            let step = case.document.steps()[0].call();
            if step.entry_id() != "LazyFrame.filter" {
                continue;
            }
            match step.argument("predicates") {
                Some(Value::List(items)) if items.len() >= 2 => several += 1,
                Some(Value::List(_)) => alone += 1,
                _ => {}
            }
        }
        assert!(alone > 0, "a filter of one predicate is drawn");
        assert!(several > 0, "a filter of several predicates is drawn");
    }
}
