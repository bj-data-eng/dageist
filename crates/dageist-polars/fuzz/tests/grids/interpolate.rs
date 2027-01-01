//! The grids of this file hold to Polars `Expr.interpolate` and the step `LazyFrame.interpolate`.
//! They check that the walk and Polars both allow or both refuse the step of each cell, that the
//! walk gives the dtype of a call of `Expr.interpolate` as Polars does, with its unit, its zone,
//! its width and its precision, and that the rows Polars gives are of the dtypes its schema says.
//!
//! Python builds `interpolate` as the native method with `method`, and `LazyFrame.interpolate` as
//! the linear method over every column, beside a column that keeps the height of a table of no
//! columns. Polars refuses nothing at schema resolution. What it does at execution the dtype, the
//! rows and the engine decide, such as a panic where it reads the values of a linear
//! `interpolate` of a `Boolean` as the `Float64` of its schema, which the walk leaves to it.
//!
//! What the grids cross:
//!
//! - a column of every class and dtype of the world, with `method` not set, `linear` and `nearest`,
//!   alone and over a window, in a `select` and the aggregates of a group by, on tables of no row,
//!   one value, three rows with a null among them, no null, a null first and last, and all null, in
//!   each engine of Polars;
//! - a column of a few classes, with each method, in every context, on tables of no row, a null
//!   among values, no null and all null, in each engine;
//! - arrays of lists, arrays and structs, of which the tables have a class for the last alone, with
//!   each method, in a `select`, on tables of no row, a null among values and no null;
//! - calls after `interpolate`, which read the dtype it gives, in a `select`;
//! - the step `LazyFrame.interpolate` over a column of every class and dtype of the world, and of
//!   each of those arrays, beside a column of integers, on the tables of the first grid, in each
//!   engine, and over a table of no column.
//!
//! What the axes leave out, and why, each on its axis: the pivot's aggregate, whose root is
//! `element()`, and a join's right key.

use dageist_catalog::allowed::Context;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes::engines;
use dageist_polars_fuzz::contexts::{at_with, contexts};
use dageist_polars_fuzz::doc::{self, call, column_then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{self, Column, World};
use polars::prelude::{DataFrame, Engine, IdxCa, IdxSize, IntoLazy, NamedFrom, PlSmallStr, Series};
use serde_json::{Value, json};

use super::single_value::UNFOLLOWED_PARTS;

const INTERPOLATE: &str = "Expr.interpolate";

/// Every refusal of the walk and of Polars answers, each cell runs its rows, the class the walk
/// gives is held to Polars', and a step that the walk cannot tell is counted apart.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|_| true)
}

/// The other table of a join: the columns of `table` under the names a join's right key reads.
fn other_of(table: &DataFrame) -> DataFrame {
    let mut other = table.clone();
    let names: Vec<PlSmallStr> = table
        .get_column_names()
        .iter()
        .map(|name| format!("r{name}").into())
        .collect();
    other.set_column_names(&names).expect("names that differ");
    other
}

/// The words of where the rows Polars gives of the step of `case` on `engine` are of other dtypes
/// than its schema says, or `None` where they are the same or Polars gives no rows.
fn rows_of_another_dtype(case: &Case, engine: Engine) -> Option<String> {
    let step = &case.document.steps()[0];
    let tables = |name: &str| (name == "other").then(|| other_of(&case.working).lazy());
    let connected = Connected::tables(&tables);
    panics::watch(|| {
        let planned = ask::schema_of(step, 0, &case.working, connected)?.ok()?;
        let rows = ask::collect_on(engine, step, 0, &case.working, connected, 100).ok()?;
        let given = rows.schema();
        planned
            .iter_values()
            .zip(given.iter_values())
            .any(|(planned, given)| planned != given)
            .then(|| {
                let dtypes = |schema: &polars::prelude::Schema| {
                    schema
                        .iter_values()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                format!(
                    "Polars plans {} and gives rows of {}",
                    dtypes(&planned),
                    dtypes(given)
                )
            })
    })
    .ok()
    .flatten()
}

/// The outcome of the case `built` builds on `engine` as `question` answers it, with the full
/// dtype of its last call held to Polars', and the dtypes of the rows held to those of the schema.
fn judged_case(
    question: Question,
    built: impl Fn() -> Result<Case, String>,
    engine: Engine,
) -> Judged<Outcome> {
    let judged = question.on(engine).judge(built());
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    let Ok(case) = built() else { return judged };
    let words = exact_end_dtype_difference(&case).or_else(|| rows_of_another_dtype(&case, engine));
    match words {
        Some(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes"),
        None => judged,
    }
}

/// The outcome of the step that holds `expression` at `context` on `table`.
fn judged(
    context: Context,
    expression: Value,
    table: &DataFrame,
    engine: Engine,
) -> Judged<Outcome> {
    judged_case(
        question(),
        || at_with(context, expression.clone(), table.clone(), other_of(table)),
        engine,
    )
}

/// The rows of a table: which of the three rows of the world's columns it holds, a value, a null
/// and a value.
#[derive(Debug, Clone, Copy)]
struct Rows(&'static [IdxSize]);

const NO_ROWS: (&str, Rows) = ("no rows", Rows(&[]));
const ONE_VALUE: (&str, Rows) = ("one value", Rows(&[0]));
const NULL_AMONG: (&str, Rows) = ("a null among values", Rows(&[0, 1, 2]));
const NO_NULL: (&str, Rows) = ("no null", Rows(&[0, 0, 2]));
const NULLS_AT_THE_ENDS: (&str, Rows) = ("a null first and last", Rows(&[1, 0, 1]));
const ALL_NULL: (&str, Rows) = ("all null", Rows(&[1, 1, 1]));

fn every_rows() -> Choices<Rows> {
    Choices::of(
        "rows",
        [
            NO_ROWS,
            ONE_VALUE,
            NULL_AMONG,
            NO_NULL,
            NULLS_AT_THE_ENDS,
            ALL_NULL,
        ],
    )
}

fn taken(table: &DataFrame, rows: Rows) -> DataFrame {
    table
        .take(&IdxCa::new("rows".into(), rows.0))
        .expect("rows of the table")
}

/// `method` of a call, not set or a word.
fn methods() -> Choices<Option<&'static str>> {
    Choices::of(
        "method",
        [
            ("not set", None),
            ("linear", Some("linear")),
            ("nearest", Some("nearest")),
        ],
    )
}

fn interpolate(method: Option<&str>) -> Value {
    let arguments = match method {
        None => json!({}),
        Some(word) => json!({ "method": doc::choice(word) }),
    };
    call(INTERPOLATE, arguments)
}

/// The column `column` interpolated by `method`, and then the calls `after`.
fn expression(column: &Column, method: Option<&str>, after: Vec<Value>) -> Value {
    let mut calls = vec![interpolate(method)];
    calls.extend(after);
    column_then(&column.name, calls)
}

#[derive(Default, Clone)]
struct OfInterpolate {
    receiver: Option<Column>,
    method: Option<Option<&'static str>>,
    rows: Option<Rows>,
    after: Option<After>,
    context: Option<Context>,
    engine: Option<Engine>,
}

impl OfInterpolate {
    fn column(&self) -> &Column {
        self.receiver.as_ref().expect("a receiver")
    }

    fn method(&self) -> Option<&'static str> {
        self.method.expect("a method")
    }

    fn table(&self) -> DataFrame {
        taken(
            &World::get().of(&[&self.column().label]),
            self.rows.expect("rows"),
        )
    }
}

/// What follows `interpolate`.
#[derive(Debug, Clone, Copy)]
enum After {
    Nothing,
    Over,
    Sum,
    Max,
    IsNull,
    CastString,
    AddN,
}

impl After {
    fn calls(self) -> Vec<Value> {
        match self {
            Self::Nothing => Vec::new(),
            Self::Over => vec![call(
                "Expr.over",
                json!({ "partition_by": doc::many(vec![doc::column("k")]) }),
            )],
            Self::Sum => vec![call("Expr.sum", json!({}))],
            Self::Max => vec![call("Expr.max", json!({}))],
            Self::IsNull => vec![call("Expr.is_null", json!({}))],
            Self::CastString => vec![call("Expr.cast", json!({ "dtype": doc::dtype("String") }))],
            Self::AddN => vec![call("Expr.add", json!({ "other": doc::column("n") }))],
        }
    }
}

fn receiver_verdicts() -> Verdicts<Outcome> {
    Grid::<OfInterpolate>::new("interpolate-receivers")
        .axis(World::get().columns("receiver"), |point, column| {
            point.receiver = Some(column.clone())
        })
        .axis(methods(), |point, method| point.method = Some(*method))
        .axis(every_rows(), |point, rows| point.rows = Some(*rows))
        .axis(
            Choices::of(
                "after",
                [("alone", After::Nothing), ("over k", After::Over)],
            ),
            |point, after| point.after = Some(*after),
        )
        .axis(
            contexts("context").keep_unless(|label, _| {
                (!matches!(label, "select" | "aggregate")).then(|| {
                    "the grid of the methods in every context crosses every context".to_owned()
                })
            }),
            |point, context| point.context = Some(*context),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged(
                point.context.expect("a context"),
                expression(
                    point.column(),
                    point.method(),
                    point.after.expect("what follows").calls(),
                ),
                &point.table(),
                point.engine.expect("an engine"),
            )
        })
}

/// The classes the grid of the contexts crosses: integers, floats and `Boolean`, a string, temporal
/// values, the dtypes `interpolate` leaves as they are, and arrays.
const IN_CONTEXTS: [&str; 12] = [
    "Int64",
    "Float32",
    "Boolean",
    "String",
    "Date",
    "Datetime(us)",
    "Decimal(10, 2)",
    "Null",
    "Struct(x: Int64, y: String)",
    "List(Int64)",
    "Array(Int64, 2)",
    "Array(Date, 2)",
];

fn context_verdicts() -> Verdicts<Outcome> {
    Grid::<OfInterpolate>::new("interpolate-in-contexts")
        .axis(
            World::get().columns("receiver").keep_unless(|label, _| {
                (!IN_CONTEXTS.contains(&label)).then(|| {
                    "the grid of the receivers crosses every dtype; a context takes the call by \
                     the dtype it gives, of which these hold each kind that `interpolate` treats \
                     alike"
                        .to_owned()
                })
            }),
            |point, column| point.receiver = Some(column.clone()),
        )
        .axis(methods(), |point, method| point.method = Some(*method))
        .axis(
            Choices::of("rows", [NO_ROWS, NULL_AMONG, NO_NULL, ALL_NULL]),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged(
                point.context.expect("a context"),
                expression(point.column(), point.method(), Vec::new()),
                &point.table(),
                point.engine.expect("an engine"),
            )
        })
}

fn after_verdicts() -> Verdicts<Outcome> {
    Grid::<OfInterpolate>::new("interpolate-then-a-call")
        .axis(
            World::get().columns("receiver").keep_unless(|label, _| {
                (!matches!(
                    label,
                    "Int64" | "Float32" | "Boolean" | "Date" | "Array(Date, 2)"
                ))
                .then(|| {
                    "a call after `interpolate` reads the dtype it gives, which these hold in \
                         each way it gives one"
                        .to_owned()
                })
            }),
            |point, column| point.receiver = Some(column.clone()),
        )
        .axis(methods(), |point, method| point.method = Some(*method))
        .axis(
            Choices::of(
                "after",
                [
                    ("sum", After::Sum),
                    ("max", After::Max),
                    ("is_null", After::IsNull),
                    ("cast to String", After::CastString),
                    ("add n", After::AddN),
                ],
            ),
            |point, after| point.after = Some(*after),
        )
        .axis(every_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged(
                Context::from_name("select").expect("a context"),
                expression(
                    point.column(),
                    point.method(),
                    point.after.expect("what follows").calls(),
                ),
                &point.table(),
                point.engine.expect("an engine"),
            )
        })
}

/// The table of the column of nested values `values` beside a column of integers.
fn nested_table(values: &Series) -> DataFrame {
    DataFrame::new(
        3,
        vec![
            values.clone().into(),
            Series::new("n".into(), [1_i64, 2, 3]).into(),
        ],
    )
    .expect("two columns of three rows")
}

/// The arrays of a list, an array or a struct, of which the tables have a class for the arrays of
/// structs alone.
fn nested_columns() -> Choices<Series> {
    let mut axis = Choices::new("receiver");
    for (label, values) in world::arrays_of_nested_values() {
        axis = axis.with(label, values);
    }
    axis
}

#[derive(Default, Clone)]
struct OfNested {
    values: Option<Series>,
    method: Option<Option<&'static str>>,
    rows: Option<Rows>,
    engine: Option<Engine>,
}

fn nested_verdicts() -> Verdicts<Outcome> {
    Grid::<OfNested>::new("interpolate-of-nested-values")
        .axis(nested_columns(), |point, values| {
            point.values = Some(values.clone());
        })
        .axis(methods(), |point, method| point.method = Some(*method))
        .axis(
            Choices::of("rows", [NO_ROWS, NULL_AMONG, NO_NULL]),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let values = point.values.as_ref().expect("values");
            let expression = column_then(
                values.name(),
                vec![interpolate(point.method.expect("a method"))],
            );
            let table = taken(&nested_table(values), point.rows.expect("rows"));
            // The walk has no class of these arrays. A cell that it cannot tell is taken as
            // allowed, so that a panic of Polars there is a cell of its own.
            judged_case(
                Question::any_refusal().at(Depth::Execution).with_dtypes(),
                || {
                    at_with(
                        Context::from_name("select").expect("a context"),
                        expression.clone(),
                        table.clone(),
                        other_of(&table),
                    )
                },
                point.engine.expect("an engine"),
            )
        })
}

/// The columns of the table a frame step runs on.
#[derive(Debug, Clone)]
enum Columns {
    One(Column),
    Nested(Series),
    None,
}

#[derive(Default, Clone)]
struct OfFrame {
    columns: Option<Columns>,
    rows: Option<Rows>,
    engine: Option<Engine>,
}

fn frame_columns() -> Choices<Columns> {
    let mut axis = Choices::new("columns");
    let world = World::get().columns("column");
    for (label, column) in world.iter() {
        axis = axis.with(label.to_owned(), Columns::One(column.clone()));
    }
    for (label, values) in world::arrays_of_nested_values() {
        axis = axis.with(label, Columns::Nested(values));
    }
    axis.with("no column", Columns::None)
}

fn frame_verdicts() -> Verdicts<Outcome> {
    Grid::<OfFrame>::new("frame-interpolate")
        .axis(frame_columns(), |point, columns| {
            point.columns = Some(columns.clone());
        })
        .axis(every_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let world = World::get();
            let table = match point.columns.as_ref().expect("columns") {
                Columns::One(column) => world
                    .of(&[&column.label])
                    .select([column.name.as_str(), "n"])
                    .expect("the column and one of integers"),
                Columns::Nested(values) => nested_table(values),
                Columns::None => world
                    .of(&[])
                    .select(Vec::<PlSmallStr>::new())
                    .expect("none"),
            };
            let table = taken(&table, point.rows.expect("rows"));
            judged_case(
                question(),
                || {
                    Case::of_step(
                        "LazyFrame.interpolate",
                        json!({}),
                        table.clone(),
                        Connections::new(),
                    )
                },
                point.engine.expect("an engine"),
            )
        })
}

/// The arrays of the world and of [`world::arrays_of_nested_values`] whose inner dtype Polars
/// stores as another dtype, which the walk refuses a linear `interpolate` of.
const ARRAYS_STORED_AS_ANOTHER_DTYPE: [&str; 23] = [
    "Array(Categorical, 2)",
    "Array(Date, 2)",
    "Array(Datetime(ms), 2)",
    "Array(Datetime(ms, UTC), 2)",
    "Array(Datetime(ns), 2)",
    "Array(Datetime(ns, UTC), 2)",
    "Array(Datetime(us), 2)",
    "Array(Datetime(us, UTC), 2)",
    "Array(Decimal(10, 2), 2)",
    "Array(Decimal(38, 10), 2)",
    "Array(Duration(ms), 2)",
    "Array(Duration(ns), 2)",
    "Array(Duration(us), 2)",
    "Array(Enum, 2)",
    "Array(Time, 2)",
    "Array(List(Date), 1)",
    "Array(List(Categorical), 1)",
    "Array(Array(Enum, 2), 1)",
    "Array(Array(Decimal(10, 2), 2), 1)",
    "Array(Struct(x: Time), 1)",
    "Array(Struct(x: Categorical), 1)",
    "Array(List(Struct(x: Duration(us))), 1)",
    "Array(Map(String, Int64), 1)",
];

/// The walk refuses a linear `interpolate` of an array of [`ARRAYS_STORED_AS_ANOTHER_DTYPE`] on the
/// axis `axis` of the columns, in the cells `pattern` narrows them to.
pub(super) fn known_of_a_refused_array(axis: &'static str, pattern: &Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern.clone().one_of(axis, ARRAYS_STORED_AS_ANOTHER_DTYPE),
        "the walk refuses a linear `interpolate` of an `Array` whose inner dtype Polars stores as \
         another dtype, wherever it stands. What Polars does the context, the engine and the rows \
         decide: it gives the stored values under the dtype of its schema, such as in a `select` \
         of its in-memory engine, or panics, and where it does neither, such as in its streaming \
         engine where the column holds no null, the rule is stricter (#846)",
    )
    .saying("rule array-interpolate-keeps-its-dtype")
}

/// The walk has no class of the nested values that Polars stores as they are, on the axis `axis`
/// of the columns, and cannot tell the step.
fn known_of_a_kept_array(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().one_of(axis, world::KEPT_NESTED_ARRAYS),
        "the walk has no measured class for an array of lists, arrays or structs, and no rule \
         refuses the `interpolate` of one whose inner dtype Polars stores as it is",
    )
}

/// What the linear method, which a call with no `method` and the step take, is given.
const LINEAR: [&str; 2] = ["not set", "linear"];

/// The words of a panic where Polars reads the rows of a call as the dtype of its schema.
const READ_AS_ANOTHER_DTYPE: [&str; 5] = [
    "SchemaMismatch",
    "Option::unwrap()",
    "df.columns().iter().zip(self.schema.iter_values())",
    "values.dtype() == &self.in_dtype",
    "dtypes don't match",
];

/// What the linear method does of a column of a `Boolean`, on the axis `axis` of the columns, in
/// the cells `pattern` narrows them to.
fn known_of_the_linear_method(axis: &'static str, pattern: &Pattern) -> Vec<Known<Kind>> {
    let booleans = pattern.clone().is(axis, "Boolean");
    vec![
        Known::new(
            Kind::DtypeDiffers,
            booleans.clone(),
            "the schema of Polars says `Float64` of a linear `interpolate` of a `Boolean`, and \
             its kernel gives the `Boolean` values as they are, so that the rows are of another \
             dtype than the schema, such as in a `select` of the in-memory engine; whether they \
             are depends on the context, the engine, the count of threads and the rows (Polars \
             bug, #292)",
        )
        .saying("gives rows of")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            booleans,
            "the kernel of a linear `interpolate` gives the `Boolean` values as they are, of \
             another dtype than the `Float64` of the schema of Polars, and Polars panics where it \
             reads them as `Float64`, such as in the aggregates and the `having` of a group by \
             and in a window of the in-memory engine; whether it does depends on the context, the \
             engine, the count of threads and the rows (Polars bug, #292)",
        )
        .saying_one_of(&READ_AS_ANOTHER_DTYPE)
        .shared(),
    ]
}

/// The columns of the world of which `nearest` has no implementation: a `Boolean`, a `String`, a
/// `Null` and each `Array`.
fn receivers_that_nearest_panics_on() -> Vec<String> {
    World::get()
        .columns("receiver")
        .labels()
        .filter(|label| {
            ["Boolean", "String", "Null"].contains(label) || label.starts_with("Array(")
        })
        .map(str::to_owned)
        .collect()
}

/// What a group reads of the linear method, in a grid of another file, in the cells `pattern`
/// names: Polars panics where it reads the values as the dtype of its schema.
pub(super) fn known_of_a_group(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        pattern.is("class", "Boolean"),
        "Polars panics where a group reads the values of a linear `interpolate` of a `Boolean` \
         as the dtype of its schema (Polars bug, #292)",
    )
    .saying_one_of(&READ_AS_ANOTHER_DTYPE)
}

/// What the grids of `interpolate` do not agree on, on the axis `receiver`.
fn known() -> Vec<Known<Kind>> {
    let mut known =
        known_of_the_linear_method("receiver", &Pattern::new().one_of("method", LINEAR));
    known.push(known_of_a_refused_array(
        "receiver",
        &Pattern::new().one_of("method", LINEAR),
    ));
    known.push(
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("method", "nearest")
                .one_of("receiver", receivers_that_nearest_panics_on()),
            "`nearest` has no implementation for a `Boolean`, a `String`, a `Null` or an `Array`, \
             and Polars panics where it calls the kernel on one, such as in the aggregates and \
             the `having` of a group by, in a window and in a `select` of the in-memory engine; \
             whether it does depends on the context, the engine, the count of threads and the \
             rows. The walk allows these cells, since it models what Polars is meant to accept \
             and the context lines are measured on an `Int64` receiver (Polars bug, #292)",
        )
        .saying("not implemented for")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().one_of("receiver", UNFOLLOWED_PARTS),
            "the walk gives the unit, the zone or the precision of the class that the tables \
             measured, not that of the value or the sub-lists that the call follows (#425)",
        )
        .saying("the walk gives")
        .shared(),
    );
    known
}

fn known_in_contexts() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("rows", "no rows")
            .contains_one_of("context", ["condition.predicate"]),
        "the walk refuses a predicate that is not `Boolean` whatever the rows, and Polars takes it \
         on a table of no rows",
    )
    .saying("rule condition-predicate-is-boolean"));
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("receiver", "Boolean")
                .one_of("method", LINEAR)
                .contains_one_of("context", ["condition.predicate"]),
            "the schema of Polars says `Float64` of a linear `interpolate` of a `Boolean`, which \
             the walk refuses as a predicate, and Polars reads the `Boolean` values that the \
             kernel gives (Polars bug, #292)",
        )
        .saying("rule condition-predicate-is-boolean"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "no rows")
                .starts("context", "having"),
            "the walk refuses a `having` predicate that is not one `Boolean` per group whatever \
             the rows; a table of no rows has no group, and Polars takes the predicate there",
        )
        .saying_one_of(&[
            "rule having-gives-one-value",
            "rule having-casts-to-boolean",
        ]),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             takes the condition as a `Boolean`, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean")
        .shared(),
    );
    known
}

/// What the walk refuses of a call after `interpolate` of an `Array` of dates.
fn known_after() -> Vec<Known<Kind>> {
    let array = Pattern::new().is("receiver", "Array(Date, 2)");
    let mut known = known();
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            array.clone().is("after", "add n"),
            "Polars adds a number to an `Array` of dates after `interpolate` where it reads the \
             physical integers that the call gives, such as in the in-memory engine and on a \
             table of no rows; whether it does depends on the engine, the count of threads and \
             the rows. It refuses the same sum without `interpolate`, and the walk refuses it of \
             the dtype of the schema (Polars bug, #292)",
        )
        .saying("cannot add non-numeric inner dtypes"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            array
                .is("after", "cast to String")
                .one_of("rows", ["no rows", "all null"]),
            "Polars casts an `Array` of dates to a `String` where it holds no value to write, \
             which the walk refuses of the dtype: what the data decide",
        )
        .saying("cannot cast Array type"),
    );
    known
}

/// What the grid of the arrays of nested values does not agree on.
fn known_of_nested_values() -> Vec<Known<Kind>> {
    vec![
        known_of_a_refused_array("receiver", &Pattern::new().one_of("method", LINEAR)),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().is("method", "nearest"),
            "`nearest` has no implementation for an `Array`, and Polars panics where it calls the \
             kernel on one; whether it does depends on the engine, the count of threads and the \
             rows. The walk cannot tell the dtype of these arrays (Polars bug, #292)",
        )
        .saying("not implemented for")
        .shared(),
    ]
}

fn known_of_the_step() -> Vec<Known<Kind>> {
    let mut known = known_of_the_linear_method("columns", &Pattern::new());
    known.push(known_of_a_refused_array("columns", &Pattern::new()));
    known.push(known_of_a_kept_array("columns"));
    known
}

#[test]
fn interpolate_takes_each_dtype_as_polars_does() {
    receiver_verdicts().assert_agree(&known(), 1_000);
}

#[test]
fn interpolate_stands_in_every_context_as_polars_does() {
    context_verdicts().assert_agree(&known_in_contexts(), 1_000);
}

#[test]
fn interpolate_takes_each_array_of_nested_values_as_polars_does() {
    nested_verdicts().assert_agree(&known_of_nested_values(), 100);
}

#[test]
fn a_call_after_interpolate_reads_the_dtype_polars_gives() {
    after_verdicts().assert_agree(&known_after(), 500);
}

#[test]
fn the_step_interpolate_gives_what_polars_gives() {
    frame_verdicts().assert_agree(&known_of_the_step(), 100);
}
