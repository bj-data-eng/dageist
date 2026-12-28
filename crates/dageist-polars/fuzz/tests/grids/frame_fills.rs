//! The grids of this file hold the frame steps `LazyFrame.shift`, `fill_null`, `clear` and `unique`
//! to Polars. They check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` of the release reads:
//!
//! - `shift` is the select of every column but the column of height, shifted by the method of an
//!   expression, with the column of height beside, so a table of no column keeps its rows;
//! - `fill_null` with a Python `int`, `float` or `bool` as `value` fills the columns of the dtypes
//!   of that Python type and the columns of the dtype Null. For an `int` or a `float`, these dtypes
//!   are the integers, floats and decimals of the dtype list Python holds where `matches_supertype`
//!   is true, and `Int64` or `Float64` where it is false. For a `bool`, the dtype is `Boolean`. The
//!   other columns are kept as they are. Any other `value` (an expression, a literal given a dtype
//!   among them) and every strategy fill every column by the method of an expression, on the table
//!   with its column of height. The document writes a numeric or Boolean literal without an
//!   explicit dtype as Python does, so `polars.lit(5)` is Python's `5`, and `polars.lit(5,
//!   dtype=Int64)` is the expression it is. It refuses a value and a strategy given both, neither,
//!   and a `limit` beside anything but the strategy `forward` or `backward`, before it asks Polars;
//! - `clear(n)` is the table of the schema with `n` rows of nulls, and with no rows where `n` is
//!   zero or the table has no column; the rows of a negative `n` are refused;
//! - `unique` is the native step, whose `subset` is a list of expressions, each a column or a value
//!   Polars adds to the table as a column of its own for the rows to be compared by, and whose
//!   `keep` is one of Python's four words. Python reads each key as a column name, a selector or an
//!   expression, and refuses a bare numeric or Boolean literal before it asks Polars.
//!
//! What the grids cross:
//!
//! - `shift`'s count `n` and `fill_value` in every form an expression takes (a column, its first
//!   value, the first row, a literal, a null with an explicit dtype, a numeric, string or Boolean
//!   literal without an explicit dtype, and a list literal) beside the integers and the floats at
//!   their edges given each dtype or no explicit dtype, the decimal among them, over a column of
//!   every class, on three tables: three rows with a null among them, no rows, and every column all
//!   null, in each of Polars' engines, which part on a count that is no integer and on a shift
//!   filled in memory;
//! - `fill_null`'s `value` in the same forms with `matches_supertype` unset, true and false; every
//!   strategy with `limit` at the edges of the integers; and every way a `value`, a strategy and a
//!   `limit` are given together, which Python refuses where they are not one of the two;
//! - `clear`'s count at the counts that keep a few rows, no row, and the one Python refuses;
//! - `unique`'s `subset` as no list, a list of no key, one key in each form an expression takes (a
//!   numeric and a Boolean literal without an explicit dtype among them) and two keys, with every
//!   `keep` and `maintain_order`, in each of Polars' engines;
//! - the whole table of the world at once, as a document gives it;
//! - the dtype each column is given, in the schema the step resolves and the result of its
//!   execution, held to what Polars' own methods give column by column as Python's source picks the
//!   columns: the grid reads that from the source of Python and not from the builder, with
//!   `fill_null`'s `value` an integer, a float and a Boolean literal without an explicit dtype, and
//!   each of them given its dtype, under every setting of `matches_supertype`;
//! - a select after each step, judged on the table the step gives, in each of Polars' engines, the
//!   table of the step made in the engine as well;
//! - a table of no column, whose rows each step gives as Python does, in each of Polars' engines.
//!
//! Polars is asked as a step, in the rows of the table, and a cell is agreed on where the walk and
//! Polars both allow the step, or both refuse it. The grids that name no engine ask the one Polars
//! picks, which streams these steps.
//!
//! What the axes leave out, and why:
//!
//! - the other frame steps, which the issue leaves for their own batches;
//! - a count of `clear` past a few rows: the step makes `n` rows of nulls at once, so the counts
//!   are 0, 1, 2, 3 and 100 beside -1, and the engine's limit on rows is held by its own tests;
//! - a string, a date, a datetime, a duration or a time written as Python writes it as `value` of
//!   `fill_null`, which Python reads as a string or an object that picks the columns of its dtype,
//!   where a document holds each as an expression, that fills every column: the expressions of
//!   every dtype are crossed, and so are list literals, but the picks by the Python type of a
//!   string, a date, a datetime, a duration and a time are not, which the document cannot write
//!   alone (#408);
//! - the spelling `pl.lit` of a numeric or Boolean literal. The text form reads `pl.lit(n)` as the
//!   bare `n`, as the document holds one for the other. So Python's `lf.fill_null(pl.lit(0))`,
//!   which fills every column, and `lf.unique(pl.lit(5))`, which Python runs, are not written. The
//!   cells ask a numeric or Boolean literal as the document holds it, without an explicit dtype and
//!   with one (#408);
//! - a list of lists, which the editor does not write as a literal, and a list of a struct or a
//!   decimal;
//! - a quick run keeps the first column of each dtype group (`Column::dtype_group`) that the world
//!   holds (`columns_of_run`) for the grids that cross the arguments. Each step reads the dtype of
//!   a column and not its time unit, time zone or precision. The grids of the dtypes and of the
//!   whole table cross every column.

use dageist_catalog::allowed::Representative;
use dageist_catalog::choices::FILL_STRATEGY;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{
    boolean, call, choice, column, column_then, expression_from, integer, many,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::lists;
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    AnyValue, DataFrame, DataType, Engine, FillNullStrategy, IntoLazy, Scalar, Series, col, lit,
};
use serde_json::{Map, Value, json};

use super::rolling::{
    Form, NO_CLASS, given, known_unbuildable, select, where_a_literal_does_not_cast,
};
use super::value_methods::{Operand, operands};

const SHIFT: &str = "LazyFrame.shift";
const FILL_NULL: &str = "LazyFrame.fill_null";
const CLEAR: &str = "LazyFrame.clear";
const UNIQUE: &str = "LazyFrame.unique";

/// The table a cell runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Rows,
    NoRows,
    AllNull,
}

fn tables() -> Choices<Table> {
    Choices::of(
        "table",
        [
            ("three rows, a null among them", Table::Rows),
            ("no rows", Table::NoRows),
            ("every column all null", Table::AllNull),
        ],
    )
}

fn shaped(frame: &DataFrame, table: Table) -> DataFrame {
    match table {
        Table::Rows => frame.clone(),
        Table::NoRows => frame.clear(),
        Table::AllNull => {
            let nulls: Vec<_> = frame
                .columns()
                .iter()
                .map(|held| Series::full_null(held.name().clone(), held.len(), held.dtype()).into())
                .collect();
            DataFrame::new(frame.height(), nulls).expect("columns of one height")
        }
    }
}

/// What `fill_null` is given as its `value` in the grids of the dtypes. It is a numeric or Boolean
/// literal without an explicit dtype, which Python reads by its type and which picks the columns it
/// fills. It is also each of those literals given its dtype, which Python reads as an expression
/// and fills every column with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filler {
    /// An integer literal without an explicit dtype, Python's `int`.
    IntegerWithoutDtype,
    /// A float literal without an explicit dtype, Python's `float`.
    FloatWithoutDtype,
    /// A Boolean literal without an explicit dtype, Python's `bool`.
    BooleanWithoutDtype,
    /// An integer given the dtype `Int64`.
    Int64,
    /// A float given the dtype `Float64`.
    Float64,
    /// A Boolean given the dtype `Boolean`.
    Boolean,
}

impl Filler {
    const ALL: [Self; 6] = [
        Self::IntegerWithoutDtype,
        Self::FloatWithoutDtype,
        Self::BooleanWithoutDtype,
        Self::Int64,
        Self::Float64,
        Self::Boolean,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::IntegerWithoutDtype => "an integer",
            Self::FloatWithoutDtype => "a float",
            Self::BooleanWithoutDtype => "a Boolean",
            Self::Int64 => "an integer as Int64",
            Self::Float64 => "a float as Float64",
            Self::Boolean => "a Boolean as Boolean",
        }
    }

    /// The value as the document writes it.
    fn written(self) -> (Written, Option<&'static str>) {
        match self {
            Self::IntegerWithoutDtype => (Written::Integer(1), None),
            Self::FloatWithoutDtype => (Written::Float(1.5), None),
            Self::BooleanWithoutDtype => (Written::Boolean(true), None),
            Self::Int64 => (Written::Integer(1), Some("Int64")),
            Self::Float64 => (Written::Float(1.5), Some("Float64")),
            Self::Boolean => (Written::Boolean(true), Some("Boolean")),
        }
    }

    fn expression(self) -> Value {
        let (written, word) = self.written();
        written.expression(word)
    }

    /// Whether Python reads the value by its numeric or Boolean type, which picks the columns.
    const fn is_python_scalar(self) -> bool {
        matches!(
            self,
            Self::IntegerWithoutDtype | Self::FloatWithoutDtype | Self::BooleanWithoutDtype
        )
    }

    /// The value as Polars' own method is given it: a numeric literal without an explicit dtype is
    /// dynamic, as Python's is.
    fn native(self) -> polars::prelude::Expr {
        match self {
            Self::IntegerWithoutDtype => lit(1_i64),
            Self::FloatWithoutDtype => lit(1.5_f64),
            Self::BooleanWithoutDtype => lit(true),
            Self::Int64 => lit(Scalar::new(DataType::Int64, AnyValue::Int64(1))),
            Self::Float64 => lit(Scalar::new(DataType::Float64, AnyValue::Float64(1.5))),
            Self::Boolean => lit(Scalar::new(DataType::Boolean, AnyValue::Boolean(true))),
        }
    }

    /// Whether Python's `fill_null` fills a column of `dtype` with it where `matches_supertype` is
    /// `supertype`, as `lazyframe/frame.py` of the release picks them: the dtypes the Python type
    /// of the value lists, and the dtype Null; every column for an expression.
    fn python_fills(self, dtype: &DataType, supertype: bool) -> bool {
        if !self.is_python_scalar() || matches!(dtype, DataType::Null) {
            return true;
        }
        let number = matches!(
            dtype,
            DataType::Int8
                | DataType::Int16
                | DataType::Int32
                | DataType::Int64
                | DataType::Int128
                | DataType::UInt8
                | DataType::UInt16
                | DataType::UInt32
                | DataType::UInt64
                | DataType::Float32
                | DataType::Float64
                | DataType::Decimal(..)
        );
        match self {
            Self::BooleanWithoutDtype => matches!(dtype, DataType::Boolean),
            _ if supertype => number,
            Self::IntegerWithoutDtype => matches!(dtype, DataType::Int64),
            _ => matches!(dtype, DataType::Float64),
        }
    }
}

/// The keys a `subset` is given.
#[derive(Debug, Clone)]
enum Keys {
    /// No `subset`: every column.
    Absent,
    /// A list of no key.
    Empty,
    /// The column of the cell in each form, and the helper column of integers beside it where the
    /// cell says.
    Of(Vec<Key>),
}

#[derive(Debug, Clone, Copy)]
enum Key {
    Held(Form),
    /// A Boolean literal without an explicit dtype, which a column of no class has no form for.
    BooleanWithoutDtype,
    Helper,
}

#[derive(Default, Clone)]
struct Point {
    entry: Option<&'static str>,
    column: Option<Column>,
    /// The column an operand reads, which the table holds beside the column of the cell.
    reads: Option<String>,
    table: Option<Table>,
    whole: bool,
    arguments: Map<String, Value>,
    keys: Option<Keys>,
    /// The select that follows the step, which a cell asks of instead of the step itself: the call
    /// it makes of the column, or `None` for the column alone.
    then: Option<Option<&'static str>>,
    /// The engine of Polars the query is executed in, where the cell says: the one Polars picks
    /// otherwise.
    engine: Option<Engine>,
    /// What `fill_null` is given as its `value`, where the cell says which Python type it is.
    filler: Option<Filler>,
}

impl Point {
    fn set(&mut self, parameter: &str, value: Value) {
        self.arguments.insert(parameter.to_owned(), value);
    }
}

fn question() -> Question {
    Question::any_refusal().at(Depth::Execution)
}

/// The question a cell asks: in the engine it names, or the one Polars picks.
fn question_of(point: &Point) -> Question {
    point
        .engine
        .map_or_else(question, |engine| question().on(engine))
}

/// The entry the cell asks about, if the catalogue holds it.
fn held(entry: &str) -> Result<(), String> {
    dageist_catalog::entry(entry)
        .map(|_| ())
        .ok_or_else(|| format!("the catalogue holds no entry {entry}"))
}

/// The words the catalogue gives `keep` of a unique, which of the rows that repeat it keeps; no
/// word where it holds no such step.
fn unique_keep() -> &'static [&'static str] {
    dageist_catalog::entry(UNIQUE)
        .and_then(|entry| entry.parameters().iter().find(|held| held.name() == "keep"))
        .map_or(&[], |parameter| match parameter.kind() {
            dageist_catalog::Kind::Choice(words) => words,
            _ => &[],
        })
}

fn working(point: &Point) -> Result<DataFrame, String> {
    let table = point.table.ok_or("no table")?;
    let frame = if point.whole {
        World::get().frame().clone()
    } else {
        let column = point.column.as_ref().ok_or("no column")?;
        let mut labels = vec![column.label.as_str()];
        if let Some(read) = &point.reads {
            labels.push(read.as_str());
        }
        World::get().of(&labels)
    };
    Ok(shaped(&frame, table))
}

/// The arguments of the cell, with the `subset` made of the keys it holds.
fn arguments_of(point: &Point) -> Result<Value, String> {
    let mut arguments = point.arguments.clone();
    match &point.keys {
        None | Some(Keys::Absent) => {}
        Some(Keys::Empty) => {
            arguments.insert("subset".to_owned(), many(Vec::new()));
        }
        Some(Keys::Of(keys)) => {
            let held_column = point.column.as_ref().ok_or("no column")?;
            let mut items = Vec::new();
            for key in keys {
                items.push(match key {
                    Key::Held(form) => {
                        let (root, methods) = given(held_column, *form, select(), "as a key")?;
                        expression_from(root, methods)
                    }
                    Key::BooleanWithoutDtype => Written::Boolean(true).expression(None),
                    Key::Helper => column("n"),
                });
            }
            arguments.insert("subset".to_owned(), many(items));
        }
    }
    Ok(Value::Object(arguments))
}

fn case(point: &Point) -> Result<Case, String> {
    if let Some(then) = point.then {
        return select_after(point, then);
    }
    let entry = point.entry.ok_or("no step")?;
    held(entry)?;
    Case::of_step(
        entry,
        arguments_of(point)?,
        working(point)?,
        Connections::new(),
    )
}

/// What a quick run keeps of the columns: one column of each dtype group (`Column::dtype_group`),
/// as the grids of the other methods do. The grids of the dtypes cross every column, each class of
/// integer and float among them, which Python's `fill_null` tells apart.
fn classes() -> Choices<Column> {
    World::get().columns_of_run("column")
}

/// Every column of the world.
fn columns() -> Choices<Column> {
    World::get().columns("column")
}

// ---------------------------------------------------------------------------
// Operands as the arguments of a step

/// The integer `number` as an expression a step is given, a literal without an explicit dtype, for
/// a parameter that takes an expression.
fn integer_without_dtype(number: i64) -> Value {
    Written::Integer(number).expression(None)
}

/// An operand as the expression a step is given.
fn expression_of(operand: &Operand) -> Result<Value, String> {
    match operand {
        Operand::Column(held, form) => {
            let (root, methods) = given(held, *form, select(), "as an argument")?;
            Ok(expression_from(root, methods))
        }
        Operand::Literal(written, word) => Ok(written.expression(word.as_deref())),
    }
}

/// The dtype group of the dtype word a literal is given: no dtype, or the group of its class.
fn dtype_group_of_word(word: Option<&str>) -> &'static str {
    word.map_or("no dtype", |word| {
        Representative::from_name(word).map_or("a dtype of no class", axes::dtype_group_of_run)
    })
}

/// The group of an operand, of which a quick run keeps one. For a column, it is the form and the
/// dtype group of the column. For a literal, it is the type of its value and the dtype group of its
/// dtype, and for an integer without an explicit dtype also its sign and class.
fn kind_of_operand(operand: &Operand) -> String {
    match operand {
        Operand::Column(held, form) => format!("{form:?} of {}", held.dtype_group()),
        Operand::Literal(written, word) => {
            let kind = match (written, word) {
                (Written::Integer(number), None) => {
                    format!("integer {:?}", literals::sign_and_dtype_of_integer(*number))
                }
                (Written::Integer(_), Some(_)) => "integer".to_owned(),
                (Written::Float(_), _) => "a float".to_owned(),
                (Written::String(_), _) => "a string".to_owned(),
                (Written::Boolean(_), _) => "a Boolean".to_owned(),
                (Written::Null, _) => "a null".to_owned(),
            };
            format!("{kind} as {}", dtype_group_of_word(word.as_deref()))
        }
    }
}

/// What a cell gives for a parameter that is an expression: the expression, and the column of the
/// world it reads, if it reads one.
type Given = (Value, Option<String>);

/// Every form of an expression a parameter is given. A quick run keeps one of each group that
/// [`kind_of_operand`] gives.
fn expressions(name: &'static str) -> Choices<Given> {
    let mut axis = operands(name);
    for (label, written) in [
        ("a string literal", Written::String("x".to_owned())),
        ("a Boolean literal", Written::Boolean(true)),
    ] {
        axis = axis.with(label, Operand::Literal(written, None));
    }
    let kept = axis.one_of_each(
        Scale::of_run(),
        "form of a column, type of a literal's value and dtype given",
        |_, operand| kind_of_operand(operand),
    );
    let mut made = Choices::new(name);
    for (label, operand) in kept.iter() {
        match expression_of(operand) {
            Ok(value) => {
                let reads = match operand {
                    Operand::Column(held, _) => Some(held.label.clone()),
                    Operand::Literal(..) => None,
                };
                made = made.with(label, (value, reads));
            }
            Err(reason) => made = made.leave_out(label, reason),
        }
    }
    // A numeric literal or a null given the dtype Decimal. A quick run's thinning by dtype group
    // would take it for one of the other numeric dtypes.
    for (word_label, word) in literals::dtype_words().iter() {
        if word_label != Representative::Decimal.name() {
            continue;
        }
        for written in [Written::Integer(1), Written::Float(0.5), Written::Null] {
            made = made.with(
                written.label_as(word.as_deref()),
                (written.expression(word.as_deref()), None),
            );
        }
    }
    // A list literal: every sequence of elements of up to two classes, and a list of dates given
    // its dtype.
    for (label, list) in lists::sequences(2).iter() {
        made = made.with(
            format!("a list literal {label}"),
            (list.expression(None), None),
        );
    }
    for (label, list) in lists::temporal_strings().iter().take(1) {
        made = made.with(
            format!("a list literal {label} as List(Date)"),
            (list.expression(Some("List(Date)")), None),
        );
    }
    made.leave_out(
        "a list of lists",
        "a document holds a list literal of values, one deep",
    )
}

fn expressions_into(parameter: &'static str) -> Choices<(&'static str, Given)> {
    expressions("value").map(|given| (parameter, given))
}

// ---------------------------------------------------------------------------
// shift

fn counts() -> Choices<Option<i64>> {
    Choices::of(
        "count",
        [
            ("the default of one", None),
            ("-1", Some(-1)),
            ("0", Some(0)),
            ("100", Some(100)),
        ],
    )
}

fn shift_counts_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-shift-counts")
        .axis(
            expressions_into("n"),
            |point, (parameter, (value, reads))| {
                point.entry = Some(SHIFT);
                point.set(parameter, value.clone());
                point.reads.clone_from(reads);
            },
        )
        .axis(classes(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question_of(point).judge(case(point)))
}

#[test]
fn every_count_of_a_shift_is_what_polars_says() {
    shift_counts_verdicts().assert_agree(&known(), 20_000);
}

fn shift_fills_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-shift-fills")
        .axis(
            expressions_into("fill_value"),
            |point, (parameter, (value, reads))| {
                point.entry = Some(SHIFT);
                point.set(parameter, value.clone());
                point.reads.clone_from(reads);
            },
        )
        .axis(counts(), |point, count| {
            if let Some(count) = count {
                point.set("n", integer_without_dtype(*count));
            }
        })
        .axis(classes(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question_of(point).judge(case(point)))
}

#[test]
fn every_fill_of_a_shift_is_what_polars_says() {
    shift_fills_verdicts().assert_agree(&known(), 50_000);
}

// ---------------------------------------------------------------------------
// fill_null

/// How `matches_supertype` is given: not at all, true and false.
fn supertypes() -> Choices<Option<bool>> {
    Choices::of(
        "matches_supertype",
        [
            ("unset", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

fn fill_values_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-fill-null-values")
        .axis(
            expressions_into("value"),
            |point, (parameter, (value, reads))| {
                point.entry = Some(FILL_NULL);
                point.set(parameter, value.clone());
                point.reads.clone_from(reads);
            },
        )
        .axis(supertypes(), |point, supertype| {
            if let Some(supertype) = supertype {
                point.set("matches_supertype", boolean(*supertype));
            }
        })
        .axis(classes(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| question.judge(case(point)))
}

#[test]
fn every_value_of_a_fill_null_is_what_polars_says() {
    fill_values_verdicts().assert_agree(&known(), 100_000);
}

/// The limits a fill takes: `None`, and the integers at their edges, of which a quick run keeps
/// each sign and each smallest integer class that holds one.
fn limits() -> Choices<Option<Written>> {
    let mut axis: Choices<Option<Written>> = Choices::new("limit").with("unset", None);
    for (label, written) in literals::edge_integers().iter() {
        axis = axis.with(label, Some(written.clone()));
    }
    axis.one_of_each(
        Scale::of_run(),
        "the sign of the limit and the smallest class of integers that holds it",
        |label, written| match written {
            Some(Written::Integer(number)) => {
                format!("{:?}", literals::sign_and_dtype_of_integer(*number))
            }
            _ => label.to_owned(),
        },
    )
}

/// The limits that a fill refuses when the step is built: the integers of the unthinned axis of the
/// limits that are negative or past an index of 32 bits.
fn limits_out_of_range() -> Vec<String> {
    literals::edge_integers()
        .iter()
        .filter(|(_, written)| {
            matches!(written, Written::Integer(number)
                if *number < 0 || *number > i64::from(u32::MAX))
        })
        .map(|(label, _)| label.to_owned())
        .collect()
}

fn strategies() -> Choices<&'static str> {
    Choices::of("strategy", FILL_STRATEGY.iter().map(|word| (*word, *word)))
}

fn fill_strategies_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-fill-null-strategies")
        .axis(strategies(), |point, word| {
            point.entry = Some(FILL_NULL);
            point.set("strategy", choice(word));
        })
        .axis(limits(), |point, limit| {
            if let Some(limit) = limit {
                point.set("limit", limit.json());
            }
        })
        .axis(classes(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| question.judge(case(point)))
}

#[test]
fn every_strategy_and_limit_of_a_fill_null_is_what_polars_says() {
    fill_strategies_verdicts().assert_agree(&known(), 10_000);
}

/// Which of a value, a strategy and a limit a cell gives: Python takes a value or a strategy, and
/// refuses both and neither, and a limit with anything but the strategies that carry one.
#[derive(Debug, Clone, Copy)]
struct Together {
    value: bool,
    strategy: Option<&'static str>,
    limit: bool,
}

fn together() -> Choices<Together> {
    let mut axis = Choices::new("given");
    for value in [false, true] {
        for strategy in [None, Some("forward"), Some("zero")] {
            for limit in [false, true] {
                let label = format!(
                    "{}{}{}",
                    if value { "value " } else { "" },
                    strategy.map_or(String::new(), |word| format!("{word} ")),
                    if limit { "limit" } else { "" },
                );
                let label = if label.is_empty() {
                    "nothing".to_owned()
                } else {
                    label.trim().to_owned()
                };
                axis = axis.with(
                    label,
                    Together {
                        value,
                        strategy,
                        limit,
                    },
                );
            }
        }
    }
    axis
}

fn fill_together_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-fill-null-together")
        .axis(together(), |point, given| {
            point.entry = Some(FILL_NULL);
            if given.value {
                point.set("value", integer_without_dtype(0));
            }
            if let Some(word) = given.strategy {
                point.set("strategy", choice(word));
            }
            if given.limit {
                point.set("limit", integer(1));
            }
        })
        .axis(classes(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| question.judge(case(point)))
}

#[test]
fn a_value_and_a_strategy_and_a_limit_given_together_are_what_polars_says() {
    fill_together_verdicts().assert_agree(&known(), 1_000);
}

// ---------------------------------------------------------------------------
// clear

/// The counts a `clear` is given: a few rows, zero, and the one Python refuses.
fn clear_counts() -> Choices<Option<i64>> {
    Choices::of(
        "count",
        [
            ("the default of zero", None),
            ("-1", Some(-1)),
            ("0", Some(0)),
            ("1", Some(1)),
            ("2", Some(2)),
            ("3", Some(3)),
            ("100", Some(100)),
        ],
    )
}

fn clear_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-clear")
        .axis(clear_counts(), |point, count| {
            point.entry = Some(CLEAR);
            if let Some(count) = count {
                point.set("n", integer(*count));
            }
        })
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| question.judge(case(point)))
}

#[test]
fn every_count_of_a_clear_is_what_polars_says() {
    clear_verdicts().assert_agree(&known(), 1_500);
}

// ---------------------------------------------------------------------------
// unique

/// The `subset`s the grid gives, each by the forms of the column it holds.
fn keys() -> Vec<(&'static str, Keys)> {
    let mut all = vec![
        ("no subset", Keys::Absent),
        ("a list of no key", Keys::Empty),
    ];
    for (label, form) in [
        ("the column", Form::Column),
        ("the first value of the column", Form::Scalar),
        ("the first row of the column", Form::FirstRow),
        ("a literal of its class", Form::Literal),
        (
            "a null of its class with an explicit dtype",
            Form::NullWithDtype,
        ),
        (
            "an integer without an explicit dtype",
            Form::IntegerWithoutDtype,
        ),
    ] {
        all.push((label, Keys::Of(vec![Key::Held(form)])));
    }
    all.push((
        "a Boolean without an explicit dtype",
        Keys::Of(vec![Key::BooleanWithoutDtype]),
    ));
    all.push((
        "the column and a column of integers",
        Keys::Of(vec![Key::Held(Form::Column), Key::Helper]),
    ));
    all.push((
        "the column twice",
        Keys::Of(vec![Key::Held(Form::Column), Key::Held(Form::Column)]),
    ));
    all
}

/// Every column with every `subset` it can be given, a pair only where the column has the forms the
/// `subset` holds: a literal or a null with the explicit dtype of a class the editor writes no
/// literal of is left out, with the reason, where it is no cell to judge.
fn columns_and_keys() -> Choices<(Column, Keys)> {
    let mut axis = Choices::new("column and subset");
    for (column_label, column) in World::get().columns("column").iter() {
        for (keys_label, keys) in keys() {
            let label = format!("{column_label}, {keys_label}");
            let unmade = match &keys {
                Keys::Of(held) => held.iter().find_map(|key| match key {
                    Key::Held(form) => given(column, *form, select(), "as a key").err(),
                    Key::BooleanWithoutDtype | Key::Helper => None,
                }),
                Keys::Absent | Keys::Empty => None,
            };
            axis = match unmade {
                None => axis.with(label, (column.clone(), keys)),
                Some(reason) => axis.leave_out(label, reason),
            };
        }
    }
    axis
}

/// The engines of Polars the query is executed in: the one Polars picks for the plan, and each of
/// the two, which part on a list of no key (the streaming engine panics where the in-memory one
/// refuses), on a binary shifted with a fill (the in-memory engine has no method for it), on a
/// count of a shift that is a categorical, an enum or a binary, and on a shift filled with a dtype
/// that has no supertype in common with the column (the streaming engine panics where the in-memory
/// one refuses or executes it).
fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("the one Polars picks", Engine::Auto),
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

fn keep_words() -> Choices<Option<&'static str>> {
    let mut axis = Choices::new("keep").with("the default of any", None);
    for word in unique_keep() {
        axis = axis.with(*word, Some(*word));
    }
    axis
}

fn orders() -> Choices<Option<bool>> {
    Choices::of(
        "maintain_order",
        [
            ("unset", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

fn unique_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unique")
        .axis(columns_and_keys(), |point, (column, keys)| {
            point.entry = Some(UNIQUE);
            point.column = Some(column.clone());
            point.keys = Some(keys.clone());
        })
        .axis(keep_words(), |point, keep| {
            if let Some(keep) = keep {
                point.set("keep", choice(keep));
            }
        })
        .axis(orders(), |point, order| {
            if let Some(order) = order {
                point.set("maintain_order", boolean(*order));
            }
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question_of(point).judge(case(point)))
}

#[test]
fn every_unique_is_what_polars_says() {
    unique_verdicts().assert_agree(&known(), 20_000);
}

// ---------------------------------------------------------------------------
// The whole table of the world

/// The steps with the arguments of their defaults, and with one setting each.
fn plain() -> Choices<(&'static str, Value)> {
    let mut axis = Choices::new("step")
        .with("shift", (SHIFT, json!({})))
        .with(
            "shift -1",
            (SHIFT, json!({ "n": integer_without_dtype(-1) })),
        )
        .with(
            "shift filled",
            (SHIFT, json!({ "fill_value": integer_without_dtype(0) })),
        )
        .with(
            "fill_null 0",
            (FILL_NULL, json!({ "value": integer_without_dtype(0) })),
        )
        .with(
            "fill_null 0 without supertype",
            (
                FILL_NULL,
                json!({ "value": integer_without_dtype(0), "matches_supertype": boolean(false) }),
            ),
        );
    for word in FILL_STRATEGY {
        axis = axis.with(
            format!("fill_null {word}"),
            (FILL_NULL, json!({ "strategy": choice(word) })),
        );
    }
    axis = axis
        .with("clear", (CLEAR, json!({})))
        .with("clear 2", (CLEAR, json!({ "n": integer(2) })))
        .with("unique", (UNIQUE, json!({})));
    for word in unique_keep() {
        axis = axis.with(
            format!("unique {word}"),
            (
                UNIQUE,
                json!({ "keep": choice(word), "maintain_order": boolean(true) }),
            ),
        );
    }
    axis
}

fn whole_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-fills-whole")
        .axis(plain(), |point, (entry, arguments)| {
            point.entry = Some(entry);
            if let Value::Object(map) = arguments {
                point.arguments.clone_from(map);
            }
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| {
            let whole = Point {
                whole: true,
                ..point.clone()
            };
            question.judge(case(&whole))
        })
}

#[test]
fn every_step_over_the_whole_world_is_what_polars_says() {
    let mut known = known();
    // The walk refuses the step at the first column of the world that a rule refuses, a `Binary`
    // before the temporal columns.
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("step", "shift filled")
                .is("table", "no rows"),
            NO_SUPERTYPE,
        )
        .saying("rule shift-fill-meets-the-shifted-dtype")
        .shared(),
    );
    whole_verdicts().assert_agree(&known, 50);
}

// ---------------------------------------------------------------------------
// The dtype each column is given

fn strategy_of(word: &str) -> FillNullStrategy {
    match word {
        "forward" => FillNullStrategy::Forward(None),
        "backward" => FillNullStrategy::Backward(None),
        "min" => FillNullStrategy::Min,
        "max" => FillNullStrategy::Max,
        "mean" => FillNullStrategy::Mean,
        "zero" => FillNullStrategy::Zero,
        _ => FillNullStrategy::One,
    }
}

/// The table Polars' own methods give, column by column, as Python's source picks the columns, and
/// not as the step builds it.
fn native(point: &Point, frame: &DataFrame) -> Result<DataFrame, String> {
    let entry = point.entry.ok_or("no step")?;
    let made = panics::watch(|| match entry {
        SHIFT => {
            let shifted = match point.arguments.get("fill_value") {
                Some(_) => col("*").shift_and_fill(lit(1), lit(0)),
                None => col("*").shift(lit(1)),
            };
            frame
                .clone()
                .lazy()
                .select([shifted])
                .collect()
                .map_err(|error| error.to_string())
        }
        FILL_NULL => {
            let strategy = point
                .arguments
                .get("strategy")
                .and_then(|word| word.get("choice"))
                .and_then(Value::as_str);
            let supertype = point
                .arguments
                .get("matches_supertype")
                .and_then(|word| word.get("boolean"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let columns: Vec<_> = frame
                .columns()
                .iter()
                .map(|held| {
                    let name = held.name().clone();
                    match (strategy, point.filler) {
                        (Some(word), _) => col(name).fill_null_with_strategy(strategy_of(word)),
                        (None, Some(filler)) if filler.python_fills(held.dtype(), supertype) => {
                            col(name).fill_null(filler.native())
                        }
                        _ => col(name),
                    }
                })
                .collect();
            frame
                .clone()
                .lazy()
                .select(columns)
                .collect()
                .map_err(|error| error.to_string())
        }
        CLEAR => {
            // As Python makes it: each column empty and extended by `n` nulls, and no row where the
            // table has no column or `n` is `None`.
            let rows = point
                .arguments
                .get("n")
                .and_then(|n| n.get("integer"))
                .and_then(Value::as_u64)
                .map_or(0, |n| n as usize);
            if rows == 0 || frame.width() == 0 {
                Ok(frame.clear())
            } else {
                let columns = frame
                    .columns()
                    .iter()
                    .map(|held| {
                        polars::prelude::Column::new_empty(held.name().clone(), held.dtype())
                            .extend_constant(AnyValue::Null, rows)
                            .map_err(|error| error.to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                DataFrame::new(rows, columns).map_err(|error| error.to_string())
            }
        }
        _ => Ok(frame.clone()),
    });
    match made {
        Ok(Ok(table)) => Ok(table),
        Ok(Err(refused)) => Err(format!("Polars cannot make the table: {refused}")),
        Err(panic) => Err(format!("Polars panicked making the table: {panic}")),
    }
}

/// Whether the schema a step resolves and the result of its execution are the dtypes and the values
/// Polars' own methods give, column by column, and the same columns.
fn same_dtypes(point: &Point) -> Result<(), String> {
    let case = case(point)?;
    let expected = native(point, &case.working)?;
    let one = &case.document.steps()[0];
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    let planned = panics::watch(|| ask::schema_of(one, 0, &case.working, connected))
        .map_err(|panic| format!("Polars panicked at schema resolution: {panic}"))?
        .ok_or("the step cannot be asked")?
        .map_err(|refused| format!("Polars refused at schema resolution: {}", refused.reason))?;
    let ran = panics::watch(|| ask::collect(one, 0, &case.working, connected, 100))
        .map_err(|panic| format!("Polars panicked at execution: {panic}"))??;
    let expected_schema = expected.schema();
    for (name, dtype) in expected_schema.iter() {
        if planned.get(name) != Some(dtype) {
            return Err(format!(
                "schema resolution gives {} for {name}, where Polars' own method gives {dtype}",
                planned
                    .get(name)
                    .map_or_else(|| "no column".to_owned(), |held| held.to_string()),
            ));
        }
        if ran.schema().get(name) != Some(dtype) {
            return Err(format!(
                "execution gives {} for {name}, where Polars' own method gives {dtype}",
                ran.schema()
                    .get(name)
                    .map_or_else(|| "no column".to_owned(), |held| held.to_string()),
            ));
        }
    }
    if planned.len() != expected_schema.len() || ran.width() != expected.width() {
        return Err(format!(
            "schema resolution gives {} columns and execution {}, where Polars' own method \
             gives {}",
            planned.len(),
            ran.width(),
            expected.width()
        ));
    }
    // The values too: a numeric literal without an explicit dtype fills the columns Python picks,
    // and the other columns keep their nulls. Where the dtype is the same either way, as for an
    // integer filled into integers, the nulls are what tells the two apart. A unique gives the rows
    // in no order, so its values are the grid of its own rows, `frame-unique`'s.
    for (name, _) in expected_schema
        .iter()
        .filter(|_| point.entry != Some(UNIQUE))
    {
        let (Some(wanted), Some(got)) = (expected.column(name).ok(), ran.column(name).ok()) else {
            return Err(format!("execution gives no column {name}"));
        };
        if !got
            .as_materialized_series()
            .equals_missing(wanted.as_materialized_series())
        {
            return Err(format!(
                "execution gives {:?} for {name}, where Polars' own method gives {:?}",
                got.as_materialized_series(),
                wanted.as_materialized_series(),
            ));
        }
    }
    Ok(())
}

/// A cell the walk and Polars both allow is held to the dtypes and the values Polars' own methods
/// give.
fn judged_with_dtypes(point: &Point, question: &Question) -> Judged<Outcome> {
    let judged = question.judge(case(point));
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match same_dtypes(point) {
        Ok(()) => judged,
        Err(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes"),
    }
}

/// A step the dtype grids hold: the entry, its arguments, and for `fill_null` the value it is
/// given.
type Step = (&'static str, Value, Option<Filler>);

/// The steps whose dtypes the grid holds: the default shift and one that fills, `fill_null` given
/// each class of value (an integer, a float and a Boolean, written without an explicit dtype and
/// given one) under each setting of `matches_supertype`, each strategy to fill with, and the steps
/// that keep the schema. Python reads `matches_supertype` only where `value` is a numeric literal
/// without an explicit dtype. It ignores the setting for a Boolean and for an expression, so a
/// value given a dtype is one step whatever the setting is: `crossed` asks for the three settings
/// of it all the same, which the grid of the dtypes does as the control that the setting changes
/// nothing there, and its absence names the two settings left out.
fn dtype_steps(crossed: bool) -> Choices<Step> {
    let mut axis = Choices::new("step")
        .with("shift", (SHIFT, json!({}), None))
        .with(
            "shift filled",
            (
                SHIFT,
                json!({ "fill_value": integer_without_dtype(0) }),
                None,
            ),
        );
    for filler in Filler::ALL {
        for (word, supertype) in [
            ("unset", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ] {
            let label = format!("fill_null {} supertype {word}", filler.label());
            if supertype.is_some() && !crossed && !filler.is_python_scalar() {
                axis = axis.leave_out(
                    label,
                    "Python reads an expression before it reads `matches_supertype`, so the setting \
                     is the same step as the one left unset, which the grid of the dtypes holds \
                     under every setting as the control",
                );
                continue;
            }
            let mut arguments = json!({ "value": filler.expression() });
            if let Some(supertype) = supertype {
                arguments["matches_supertype"] = boolean(supertype);
            }
            axis = axis.with(label, (FILL_NULL, arguments, Some(filler)));
        }
    }
    for word in FILL_STRATEGY {
        axis = axis.with(
            format!("fill_null {word}"),
            (FILL_NULL, json!({ "strategy": choice(word) }), None),
        );
    }
    axis.with("clear", (CLEAR, json!({ "n": integer(2) }), None))
        .with("unique", (UNIQUE, json!({}), None))
}

fn dtypes_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-fills-dtypes")
        .axis(dtype_steps(true), |point, (entry, arguments, filler)| {
            point.entry = Some(entry);
            point.filler = *filler;
            if let Value::Object(map) = arguments {
                point.arguments.clone_from(map);
            }
        })
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| judged_with_dtypes(point, &question))
}

#[test]
fn every_step_resolves_and_executes_to_the_dtypes_polars_gives() {
    dtypes_verdicts().assert_agree(&known(), 3_000);
}

// ---------------------------------------------------------------------------
// A select after each step, on the table the step gives

/// The calls a select after a step makes of a column: no call, one that every dtype takes, one that
/// reads the value, and one for numeric dtypes only, so that the walk refuses some of the cells and
/// the dtype of the table it reads is held where it allows others.
fn selects() -> Choices<Option<&'static str>> {
    let mut axis = Choices::new("select").with("the column alone", None);
    for entry in [
        "Expr.is_null",
        "Expr.first",
        "Expr.max",
        "Expr.abs",
        "Expr.n_unique",
    ] {
        axis = axis.with(entry, Some(entry));
    }
    axis
}

/// The select of the column of the cell, with the call that follows it, run on the table the step
/// of the cell gives: the step is built and run as the engine builds and runs it.
fn select_after(point: &Point, then: Option<&'static str>) -> Result<Case, String> {
    let entry = point.entry.ok_or("no step")?;
    held(entry)?;
    let held_column = point.column.as_ref().ok_or("no column")?;
    let before = Point {
        then: None,
        ..point.clone()
    };
    let step = Case::of_step(
        entry,
        arguments_of(&before)?,
        working(&before)?,
        Connections::new(),
    )?;
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    let engine = point.engine.unwrap_or(Engine::Auto);
    let table = panics::watch(|| {
        ask::collect_on(
            engine,
            &step.document.steps()[0],
            0,
            &step.working,
            connected,
            100,
        )
    })
    .map_err(|panic| format!("Polars panicked making the table of the step: {panic}"))?
    .map_err(|refused| format!("Polars cannot make the table of the step: {refused}"))?;
    let expression = match then {
        None => column(&held_column.name),
        Some(entry) => column_then(&held_column.name, vec![call(entry, json!({}))]),
    };
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
        table,
        Connections::new(),
    )
}

/// The question a select after a step asks: the dtypes held, in the engine the cell names.
fn then_question(point: &Point) -> Question {
    question_of(point).with_dtypes().cannot_tell(|_| true)
}

fn then_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-fills-then")
        .axis(dtype_steps(false), |point, (entry, arguments, filler)| {
            point.entry = Some(entry);
            point.filler = *filler;
            if let Value::Object(map) = arguments {
                point.arguments.clone_from(map);
            }
        })
        .axis(classes(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(selects(), |point, then| point.then = Some(*then))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| then_question(point).judge(case(point)))
}

#[test]
fn a_select_after_every_step_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts().assert_agree(&known(), 20_000);
}

// ---------------------------------------------------------------------------
// A table of no column

/// The tables of no column: one of three rows, one of no rows.
fn no_columns() -> Choices<DataFrame> {
    Choices::of(
        "table",
        [
            (
                "three rows of no column",
                DataFrame::new(3, Vec::new()).expect("a table of three rows and no column"),
            ),
            (
                "no row of no column",
                DataFrame::new(0, Vec::new()).expect("a table of no row and no column"),
            ),
        ],
    )
}

/// What each step gives of a table of no column, as Python gives it, in each of Polars' engines:
/// `shift` and `fill_null` keep the rows (Python adds a column of height), `clear` gives the rows
/// of its count where the table has a column and no row where it has none, and `unique` gives one
/// row of three rows and no row of no rows.
fn shape_of_no_columns(entry: &str, arguments: &Value, table: &DataFrame) -> Result<(), String> {
    let case = Case::of_step(entry, arguments.clone(), table.clone(), Connections::new())?;
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    let expected = match entry {
        SHIFT | FILL_NULL => table.height(),
        // The table of the schema of no column holds no row, whatever the count is.
        CLEAR => 0,
        _ => usize::from(table.height() > 0),
    };
    for engine in [Engine::InMemory, Engine::Streaming] {
        let given = panics::watch(|| {
            ask::collect_on(
                engine,
                &case.document.steps()[0],
                0,
                &case.working,
                connected,
                100,
            )
        })
        .map_err(|panic| format!("Polars panicked on {engine:?}: {panic}"))??;
        if (given.height(), given.width()) != (expected, 0) {
            return Err(format!(
                "{entry} of a table of {} rows and no column gives {} rows and {} columns in \
                 {engine:?}, where Python gives {expected} and none",
                table.height(),
                given.height(),
                given.width()
            ));
        }
    }
    Ok(())
}

fn no_columns_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<(Option<(&'static str, Value)>, Option<DataFrame>)>::new("frame-fills-no-columns")
        .axis(dtype_steps(true), |point, (entry, arguments, _)| {
            point.0 = Some((*entry, arguments.clone()));
        })
        .axis(no_columns(), |point, table| point.1 = Some(table.clone()))
        .judge(|(step, table)| {
            let (entry, arguments) = step.clone().expect("a step");
            let table = table.clone().expect("a table");
            let judged = question.judge(held(entry).and_then(|()| {
                Case::of_step(entry, arguments.clone(), table.clone(), Connections::new())
            }));
            if !matches!(judged.outcome(), Outcome::BothAllow) {
                return judged;
            }
            match shape_of_no_columns(entry, &arguments, &table) {
                Ok(()) => judged,
                Err(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the shape"),
            }
        })
}

#[test]
fn every_step_over_a_table_of_no_column_gives_the_rows_python_gives() {
    no_columns_verdicts().assert_agree(&known(), 20);
}

// ---------------------------------------------------------------------------
// What the grids know of where the walk and Polars part

/// The forms of a value that are a scalar: a literal, the first value of a column, a string or a
/// Boolean literal, and a null with an explicit dtype; a column and the first row of one are not.
const SCALAR_FORMS: [&str; 5] = [
    " a literal",
    " a scalar",
    " literal",
    "a null with an explicit dtype",
    " as ",
];

/// What the grids leave apart, which each line names with its cause. Each line is shared: a grid
/// that crosses no cell it names does not fail for it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(known_unbuildable_here());
    known.extend(known_by_design());
    known.extend(known_in_memory());
    known.extend(known_in_memory_methods());
    known.extend(known_ranges());
    known.extend(known_values());
    known.extend(known_counts());
    known.extend(known_strategies());
    known.extend(known_unique());
    known.into_iter().map(Known::shared).collect()
}

/// Where Polars' engines part on a `unique`, which the grid asks of each.
fn known_unique() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .contains_one_of("column and subset", [", the first row of the column"])
                .is("engine", "in memory"),
            "a key of the first row of a column, which is one row where the table has more: the \
             in-memory engine refuses it as a series whose length does not match the table's \
             height, where the streaming engine and the one Polars picks take it as a scalar for \
             every row; the walk allows it, as the same key in the others is accepted (a Polars \
             bug candidate, #292)",
        )
        .saying("doesn't match the DataFrame height"),
    ]
}

/// The cells no grid can build, and the ones Polars cannot make the table of a step for.
fn known_unbuildable_here() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "step",
                [
                    "fill_null a Boolean as Boolean supertype unset",
                    "fill_null a float as Float64 supertype unset",
                    "fill_null an integer as Int64 supertype unset",
                    "fill_null max",
                    "fill_null mean",
                    "fill_null min",
                    "fill_null one",
                    "fill_null zero",
                    "shift filled",
                ],
            ),
            "the grid asks Polars for the table a step gives to judge what a select does after it, \
             and a step Polars refuses at execution makes no table",
        )
        .saying("Polars cannot make the table of the step"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("step", "shift filled")
                .one_of("engine", ["streaming", "the one Polars picks"]),
            "the grid asks Polars for the table a step gives to judge what a select does after it, \
             and a step Polars panics on makes no table (a Polars bug candidate, #292)",
        )
        .saying("Polars panicked making the table of the step"),
    ]
}

/// What a label of the `value` axis ends with where the fill is a numeric literal without an
/// explicit dtype.
const WITHOUT_DTYPE: &str = " as none";

/// The columns whose shift the rule `shift-fill-meets-the-shifted-dtype` judges by their dtype
/// alone: a binary, a categorical and an enum, and the nested ones whose inner dtype no rule reads.
/// A struct is not among them: it takes the one fill, a numeric literal without an explicit dtype,
/// that a list does not, with the results of its own.
const JUDGED_BY_THE_SHIFTED_DTYPE: [&str; 6] = [
    "List(",
    "Array(",
    "Binary",
    "Categorical",
    "Enum",
    "empty lists",
];

/// The dtypes whose values fill a `String`, a `Null` and their own dtype alone.
const OWN_DTYPE_FILLS: [&str; 3] = ["Binary", "Categorical", "Enum"];

/// Why the walk refuses a shift whose fill has no supertype with what it shifts, where
/// Polars' streaming engine, which is the one it picks, runs it on some counts and tables.
const NO_SUPERTYPE: &str = "Polars' streaming engine, which is the one it picks, does not \
     refuse at schema resolution a shift whose fill has no supertype with what it shifts. At \
     execution it panics where the shift keeps some of the rows and fills the others. It gives a \
     column where the count keeps all the rows or no row, or the table has no row. The count and \
     the rows decide which, and the walk reads neither: it refuses every such shift by the rule, \
     as the development branch does at schema resolution, stricter by design where the count keeps \
     no row, or all of them, or the table has no row";

/// A struct shifted with a numeric literal without an explicit dtype where no row holds a struct
/// to keep or to fill. Each engine and the development branch resolve it to the dtype of the
/// literal, and the source of Polars 2.2.0 marks it to raise a type error in 3.0.
const STRUCT_SHIFT_FILLED_WITHOUT_DTYPE_WHERE_NO_ROW_HOLDS_ONE: &str = "a struct shifted with a numeric \
     literal without an explicit dtype, where the table has no row or holds nulls alone. Polars \
     resolves the column to the dtype of the literal and gives a column of it instead of the \
     struct, in each of its engines and in the development branch. Its source marks the form to \
     raise a type error in 3.0. Where a row holds a struct, its in-memory engine refuses the shift \
     and its streaming engine panics where the shift keeps some of the rows and fills the others \
     (a Polars bug candidate, #292). The walk refuses it by the rule, as the form is meant to be \
     refused: stricter by design where no row holds a struct";

/// A struct shifted with a numeric literal without an explicit dtype on the three rows of the
/// tables, in Polars' streaming engine.
const STRUCT_SHIFT_FILLED_WITHOUT_DTYPE_ON_ROWS: &str = "a struct shifted with a numeric literal without \
     an explicit dtype, on three rows that hold a struct. Polars' streaming engine, which is the \
     one it picks, gives a column of the dtype of the literal where the count fills every row. \
     Where the count keeps every row, it gives a struct whose fields are cast to the dtype of the \
     literal, a string among them becoming nulls (a Polars bug candidate, #292). It panics where \
     the count keeps some rows and fills the others, and the in-memory engine refuses every \
     count. The walk refuses it by the rule, as the form is meant to be refused and the source of \
     Polars 2.2.0 marks it to raise a type error in 3.0: stricter by design where the count keeps \
     no row, or all of them";

/// The line that names `pattern` for the cells of Polars' streaming engine, which is the one Polars
/// picks: those of the grids that ask each engine, in the engine Polars picks and in the streaming
/// engine.
fn streaming_line(pattern: &Pattern, reason: &'static str, saying: &'static str) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern
            .clone()
            .one_of("engine", ["the one Polars picks", "streaming"]),
        reason,
    )
    .saying(saying)
}

/// The line that names `pattern` for the cells of the grid of the dtypes, which names no engine and
/// asks the one Polars picks, which streams these steps, and shifts with a numeric literal without
/// an explicit dtype in its step `shift filled`.
fn dtypes_line(pattern: &Pattern, reason: &'static str, saying: &'static str) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern.clone().is("step", "shift filled"),
        reason,
    )
    .saying(saying)
}

/// The lines that name `pattern` for the cells whose fill is a numeric literal without an explicit
/// dtype, in every engine: the grids that cross the fill name it as the `value`, and the grid of
/// the dtypes asks it as its step `shift filled`.
fn without_dtype_lines(
    pattern: &Pattern,
    reason: &'static str,
    saying: &'static str,
) -> Vec<Known<Kind>> {
    [
        pattern.clone().contains_one_of("value", [WITHOUT_DTYPE]),
        pattern.clone().is("step", "shift filled"),
    ]
    .into_iter()
    .map(|pattern| Known::new(Kind::WalkRefusesOnly, pattern, reason).saying(saying))
    .collect()
}

/// What the walk refuses and Polars allows on purpose.
fn known_by_design() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("column", ["List(", "Array("]),
            "the tables do not measure the method on a list or an array of that inner dtype, which \
             Polars may panic on, so the rule element-dtype-is-measured leaves it out: stricter by \
             design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("value", ["List(", "Array("]),
            "the tables do not measure the method on a list or an array of that inner dtype, which \
             Polars may panic on, so the rule element-dtype-is-measured leaves it out: stricter by \
             design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("step", ["fill_null", "shift"]),
            "the tables do not measure the method on a list or an array of that inner dtype, which \
             Polars may panic on, so the rule element-dtype-is-measured leaves it out of the table \
             of the world: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("value", [" the first row"]),
            "the first row is a scalar on every table that has a row, which Polars broadcasts to \
             the rows of the others or takes as a scalar. The walk reads it as a count the data \
             decide, which is neither a scalar nor the table's rows: stricter by design",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("strategy", ["max", "mean", "min", "one", "zero"]),
            "Polars refuses a strategy that a dtype does not take, the smallest, the largest, the \
             mean, zero or one of a list, an array, a struct, strings, nulls or Booleans, only \
             where the column holds a null it computes the fill of, and resolves and executes the \
             same step on a table of no row, of no null in the column or of nulls alone, where a \
             mean has no value to take; the tables were measured on a column that holds nulls: \
             stricter by design",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: fill null strategy not yet supported",
            "tables of Polars at Execution: fill-null strategy",
            "tables of Polars at Execution: `mean` operation not supported",
            "rule struct-is-filled-forward-or-backward",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("given", "zero"),
            "Polars refuses a strategy that a dtype does not take, the smallest, the largest, the \
             mean, zero or one of a list, an array, a struct, strings, nulls or Booleans, only \
             where the column holds a null it computes the fill of, and resolves and executes the \
             same step on a table of no row, of no null in the column or of nulls alone, where a \
             mean has no value to take; the tables were measured on a column that holds nulls: \
             stricter by design",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: fill null strategy not yet supported",
            "tables of Polars at Execution: fill-null strategy",
            "tables of Polars at Execution: `mean` operation not supported",
            "rule struct-is-filled-forward-or-backward",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "step",
                [
                    "fill_null max",
                    "fill_null mean",
                    "fill_null min",
                    "fill_null one",
                    "fill_null zero",
                ],
            ),
            "Polars refuses a strategy that a dtype does not take, the smallest, the largest, the \
             mean, zero or one of a list, an array, a struct, strings, nulls or Booleans, only \
             where the column holds a null it computes the fill of, and resolves and executes the \
             same step on a table of no row, of no null in the column or of nulls alone, where a \
             mean has no value to take; the tables were measured on a column that holds nulls: \
             stricter by design",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: fill null strategy not yet supported",
            "tables of Polars at Execution: fill-null strategy",
            "tables of Polars at Execution: `mean` operation not supported",
            "rule struct-is-filled-forward-or-backward",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("table", ["no rows", "every column all null"]),
            "Polars casts the value a column is filled with to the dtype of the column only where \
             a row holds a null to fill, and runs the same step on a table of no row or of nulls \
             alone without casting any; the tables were measured on a column that holds nulls: \
             stricter by design",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: must specify one field in the struct",
            "tables of Polars at Execution: conversion from `struct",
            "tables of Polars at Execution: cannot cast ",
            "tables of Polars at Execution: casting from ",
        ]),
    ];
    let temporal = "Polars' streaming engine, which is the one it picks, panics where a shift keeps \
         some of the rows of a date, a datetime, a duration or a time and fills the others with a \
         numeric literal without an explicit dtype, and gives a column where it keeps no row or \
         fills all, which the count and the rows decide and the walk does not read: it refuses \
         every such shift, stricter by design where the count keeps no row, or all of them";
    let temporals = Pattern::new().contains_one_of("column", ["Date", "Duration(", "Time"]);
    known.push(streaming_line(
        &temporals,
        temporal,
        "moment-is-not-shifted-in-an-open-number",
    ));
    // The step stands for every column of the world at once, in the grid of the whole table.
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("step", "shift filled"),
            temporal,
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
    );
    let by_shifted_dtype = Pattern::new().contains_one_of("column", JUDGED_BY_THE_SHIFTED_DTYPE);
    known.push(streaming_line(
        &by_shifted_dtype,
        NO_SUPERTYPE,
        "rule shift-fill-meets-the-shifted-dtype",
    ));
    known.push(dtypes_line(
        &by_shifted_dtype,
        NO_SUPERTYPE,
        "rule shift-fill-meets-the-shifted-dtype",
    ));
    known.push(streaming_line(
        &Pattern::new().contains_one_of("value", OWN_DTYPE_FILLS),
        NO_SUPERTYPE,
        "rule shift-fill-meets-the-shifted-dtype",
    ));
    known.push(streaming_line(
        &Pattern::new()
            .contains_one_of("column", ["Struct("])
            .contains_one_of("value", [WITHOUT_DTYPE])
            .is("table", "three rows, a null among them"),
        STRUCT_SHIFT_FILLED_WITHOUT_DTYPE_ON_ROWS,
        "rule shift-fill-meets-the-shifted-dtype",
    ));
    known
}

/// What the walk refuses and Polars allows where the table has no row, or holds nulls alone, in
/// every engine or in memory. One case is a shift whose fill is built from the rows it reads, where
/// no row holds a value to build it from. Another is the in-memory engine, which gives the column
/// of a datetime filled with a numeric literal.
fn known_in_memory() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["Date", "Duration(", "Time"])
                .is("engine", "in memory"),
            "the in-memory engine casts a numeric literal without an explicit dtype to the date, \
             the datetime, the duration or the time it fills a shift with. It gives the column \
             whatever the count and the rows. The streaming engine panics where the shift keeps \
             some of the rows and fills the others, and gives the dtype of the literal where it \
             fills all of them. The release that follows Polars 2.2.0 refuses the shift in every \
             engine at schema resolution: the walk refuses every such shift, stricter by design",
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("engine", "in memory")
                .one_of("table", ["no rows", "every column all null"])
                .contains_one_of("value", ["Categorical", "Enum"]),
            "a column shifted with the first value of a column of Categorical or Enum as its \
             fill, where the table has no row or holds nulls alone. The fill is a null of that \
             dtype, \
             which the in-memory engine casts to the dtype of the column and so gives it, and \
             gives a column of the dtype Null the dtype of the fill. Where a row holds a value, it \
             casts the value to the physical code of its category in a column of integers, \
             silently (a column of Int64 shifted by one with the first value of a categorical \
             gives [0, 1, None], a Polars bug candidate, #292), and refuses it in a column of \
             Booleans with an error of its own, which the rows decide and the walk does not read: \
             it refuses every such shift by the rule, as the development branch does at schema \
             resolution, stricter by design where the table has no row or holds nulls alone",
        )
        .saying("rule shift-fill-meets-the-shifted-dtype"),
    ];
    known.extend(without_dtype_lines(
        &Pattern::new()
            .contains_one_of("column", ["Struct("])
            .one_of("table", ["no rows", "every column all null"]),
        STRUCT_SHIFT_FILLED_WITHOUT_DTYPE_WHERE_NO_ROW_HOLDS_ONE,
        "rule shift-fill-meets-the-shifted-dtype",
    ));
    known
}

/// Where the in-memory engine parts from the others on a shift, in a way no rule of the walk reads.
fn known_in_memory_methods() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Binary")
                .is("engine", "in memory"),
            "the in-memory engine has no method of `shift_and_fill` for a binary, which the \
             streaming engine has. So the in-memory engine refuses every fill of a binary, a \
             string, a null of the dtype Null and the first value of a binary column among them, \
             which the walk allows. The development branch of Polars refuses it in memory too (a \
             Polars bug candidate, #292)",
        )
        .saying("`shift_and_fill` operation not supported for dtype `binary`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .contains_one_of("value", OWN_DTYPE_FILLS)
                .is("engine", "in memory"),
            "the in-memory engine casts the count of a shift to an integer before it reads it and \
             refuses a categorical, an enum or a binary in the cast, where the streaming engine \
             refuses one as a count that is no integer; the walk reads no value of a count \
             (#229)",
        )
        .saying_one_of(&[
            "cannot cast categorical types to",
            "casting from BinaryView to",
        ]),
    ];
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .contains_one_of("value", ["-9223372036854775808"])
                    .is("engine", "in memory"),
                "the in-memory engine negates the count of a shift where it is negative, and the \
                 lowest integer of 64 bits has no negation: a check that only a debug build makes, \
                 which a release build does not, and the release wheel gives a column of nulls",
            )
            .saying("attempt to negate with overflow"),
        );
    }
    known
}

/// The values a catalogue refuses to build a step with, where the walk reads no value of a literal.
fn known_ranges() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().is("count", "-1"),
            "the catalogue holds an integer literal to the range the parameter of Python's binding \
             takes, a negative count or limit, or one past an index of 32 bits, and refuses one \
             outside it when it builds the step, as Python does; the walk reads no value of a \
             literal (#259)",
        )
        .saying("takes an integer `"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().one_of("limit", limits_out_of_range()),
            "the catalogue holds an integer literal to the range the parameter of Python's binding \
             takes, a negative count or limit, or one past an index of 32 bits, and refuses one \
             outside it when it builds the step, as Python does; the walk reads no value of a \
             literal (#259)",
        )
        .saying("takes an integer `"),
    ]
    .into_iter()
    .chain(where_a_literal_does_not_cast(
        Kind::BuildRefusesOnly,
        "the value does not cast to the dtype it is given: an integer out of its range, a \
             float that overflows it or a numeric literal given the dtype Null. The engine refuses \
             the step when it builds the literal, as Python's lit does, and the walk allows it, though \
             it could foretell it by casting the value as the catalogue does (#225)",
        &["conversion from `", "casting from ", "cannot cast "],
    ))
    .collect::<Vec<_>>()
}

/// The values a step is filled with, in each form an expression takes.
fn known_values() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("value", SCALAR_FORMS),
            "a literal is a scalar, which Polars casts to the dtype it fills or broadcasts as it \
             does not a column, and the tables measure the argument as a column of its dtype. A \
             string, a Boolean, a duration, a list, an array or a struct filled into another dtype \
             is refused by the tables, at execution or at schema resolution, where Polars casts \
             the scalar (#258)",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: Polars panicked: should not fail: SchemaMismatch",
            "tables of Polars at Execution: cannot cast ",
            "tables of Polars at Execution: casting from ",
            "tables of Polars at SchemaResolution: casting from ",
            "tables of Polars at Execution: conversion from `struct",
            "tables of Polars at Execution: must specify one field in the struct",
            "tables of Polars at SchemaResolution: must specify one field in the struct",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of(
                "value",
                ["a null with an explicit dtype", "null as ", "Null "],
            ),
            "Polars gives a null with an explicit dtype the dtype of what it fills or is filled by \
             without casting any value, where the tables measure the unsupported cast of the \
             non-null values of the dtype (#228)",
        )
        .saying_one_of(&[
            "casting from ",
            "conversion from ",
            "must specify one field in the struct",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("value", ["a null with an explicit dtype", "null as "]),
            "Polars refuses a null given a dtype beside a column of another dtype, where it finds \
             no supertype of the two or cannot cast a list or an array to it, as it does for a \
             value of the dtype, which a null is not: the tables measure the dtype beside the \
             dtype as a value (#228)",
        )
        .saying_one_of(&[
            "failed to determine supertype of",
            "cannot cast ",
            "casting from ",
            "conversion from `struct",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("column", NO_CLASS),
            "the tables have no class for Categorical or Enum, so the walk cannot tell \
             what a call gives of one beside another expression or whether it takes it, and does \
             not offer it (#237)",
        )
        .saying_one_of(&[
            "failed to determine supertype of",
            "fill-null strategy Zero not supported for datatype",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("value", NO_CLASS),
            "the tables have no class for Categorical or Enum, so the walk cannot tell \
             what a call gives of one beside another expression or whether it takes it, and does \
             not offer it (#237)",
        )
        .saying_one_of(&[
            "failed to determine supertype of",
            "must be a scalar value in `shift_and_fill`",
            "must be a scalar value in `shift`",
        ]),
    ]
}

/// The count of a shift, which Polars reads at execution.
fn known_counts() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(
                "value",
                [
                    " as Float",
                    "as String",
                    "string literal",
                    "null as",
                    " a null with an explicit dtype",
                    " a scalar",
                ],
            ),
            "Polars reads the count of shift as an integer that fits an index and is no null, at \
         execution. It refuses a float, a string, a null or an integer that does not fit; the walk \
         reads no value of a count (#229)",
        )
        .saying_one_of(&["invalid value of 'n' in shift", "must not be null"]),
    ]
}

/// The strategies Polars does not take of a dtype whose tables hold no class.
fn known_strategies() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().contains_one_of("column", NO_CLASS),
            "the tables have no class for Categorical or Enum, so the walk cannot tell what a \
         call gives of one or whether it takes it, and does not offer it (#237)",
        )
        .saying("is not known"),
    ]
}
