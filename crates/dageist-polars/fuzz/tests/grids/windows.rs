//! The grids of this file hold to Polars the steps `LazyFrame.rolling` and
//! `LazyFrame.group_by_dynamic`, which group a table by windows over an index column, and the calls
//! on their group by. They check that the walk and Polars both allow or both refuse the step of
//! each cell, in each of Polars' engines.
//!
//! Every cell is run on its rows:
//!
//! - an index of every column of the world, for both groupings, holding three sorted values of its
//!   dtype where they can be made from integers, with and without a key, on three rows, one row and
//!   none;
//! - every duration string of the `period` and `offset` of `rolling`, and of the `every`, `period`
//!   and `offset` of `group_by_dynamic` with each `start_by` that aligns or not, at and below one
//!   time unit of the index, of each sign, of each unit and mix of units, too large and malformed,
//!   beside every dtype and time unit of an index;
//! - every setting of `closed` and `offset` of `rolling`, which give windows of one, of several and
//!   of no rows;
//! - an index that is sorted, unsorted, descending, with nulls, repeated and with gaps, with and
//!   without a key;
//! - every class of column and every form of a key beside the index, and, as a key, every function
//!   of the catalogue, a condition of each shape, conditions and calls after a first value over the
//!   columns of a dtype that the walk has no class for, keys in which a rule would read a length
//!   that the walk does not have, keys over such a column whose number of values a call decides,
//!   conditions and a `filter` with a constraint on such a column, functions of a counted number of
//!   values, and a connected list. The walk leaves to Polars a key that holds a call on, or with, a
//!   value of no known dtype, or a condition whose values are `Struct`s of other fields;
//! - the names of the columns of the result, where two of them would be one: the index, the keys
//!   and what the aggregations name, whose collected columns are compared, as the planned schema
//!   gives such a name once;
//! - every finishing call of a group by with its options, and `having`, over every class;
//! - every aggregate, every call that does not aggregate and every predicate of `having` over every
//!   class, in windows of several rows, in windows of none and in more windows than rows;
//! - every setting of `closed`, `label`, `include_boundaries`, `start_by` and `offset` of
//!   `group_by_dynamic`, and the names of the columns of the bounds of its windows.
//!
//! Polars takes the rows of the table in the order of the keys without a check of their number,
//! so that a key of another number of values than the table has rows can make it read outside the
//! table. In each build, the grids of the keys ask a case with such a key only where its plan
//! checks the number of values of each column that its keys give, as the engine builds it. A case
//! whose plan checks fewer is held back, and so is a case whose plan panics where no key of it
//! alone does. No line names a case that is held back.
//!
//! `group_by_dynamic` makes no window of no rows. The harness holds back a zero `every`, on which
//! Polars panics or does not end, so that no grid asks it: the engine refuses it itself, which a
//! test of the adapter's checks of durations holds.

use std::collections::HashSet;

use dageist_catalog::{Applies, Entry, Kind as ParameterKind, Role, Shape};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars::catalog::KEY_CHECK;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes::{self, TableRows, shaped};
use dageist_polars_fuzz::doc::{self, call, column, column_then, integer_literal, many, named};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{Column, DTYPE_GROUP_OF_COLUMN, World};
use polars::prelude::{DataFrame, DataType, Engine, NamedFrom, Series, TimeUnit, TimeZone, lit};
use serde_json::{Value, json};

use super::group;

const ROLLING: &str = "LazyFrame.rolling";
const DYNAMIC: &str = "LazyFrame.group_by_dynamic";

pub(super) fn duration(text: &str) -> Value {
    json!({ "duration": text })
}

fn index_column() -> Value {
    json!({ "columns": ["i"] })
}

/// The duration of `units` of an index of `dtype`: `i` for an integer and `d` for any other.
pub(super) fn units(dtype: &DataType, amount: &str) -> String {
    if dtype.is_integer() {
        format!("{amount}i")
    } else {
        format!("{amount}d")
    }
}

/// The arguments of a window grouping over the column `i`, with the keys `keys` where there are
/// any.
fn arguments(mut given: Value, keys: Vec<Value>) -> Value {
    given["index_column"] = index_column();
    if !keys.is_empty() {
        given["group_by"] = many(keys);
    }
    given
}

/// The call that finishes a grouping: `agg` of each of `aggs`, given by position.
pub(super) fn agg(aggs: Vec<Value>) -> Value {
    call("LazyGroupBy.agg", json!({ "aggs": many(aggs) }))
}

/// `values` of the dtype `dtype`: integers cast to it, those of a `Datetime` as dates first, whose
/// units are days.
pub(super) fn of_dtype(values: &[Option<i64>], dtype: &DataType) -> Result<Series, String> {
    let series = Series::new("i".into(), values);
    let series = match dtype {
        DataType::Datetime(..) => series
            .cast(&DataType::Date)
            .map_err(|error| error.to_string())?,
        _ => series,
    };
    series.cast(dtype).map_err(|error| error.to_string())
}

/// The table of the index `index`, a column `v` of one value for each row and a key `g` of two
/// groups.
pub(super) fn table(index: Series) -> Result<DataFrame, String> {
    let rows = index.len();
    let value = |at: usize| i64::try_from(at).map_or(0, |at| (at + 1) * 10);
    let values = Series::new("v".into(), (0..rows).map(value).collect::<Vec<_>>());
    let groups = Series::new(
        "g".into(),
        (0..rows)
            .map(|at| if at < 2 { "a" } else { "b" })
            .collect::<Vec<_>>(),
    );
    DataFrame::new(rows, vec![index.into(), values.into(), groups.into()])
        .map_err(|error| error.to_string())
}

fn keys_axis() -> Choices<bool> {
    Choices::of("keys", [("none", false), ("g", true)])
}

fn keys_of(keyed: bool) -> Vec<Value> {
    if keyed { vec![column("g")] } else { Vec::new() }
}

fn rolled(
    given: Value,
    keys: Vec<Value>,
    then: Vec<Value>,
    table: DataFrame,
) -> Result<Case, String> {
    Case::of_windows(
        ROLLING,
        arguments(given, keys),
        then,
        table,
        Connections::new(),
    )
}

/// Polars' two engines, which the one Polars picks for a query is one of.
pub(super) fn both_engines() -> Choices<Engine> {
    axes::engines().keep_unless(|_, engine| {
        matches!(engine, Engine::Auto).then(|| {
            "Polars picks one of the two engines the grid asks, the streaming engine for a query"
                .to_owned()
        })
    })
}

pub(super) fn question(engine: Engine) -> Question {
    Question::any_refusal().at(Depth::Execution).on(engine)
}

// ---------------------------------------------------------------------------
// The dtype of the index

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Rows {
    #[default]
    Three,
    One,
    None,
}

pub(super) fn rows_axis() -> Choices<Rows> {
    Choices::of(
        "rows",
        [
            ("three", Rows::Three),
            ("one", Rows::One),
            ("none", Rows::None),
        ],
    )
}

pub(super) fn rows_of(frame: DataFrame, rows: Rows) -> DataFrame {
    match rows {
        Rows::Three => frame,
        Rows::One => frame.head(Some(1)),
        Rows::None => frame.clear(),
    }
}

#[derive(Default)]
struct Indexed {
    entry: &'static str,
    column: Option<Column>,
    keyed: bool,
    rows: Rows,
    engine: Option<Engine>,
}

/// The index of the column's dtype: three sorted values made from integers where they can be, and
/// the values of the world's column otherwise.
pub(super) fn index_of(column: &Column) -> Result<Series, String> {
    let made = match column.dtype {
        DataType::List(_) | DataType::Array(..) | DataType::Struct(_) => None,
        _ => of_dtype(&[Some(0), Some(1), Some(3)], &column.dtype).ok(),
    };
    match made {
        Some(series) if series.dtype() == &column.dtype => Ok(series),
        _ => World::get()
            .frame()
            .column(&column.name)
            .map(|held| held.as_materialized_series().clone().with_name("i".into()))
            .map_err(|error| error.to_string()),
    }
}

fn index_case(point: &Indexed) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let length = units(&held.dtype, "2");
    let table = rows_of(table(index_of(held)?)?, point.rows);
    let given = if point.entry == ROLLING {
        json!({ "period": duration(&length) })
    } else {
        json!({ "every": duration(&length) })
    };
    Case::of_windows(
        point.entry,
        arguments(given, keys_of(point.keyed)),
        vec![agg(vec![column("v")])],
        table,
        Connections::new(),
    )
}

fn index_verdicts() -> Verdicts<Outcome> {
    Grid::<Indexed>::new("window-index-dtypes")
        .axis(
            Choices::of("window", [("rolling", ROLLING), ("dynamic", DYNAMIC)]),
            |point, entry| point.entry = *entry,
        )
        .axis(World::get().columns("index"), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(keys_axis(), |point, keyed| point.keyed = *keyed)
        .axis(rows_axis(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .judge(index_case(point))
        })
}

#[test]
fn an_index_of_every_dtype_is_what_polars_says() {
    index_verdicts().assert_agree(&[], 500);
}

// ---------------------------------------------------------------------------
// The durations

/// An index of one dtype and time unit, of three values one time unit apart.
#[derive(Clone)]
pub(super) struct Index {
    pub(super) dtype: DataType,
}

pub(super) fn index_dtypes() -> Choices<Index> {
    let zone = |name: &str| {
        TimeZone::opt_try_new(Some(name))
            .expect("a zone Polars reads")
            .expect("a zone")
    };
    Choices::of(
        "index",
        [
            ("Int32", DataType::Int32),
            ("Int64", DataType::Int64),
            ("UInt32", DataType::UInt32),
            ("UInt64", DataType::UInt64),
            ("Date", DataType::Date),
            (
                "Datetime(ms)",
                DataType::Datetime(TimeUnit::Milliseconds, None),
            ),
            (
                "Datetime(us)",
                DataType::Datetime(TimeUnit::Microseconds, None),
            ),
            (
                "Datetime(ns)",
                DataType::Datetime(TimeUnit::Nanoseconds, None),
            ),
            (
                "Datetime(ms, UTC)",
                DataType::Datetime(TimeUnit::Milliseconds, Some(TimeZone::UTC)),
            ),
            (
                "Datetime(us, America/New_York)",
                DataType::Datetime(TimeUnit::Microseconds, Some(zone("America/New_York"))),
            ),
        ]
        .map(|(label, dtype)| (label, Index { dtype })),
    )
}

/// The index of `dtype` of the physical values 0, 1 and 2, one time unit apart.
pub(super) fn close_index(dtype: &DataType) -> Result<DataFrame, String> {
    let index = Series::new("i".into(), [0_i64, 1, 2])
        .cast(dtype)
        .map_err(|error| error.to_string())?;
    table(index)
}

/// The labels of the integer indexes and of the temporal ones.
const INTEGER_INDEXES: [&str; 4] = ["Int32", "Int64", "UInt32", "UInt64"];
pub(super) const TEMPORAL_INDEXES: [&str; 6] = [
    "Date",
    "Datetime(ms)",
    "Datetime(us)",
    "Datetime(ns)",
    "Datetime(ms, UTC)",
    "Datetime(us, America/New_York)",
];

/// The duration strings of the grids: each sign, zero, below one time unit, one unit of each
/// kind, mixed units, amounts too large and strings that are no duration.
pub(super) const DURATIONS: &[&str] = &[
    "",
    "0i",
    "0ns",
    "0d",
    "1i",
    "2i",
    "+1i",
    "-1i",
    "-2i",
    "1ns",
    "-1ns",
    "1us",
    "999us",
    "1500us",
    "1ms",
    "1500ms",
    "1s",
    "1m",
    "1h",
    "1d",
    "-1d",
    "+1d",
    "2d",
    "1w",
    "-1w",
    "1mo",
    "-1mo",
    "1q",
    "1y",
    "1d12h",
    "1mo1d",
    "1i1d",
    "1i1ns",
    "1i1i",
    "106751d",
    "9223372036854775807ns",
    "9223372036854775806i",
    "9223372036854775807i",
    "99999999999999999999d",
    "1x",
    "1",
    "d",
    "1 d",
    "1D",
    "- 1d",
    "--1d",
];

pub(super) fn durations_axis() -> Choices<&'static str> {
    Choices::of(
        "duration",
        DURATIONS.iter().map(|text| (format!("\"{text}\""), *text)),
    )
}

#[derive(Default)]
struct Timed {
    parameter: &'static str,
    text: &'static str,
    index: Option<Index>,
    engine: Option<Engine>,
}

fn timed_case(point: &Timed) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let mut given = json!({});
    given[point.parameter] = duration(point.text);
    // The other duration is one that the index takes.
    if point.parameter == "offset" {
        given["period"] = duration(&units(&index.dtype, "2"));
    }
    rolled(
        given,
        Vec::new(),
        vec![agg(vec![column("v")])],
        close_index(&index.dtype)?,
    )
}

fn timed_verdicts() -> Verdicts<Outcome> {
    Grid::<Timed>::new("window-rolling-durations")
        .axis(
            Choices::of("parameter", [("period", "period"), ("offset", "offset")]),
            |point, parameter| point.parameter = *parameter,
        )
        .axis(durations_axis(), |point, text| point.text = *text)
        .axis(index_dtypes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question(point.engine.unwrap_or(Engine::Auto)).judge(timed_case(point)))
}

/// The lines of the durations of a window grouping that Polars drops a part of, or reads another
/// way than written.
fn known_of_window_durations() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "duration",
                    [
                        "\"1ns\"",
                        "\"-1ns\"",
                        "\"1us\"",
                        "\"999us\"",
                        "\"1500us\"",
                        "\"9223372036854775807ns\"",
                    ],
                )
                .one_of("index", TEMPORAL_INDEXES),
            "Polars drops what is less than one time unit of the index, so that a window can hold \
             other rows than the duration says and a row can be in no window, with no error; the \
             walk refuses it (#292)",
        )
        .saying("is not an integer count of the time unit"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("duration", ["\"1i1d\"", "\"1i1ns\""])
                .one_of("index", INTEGER_INDEXES),
            "Polars reads `i` beside another unit as that many nanoseconds, which an integer index \
             counts as that many integers: no count means it, so the walk refuses it (#292)",
        )
        .saying("`i` counts the integers of the index and stands alone"),
    ]
}

#[test]
fn every_duration_of_rolling_is_what_polars_says() {
    let mut known = known_of_window_durations();
    // A release build adds past the end of `Int64` without a panic.
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().is("parameter", "offset").one_of(
                    "duration",
                    [
                        "\"9223372036854775806i\"",
                        "\"9223372036854775807i\"",
                        "\"9223372036854775807ns\"",
                    ],
                ),
                "an offset at or one below the end of `Int64` adds past it to the index of a row, \
                 which the data decide: a debug build of Polars panics where a release build does \
                 not check the sum",
            )
            .saying("attempt to add with overflow"),
        );
    }
    if cfg!(not(debug_assertions)) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .is("parameter", "offset")
                    .is("duration", "\"9223372036854775806i\"")
                    .is("engine", "streaming"),
                "an offset one below the end of `Int64` wraps the start of a window past the end \
                 of the index, and the streaming engine panics on it, where the in-memory engine \
                 gives empty windows; a debug build panics on the sum in both engines. The words \
                 of the panic vary between runs and with the count of Polars threads (a Polars bug \
                 candidate, #292)",
            )
            .saying_one_of(&[
                "assertion failed: n == 0 || y < l.len()",
                "out of range for slice of length 0",
            ]),
        );
    }
    timed_verdicts().assert_agree(&known, 1_000);
}

// ---------------------------------------------------------------------------
// The options

#[derive(Default)]
struct Optioned {
    closed: Option<&'static str>,
    offset: Option<&'static str>,
    index: Option<Index>,
    rows: Rows,
    engine: Option<Engine>,
}

pub(super) fn optional_words(
    name: &'static str,
    words: &[&'static str],
) -> Choices<Option<&'static str>> {
    Choices::of(
        name,
        std::iter::once(("omitted".to_owned(), None))
            .chain(words.iter().map(|word| ((*word).to_owned(), Some(*word)))),
    )
}

pub(super) fn option_indexes() -> Choices<Index> {
    index_dtypes().keep_unless(|label, _| {
        (!matches!(label, "Int64" | "Date" | "Datetime(ms)"))
            .then(|| "the grid of the durations crosses every dtype of an index".to_owned())
    })
}

fn optioned_case(point: &Optioned) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let mut given = json!({ "period": duration(&units(&index.dtype, "2")) });
    if let Some(word) = point.closed {
        given["closed"] = doc::choice(word);
    }
    if let Some(offset) = point.offset {
        given["offset"] = duration(&units(&index.dtype, offset));
    }
    let values = of_dtype(&[Some(0), Some(1), Some(3)], &index.dtype)?;
    rolled(
        given,
        Vec::new(),
        vec![agg(vec![
            column("v"),
            column_then(
                "v",
                vec![
                    call("Expr.sum", json!({})),
                    call("Expr.alias", json!({ "name": { "string": "total" } })),
                ],
            ),
        ])],
        rows_of(table(values)?, point.rows),
    )
}

#[test]
fn every_option_of_rolling_is_what_polars_says() {
    let judged = |point: &Optioned| {
        question(point.engine.unwrap_or(Engine::Auto))
            .with_dtypes()
            .judge(optioned_case(point))
    };
    Grid::<Optioned>::new("window-rolling-options")
        .axis(
            optional_words("closed", dageist_catalog::choices::CLOSED),
            |point, word| point.closed = *word,
        )
        .axis(
            optional_words("offset", &["-2", "-1", "0", "1"]),
            |point, offset| point.offset = *offset,
        )
        .axis(option_indexes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(rows_axis(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
        .assert_agree(&[], 100);
}

// ---------------------------------------------------------------------------
// The data of the index

#[derive(Clone, Copy)]
pub(super) struct Order(pub(super) &'static [Option<i64>]);

pub(super) fn orders() -> Choices<Order> {
    Choices::of(
        "data",
        [
            ("sorted", Order(&[Some(0), Some(1), Some(3), Some(4)])),
            ("unsorted", Order(&[Some(3), Some(0), Some(4), Some(1)])),
            ("descending", Order(&[Some(4), Some(3), Some(1), Some(0)])),
            (
                "sorted in each group alone",
                Order(&[Some(3), Some(4), Some(0), Some(1)]),
            ),
            ("repeated", Order(&[Some(1), Some(1), Some(3), Some(3)])),
            (
                "with gaps",
                Order(&[Some(0), Some(10), Some(100), Some(101)]),
            ),
            ("a null first", Order(&[None, Some(1), Some(3), Some(4)])),
            ("a null between", Order(&[Some(0), None, Some(3), Some(4)])),
            ("a null last", Order(&[Some(0), Some(1), Some(3), None])),
            ("all null", Order(&[None, None, None, None])),
        ],
    )
}

#[derive(Default)]
struct Ordered {
    data: Option<Order>,
    index: Option<Index>,
    keyed: bool,
    engine: Option<Engine>,
}

fn ordered_case(point: &Ordered) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let data = point.data.ok_or("no data")?;
    let values = of_dtype(data.0, &index.dtype)?;
    rolled(
        json!({ "period": duration(&units(&index.dtype, "2")) }),
        keys_of(point.keyed),
        vec![agg(vec![column("v")])],
        table(values)?,
    )
}

/// The lines of the grids of an index in every order.
fn known_of_every_order() -> [Known<Kind>; 2] {
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "data",
                ["a null first", "a null between", "a null last", "all null"],
            ),
            "Polars refuses an index that holds a null, which the data decide",
        )
        .saying_one_of(&[
            "null values in `rolling`",
            "null values in dynamic group_by",
            "null values in `group_by_dynamic`",
            "is not sorted",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "data",
                ["unsorted", "descending", "sorted in each group alone"],
            ),
            "Polars refuses an index that is not sorted, within each key where there is one, \
             which the data decide; the streaming engine of `group_by_dynamic` without keys does \
             not check it (#292)",
        )
        .saying("is not sorted"),
    ]
}

#[test]
fn an_index_in_every_order_is_what_polars_says() {
    Grid::<Ordered>::new("window-rolling-order")
        .axis(orders(), |point, data| point.data = Some(*data))
        .axis(option_indexes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(keys_axis(), |point, keyed| point.keyed = *keyed)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question(point.engine.unwrap_or(Engine::Auto)).judge(ordered_case(point)))
        .assert_agree(&known_of_every_order(), 100);
}

// ---------------------------------------------------------------------------
// The durations and the options of `group_by_dynamic`

#[derive(Default)]
struct Spaced {
    parameter: &'static str,
    text: &'static str,
    start_by: &'static str,
    index: Option<Index>,
    engine: Option<Engine>,
}

fn spaced_case(point: &Spaced) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let mut given = json!({
        "every": duration(&units(&index.dtype, "2")),
        "start_by": doc::choice(point.start_by),
    });
    given[point.parameter] = duration(point.text);
    spaced(
        given,
        Vec::new(),
        vec![agg(vec![column("v")])],
        close_index(&index.dtype)?,
    )
}

fn spaced(
    given: Value,
    keys: Vec<Value>,
    then: Vec<Value>,
    table: DataFrame,
) -> Result<Case, String> {
    Case::of_windows(
        DYNAMIC,
        arguments(given, keys),
        then,
        table,
        Connections::new(),
    )
}

#[test]
fn every_duration_of_group_by_dynamic_is_what_polars_says() {
    Grid::<Spaced>::new("window-dynamic-durations")
        .axis(
            Choices::of(
                "parameter",
                [
                    ("every", "every"),
                    ("period", "period"),
                    ("offset", "offset"),
                ],
            ),
            |point, parameter| point.parameter = *parameter,
        )
        .axis(durations_axis(), |point, text| point.text = *text)
        .axis(
            Choices::of(
                "start_by",
                [("window", "window"), ("datapoint", "datapoint")],
            ),
            |point, start_by| point.start_by = *start_by,
        )
        .axis(index_dtypes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question(point.engine.unwrap_or(Engine::Auto)).judge(spaced_case(point)))
        .assert_agree(&known_of_spaced_durations(), 1_000);
}

/// The lines of the grid of the durations of `group_by_dynamic`.
fn known_of_spaced_durations() -> Vec<Known<Kind>> {
    let mut known = known_of_window_durations();
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "period").one_of(
                "duration",
                ["\"-1i\"", "\"-2i\"", "\"-1d\"", "\"-1w\"", "\"-1mo\""],
            ),
            "a negative `period` makes no window of a row: Polars panics on it where `start_by` is \
             `window`, and elsewhere gives no window whatever the rows (#292)",
        )
        .saying("must not be negative"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("parameter", "period")
                .is("duration", "\"-1ns\""),
            "a `period` of -1ns makes no window of a row: Polars panics on it on a \
             `Datetime(ns)` index where `start_by` is `window`, and on the other temporal cells \
             gives no window (#292)",
        )
        .saying("must not be negative"),
    );
    known.push(
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "duration",
                [
                    "\"\"",
                    "\"0d\"",
                    "\"0i\"",
                    "\"0ns\"",
                    "\"1ns\"",
                    "\"1us\"",
                    "\"999us\"",
                    "\"1500us\"",
                    "\"1ms\"",
                    "\"1500ms\"",
                    "\"1s\"",
                    "\"1i1d\"",
                    "\"106751d\"",
                    "\"9223372036854775807ns\"",
                    "\"9223372036854775806i\"",
                    "\"9223372036854775807i\"",
                    "\"99999999999999999999d\"",
                ],
            ),
            "the harness does not ask a `group_by_dynamic` of an `every` that is zero, or zero in \
             the time unit of the index, of more than 10,000 windows, or of amounts that can pass \
             `Int64`: Polars panics or does not end, or reserves memory for the windows before it \
             refuses anything",
        )
        .saying("reserves memory for them before it refuses anything"),
    );
    // A release build gives the one window of every row.
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().is("parameter", "every").one_of(
                    "duration",
                    [
                        "\"9223372036854775806i\"",
                        "\"9223372036854775807i\"",
                        "\"9223372036854775807ns\"",
                    ],
                ),
                "an `every` at the end of `Int64` adds past it as Polars places the first window: a \
                 debug build of Polars panics and a release build gives one window of every row",
            )
            .saying("attempt to add with overflow"),
        );
    }
    known
}

#[derive(Default)]
struct Bounded {
    closed: Option<&'static str>,
    label: Option<&'static str>,
    boundaries: Option<bool>,
    start_by: Option<&'static str>,
    offset: Option<&'static str>,
    index: Option<Index>,
    rows: Rows,
    engine: Option<Engine>,
}

/// The case of `group_by_dynamic` of windows of three units at each two units of an index of
/// 0, 1 and 3, given each option of `point` that is set.
fn bounded_case(point: &Bounded) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let mut given = json!({
        "every": duration(&units(&index.dtype, "2")),
        "period": duration(&units(&index.dtype, "3")),
    });
    if let Some(word) = point.closed {
        given["closed"] = doc::choice(word);
    }
    if let Some(word) = point.label {
        given["label"] = doc::choice(word);
    }
    if let Some(boundaries) = point.boundaries {
        given["include_boundaries"] = doc::boolean(boundaries);
    }
    if let Some(word) = point.start_by {
        given["start_by"] = doc::choice(word);
    }
    if let Some(offset) = point.offset {
        given["offset"] = duration(&units(&index.dtype, offset));
    }
    let values = of_dtype(&[Some(0), Some(1), Some(3)], &index.dtype)?;
    spaced(
        given,
        Vec::new(),
        vec![agg(vec![column("v")])],
        rows_of(table(values)?, point.rows),
    )
}

/// The line of a weekday `start_by` beside an integer index.
fn known_a_weekday_beside_an_integer_index() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("index", "Int64").one_of(
            "start_by",
            [
                "monday",
                "tuesday",
                "wednesday",
                "thursday",
                "friday",
                "saturday",
                "sunday",
            ],
        ),
        "Polars adds the days of a weekday to the start as nanoseconds, which an integer index \
         counts as that many integers: the windows are wrong with no error, and the walk refuses \
         the word (#292)",
    )
    .saying("rule weekday-start-needs-a-date")
}

fn bounded_verdicts(name: &'static str, axes: impl FnOnce(Grid<Bounded>) -> Grid<Bounded>) {
    axes(Grid::<Bounded>::new(name))
        .axis(option_indexes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .judge(bounded_case(point))
        })
        .assert_agree(&[known_a_weekday_beside_an_integer_index()], 500);
}

#[test]
fn every_option_of_group_by_dynamic_is_what_polars_says() {
    bounded_verdicts("window-dynamic-options", |grid| {
        grid.axis(
            optional_words("closed", dageist_catalog::choices::CLOSED),
            |point, word| point.closed = *word,
        )
        .axis(
            optional_words("label", dageist_catalog::choices::LABEL),
            |point, word| point.label = *word,
        )
        .axis(
            Choices::of(
                "include_boundaries",
                [
                    ("omitted", None),
                    ("false", Some(false)),
                    ("true", Some(true)),
                ],
            ),
            |point, boundaries| point.boundaries = *boundaries,
        )
        .axis(
            optional_words("start_by", dageist_catalog::choices::START_BY),
            |point, word| point.start_by = *word,
        )
    });
}

#[test]
fn every_start_and_offset_of_group_by_dynamic_is_what_polars_says() {
    bounded_verdicts("window-dynamic-starts", |grid| {
        grid.axis(
            optional_words("start_by", dageist_catalog::choices::START_BY),
            |point, word| point.start_by = *word,
        )
        .axis(
            optional_words("offset", &["-1", "0", "1"]),
            |point, offset| point.offset = *offset,
        )
        .axis(rows_axis(), |point, rows| point.rows = *rows)
    });
}

#[test]
fn an_index_of_group_by_dynamic_in_every_order_is_what_polars_says() {
    Grid::<Ordered>::new("window-dynamic-order")
        .axis(orders(), |point, data| point.data = Some(*data))
        .axis(option_indexes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(keys_axis(), |point, keyed| point.keyed = *keyed)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let case = || {
                let index = point.index.as_ref().ok_or("no index")?;
                let data = point.data.ok_or("no data")?;
                spaced(
                    json!({ "every": duration(&units(&index.dtype, "2")) }),
                    keys_of(point.keyed),
                    vec![agg(vec![column("v")])],
                    table(of_dtype(data.0, &index.dtype)?)?,
                )
            };
            question(point.engine.unwrap_or(Engine::Auto)).judge(case())
        })
        .assert_agree(&known_of_every_order(), 100);
}

// ---------------------------------------------------------------------------
// The grids of a group by, held after a window grouping

/// The windows of the grids of a group by: of one or two rows, of none, and more windows than rows.
#[derive(Clone, Copy)]
struct Window {
    entry: &'static str,
    given: fn() -> Value,
}

fn windows() -> Choices<Window> {
    Choices::of(
        "window",
        [
            (
                "rolling of 2i",
                Window {
                    entry: ROLLING,
                    given: || json!({ "period": duration("2i") }),
                },
            ),
            (
                "rolling of empty windows",
                Window {
                    entry: ROLLING,
                    given: || {
                        json!({
                            "period": duration("1i"),
                            "offset": duration("1i"),
                            "closed": doc::choice("none"),
                        })
                    },
                },
            ),
            (
                "dynamic of every 2i",
                Window {
                    entry: DYNAMIC,
                    given: || json!({ "every": duration("2i") }),
                },
            ),
            (
                "dynamic of more windows than rows",
                Window {
                    entry: DYNAMIC,
                    given: || {
                        json!({
                            "every": duration("1i"),
                            "period": duration("3i"),
                            "offset": duration("-2i"),
                        })
                    },
                },
            ),
        ],
    )
}

/// `case`, a case of a `group_by`, as a case of the window grouping of `window` over the column `i`
/// of the integers 0, 1 and 2, which the table gains: its keys become the keys of `group_by` where
/// `keyed`, and are left out otherwise, and its calls stay.
fn windowed(
    case: Result<Case, String>,
    window: Option<Window>,
    keyed: bool,
    rows: TableRows,
) -> Result<Case, String> {
    let case = case?;
    let mut written: Value = serde_json::from_str(&case.document.write())
        .map_err(|error| format!("not a document: {error}"))?;
    let step = &mut written["steps"][0];
    let held = step["call"]["arguments"].clone();
    let mut keys: Vec<Value> = held["by"]["list"].as_array().cloned().unwrap_or_default();
    for pair in held["named_by"]["pairs"].as_array().into_iter().flatten() {
        let (name, mut key) = (pair[0]["columns"][0].clone(), pair[1].clone());
        if let Some(methods) = key["expression"]["methods"].as_array_mut() {
            methods.push(call("Expr.alias", json!({ "name": { "string": name } })));
        }
        keys.push(key);
    }
    if !keyed {
        keys.clear();
    }
    let window = window.ok_or("no window")?;
    step["call"] = call(window.entry, arguments((window.given)(), keys));
    let mut working = case.working.clone();
    let rows_of_index = working.height();
    let index = Series::new(
        "i".into(),
        (0..rows_of_index)
            .map(|at| i64::try_from(at).unwrap_or_default())
            .collect::<Vec<_>>(),
    );
    working
        .with_column(index.into())
        .map_err(|error| error.to_string())?;
    Case::of_document(
        &written.to_string(),
        shaped(&working, rows),
        case.connections,
    )
}

fn rows_shaped() -> Choices<TableRows> {
    Choices::of(
        "rows",
        [("three", TableRows::AsTheyAre), ("none", TableRows::None)],
    )
}

/// The refusals of the walk by what a call does with the values it is given, which Polars gives no
/// error for where there is no value: the tables of Polars at execution and the rules of dtypes.
const OF_VALUES: [&str; 3] = [
    "tables of Polars at Execution",
    "rule element-dtype-is-implemented",
    "rule rolling-values-are-not-a-struct",
];

/// The line of a grid of the windows of none, on the rows of its cells: the walk refuses what
/// Polars is given no value of.
fn known_of_empty_windows() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("window", "rolling of empty windows"),
        "every window holds no row, so that Polars runs the call on no value and gives no error, \
         where the tables, or a rule of the dtype, refuse it for what it does with values: the \
         data decide it",
    )
    .saying_one_of(&OF_VALUES)
}

/// The line of a `get` of a window that holds no row.
fn known_a_get_of_an_empty_window() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .is("window", "rolling of empty windows")
            .is("method", "Expr.get"),
        "an empty window holds no value at the index that `get` reads, which the data decide",
    )
    .saying("get index is out of bounds")
}

/// Whether the case holds a call of one of `entries`.
fn holds_one_of(built: &Result<Case, String>, entries: &[&str]) -> bool {
    built.as_ref().is_ok_and(|case| {
        let written = case.document.write();
        entries
            .iter()
            .any(|entry| written.contains(&format!("\"{entry}\"")))
    })
}

/// The aggregates that the walk cannot tell for what they are given.
const UNTOLD_AGGREGATES: [&str; 5] = [
    "Expr.dot",
    "Expr.gather",
    "Expr.index_of",
    "Expr.max_by",
    "Expr.min_by",
];

/// The calls of the lists that the walk cannot tell for what they are given.
const UNTOLD_LISTED: [&str; 10] = [
    "Expr.clip",
    "Expr.eq",
    "Expr.ewm_mean_by",
    "Expr.ge",
    "Expr.is_between",
    "Expr.is_close",
    "Expr.replace",
    "Expr.repeat_by",
    "Expr.replace_strict",
    "Expr.x_log_y",
];

/// The calls of a key that the walk cannot tell for what they are given.
const UNTOLD_IN_KEYS: [&str; 23] = [
    "Expr.add",
    "Expr.and_",
    "Expr.arr.count_matches",
    "Expr.clip",
    "Expr.dot",
    "Expr.dt.combine",
    "Expr.eq",
    "Expr.ewm_mean_by",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.floordiv",
    "Expr.ge",
    "Expr.is_between",
    "Expr.is_close",
    "Expr.list.concat",
    "Expr.list.count_matches",
    "Expr.list.set_difference",
    "Expr.mod",
    "Expr.replace",
    "Expr.replace_strict",
    "Expr.sub",
    "Expr.truediv",
    "Expr.x_log_y",
];

/// The calls of a predicate that the walk cannot tell for what they are given.
const UNTOLD_IN_PREDICATES: [&str; 27] = [
    "Expr.add",
    "Expr.and_",
    "Expr.append",
    "Expr.arr.count_matches",
    "Expr.cast",
    "Expr.clip",
    "Expr.dot",
    "Expr.dt.combine",
    "Expr.eq",
    "Expr.ewm_mean_by",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.floordiv",
    "Expr.ge",
    "Expr.is_between",
    "Expr.is_close",
    "Expr.list.concat",
    "Expr.list.count_matches",
    "Expr.list.set_difference",
    "Expr.mod",
    "Expr.pow",
    "Expr.replace",
    "Expr.replace_strict",
    "Expr.sub",
    "Expr.truediv",
    "Expr.x_log_y",
    // A condition that a predicate holds, over the first value of a column without a class.
    "polars.when",
];

/// The line of the cells where the walk does not tell a call for what it is given, and Polars
/// allows it.
fn known_an_argument_the_walk_cannot_tell(of: Pattern) -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        of,
        "the walk does not have the dtype of an argument as the call reads it, as of a literal \
         without an explicit dtype, of two arguments that Polars casts to one dtype or of a dtype \
         that the walk has no class for, so it leaves the call to Polars",
    )
    .saying("the dtype of an argument of")
}

/// The line of the cells where the walk has no class for what a call follows, and Polars allows
/// the call.
fn known_a_receiver_the_walk_cannot_tell(of: Pattern) -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        of,
        "the walk has no class for the dtype that the call follows, so it does not judge the call \
         and leaves it to Polars (#292)",
    )
    .saying("the dtype of the expression before")
}

/// The line of the cells where the walk does not tell whether an expression may end where it
/// does, and Polars allows it.
fn known_an_ending_the_walk_cannot_tell(of: Pattern) -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        of,
        "the walk does not have the dtype that the expression ends with, which its arguments or \
         its literals decide, so it does not tell whether the expression may end there",
    )
    .saying("whether the expression may end in its context is not known")
}

/// The line of a linear `interpolate` of a literal `Boolean` in a predicate.
fn known_an_interpolated_boolean_literal() -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        Pattern::new().one_of(
            "predicate",
            [
                "a literal of Boolean, Expr.interpolate",
                "a null of Boolean, Expr.interpolate",
            ],
        ),
        "Polars panics where a group reads the values of a linear `interpolate` of a `Boolean` as \
         the dtype of its schema (Polars bug, #292)",
    )
    .saying("cannot build list with different dtypes")
}

/// The lines of a grid of a group by, which name no cell of a grid here for sure, after a
/// `rolling`.
fn of_a_group_by(known: Vec<Known<Kind>>) -> impl Iterator<Item = Known<Kind>> {
    known.into_iter().map(Known::shared)
}

#[derive(Default)]
struct Windowed<P> {
    point: P,
    window: Option<Window>,
    keyed: bool,
    rows: TableRows,
    engine: Option<Engine>,
}

/// One column of each class, or of each dtype group at quick scale.
fn window_classes() -> Choices<Column> {
    group::classes().one_of_each(Scale::of_run(), DTYPE_GROUP_OF_COLUMN, |_, column| {
        column.dtype_group()
    })
}

/// The grid named `name` of the cells of the grid of a group by whose axes `axes` sets on its
/// point, held after each window grouping of the windows, with and without the key of the cell, in
/// each of Polars' engines, the cell of a group by given by `case`. The grid runs on the rows of
/// the cell's table: a refusal that rows cause is none of a table without them.
fn after_a_window<P: Default + Send + Sync + 'static>(
    name: &'static str,
    axes: impl FnOnce(Grid<Windowed<P>>) -> Grid<Windowed<P>>,
    case: fn(&P) -> Result<Case, String>,
    question: Question,
    untold: &'static [&'static str],
) -> Verdicts<Outcome> {
    axes(Grid::<Windowed<P>>::new(name))
        .axis(windows(), |point, window| point.window = Some(*window))
        .axis(
            Choices::of("keys", [("none", false), ("the key", true)]),
            |point, keyed| point.keyed = *keyed,
        )
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(move |point| {
            let built = windowed(case(&point.point), point.window, point.keyed, point.rows);
            let asked = question.on(point.engine.unwrap_or(Engine::Auto));
            // A cell that holds a call of `untold` is one that the walk may stop at.
            if holds_one_of(&built, untold) {
                asked.cannot_tell(|_| true).judge(built)
            } else {
                asked.judge(built)
            }
        })
}

#[test]
fn every_aggregate_over_every_class_is_what_polars_says_in_windows() {
    after_a_window(
        "window-aggregates",
        |grid| {
            grid.axis(axes::aggregates("method"), |point, entry| {
                point.point.entry = Some(entry);
            })
            .axis(window_classes(), |point, column| {
                point.point.column = Some(column.clone());
            })
        },
        group::aggregate_case,
        question(Engine::Auto).with_dtypes(),
        &UNTOLD_AGGREGATES,
    )
    .assert_agree(
        &of_a_group_by(group::aggregates_known())
            .chain([
                known_of_empty_windows(),
                known_a_get_of_an_empty_window(),
                known_an_argument_the_walk_cannot_tell(
                    Pattern::new().one_of("method", UNTOLD_AGGREGATES),
                ),
            ])
            .collect::<Vec<_>>(),
        1_000,
    );
}

#[test]
fn what_does_not_aggregate_is_what_polars_says_in_windows() {
    after_a_window(
        "window-lists",
        |grid| {
            grid.axis(window_classes(), |point, column| {
                point.point.column = Some(column.clone());
            })
            .axis(group::listed_forms(), |point, then| {
                point.point.then = Some(then.clone());
            })
        },
        group::listed_case,
        question(Engine::Auto).with_dtypes(),
        &UNTOLD_LISTED,
    )
    .assert_agree(
        &of_a_group_by(group::listed_known())
            .chain([
                super::interpolate::known_of_a_refused_array(
                    "class",
                    &Pattern::new().one_of(
                        "then",
                        [
                            "Expr.interpolate",
                            "Expr.first, Expr.interpolate",
                            "Expr.interpolate, Expr.first",
                        ],
                    ),
                ),
                known_of_empty_windows(),
                known_an_argument_the_walk_cannot_tell(
                    Pattern::new().has_one_of("then", UNTOLD_LISTED),
                ),
                known_a_receiver_the_walk_cannot_tell(
                    Pattern::new().has_one_of("then", UNTOLD_LISTED),
                ),
            ])
            .collect::<Vec<_>>(),
        1_000,
    );
}

#[test]
fn a_having_predicate_of_every_class_is_what_polars_says_in_windows() {
    after_a_window(
        "window-having",
        |grid| {
            grid.axis(window_classes(), |point, column| {
                point.point.column = Some(column.clone());
            })
            .axis(group::predicates(), |point, predicate| {
                point.point.predicate = Some(predicate.clone());
                point.point.count = 1;
            })
            .axis(Choices::of("predicates", [("one", ())]), |_, ()| {})
        },
        group::predicate_case,
        question(Engine::Auto),
        &UNTOLD_IN_PREDICATES,
    )
    .assert_agree(
        &of_a_group_by(group::predicates_known())
            .chain([
                known_of_empty_windows(),
                known_an_interpolated_boolean_literal(),
                super::interpolate::known_of_a_refused_array(
                    "class",
                    &Pattern::new().one_of(
                        "predicate",
                        [
                            "the first, Expr.interpolate",
                            "the values, Expr.interpolate",
                        ],
                    ),
                ),
                known_an_argument_the_walk_cannot_tell(
                    Pattern::new().has_one_of("predicate", UNTOLD_IN_PREDICATES),
                ),
                known_an_ending_the_walk_cannot_tell(
                    Pattern::new().has_one_of("predicate", UNTOLD_IN_PREDICATES),
                ),
                known_an_ending_the_walk_cannot_tell(Pattern::new().one_of(
                    "predicate",
                    [
                        "a condition that gives the first",
                        "a condition that gives a null of dates",
                        "a condition of nulls of lists, with an otherwise",
                    ],
                )),
                Known::new(
                    Kind::WalkRefusesOnly,
                    Pattern::new()
                        .one_of("class", ["Null", "Array(Null, 2)"])
                        .one_of(
                            "predicate",
                            [
                                "the values, Expr.arr.explode",
                                "the values, Expr.interpolate",
                            ],
                        ),
                    "the values of a window of a `Null` column are a `List(Null)`, which the \
                     in-memory engine, and the streaming engine with a key, cast to `Boolean` \
                     without an error; the walk refuses them as the values of a group",
                )
                .saying("rule having-gives-one-value"),
            ])
            .collect::<Vec<_>>(),
        1_000,
    );
}

/// A finishing call, after a `having` where `having` says so.
#[derive(Default)]
struct Finished {
    shortcut: group::Shortcut,
    having: bool,
}

fn finished_case(point: &Finished) -> Result<Case, String> {
    let case = group::shortcut_case(&point.shortcut)?;
    if !point.having {
        return Ok(case);
    }
    let mut written: Value = serde_json::from_str(&case.document.write())
        .map_err(|error| format!("not a document: {error}"))?;
    let having = call(
        "LazyGroupBy.having",
        json!({ "predicates": many(vec![dageist_polars_fuzz::doc::expression_from(
            call("polars.len", json!({})),
            vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
        )]) }),
    );
    written["steps"][0]["methods"]
        .as_array_mut()
        .ok_or("no methods")?
        .insert(0, having);
    Case::of_document(&written.to_string(), case.working, case.connections)
}

#[test]
fn every_finishing_call_over_every_class_is_what_polars_says_in_windows() {
    after_a_window(
        "window-finishing",
        |grid| {
            grid.axis(group::shortcuts(), |point, (entry, given)| {
                point.point.shortcut.entry = Some(entry);
                point.point.shortcut.arguments = given.clone();
            })
            .axis(window_classes(), |point, column| {
                point.point.shortcut.column = Some(column.clone());
            })
            .axis(
                Choices::of("having", [("none", false), ("len() > 1", true)]),
                |point, having| point.point.having = *having,
            )
            .axis(Choices::of("grouped by", [("n", ())]), |_, ()| {})
            .axis(rows_shaped(), |point, rows| point.rows = *rows)
        },
        finished_case,
        question(Engine::Auto),
        &[],
    )
    .assert_agree(
        &of_a_group_by(group::shortcuts_known())
            .chain([Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .contains_one_of("shortcut", ["LazyGroupBy.head ", "LazyGroupBy.tail "]),
                "Polars fails on `head` and `tail` after a window grouping on a table with rows: \
                 they explode every column that is no key, the index column among them (Polars bug \
                 candidate, #292)",
            )
            .saying("`explode` operation not supported")])
            .collect::<Vec<_>>(),
        1_000,
    );
}

/// The values of the connected list `items` of a key.
fn connected_items() -> Series {
    Series::new("items".into(), [1_i64, 2])
}

/// The words of the case that [`held_where_a_key_is_not_checked`] holds back for a key of another
/// number of values than the rows, which its plan does not check.
const AN_UNCHECKED_KEY: &str = "a key gives another number of values than the table has rows, and \
                                the plan of the grouping does not check it";

/// The words of the case that [`held_where_a_key_is_not_checked`] holds back for a plan that
/// panics where its keys alone plan, as a check that declares a dtype Polars refuses would.
const A_PANIC_OF_THE_PLAN: &str = "the plan of the grouping panics where no key of it alone does";

/// Holds back `built` for the reason that [`held_back_for`] gives, with the plan of the case as
/// `planned` writes it, which in a grid is [`plan_written`]. The grouping of a window takes
/// the rows of the table in the order of the keys without a check of their number
/// (`group_by_rolling.rs` of `polars-mem-engine`), so that a longer key can make Polars read
/// outside the table and end the process of the run: such a case is not asked unless its plan
/// checks each key. No line names a case that is held back, so that it fails the grid.
fn held_where_a_key_is_not_checked(
    built: Result<Case, String>,
    planned: impl Fn(&Case) -> Plan,
) -> Result<Case, String> {
    built.and_then(|case| {
        let alone = keys_alone(&case)?;
        match held_back_for(&alone, &planned(&case)) {
            Some(reason) => Err(reason.to_owned()),
            None => Ok(case),
        }
    })
}

/// What the keys of a case give where each is selected alone, without a check.
#[derive(Debug, Default, PartialEq, Eq)]
struct Alone {
    /// The columns that the keys give together.
    columns: usize,
    /// Whether a key gives another number of values than the table has rows.
    another_length: bool,
    /// Whether Polars panics where it plans a key.
    planning_panics: bool,
}

/// The plan of a case, as Polars writes it.
enum Plan {
    Written(String),
    /// Polars refuses the plan, so that no row is read.
    Refused,
    Panicked,
}

/// Why a case whose keys give `alone` and whose plan is `plan` is held back, if it is: its plan
/// panics where no key alone does, or a key gives another number of values than the rows and the
/// plan checks fewer columns than the keys give.
fn held_back_for(alone: &Alone, plan: &Plan) -> Option<&'static str> {
    match plan {
        Plan::Written(plan) => (alone.another_length
            && plan.matches(KEY_CHECK).count() < alone.columns)
            .then_some(AN_UNCHECKED_KEY),
        Plan::Panicked => (!alone.planning_panics).then_some(A_PANIC_OF_THE_PLAN),
        Plan::Refused => None,
    }
}

/// The keys of the window grouping of `case`, as its document writes them.
fn keys_written(case: &Case) -> Result<Vec<Value>, String> {
    let written: Value = serde_json::from_str(&case.document.write())
        .map_err(|error| format!("not a document: {error}"))?;
    let keys = written["steps"][0]["call"]["arguments"]["group_by"]["list"]
        .as_array()
        .ok_or("the guard of a key finds no list of keys in the case")?;
    Ok(keys.clone())
}

/// What the keys of `case` give where each is selected alone. A key that Polars refuses or panics
/// on in the select gives no column. A case with no list of keys is an error, which fails the
/// grid, so that a change of the form of a document shows there.
fn keys_alone(case: &Case) -> Result<Alone, String> {
    let rows = case.working.height();
    let literals = |name: &str| (name == "items").then(|| lit(connected_items()));
    let mut alone = Alone::default();
    for key in keys_written(case)? {
        let selected = Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![key]) }),
            case.working.clone(),
            Connections::new().list("items", connected_items()),
        )?;
        let step = &selected.document.steps()[0];
        let connected = Connected::new(&|_| None, &literals);
        let planned = panics::watch(|| ask::schema_of(step, 0, &selected.working, connected));
        alone.planning_panics |= planned.is_err();
        let collected =
            panics::watch(|| ask::collect(step, 0, &selected.working, connected, rows + 1));
        if let Ok(Ok(frame)) = collected {
            alone.columns += frame.width();
            alone.another_length |= frame.width() > 0 && frame.height() != rows;
        }
    }
    Ok(alone)
}

/// The plan of `case`, written without executing it.
fn plan_written(case: &Case) -> Plan {
    let literals = |name: &str| (name == "items").then(|| lit(connected_items()));
    let written = panics::watch(|| {
        let connected = Connected::new(&|_| None, &literals);
        ask::plan_of_step(&case.document.steps()[0], &case.working, connected)
            .and_then(|plan| plan.describe_plan().map_err(|error| error.to_string()))
    });
    match written {
        Ok(Ok(plan)) => Plan::Written(plan),
        Ok(Err(_)) => Plan::Refused,
        Err(_) => Plan::Panicked,
    }
}

#[test]
fn the_guard_of_a_key_holds_back_a_key_that_no_check_reads_and_a_panic_of_the_plan() {
    let alone = |columns, another_length, planning_panics| Alone {
        columns,
        another_length,
        planning_panics,
    };
    let checked = |keys: usize| Plan::Written(format!("BY [{}]", KEY_CHECK.repeat(keys)));
    let longer = alone(2, true, false);
    assert_eq!(held_back_for(&longer, &checked(0)), Some(AN_UNCHECKED_KEY));
    assert_eq!(held_back_for(&longer, &checked(1)), Some(AN_UNCHECKED_KEY));
    assert_eq!(held_back_for(&longer, &checked(2)), None);
    assert_eq!(held_back_for(&alone(2, false, false), &checked(0)), None);
    assert_eq!(held_back_for(&longer, &Plan::Refused), None);
    let right = alone(1, false, false);
    assert_eq!(
        held_back_for(&right, &Plan::Panicked),
        Some(A_PANIC_OF_THE_PLAN)
    );
    assert_eq!(held_back_for(&alone(1, false, true), &Plan::Panicked), None);
}

#[test]
fn the_guard_of_a_key_gives_back_a_case_only_where_its_plan_checks_each_key() {
    // Four values of three rows. The guard plans the case and reads no row of it.
    let longer = || {
        let held = table(Series::new("i".into(), [0_i64, 1, 2]))?;
        let head = |count| call("Expr.head", json!({ "n": integer_literal(count) }));
        let other = json!({ "other": column_then("v", vec![head(1)]) });
        let key = column_then("v", vec![head(3), call("Expr.append", other)]);
        Case::of_windows(
            "LazyFrame.rolling",
            arguments(json!({ "period": duration("2i") }), vec![key]),
            vec![agg(vec![aliased("v", "total")])],
            shaped(&held, TableRows::AsTheyAre),
            Connections::new(),
        )
    };
    let guarded =
        |planned: fn(&Case) -> Plan| held_where_a_key_is_not_checked(longer(), planned).map(drop);
    let unchecked: fn(&Case) -> Plan = |_| Plan::Written("BY [col(\"v\")]".to_owned());
    let checked: fn(&Case) -> Plan = |_| Plan::Written(KEY_CHECK.to_owned());
    assert_eq!(guarded(unchecked), Err(AN_UNCHECKED_KEY.to_owned()));
    assert_eq!(guarded(checked), Ok(()));
    // The plan that the product builds checks the key.
    assert_eq!(guarded(plan_written), Ok(()));
}

#[test]
fn the_guard_of_a_key_reads_each_key_alone_and_the_checks_that_a_plan_writes() {
    let case_of = |rows: TableRows, keys: Vec<Value>| {
        let held = table(Series::new("i".into(), [0_i64, 1, 2]))?;
        Case::of_windows(
            "LazyFrame.rolling",
            arguments(json!({ "period": duration("2i") }), keys),
            vec![agg(vec![aliased("v", "total")])],
            shaped(&held, rows),
            Connections::new(),
        )
    };
    let read = |rows, keys| {
        keys_alone(&case_of(rows, keys)?).map(|alone| (alone.columns, alone.another_length))
    };
    let head = |count| {
        let n = json!({ "n": integer_literal(count) });
        column_then("v", vec![call("Expr.head", n)])
    };
    let appended = |count| {
        let other = json!({ "other": head(1) });
        let methods = vec![
            call("Expr.head", json!({ "n": integer_literal(count) })),
            call("Expr.append", other),
        ];
        column_then("v", methods)
    };
    let both = root("polars.col", json!({ "name": { "columns": ["g", "v"] } }));
    let three = TableRows::AsTheyAre;
    // Four values of three rows, alone and beside a key of each row; two values of three rows.
    assert_eq!(read(three, vec![appended(3)]), Ok((1, true)));
    assert_eq!(read(three, vec![column("g"), appended(3)]), Ok((2, true)));
    assert_eq!(read(three, vec![head(2)]), Ok((1, true)));
    // Three values of three rows, in one column and in two.
    assert_eq!(read(three, vec![appended(2)]), Ok((1, false)));
    assert_eq!(read(three, vec![both.clone()]), Ok((2, false)));
    // One value of no rows, and no value of none.
    let scalar = Written::Integer(1).expression(None);
    assert_eq!(read(TableRows::None, vec![scalar]), Ok((1, true)));
    assert_eq!(read(TableRows::None, vec![column("v")]), Ok((1, false)));
    // The select refuses a column that the table lacks.
    assert_eq!(read(three, vec![column("absent")]), Ok((0, false)));
    // A case of no keys holds no list where the guard reads the keys.
    let no_keys = "the guard of a key finds no list of keys in the case";
    assert_eq!(read(three, Vec::new()), Err(no_keys.to_owned()));
    // The plan of a case writes a check for each column that its keys give.
    let named = column_then(
        "v",
        vec![
            call("Expr.head", json!({ "n": integer_literal(2) })),
            call("Expr.alias", json!({ "name": { "string": "k" } })),
        ],
    );
    for (keys, columns) in [(vec![appended(3)], 1), (vec![both, named], 3)] {
        let written = case_of(three, keys).map(|case| match plan_written(&case) {
            Plan::Written(plan) => Some(plan.matches(KEY_CHECK).count()),
            Plan::Refused | Plan::Panicked => None,
        });
        assert_eq!(written, Ok(Some(columns)));
    }
}

/// The line of the keys that the walk allows as one value for each row, as a function gives the
/// number of rows to it whatever its inputs give, and that the check of the engine refuses.
fn known_a_key_the_check_refuses(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "the walk takes a function of a counted number of values for one value for each row, so it \
         allows the key, and the check of the engine refuses it where it executes the key (#673)",
    )
    .saying(A_KEY_OF_ANOTHER_LENGTH)
}

/// The words of the refusal of the check of a key.
const A_KEY_OF_ANOTHER_LENGTH: &str = "where the table has";

/// The line of the keys named by `pattern`, which give a scalar or a counted number of values.
fn known_a_key_not_of_each_row(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "Polars does not broadcast a key beside the index, and the engine's check \
        passes a counted key that gives as many values as the table has rows, such \
        as none on a table with no rows: Polars takes it, and the walk refuses a \
        counted key whatever the rows (#292)",
    )
    .saying("rule window-key-gives-each-row-a-value")
}

// ---------------------------------------------------------------------------
// The keys beside the index

/// The forms of a key beside the index that give a scalar or a counted number of values, and not
/// one value for each row.
const KEYS_NOT_OF_EACH_ROW: [&str; 34] = [
    "Expr.all",
    "Expr.append",
    "Expr.approx_n_unique",
    "Expr.approx_quantile",
    "Expr.arg_max",
    "Expr.arg_true",
    "Expr.arg_true and n, two keys",
    "Expr.arg_unique",
    "Expr.arg_unique and n, two keys",
    "Expr.arr.explode",
    "Expr.arr.explode and n, two keys",
    "Expr.bitwise_and",
    "Expr.dot",
    "Expr.entropy",
    "Expr.explode",
    "Expr.explode and n, two keys",
    "Expr.first",
    "Expr.has_nulls",
    "Expr.hist",
    "Expr.implode",
    "Expr.is_empty",
    "Expr.kurtosis",
    "Expr.lower_bound",
    "Expr.mean",
    "Expr.null_count",
    "Expr.product",
    "Expr.std",
    "Expr.str.join",
    "Expr.sum",
    "filter(n > 1)",
    "head(1)",
    "head(2)",
    "head(2) and n, two keys",
    "literal",
];

#[test]
fn every_form_of_a_key_beside_the_index_is_what_polars_says() {
    Grid::<Windowed<group::Key>>::new("window-grouping-keys")
        .axis(window_classes(), |point, column| {
            point.point.column = Some(column.clone());
        })
        .axis(group::key_forms(), |point, form| {
            point.point.form = Some(form.clone());
        })
        .axis(rows_shaped(), |point, rows| point.rows = *rows)
        .axis(windows_of_a_key(), |point, window| {
            point.window = Some(*window);
        })
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let built = windowed(
                group::key_case(&point.point),
                point.window,
                true,
                point.rows,
            );
            let built = held_where_a_key_is_not_checked(built, plan_written);
            let asked = question(point.engine.unwrap_or(Engine::Auto));
            if holds_one_of(&built, &UNTOLD_IN_KEYS) {
                asked.cannot_tell(|_| true).judge(built)
            } else {
                asked.judge(built)
            }
        })
        .assert_agree(
            &of_a_group_by(group::keys_known())
                .chain([
                    super::interpolate::known_of_a_refused_array(
                        "class",
                        &Pattern::new().one_of(
                            "form",
                            ["Expr.interpolate", "Expr.interpolate and n, two keys"],
                        ),
                    ),
                    known_a_key_not_of_each_row(
                        Pattern::new().one_of("form", KEYS_NOT_OF_EACH_ROW),
                    ),
                    known_an_argument_the_walk_cannot_tell(Pattern::new().one_of(
                        "form",
                        UNTOLD_IN_KEYS.iter().flat_map(|entry| {
                            [(*entry).to_owned(), format!("{entry} and n, two keys")]
                        }),
                    )),
                    Known::new(
                        Kind::WalkRefusesOnly,
                        Pattern::new().is("rows", "none"),
                        "Polars runs the key on no value of a table with no rows and gives no \
                         error, where the tables, or a rule of the dtype, refuse it for what it \
                         does with values: the data decide it",
                    )
                    .saying_one_of(&[
                        "tables of Polars at Execution",
                        "rule element-dtype-is-implemented",
                        "rule rolling-values-are-not-a-struct",
                        "rule struct-key-is-not-filled-with-a-number",
                    ]),
                ])
                .collect::<Vec<_>>(),
            1_000,
        );
}

// ---------------------------------------------------------------------------
// The roots of a key beside the index

/// A function of the catalogue as a key: each parameter it needs given a literal, and, with
/// `of_n`, each parameter of an expression the column `n` where it is no count, offset or share.
fn function_key(entry: &Entry, of_n: bool) -> Result<Value, String> {
    let mut arguments = serde_json::Map::new();
    for parameter in entry.parameters() {
        let counted = parameter.role().is_a_count()
            || parameter.name() == "offset"
            || parameter.role() == Role::Share;
        if of_n && !counted && matches!(parameter.kind(), ParameterKind::Expression(_)) {
            let n = column("n");
            let given = match parameter.shape() {
                Shape::Many => many(vec![n]),
                Shape::One | Shape::PerItem(_) => n,
            };
            arguments.insert(parameter.name().to_owned(), given);
        } else if parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler_of(entry, parameter, None)?,
            );
        }
    }
    Ok(doc::expression_from(
        call(entry.id().as_str(), Value::Object(arguments)),
        Vec::new(),
    ))
}

/// The keys whose root is a condition, of each shape that the values and the predicates of one
/// take.
fn condition_keys() -> [(&'static str, Value); 14] {
    let truth = || Written::Boolean(true).expression(None);
    let one = || integer_literal(1);
    let above_one = || {
        column_then(
            "n",
            vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
        )
    };
    let then = |predicate: Value, statement: Value, more: Vec<Value>| {
        let mut calls = vec![call("When.then", json!({ "statement": statement }))];
        calls.extend(more);
        doc::expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            calls,
        )
    };
    let otherwise = |statement: Value| call("Then.otherwise", json!({ "statement": statement }));
    let constrained = |to: Value| json!({ "pairs": [[{ "columns": ["n"] }, to]] });
    // The condition whose first predicate is the constraint that `n` equals `to`.
    let of_a_constraint = |to: Value, more: Vec<Value>| {
        let mut calls = vec![call("When.then", json!({ "statement": one() }))];
        calls.extend(more);
        doc::expression_from(
            call("polars.when", json!({ "constraints": constrained(to) })),
            calls,
        )
    };
    let added = |to: Value| {
        let mut key = to;
        if let Some(methods) = key["expression"]["methods"].as_array_mut() {
            methods.push(call(
                "Expr.add",
                json!({ "other": then(truth(), one(), Vec::new()) }),
            ));
        }
        key
    };
    [
        ("when(true).then(1)", then(truth(), one(), Vec::new())),
        ("when(true).then(n)", then(truth(), column("n"), Vec::new())),
        ("when(n > 1).then(1)", then(above_one(), one(), Vec::new())),
        (
            "when(n.sum() > 1).then(n.first())",
            then(
                column_then(
                    "n",
                    vec![
                        call("Expr.sum", json!({})),
                        call("Expr.gt", json!({ "other": integer_literal(1) })),
                    ],
                ),
                column_then("n", vec![call("Expr.first", json!({}))]),
                Vec::new(),
            ),
        ),
        (
            "when(true).then(1).when(true).then(2)",
            then(
                truth(),
                one(),
                vec![
                    call("Then.when", json!({ "predicates": many(vec![truth()]) })),
                    call(
                        "ChainedWhen.then",
                        json!({ "statement": integer_literal(2) }),
                    ),
                ],
            ),
        ),
        ("when(n=1).then(1)", of_a_constraint(one(), Vec::new())),
        (
            "when(n=n).then(1).otherwise(1)",
            of_a_constraint(column("n"), vec![otherwise(one())]),
        ),
        (
            "when(true).then(1).when(n=n).then(2)",
            then(
                truth(),
                one(),
                vec![
                    call(
                        "Then.when",
                        json!({ "constraints": constrained(column("n")) }),
                    ),
                    call(
                        "ChainedWhen.then",
                        json!({ "statement": integer_literal(2) }),
                    ),
                ],
            ),
        ),
        (
            "when(true).then(1).otherwise(2)",
            then(truth(), one(), vec![otherwise(integer_literal(2))]),
        ),
        (
            "when(true).then(1).otherwise(n)",
            then(truth(), one(), vec![otherwise(column("n"))]),
        ),
        (
            "when(n > 1).then(1).otherwise(1)",
            then(above_one(), one(), vec![otherwise(one())]),
        ),
        (
            "when(true).then(struct a).otherwise(struct b)",
            then(truth(), struct_of("a"), vec![otherwise(struct_of("b"))]),
        ),
        (
            "lit(1) + when(true).then(1)",
            added(doc::expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                Vec::new(),
            )),
        ),
        ("n + when(true).then(1)", added(column("n"))),
    ]
}

/// The struct of one field `name`, made of a literal.
fn struct_of(name: &str) -> Value {
    let value = doc::expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![call("Expr.alias", json!({ "name": { "string": name } }))],
    );
    root("polars.struct", json!({ "exprs": many(vec![value]) }))
}

/// The keys over the column `name`, of a dtype the walk has no class for, that go on from its
/// first value: with the column, which has a value for each row, and with what is one value; and
/// a key that shifts `n` by a condition on the first value.
fn keys_after_a_first_value(name: &str) -> [(&'static str, Value); 8] {
    let columns = json!({ "columns": [name] });
    let first = |then: Vec<Value>| {
        doc::expression_from(
            call(
                "polars.first",
                json!({ "columns": many(vec![columns.clone()]) }),
            ),
            then,
        )
    };
    let with = |method: &str, parameter: &str, given: Value| {
        first(vec![call(method, json!({ parameter: given }))])
    };
    let n_less_n = column_then("n", vec![call("Expr.sub", json!({ "other": column("n") }))]);
    let by = doc::expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_then(
                name,
                vec![call("Expr.first", json!({})), call("Expr.is_null", json!({}))],
            )]) }),
        ),
        vec![call(
            "When.then",
            json!({ "statement": integer_literal(0) }),
        )],
    );
    [
        (
            "first() == the column",
            with("Expr.eq", "other", column(name)),
        ),
        (
            "the column == first()",
            column_then(
                name,
                vec![call("Expr.eq", json!({ "other": first(Vec::new()) }))],
            ),
        ),
        (
            "first() == the first value",
            with(
                "Expr.eq",
                "other",
                column_then(name, vec![call("Expr.first", json!({}))]),
            ),
        ),
        (
            "first().over(n)",
            with("Expr.over", "partition_by", many(vec![column("n")])),
        ),
        (
            "first().repeat_by(n)",
            with("Expr.repeat_by", "by", column("n")),
        ),
        (
            "first().gather(n - n)",
            with("Expr.gather", "indices", n_less_n),
        ),
        (
            "first().sort_by(n)",
            with("Expr.sort_by", "by", many(vec![column("n")])),
        ),
        (
            "n.shift(when(first().is_null()).then(0))",
            column_then("n", vec![call("Expr.shift", json!({ "n": by }))]),
        ),
    ]
}

/// The keys over the column `name`, of a dtype the walk has no class for, in which a rule would
/// read a length or a count that the walk does not have: a condition on the column that is the key
/// of `ewm_mean_by`, a part of that key and a part of the values it follows, a fill made of the
/// column's first value, and a `format` of the column and one value of `n`, in which the function
/// alone is given such a value.
fn keys_a_count_rule_reads(name: &str) -> [(&'static str, Value); 5] {
    let string = &World::get().column("String").name;
    let first_of = |column: &str, more: Vec<Value>| {
        let mut calls = vec![call("Expr.first", json!({}))];
        calls.extend(more);
        column_then(column, calls)
    };
    let condition = || {
        doc::expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_then(
                    name,
                    vec![call("Expr.is_not_null", json!({}))],
                )]) }),
            ),
            vec![call(
                "When.then",
                json!({ "statement": first_of("i", Vec::new()) }),
            )],
        )
    };
    let weighted = |by: Value| {
        call(
            "Expr.ewm_mean_by",
            json!({ "by": by, "half_life": duration("2i") }),
        )
    };
    let added = || call("Expr.add", json!({ "other": condition() }));
    let fill = doc::expression_from(
        call(
            "polars.format",
            json!({ "f_string": { "string": "{}" }, "args": many(vec![first_of(
                string,
                vec![call("Expr.eq", json!({ "other": root(
                    "polars.first",
                    json!({ "columns": many(vec![json!({ "columns": [name] })]) }),
                ) }))],
            )]) }),
        ),
        Vec::new(),
    );
    [
        (
            "n.ewm_mean_by(when(is_not_null()).then(i.first()))",
            column_then("n", vec![weighted(condition())]),
        ),
        (
            "n.ewm_mean_by(i.first() + when(is_not_null()).then(i.first()))",
            column_then("n", vec![weighted(first_of("i", vec![added()]))]),
        ),
        (
            "(n.first() + when(is_not_null()).then(i.first())).ewm_mean_by(i)",
            column_then(
                "n",
                vec![
                    call("Expr.first", json!({})),
                    added(),
                    weighted(column("i")),
                ],
            ),
        ),
        (
            "String.shift(1, fill_value=format(String.first() == first()))",
            column_then(
                string,
                vec![call(
                    "Expr.shift",
                    json!({ "n": integer_literal(1), "fill_value": fill }),
                )],
            ),
        ),
        (
            "format(the column, n.head(1))",
            root(
                "polars.format",
                json!({
                    "f_string": { "string": "{}{}" },
                    "args": many(vec![column(name), one_of_n()]),
                }),
            ),
        ),
    ]
}

/// The first value of `n`, which `head` counts.
fn one_of_n() -> Value {
    column_then(
        "n",
        vec![call("Expr.head", json!({ "n": integer_literal(1) }))],
    )
}

/// The keys with a constraint that the column `name`, of a dtype the walk has no class for,
/// equals a string: a condition that begins with it, one that takes it after one `then` and after
/// two, and a `filter` of `n`.
fn keys_of_a_constraint(name: &str) -> [(&'static str, Value); 4] {
    let constraints = || {
        let mut held = serde_json::Map::new();
        held.insert(
            "constraints".to_owned(),
            json!({ "pairs": [[
                { "columns": [name] },
                Written::String("1".to_owned()).expression(None),
            ]] }),
        );
        Value::Object(held)
    };
    let truth = || json!({ "predicates": many(vec![Written::Boolean(true).expression(None)]) });
    let then = |statement: Value| call("When.then", json!({ "statement": statement }));
    let chained_then =
        |statement: Value| call("ChainedWhen.then", json!({ "statement": statement }));
    let first = || column_then("n", vec![call("Expr.first", json!({}))]);
    let when =
        |given: Value, calls: Vec<Value>| doc::expression_from(call("polars.when", given), calls);
    [
        (
            "when(the column == '1').then(n.head(1))",
            when(constraints(), vec![then(one_of_n())]),
        ),
        (
            "when(true).then(n.first()).when(the column == '1').then(n.head(1))",
            when(
                truth(),
                vec![
                    then(first()),
                    call("Then.when", constraints()),
                    chained_then(one_of_n()),
                ],
            ),
        ),
        (
            "when(true).then(n.first()).when(true).then(n.first()).when(the column == '1')\
             .then(n.head(1))",
            when(
                truth(),
                vec![
                    then(first()),
                    call("Then.when", truth()),
                    chained_then(first()),
                    call("ChainedThen.when", constraints()),
                    chained_then(one_of_n()),
                ],
            ),
        ),
        (
            "n.filter(the column == '1')",
            column_then("n", vec![call("Expr.filter", constraints())]),
        ),
    ]
}

/// The conditions of one predicate and one value over the column `name`, of a dtype the walk has
/// no class for: the column in the predicate, in the value and in both, with and without
/// `otherwise`, and the first value of the column, which is a scalar.
fn unclassed_conditions(name: &str) -> [(&'static str, Value); 4] {
    let truth = || Written::Boolean(true).expression(None);
    let one = || integer_literal(1);
    let null = |then: Vec<Value>| {
        let mut calls = then;
        calls.push(call("Expr.is_null", json!({})));
        column_then(name, calls)
    };
    let when = |predicate: Value, statement: Value, more: Vec<Value>| {
        let mut calls = vec![call("When.then", json!({ "statement": statement }))];
        calls.extend(more);
        doc::expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            calls,
        )
    };
    let otherwise = |statement: Value| call("Then.otherwise", json!({ "statement": statement }));
    [
        (
            "when(is_null()).then(1)",
            when(null(Vec::new()), one(), Vec::new()),
        ),
        (
            "when(true).then(the column)",
            when(truth(), column(name), Vec::new()),
        ),
        (
            "when(true).then(the column).otherwise(the column)",
            when(truth(), column(name), vec![otherwise(column(name))]),
        ),
        (
            "when(first().is_null()).then(1)",
            when(null(vec![call("Expr.first", json!({}))]), one(), Vec::new()),
        ),
    ]
}

/// The keys over the column `name`, of a dtype the walk has no class for, whose number of values a
/// call of the catalogue decides whatever the dtype: the call itself, a call after it that keeps
/// the number, and a function or a condition that is given it.
fn keys_of_a_count(name: &str) -> [(&'static str, Value); 6] {
    let appended = || {
        column_then(
            name,
            vec![call("Expr.append", json!({ "other": column(name) }))],
        )
    };
    let two = || {
        column_then(
            name,
            vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
        )
    };
    let then = |statement: Value| {
        doc::expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![Written::Boolean(true).expression(None)]) }),
            ),
            vec![call("When.then", json!({ "statement": statement }))],
        )
    };
    let counted = column_then(name, vec![call("Expr.len", json!({}))]);
    [
        ("the column.append(the column)", appended()),
        ("the column.head(2).shift(1)", {
            let mut key = two();
            if let Some(methods) = key["expression"]["methods"].as_array_mut() {
                methods.push(call("Expr.shift", json!({})));
            }
            key
        }),
        (
            "format(the column.append(the column))",
            root(
                "polars.format",
                json!({ "f_string": { "string": "{}" }, "args": many(vec![appended()]) }),
            ),
        ),
        ("when(true).then(the column.head(2))", then(two())),
        (
            "coalesce(the column.append(the column))",
            root("polars.coalesce", json!({ "exprs": appended() })),
        ),
        (
            "int_range(0, the column.len())",
            root(
                "polars.int_range",
                json!({ "start": integer_literal(0), "end": counted }),
            ),
        ),
    ]
}

/// The shapes of [`keys_of_a_count`], which the walk leaves to the engine.
const COUNTED: [&str; 6] = [
    "the column.append(the column)",
    "the column.head(2).shift(1)",
    "format(the column.append(the column))",
    "when(true).then(the column.head(2))",
    "coalesce(the column.append(the column))",
    "int_range(0, the column.len())",
];

/// The keys in which a function is given a counted number of values of a column of a known dtype,
/// which the walk takes for one value for each row.
fn keys_through_a_function() -> [(&'static str, Value); 3] {
    let n = |method: &str, arguments: Value| column_then("n", vec![call(method, arguments)]);
    let coalesced = |given: Value| root("polars.coalesce", json!({ "exprs": given }));
    [
        (
            "coalesce(n.append(n))",
            coalesced(n("Expr.append", json!({ "other": column("n") }))),
        ),
        (
            "coalesce(n.head(2))",
            coalesced(n("Expr.head", json!({ "n": integer_literal(2) }))),
        ),
        (
            "coalesce(int_range(0, 4))",
            coalesced(root(
                "polars.int_range",
                json!({ "start": integer_literal(0), "end": integer_literal(4) }),
            )),
        ),
    ]
}

/// The shapes of [`keys_through_a_function`].
const THROUGH_A_FUNCTION: [&str; 3] = [
    "coalesce(n.append(n))",
    "coalesce(n.head(2))",
    "coalesce(int_range(0, 4))",
];

/// The keys over a column of a dtype without a class, by their shape, that the walk leaves to
/// Polars for what goes on from a receiver it has no class for.
const UNTOLD_RECEIVERS: [&str; 9] = [
    "first() == the column",
    "first() == the first value",
    "the column == first()",
    "first().over(n)",
    "first().repeat_by(n)",
    "first().gather(n - n)",
    "when(is_null()).then(1)",
    "when(first().is_null()).then(1)",
    "n.shift(when(first().is_null()).then(0))",
];

/// The keys over a column of a dtype without a class, by their shape, in which a rule would read a
/// length or a count that the walk does not have, which the walk leaves to Polars.
const UNTOLD_LENGTHS: [&str; 5] = [
    "n.ewm_mean_by(when(is_not_null()).then(i.first()))",
    "n.ewm_mean_by(i.first() + when(is_not_null()).then(i.first()))",
    "(n.first() + when(is_not_null()).then(i.first())).ewm_mean_by(i)",
    "String.shift(1, fill_value=format(String.first() == first()))",
    "format(the column, n.head(1))",
];

/// Those that it leaves for an argument of such a dtype.
const UNTOLD_ARGUMENTS: [&str; 2] = [
    "when(true).then(the column)",
    "when(true).then(the column).otherwise(the column)",
];

/// The keys over a column of a dtype without a class, by their shape, that the walk leaves to
/// Polars for a constraint on the column.
const UNTOLD_CONSTRAINTS: [&str; 3] = [
    "when(the column == '1').then(n.head(1))",
    "when(true).then(n.first()).when(the column == '1').then(n.head(1))",
    "when(true).then(n.first()).when(true).then(n.first()).when(the column == '1').then(n.head(1))",
];

/// The key whose `filter` holds a constraint, which the walk refuses.
const A_FILTER_OF_A_CONSTRAINT: [&str; 1] = ["n.filter(the column == '1')"];

/// The labels of the root keys of `shapes` over each such column.
fn over_each_unclassed(shapes: &[&str]) -> Vec<String> {
    shapes
        .iter()
        .flat_map(|shape| {
            ["Enum", "Categorical"].map(|label| format!("{shape} of a {label} column"))
        })
        .collect()
}

/// The labels of the root keys of `shapes` over the column of `Binary`, which the walk judges by
/// its class.
fn over_binary(shapes: &[&str]) -> Vec<String> {
    shapes
        .iter()
        .map(|shape| format!("{shape} of a Binary column"))
        .collect()
}

/// The key that the walk leaves to Polars and Polars refuses on every table, so that no line
/// names its cells.
const UNTOLD_AND_REFUSED: [&str; 1] = ["first().sort_by(n)"];

/// The key of a condition whose values are structs of other fields, which the walk leaves to
/// Polars.
const UNTOLD_STRUCTS: &str = "when(true).then(struct a).otherwise(struct b)";

/// The key of a column by its place, which the walk leaves to Polars.
const UNTOLD_PLACE: &str = "polars.nth of literals";

/// Each key with whether the walk may stop at it.
fn root_keys() -> Choices<(Value, bool)> {
    let mut untold = over_each_unclassed(&UNTOLD_RECEIVERS);
    untold.extend(over_each_unclassed(&UNTOLD_ARGUMENTS));
    untold.extend(over_each_unclassed(&UNTOLD_AND_REFUSED));
    untold.extend(over_each_unclassed(&UNTOLD_LENGTHS));
    untold.extend(over_each_unclassed(&UNTOLD_CONSTRAINTS));
    untold.extend(over_each_unclassed(&COUNTED));
    untold.extend([UNTOLD_PLACE, UNTOLD_STRUCTS].map(str::to_owned));
    let held = move |label: &str, key: Value| (key, untold.iter().any(|held| held == label));
    let mut axis = Choices::new("root");
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Function)
    {
        for (label, of_n) in [("literals", false), ("the column n", true)] {
            let takes_expressions = entry
                .parameters()
                .iter()
                .any(|parameter| matches!(parameter.kind(), ParameterKind::Expression(_)));
            if of_n && !takes_expressions {
                continue;
            }
            let label = format!("{} of {label}", entry.id().as_str());
            match function_key(entry, of_n) {
                Ok(key) => {
                    let held = held(&label, key);
                    axis = axis.with(label, held);
                }
                Err(why) => axis = axis.leave_out(label, why),
            }
        }
    }
    for (label, key) in condition_keys()
        .into_iter()
        .chain(keys_through_a_function())
    {
        axis = axis.with(label, held(label, key));
    }
    for label in ["Binary", "Enum", "Categorical"] {
        let name = &World::get().column(label).name;
        for (shape, key) in unclassed_conditions(name)
            .into_iter()
            .chain(keys_after_a_first_value(name))
            .chain(keys_a_count_rule_reads(name))
            .chain(keys_of_a_constraint(name))
            .chain(keys_of_a_count(name))
        {
            let labelled = format!("{shape} of a {label} column");
            let held = held(&labelled, key);
            axis = axis.with(labelled, held);
        }
    }
    let list = doc::expression_from(json!({ "input": "items" }), Vec::new());
    axis.with("a connected list", held("a connected list", list))
}

#[derive(Default)]
struct Rooted {
    key: Option<Value>,
    /// Whether the walk may stop at the key.
    untold: bool,
    window: Option<Window>,
    rows: TableRows,
    engine: Option<Engine>,
}

fn rooted_case(point: &Rooted) -> Result<Case, String> {
    let key = point.key.clone().ok_or("no key")?;
    let window = point.window.ok_or("no window")?;
    let mut table = table(of_dtype(&[Some(0), Some(1), Some(3)], &DataType::Int64)?)?;
    table
        .with_column(Series::new("n".into(), [1_i64, 2, 3]).into())
        .map_err(|error| error.to_string())?;
    for label in ["Binary", "Enum", "Categorical"] {
        let held = World::get()
            .frame()
            .column(&World::get().column(label).name)
            .map_err(|error| error.to_string())?;
        table
            .with_column(held.clone())
            .map_err(|error| error.to_string())?;
    }
    // The key that reads a column of strings reads it beside the others.
    let string = &World::get().column("String").name;
    if key.to_string().contains(&format!("\"{string}\"")) {
        let held = World::get()
            .frame()
            .column(string)
            .map_err(|error| error.to_string())?;
        table
            .with_column(held.clone())
            .map_err(|error| error.to_string())?;
    }
    let connections = if key["expression"]["root"]["input"] == "items" {
        Connections::new().list("items", connected_items())
    } else {
        Connections::new()
    };
    Case::of_windows(
        window.entry,
        arguments((window.given)(), vec![key]),
        vec![agg(vec![column("v")])],
        shaped(&table, point.rows),
        connections,
    )
}

/// The roots of a key beside the index that give a scalar or a counted number of values, and not
/// one value for each row.
const ROOTS_NOT_OF_EACH_ROW: [&str; 42] = [
    "a connected list",
    "polars.all_horizontal of literals",
    "polars.any_horizontal of literals",
    "polars.arctan2 of literals",
    "polars.coalesce of literals",
    "polars.concat_arr of literals",
    "polars.concat_list of literals",
    "polars.concat_str of literals",
    "polars.corr of literals",
    "polars.corr of the column n",
    "polars.cov of literals",
    "polars.cov of the column n",
    "polars.cum_sum_horizontal of literals",
    "polars.date of literals",
    "polars.datetime of literals",
    "polars.duration of literals",
    "polars.format of literals",
    "polars.from_epoch of literals",
    "polars.int_range of literals",
    "polars.int_ranges of literals",
    "polars.len of literals",
    "polars.linear_space of literals",
    "polars.linear_spaces of literals",
    "polars.list of literals",
    "polars.lit of literals",
    "polars.max_horizontal of literals",
    "polars.mean_horizontal of literals",
    "polars.min_horizontal of literals",
    "polars.ones of literals",
    "polars.repeat of literals",
    "polars.rolling_corr of literals",
    "polars.rolling_cov of literals",
    "polars.struct of literals",
    "polars.sum_horizontal of literals",
    "polars.time of literals",
    "polars.time_range of literals",
    "polars.time_ranges of literals",
    "polars.zeros of literals",
    "when(n.sum() > 1).then(n.first())",
    "when(true).then(1)",
    "when(true).then(1).otherwise(2)",
    "when(true).then(1).when(true).then(2)",
];

#[test]
fn every_root_of_a_key_beside_the_index_is_what_polars_says() {
    Grid::<Rooted>::new("window-grouping-root-keys")
        .axis(root_keys(), |point, (key, untold)| {
            point.key = Some(key.clone());
            point.untold = *untold;
        })
        .axis(windows_of_a_key(), |point, window| {
            point.window = Some(*window);
        })
        .axis(rows_shaped(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let built = held_where_a_key_is_not_checked(rooted_case(point), plan_written);
            let asked = question(point.engine.unwrap_or(Engine::Auto));
            if point.untold {
                asked.cannot_tell(|_| true).judge(built)
            } else {
                asked.judge(built)
            }
        })
        .assert_agree(
            &[
                known_a_key_not_of_each_row(Pattern::new().one_of("root", ROOTS_NOT_OF_EACH_ROW)),
                Known::new(
                    Kind::CannotTellPolarsAllows,
                    Pattern::new().one_of("root", over_each_unclassed(&COUNTED)),
                    "the key holds a call on a value of no known dtype, so the walk leaves it to the \
                     engine, whose check passes it where it gives as many values as the table has \
                     rows, such as none on a table with no rows (#292)",
                ),
                known_a_receiver_the_walk_cannot_tell(
                    Pattern::new().one_of("root", over_each_unclassed(&UNTOLD_RECEIVERS)),
                ),
                known_an_argument_the_walk_cannot_tell(
                    Pattern::new().one_of(
                        "root",
                        over_each_unclassed(&UNTOLD_ARGUMENTS),
                    ),
                ),
                Known::new(
                    Kind::CannotTellPolarsAllows,
                    Pattern::new().one_of("root", over_each_unclassed(&UNTOLD_LENGTHS)),
                    "the key holds a call on, or with, a value of no known dtype, so the walk reads \
                     no length or count in it and leaves the key to Polars, which gives a value for \
                     each row (#292)",
                ),
                Known::new(
                    Kind::CannotTellPolarsAllows,
                    Pattern::new().one_of("root", over_each_unclassed(&UNTOLD_CONSTRAINTS)),
                    "a condition of the key holds a constraint on a column of no known dtype, so \
                     the walk reads no length or count in the key and leaves it to Polars, which \
                     gives a value for each row (#292)",
                ),
                Known::new(
                    Kind::WalkRefusesOnly,
                    Pattern::new().one_of("root", over_each_unclassed(&A_FILTER_OF_A_CONSTRAINT)),
                    "the tables hold no line for the value of a constraint of `filter`, so the walk \
                     refuses it by the structure of the call; Polars takes the key on a table with no \
                     rows (#179)",
                )
                .saying("`Expr.filter` is not supported"),
                Known::new(
                    Kind::CannotTellPolarsAllows,
                    Pattern::new().is("root", UNTOLD_PLACE),
                    "the key selects a column by its place, which the walk does not tell",
                )
                .saying("gives no expression"),
                known_a_key_the_check_refuses(
                    Pattern::new().one_of("root", THROUGH_A_FUNCTION),
                ),
                known_a_key_not_of_each_row(Pattern::new().one_of(
                    "root",
                    over_binary(&[
                        "format(the column.append(the column))",
                        "int_range(0, the column.len())",
                        "the column.append(the column)",
                        "the column.head(2).shift(1)",
                        "when(the column == '1').then(n.head(1))",
                        "when(true).then(n.first()).when(the column == '1').then(n.head(1))",
                        "when(true).then(n.first()).when(true).then(n.first()).when(the column == '1').then(n.head(1))",
                        "when(true).then(the column.head(2))",
                    ]),
                )),
                known_a_key_the_check_refuses(Pattern::new().one_of(
                    "root",
                    over_binary(&["coalesce(the column.append(the column))"]),
                )),
                Known::new(
                    Kind::WalkRefusesOnly,
                    Pattern::new().one_of("root", over_binary(&["format(the column, n.head(1))"])),
                    "`head` gives a count that the data decide, which the walk takes as neither a \
                     scalar nor the table's rows, where Polars takes the one value it gives beside \
                     the column: stricter by design",
                )
                .saying("rule values-meet-in-count"),
                Known::new(
                    Kind::WalkRefusesOnly,
                    Pattern::new().one_of("root", over_binary(&A_FILTER_OF_A_CONSTRAINT)),
                    "the tables hold no line for the value of a constraint of `filter`, so the walk \
                     refuses it by the structure of the call; Polars takes the key on a table with \
                     no rows (#179)",
                )
                .saying("`Expr.filter` is not supported"),
                Known::new(
                    Kind::PolarsRefusesOnly,
                    Pattern::new().one_of("root", over_binary(&UNTOLD_AND_REFUSED)),
                    "as the key of a window, Polars refuses one value sorted by the values of each \
                     row in the in-memory and the streaming engine, where its streaming engine \
                     takes it in a select; the walk does not judge the count of the key of \
                     `sort_by` beside one value, and allows the call (#430)",
                )
                .saying("`sort_by` produced different length"),
                Known::new(
                    Kind::PolarsRefusesOnly,
                    Pattern::new().one_of(
                        "root",
                        over_binary(&["n.shift(when(first().is_null()).then(0))"]),
                    ),
                    "the count of `shift` is null where the first value of the column is not, which \
                     the data decide; the walk reads no value of a count (#229)",
                )
                .saying("shift value 'n' must not be null"),
            ],
            200,
        );
}

/// The windows of the grids of the keys: one of each grouping.
fn windows_of_a_key() -> Choices<Window> {
    windows().keep_unless(|label, _| {
        (!matches!(label, "rolling of 2i" | "dynamic of every 2i")).then(|| {
            "what a key is judged by does not depend on the rows of the windows".to_owned()
        })
    })
}

// ---------------------------------------------------------------------------
// The names of the columns of the result

/// The keys and the finishing call of one cell of the names, and a column of one more name that
/// the table holds, where it holds one.
#[derive(Clone)]
struct Named {
    keys: fn() -> Vec<Value>,
    finish: fn() -> Value,
    column: Option<&'static str>,
    /// Whether a root of the call selects several columns, which the walk may stop at.
    several: bool,
}

fn key_g() -> Vec<Value> {
    vec![column("g")]
}

fn aliased(name: &str, to: &str) -> Value {
    column_then(
        name,
        vec![call("Expr.alias", json!({ "name": { "string": to } }))],
    )
}

fn root(entry: &str, given: Value) -> Value {
    dageist_polars_fuzz::doc::expression_from(call(entry, given), Vec::new())
}

/// The shapes whose root selects several columns, by `*`, a pattern or a list of names.
const OF_SEVERAL_COLUMNS: [&str; 4] = [
    "agg all()",
    "agg col(*)",
    "agg col(^.*$)",
    "sum, key g and v",
];

/// `named` as a shape whose root selects several columns.
fn of_several(named: Named) -> Named {
    Named {
        several: true,
        ..named
    }
}

fn named_shapes() -> Choices<Named> {
    let shape = |finish: fn() -> Value| Named {
        keys: Vec::new,
        finish,
        column: None,
        several: false,
    };
    let keyed = |finish: fn() -> Value| Named {
        keys: key_g,
        finish,
        column: None,
        several: false,
    };
    let keys = |keys: fn() -> Vec<Value>| Named {
        keys,
        finish: || agg(vec![column("v")]),
        column: None,
        several: false,
    };
    Choices::of(
        "names",
        [
            ("agg v", shape(|| agg(vec![column("v")]))),
            ("agg i", shape(|| agg(vec![column("i")]))),
            (
                "agg i max",
                shape(|| agg(vec![column_then("i", vec![call("Expr.max", json!({}))])])),
            ),
            ("agg v as i", shape(|| agg(vec![aliased("v", "i")]))),
            (
                "agg v as i by name",
                shape(|| {
                    call(
                        "LazyGroupBy.agg",
                        json!({ "named_aggs": named(vec![("i", column("v"))]) }),
                    )
                }),
            ),
            (
                "agg first()",
                shape(|| agg(vec![root("polars.first", json!({}))])),
            ),
            (
                "agg last()",
                shape(|| agg(vec![root("polars.last", json!({}))])),
            ),
            (
                "agg nth(0)",
                shape(|| {
                    agg(vec![root(
                        "polars.nth",
                        json!({ "indices": many(vec![doc::integer(0)]) }),
                    )])
                }),
            ),
            (
                "agg nth(1)",
                shape(|| {
                    agg(vec![root(
                        "polars.nth",
                        json!({ "indices": many(vec![doc::integer(1)]) }),
                    )])
                }),
            ),
            (
                "agg all()",
                of_several(shape(|| agg(vec![root("polars.all", json!({}))]))),
            ),
            ("agg col(*)", of_several(shape(|| agg(vec![column("*")])))),
            (
                "agg exclude(v)",
                shape(|| {
                    agg(vec![root(
                        "polars.exclude",
                        json!({ "columns": { "columns": ["v"] } }),
                    )])
                }),
            ),
            (
                "agg col(^.*$)",
                of_several(shape(|| agg(vec![column("^.*$")]))),
            ),
            ("agg v twice", shape(|| agg(vec![column("v"), column("v")]))),
            ("len", shape(|| call("LazyGroupBy.len", json!({})))),
            (
                "len as i",
                shape(|| call("LazyGroupBy.len", json!({ "name": { "string": "i" } }))),
            ),
            (
                "len as g, key g",
                keyed(|| call("LazyGroupBy.len", json!({ "name": { "string": "g" } }))),
            ),
            (
                "len as v",
                shape(|| call("LazyGroupBy.len", json!({ "name": { "string": "v" } }))),
            ),
            ("agg g, key g", keyed(|| agg(vec![column("g")]))),
            ("sum, key g", keyed(|| call("LazyGroupBy.sum", json!({})))),
            (
                "agg all(), key g",
                keyed(|| agg(vec![root("polars.all", json!({}))])),
            ),
            (
                "agg nth(0), key g",
                keyed(|| {
                    agg(vec![root(
                        "polars.nth",
                        json!({ "indices": many(vec![doc::integer(0)]) }),
                    )])
                }),
            ),
            ("agg col(*), key g", keyed(|| agg(vec![column("*")]))),
            (
                "sum, key g and v",
                of_several(Named {
                    keys: || {
                        vec![
                            json!({ "expression": { "root": call("polars.col", json!({ "name": { "columns": ["g", "v"] } })), "methods": [] } }),
                        ]
                    },
                    finish: || call("LazyGroupBy.sum", json!({})),
                    column: None,
                    several: false,
                }),
            ),
            ("all, key g", keyed(|| call("LazyGroupBy.all", json!({})))),
            ("key i", keys(|| vec![column("i")])),
            ("key g as i", keys(|| vec![aliased("g", "i")])),
            ("key g twice", keys(|| vec![column("g"), column("g")])),
            ("key all()", keys(|| vec![root("polars.all", json!({}))])),
        ],
    )
}

#[derive(Default)]
struct Naming {
    shape: Option<Named>,
    entry: &'static str,
    boundaries: bool,
    rows: TableRows,
    engine: Option<Engine>,
}

fn named_case(point: &Naming) -> Result<Case, String> {
    let shape = point.shape.as_ref().ok_or("no shape")?;
    let values = of_dtype(&[Some(0), Some(1), Some(3)], &DataType::Int64)?;
    let mut table = table(values)?;
    if let Some(name) = shape.column {
        table
            .with_column(Series::new(name.into(), [1_i64, 2, 3]).into())
            .map_err(|error| error.to_string())?;
    }
    let table = shaped(&table, point.rows);
    let mut given = if point.entry == ROLLING {
        json!({ "period": duration("2i") })
    } else {
        json!({ "every": duration("2i") })
    };
    if point.boundaries {
        given["include_boundaries"] = doc::boolean(true);
    }
    Case::of_windows(
        point.entry,
        arguments(given, (shape.keys)()),
        vec![(shape.finish)()],
        table,
        Connections::new(),
    )
}

/// What the collected table of the case says of its names, beside what the judge says: the planned
/// schema names a column once where the streaming engine gives two of one name, so a table with two
/// columns of one name is one Polars does not give.
fn with_collected_names(judged: Judged<Outcome>, case: &Case, engine: Engine) -> Judged<Outcome> {
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    // A debug build of Polars panics as the streaming engine makes a table of two columns of one
    // name, which the judge of the cell has already said.
    let collected = panics::watch(|| {
        ask::collect_on(
            engine,
            &case.document.steps()[0],
            0,
            &case.working,
            Connected::new(&tables, &literals),
            100,
        )
    });
    let collected = match collected {
        Ok(Ok(collected)) => collected,
        // Where the walk cannot tell, a panic of the collect counts, as the judge takes the cell
        // for one that the walk and Polars agree on.
        Err(panic) if matches!(judged.outcome(), Outcome::CannotTellPolarsRefuses) => {
            return Judged::new(Outcome::PolarsPanicked(panic.to_string()));
        }
        _ => return judged,
    };
    let mut seen = HashSet::new();
    let Some(twice) = collected
        .columns()
        .iter()
        .map(|column| column.name().to_string())
        .find(|name| !seen.insert(name.clone()))
    else {
        return judged;
    };
    match judged.outcome() {
        Outcome::BothAllow | Outcome::CannotTellPolarsAllows { .. } => {
            Judged::new(Outcome::PolarsRefusesOnly {
                polars: format!("gives two columns named {twice:?}"),
            })
        }
        Outcome::WalkRefusesOnly { .. } => Judged::new(Outcome::BothRefuse),
        _ => judged,
    }
}

/// The names of the columns of the bounds of the windows.
fn boundary_shapes() -> Choices<Named> {
    let shape = |finish: fn() -> Value| Named {
        keys: Vec::new,
        finish,
        column: None,
        several: false,
    };
    let of_a_bound = |finish: fn() -> Value| Named {
        keys: Vec::new,
        finish,
        column: Some("_lower_boundary"),
        several: false,
    };
    Choices::of(
        "names",
        [
            (
                "agg v as _lower_boundary",
                shape(|| agg(vec![aliased("v", "_lower_boundary")])),
            ),
            (
                "agg v as _upper_boundary",
                shape(|| agg(vec![aliased("v", "_upper_boundary")])),
            ),
            (
                "len as _lower_boundary",
                shape(|| {
                    call(
                        "LazyGroupBy.len",
                        json!({ "name": { "string": "_lower_boundary" } }),
                    )
                }),
            ),
            (
                "key g as _upper_boundary",
                Named {
                    keys: || vec![aliased("g", "_upper_boundary")],
                    finish: || agg(vec![column("v")]),
                    column: None,
                    several: false,
                },
            ),
            (
                "sum of a column _lower_boundary",
                of_a_bound(|| call("LazyGroupBy.sum", json!({}))),
            ),
            (
                "all of a column _lower_boundary",
                of_a_bound(|| call("LazyGroupBy.all", json!({}))),
            ),
            (
                "first of a column _lower_boundary",
                of_a_bound(|| call("LazyGroupBy.first", json!({}))),
            ),
            ("agg v", shape(|| agg(vec![column("v")]))),
        ],
    )
}

#[test]
fn a_column_of_the_bounds_of_the_windows_is_named_as_polars_names_it() {
    named_verdicts("window-dynamic-boundary-names", |grid| {
        grid.axis(boundary_shapes(), |point, shape| {
            point.shape = Some(shape.clone());
        })
        .axis(
            Choices::of("include_boundaries", [("omitted", false), ("true", true)]),
            |point, boundaries| point.boundaries = *boundaries,
        )
        .axis(
            Choices::of("window", [("dynamic", DYNAMIC)]),
            |point, entry| point.entry = *entry,
        )
    });
}

#[test]
fn two_columns_of_one_name_in_a_result_are_what_polars_says() {
    named_verdicts("window-names", |grid| {
        grid.axis(named_shapes(), |point, shape| {
            point.shape = Some(shape.clone());
        })
        .axis(
            Choices::of("window", [("rolling", ROLLING), ("dynamic", DYNAMIC)]),
            |point, entry| point.entry = *entry,
        )
    });
}

fn named_verdicts(name: &'static str, axes: impl FnOnce(Grid<Naming>) -> Grid<Naming>) {
    axes(Grid::<Naming>::new(name))
        .axis(rows_shaped(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let engine = point.engine.unwrap_or(Engine::Auto);
            let asked = question(engine);
            let judged = if point.shape.as_ref().is_some_and(|shape| shape.several) {
                asked.cannot_tell(|_| true).judge(named_case(point))
            } else {
                asked.judge(named_case(point))
            };
            match named_case(point) {
                Ok(case) => with_collected_names(judged, &case, engine),
                Err(_) => judged,
            }
        })
        .assert_agree(
            &[
                Known::new(
                    Kind::WalkRefusesOnly,
                    Pattern::new().is("engine", "streaming").is("rows", "none"),
                    "on a table with no rows the streaming engine gives no second column of a \
                     name, and no error; the walk refuses the name whatever the rows",
                )
                .saying("rule grouped-names-are-distinct"),
                // The grid of the bounds holds no such shape.
                Known::new(
                    Kind::CannotTellPolarsAllows,
                    Pattern::new().one_of("names", OF_SEVERAL_COLUMNS),
                    "the root selects several columns, by `*`, a pattern or a list of names, and \
                     the walk has no one dtype for it",
                )
                .saying("the dtype of the root of the expression is not known")
                .shared(),
            ],
            30,
        );
}
