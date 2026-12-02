//! Every call that makes values of a count, a length, an interval or bounds, crossed with counts
//! at, under and over the budget of values a call may make, typed in and decided by the rows, in
//! every place the call stands, over one row or many.
//!
//! The calls are found in the catalogue: the functions that start a range, a repeat or a linear
//! space, the methods that pad a text to a length, and the methods that split a text into as many
//! fields as they are told. The budget holds each count or length of one value to the most a
//! column holds, and what one call makes in all, across the rows, the groups and the batches of
//! one run, to the bytes of one set of working rows, so a cell is sized by both before it is
//! judged:
//!
//! - a count that one value of it passes is typed in and walked, never run: the walk refuses it by
//!   the rule `values-fit-the-budget`, and the cell is judged from its count;
//! - a total over many rows or groups that passes the bytes, though no one value does, is run
//!   only up to twice the bytes, where the engine must refuse the run with the limit it passed
//!   before the call makes a value;
//! - a total of more is never run: a run that were not refused would ask Polars for more than a
//!   machine holds;
//! - a short padding over the rows a set of working rows holds is run and must be taken, though
//!   the characters it makes in all pass the most a column holds.

use dageist_catalog::{Counting, Entry, Role};
use dageist_engine_contract::Inputs;
use dageist_engine_contract::limits::{
    Limit, MAX_MADE_VALUES, MAX_SPLIT_FIELDS, MAX_WORKING_ROWS, MAX_WORKING_ROWS_BYTES,
    MAX_ZFILL_CHARACTERS,
};
use dageist_fuzz::grid::{Choices, Grid, Judged, Kind as GridKind, Known, Outcome, Pattern};
use dageist_polars_fuzz::doc::{
    call, chain, column, column_then, dtype, fraction, grouping, many, text, whole,
};
use dageist_polars_fuzz::fixture_engine;
use polars::lazy::dsl::{date_range, time_range};
use polars::prelude::{
    ClosedInterval, ClosedWindow, DataFrame, DataType, Duration, Expr, IntoLazy, JoinArgs,
    JoinType, LazyFrame, NamedFrom, Series, SortMultipleOptions, TimeUnit, col, cols,
    datetime_range, df, int_range, len, linear_space, lit, repeat,
};
use serde_json::{Value, json};

use super::budget_support::{
    Came, RULE, came, days_from_civil, document_of, document_with, first_of, interval, ran,
    rule_of, typed_date, typed_moment, typed_time, walked, whole_count,
};
use super::support;

/// The most values a call may make, as the engine states it.
const BUDGET: u64 = MAX_MADE_VALUES;

/// The bytes a call may make in all in one run, as the engine states it.
const BYTES: u64 = MAX_WORKING_ROWS_BYTES as u64;

/// The most bytes a cell is run on in all: a total that Polars makes in a moment, were the engine
/// not to refuse it.
const MOST_RUN: u64 = 2 * BYTES;

/// The bytes a value of a range, a repeat or a linear space is counted as, at the least.
const WIDTH: u64 = 8;

/// What the engine counts of a split and of a padding, from what Polars was measured to take, as
/// the unit tests of its constants state: a field costs 2,304 bytes for each of the first rows and
/// 15 KiB at the most, a cell 40, the text cut 5.5 times, and a text of a megabyte or more 24 MiB;
/// a padding costs 2.2 times its payload, 48 bytes for each row and 4 MiB, and 24 MiB for a text of
/// a megabyte or more.
const MEGABYTE: u64 = 1024 * 1024;

/// The most fields of a struct in all that a cell that the engine takes is run on: Polars makes a
/// field of a split in microseconds, which is seconds in a debug build for a struct of hundreds of
/// thousands, so that a split of more is judged from its count in the walk.
const MOST_FIELDS_RUN: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A number, a date, a moment or a time typed in.
    Typed,
    /// A value the rows hold.
    Rows,
}

/// How many rows the table of a cell has.
const TABLES: [(&str, usize); 4] = [
    ("no rows", 0),
    ("3 rows", 3),
    ("1000 rows", 1000),
    ("100000 rows", MAX_WORKING_ROWS),
];

/// How a count typed in is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// A whole number typed without a dtype.
    Integer,
    /// A whole number given a dtype.
    Dtyped,
    /// A number with a fraction part of nothing.
    Float,
    /// A text of a number.
    Text,
}

/// The place a call stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Select,
    WithColumns,
    Filter,
    Sort,
    Join,
    Aggregate,
    Window,
    /// The aggregate of a pivot, which Polars evaluates for each group, however few there are.
    Pivot,
    /// The key on the right of a join.
    JoinRight,
    /// The key of a group by.
    GroupKey,
    /// The predicate of a having.
    Having,
    /// The partition of a window.
    Partition,
    /// The key of a group by that goes on to aggregate a column of the table.
    GroupKeyOfAColumn,
    /// The key of a group by that goes on to aggregate a literal, which reads no column.
    GroupKeyOfALiteral,
}

#[derive(Debug, Clone, Copy)]
struct Shape {
    place: Place,
    form: Form,
}

#[derive(Default)]
struct Point {
    call: Option<&'static Entry>,
    count: Option<Count>,
    source: Option<Source>,
    shape: Option<Shape>,
    table: Option<usize>,
}

/// A count of what a call makes of one value, or of what a budget holds of the rows.
#[derive(Debug, Clone, Copy)]
enum Count {
    /// This many.
    Of(u64),
    /// As many as the budget holds of the rows or the groups, or one more.
    Holds(i64),
}

/// The most a call may make of one value: the budget, and for `str.zfill` what Polars writes zeros
/// for.
fn most_of(entry: &Entry) -> u64 {
    if entry.id().as_str() == "Expr.str.zfill" {
        MAX_ZFILL_CHARACTERS
    } else if splits(entry) {
        MAX_SPLIT_FIELDS
    } else {
        BUDGET
    }
}

fn counted(entry: &Entry) -> bool {
    makes_values(entry) || pads(entry) || splits(entry)
}

/// A function that starts a range, a repeat or a linear space.
fn makes_values(entry: &Entry) -> bool {
    Counting::of(entry, &[]) == Some(Counting::TheArguments)
}

/// A method that pads a text to the length it is given.
fn pads(entry: &Entry) -> bool {
    entry.parameters().iter().any(|parameter| {
        parameter.role() == Role::Length
            && parameter.is_needed()
            && entry.family() == dageist_catalog::Family::Text
    })
}

/// A method that splits a text into as many fields as it is told.
fn splits(entry: &Entry) -> bool {
    matches!(
        entry.id().as_str(),
        "Expr.str.splitn" | "Expr.str.split_exact"
    )
}

fn calls() -> Choices<&'static Entry> {
    let mut axis = Choices::new("call");
    for entry in dageist_catalog::entries() {
        if counted(entry) {
            axis = axis.with(entry.id().as_str().to_owned(), entry);
        }
    }
    axis
}

const COUNTS: [(&str, Count); 15] = [
    ("none", Count::Of(0)),
    ("one", Count::Of(1)),
    ("seven", Count::Of(7)),
    ("twenty thousand", Count::Of(20_000)),
    ("the most zfill pads to", Count::Of(MAX_ZFILL_CHARACTERS)),
    (
        "one past what zfill pads to",
        Count::Of(MAX_ZFILL_CHARACTERS + 1),
    ),
    ("what the budget holds of the rows", Count::Holds(0)),
    (
        "one more than the budget holds of the rows",
        Count::Holds(1),
    ),
    ("twice what the budget holds of the rows", Count::Holds(-1)),
    ("the budget", Count::Of(BUDGET)),
    ("one over the budget", Count::Of(BUDGET + 1)),
    ("2^31", Count::Of(1 << 31)),
    ("2^32", Count::Of(1 << 32)),
    ("2^40", Count::Of(1 << 40)),
    ("the most a whole number holds", Count::Of(i64::MAX as u64)),
];

fn counts() -> Choices<Count> {
    Choices::of("count", COUNTS)
}

fn sources() -> Choices<Source> {
    Choices::of(
        "source",
        [("typed in", Source::Typed), ("the rows", Source::Rows)],
    )
}

fn tables() -> Choices<usize> {
    Choices::of("table", TABLES)
}

fn shapes() -> Choices<Shape> {
    let at = |place, form| Shape { place, form };
    Choices::of(
        "shape",
        [
            ("a select", at(Place::Select, Form::Integer)),
            ("a select, with a dtype", at(Place::Select, Form::Dtyped)),
            ("a select, as a float", at(Place::Select, Form::Float)),
            ("a select, as a text", at(Place::Select, Form::Text)),
            ("with_columns", at(Place::WithColumns, Form::Integer)),
            ("a filter", at(Place::Filter, Form::Integer)),
            ("a sort key", at(Place::Sort, Form::Integer)),
            ("a join key", at(Place::Join, Form::Integer)),
            ("an aggregate", at(Place::Aggregate, Form::Integer)),
            ("a window", at(Place::Window, Form::Integer)),
            ("a pivot's aggregate", at(Place::Pivot, Form::Integer)),
            (
                "a join key on the right",
                at(Place::JoinRight, Form::Integer),
            ),
            ("a group key", at(Place::GroupKey, Form::Integer)),
            (
                "a group key, aggregating a column",
                at(Place::GroupKeyOfAColumn, Form::Integer),
            ),
            (
                "a group key, aggregating a literal",
                at(Place::GroupKeyOfALiteral, Form::Integer),
            ),
            ("a having", at(Place::Having, Form::Integer)),
            ("a window's partition", at(Place::Partition, Form::Integer)),
        ],
    )
}

/// What a cell is made of.
struct Built {
    document: Document,
    table: DataFrame,
    /// The same step, written for Polars by hand, with no check of the budget in it: what Polars
    /// itself says of the call, which the engine must say where it is under the budget.
    native: LazyFrame,
    /// What one value of the count makes, and the most the call may make of one.
    single: u64,
    most_single: u64,
    /// The bytes the call makes in all, over the rows or the groups, and the limits it passes.
    total: u64,
    single_limit: Limit,
    total_limit: Limit,
    /// The fields the cell makes in all, which Polars makes slowly, or none where it makes none.
    fields: u64,
    /// Whether the rows come in an order that the place gives them, which the values of the cell
    /// are compared in: a select, a filter, a sort and a window keep or put the rows in an order.
    /// A group, a join and a pivot make the order themselves, so that their rows are compared as
    /// sets.
    ordered: bool,
}

/// The table of a cell: a text, a count the rows hold, a key that holds each row alone, and a list.
fn table(count: u64, rows: usize, spans: &[(&str, DataType, i64)]) -> DataFrame {
    let texts = ["a", "bb", "ccc"];
    let mut columns = vec![
        Series::new(
            "n".into(),
            vec![i64::try_from(count).unwrap_or(i64::MAX); rows],
        )
        .into(),
        Series::new(
            "s".into(),
            (0..rows).map(|at| texts[at % 3]).collect::<Vec<_>>(),
        )
        .into(),
        Series::new("k".into(), (0..rows as i64).collect::<Vec<_>>()).into(),
    ];
    if rows <= 1000 {
        columns.push(
            Series::new(
                "l".into(),
                (0..rows)
                    .map(|at| Series::new("".into(), [at as i64]))
                    .collect::<Vec<_>>(),
            )
            .into(),
        );
    }
    for (name, dtype, value) in spans {
        columns.push(
            Series::new((*name).into(), vec![*value; rows])
                .cast(dtype)
                .expect("a count of days, moments or times casts to its dtype")
                .into(),
        );
    }
    DataFrame::new(rows, columns).expect("columns of equal length")
}

/// A count of a form, as an argument.
fn written(form: Form, signed: i64) -> Value {
    match form {
        Form::Integer => whole(signed),
        Form::Dtyped => chain(
            call(
                "polars.lit",
                json!({ "value": { "integer": signed }, "dtype": dtype("Int64") }),
            ),
            vec![],
        ),
        Form::Float => fraction(signed as f64),
        Form::Text => text(&signed.to_string()),
    }
}

/// The bytes of the texts of `rows` rows, which hold one, two and three bytes in turn.
fn texts_bytes(rows: usize) -> u64 {
    (0..rows).map(|at| 1 + (at % 3) as u64).sum()
}

/// The bytes of the longest texts of `rows` rows, as many as the pool has threads, which the
/// engine counts twenty times over.
fn longest_texts_bytes(rows: usize) -> u64 {
    let mut each: Vec<u64> = (0..rows).map(|at| 1 + (at % 3) as u64).collect();
    each.sort_unstable_by(|left, right| right.cmp(left));
    each.iter().take(threads() as usize).sum::<u64>() * 20
}

/// The threads Polars runs on, at the least eight, as the engine counts them.
fn threads() -> u64 {
    (polars_core::runtime::THREAD_POOL.current_num_threads() as u64).max(8)
}

/// The bytes a text padded to `count` characters with a fill of one byte makes in all over `rows`
/// rows, as the engine counts them: the texts and the fills twice over, the longest rows, as many
/// as the pool has threads, two and a half times over besides, sixty-four bytes for each row, the
/// longest texts, as many as the pool has threads, twenty times over, and the fixed cost of a call.
fn padded_bytes(count: u64, rows: usize) -> u64 {
    if rows == 0 {
        return 0;
    }
    let mut each: Vec<u64> = (0..rows)
        .map(|at| (1 + (at % 3) as u64).saturating_add(count))
        .collect();
    let payload = each.iter().fold(0_u64, |sum, row| sum.saturating_add(*row));
    each.sort_unstable_by(|left, right| right.cmp(left));
    let longest =
        (each.iter().take(threads() as usize)).fold(0_u64, |sum, row| sum.saturating_add(*row));
    payload
        .saturating_mul(20)
        .saturating_div(10)
        .saturating_add(longest.saturating_mul(25) / 10)
        .saturating_add(64 * rows as u64)
        .saturating_add(longest_texts_bytes(rows))
        .saturating_add(8 * MEGABYTE)
}

/// The bytes a split into `fields` fields makes in all over `rows` rows, as the engine counts
/// them: each field, which stops growing where the rows are as many as the pool has threads, the
/// cells of each field, the text the pieces are cut from, the longest texts twenty times over, each
/// row, and the fixed cost of a call.
fn split_bytes(fields: u64, rows: usize) -> u64 {
    if rows == 0 {
        return 0;
    }
    let per_field = (2304 * rows as u64).min(7 * 1024 + 1024 * threads()) + 40 * rows as u64;
    fields
        .saturating_mul(per_field)
        .saturating_add(texts_bytes(rows) * 55 / 10)
        .saturating_add(longest_texts_bytes(rows))
        .saturating_add(64 * rows as u64)
        .saturating_add(4 * MEGABYTE)
}

/// The most of a count that `counted` takes for the bytes of a call, by bisection.
fn most_counted(counted: impl Fn(u64) -> u64) -> u64 {
    let (mut low, mut high) = (0_u64, 1_u64 << 40);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if counted(middle) <= BYTES {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

/// The count of one value that the bytes hold of `rows` rows or groups, and `more` past it.
fn holds(entry: &Entry, place: Place, rows: usize, more: i64) -> u64 {
    let rows = rows.max(1);
    let most = if pads(entry) {
        most_counted(|count| padded_bytes(count, rows))
    } else if splits(entry) {
        most_counted(|fields| split_bytes(fields, rows))
    } else {
        // A range or a repeat in a select is made once, and in an aggregate by each group.
        let made = if place == Place::Select {
            1
        } else {
            rows as u64
        };
        BYTES / (WIDTH * made)
    };
    match more {
        0 => most,
        1 => most + 1,
        _ => 2 * most,
    }
}

/// The document of the step that holds the `links` that follow a text, `texts` being the text a
/// place reads, in its place.
fn at_place(place: Place, expression: &Value, text: bool) -> Result<Document, String> {
    // What makes the expression a predicate where one stands.
    let predicate = |expression: &Value| {
        let mut links = expression["expression"]["then"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if text {
            links.push(call("Expr.str.len_chars", json!({})));
        }
        links.push(call("Expr.gt", json!({ "other": whole(0) })));
        chain(expression["expression"]["start"].clone(), links)
    };
    Ok(match place {
        Place::Select => document_of(expression),
        Place::WithColumns => document_with(
            "LazyFrame.with_columns",
            &json!({ "exprs": many(vec![expression.clone()]) }),
        ),
        Place::Filter => document_with(
            "LazyFrame.filter",
            &json!({ "predicates": many(vec![predicate(expression)]) }),
        ),
        Place::JoinRight => document_with(
            "LazyFrame.join",
            &json!({
                "other": { "table": "other" },
                "left_on": many(vec![column("s")]),
                "right_on": many(vec![expression.clone()]),
            }),
        ),
        Place::GroupKey => dageist_editor::document::Document::read(
            &dageist_polars_fuzz::doc::document(vec![grouping(
                "s",
                json!({ "by": many(vec![expression.clone()]) }),
                vec![call("LazyGroupBy.len", json!({}))],
            )]),
            dageist_polars_fuzz::asked_policy(),
        )
        .map_err(|error| error.to_string())?,
        Place::GroupKeyOfAColumn => dageist_editor::document::Document::read(
            &dageist_polars_fuzz::doc::document(vec![grouping(
                "s",
                json!({ "by": many(vec![expression.clone()]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "aggs": many(vec![column_then("n", vec![call("Expr.sum", json!({}))])]) }),
                )],
            )]),
            dageist_polars_fuzz::asked_policy(),
        )
        .map_err(|error| error.to_string())?,
        Place::GroupKeyOfALiteral => dageist_editor::document::Document::read(
            &dageist_polars_fuzz::doc::document(vec![grouping(
                "s",
                json!({ "by": many(vec![expression.clone()]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "named_aggs": dageist_polars_fuzz::doc::named(vec![(
                        "out",
                        chain(call("polars.lit", json!({ "value": { "integer": 1 } })), vec![]),
                    )]) }),
                )],
            )]),
            dageist_polars_fuzz::asked_policy(),
        )
        .map_err(|error| error.to_string())?,
        Place::Having => dageist_editor::document::Document::read(
            &dageist_polars_fuzz::doc::document(vec![grouping(
                "s",
                json!({ "by": many(vec![column("k")]) }),
                vec![
                    call(
                        "LazyGroupBy.having",
                        json!({ "predicates": many(vec![predicate(expression)]) }),
                    ),
                    call("LazyGroupBy.len", json!({})),
                ],
            )]),
            dageist_polars_fuzz::asked_policy(),
        )
        .map_err(|error| error.to_string())?,
        Place::Sort => document_with(
            "LazyFrame.sort",
            &json!({ "by": many(vec![expression.clone()]) }),
        ),
        Place::Join => document_with(
            "LazyFrame.join",
            &json!({
                "other": { "table": "other" },
                "left_on": many(vec![expression.clone()]),
                "right_on": many(vec![column("s")]),
            }),
        ),
        Place::Aggregate => dageist_editor::document::Document::read(
            &dageist_polars_fuzz::doc::document(vec![grouping(
                "s",
                json!({ "by": many(vec![column("k")]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "aggs": many(vec![expression.clone()]) }),
                )],
            )]),
            dageist_polars_fuzz::asked_policy(),
        )
        .map_err(|error| error.to_string())?,
        Place::Pivot => {
            let mut links = expression["expression"]["then"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            links.push(call("Expr.first", json!({})));
            document_with(
                "LazyFrame.pivot",
                &json!({
                    "on": { "columns": ["s"] },
                    "on_columns": { "table": "other" },
                    "index": { "columns": ["k"] },
                    "values": { "columns": ["n"] },
                    "aggregate_function": chain(expression["expression"]["start"].clone(), links),
                }),
            )
        }
        Place::Partition => document_of(&column_then(
            "n",
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![expression.clone()]) }),
            )],
        )),
        Place::Window => {
            let mut links = expression["expression"]["then"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            links.push(call(
                "Expr.over",
                json!({ "partition_by": many(vec![column("k")]) }),
            ));
            document_of(&chain(expression["expression"]["start"].clone(), links))
        }
    })
}

use dageist_editor::document::Document;

/// The cell of a call, a count, where the count comes from, and the shape it stands in, or why it
/// cannot be built.
#[allow(clippy::too_many_lines)]
fn build(
    entry: &'static Entry,
    count: Count,
    source: Source,
    shape: Shape,
    rows: usize,
) -> Result<Built, String> {
    let id = entry.id().as_str();
    let single = match count {
        Count::Of(count) => count,
        Count::Holds(more) => holds(entry, shape.place, rows, more),
    };
    // A split into `n` pieces makes `n + 1` fields where it keeps the rest, so that what the
    // budget holds is one fewer.
    let single = if id == "Expr.str.split_exact" && matches!(count, Count::Holds(_)) {
        single.saturating_sub(1)
    } else {
        single
    };
    let signed = whole_count(single)?;
    let typed = source == Source::Typed;
    if shape.place == Place::Pivot && matches!(count, Count::Holds(_)) {
        return Err(
            "a pivot makes a group of each key and each column it is given, more than the rows, so \
             that what the bytes hold of the rows is no edge there"
                .to_owned(),
        );
    }
    if rows > 1000 && !(pads(entry) && matches!(shape.place, Place::Select | Place::WithColumns)) {
        return Err(
            "the rows a set of working rows holds are held in a select or with_columns of a \
             padding"
                .to_owned(),
        );
    }
    if !typed && shape.form != Form::Integer {
        return Err("the rows hold the count, in no form".to_owned());
    }
    if rows == 0 && !typed && !matches!(count, Count::Of(7)) {
        return Err(
            "a table of no rows holds the same null for every count the rows could hold".to_owned(),
        );
    }
    let amount = |column: &str| {
        if typed {
            written(shape.form, signed)
        } else {
            first_of(column)
        }
    };
    let text_call = |entry: &str, arguments: Value| call(entry, arguments);
    // What the call makes, as an expression where the text it reads is the column of texts.
    let (expression, rows_out, groups_make, spans) = match id {
        "polars.int_range" => (
            chain(
                call(
                    "polars.int_range",
                    json!({ "start": whole(0), "end": amount("n") }),
                ),
                vec![],
            ),
            single,
            true,
            vec![],
        ),
        "polars.repeat" => (
            chain(
                call(
                    "polars.repeat",
                    json!({ "value": whole(1), "n": amount("n") }),
                ),
                vec![],
            ),
            single,
            true,
            vec![],
        ),
        "polars.linear_space" => (
            chain(
                call(
                    "polars.linear_space",
                    json!({ "start": whole(0), "end": whole(1), "num_samples": amount("n") }),
                ),
                vec![],
            ),
            single,
            true,
            vec![],
        ),
        "polars.date_range" => {
            // A day for each value, from the first of January 2000.
            let first = days_from_civil(2000, 1, 1);
            if signed > days_from_civil(262_000, 1, 1) - first {
                return Err("no calendar holds so many days from 2000".to_owned());
            }
            let last = first + signed - 1;
            let (start, end) = if typed {
                (typed_date(first), typed_date(last))
            } else {
                (first_of("d0"), first_of("d1"))
            };
            (
                chain(
                    call(
                        "polars.date_range",
                        json!({ "start": start, "end": end, "interval": interval("1d") }),
                    ),
                    vec![],
                ),
                single,
                true,
                vec![("d0", DataType::Date, first), ("d1", DataType::Date, last)],
            )
        }
        "polars.datetime_range" => {
            // A millisecond for each value, from the first of January 2000.
            let first = days_from_civil(2000, 1, 1) * 86_400_000;
            if signed > 1 << 41 {
                return Err("no calendar holds so many milliseconds from 2000".to_owned());
            }
            let last = first + signed - 1;
            let (start, end) = if typed {
                (typed_moment(first), typed_moment(last))
            } else {
                (first_of("t0"), first_of("t1"))
            };
            (
                chain(
                    call(
                        "polars.datetime_range",
                        json!({ "start": start, "end": end, "interval": interval("1ms") }),
                    ),
                    vec![],
                ),
                single,
                true,
                vec![
                    (
                        "t0",
                        DataType::Datetime(TimeUnit::Milliseconds, None),
                        first,
                    ),
                    ("t1", DataType::Datetime(TimeUnit::Milliseconds, None), last),
                ],
            )
        }
        "polars.time_range" => {
            // A microsecond for each value, from midnight, within the day.
            if single > 86_400_000_000 {
                return Err("a day holds no more microseconds than 86400000000".to_owned());
            }
            if single == 0 {
                return Err("no time of day is before midnight".to_owned());
            }
            let last = signed - 1;
            let (start, end) = if typed {
                (typed_time(0), typed_time(single - 1))
            } else {
                (first_of("m0"), first_of("m1"))
            };
            (
                chain(
                    call(
                        "polars.time_range",
                        json!({ "start": start, "end": end, "interval": interval("1us") }),
                    ),
                    vec![],
                ),
                single,
                true,
                vec![
                    ("m0", DataType::Time, 0),
                    ("m1", DataType::Time, last * 1_000),
                ],
            )
        }
        "Expr.str.pad_start" | "Expr.str.pad_end" | "Expr.str.zfill" => {
            let length = if typed {
                written(shape.form, signed)
            } else {
                column("n")
            };
            let pad = text_call(id, json!({ "length": length }));
            if shape.place == Place::Aggregate {
                (
                    column_then("s", vec![pad, call("Expr.first", json!({}))]),
                    rows as u64,
                    false,
                    vec![],
                )
            } else {
                (column_then("s", vec![pad]), rows as u64, false, vec![])
            }
        }
        "Expr.str.splitn" | "Expr.str.split_exact" => {
            if !typed {
                return Err("the number of fields is a number typed in".to_owned());
            }
            if shape.form != Form::Integer {
                return Err(
                    "the number of fields is a number typed in as a whole number".to_owned(),
                );
            }
            let by = chain(
                call("polars.lit", json!({ "value": { "string": "," } })),
                vec![],
            );
            let split = text_call(id, json!({ "by": by, "n": { "integer": signed } }));
            let split = if shape.place == Place::Aggregate {
                column_then("s", vec![split, call("Expr.first", json!({}))])
            } else {
                column_then("s", vec![split])
            };
            (split, rows as u64, false, vec![])
        }
        other => return Err(format!("the grid builds no cell of {other}")),
    };
    let table = table(single, rows, &spans);
    let fields_per = if id == "Expr.str.split_exact" {
        single.saturating_add(1)
    } else {
        single
    };
    // A range or a repeat is made once where its place evaluates it once, and by each group where
    // the place evaluates it for each; where a place may do either, what it makes in all is not
    // known, and a count that would pass the budget in one and not in the other is not asked.
    // The right key of a join is made of the rows of the other table, which holds three.
    let made_of = if shape.place == Place::JoinRight {
        3
    } else {
        rows
    };
    let (low, high) = if pads(entry) {
        let bytes = padded_bytes(single, made_of);
        (bytes, bytes)
    } else if splits(entry) {
        let bytes = split_bytes(fields_per, made_of);
        (bytes, bytes)
    } else if groups_make {
        let once = single.saturating_mul(WIDTH);
        let each = once.saturating_mul(rows as u64);
        match shape.place {
            Place::Aggregate => (each, each),
            Place::Having | Place::Window | Place::Pivot | Place::Partition => {
                (once, each.max(once))
            }
            _ => (once, once),
        }
    } else {
        let once = single.saturating_mul(WIDTH);
        (once, once)
    };
    if low <= BYTES && high > BYTES {
        return Err(
            "how many times a place evaluates a call is not known, and the count would pass the \
             bytes in some of them and not in others"
                .to_owned(),
        );
    }
    let total = high;
    let _ = rows_out;
    let document = at_place(shape.place, &expression, pads(entry) || splits(entry))?;
    let native = native_plan(entry, single, typed, shape, &table, rows)?;
    let limits = (
        if id == "Expr.str.zfill" {
            Limit::MadeZeros
        } else if pads(entry) {
            Limit::MadeCharacters
        } else if splits(entry) {
            Limit::MadeFields
        } else {
            Limit::MadeValues
        },
        Limit::MadeBytes,
    );
    Ok(Built {
        document,
        table,
        native,
        single: if splits(entry) { fields_per } else { single },
        most_single: most_of(entry),
        total,
        single_limit: limits.0,
        total_limit: limits.1,
        fields: if splits(entry) {
            (rows as u64).saturating_mul(fields_per)
        } else {
            0
        },
        ordered: !matches!(
            shape.place,
            Place::Join
                | Place::JoinRight
                | Place::Aggregate
                | Place::Pivot
                | Place::GroupKey
                | Place::GroupKeyOfAColumn
                | Place::GroupKeyOfALiteral
                | Place::Having
        ),
    })
}

/// The call of a cell, written for Polars by hand: what the document of the cell makes of it.
fn native_call(entry: &Entry, single: u64, typed: bool, form: Form) -> Result<Expr, String> {
    let signed = whole_count(single)?;
    let count = if typed {
        match form {
            Form::Integer => lit(signed),
            Form::Dtyped => lit(signed).cast(DataType::Int64),
            Form::Float => lit(signed as f64),
            Form::Text => lit(signed.to_string()),
        }
    } else if pads(entry) {
        // A padding is given the column of lengths, as the document gives it.
        col("n")
    } else {
        col("n").first()
    };
    let bound = |typed_bound: Expr, column: &str| {
        if typed {
            typed_bound
        } else {
            col(column).first()
        }
    };
    Ok(match entry.id().as_str() {
        "polars.int_range" => int_range(lit(0), count, 1, DataType::Int64),
        "polars.repeat" => repeat(lit(1), count),
        "polars.linear_space" => linear_space(lit(0), lit(1), count, ClosedInterval::Both),
        "polars.date_range" => {
            let first = days_from_civil(2000, 1, 1);
            let day = |days: i64| lit(days as i32).cast(DataType::Date);
            date_range(
                Some(bound(day(first), "d0")),
                Some(bound(day(first + signed - 1), "d1")),
                Some(Duration::parse("1d")),
                None,
                ClosedWindow::Both,
            )
            .map_err(|error| error.to_string())?
        }
        "polars.datetime_range" => {
            let first = days_from_civil(2000, 1, 1) * 86_400_000;
            let moment = |milliseconds: i64| {
                lit(milliseconds * 1_000).cast(DataType::Datetime(TimeUnit::Microseconds, None))
            };
            datetime_range(
                Some(bound(moment(first), "t0")),
                Some(bound(moment(first + signed - 1), "t1")),
                Some(Duration::parse("1ms")),
                None,
                ClosedWindow::Both,
                None,
                None,
            )
            .map_err(|error| error.to_string())?
        }
        "polars.time_range" => {
            let time = |nanoseconds: i64| lit(nanoseconds).cast(DataType::Time);
            time_range(
                bound(time(0), "m0"),
                bound(time((signed - 1) * 1_000), "m1"),
                Duration::parse("1us"),
                ClosedWindow::Both,
            )
        }
        "Expr.str.pad_start" => col("s").str().pad_start(count, ' '),
        "Expr.str.pad_end" => col("s").str().pad_end(count, ' '),
        "Expr.str.zfill" => col("s").str().zfill(count),
        "Expr.str.splitn" => col("s").str().splitn(lit(","), single as usize),
        "Expr.str.split_exact" => col("s").str().split_exact(lit(","), single as usize),
        other => return Err(format!("the grid writes no call of {other} for Polars")),
    })
}

/// The step of a cell, written for Polars by hand.
fn native_plan(
    entry: &Entry,
    single: u64,
    typed: bool,
    shape: Shape,
    table: &DataFrame,
    rows: usize,
) -> Result<LazyFrame, String> {
    use polars::frame::PivotColumnNaming;

    let _ = rows;
    let text = pads(entry) || splits(entry);
    let expression = native_call(entry, single, typed, shape.form)?;
    let frame = table.clone().lazy();
    let other = || df!("s" => ["a", "bb", "ccc"]).expect("a table").lazy();
    let predicate = |expression: Expr| {
        if text {
            expression.str().len_chars().gt(lit(0))
        } else {
            expression.gt(lit(0))
        }
    };
    Ok(match shape.place {
        Place::Select => frame.select([expression]),
        Place::WithColumns => frame.with_columns([expression]),
        Place::Filter => frame.filter(predicate(expression)),
        Place::Sort => frame.sort_by_exprs([expression], SortMultipleOptions::default()),
        Place::Join => frame
            .join(
                other(),
                [expression],
                [col("s")],
                JoinArgs::new(JoinType::Inner),
            )
            .map_err(|error| error.to_string())?,
        Place::JoinRight => frame
            .join(
                other(),
                [col("s")],
                [expression],
                JoinArgs::new(JoinType::Inner),
            )
            .map_err(|error| error.to_string())?,
        Place::GroupKey => frame.group_by([expression]).agg([len()]),
        Place::GroupKeyOfAColumn => frame.group_by([expression]).agg([col("n").sum()]),
        Place::GroupKeyOfALiteral => frame.group_by([expression]).agg([lit(1).alias("out")]),
        Place::Having => frame
            .group_by([col("k")])
            .having(predicate(expression))
            .agg([len()]),
        Place::Aggregate => {
            let aggregate = if text { expression.first() } else { expression };
            frame.group_by([col("k")]).agg([aggregate])
        }
        Place::Partition => frame.select([col("n")
            .over([expression])
            .map_err(|error| error.to_string())?]),
        Place::Window => frame.select([expression
            .over([col("k")])
            .map_err(|error| error.to_string())?]),
        Place::Pivot => frame.pivot(
            cols(["s"]),
            std::sync::Arc::new(df!("s" => ["a", "bb", "ccc"]).expect("a table")),
            cols(["k"]),
            cols(["n"]),
            expression.first(),
            false,
            "_".into(),
            PivotColumnNaming::Auto,
        ),
    })
}

/// What Polars says of the step written by hand: the rows it gives, or the first line of what it
/// refuses with, or that it panics.
enum Said {
    Rows(usize),
    Refuses(String),
    Panics,
}

/// Whether the rows the engine's own plan of the step gives are those Polars gives of the step
/// written by hand, row for row where the place gives the rows an order (a select, a filter, a
/// sort and a window) and as sets of rows where a group, a join or a pivot makes it.
fn values_agree(built: &Built) -> Result<(), String> {
    use dageist_polars_fuzz::ask::{Connected, collect};

    let other = |name: &str| {
        (name == "other").then(|| df!("s" => ["a", "bb", "ccc"]).expect("a table").lazy())
    };
    let engine = collect(
        &built.document.steps()[0],
        0,
        &built.table,
        Connected::tables(&other),
        usize::MAX,
    )
    .map_err(|said| format!("the engine's own plan of it says {said}"))?;
    let polars = built
        .native
        .clone()
        .collect()
        .map_err(|error| error.to_string())?;
    let sorted = |frame: DataFrame| {
        let names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect();
        frame
            .sort(names, SortMultipleOptions::default().with_nulls_last(true))
            .unwrap_or(frame)
    };
    // A column is named by the bound a range wraps, which the document and the hand write alike
    // for a column and differently for a number typed in, so the columns are compared by place.
    let by_place = |mut frame: DataFrame| {
        let names: Vec<String> = (0..frame.width()).map(|at| format!("c{at}")).collect();
        frame
            .set_column_names(&names)
            .expect("as many names as columns");
        frame
    };
    if engine.width() != polars.width() {
        return Err("the engine's columns are not those of Polars".to_owned());
    }
    let (engine, polars) = (by_place(engine), by_place(polars));
    let agree = if built.ordered {
        engine.equals_missing(&polars)
    } else {
        sorted(engine).equals_missing(&sorted(polars))
    };
    if agree {
        Ok(())
    } else {
        Err("the engine's values are not those of Polars".to_owned())
    }
}

fn polars_says(plan: &LazyFrame) -> Said {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plan.clone().collect())) {
        Ok(Ok(rows)) => Said::Rows(rows.height()),
        Ok(Err(error)) => Said::Refuses(
            error
                .to_string()
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned(),
        ),
        Err(_) => Said::Panics,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// The walk takes it and Polars makes the values it counts.
    Agreed,
    /// A count one value of which passes the budget, typed in: the walk refuses it by the rule, and
    /// Polars is not asked.
    OverTheBudget,
    /// A total that passes the budget: the engine refuses the run with the limit, and the call
    /// makes no value.
    Refused,
    /// A cell under the budget that is not run, for Polars would take too long to make it.
    NotRun,
    /// A count written in a form that Polars or the walk refuses for no reason of the budget.
    Elsewhere,
    /// The walk refuses the call by a rule of the place it stands in, before any plan is made, where
    /// Polars refuses or panics on it too.
    Place,
    /// The walk refuses by a rule of its place what Polars takes: the engine is stricter, which is
    /// by design where the rule says why.
    Stricter,
    Unbuildable,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::OverTheBudget,
        Self::Refused,
        Self::NotRun,
        Self::Elsewhere,
        Self::Place,
        Self::Stricter,
        Self::Unbuildable,
        Self::Differs,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::OverTheBudget => "over the budget, judged from its count",
            Self::Refused => "over the budget, refused when it runs",
            Self::NotRun => "not run",
            Self::Elsewhere => "refused for another reason",
            Self::Place => "refused by a rule of its place",
            Self::Stricter => "engine stricter",
            Self::Unbuildable => "unbuildable",
            Self::Differs => "differs",
        }
    }

    fn is_agreed(self) -> bool {
        self == Self::Agreed
    }

    fn is_judged(self) -> bool {
        matches!(self, Self::Agreed | Self::Differs | Self::Stricter)
    }
}

#[derive(Clone)]
struct Verdict(Kind, String);

impl Outcome for Verdict {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

const WALK_DECIDED: &str = "the walk's words";
const ROWS_DECIDED: &str = "the rows";

fn other_inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine()
                .frame_from_lazy(df!("s" => ["a", "bb", "ccc"]).expect("a table").lazy()),
        )
        .expect("a first input");
    inputs
}

fn judge(point: &Point) -> Judged<Verdict> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| judged(point))).unwrap_or_else(
        |payload| {
            let said = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    payload
                        .downcast_ref::<&str>()
                        .map(|text| (*text).to_owned())
                })
                .unwrap_or_default();
            Judged::new(Verdict(
                Kind::Differs,
                format!("the judge panicked: {said}"),
            ))
        },
    )
}

fn judged(point: &Point) -> Judged<Verdict> {
    let entry = point.call.expect("a call");
    let count = point.count.expect("a count");
    let source = point.source.expect("a source");
    let shape = point.shape.expect("a shape");
    let rows = point.table.expect("a table");
    let built = match build(entry, count, source, shape, rows) {
        Ok(built) => built,
        Err(reason) => {
            return Judged::new(Verdict(Kind::Unbuildable, reason)).decided_by(WALK_DECIDED);
        }
    };
    let inputs = other_inputs();
    let single_over = built.single > built.most_single;
    let total_over = built.total > BYTES;
    match (source, single_over) {
        (Source::Typed, true) => {
            let walk = walked(&built.document, &built.table, &inputs);
            let said = rule_of(&walk);
            let verdict = if said.as_deref() == Some(RULE) {
                Verdict(
                    Kind::OverTheBudget,
                    "the walk refuses it by the rule".to_owned(),
                )
            } else if shape.form != Form::Integer
                && said
                    .as_deref()
                    .is_some_and(|said| said.starts_with("Polars("))
            {
                Verdict(
                    Kind::Elsewhere,
                    "Polars refuses a count so written".to_owned(),
                )
            } else if said.is_none() && shape.form != Form::Integer && makes_values(entry) {
                // The walk reads a count of a range or a repeat only where it is a whole number
                // with no dtype, and the builder of the call refuses the rest where it builds the
                // step, which no cell here runs: a builder that did not would ask Polars for it.
                Verdict(
                    Kind::OverTheBudget,
                    "the builder refuses a count so written, which the walk does not read"
                        .to_owned(),
                )
            } else if said.is_some() {
                Verdict(
                    Kind::Place,
                    "the walk refuses it by a rule of its place".to_owned(),
                )
            } else {
                Verdict(
                    Kind::Differs,
                    format!(
                        "{} are more than one value may make and the walk says {said:?}",
                        built.single
                    ),
                )
            };
            return Judged::new(verdict).decided_by(WALK_DECIDED);
        }
        (Source::Rows, true) if built.total > MOST_RUN => {
            return Judged::new(Verdict(
                Kind::Unbuildable,
                "a total of more than twice the bytes is never run".to_owned(),
            ))
            .decided_by(WALK_DECIDED);
        }
        _ => {}
    }
    if built.total > MOST_RUN {
        return Judged::new(Verdict(
            Kind::Unbuildable,
            "a total of more than twice the bytes is never run".to_owned(),
        ))
        .decided_by(WALK_DECIDED);
    }
    if built.fields > MOST_FIELDS_RUN && total_over {
        return Judged::new(Verdict(
            Kind::Unbuildable,
            "a struct of more fields than a run is asked to make is never run".to_owned(),
        ))
        .decided_by(WALK_DECIDED);
    }
    if built.fields > MOST_FIELDS_RUN {
        let walk = walked(&built.document, &built.table, &inputs);
        let verdict = match rule_of(&walk) {
            None => Verdict(Kind::NotRun, "a struct of that many fields".to_owned()),
            Some(said) if said != RULE => Verdict(
                Kind::Place,
                "the walk refuses it by a rule of its place".to_owned(),
            ),
            Some(said) => Verdict(
                Kind::Differs,
                format!("the walk refuses a total under the budget: {said}"),
            ),
        };
        return Judged::new(verdict).decided_by(WALK_DECIDED);
    }
    let report = match ran(&built.document, &built.table, &inputs) {
        Ok(report) => report,
        Err(said) => {
            return Judged::new(Verdict(
                Kind::Differs,
                format!("Polars panicked on a total of {}: {said}", built.total),
            ))
            .decided_by(ROWS_DECIDED);
        }
    };
    let came = came(&report);
    let expected_limit = if single_over {
        built.single_limit
    } else {
        built.total_limit
    };
    let verdict = if let Came::Else(said) = &came
        && (said.starts_with("the walk refuses it") || said == "NotCounted")
    {
        // Under the budget Polars is asked too: a rule of the place that Polars takes the call
        // under is the engine being stricter, and says why.
        match (single_over || total_over, polars_says(&built.native)) {
            (false, Said::Rows(_)) => {
                let rule = rule_of(&walked(&built.document, &built.table, &inputs));
                Verdict(
                    Kind::Stricter,
                    format!(
                        "the walk refuses by the rule {} what Polars takes",
                        rule.map_or_else(
                            || "none".to_owned(),
                            |rule| rule.chars().take(40).collect::<String>()
                        )
                    ),
                )
            }
            _ => Verdict(
                Kind::Place,
                "the walk refuses it by a rule of its place".to_owned(),
            ),
        }
    } else if single_over || total_over {
        match &came {
            Came::Limit(limit, requested) if *limit == expected_limit && *requested > 0 => {
                Verdict(Kind::Refused, "the run is refused by the limit".to_owned())
            }
            came => Verdict(
                Kind::Differs,
                format!(
                    "{} one value and {} in all; over the budget is true; the run came to {came:?}",
                    built.single, built.total
                ),
            ),
        }
    } else {
        // Under the budget the engine must say what Polars says of the call, written by hand.
        match (&came, polars_says(&built.native)) {
            (Came::Rows(kept), Said::Rows(rows)) if *kept == rows => match values_agree(&built) {
                Ok(()) => Verdict(Kind::Agreed, String::new()),
                Err(why) => Verdict(Kind::Differs, why),
            },
            (Came::Else(_), Said::Refuses(_)) => {
                Verdict(Kind::Elsewhere, "Polars refuses it too".to_owned())
            }
            (Came::Else(_), Said::Panics) => Verdict(
                Kind::Elsewhere,
                "Polars panics on it and the engine refuses it".to_owned(),
            ),
            (Came::Rows(_), Said::Panics) => Verdict(
                Kind::Differs,
                "Polars panics on it and the engine takes it".to_owned(),
            ),
            (Came::Rows(_), Said::Refuses(_)) => Verdict(
                Kind::Differs,
                "Polars refuses it and the engine takes it".to_owned(),
            ),
            (came, polars) => Verdict(
                Kind::Differs,
                format!(
                    "{} one value and {} in all; under the budget the run came to {came:?} and \
                     Polars says {}",
                    built.single,
                    built.total,
                    match polars {
                        Said::Rows(rows) => format!("{rows} rows"),
                        Said::Refuses(said) => format!("a refusal, {said}"),
                        Said::Panics => "a panic".to_owned(),
                    }
                ),
            ),
        }
    };
    Judged::new(verdict).decided_by(ROWS_DECIDED)
}

#[test]
fn a_call_that_makes_more_values_than_the_budget_is_refused_and_never_asked_of_polars() {
    const TEST: &str = "value_budget::a_call_that_makes_more_values_than_the_budget_is_refused_and_never_asked_of_polars";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        run_the_grid();
    });
}

/// What the grid says of a padding in a select, over `rows` rows, of `count` characters.
fn padding_cell(id: &str, count: u64, source: Source, rows: usize) -> Kind {
    let point = Point {
        call: Some(dageist_catalog::entry(id).expect("an entry")),
        count: Some(Count::Of(count)),
        source: Some(source),
        shape: Some(Shape {
            place: Place::Select,
            form: Form::Integer,
        }),
        table: Some(rows),
    };
    judge(&point).outcome().0
}

#[test]
fn a_short_padding_over_the_working_rows_agrees_and_a_long_one_over_many_rows_is_refused() {
    // zfill(12) over a hundred thousand rows is 1.2 million characters and 1.3 megabytes: Polars
    // makes it and the engine takes it, whether the length is typed in or held by the rows.
    for source in [Source::Typed, Source::Rows] {
        assert_eq!(
            padding_cell("Expr.str.zfill", 12, source, MAX_WORKING_ROWS),
            Kind::Agreed,
            "{source:?}"
        );
    }
    assert_eq!(
        padding_cell("Expr.str.pad_start", 12, Source::Typed, MAX_WORKING_ROWS),
        Kind::Agreed
    );
    // Eighty thousand characters over a thousand rows is eighty million bytes, counted at a hundred
    // and seventy-six million, which no one text passes: the engine refuses the run with the limit
    // of the bytes.
    assert_eq!(
        padding_cell("Expr.str.pad_start", 80_000, Source::Typed, 1000),
        Kind::Refused
    );
    // A million characters over ten thousand rows, or over the working rows, is ten gigabytes or
    // a hundred, which no cell asks Polars for: it is judged from its count.
    for rows in [10_000, MAX_WORKING_ROWS] {
        assert_eq!(
            padding_cell("Expr.str.pad_start", BUDGET, Source::Typed, rows),
            Kind::Unbuildable,
            "{rows}"
        );
    }
}

fn run_the_grid() {
    let known = vec![
        Known::new(
            Kind::OverTheBudget,
            Pattern::new().is("source", "typed in"),
            "one value of the count is more than a call may make, so that Polars is not asked to \
             make it: the cell is judged from its count, and the walk must refuse it by the rule",
        )
        .saying("the walk refuses it by the rule"),
        Known::new(
            Kind::OverTheBudget,
            Pattern::new().one_of(
                "shape",
                ["a select, as a float", "a select, as a text", "a select, with a dtype"],
            ),
            "one value of the count is more than a call may make, written as a float, a text or a \
             number of a dtype, which the walk does not read for a range or a repeat, so that it \
             is refused where the builder of the call builds the step, by the typed limit, and the \
             cell is not run: a builder that did not refuse it would ask Polars for it, so the \
             builder's own tests state the refusal",
        )
        .saying("the builder refuses a count so written, which the walk does not read"),
        Known::new(
            Kind::Refused,
            Pattern::new(),
            "the call makes more in all than the budget, over the rows, the groups or the values of \
             one value of the count, which the walk cannot know where it is the rows that multiply \
             it, so that the engine refuses the run with the limit it passed, where it builds the \
             call and before the call makes a value: Polars is asked for the arguments alone",
        )
        .saying("the run is refused by the limit"),
        Known::new(
            Kind::Elsewhere,
            Pattern::new(),
            "Polars refuses the call where it stands, or the count so written, and the engine \
             refuses it too: the cell asks Polars, written by hand with no check of the budget in \
             it, and the refusal is the same",
        )
        .saying("Polars refuses it too"),
        Known::new(
            Kind::Elsewhere,
            Pattern::new().one_of("shape", ["a select, as a float", "a select, as a text"]),
            "a count typed in as a float or a text is one Polars refuses where it is far past what \
             one value may make, with its own words, and the walk says them: the budget has no \
             part in the refusal",
        )
        .saying("Polars refuses a count so written"),
        Known::new(
            Kind::Elsewhere,
            Pattern::new()
                .is("call", "polars.repeat")
                .is("source", "the rows")
                .is("table", "no rows"),
            "the count of a repeat that the rows hold is the first value of a column of no rows, a \
             null, which Polars' streaming engine panics on once it is no literal, and the engine \
             refuses with Polars' own words for it",
        )
        .saying("Polars panics on it and the engine refuses it"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("shape", ["a filter", "a sort key", "a window's partition"])
                .is("count", "one"),
            "Polars broadcasts a count of one to the rows of a filter, a sort key or a partition, \
             and the walk refuses a count of values that the data or the arguments decide there \
             from the shape of the expression, whatever the number is, with the words of the \
             tables: the engine is stricter by design, where Polars skips a part",
        )
        .saying(
            "the walk refuses by the rule Polars(Rows): a count of values that the what Polars takes",
        ),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("shape", ["a filter", "a sort key", "a window's partition"])
                .is("count", "none")
                .is("table", "no rows"),
            "a count of none is as long as the rows of a table of no rows, which Polars takes in a \
             filter, a sort key or a partition, and the walk refuses a count of values that the \
             data or the arguments decide there from the shape of the expression, whatever the \
             number is, with the words of the tables: the engine is stricter by design, where \
             Polars skips a part",
        )
        .saying(
            "the walk refuses by the rule Polars(Rows): a count of values that the what Polars takes",
        ),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("shape", "with_columns")
                .is("count", "one"),
            "Polars broadcasts a count of one to the rows of an item of with_columns, and the rule \
             values-meet-in-count refuses a count of values that the data or the arguments decide \
             from the shape of the expression, whatever the number is: the engine is stricter by \
             design, where Polars skips a part",
        )
        .saying("the walk refuses by the rule values-meet-in-count what Polars takes"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("shape", "with_columns")
                .is("count", "none")
                .is("table", "no rows"),
            "a count of none is as long as the rows of a table of no rows, which Polars takes as an \
             item of with_columns, and the rule values-meet-in-count refuses a count of values that \
             the data or the arguments decide from the shape of the expression, whatever the \
             number is: the engine is stricter by design, where Polars skips a part",
        )
        .saying("the walk refuses by the rule values-meet-in-count what Polars takes"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("shape", "a window")
                .is("table", "no rows"),
            "a window over a table of no rows evaluates its input on no row, so that Polars takes \
             any count of values there, and the rule window-input-is-not-counted refuses a count \
             of values that the data or the arguments decide under a window, from the shape of the \
             expression, whatever the number is: the engine is stricter by design, where Polars \
             skips a part",
        )
        .saying("the walk refuses by the rule window-input-is-not-counted what Polars takes"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("shape", "a window")
                .is("count", "one"),
            "Polars broadcasts a count of one to the rows of a window, and the rule \
             window-input-is-not-counted refuses a count of values that the data or the arguments \
             decide under a window, from the shape of the expression, whatever the number is: the \
             engine is stricter by design, where Polars skips a part",
        )
        .saying("the walk refuses by the rule window-input-is-not-counted what Polars takes"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("shape", "a having")
                .is("table", "no rows"),
            "a having's predicate must give one value for each group by the rule \
             having-gives-one-value, from the shape of the expression, and a table of no rows has \
             no group, so that Polars takes any predicate over it: the engine is stricter by \
             design, where Polars skips a part",
        )
        .saying("the walk refuses by the rule having-gives-one-value what Polars takes"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("shape", "a select, as a text"),
            "the catalogue records that Polars casts a length written as a text to a number and \
             refuses one that is no number, as its tables measure it, and the walk refuses a text \
             for a length from that record, whatever the text is; Polars takes a text of a \
             number: the engine is stricter by design",
        )
        .saying(
            "the walk refuses by the rule Polars(Rows): conversion from `str` to ` what Polars takes",
        ),
        Known::new(
            Kind::NotRun,
            Pattern::new().one_of("call", ["Expr.str.splitn", "Expr.str.split_exact"]),
            "Polars makes a struct of as many fields as it is told, and takes seconds in a debug \
             build to make hundreds of thousands: the walk must take the count, and Polars is not \
             asked",
        )
        .saying("a struct of that many fields"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("call", "polars.date_range"),
            "a date range of a day for each value reaches the end of the calendar before it makes \
             the count, and no day of it is judged here",
        )
        .saying("no calendar holds so many days"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("call", "polars.datetime_range"),
            "a moment range of a millisecond for each value reaches the end of the calendar before \
             it makes the count",
        )
        .saying("no calendar holds so many milliseconds"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("call", "polars.time_range"),
            "a day holds only so many microseconds, and no time of day is before midnight",
        )
        .saying_one_of(&[
            "a day holds no more microseconds",
            "no time of day is before midnight",
        ]),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("call", ["Expr.str.splitn", "Expr.str.split_exact"]),
            "the number of fields is a number typed in, of the one form a whole number is given",
        )
        .saying_one_of(&[
            "the number of fields is a number typed in",
            "the number of fields is a number typed in as a whole number",
        ]),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("table", "no rows").is("source", "the rows"),
            "a table of no rows holds one null for every count the rows could hold, so that one \
             count, seven, stands for them in the cell of the null count",
        )
        .saying("a table of no rows holds the same null for every count the rows could hold"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("source", "the rows"),
            "the rows hold the count as a column, in no form of a number typed in",
        )
        .saying("the rows hold the count, in no form"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("call", ["Expr.str.splitn", "Expr.str.split_exact"]),
            "Polars makes a struct of as many fields as it is told, so that a run of a struct of \
             more than the budget by much is not asked of it, though the engine must refuse it",
        )
        .saying("a struct of more fields than a run is asked to make is never run"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new(),
            "a total of more than twice the bytes is never run, for a run that were not refused \
             would ask Polars to make more than a machine holds",
        )
        .saying("a total of more than twice the bytes is never run"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("shape", "a pivot's aggregate"),
            "a pivot makes a group of each key and each column it is given, so that the groups are \
             more than the rows and the count that fills the bytes of the rows is no edge there",
        )
        .saying("a pivot makes a group of each key and each column it is given"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("table", "100000 rows"),
            "the rows a set of working rows holds are run for a short padding in a select or \
             with_columns, which is what makes the characters in all pass what a column holds \
             and not the bytes; any other call is held by the tables of fewer rows",
        )
        .saying(
            "the rows a set of working rows holds are held in a select or with_columns of a padding",
        ),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "shape",
                ["a having", "a window", "a window's partition", "a pivot's aggregate"],
            ),
            "how many times a having, a window or a pivot evaluates a call is not a count of the \
             rows, so that a count that would pass the bytes in some of them and not in others has \
             no total to be judged by",
        )
        .saying(
            "how many times a place evaluates a call is not known, and the count would pass the \
             bytes in some of them and not in others",
        ),
        Known::new(
            Kind::Place,
            Pattern::new().one_of(
                "shape",
                [
                    "a filter",
                    "a sort key",
                    "a join key",
                    "a join key on the right",
                    "a group key",
                    "a group key, aggregating a column",
                    "a group key, aggregating a literal",
                    "a having",
                    "a window",
                    "a window's partition",
                    "a pivot's aggregate",
                    "with_columns",
                    "a select, as a float",
                    "a select, as a text",
                ],
            ),
            "the walk refuses the call by a rule of the place it stands in (a count of values that \
             the data decide may not end an expression there, a join key is elementwise, a having \
             gives one value for each group, a window takes a value as long as its group, a \
             pivot's aggregate names no column, the keys of a group by read a column, a float or a text is no whole count), which judges the call by its \
             shape and names no value of the count, so that no plan is made and the check of the \
             budget is not asked",
        )
        .saying("the walk refuses it by a rule of its place"),
    ];
    let size = calls().len() * counts().len() * sources().len() * shapes().len() * tables().len();
    let verdicts = Grid::<Point>::new("value-budget")
        .axis(calls(), |point, entry| point.call = Some(*entry))
        .axis(counts(), |point, count| point.count = Some(*count))
        .axis(sources(), |point, source| point.source = Some(*source))
        .axis(shapes(), |point, shape| point.shape = Some(*shape))
        .axis(tables(), |point, rows| point.table = Some(*rows))
        .judge(judge);
    // What fails the run is said by the default hook.
    drop(std::panic::take_hook());
    verdicts.assert_agree(&known, size / 20);
}
