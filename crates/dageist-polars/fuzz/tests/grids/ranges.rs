//! This file holds standalone grids of the range functions and of `repeat`.
//!
//! Keep the frame of seven rows. Its group lengths are four, two and one, and a count that is read
//! from its rows gives three.

use std::collections::BTreeMap;

use dageist_catalog::allowed::Count;
use dageist_editor::document::{Document, Report, WalkedExpression};
use dageist_engine_contract::RefusalSource;
use dageist_engine_contract::{Inputs, ListOrigin, Segment, StepRows, TimeZonePolicy};
use dageist_fuzz::grid::{
    Choices, Grid, Judged, Kind as GridKind, Known, Outcome as GridOutcome, Pattern,
};
use dageist_polars::polars_types::from_polars_scalar;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{
    call, column as field, column_then as col_then, document, expression_from, integer_literal,
    many, step,
};
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::{fixture_engine, with_engine};
use polars::prelude::*;
use serde_json::{Value, json};

/// The table: a column of each dtype a range is given, of seven rows.
fn frame() -> DataFrame {
    let ints = |name: &str| Series::new(name.into(), [4_i64, 5, 6, 7, 1, 2, 3]);
    let cast = |name: &str, dtype: DataType| {
        ints(name)
            .cast(&dtype)
            .unwrap_or_else(|error| panic!("integers cast to {dtype}: {error}"))
    };
    // A list of one integer in each row, and an array of two.
    let lists = Series::new(
        "l".into(),
        [4_i64, 5, 6, 7, 1, 2, 3].map(|number| Series::new("".into(), [number])),
    );
    let arrays = Series::new(
        "arr".into(),
        [4_i64, 5, 6, 7, 1, 2, 3].map(|number| Series::new("".into(), [number, number + 1])),
    )
    .cast(&DataType::Array(Box::new(DataType::Int64), 2))
    .expect("lists of two cast to arrays of two");
    // A struct of one field, which Polars casts to the dtype of the field.
    let structs = StructChunked::from_series("st".into(), 7, [ints("x")].iter())
        .expect("a struct of one field")
        .into_series();
    DataFrame::new(
        7,
        vec![
            structs.into(),
            lists.into(),
            arrays.into(),
            ints("a").into(),
            // The number of values of a count that the data decide: three, which no row count is.
            Series::new("n".into(), [3_i64; 7]).into(),
            Series::new("x".into(), [0.5_f64, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5]).into(),
            Series::new("k".into(), [1_i64, 1, 1, 1, 2, 2, 3]).into(),
            Series::new("f".into(), [true, false, true, true, false, true, true]).into(),
            Series::new("s".into(), ["x", "y", "z", "x", "y", "z", "x"]).into(),
            cast("dt", DataType::Datetime(TimeUnit::Microseconds, None)).into(),
            cast("d", DataType::Date).into(),
            cast("tm", DataType::Time).into(),
            cast("dur", DataType::Duration(TimeUnit::Microseconds)).into(),
        ],
    )
    .expect("columns of seven rows")
}

/// The table that a join takes: `rk` holds integers.
fn other_table() -> DataFrame {
    df!("ra" => ["x", "y", "z"], "rk" => [1_i64, 2, 3]).expect("the other table")
}

/// The connected value, which Polars meets as a literal of its dtype.
fn connected_value() -> Scalar {
    Scalar::new(DataType::Int64, AnyValue::Int64(5))
}

/// The connected list, which Polars meets as a literal of its dtype.
fn connected_list() -> Series {
    Series::new("lst".into(), [3_i64, 1, 2, 5])
}

fn inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_parameter(
            "v",
            from_polars_scalar(&connected_value()).expect("a supported fixture scalar"),
        )
        .expect("a value");
    inputs
        .add_list(
            "lst",
            ListOrigin::Parameter,
            fixture_engine().connected_column_from_native(connected_list()),
        )
        .expect("a list");
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame_from_lazy(other_table().lazy()),
        )
        .expect("a first input");
    inputs
}

/// What the step engine reported of a step, and what Polars said of it when asked apart from the
/// engine, which does not run a step the walk refuses.
struct Ran {
    report: Report,
    polars: Said,
    /// How many rows Polars gave, where it executed the step.
    polars_rows: Option<usize>,
    decided_by: &'static str,
}

/// What Polars says of the step of `document` on the table: its schema, and, where `rows` is
/// asked for, its first rows.
fn polars_asked(document: &Document, rows: bool) -> (Said, Option<usize>, &'static str) {
    let (tables, literals) = (
        |name: &str| (name == "other").then(|| other_table().lazy()),
        |name: &str| match name {
            "v" => Some(polars::prelude::lit(connected_value())),
            "lst" => Some(polars::prelude::lit(connected_list())),
            _ => None,
        },
    );
    let connected = Connected::new(&tables, &literals);
    let step = &document.steps()[0];
    ask::guarded(step, || {
        let Some(resolved) = ask::resolve_schema(step, 0, &frame(), connected) else {
            return (
                Said::Refuses("the step cannot be asked".to_owned()),
                None,
                "the schema",
            );
        };
        if let Err(refused) = resolved.schema {
            return (Said::Refuses(refused.reason), None, "the schema");
        }
        if !rows {
            return (Said::Accepts, None, "the schema");
        }
        match ask::collect(step, 0, &frame(), connected, 100) {
            Ok(collected) => (Said::Accepts, Some(collected.height()), "the rows"),
            Err(reason) => (Said::Refuses(reason), None, "the rows"),
        }
    })
}

/// The document of the one step `entry` given `arguments`, run on the table.
fn run(entry: &str, arguments: Value) -> Ran {
    let document = Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let report = with_engine(|context| {
        document.run_on(
            &inputs(),
            &fixture_engine().working_rows_from_native(frame()),
            context,
        )
    })
    .expect("the table has a schema");
    let (polars, polars_rows, decided_by) = polars_asked(&document, true);
    Ran {
        report,
        polars,
        polars_rows,
        decided_by,
    }
}

/// The report of the step with the schema resolved and no execution, which a range of more values
/// than Polars holds is asked of.
fn resolve_schema(entry: &str, arguments: Value) -> Ran {
    let document = Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let report = with_engine(|context| {
        document.run_frame(
            &inputs(),
            &fixture_engine().frame_from_lazy(frame().lazy()),
            context,
        )
    })
    .expect("the table has a schema");
    let (polars, polars_rows, decided_by) = polars_asked(&document, false);
    Ran {
        report,
        polars,
        polars_rows,
        decided_by,
    }
}

fn select_of(items: Vec<Value>) -> Ran {
    run("LazyFrame.select", json!({ "exprs": many(items) }))
}

/// The expression of the `at`th item of the select, with what the walk says of it.
fn item(ran: &Ran, at: usize) -> &WalkedExpression {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(at)];
    ran.report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .unwrap_or_else(|| panic!("the walk holds no item {at}"))
}

/// What Polars and the walk say of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    /// Polars executes the step, or the walk refuses no part of it.
    Accepts,
    /// It is refused, with the words or the rule that refuse it.
    Refuses(String),
}

impl Said {
    const fn accepts(&self) -> bool {
        matches!(self, Self::Accepts)
    }
}

fn first_line(text: &impl ToString) -> String {
    text.to_string()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn walk_says(ran: &Ran) -> Said {
    match ran.report.steps()[0].walk().refusal() {
        None => Said::Accepts,
        Some(refusal) => Said::Refuses(match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            _ => first_line(&refusal.refusal().reason()),
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Agreed,
    Differs,
    DebugPanic,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[Self::Agreed, Self::Differs, Self::DebugPanic];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::Differs => "differs",
            Self::DebugPanic => "panicked",
        }
    }

    fn is_agreed(self) -> bool {
        self == Self::Agreed
    }

    fn is_judged(self) -> bool {
        true
    }
}

#[derive(Clone)]
enum Verdict {
    Agreed,
    Differs(String),
    DebugPanic(String),
}

impl GridOutcome for Verdict {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        match self {
            Self::Agreed => Kind::Agreed,
            Self::Differs(_) => Kind::Differs,
            Self::DebugPanic(_) => Kind::DebugPanic,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::Agreed => String::new(),
            Self::Differs(reason) | Self::DebugPanic(reason) => reason.clone(),
        }
    }
}

fn compare(report: &Ran, required: Option<bool>) -> Judged<Verdict> {
    let walk = walk_says(report);
    let accepts = report.polars.accepts();
    let verdict = if walk.accepts() == accepts && required.is_none_or(|held| held == accepts) {
        Verdict::Agreed
    } else {
        Verdict::Differs(format!(
            "Polars says {:?}; the walk says {walk:?}; required acceptance is {required:?}",
            report.polars
        ))
    };
    Judged::new(verdict).decided_by(report.decided_by)
}

const DST_CASE: &str = "datetime_range by the day across a DST transition";
const DST_ASSERTION: &str = "assertion failed: size >= ts.len()";

fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic payload")
}

fn count_panic(case: &LiteralCount, payload: &(dyn std::any::Any + Send)) -> Verdict {
    let message = panic_message(payload);
    // The ordinary ask may have added the step name around the Polars payload.
    let cause = message
        .strip_prefix("Polars panicked when it was asked of the step ")
        .and_then(|context| context.split_once(": ").map(|(_, cause)| cause))
        .unwrap_or(message);
    if case.name != DST_CASE || cause != DST_ASSERTION {
        return Verdict::Differs(format!("the count probe unexpectedly panicked: {message}"));
    }

    // A panic from the engine run cannot alone establish what Polars said.
    let source = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![case.call.clone()]) }),
    )]);
    let document = Document::read(&source, TimeZonePolicy::Validate).expect("a document");
    let working = frame();
    let step = &document.steps()[0];
    let observed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ask::collect(step, 0, &working, Connected::new(&|_| None, &|_| None), 100)
    }));
    match observed {
        Err(payload) if panic_message(payload.as_ref()) == DST_ASSERTION => {
            Verdict::DebugPanic(panic_message(payload.as_ref()).to_owned())
        }
        Err(payload) => Verdict::Differs(format!(
            "the independent Polars collection unexpectedly panicked: {}",
            panic_message(payload.as_ref())
        )),
        Ok(answer) => Verdict::Differs(format!(
            "the count probe panicked: {message}; the independent Polars collection returned {}",
            match answer {
                Ok(rows) => format!("{} rows", rows.height()),
                Err(reason) => reason,
            }
        )),
    }
}

fn compare_count(case: &LiteralCount) -> Judged<Verdict> {
    let attempted = std::panic::catch_unwind(|| {
        if case.by_hand.is_some() {
            resolve_schema(
                "LazyFrame.select",
                json!({ "exprs": many(vec![case.call.clone()]) }),
            )
        } else {
            select_of(vec![case.call.clone()])
        }
    });
    let report = match attempted {
        Ok(report) => report,
        Err(payload) => return Judged::new(count_panic(case, payload.as_ref())),
    };
    let count = item(&report, 0).count();
    let verdict = if let Some(expected) = case.by_hand {
        if count == Some(Count::Exactly(expected)) {
            Verdict::Agreed
        } else {
            Verdict::Differs(format!(
                "the walk says {count:?}; the count worked out by hand is {expected}"
            ))
        }
    } else if let StepRows::Counted(rows) = report.report.steps()[0].rows() {
        if count == Some(Count::Exactly(rows.kept() as u64)) && walk_says(&report).accepts() {
            Verdict::Agreed
        } else {
            Verdict::Differs(format!(
                "the run gives {} rows; the walk says {count:?} and {:?}",
                rows.kept(),
                walk_says(&report)
            ))
        }
    } else {
        Verdict::Differs(format!(
            "the engine did not count the rows; Polars says {:?} with {:?} sampled rows; the walk says {:?}",
            report.polars,
            report.polars_rows,
            walk_says(&report)
        ))
    };
    Judged::new(verdict).decided_by(report.decided_by)
}

#[test]
fn a_range_of_literal_arguments_gives_the_count_polars_gives_it() {
    let cases = literal_counts();
    assert_eq!(
        cases.iter().filter(|case| case.by_hand.is_some()).count(),
        4
    );
    let known = cfg!(debug_assertions).then(|| {
        Known::new(
            Kind::DebugPanic,
            Pattern::new().is("case", DST_CASE),
            "Polars date_range.rs assumes every time-zone-aware day has 24 hours in a debug assertion; Python Polars 2.2.0 gives five values",
        )
        .saying(DST_ASSERTION)
    });
    Grid::<Option<LiteralCount>>::new("range-literal-counts")
        .axis(
            Choices::of("case", cases.into_iter().map(|case| (case.name, case))),
            |point, case| *point = Some(case.clone()),
        )
        .judge(|case| {
            compare_count(case.as_ref().expect("a count case")).second_judge(parity::unwired())
        })
        .assert_agree(known.as_slice(), 86);
}

fn lit(arguments: Value) -> Value {
    expression_from(call("polars.lit", arguments), vec![])
}

/// The parts of a `Date` and a `Time` that a string such as `2024-01-31 05:30:15.000250` has.
fn components_of(text: &str) -> Vec<(&'static str, i64)> {
    let (day, clock) = text.split_once(' ').unwrap_or((text, ""));
    let mut parts = Vec::new();
    let mut numbers = day
        .split('-')
        .map(|number| number.parse::<i64>().expect("an integer"));
    if !day.is_empty() && day.contains('-') {
        for name in ["year", "month", "day"] {
            parts.push((name, numbers.next().expect("a part of a date")));
        }
    }
    let clock = if day.contains('-') { clock } else { text };
    if !clock.is_empty() {
        let (whole_seconds, fraction) = clock.split_once('.').unwrap_or((clock, ""));
        let mut numbers = whole_seconds
            .split(':')
            .map(|number| number.parse::<i64>().expect("an integer"));
        for name in ["hour", "minute", "second"] {
            parts.push((name, numbers.next().expect("a part of a time")));
        }
        if !fraction.is_empty() {
            let micro = format!("{fraction:0<6}");
            parts.push(("microsecond", micro.parse().expect("microseconds")));
        }
    }
    parts
}

/// A call that makes a `Datetime` or a `Time` of the parts of `text`, each part an integer literal.
fn made_of(id: &str, text: &str, only: &[&str]) -> Value {
    let arguments: Vec<(&str, Value)> = components_of(text)
        .into_iter()
        .filter(|(name, _)| only.contains(name))
        .map(|(name, number)| (name, integer_literal(number)))
        .collect();
    receiver_of(id, arguments)
}

/// A `Date` literal: the call that makes one of a year, a month and a day.
fn date(text: &str) -> Value {
    made_of("polars.date", text, &["year", "month", "day"])
}

/// A naive `Datetime` literal, in microseconds.
fn datetime(text: &str) -> Value {
    made_of(
        "polars.datetime",
        text,
        &[
            "year",
            "month",
            "day",
            "hour",
            "minute",
            "second",
            "microsecond",
        ],
    )
}

/// A `Time` literal.
fn time(text: &str) -> Value {
    made_of(
        "polars.time",
        text,
        &["hour", "minute", "second", "microsecond"],
    )
}

fn choice(word: &str) -> Value {
    json!({ "choice": word })
}

fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

fn receiver_of(id: &str, arguments: Vec<(&str, Value)>) -> Value {
    let arguments: serde_json::Map<String, Value> = arguments
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    expression_from(call(id, Value::Object(arguments)), vec![])
}

/// One case of a range of literal arguments: the call, and the number of values Polars gives it,
/// which the run counts, or that the case is too large to execute and is computed by hand.
#[derive(Clone)]
struct LiteralCount {
    name: &'static str,
    call: Value,
    /// `None` where the range is run in Polars; the number it must have where it is not.
    by_hand: Option<u64>,
}

fn ran(name: &'static str, call: Value) -> LiteralCount {
    LiteralCount {
        name,
        call,
        by_hand: None,
    }
}

fn counted_by_hand(name: &'static str, call: Value, count: u64) -> LiteralCount {
    LiteralCount {
        name,
        call,
        by_hand: Some(count),
    }
}

fn int_range(arguments: Vec<(&str, Value)>) -> Value {
    receiver_of("polars.int_range", arguments)
}

fn date_range(arguments: Vec<(&str, Value)>) -> Value {
    receiver_of("polars.date_range", arguments)
}

fn datetime_range(arguments: Vec<(&str, Value)>) -> Value {
    receiver_of("polars.datetime_range", arguments)
}

fn time_range(arguments: Vec<(&str, Value)>) -> Value {
    receiver_of("polars.time_range", arguments)
}

fn linear_space(arguments: Vec<(&str, Value)>) -> Value {
    receiver_of("polars.linear_space", arguments)
}

fn repeat(arguments: Vec<(&str, Value)>) -> Value {
    receiver_of("polars.repeat", arguments)
}

/// The ranges of literal arguments that Polars makes, with the edges of each: an empty range, a
/// negative step, every `closed`, calendar and clock intervals, a time zone with a DST transition,
/// and the time units. Every name says what it holds.
fn literal_counts() -> Vec<LiteralCount> {
    let both = |first: &str, last: &str| vec![("start", date(first)), ("end", date(last))];
    let with = |mut arguments: Vec<(&'static str, Value)>, more: Vec<(&'static str, Value)>| {
        arguments.extend(more);
        arguments
    };
    let at = |first: &str, last: &str| vec![("start", datetime(first)), ("end", datetime(last))];
    let clock = |first: &str, last: &str| vec![("start", time(first)), ("end", time(last))];
    let mut all = vec![
        // int_range
        ran(
            "int_range 0 to 10 by 2",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("step", json!({ "integer": 2 })),
            ]),
        ),
        ran(
            "int_range down by 3",
            int_range(vec![
                ("start", integer_literal(10)),
                ("end", integer_literal(0)),
                ("step", json!({ "integer": -3 })),
            ]),
        ),
        ran(
            "int_range up that is empty",
            int_range(vec![
                ("start", integer_literal(10)),
                ("end", integer_literal(0)),
            ]),
        ),
        ran(
            "int_range down that is empty",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("step", json!({ "integer": -1 })),
            ]),
        ),
        ran(
            "int_range from an integer to itself",
            int_range(vec![
                ("start", integer_literal(5)),
                ("end", integer_literal(5)),
            ]),
        ),
        ran(
            "int_range given only the end",
            int_range(vec![("start", integer_literal(5))]),
        ),
        ran("int_range given no argument", int_range(vec![])),
        ran(
            "int_range of a step larger than its end",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(3)),
                ("step", json!({ "integer": 100 })),
            ]),
        ),
        ran(
            "int_range as an unsigned byte",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(255)),
                ("dtype", json!({ "dtype": "UInt8" })),
            ]),
        ),
        ran(
            "int_range as a signed byte",
            int_range(vec![
                ("start", integer_literal(-128)),
                ("end", integer_literal(127)),
                ("dtype", json!({ "dtype": "Int8" })),
            ]),
        ),
        ran(
            "int_range of 128 bits",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(3)),
                ("dtype", json!({ "dtype": "Int128" })),
            ]),
        ),
        ran(
            "int_range of a million",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1_000_000)),
            ]),
        ),
        ran(
            "int_range at the largest end",
            int_range(vec![
                ("start", integer_literal(i64::MAX - 3)),
                ("end", integer_literal(i64::MAX)),
            ]),
        ),
        ran(
            "int_range from the smallest",
            int_range(vec![
                ("start", integer_literal(i64::MIN)),
                ("end", integer_literal(i64::MIN + 3)),
            ]),
        ),
        counted_by_hand(
            "int_range too long to run",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(4_000_000_000)),
            ]),
            4_000_000_000,
        ),
        counted_by_hand(
            "int_range of the most values Polars holds",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(4_294_967_295)),
            ]),
            4_294_967_295,
        ),
        counted_by_hand(
            "repeat of the most values Polars holds",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(4_294_967_295)),
            ]),
            4_294_967_295,
        ),
        counted_by_hand(
            "int_range over the whole of an i64",
            int_range(vec![
                ("start", integer_literal(i64::MIN)),
                ("end", integer_literal(i64::MAX)),
                ("step", json!({ "integer": i64::MAX })),
            ]),
            3,
        ),
        // date_range
        ran(
            "date_range by the day",
            date_range(both("2024-01-01", "2024-01-10")),
        ),
        ran(
            "date_range by two days",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval("2d"))],
            )),
        ),
        ran(
            "date_range by the week",
            date_range(with(
                both("2024-01-01", "2024-03-10"),
                vec![("interval", interval("1w"))],
            )),
        ),
        ran(
            "date_range by the month from the end of one",
            date_range(with(
                both("2024-01-31", "2024-06-10"),
                vec![("interval", interval("1mo"))],
            )),
        ),
        ran(
            "date_range by the year from a leap day",
            date_range(with(
                both("2024-02-29", "2030-06-10"),
                vec![("interval", interval("1y"))],
            )),
        ),
        ran(
            "date_range by the quarter",
            date_range(with(
                both("2024-01-01", "2025-06-10"),
                vec![("interval", interval("1q"))],
            )),
        ),
        ran(
            "date_range by a month and a day",
            date_range(with(
                both("2024-01-01", "2024-06-10"),
                vec![("interval", interval("1mo1d"))],
            )),
        ),
        ran(
            "date_range by an interval longer than the range",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval("30d"))],
            )),
        ),
        ran(
            "date_range that starts after it ends",
            date_range(both("2024-01-10", "2024-01-01")),
        ),
        ran(
            "date_range from a day to itself",
            date_range(both("2024-01-01", "2024-01-01")),
        ),
        ran(
            "date_range from a day to itself closed left",
            date_range(with(
                both("2024-01-01", "2024-01-01"),
                vec![("closed", choice("left"))],
            )),
        ),
        ran(
            "date_range from a day to itself closed none",
            date_range(with(
                both("2024-01-01", "2024-01-01"),
                vec![("closed", choice("none"))],
            )),
        ),
        ran(
            "date_range closed left",
            date_range(with(
                both("2024-01-01", "2024-01-05"),
                vec![("closed", choice("left"))],
            )),
        ),
        ran(
            "date_range closed right",
            date_range(with(
                both("2024-01-01", "2024-01-05"),
                vec![("closed", choice("right"))],
            )),
        ),
        ran(
            "date_range closed none",
            date_range(with(
                both("2024-01-01", "2024-01-05"),
                vec![("closed", choice("none"))],
            )),
        ),
        ran(
            "date_range closed none by two days",
            date_range(with(
                both("2024-01-01", "2024-01-05"),
                vec![("closed", choice("none")), ("interval", interval("2d"))],
            )),
        ),
        ran(
            "date_range of datetimes",
            date_range(vec![
                ("start", datetime("2024-01-01 05:00:00")),
                ("end", datetime("2024-01-05 03:00:00")),
            ]),
        ),
        ran(
            "date_range of a date and a datetime",
            date_range(vec![
                ("start", date("2024-01-01")),
                ("end", datetime("2024-01-05 03:00:00")),
            ]),
        ),
        ran(
            "date_range of a very early date",
            date_range(both("0001-01-01", "0001-01-05")),
        ),
        // datetime_range
        ran(
            "datetime_range by the day",
            datetime_range(at("2024-01-01 00:00:00", "2024-01-05 00:00:00")),
        ),
        ran(
            "datetime_range by six hours",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-02 00:00:00"),
                vec![("interval", interval("6h"))],
            )),
        ),
        ran(
            "datetime_range by an hour and a half",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-02 00:00:00"),
                vec![("interval", interval("1h30m"))],
            )),
        ),
        ran(
            "datetime_range by the month from the end of one",
            datetime_range(with(
                at("2024-01-31 00:00:00", "2024-06-01 00:00:00"),
                vec![("interval", interval("1mo"))],
            )),
        ),
        ran(
            "datetime_range by a day and a month",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-06-01 00:00:00"),
                vec![("interval", interval("1d1mo"))],
            )),
        ),
        ran(
            "datetime_range by the year",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2030-02-01 00:00:00"),
                vec![("interval", interval("1y"))],
            )),
        ),
        ran(
            "datetime_range by nanoseconds reads nanoseconds",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-01 00:00:00.000001"),
                vec![("interval", interval("250ns"))],
            )),
        ),
        ran(
            "datetime_range by milliseconds in milliseconds",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-01 00:00:01"),
                vec![("interval", interval("250ms")), ("time_unit", choice("ms"))],
            )),
        ),
        ran(
            "datetime_range in a zone",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-05 00:00:00"),
                vec![("time_zone", json!({ "time_zone": "Europe/Berlin" }))],
            )),
        ),
        ran(
            DST_CASE,
            datetime_range(with(
                at("2024-03-29 00:00:00", "2024-04-02 00:00:00"),
                vec![("time_zone", json!({ "time_zone": "Europe/Berlin" }))],
            )),
        ),
        ran(
            "datetime_range by the hour over the hour that is skipped",
            datetime_range(with(
                at("2024-03-31 00:00:00", "2024-03-31 05:00:00"),
                vec![
                    ("interval", interval("1h")),
                    ("time_zone", json!({ "time_zone": "Europe/Berlin" })),
                ],
            )),
        ),
        ran(
            "datetime_range by the hour over the hour that repeats",
            datetime_range(with(
                at("2024-10-27 00:00:00", "2024-10-27 05:00:00"),
                vec![
                    ("interval", interval("1h")),
                    ("time_zone", json!({ "time_zone": "Europe/Berlin" })),
                ],
            )),
        ),
        ran(
            "datetime_range in a fixed offset",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-02 00:00:00"),
                vec![
                    ("interval", interval("6h")),
                    ("time_zone", json!({ "time_zone": "+05:00" })),
                ],
            )),
        ),
        ran(
            "datetime_range of dates by twelve hours",
            datetime_range(with(
                vec![("start", date("2024-01-01")), ("end", date("2024-01-03"))],
                vec![("interval", interval("12h"))],
            )),
        ),
        ran(
            "datetime_range that starts after it ends",
            datetime_range(with(
                at("2024-01-02 00:00:00", "2024-01-01 00:00:00"),
                vec![("interval", interval("1h"))],
            )),
        ),
        ran(
            "datetime_range from a datetime to itself",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-01 00:00:00"),
                vec![("interval", interval("1h"))],
            )),
        ),
        ran(
            "datetime_range from a datetime to itself closed left",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-01 00:00:00"),
                vec![("interval", interval("1h")), ("closed", choice("left"))],
            )),
        ),
        ran(
            "datetime_range closed none",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-02 00:00:00"),
                vec![("interval", interval("6h")), ("closed", choice("none"))],
            )),
        ),
        ran(
            "datetime_range closed right",
            datetime_range(with(
                at("2024-01-01 00:00:00", "2024-01-02 00:00:00"),
                vec![("interval", interval("6h")), ("closed", choice("right"))],
            )),
        ),
        // time_range
        ran(
            "time_range by the hour",
            time_range(clock("00:00:00", "05:00:00")),
        ),
        ran(
            "time_range by half hours",
            time_range(with(
                clock("00:00:00", "02:00:00"),
                vec![("interval", interval("30m"))],
            )),
        ),
        ran("time_range of the whole day", time_range(vec![])),
        ran(
            "time_range given only the start",
            time_range(vec![("start", time("23:00:00"))]),
        ),
        ran(
            "time_range given only the end",
            time_range(vec![("end", time("02:00:00"))]),
        ),
        ran(
            "time_range by nanoseconds",
            time_range(with(
                clock("00:00:00", "00:00:00.000001"),
                vec![("interval", interval("500ns"))],
            )),
        ),
        ran(
            "time_range that starts after it ends",
            time_range(clock("05:00:00", "00:00:00")),
        ),
        ran(
            "time_range from a time to itself",
            time_range(clock("05:00:00", "05:00:00")),
        ),
        ran(
            "time_range from a time to itself closed none",
            time_range(with(
                clock("05:00:00", "05:00:00"),
                vec![("closed", choice("none"))],
            )),
        ),
        ran(
            "time_range closed left",
            time_range(with(
                clock("00:00:00", "05:00:00"),
                vec![("closed", choice("left"))],
            )),
        ),
        ran(
            "time_range closed right",
            time_range(with(
                clock("00:00:00", "05:00:00"),
                vec![("closed", choice("right"))],
            )),
        ),
        ran(
            "time_range closed none",
            time_range(with(
                clock("00:00:00", "05:00:00"),
                vec![("closed", choice("none"))],
            )),
        ),
        // linear_space
        ran(
            "linear_space of five",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(5)),
            ]),
        ),
        ran(
            "linear_space of none",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("num_samples", integer_literal(0)),
            ]),
        ),
        ran(
            "linear_space of one",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("num_samples", integer_literal(1)),
            ]),
        ),
        ran(
            "linear_space of one closed none",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("num_samples", integer_literal(1)),
                ("closed", choice("none")),
            ]),
        ),
        ran(
            "linear_space of two closed left",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("num_samples", integer_literal(2)),
                ("closed", choice("left")),
            ]),
        ),
        ran(
            "linear_space of three closed right",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("num_samples", integer_literal(3)),
                ("closed", choice("right")),
            ]),
        ),
        ran(
            "linear_space down",
            linear_space(vec![
                ("start", integer_literal(10)),
                ("end", integer_literal(0)),
                ("num_samples", integer_literal(3)),
            ]),
        ),
        ran(
            "linear_space of a point",
            linear_space(vec![
                ("start", integer_literal(5)),
                ("end", integer_literal(5)),
                ("num_samples", integer_literal(3)),
            ]),
        ),
        ran(
            "linear_space of dates",
            linear_space(vec![
                ("start", date("2024-01-01")),
                ("end", date("2024-01-10")),
                ("num_samples", integer_literal(4)),
            ]),
        ),
        ran(
            "linear_space of datetimes",
            linear_space(vec![
                ("start", datetime("2024-01-01 00:00:00")),
                ("end", datetime("2024-01-10 00:00:00")),
                ("num_samples", integer_literal(4)),
            ]),
        ),
        ran(
            "linear_space of a thousand",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(1000)),
            ]),
        ),
        // repeat
        ran(
            "repeat three times",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(3)),
            ]),
        ),
        ran(
            "repeat zero times",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(0)),
            ]),
        ),
        ran(
            "repeat a string",
            repeat(vec![
                (
                    "value",
                    expression_from(
                        call("polars.lit", json!({ "value": { "string": "a" } })),
                        vec![],
                    ),
                ),
                ("n", integer_literal(4)),
            ]),
        ),
        ran(
            "repeat a null",
            repeat(vec![
                (
                    "value",
                    expression_from(
                        call("polars.lit", json!({ "value": { "boolean": null } })),
                        vec![],
                    ),
                ),
                ("n", integer_literal(2)),
            ]),
        ),
        ran(
            "repeat as another dtype",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(4)),
                ("dtype", json!({ "dtype": "Float32" })),
            ]),
        ),
        ran(
            "repeat a date",
            repeat(vec![
                ("value", date("2024-01-01")),
                ("n", integer_literal(2)),
            ]),
        ),
        ran(
            "repeat a hundred thousand",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(100_000)),
            ]),
        ),
    ];
    all.sort_by_key(|case| case.name);
    all
}

fn never_a_range() -> Vec<(&'static str, Value)> {
    let both = |first: &str, last: &str| vec![("start", date(first)), ("end", date(last))];
    let with = |mut arguments: Vec<(&'static str, Value)>, more: Vec<(&'static str, Value)>| {
        arguments.extend(more);
        arguments
    };
    vec![
        (
            "a step of zero",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(3)),
                ("step", json!({ "integer": 0 })),
            ]),
        ),
        (
            "a negative start as an unsigned byte",
            int_range(vec![
                ("start", integer_literal(-1)),
                ("end", integer_literal(3)),
                ("dtype", json!({ "dtype": "UInt8" })),
            ]),
        ),
        (
            "an unsigned byte past 255",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(256)),
                ("dtype", json!({ "dtype": "UInt8" })),
            ]),
        ),
        (
            "a signed byte past 127",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(128)),
                ("dtype", json!({ "dtype": "Int8" })),
            ]),
        ),
        (
            "a start past the dtype of an empty range",
            int_range(vec![
                ("start", integer_literal(300)),
                ("end", integer_literal(300)),
                ("dtype", json!({ "dtype": "UInt8" })),
            ]),
        ),
        (
            "a dtype that is no integer",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(3)),
                ("dtype", json!({ "dtype": "Float64" })),
            ]),
        ),
        (
            "a null start",
            int_range(vec![
                ("start", lit(json!({ "value": { "boolean": null } }))),
                ("end", integer_literal(3)),
            ]),
        ),
        (
            "days that are no whole days",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval("12h"))],
            )),
        ),
        (
            "a day and an hour",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval("1d1h"))],
            )),
        ),
        (
            "a zero interval",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval("0d"))],
            )),
        ),
        (
            "an interval that is no duration",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval("xyz"))],
            )),
        ),
        (
            "an empty interval",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval(""))],
            )),
        ),
        (
            "a negative interval that goes forward",
            date_range(with(
                both("2024-01-01", "2024-01-10"),
                vec![("interval", interval("-1d"))],
            )),
        ),
        (
            "a null start of dates",
            date_range(vec![
                (
                    "start",
                    lit(json!({ "value": { "boolean": null }, "dtype": { "dtype": "Date" } })),
                ),
                ("end", date("2024-01-10")),
            ]),
        ),
        (
            "an integer start",
            date_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(5)),
            ]),
        ),
        (
            "a string start",
            date_range(vec![
                ("start", lit(json!({ "value": { "string": "2024-01-01" } }))),
                ("end", date("2024-01-10")),
            ]),
        ),
        (
            "datetimes in a zone that does not exist",
            datetime_range(with(
                vec![
                    ("start", datetime("2024-01-01 00:00:00")),
                    ("end", datetime("2024-01-02 00:00:00")),
                ],
                vec![("time_zone", json!({ "time_zone": "Nope/Nope" }))],
            )),
        ),
        (
            "a non-existent datetime in a time zone",
            datetime_range(with(
                vec![
                    ("start", datetime("2024-03-31 02:30:00")),
                    ("end", datetime("2024-03-31 05:00:00")),
                ],
                vec![
                    ("interval", interval("1h")),
                    ("time_zone", json!({ "time_zone": "Europe/Berlin" })),
                ],
            )),
        ),
        (
            "an ambiguous datetime in a time zone",
            datetime_range(with(
                vec![
                    ("start", datetime("2024-10-27 02:30:00")),
                    ("end", datetime("2024-10-27 05:00:00")),
                ],
                vec![
                    ("interval", interval("1h")),
                    ("time_zone", json!({ "time_zone": "Europe/Berlin" })),
                ],
            )),
        ),
        (
            "an interval of nanoseconds in microseconds",
            datetime_range(with(
                vec![
                    ("start", datetime("2024-01-01 00:00:00")),
                    ("end", datetime("2024-01-01 00:00:01")),
                ],
                vec![("interval", interval("500ns")), ("time_unit", choice("us"))],
            )),
        ),
        (
            "an interval of microseconds in milliseconds",
            datetime_range(with(
                vec![
                    ("start", datetime("2024-01-01 00:00:00")),
                    ("end", datetime("2024-01-01 00:00:01")),
                ],
                vec![("interval", interval("1us")), ("time_unit", choice("ms"))],
            )),
        ),
        (
            "an integer start",
            datetime_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(5)),
            ]),
        ),
        (
            "a day of a time",
            time_range(with(vec![], vec![("interval", interval("1d"))])),
        ),
        (
            "a month of a time",
            time_range(with(vec![], vec![("interval", interval("1mo"))])),
        ),
        (
            "a week of a time",
            time_range(with(vec![], vec![("interval", interval("1w"))])),
        ),
        (
            "a year of a time",
            time_range(with(vec![], vec![("interval", interval("1y"))])),
        ),
        (
            "an hour and a day of a time",
            time_range(with(vec![], vec![("interval", interval("1h1d"))])),
        ),
        (
            "a negative time interval that goes forward",
            time_range(with(
                vec![("start", time("00:00:00")), ("end", time("05:00:00"))],
                vec![("interval", interval("-1h"))],
            )),
        ),
        (
            "a date for a time",
            time_range(vec![
                ("start", date("2024-01-01")),
                ("end", date("2024-01-02")),
            ]),
        ),
        (
            "a negative count of samples",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(-1)),
            ]),
        ),
        (
            "a null count of samples",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", lit(json!({ "value": { "boolean": null } }))),
            ]),
        ),
        (
            "a string start",
            linear_space(vec![
                ("start", lit(json!({ "value": { "string": "a" } }))),
                ("end", lit(json!({ "value": { "string": "b" } }))),
                ("num_samples", integer_literal(3)),
            ]),
        ),
        (
            "a date and a datetime",
            linear_space(vec![
                ("start", date("2024-01-01")),
                ("end", datetime("2024-01-10 00:00:00")),
                ("num_samples", integer_literal(4)),
            ]),
        ),
        (
            "a negative count of repeats",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(-1)),
            ]),
        ),
        (
            "a null count of repeats",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", lit(json!({ "value": { "boolean": null } }))),
            ]),
        ),
        (
            "a string count of repeats",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", lit(json!({ "value": { "string": "2" } }))),
            ]),
        ),
    ]
}

#[test]
fn what_polars_never_makes_a_range_of_is_refused_where_the_step_is_walked() {
    let cases = never_a_range().into_iter().map(|(name, start)| {
        let entry = receiver_call(&start);
        let entry = entry["entry"].as_str().expect("a range function");
        (format!("{entry}: {name}"), start)
    });
    Grid::<Value>::new("range-intrinsic-refusals")
        .axis(Choices::of("case", cases), |point, start| {
            point.clone_from(start)
        })
        .judge(|start| {
            compare(&select_of(vec![start.clone()]), Some(false)).second_judge(parity::unwired())
        })
        .assert_agree(&[], 36);
}

/// A function that makes a range, with what its expression parameters are given where they are not
/// the one that is tested: each is a literal.
struct Range {
    id: &'static str,
    /// The parameters of expressions, each with the column of the table that gives a value of the
    /// dtype it takes, and the number of values the call gives where each is a literal.
    parameters: Vec<(&'static str, &'static str)>,
    literals: Vec<(&'static str, Value)>,
}

fn ranges() -> Vec<Range> {
    vec![
        Range {
            id: "polars.int_range",
            parameters: vec![("start", "a"), ("end", "a")],
            literals: vec![("start", integer_literal(0)), ("end", integer_literal(4))],
        },
        Range {
            id: "polars.date_range",
            parameters: vec![("start", "d"), ("end", "d")],
            literals: vec![("start", date("2024-01-01")), ("end", date("2024-01-04"))],
        },
        Range {
            id: "polars.datetime_range",
            parameters: vec![("start", "dt"), ("end", "dt")],
            literals: vec![
                ("start", datetime("2024-01-01 00:00:00")),
                ("end", datetime("2024-01-01 03:00:00")),
                ("interval", interval("1h")),
            ],
        },
        Range {
            id: "polars.time_range",
            parameters: vec![("start", "tm"), ("end", "tm")],
            literals: vec![("start", time("01:00:00")), ("end", time("04:00:00"))],
        },
        Range {
            id: "polars.linear_space",
            parameters: vec![("start", "x"), ("end", "x"), ("num_samples", "n")],
            literals: vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
                ("num_samples", integer_literal(4)),
            ],
        },
        Range {
            id: "polars.repeat",
            parameters: vec![("value", "a"), ("n", "n")],
            literals: vec![("value", integer_literal(1)), ("n", integer_literal(4))],
        },
    ]
}

fn on_column(column: &str, methods: Vec<Value>) -> Value {
    col_then(column, methods)
}

fn head(count: i64) -> Value {
    call("Expr.head", json!({ "n": integer_literal(count) }))
}

/// The forms an argument takes: a scalar, the one value that `head` took of a scalar, a count of
/// two values, and the rows.
fn forms(column: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "a scalar",
            on_column(column, vec![call("Expr.first", json!({}))]),
        ),
        (
            "a value taken of a scalar",
            on_column(column, vec![call("Expr.first", json!({})), head(1)]),
        ),
        ("a count of values", on_column(column, vec![head(2)])),
        ("the rows", field(column)),
    ]
}

/// Builds and runs one document placement for a range expression.
type RangeContext = fn(&Value) -> Ran;

fn contexts() -> Choices<RangeContext> {
    let cases: [(&str, RangeContext); 14] = [
        ("a select", |start| select_of(vec![start.clone()])),
        ("a select beside the rows", |start| {
            select_of(vec![field("k"), start.clone()])
        }),
        ("a step that adds a column", |start| {
            run(
                "LazyFrame.with_columns",
                json!({ "exprs": many(vec![start.clone()]) }),
            )
        }),
        ("the fill of a shift", |start| {
            select_of(vec![expression_from(
                call("polars.col", json!({ "name": { "columns": ["a"] } })),
                vec![
                    call("Expr.first", json!({})),
                    call(
                        "Expr.shift",
                        json!({ "n": integer_literal(1), "fill_value": start.clone() }),
                    ),
                ],
            )])
        }),
        ("the rows of a shift", |start| {
            select_of(vec![on_column(
                "a",
                vec![call("Expr.shift", json!({ "n": start.clone() }))],
            )])
        }),
        ("a sort key", |start| {
            run("LazyFrame.sort", json!({ "by": many(vec![start.clone()]) }))
        }),
        ("a join key", |start| {
            run(
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![start.clone()]),
                    "right_on": many(vec![field("rk")]),
                }),
            )
        }),
        ("the key of a window", |start| {
            select_of(vec![expression_from(
                call("polars.col", json!({ "name": { "columns": ["a"] } })),
                vec![
                    call("Expr.sum", json!({})),
                    call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![start.clone()]) }),
                    ),
                ],
            )])
        }),
        ("a window over the values", |start| {
            select_of(vec![expression_from(
                receiver_call(start),
                vec![call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![field("k")]) }),
                )],
            )])
        }),
        ("a filter", |start| {
            run(
                "LazyFrame.filter",
                json!({ "predicates": many(vec![start.clone()]) }),
            )
        }),
        ("an aggregate of the values", |start| {
            select_of(vec![on_receiver(start, vec![call("Expr.sum", json!({}))])])
        }),
        ("an aggregate of the values beside a column", |start| {
            select_of(vec![
                field("k"),
                on_receiver(start, vec![call("Expr.sum", json!({}))]),
            ])
        }),
        ("the first value beside the rows", |start| {
            select_of(vec![
                field("k"),
                on_receiver(start, vec![call("Expr.first", json!({}))]),
            ])
        }),
        ("a sum of the rows beside the values", |start| {
            select_of(vec![
                col_then("k", vec![call("Expr.sum", json!({}))]),
                start.clone(),
            ])
        }),
    ];
    Choices::of("context", cases)
}

fn receiver_call(expression: &Value) -> Value {
    expression["expression"]["root"].clone()
}

fn on_receiver(expression: &Value, methods: Vec<Value>) -> Value {
    expression_from(receiver_call(expression), methods)
}

fn with_form(range: &Range, parameter: &str, form: &Value) -> Value {
    let arguments: Vec<(&str, Value)> = range
        .literals
        .iter()
        .map(|(name, value)| {
            if *name == parameter {
                (*name, form.clone())
            } else {
                (*name, value.clone())
            }
        })
        .collect();
    receiver_of(range.id, arguments)
}

fn parameter_cases() -> Choices<Value> {
    let mut cases = Choices::new("range and argument");
    for range in ranges() {
        cases = cases.with(
            format!("{} literal", range.id),
            receiver_of(range.id, range.literals.clone()),
        );
        for (parameter, column) in &range.parameters {
            for (form, given) in forms(column) {
                cases = cases.with(
                    format!("{} {parameter} given {form}", range.id),
                    with_form(&range, parameter, &given),
                );
            }
        }
    }
    cases
}

#[test]
fn every_parameter_of_a_range_is_given_a_scalar_as_polars_asks_in_every_context() {
    Grid::<(Option<Value>, Option<RangeContext>)>::new("range-parameter-contexts")
        .axis(parameter_cases(), |point, start| {
            point.0 = Some(start.clone())
        })
        .axis(contexts(), |point, context| point.1 = Some(*context))
        .judge(|(start, context)| {
            let report = context.expect("a context")(start.as_ref().expect("a range"));
            compare(&report, None).second_judge(parity::unwired())
        })
        .assert_agree(&[], 812);
}

#[test]
fn every_expression_parameter_of_a_range_is_in_the_sweep() {
    // The sweep is of the parameters the catalogue holds: a parameter that it holds and the
    // sweep does not give a column is not asked of Polars.
    let swept: BTreeMap<&str, Vec<&str>> = ranges()
        .into_iter()
        .map(|range| {
            (
                range.id,
                range.parameters.iter().map(|(name, _)| *name).collect(),
            )
        })
        .collect();
    for (id, names) in &swept {
        let entry =
            dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has no {id}"));
        let held: Vec<&str> = entry
            .parameters()
            .iter()
            .filter(|parameter| matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)))
            .map(|parameter| parameter.name())
            .collect();
        assert_eq!(&held, names, "the expression parameters of {id}");
    }
}

#[test]
fn a_range_is_not_sliced_by_a_negative_length_as_polars_refuses_it() {
    // Python Polars 2.2.0, in the in-memory and the streaming engine: "unable to extract length
    // from Scalar(... -2)" of the first, last and `limit` values and of a slice with a length,
    // where the receiver is a range or a repeat, and "unable to extract length from Int32(-2)"
    // where it is a column of the table. The offsets counted from the end are accepted.
    let ranges = [
        (
            "int_range",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
            ]),
        ),
        (
            "repeat",
            repeat(vec![
                ("value", integer_literal(7)),
                ("n", integer_literal(10)),
            ]),
        ),
        (
            "linear_space",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(10)),
            ]),
        ),
    ];
    let cuts = [
        (
            "head",
            call("Expr.head", json!({ "n": integer_literal(-2) })),
            false,
        ),
        (
            "tail",
            call("Expr.tail", json!({ "n": integer_literal(-2) })),
            false,
        ),
        (
            "limit",
            call("Expr.limit", json!({ "n": integer_literal(-2) })),
            false,
        ),
        (
            "slice with a length",
            call(
                "Expr.slice",
                json!({ "offset": integer_literal(2), "length": integer_literal(-1) }),
            ),
            false,
        ),
        (
            "head of some",
            call("Expr.head", json!({ "n": integer_literal(2) })),
            true,
        ),
        (
            "slice from the end",
            call("Expr.slice", json!({ "offset": integer_literal(-2) })),
            true,
        ),
        (
            "slice from the end and a length",
            call(
                "Expr.slice",
                json!({ "offset": integer_literal(-2), "length": integer_literal(3) }),
            ),
            true,
        ),
    ];

    let cuts_from_column = cuts[..4]
        .iter()
        .map(|(name, cut, _)| (*name, cut.clone()))
        .collect::<Vec<_>>();
    Grid::<(Value, Value, bool)>::new("range-direct-cuts")
        .axis(Choices::of("range", ranges), |point, start| {
            point.0.clone_from(start)
        })
        .axis(
            Choices::of(
                "cut",
                cuts.map(|(name, cut, allowed)| (name, (cut, allowed))),
            ),
            |point, (cut, allowed)| {
                point.1.clone_from(cut);
                point.2 = *allowed;
            },
        )
        .judge(|(start, cut, allowed)| {
            compare(
                &select_of(vec![on_receiver(start, vec![cut.clone()])]),
                Some(*allowed),
            )
            .second_judge(parity::unwired())
        })
        .assert_agree(&[], 21);
    Grid::<Value>::new("column-direct-cuts")
        .axis(Choices::of("cut", cuts_from_column), |point, cut| {
            point.clone_from(cut)
        })
        .judge(|cut| {
            compare(
                &select_of(vec![on_column("a", vec![cut.clone()])]),
                Some(false),
            )
            .second_judge(parity::unwired())
        })
        .assert_agree(&[], 4);
}

fn methods_after_a_range() -> Vec<(&'static str, Value)> {
    vec![
        ("cum_sum", call("Expr.cum_sum", json!({}))),
        ("reverse", call("Expr.reverse", json!({}))),
        ("sort", call("Expr.sort", json!({}))),
        (
            "shift",
            call("Expr.shift", json!({ "n": integer_literal(1) })),
        ),
        ("unique", call("Expr.unique", json!({}))),
        ("diff", call("Expr.diff", json!({}))),
        (
            "gather_every",
            call("Expr.gather_every", json!({ "n": { "integer": 2 } })),
        ),
        ("sum", call("Expr.sum", json!({}))),
        ("first", call("Expr.first", json!({}))),
    ]
}

fn methods_a_slice_is_folded_into() -> Vec<(&'static str, Vec<Value>)> {
    let one = |id: &str, arguments: Value| vec![call(id, arguments)];
    vec![
        ("head", one("Expr.head", json!({ "n": integer_literal(5) }))),
        (
            "slice",
            one("Expr.slice", json!({ "offset": integer_literal(1) })),
        ),
        ("abs", one("Expr.abs", json!({}))),
        ("neg", one("Expr.neg", json!({}))),
        (
            "add",
            one("Expr.add", json!({ "other": integer_literal(1) })),
        ),
        ("sqrt", one("Expr.sqrt", json!({}))),
        ("is_null", one("Expr.is_null", json!({}))),
        ("is_not_null", one("Expr.is_not_null", json!({}))),
        (
            "fill_null",
            one("Expr.fill_null", json!({ "value": integer_literal(0) })),
        ),
        (
            "is_in",
            one(
                "Expr.is_in",
                json!({ "other": int_range(vec![("start", integer_literal(0)), ("end", integer_literal(3))]) }),
            ),
        ),
        (
            "cum_sum then abs",
            vec![call("Expr.cum_sum", json!({})), call("Expr.abs", json!({}))],
        ),
    ]
}

fn negative_slices() -> Vec<(&'static str, Value)> {
    vec![
        (
            "head",
            call("Expr.head", json!({ "n": integer_literal(-2) })),
        ),
        (
            "tail",
            call("Expr.tail", json!({ "n": integer_literal(-2) })),
        ),
        (
            "limit",
            call("Expr.limit", json!({ "n": integer_literal(-2) })),
        ),
        (
            "slice with a length",
            call(
                "Expr.slice",
                json!({ "offset": integer_literal(2), "length": integer_literal(-1) }),
            ),
        ),
    ]
}

fn ranges_to_slice() -> Vec<(&'static str, Value)> {
    vec![
        (
            "int_range",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(10)),
            ]),
        ),
        (
            "repeat",
            repeat(vec![
                ("value", integer_literal(7)),
                ("n", integer_literal(10)),
            ]),
        ),
        (
            "linear_space",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(10)),
            ]),
        ),
    ]
}
fn slice_grid(
    name: &'static str,
    firsts: impl IntoIterator<Item = (&'static str, Vec<Value>)>,
    cells: usize,
) {
    Grid::<(Value, Vec<Value>, Value)>::new(name)
        .axis(Choices::of("range", ranges_to_slice()), |point, start| {
            point.0.clone_from(start)
        })
        .axis(Choices::of("methods", firsts), |point, methods| {
            point.1.clone_from(methods)
        })
        .axis(Choices::of("cut", negative_slices()), |point, cut| {
            point.2.clone_from(cut)
        })
        .judge(|(start, methods, cut)| {
            let mut methods = methods.clone();
            methods.push(cut.clone());
            compare(&select_of(vec![on_receiver(start, methods)]), Some(false))
                .second_judge(parity::unwired())
        })
        .assert_agree(&[], cells);
}

#[test]
fn a_range_is_not_sliced_by_a_negative_length_after_any_expression_the_engine_of_steps_refuses() {
    // Python Polars 2.2.0 and the engine of steps: the length is cast to an unsigned integer where
    // the slice is executed, so a negative length is refused after every expression. Every
    // expression here refuses it in the in-memory and the streaming engine: an aggregation, an
    // ordering, a shift, a difference, a filter and the values that differ.
    let filter = call(
        "Expr.filter",
        json!({ "predicates": many(vec![on_receiver(
            &int_range(vec![("start", integer_literal(0)), ("end", integer_literal(10))]),
            vec![call("Expr.gt", json!({ "other": integer_literal(3) }))],
        )]) }),
    );
    let mut firsts = methods_after_a_range();
    firsts.push(("filter", filter));

    slice_grid(
        "range-ordinary-chain-cuts",
        firsts.into_iter().map(|(name, first)| (name, vec![first])),
        120,
    );
}

#[test]
fn a_range_is_not_sliced_by_a_negative_length_after_an_expression_polars_used_to_fold() {
    // Polars 2.1.0 sometimes folded a negative slice length into an earlier call and allowed it.
    slice_grid(
        "range-foldable-chain-cuts",
        methods_a_slice_is_folded_into(),
        132,
    );
}

fn then(expression: &Value, methods: Vec<Value>) -> Value {
    let mut extended = expression.clone();
    let after = extended["expression"]["methods"]
        .as_array_mut()
        .expect("the methods of the expression");
    after.extend(methods);
    extended
}

#[test]
fn a_slice_by_a_negative_length_is_refused_of_a_value_with_a_column_and_of_one_without_as_polars_refuses_it()
 {
    // Python Polars 2.2.0 casts the length to an unsigned integer where it slices a value, so a
    // negative length is refused whether the value has a column in it or not: of an expression that
    // has a range as an operand, a branch, a predicate or a fill, of a literal that is no range,
    // and of a column combined with a range.
    let ten = || {
        int_range(vec![
            ("start", integer_literal(0)),
            ("end", integer_literal(10)),
        ])
    };
    let four = || {
        int_range(vec![
            ("start", integer_literal(0)),
            ("end", integer_literal(4)),
        ])
    };
    let on = |start: Value, methods: Vec<Value>| expression_from(start, methods);
    let input = |name: &str| json!({ "input": name });
    let literal = |number: i64| call("polars.lit", json!({ "value": { "integer": number } }));
    let with = |id: &str, parameter: &str, other: Value| call(id, json!({ parameter: other }));
    let cum = || call("Expr.cum_sum", json!({}));
    let when = |predicate: Value, value: Value, otherwise: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                call("When.then", json!({ "statement": value })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        )
    };
    let boolean = |on: bool| {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": on } })),
            vec![],
        )
    };
    let cuts = || {
        vec![
            (
                "head",
                call("Expr.head", json!({ "n": integer_literal(-2) })),
            ),
            (
                "tail",
                call("Expr.tail", json!({ "n": integer_literal(-2) })),
            ),
            (
                "slice with a length",
                call(
                    "Expr.slice",
                    json!({ "offset": integer_literal(2), "length": integer_literal(-1) }),
                ),
            ),
        ]
    };
    // Each is a value with no column in it, and the methods that follow it before the slice.
    let literals: Vec<(&str, Value)> = vec![
        (
            "an integer literal and a range",
            on(literal(1), vec![with("Expr.add", "other", ten())]),
        ),
        (
            "an integer literal and a range, accumulated",
            on(literal(1), vec![with("Expr.add", "other", ten()), cum()]),
        ),
        (
            "an integer literal to the power of a range, accumulated",
            on(literal(3), vec![with("Expr.pow", "exponent", ten()), cum()]),
        ),
        (
            "a condition on a range, accumulated",
            then(
                &when(
                    on_receiver(&ten(), vec![with("Expr.gt", "other", integer_literal(3))]),
                    integer_literal(1),
                    integer_literal(0),
                ),
                vec![cum()],
            ),
        ),
        (
            "an integer literal filled by a range, accumulated",
            on(
                literal(3),
                vec![with("Expr.fill_null", "value", ten()), cum()],
            ),
        ),
        (
            "a condition of true over a range, accumulated",
            then(&when(boolean(true), ten(), ten()), vec![cum()]),
        ),
        (
            "membership of an integer literal in a range, counted",
            on(
                literal(1),
                vec![
                    with("Expr.is_in", "other", ten()),
                    call("Expr.cum_count", json!({})),
                ],
            ),
        ),
        (
            "an integer literal times a repeat, sorted",
            on(
                literal(2),
                vec![
                    with(
                        "Expr.mul",
                        "other",
                        repeat(vec![
                            ("value", integer_literal(1)),
                            ("n", integer_literal(5)),
                        ]),
                    ),
                    call("Expr.sort", json!({})),
                ],
            ),
        ),
        ("an integer literal", on(literal(5), vec![])),
        (
            "an integer literal, accumulated",
            on(literal(5), vec![cum()]),
        ),
        // A connected value and a connected list are literals of their dtype to Polars.
        ("a connected value", on(input("v"), vec![])),
        (
            "a connected value, accumulated",
            on(input("v"), vec![cum()]),
        ),
        (
            "a connected value, summed",
            on(input("v"), vec![call("Expr.sum", json!({}))]),
        ),
        (
            "a connected value and a range",
            on(input("v"), vec![with("Expr.add", "other", ten())]),
        ),
        ("a connected list", on(input("lst"), vec![])),
        (
            "a connected list, accumulated",
            on(input("lst"), vec![cum()]),
        ),
        (
            "a connected list, summed",
            on(input("lst"), vec![call("Expr.sum", json!({}))]),
        ),
        (
            "an integer literal and one",
            on(
                literal(5),
                vec![with("Expr.add", "other", integer_literal(1))],
            ),
        ),
    ];
    Grid::<(Value, Value)>::new("range-literal-expression-cuts")
        .axis(Choices::of("receiver", literals), |point, value| {
            point.0.clone_from(value)
        })
        .axis(Choices::of("cut", cuts()), |point, cut| {
            point.1.clone_from(cut)
        })
        .judge(|(value, cut)| {
            compare(
                &select_of(vec![then(value, vec![cut.clone()])]),
                Some(false),
            )
            .second_judge(parity::unwired())
        })
        .assert_agree(&[], 42);

    // Each has a column that is sliced, which Polars refuses as it refuses a value of literals.
    let head = || call("Expr.head", json!({ "n": integer_literal(-2) }));
    let controls: Vec<(&str, Value)> = vec![
        (
            "a column of some values and a range, accumulated",
            on_column(
                "a",
                vec![
                    call("Expr.head", json!({ "n": integer_literal(4) })),
                    with("Expr.add", "other", four()),
                    cum(),
                    head(),
                ],
            ),
        ),
        (
            "the values of a column at the indices of a range, accumulated",
            on_column(
                "a",
                vec![with("Expr.gather", "indices", four()), cum(), head()],
            ),
        ),
        (
            "a condition on some values over a range, accumulated",
            then(
                &when(
                    on_column(
                        "f",
                        vec![call("Expr.head", json!({ "n": integer_literal(4) }))],
                    ),
                    four(),
                    four(),
                ),
                vec![cum(), head()],
            ),
        ),
    ];
    // A range at the root of the expression, with a column added to it: a column is in the value,
    // and the slice is refused.
    let mut controls = controls;
    for (cut_name, cut) in cuts() {
        let name = match cut_name {
            "head" => "a range and some values of a column, cut by head",
            "tail" => "a range and some values of a column, cut by tail",
            _ => "a range and some values of a column, cut by a slice",
        };
        controls.push((
            name,
            then(
                &on_receiver(
                    &four(),
                    vec![with(
                        "Expr.add",
                        "other",
                        on_column(
                            "a",
                            vec![call("Expr.head", json!({ "n": integer_literal(4) }))],
                        ),
                    )],
                ),
                vec![cut],
            ),
        ));
    }
    Grid::<Value>::new("range-column-expression-cuts")
        .axis(
            Choices::of("column expression", controls),
            |point, expression| point.clone_from(expression),
        )
        .judge(|expression| {
            compare(&select_of(vec![expression.clone()]), Some(false))
                .second_judge(parity::unwired())
        })
        .assert_agree(&[], 6);
}
