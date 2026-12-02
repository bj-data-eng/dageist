//! The keys of a group by, each a call that makes values of what is typed in, alone, beside a column
//! or a literal, as an operand or an argument of a literal, in a condition, read per list, reduced to
//! one value and made of what is reduced, with every finish of a group by that reads a column, a
//! literal or nothing, over a table of no rows and of three.
//!
//! Polars' streaming engine plans the groups of a group by by sizing them from a column of the
//! table, and where no key reads one, one key is not one value and every aggregate reads none
//! either, as the count of the groups does, the projection has pruned the table to no column, and
//! the plan panics. Whether a key is one value is reckoned in order along the chain: a call that
//! makes the values may start the key or stand in it, a method of a list reads each list, an
//! aggregate in the middle of a chain gives one value that what follows makes another of, and a
//! condition is as many as its values are. The walk refuses a group by that goes on to count its
//! groups, where no key reads a column and the walk cannot tell every key is one value, by the rule
//! `group-keys-read-a-column`. The keys with a column, the keys that give one value and the group by
//! that aggregates a column or a literal are Polars' to take, and the cells ask it of each. Every
//! call makes three values.

use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Counting, Entry};
use dageist_editor::document::Document;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{
    call, chain, column, column_then, document, dtype, grouping, many, named, text as text_of,
    whole,
};
use polars::lazy::dsl::{date_range, time_range};
use polars::prelude::{
    ClosedInterval, ClosedWindow, DataType, Duration, Expr, TimeUnit, col, datetime_range,
    int_range, len, linear_space, lit, repeat, when,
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
    /// The length of the lists that the call's values, cast to text, split into.
    ListLenOfTextOfCall,
    /// The largest of the lists that the call's values, cast to text, split into.
    ListMaxOfTextOfCall,
    /// A condition that the call is compared in, of one value and another.
    WhenCallIsTheCondition,
    /// A condition whose value is the call.
    WhenCallIsTheValue,
    /// A condition whose other value is the call.
    WhenCallIsTheOtherwise,
    /// A condition that the sum of the call is compared in.
    WhenSumIsTheCondition,
    /// A condition whose value is the sum of the call.
    WhenSumIsTheValue,
    /// A condition whose other value is the sum of the call.
    WhenSumIsTheOtherwise,
    /// The absolute value of the sum of the call.
    AbsOfSum,
    /// The sum of the call, a literal added to it.
    SumPlusLiteral,
    /// The largest of the call, a literal added to it.
    MaxPlusLiteral,
    /// The first of the call, a literal added to it.
    FirstPlusLiteral,
    /// The sum of the call, the sum of the call added to it.
    SumPlusSum,
    /// The sum of the call, the call added to it.
    SumPlusCall,
    /// A literal that the call replaces by the call.
    LiteralReplacedByCall,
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
            (
                "the length of the lists of the call's text",
                Keys::ListLenOfTextOfCall,
            ),
            (
                "the largest of the lists of the call's text",
                Keys::ListMaxOfTextOfCall,
            ),
            (
                "a condition the call is compared in",
                Keys::WhenCallIsTheCondition,
            ),
            ("a condition of the call", Keys::WhenCallIsTheValue),
            (
                "a condition of one value or the call",
                Keys::WhenCallIsTheOtherwise,
            ),
            (
                "a condition the sum of the call is compared in",
                Keys::WhenSumIsTheCondition,
            ),
            (
                "a condition of the sum of the call",
                Keys::WhenSumIsTheValue,
            ),
            (
                "a condition of one value or the sum of the call",
                Keys::WhenSumIsTheOtherwise,
            ),
            ("the absolute value of the sum of the call", Keys::AbsOfSum),
            ("the sum of the call and a literal", Keys::SumPlusLiteral),
            (
                "the largest of the call and a literal",
                Keys::MaxPlusLiteral,
            ),
            (
                "the first of the call and a literal",
                Keys::FirstPlusLiteral,
            ),
            (
                "the sum of the call and the sum of the call",
                Keys::SumPlusSum,
            ),
            ("the sum of the call and the call", Keys::SumPlusCall),
            (
                "a literal replaced by the call",
                Keys::LiteralReplacedByCall,
            ),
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

/// The condition of `predicate`, which gives `then` where it holds and `otherwise` where it does not.
fn when_json(predicate: Value, then: Value, otherwise: Value) -> Value {
    chain(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        vec![
            call("When.then", json!({ "statement": then })),
            call("Then.otherwise", json!({ "statement": otherwise })),
        ],
    )
}

/// A flag typed in.
fn flag(flag: bool) -> Value {
    chain(
        call("polars.lit", json!({ "value": { "flag": flag } })),
        vec![],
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
        Keys::ListLenOfTextOfCall | Keys::ListMaxOfTextOfCall => {
            let last = if keys == Keys::ListLenOfTextOfCall {
                "Expr.list.len"
            } else {
                "Expr.list.max"
            };
            let text = with_link(json, "Expr.cast", json!({ "dtype": dtype("String") }));
            let split = with_link(text, "Expr.str.split", json!({ "by": text_of(" ") }));
            let split_native = native.cast(DataType::String).str().split(lit(" "));
            let (listed, native) = if keys == Keys::ListLenOfTextOfCall {
                (with_link(split, last, json!({})), split_native.list().len())
            } else {
                (with_link(split, last, json!({})), split_native.list().max())
            };
            (
                by(vec![], vec![("made", listed)]),
                vec![native.alias("made")],
            )
        }
        Keys::WhenCallIsTheCondition => (
            by(
                vec![],
                vec![(
                    "made",
                    when_json(
                        with_link(json, "Expr.gt", json!({ "other": whole(1) })),
                        whole(1),
                        whole(2),
                    ),
                )],
            ),
            vec![
                when(native.gt(lit(1)))
                    .then(lit(1))
                    .otherwise(lit(2))
                    .alias("made"),
            ],
        ),
        Keys::WhenCallIsTheValue => (
            by(
                vec![],
                vec![("made", when_json(flag(true), json, whole(2)))],
            ),
            vec![when(lit(true)).then(native).otherwise(lit(2)).alias("made")],
        ),
        Keys::WhenCallIsTheOtherwise => (
            by(
                vec![],
                vec![("made", when_json(flag(true), whole(1), json))],
            ),
            vec![when(lit(true)).then(lit(1)).otherwise(native).alias("made")],
        ),
        Keys::WhenSumIsTheCondition => (
            by(
                vec![],
                vec![(
                    "made",
                    when_json(
                        with_link(
                            with_link(json, "Expr.sum", json!({})),
                            "Expr.gt",
                            json!({ "other": whole(1) }),
                        ),
                        whole(1),
                        whole(2),
                    ),
                )],
            ),
            vec![
                when(native.sum().gt(lit(1)))
                    .then(lit(1))
                    .otherwise(lit(2))
                    .alias("made"),
            ],
        ),
        Keys::WhenSumIsTheValue => (
            by(
                vec![],
                vec![(
                    "made",
                    when_json(flag(true), with_link(json, "Expr.sum", json!({})), whole(2)),
                )],
            ),
            vec![
                when(lit(true))
                    .then(native.sum())
                    .otherwise(lit(2))
                    .alias("made"),
            ],
        ),
        Keys::WhenSumIsTheOtherwise => (
            by(
                vec![],
                vec![(
                    "made",
                    when_json(flag(true), whole(1), with_link(json, "Expr.sum", json!({}))),
                )],
            ),
            vec![
                when(lit(true))
                    .then(lit(1))
                    .otherwise(native.sum())
                    .alias("made"),
            ],
        ),
        Keys::AbsOfSum => (
            by(
                vec![],
                vec![(
                    "made",
                    with_link(
                        with_link(json, "Expr.sum", json!({})),
                        "Expr.abs",
                        json!({}),
                    ),
                )],
            ),
            vec![native.sum().abs().alias("made")],
        ),
        Keys::SumPlusLiteral => (
            by(
                vec![],
                vec![(
                    "made",
                    with_link(
                        with_link(json, "Expr.sum", json!({})),
                        "Expr.add",
                        json!({ "other": whole(1) }),
                    ),
                )],
            ),
            vec![(native.sum() + lit(1)).alias("made")],
        ),
        Keys::MaxPlusLiteral => (
            by(
                vec![],
                vec![(
                    "made",
                    with_link(
                        with_link(json, "Expr.max", json!({})),
                        "Expr.add",
                        json!({ "other": whole(1) }),
                    ),
                )],
            ),
            vec![(native.max() + lit(1)).alias("made")],
        ),
        Keys::FirstPlusLiteral => (
            by(
                vec![],
                vec![(
                    "made",
                    with_link(
                        with_link(json, "Expr.first", json!({})),
                        "Expr.add",
                        json!({ "other": whole(1) }),
                    ),
                )],
            ),
            vec![(native.first() + lit(1)).alias("made")],
        ),
        Keys::SumPlusSum => {
            let (other, other_native) = made(entry)?;
            (
                by(
                    vec![],
                    vec![(
                        "made",
                        with_link(
                            with_link(json, "Expr.sum", json!({})),
                            "Expr.add",
                            json!({ "other": with_link(other, "Expr.sum", json!({})) }),
                        ),
                    )],
                ),
                vec![(native.sum() + other_native.sum()).alias("made")],
            )
        }
        Keys::SumPlusCall => {
            let (other, other_native) = made(entry)?;
            (
                by(
                    vec![],
                    vec![(
                        "made",
                        with_link(
                            with_link(json, "Expr.sum", json!({})),
                            "Expr.add",
                            json!({ "other": other }),
                        ),
                    )],
                ),
                vec![(native.sum() + other_native).alias("made")],
            )
        }
        Keys::LiteralReplacedByCall => {
            let (other, other_native) = made(entry)?;
            (
                by(
                    vec![],
                    vec![(
                        "made",
                        chain(
                            call("polars.lit", json!({ "value": { "integer": 1 } })),
                            vec![call("Expr.replace", json!({ "old": json, "new": other }))],
                        ),
                    )],
                ),
                vec![lit(1).replace(native, other_native).alias("made")],
            )
        }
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
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("keys", "a condition the sum of the call is compared in")
                .is("finish", "len"),
            "the walk cannot work out the count of a condition whose predicate holds an aggregate of the \
             call beside values that are one each, so it cannot tell the key is one value, which Polars \
             plans as one, and the rule refuses a key that reads no column and that the walk cannot tell \
             is one value: stricter by design",
        )
        .saying("group-keys-read-a-column"),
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
