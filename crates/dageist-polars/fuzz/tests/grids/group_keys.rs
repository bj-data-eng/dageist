//! The keys of a group by, each a call that makes values of what is typed in, alone, beside a column
//! or a literal, as an operand or an argument of a literal, and reduced to one value, with every
//! finish of a group by that reads a column, a literal or nothing, over a table of no rows and of
//! three.
//!
//! Polars' streaming engine plans the groups of a group by by sizing them from a column of the
//! table, and where no key reads one, one key is not one value and every aggregate reads none
//! either, as the count of the groups does, the projection has pruned the table to no column, and
//! the plan panics. The call that makes the values may start the key or stand in it, as an operand or
//! an argument of a literal that a method follows. The walk refuses a group by that goes on to count
//! its groups, where no key reads a column and one is not one value, by the rule
//! `group-keys-read-a-column`. The keys with a column, the keys that give one value (the sum or the
//! first of the call, a literal) and the group by that aggregates a column or a literal are Polars'
//! to take, and the cells ask it of each. Every call makes three values.

use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Counting, Entry};
use dageist_editor::document::Document;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{
    call, chain, column, column_then, document, grouping, many, named, whole,
};
use polars::lazy::dsl::{date_range, time_range};
use polars::prelude::{
    ClosedInterval, ClosedWindow, DataType, Duration, Expr, TimeUnit, col, datetime_range,
    int_range, len, linear_space, lit, repeat,
};
use serde_json::{Value, json};

use super::panic_support::{Cell, Kind, Verdict, polars_says, ran, sort, tables};
use super::support;

/// The days from 1970-01-01 to 2000-01-01.
const DAYS_TO_2000: i32 = 10_957;

/// How the keys of the group by are made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keys {
    /// The call alone.
    Alone,
    /// A literal and the call.
    LiteralAndCall,
    /// A column of the table and the call.
    ColumnAndCall,
    /// A literal that the call is added to, which makes the sum the call's values.
    LiteralAddedToCall,
    /// The call, a literal added to it.
    CallAddedToLiteral,
    /// A literal that the call fills the nulls of.
    LiteralFilledByCall,
    /// A literal that the call gathers the places of.
    LiteralGatheredByCall,
    /// A literal that the call clips from above.
    LiteralClippedByCall,
    /// The first value of the call, taken as `head(1)` takes it.
    HeadOfCall,
    /// The call, summed to one value.
    SumOfCall,
    /// The first value of the call.
    FirstOfCall,
    /// A literal that the sum of the call is added to.
    LiteralAddedToSumOfCall,
    /// A column of the table that the call is added to.
    ColumnAddedToCall,
    /// A column of the table alone, which no call makes.
    ColumnAlone,
    /// A literal alone, which no call makes.
    LiteralAlone,
}

/// What finishes the group by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Finish {
    /// The count of the groups, which reads no column.
    Len,
    /// The sum of a column of the table.
    OfAColumn,
    /// A literal, which reads no column.
    OfALiteral,
    /// No aggregate.
    OfNone,
}

#[derive(Default)]
struct Point {
    call: Option<&'static Entry>,
    keys: Option<Keys>,
    finish: Option<Finish>,
    rows: Option<usize>,
}

/// The entries of the catalogue that make a count of values of their arguments: a range, a repeat
/// and a linear space.
fn calls() -> Choices<&'static Entry> {
    let mut axis = Choices::new("call");
    for entry in dageist_catalog::entries() {
        if Counting::of(entry, &[]) == Some(Counting::TheArguments) {
            axis = axis.with(entry.id().as_str().to_owned(), entry);
        }
    }
    axis
}

fn keys() -> Choices<Keys> {
    Choices::of(
        "keys",
        [
            ("the call alone", Keys::Alone),
            ("a literal and the call", Keys::LiteralAndCall),
            ("a column and the call", Keys::ColumnAndCall),
            (
                "a literal that the call is added to",
                Keys::LiteralAddedToCall,
            ),
            ("the call, a literal added to it", Keys::CallAddedToLiteral),
            ("a literal filled by the call", Keys::LiteralFilledByCall),
            (
                "a literal gathered by the call",
                Keys::LiteralGatheredByCall,
            ),
            ("a literal clipped by the call", Keys::LiteralClippedByCall),
            ("the head of the call", Keys::HeadOfCall),
            ("the sum of the call", Keys::SumOfCall),
            ("the first of the call", Keys::FirstOfCall),
            (
                "a literal added to the sum of the call",
                Keys::LiteralAddedToSumOfCall,
            ),
            ("a column added to the call", Keys::ColumnAddedToCall),
            ("a column alone", Keys::ColumnAlone),
            ("a literal alone", Keys::LiteralAlone),
        ],
    )
}

fn finishes() -> Choices<Finish> {
    Choices::of(
        "finish",
        [
            ("len", Finish::Len),
            ("an aggregate of a column", Finish::OfAColumn),
            ("an aggregate of a literal", Finish::OfALiteral),
            ("no aggregate", Finish::OfNone),
        ],
    )
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

/// A date of the year 2000, typed in as the document says it.
fn date(day: i64) -> Value {
    chain(
        call(
            "polars.date",
            json!({ "year": whole(2000), "month": whole(1), "day": whole(day) }),
        ),
        vec![],
    )
}

/// A moment of the first of January 2000, a number of microseconds in.
fn moment(microseconds: i64) -> Value {
    chain(
        call(
            "polars.datetime",
            json!({
                "year": whole(2000),
                "month": whole(1),
                "day": whole(1),
                "microsecond": whole(microseconds),
            }),
        ),
        vec![],
    )
}

/// A time of day, a number of microseconds in.
fn time_of_day(microseconds: i64) -> Value {
    chain(
        call("polars.time", json!({ "microsecond": whole(microseconds) })),
        vec![],
    )
}

fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

/// The call of `entry` that makes three values, as the document says it and written for Polars.
fn made(entry: &Entry) -> Result<(Value, Expr), String> {
    let calls = |id: &str, arguments: Value| chain(call(id, arguments), vec![]);
    let moment_of = |microseconds: i64| {
        lit(microseconds).cast(DataType::Datetime(TimeUnit::Microseconds, None))
    };
    Ok(match entry.id().as_str() {
        "polars.int_range" => (
            calls(
                "polars.int_range",
                json!({ "start": whole(0), "end": whole(3) }),
            ),
            int_range(lit(0), lit(3), 1, DataType::Int64),
        ),
        "polars.repeat" => (
            calls("polars.repeat", json!({ "value": whole(1), "n": whole(3) })),
            repeat(lit(1), lit(3)),
        ),
        "polars.linear_space" => (
            calls(
                "polars.linear_space",
                json!({ "start": whole(0), "end": whole(1), "num_samples": whole(3) }),
            ),
            linear_space(lit(0), lit(1), lit(3), ClosedInterval::Both),
        ),
        "polars.date_range" => (
            calls(
                "polars.date_range",
                json!({ "start": date(1), "end": date(3), "interval": interval("1d") }),
            ),
            date_range(
                Some(lit(DAYS_TO_2000).cast(DataType::Date)),
                Some(lit(DAYS_TO_2000 + 2).cast(DataType::Date)),
                Some(Duration::parse("1d")),
                None,
                ClosedWindow::Both,
            )
            .map_err(|error| error.to_string())?,
        ),
        "polars.datetime_range" => {
            let first = i64::from(DAYS_TO_2000) * 86_400_000_000;
            (
                calls(
                    "polars.datetime_range",
                    json!({
                        "start": moment(0),
                        "end": moment(2_000),
                        "interval": interval("1ms"),
                    }),
                ),
                datetime_range(
                    Some(moment_of(first)),
                    Some(moment_of(first + 2_000)),
                    Some(Duration::parse("1ms")),
                    None,
                    ClosedWindow::Both,
                    None,
                    None,
                )
                .map_err(|error| error.to_string())?,
            )
        }
        "polars.time_range" => (
            calls(
                "polars.time_range",
                json!({
                    "start": time_of_day(0),
                    "end": time_of_day(2),
                    "interval": interval("1us"),
                }),
            ),
            time_range(
                lit(0).cast(DataType::Time),
                lit(2_000).cast(DataType::Time),
                Duration::parse("1us"),
                ClosedWindow::Both,
            ),
        ),
        other => return Err(format!("the grid writes no call of {other} for Polars")),
    })
}

/// The expression `expression` followed by the call `entry` given `arguments`.
fn with_link(expression: Value, entry: &str, arguments: Value) -> Value {
    let mut links = expression["expression"]["then"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    links.push(call(entry, arguments));
    chain(expression["expression"]["start"].clone(), links)
}

/// The literal 1, followed by the call `entry` given `other` as the parameter `parameter`.
fn on_literal(entry: &str, parameter: &str, other: Value) -> Value {
    chain(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![call(entry, json!({ parameter: other }))],
    )
}

/// The arguments of `group_by` that give the keys of the cell, as the document says them, and the
/// keys written for Polars, in the order the call gives them: those given by position, then those given
/// by name. The keys that are made of values typed in are named, apart from one another, as the
/// document names what it makes, so that no cell is refused for two keys of one name.
fn keys_of(entry: &Entry, keys: Keys) -> Result<(Value, Vec<Expr>), String> {
    let (json, native) = made(entry)?;
    let native = native.alias("made");
    let by = |positional: Vec<Value>, named_keys: Vec<(&str, Value)>| {
        let mut arguments = serde_json::Map::new();
        if !positional.is_empty() {
            arguments.insert("by".to_owned(), many(positional));
        }
        if !named_keys.is_empty() {
            arguments.insert("named_by".to_owned(), named(named_keys));
        }
        Value::Object(arguments)
    };
    Ok(match keys {
        Keys::Alone => (by(vec![], vec![("made", json)]), vec![native]),
        Keys::LiteralAndCall => (
            by(vec![], vec![("typed", whole(1)), ("made", json)]),
            vec![lit(1).alias("typed"), native],
        ),
        Keys::ColumnAndCall => (
            by(vec![column("n")], vec![("made", json)]),
            vec![col("n"), native],
        ),
        Keys::LiteralAddedToCall => (
            by(
                vec![],
                vec![("made", on_literal("Expr.add", "other", json))],
            ),
            vec![(lit(1) + native).alias("made")],
        ),
        Keys::CallAddedToLiteral => (
            by(
                vec![],
                vec![(
                    "made",
                    with_link(json, "Expr.add", json!({ "other": whole(1) })),
                )],
            ),
            vec![(native + lit(1)).alias("made")],
        ),
        Keys::LiteralFilledByCall => (
            by(
                vec![],
                vec![("made", on_literal("Expr.fill_null", "value", json))],
            ),
            vec![lit(1).fill_null(native).alias("made")],
        ),
        Keys::LiteralGatheredByCall => (
            by(
                vec![],
                vec![("made", on_literal("Expr.gather", "indices", json))],
            ),
            vec![lit(1).gather(native, false).alias("made")],
        ),
        Keys::LiteralClippedByCall => (
            by(
                vec![],
                vec![("made", on_literal("Expr.clip", "upper_bound", json))],
            ),
            vec![lit(1).clip_max(native).alias("made")],
        ),
        Keys::HeadOfCall => (
            by(
                vec![],
                vec![(
                    "made",
                    with_link(json, "Expr.head", json!({ "n": whole(1) })),
                )],
            ),
            vec![native.slice(lit(0), lit(1)).alias("made")],
        ),
        Keys::SumOfCall => (
            by(
                vec![],
                vec![("made", with_link(json, "Expr.sum", json!({})))],
            ),
            vec![native.sum().alias("made")],
        ),
        Keys::FirstOfCall => (
            by(
                vec![],
                vec![("made", with_link(json, "Expr.first", json!({})))],
            ),
            vec![native.first().alias("made")],
        ),
        Keys::LiteralAddedToSumOfCall => (
            by(
                vec![],
                vec![(
                    "made",
                    on_literal("Expr.add", "other", with_link(json, "Expr.sum", json!({}))),
                )],
            ),
            vec![(lit(1) + native.sum()).alias("made")],
        ),
        Keys::ColumnAddedToCall => (
            by(
                vec![],
                vec![(
                    "made",
                    chain(
                        call("polars.col", json!({ "name": { "columns": ["n"] } })),
                        vec![call("Expr.add", json!({ "other": json }))],
                    ),
                )],
            ),
            vec![(col("n") + native).alias("made")],
        ),
        Keys::ColumnAlone => (by(vec![column("n")], vec![]), vec![col("n")]),
        Keys::LiteralAlone => (
            by(vec![], vec![("typed", whole(1))]),
            vec![lit(1).alias("typed")],
        ),
    })
}

fn finish_of(finish: Finish) -> (Vec<Value>, Vec<Expr>) {
    match finish {
        Finish::Len => (vec![call("LazyGroupBy.len", json!({}))], vec![len()]),
        Finish::OfAColumn => (
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![column_then("m", vec![call("Expr.sum", json!({}))])]) }),
            )],
            vec![col("m").sum()],
        ),
        Finish::OfALiteral => (
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", whole(1))]) }),
            )],
            vec![lit(1).alias("out")],
        ),
        Finish::OfNone => (vec![call("LazyGroupBy.agg", json!({}))], Vec::new()),
    }
}

fn cell(point: &Point) -> Result<Cell, String> {
    let entry = point.call.expect("a call");
    let (arguments, native_keys) = keys_of(entry, point.keys.expect("keys"))?;
    let (then, aggregates) = finish_of(point.finish.expect("a finish"));
    let (table, other) = tables(&[], &[], point.rows.expect("a table"));
    let written = document(vec![grouping("s", arguments, then)]);
    let document = Document::read(&written, dageist_polars_fuzz::asked_policy())
        .map_err(|error| format!("not a document: {error}"))?;
    let native = polars::prelude::IntoLazy::lazy(table.clone())
        .group_by(native_keys)
        .agg(aggregates);
    Ok(Cell {
        document,
        table,
        other,
        native,
    })
}

fn judged(point: &Point) -> Judged<Verdict> {
    let cell = match cell(point) {
        Ok(cell) => cell,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let engine = ran(&cell);
    let polars = polars_says(&cell.native);
    Judged::new(sort(
        &cell,
        Context::step(Outer::GroupKey),
        &engine,
        Some(&polars),
    ))
    .decided_by("the rows")
}

fn known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("keys", ["a column and the call", "a column added to the call"])
                .is("table", "3 rows"),
            "the call makes as many values as the table has rows, which Polars takes beside a column or \
             added to one, and the walk refuses a count of values that the data or the arguments \
             decide beside a column by the rule values-meet-in-count, whatever the count is: \
             stricter by design",
        )
        .saying("values-meet-in-count"),
    ]
}

#[test]
fn a_group_by_of_keys_typed_in_is_held_to_polars_beside_every_finish() {
    const TEST: &str =
        "group_keys::a_group_by_of_keys_typed_in_is_held_to_polars_beside_every_finish";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = Grid::<Point>::new("group-keys")
            .axis(calls(), |point, entry| point.call = Some(*entry))
            .axis(keys(), |point, keys| point.keys = Some(*keys))
            .axis(finishes(), |point, finish| point.finish = Some(*finish))
            .axis(rows(), |point, rows| point.rows = Some(*rows))
            .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 40);
    });
}
