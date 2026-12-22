//! The grids of this file hold the ten frame aggregates to Polars. They check that the walk and
//! Polars both allow or both refuse the step of each cell.
//!
//! `LazyFrame.max`, `min`, `mean`, `median`, `sum`, `std`, `var`, `quantile`, `null_count` and
//! `count` each reduce every column of a table to one row. Python builds each from the native
//! frame method, with a height column beside, and not from `pl.all().<method>()`: in its query
//! plan, Polars makes a column of a dtype the method does not compute a null of that dtype, and the
//! rest the method of an expression of that name, so what a column gives is what the plan of the
//! native method gives.
//!
//! What the grids cross:
//!
//! - every step, with every `ddof` the grids of the integers meet for `std` and `var`, and the
//!   shares and interpolations of `quantile` at their edges, over a column of every class and dtype
//!   of the world, lists and arrays of every inner dtype, time unit, time zone and precision
//!   included;
//! - the table each runs on: three rows with a null, no rows, and every column all null;
//! - the table each runs after: the frame steps that come before it, `drop_nulls` and `head`, and
//!   each of the ten, which gives the one row of another dtype that the step then reduces;
//! - `ddof` at every edge of the integers, `quantile`'s share at every edge of the integers and
//!   floats and in every form an expression takes (a column, a scalar, the first row, a literal, a
//!   null with an explicit dtype and a numeric literal without an explicit dtype), crossed with
//!   each of the six interpolations and every class of column;
//! - the table of the column alone, with the shares that are literals: Polars reads a share once
//!   for each column it computes a quantile of (the numeric and temporal dtypes), and for no column
//!   where every column is a Boolean, a string, a null or nested, so the helper columns of the
//!   world, two of which are integer columns, are in the other grids and absent from this one;
//! - the whole table of the world at once, as a document gives it;
//! - the dtype each column is given, in three grids: the schema the step resolves and the result of
//!   its execution are held to what Polars' own aggregate of the table gives, for every column of
//!   the world, each of the three tables and each step with every `ddof`, share and interpolation
//!   of the first grid, none of which changes a dtype; a select of a column, and of the column with
//!   a call, is judged on the table each aggregate gives, with the class the walk gives in every
//!   context held to the dtype Polars gives there; and a table of no column, whose rows each
//!   aggregate keeps as one, as Python does, in each of Polars' engines.
//!
//! Polars is asked as a step, in the rows of the table, and a cell is agreed on where the walk and
//! Polars both allow the step, or both refuse it. A step with no expression gives the walk no
//! expression to give a class of, and the walk keeps no schema of the table a step gives: the
//! schema a step after it is judged on is the one Polars resolves for the step, which the engine
//! reports to the walk. So the grids of the dtypes hold that schema to Polars' own aggregate, and
//! the walk's class in each expression of a step after it to Polars' dtype; the value tests of the
//! builders hold what each step gives to what Python Polars 2.2.0 gives.
//!
//! What the axes leave out, and why:
//!
//! - `fill_null`, `shift`, `cast`, `top_k`, `bottom_k` and `unique`, which the issue leaves for
//!   their own batches;
//! - `LazyFrame.describe`, which is never offered, as it runs the query and hands Python a table of
//!   statistics of its rows;
//! - a table of no column, from the grids of the columns, which have none to cross: its own grid
//!   holds that each aggregate gives one row of no column, and the other grids hold every dtype;
//! - Python's `ddof` outside a byte, which Python refuses as it turns the integer into one: the
//!   catalogue refuses it when it builds the step, a `Known` line of the `ddof` grid;
//! - a share that is a column, which the table of the column alone does not hold, so the shares
//!   that are columns are crossed with the helper columns of the world only.

use dageist_catalog::choices::QUANTILE_METHOD;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{call, column, column_then, integer, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, Engine, IntoLazy, QuantileMethod, Series, lit};
use serde_json::{Value, json};

/// The ten steps, by the entry the catalogue holds each as.
const STEPS: [&str; 10] = [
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
];

/// A step as a cell calls it: the entry, and what it is given.
#[derive(Clone)]
struct Called {
    entry: &'static str,
    arguments: Value,
}

/// The steps with the arguments of their default forms, as Python calls them without any.
fn plain() -> Choices<Called> {
    let mut axis = Choices::new("step");
    for entry in STEPS {
        let arguments = match entry {
            "LazyFrame.quantile" => json!({ "quantile": share(&Written::Float(0.5)) }),
            _ => json!({}),
        };
        axis = axis.with(entry, Called { entry, arguments });
    }
    axis
}

/// The expression a share is given as: a numeric literal without an explicit dtype.
fn share(number: &Written) -> Value {
    number.expression(None)
}

/// A step with its options at their edges: `ddof` at the bounds of a byte and beside, and
/// `quantile` at each share Python's check reads, with each interpolation.
fn settings() -> Choices<Called> {
    let mut axis = Choices::new("step");
    for entry in ["LazyFrame.std", "LazyFrame.var"] {
        for ddof in [0, 1, 2, 255] {
            axis = axis.with(
                format!("{entry} ddof {ddof}"),
                Called {
                    entry: if entry == "LazyFrame.std" {
                        "LazyFrame.std"
                    } else {
                        "LazyFrame.var"
                    },
                    arguments: json!({ "ddof": integer(ddof) }),
                },
            );
        }
    }
    for method in QUANTILE_METHOD {
        for number in [0.0, 0.25, 0.5, 1.0] {
            let written = Written::Float(number);
            axis = axis.with(
                format!("LazyFrame.quantile {} {method}", written.label()),
                Called {
                    entry: "LazyFrame.quantile",
                    arguments: json!({
                        "quantile": share(&written),
                        "interpolation": { "choice": method },
                    }),
                },
            );
        }
    }
    axis
}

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

/// The frame step that comes before the one a cell asks about, which gives the table it runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    DropNulls,
    HeadNone,
    HeadOne,
    Aggregate(&'static str),
}

fn befores() -> Choices<Before> {
    let mut axis = Choices::new("before").with("drop_nulls", Before::DropNulls);
    axis = axis.with("head of none", Before::HeadNone);
    axis = axis.with("head of one", Before::HeadOne);
    for step in STEPS {
        axis = axis.with(step, Before::Aggregate(step));
    }
    axis
}

/// The table after a step, made by Polars as the step does.
fn after(frame: &DataFrame, before: Before) -> Result<DataFrame, String> {
    let made = panics::watch(|| match before {
        Before::DropNulls => frame.drop_nulls::<String>(None).map_err(|e| e.to_string()),
        Before::HeadNone => Ok(frame.head(Some(0))),
        Before::HeadOne => Ok(frame.head(Some(1))),
        Before::Aggregate(step) => {
            let lazy = frame.clone().lazy();
            let lazy = match step {
                "LazyFrame.max" => lazy.max(),
                "LazyFrame.min" => lazy.min(),
                "LazyFrame.mean" => lazy.mean(),
                "LazyFrame.median" => lazy.median(),
                "LazyFrame.sum" => lazy.sum(),
                "LazyFrame.std" => lazy.std(1),
                "LazyFrame.var" => lazy.var(1),
                "LazyFrame.quantile" => lazy.quantile(lit(0.5), QuantileMethod::Nearest),
                "LazyFrame.null_count" => lazy.null_count(),
                _ => lazy.count(),
            };
            lazy.collect().map_err(|e| e.to_string())
        }
    });
    match made {
        Ok(Ok(table)) => Ok(table),
        Ok(Err(refused)) => Err(format!("Polars cannot make the table before: {refused}")),
        Err(panic) => Err(format!("Polars panicked making the table before: {panic}")),
    }
}

/// Every column of the world.
fn columns() -> Choices<Column> {
    World::get().columns("column")
}

/// What a quick run keeps of the columns: one of each dtype group (`Column::dtype_group`), where a
/// step reads no dtype and the dtype is Polars' own; the grids that cross a setting of a step with
/// a column.
fn columns_of_run() -> Choices<Column> {
    World::get().columns_of_run("column")
}

/// Whether the table holds the helper columns of the world beside the column a cell asks about.
/// Polars reads a quantile's share once for each column it computes a quantile of, and two of the
/// helpers are integer columns, which it does, so a table that holds them reads the share whatever
/// the column is; the column alone is the table where it does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    Helpers,
    Alone,
}

fn besides() -> Choices<Beside> {
    Choices::of(
        "beside",
        [
            ("with the helper columns", Beside::Helpers),
            ("the column alone", Beside::Alone),
        ],
    )
}

#[derive(Default)]
struct Point {
    step: Option<Called>,
    column: Option<Column>,
    beside: Option<Beside>,
    table: Option<Table>,
    before: Option<Before>,
    share: Option<Value>,
    interpolation: Option<&'static str>,
    ddof: Option<Written>,
    whole: bool,
    /// The select that follows the step, which a cell asks of instead of the step itself: the call
    /// it makes of the column, or `None` for the column alone.
    then: Option<Option<&'static str>>,
}

fn question() -> Question {
    Question::any_refusal().at(Depth::Execution)
}

/// The entry the cell asks about, if the catalogue holds it.
fn held(entry: &str) -> Result<(), String> {
    dageist_catalog::entry(entry)
        .map(|_| ())
        .ok_or_else(|| format!("the catalogue holds no entry {entry}"))
}

fn working(point: &Point) -> Result<DataFrame, String> {
    let table = point.table.ok_or("no table")?;
    let frame = if point.whole {
        World::get().frame().clone()
    } else {
        let column = point.column.as_ref().ok_or("no column")?;
        match point.beside.unwrap_or(Beside::Helpers) {
            Beside::Helpers => World::get().of(&[&column.label]),
            Beside::Alone => World::get()
                .frame()
                .select([column.name.as_str()])
                .map_err(|error| format!("the world has no column {}: {error}", column.name))?,
        }
    };
    let frame = shaped(&frame, table);
    match point.before {
        Some(before) => after(&frame, before),
        None => Ok(frame),
    }
}

/// What the cell gives the step: the arguments its step carries, with `ddof`, or the share and the
/// interpolation, where the cell varies them.
fn arguments(point: &Point, step: &Called) -> Value {
    if let Some(ddof) = &point.ddof {
        return json!({ "ddof": ddof.json() });
    }
    if let Some(share) = &point.share {
        return json!({
            "quantile": share,
            "interpolation": { "choice": point.interpolation.unwrap_or("nearest") },
        });
    }
    step.arguments.clone()
}

fn case(point: &Point) -> Result<Case, String> {
    if let Some(then) = point.then {
        return select_after(point, then);
    }
    let step = point.step.as_ref().ok_or("no step")?;
    held(step.entry)?;
    Case::of_step(
        step.entry,
        arguments(point, step),
        working(point)?,
        Connections::new(),
    )
}

// ---------------------------------------------------------------------------
// Every step over every column and table

fn steps_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-aggregates")
        .axis(plain().and(settings()), |point, step| {
            point.step = Some(step.clone());
        })
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(besides(), |point, beside| point.beside = Some(*beside))
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| question.judge(case(point)))
}

fn known() -> Vec<Known<Kind>> {
    Vec::new()
}

/// The `ddof` the catalogue refuses to build a step with.
fn known_ddof() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().one_of("step", ["LazyFrame.std", "LazyFrame.var"]),
            "the catalogue holds a `ddof` literal to the range Python's binding takes, the \
             unsigned integer of 8 bits, and refuses one outside it when it builds the step, as \
             Python does; the walk reads no value of a literal (#259)",
        )
        .saying("takes an integer `"),
    ]
}

/// The shares outside 0 to 1, as the unthinned axis of the shares holds them: each integer or float
/// at an edge that is below 0 or above 1, and the largest of the column of integers.
fn shares_outside_0_to_1() -> Vec<String> {
    literals::every_value()
        .iter()
        .filter(|(_, written)| {
            let kind = kind_of_share(written);
            matches!(written, Written::Integer(_) | Written::Float(_))
                && (kind.ends_with("below 0") || kind.ends_with("above 1"))
        })
        .map(|(label, _)| format!("the literal {label}"))
        .chain(["the largest of the column of integers".to_owned()])
        .collect()
}

/// A share that Polars refuses and the walk does not read, and a null that it folds.
fn known_shares() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("share", shares_outside_0_to_1()),
            "a share outside 0 to 1 is refused by Polars for each column it computes a quantile of, \
             and the walk does not read the value of a share (#224)",
        )
        .saying("`quantile` should be between"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("share", "the literal null"),
            "the table of the schema refuses a cast of an integer to the dtype Null, which the \
             null given as the share is, where Polars folds it (#228)",
        )
        .saying("to `null` failed"),
    ]
}

#[test]
fn every_step_over_every_column_and_table_is_what_polars_says() {
    steps_verdicts().assert_agree(&known(), 20_000);
}

// ---------------------------------------------------------------------------
// Each step after the frame steps that come before it

fn after_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-aggregates-after")
        .axis(befores(), |point, before| point.before = Some(*before))
        .axis(plain(), |point, step| point.step = Some(step.clone()))
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(
            Choices::of(
                "table",
                [
                    ("three rows, a null among them", Table::Rows),
                    ("every column all null", Table::AllNull),
                ],
            ),
            |point, table| point.table = Some(*table),
        )
        .judge(|point| question.judge(case(point)))
}

#[test]
fn every_step_after_every_frame_step_is_what_polars_says() {
    after_verdicts().assert_agree(&known(), 20_000);
}

// ---------------------------------------------------------------------------
// ddof at every edge

fn ddof_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-aggregates-ddof")
        .axis(
            Choices::of(
                "step",
                ["LazyFrame.std", "LazyFrame.var"].map(|entry| {
                    (
                        entry,
                        Called {
                            entry,
                            arguments: json!({}),
                        },
                    )
                }),
            ),
            |point, step| point.step = Some(step.clone()),
        )
        .axis(literals::edge_integers().named("ddof"), |point, ddof| {
            point.ddof = Some(ddof.clone());
        })
        .axis(columns_of_run(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| question.judge(case(point)))
}

#[test]
fn every_ddof_is_what_polars_says() {
    ddof_verdicts().assert_agree(&known_ddof(), 2_000);
}

// ---------------------------------------------------------------------------
// The share and the interpolation of quantile

/// Which side of 0 and 1 a numeric value is on, and the dtype of the literal it is written as: what
/// the checks of a share tell apart.
fn kind_of_share(written: &Written) -> String {
    let side = |number: f64| {
        if number < 0.0 {
            "below 0"
        } else if number == 0.0 {
            "0"
        } else if number < 1.0 {
            "between 0 and 1"
        } else if number == 1.0 {
            "1"
        } else {
            "above 1"
        }
    };
    match written {
        Written::Integer(number) => format!("an integer {}", side(*number as f64)),
        Written::Float(number) => format!("a float {}", side(*number)),
        Written::String(_) => "a string".to_owned(),
        Written::Boolean(_) => "a Boolean".to_owned(),
        Written::Null => "a null".to_owned(),
    }
}

/// Every form a share is given as: a literal of each value at an edge, a null with an explicit
/// dtype, a numeric literal given a dtype, and what is no literal, the column, its first row and a
/// scalar taken of it.
fn shares(with_columns: bool) -> Choices<Value> {
    let mut axis: Choices<(Value, String)> = Choices::new("share");
    for (label, written) in literals::every_value().iter() {
        axis = axis.with(
            format!("the literal {label}"),
            (written.expression(None), kind_of_share(written)),
        );
    }
    for (word, written) in [
        ("Float32", Written::Float(0.5)),
        ("Float64", Written::Float(0.5)),
        ("Int64", Written::Integer(1)),
        ("Float64", Written::Null),
        ("Int64", Written::Null),
        ("String", Written::Null),
    ] {
        let label = written.label_as(Some(word));
        axis = axis.with(
            format!("the literal {label}"),
            (written.expression(Some(word)), format!("a literal {label}")),
        );
    }
    for (label, expression) in [
        ("the column of integers", column("n")),
        (
            "the first row of the column of integers",
            column_then("n", vec![call("Expr.first", json!({}))]),
        ),
        (
            "the largest of the column of integers",
            column_then("m", vec![call("Expr.max", json!({}))]),
        ),
        (
            "the first row of the column of strings",
            column_then("k", vec![call("Expr.first", json!({}))]),
        ),
        (
            "the first row of the column of Booleans",
            column_then("f", vec![call("Expr.first", json!({}))]),
        ),
    ] {
        if with_columns {
            axis = axis.with(label, (expression, label.to_owned()));
        }
    }
    axis.one_of_each(
        Scale::of_run(),
        "side of 0 and 1 and dtype of a literal, and every other form",
        |_, (_, key)| key.clone(),
    )
    .map(|(expression, _)| expression)
}

/// The share and the interpolation of `quantile` over a column and a table. A share that is an
/// expression of a column reads the helper columns of the world, so the table that holds the
/// column alone is crossed with the shares that are literals.
fn shares_verdicts(name: &'static str, beside: Beside) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(shares(beside == Beside::Helpers), |point, share| {
            point.share = Some(share.clone());
        })
        .axis(
            Choices::of(
                "interpolation",
                QUANTILE_METHOD.iter().map(|method| (*method, *method)),
            ),
            |point, method| point.interpolation = Some(method),
        )
        .axis(columns_of_run(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(move |point| {
            let with_step = Point {
                beside: Some(beside),
                step: Some(Called {
                    entry: "LazyFrame.quantile",
                    arguments: json!({}),
                }),
                column: point.column.clone(),
                table: point.table,
                share: point.share.clone(),
                interpolation: point.interpolation,
                ..Point::default()
            };
            question.judge(case(&with_step))
        })
}

#[test]
fn every_share_and_interpolation_is_what_polars_says() {
    shares_verdicts("frame-aggregates-shares", Beside::Helpers)
        .assert_agree(&known_shares(), 2_000);
}

#[test]
fn every_literal_share_over_a_column_alone_is_what_polars_says() {
    shares_verdicts("frame-aggregates-shares-alone", Beside::Alone)
        .assert_agree(&known_shares(), 2_000);
}

// ---------------------------------------------------------------------------
// The whole table of the world

fn whole_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-aggregates-whole")
        .axis(plain().and(settings()), |point, step| {
            point.step = Some(step.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| {
            let whole = Point {
                step: point.step.clone(),
                table: point.table,
                whole: true,
                ..Point::default()
            };
            question.judge(case(&whole))
        })
}

#[test]
fn every_step_over_the_whole_world_is_what_polars_says() {
    whole_verdicts().assert_agree(&known(), 20);
}

// ---------------------------------------------------------------------------
// The dtype each column is given

/// The table a step gives, as Polars' own aggregate of `frame` gives it, which `after` makes from
/// the native method, and not as the step builds it.
fn native(entry: &'static str, frame: &DataFrame) -> Result<DataFrame, String> {
    after(frame, Before::Aggregate(entry))
}

/// Whether the schema a step resolves and the result of its execution are the dtypes Polars' own
/// aggregate of the table gives, column by column, and the same columns.
fn same_dtypes(point: &Point) -> Result<(), String> {
    let step = point.step.as_ref().ok_or("no step")?;
    let case = case(point)?;
    let expected = native(step.entry, &case.working)?;
    let one = &case.document.steps()[0];
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    let planned = panics::watch(|| ask::schema_of(one, 0, &case.working, connected))
        .map_err(|panic| format!("Polars panicked at schema resolution of the step: {panic}"))?
        .ok_or("the step cannot be asked")?
        .map_err(|refused| format!("Polars refused at schema resolution: {}", refused.reason))?;
    let ran = panics::watch(|| ask::collect(one, 0, &case.working, connected, 100))
        .map_err(|panic| format!("Polars panicked at execution of the step: {panic}"))??;
    let expected_schema = expected.schema();
    for (name, dtype) in expected_schema.iter() {
        if planned.get(name) != Some(dtype) {
            return Err(format!(
                "the schema of the step gives {} for {name}, where Polars' own {} gives {dtype}",
                planned
                    .get(name)
                    .map_or_else(|| "no column".to_owned(), |held| held.to_string()),
                step.entry,
            ));
        }
        if ran.schema().get(name) != Some(dtype) {
            return Err(format!(
                "the step runs to {} for {name}, where Polars' own {} gives {dtype}",
                ran.schema()
                    .get(name)
                    .map_or_else(|| "no column".to_owned(), |held| held.to_string()),
                step.entry,
            ));
        }
    }
    if planned.len() != expected_schema.len() || ran.width() != expected.width() {
        return Err(format!(
            "the step gives {} columns at schema resolution and {} at execution, where Polars' \
             own {} gives {}",
            planned.len(),
            ran.width(),
            step.entry,
            expected.width()
        ));
    }
    Ok(())
}

/// A cell the walk and Polars both allow is held to the dtypes Polars' own aggregate gives.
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

fn dtypes_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("frame-aggregates-dtypes")
        .axis(plain().and(settings()), |point, step| {
            point.step = Some(step.clone());
        })
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| judged_with_dtypes(point, &question))
}

#[test]
fn every_step_resolves_and_executes_to_the_dtypes_polars_gives() {
    dtypes_verdicts().assert_agree(&known(), 10_000);
}

// ---------------------------------------------------------------------------
// A select after each step, on the table the step gives

/// The calls a select after a step makes of a column: no call, one that every dtype takes, one that
/// reads the value, and one that only numeric dtypes take, so that the walk refuses some of the
/// cells and the dtype of the table it reads is held where it allows others.
fn selects() -> Choices<Option<&'static str>> {
    let mut axis = Choices::new("select");
    axis = axis.with("the column alone", None);
    for call in [
        "Expr.is_null",
        "Expr.first",
        "Expr.max",
        "Expr.abs",
        "Expr.n_unique",
    ] {
        axis = axis.with(call, Some(call));
    }
    axis
}

/// The select of the column of the cell, with the call that follows it, run on the table the step
/// of the cell gives: the step is built and run as the engine builds and runs it.
fn select_after(point: &Point, then: Option<&'static str>) -> Result<Case, String> {
    let step = point.step.as_ref().ok_or("no step")?;
    held(step.entry)?;
    let held_column = point.column.as_ref().ok_or("no column")?;
    let aggregate = Case::of_step(
        step.entry,
        step.arguments.clone(),
        working(&Point {
            step: point.step.clone(),
            column: point.column.clone(),
            beside: point.beside,
            table: point.table,
            ..Point::default()
        })?,
        Connections::new(),
    )?;
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    let given = panics::watch(|| {
        ask::collect(
            &aggregate.document.steps()[0],
            0,
            &aggregate.working,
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
        given,
        Connections::new(),
    )
}

fn then_verdicts() -> Verdicts<Outcome> {
    let question = question().with_dtypes().cannot_tell(|_| true);
    Grid::<Point>::new("frame-aggregates-then")
        .axis(plain(), |point, step| point.step = Some(step.clone()))
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(selects(), |point, then| point.then = Some(*then))
        .judge(|point| question.judge(case(point)))
}

#[test]
fn a_select_after_every_step_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts().assert_agree(&known_then(), 16_000);
}

/// The dtypes the tables have no class of, which no call is told of.
const NO_CLASS: [&str; 3] = ["Binary", "Categorical", "Enum"];

/// What the walk cannot tell of a column the steps leave its dtype.
fn known_then() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("column", NO_CLASS),
            "a step whose plan gives a null of the dtype leaves a column of Binary, Categorical or \
             Enum that dtype, and the tables have no class for it, so the walk cannot tell what a \
             call gives of it or whether it takes it, and does not offer it (#237)",
        )
        .saying("is not known"),
    ]
}

// ---------------------------------------------------------------------------
// A table of no column

/// The tables of no column: one of three rows, one of no rows, as a table is that has every column
/// dropped.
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

/// Python builds each aggregate of a table of no column beside a column of its own, so every one
/// gives the one row of no column, in each of Polars' engines. The cells are judged by Polars and
/// the walk as the others are, and then held to the shape.
fn shape_of_no_columns(point: &Point, table: &DataFrame) -> Result<(), String> {
    let step = point.step.as_ref().ok_or("no step")?;
    let case = Case::of_step(
        step.entry,
        step.arguments.clone(),
        table.clone(),
        Connections::new(),
    )?;
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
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
        if (given.height(), given.width()) != (1, 0) {
            return Err(format!(
                "{} of a table of {} rows and no column gives {} rows and {} columns in {engine:?}, \
                 where Python gives one row and none",
                step.entry,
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
    Grid::<(Option<Called>, Option<DataFrame>)>::new("frame-aggregates-no-columns")
        .axis(plain(), |point, step| point.0 = Some(step.clone()))
        .axis(no_columns(), |point, table| point.1 = Some(table.clone()))
        .judge(|(step, table)| {
            let point = Point {
                step: step.clone(),
                ..Point::default()
            };
            let table = table.clone().expect("a table");
            let judged =
                question.judge(step.as_ref().ok_or_else(|| "no step".to_owned()).and_then(
                    |step| {
                        held(step.entry)?;
                        Case::of_step(
                            step.entry,
                            step.arguments.clone(),
                            table.clone(),
                            Connections::new(),
                        )
                    },
                ));
            if !matches!(judged.outcome(), Outcome::BothAllow) {
                return judged;
            }
            match shape_of_no_columns(&point, &table) {
                Ok(()) => judged,
                Err(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the shape"),
            }
        })
}

#[test]
fn every_step_over_a_table_of_no_column_gives_one_row_of_no_column() {
    no_columns_verdicts().assert_agree(&known(), 20);
}
