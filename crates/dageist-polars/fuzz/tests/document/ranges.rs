//! Focused behavior of range and repeat expressions. The standalone sweeps live in the linked
//! engine fuzz test package. Keep this frame's distinct four-, two-, and one-row groups.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    fixture_engine, integer_literal, many, step, working_rows,
};
use dageist_catalog::Applies;
use dageist_catalog::allowed::Count;
use dageist_editor::document::{Document, Outcome, Report, WalkedExpression};
use dageist_engine_contract::{Inputs, RefusalSource, Segment, TimeZonePolicy};
use polars::lazy::dsl as native;
use polars::prelude::*;
use serde_json::{Value, json};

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

fn other_table() -> DataFrame {
    df!("ra" => ["x", "y", "z"], "rk" => [1_i64, 2, 3]).expect("the other table")
}

fn inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame_from_lazy(other_table().lazy()),
        )
        .expect("a first input");
    inputs
}

fn run(entry: &str, arguments: Value) -> Report {
    let document = Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    document
        .run_on(
            &inputs(),
            &working_rows(&frame()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema")
}

fn planned(entry: &str, arguments: Value) -> Report {
    let document = Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    document
        .run_frame(
            &inputs(),
            &fixture_engine().frame_from_lazy(frame().lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema")
}

fn polars_rows<const N: usize>(expressions: [Expr; N]) -> PolarsResult<DataFrame> {
    frame().lazy().select(expressions).limit(100).collect()
}

fn polars_says(rows: PolarsResult<DataFrame>) -> Said {
    match rows {
        Ok(_) => Said::Accepts,
        Err(error) => Said::Refuses(first_line(&error)),
    }
}

fn polars_int_range(start: Expr, end: Expr) -> Expr {
    native::int_range(start, end, 1, DataType::Int64)
}

fn polars_datetime(month: i32, day: i32) -> Expr {
    native::datetime(DatetimeArgs::new(
        native::lit(2024),
        native::lit(month),
        native::lit(day),
    ))
}

fn polars_time(microseconds: i64) -> Expr {
    native::lit(microseconds * 1_000).cast(DataType::Time)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    /// Polars executes the step, or the walk finds nothing refused.
    Accepts,
    /// It is refused, with the words or the rule that refuse it.
    Refuses(String),
}

impl Said {
    const fn accepts(&self) -> bool {
        matches!(self, Self::Accepts)
    }
}

fn select_of(items: Vec<Value>) -> Report {
    run("LazyFrame.select", json!({ "exprs": many(items) }))
}

fn item(ran: &Report, at: usize) -> &WalkedExpression {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(at)];
    ran.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .unwrap_or_else(|| panic!("the walk holds no item {at}"))
}

fn first_line(text: &impl ToString) -> String {
    text.to_string()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn walk_says(ran: &Report) -> Said {
    match ran.steps()[0].walk().refusal() {
        None => Said::Accepts,
        Some(refusal) => Said::Refuses(match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            _ => first_line(&refusal.refusal().reason()),
        }),
    }
}

fn lit(arguments: Value) -> Value {
    expression_from(call("polars.lit", arguments), vec![])
}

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

fn made_of(id: &str, text: &str, only: &[&str]) -> Value {
    let arguments: Vec<(&str, Value)> = components_of(text)
        .into_iter()
        .filter(|(name, _)| only.contains(name))
        .map(|(name, number)| (name, integer_literal(number)))
        .collect();
    root_of(id, arguments)
}

fn date(text: &str) -> Value {
    made_of("polars.date", text, &["year", "month", "day"])
}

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

fn time(text: &str) -> Value {
    made_of(
        "polars.time",
        text,
        &["hour", "minute", "second", "microsecond"],
    )
}

fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

fn root_of(id: &str, arguments: Vec<(&str, Value)>) -> Value {
    let arguments: serde_json::Map<String, Value> = arguments
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    expression_from(call(id, Value::Object(arguments)), vec![])
}

fn int_range(arguments: Vec<(&str, Value)>) -> Value {
    root_of("polars.int_range", arguments)
}

fn date_range(arguments: Vec<(&str, Value)>) -> Value {
    root_of("polars.date_range", arguments)
}

fn datetime_range(arguments: Vec<(&str, Value)>) -> Value {
    root_of("polars.datetime_range", arguments)
}

fn time_range(arguments: Vec<(&str, Value)>) -> Value {
    root_of("polars.time_range", arguments)
}

fn linear_space(arguments: Vec<(&str, Value)>) -> Value {
    root_of("polars.linear_space", arguments)
}

fn repeat(arguments: Vec<(&str, Value)>) -> Value {
    root_of("polars.repeat", arguments)
}

fn on_column(column: &str, methods: Vec<Value>) -> Value {
    col_then(column, methods)
}

fn head(count: i64) -> Value {
    call("Expr.head", json!({ "n": integer_literal(count) }))
}

fn root_call(expression: &Value) -> Value {
    expression["expression"]["root"].clone()
}

fn on_root(expression: &Value, methods: Vec<Value>) -> Value {
    expression_from(root_call(expression), methods)
}

fn refused_by(report: &Report, rule: &str) -> bool {
    walk_says(report) == Said::Refuses(rule.to_owned())
}

#[test]
fn a_count_of_exactly_one_beside_the_rows_is_refused_though_the_engine_that_runs_steps_takes_it() {
    // Exception, stricter by design: the streaming engine, which the steps run on, broadcasts a
    // range or a repeat of one value to the rows, where Python Polars 2.2.0's in-memory engine
    // refuses it with "Series literal, length 1 doesn't match the DataFrame height of 7". A count
    // is not a scalar, and the editor refuses it as the in-memory engine does.
    let ones = [
        (
            "int_range",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
            ]),
        ),
        (
            "repeat",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(1)),
            ]),
        ),
        (
            "linear_space",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(1)),
            ]),
        ),
    ];
    let native = [
        polars_int_range(native::lit(0), native::lit(1)),
        native::repeat(native::lit(1), native::lit(1)),
        native::linear_space(
            native::lit(0),
            native::lit(1),
            native::lit(1),
            ClosedInterval::Both,
        ),
    ];
    let mut found = Vec::new();
    for ((name, start), expression) in ones.into_iter().zip(native) {
        let report = select_of(vec![column_argument("k"), start]);
        if !polars_says(polars_rows([col("k"), expression])).accepts() {
            found.push(format!(
                "{name}: the engine of steps refuses it too, which would end this exception"
            ));
        }
        if walk_says(&report) != Said::Refuses("values-meet-in-count".to_owned()) {
            found.push(format!("{name}: the walk says {:?}", walk_says(&report)));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_range_whose_arguments_are_not_literals_has_a_count_that_is_not_known() {
    // A column's first value is a scalar that the data decide: `n` holds the integer 3.
    let first = |name: &str| col_then(name, vec![call("Expr.first", json!({}))]);
    let cases: Vec<(&str, Value)> = vec![
        (
            "int_range of a column's end",
            int_range(vec![("start", integer_literal(0)), ("end", first("a"))]),
        ),
        (
            "int_range of a column's start",
            int_range(vec![("start", first("a")), ("end", integer_literal(9))]),
        ),
        (
            "date_range of a column's start",
            date_range(vec![
                ("start", col_then("d", vec![call("Expr.first", json!({}))])),
                ("end", date("2024-01-10")),
            ]),
        ),
        (
            "datetime_range of a column's end",
            datetime_range(vec![
                ("start", datetime("2024-01-01 00:00:00")),
                ("end", col_then("dt", vec![call("Expr.max", json!({}))])),
            ]),
        ),
        (
            "time_range of a column's start",
            time_range(vec![(
                "start",
                col_then("tm", vec![call("Expr.min", json!({}))]),
            )]),
        ),
        (
            "linear_space of a column's count",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", first("n")),
            ]),
        ),
        (
            "repeat a column's first value as many times as it says",
            repeat(vec![("value", integer_literal(1)), ("n", first("n"))]),
        ),
        (
            "int_range of a count not an integer",
            int_range(vec![
                ("start", lit(json!({ "value": { "float": 0.5 } }))),
                ("end", integer_literal(3)),
            ]),
        ),
        (
            "linear_space of a count not an integer",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", lit(json!({ "value": { "float": 2.5 } }))),
            ]),
        ),
        (
            "int_range of an integer with an explicit dtype",
            int_range(vec![
                (
                    "start",
                    lit(json!({ "value": { "integer": 0 }, "dtype": { "dtype": "Int8" } })),
                ),
                ("end", integer_literal(3)),
            ]),
        ),
    ];
    let native = [
        polars_int_range(native::lit(0), col("a").first()),
        polars_int_range(col("a").first(), native::lit(9)),
        native::date_range(
            Some(col("d").first()),
            Some(polars_datetime(1, 10).cast(DataType::Date)),
            Some(Duration::parse("1d")),
            None,
            ClosedWindow::Both,
        )
        .expect("a native date range"),
        native::datetime_range(
            Some(polars_datetime(1, 1)),
            Some(col("dt").max()),
            Some(Duration::parse("1d")),
            None,
            ClosedWindow::Both,
            None,
            None,
        )
        .expect("a native datetime range"),
        native::time_range(
            col("tm").min(),
            polars_time(86_399_999_999),
            Duration::parse("1h"),
            ClosedWindow::Both,
        ),
        native::linear_space(
            native::lit(0),
            native::lit(1),
            col("n").first(),
            ClosedInterval::Both,
        ),
        native::repeat(native::lit(1), col("n").first()),
        polars_int_range(native::lit(0.5), native::lit(3)),
        native::linear_space(
            native::lit(0),
            native::lit(1),
            native::lit(2.5),
            ClosedInterval::Both,
        ),
        polars_int_range(native::lit(0).cast(DataType::Int8), native::lit(3)),
    ];
    assert_eq!(cases.len(), native.len());
    let mut disagreements = Vec::new();
    for ((name, start), expression) in cases.into_iter().zip(native) {
        let report = select_of(vec![start]);
        if let Some(refusal) = report.steps()[0].walk().refusal() {
            disagreements.push(format!("{name}: refused, {:?}", refusal.refusal().reason()));
            continue;
        }
        let counted = item(&report, 0).count();
        if counted != Some(Count::NotKnown) {
            disagreements.push(format!(
                "{name}: the walk says {counted:?}, not that it is not known"
            ));
        }
        let polars = polars_says(polars_rows([expression]));
        if !polars.accepts() {
            disagreements.push(format!("{name}: Polars refuses it, {:?}", polars));
        }
    }
    assert!(
        disagreements.is_empty(),
        "{} cases disagree:\n{}",
        disagreements.len(),
        disagreements.join("\n")
    );
}

#[test]
fn a_range_of_more_values_than_polars_holds_is_refused_where_the_step_is_walked() {
    // Polars is built with an index of 32 bits, so a column of more than 4294967295 values panics
    // with "Polars' maximum length reached": this test builds the query plan and does not execute
    // it.
    let too_many = [
        (
            "int_range of one past the most",
            int_range(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(4_294_967_296)),
            ]),
        ),
        (
            "int_range down to the most",
            int_range(vec![
                ("start", integer_literal(4_294_967_296)),
                ("end", integer_literal(0)),
                ("step", json!({ "integer": -1 })),
            ]),
        ),
        (
            "int_range from the smallest to the largest",
            int_range(vec![
                ("start", integer_literal(i64::MIN)),
                ("end", integer_literal(i64::MAX)),
            ]),
        ),
        (
            "repeat one past the most",
            repeat(vec![
                ("value", integer_literal(1)),
                ("n", integer_literal(4_294_967_296)),
            ]),
        ),
        (
            "linear_space of one past the most",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(4_294_967_296)),
            ]),
        ),
    ];
    let mut found = Vec::new();
    for (name, start) in too_many {
        let report = planned("LazyFrame.select", json!({ "exprs": many(vec![start]) }));
        if walk_says(&report) != Said::Refuses("range-is-valid".to_owned()) {
            found.push(format!("{name}: the walk says {:?}", walk_says(&report)));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_join_pairs_the_output_names_of_two_ranges_as_polars_names_them() {
    // Python Polars 2.2.0 names what a range gives by the first expression it is given, `literal`
    // where that is a numeric literal or none is given, and what `repeat` gives by its value. A
    // join refuses a pair of names made twice: "joining with repeated key names". A key of a count
    // is not elementwise, so each key goes on to an aggregate of the values, which is a scalar.
    let minimum = |start: &Value| on_root(start, vec![call("Expr.arg_min", json!({}))]);
    let first = |name: &str| col_then(name, vec![call("Expr.first", json!({}))]);
    let cases = [
        ("int_range without arguments", int_range(vec![])),
        (
            "int_range of an end",
            int_range(vec![("start", integer_literal(2))]),
        ),
        (
            "int_range of a column",
            int_range(vec![("start", first("a")), ("end", integer_literal(9))]),
        ),
        (
            "linear_space of integers",
            linear_space(vec![
                ("start", integer_literal(0)),
                ("end", integer_literal(1)),
                ("num_samples", integer_literal(3)),
            ]),
        ),
        (
            "repeat of a column",
            repeat(vec![("value", first("a")), ("n", integer_literal(3))]),
        ),
    ];
    let native = [
        polars_int_range(native::lit(0), native::lit(0)),
        polars_int_range(native::lit(0), native::lit(2)),
        polars_int_range(col("a").first(), native::lit(9)),
        native::linear_space(
            native::lit(0),
            native::lit(1),
            native::lit(3),
            ClosedInterval::Both,
        ),
        native::repeat(col("a").first(), native::lit(3)),
    ];
    let mut found = Vec::new();
    for ((name, range), expression) in cases.into_iter().zip(native) {
        let key = minimum(&range);
        let report = run(
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![key.clone(), key]),
                "right_on": many(vec![column_argument("rk"), column_argument("rk")]),
            }),
        );
        let key = expression.arg_min();
        let polars = polars_says(
            frame()
                .lazy()
                .join(
                    other_table().lazy(),
                    [key.clone(), key],
                    [col("rk"), col("rk")],
                    JoinArgs::new(JoinType::Inner),
                )
                .and_then(|joined| joined.limit(100).collect()),
        );
        let walk = walk_says(&report);
        if polars.accepts() || walk != Said::Refuses("join-key-names-are-not-repeated".to_owned()) {
            found.push(format!(
                "{name}: Polars says {polars:?}, the walk says {walk:?}"
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_range_is_always_lazy_and_never_offers_eager() {
    // Polars' `eager` makes a series where the engine's steps make query plans: the parameter is in
    // the signature, which the catalogue holds as Python writes it, and a step that sets it is
    // refused where it is built. The entries are the catalogue's, so that a function added to
    // it that has the parameter is held too: every function with a keyword-only `eager` that is
    // not offered.
    let ids: Vec<&str> = dageist_catalog::entries()
        .iter()
        .filter(|entry| {
            entry.applies() == Applies::Function
                && entry
                    .parameters()
                    .iter()
                    .any(|parameter| parameter.name() == "eager" && parameter.is_keyword_only())
        })
        .map(|entry| entry.id().as_str())
        .collect();
    for held in [
        "polars.int_range",
        "polars.date_range",
        "polars.datetime_range",
        "polars.time_range",
        "polars.linear_space",
        "polars.repeat",
        "polars.ones",
        "polars.zeros",
    ] {
        assert!(ids.contains(&held), "{held} has no keyword-only eager");
    }
    for id in &ids {
        let entry =
            dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has no {id}"));
        let eager = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == "eager")
            .unwrap_or_else(|| panic!("{id} has no eager"));
        assert!(!eager.offered(), "{id} offers eager");
    }
    // Each entry that is given a count and no value is set `eager`, as `repeat` is, and is refused
    // where it is built.
    let boolean = json!({ "boolean": true });
    let mut arguments: Vec<(&str, Vec<(&str, Value)>)> = vec![(
        "polars.repeat",
        vec![
            ("value", integer_literal(1)),
            ("n", integer_literal(3)),
            ("eager", boolean.clone()),
        ],
    )];
    for id in ["polars.ones", "polars.zeros"] {
        assert!(ids.contains(&id));
        arguments.push((
            id,
            vec![("n", integer_literal(3)), ("eager", boolean.clone())],
        ));
    }
    for (id, arguments) in arguments {
        let report = select_of(vec![root_of(id, arguments)]);
        let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
            panic!(
                "a step of {id} given `eager` is refused: {:?}",
                report.steps()[0].outcome()
            );
        };
        // The refusal is the builder's, which says why, and no other.
        assert!(
            format!("{:?}", refusal.cause()).contains(
                "`eager=True` gives a `Series`, which a step cannot hold. Set `eager=False`."
            ),
            "{id}: {:?}",
            refusal.cause()
        );
    }
}

#[test]
fn a_zero_interval_is_refused_where_polars_gives_no_values_for_the_end_before_the_start() {
    // Stricter by design: Polars gives no values where `end` is before `start`, whatever the
    // interval is, and refuses a zero or negative interval only where it is not. The editor is
    // strict where the data decide, so it refuses the interval whatever the bounds are.
    let backwards = |first: &str, last: &str| vec![("start", date(first)), ("end", date(last))];
    let with = |mut arguments: Vec<(&'static str, Value)>, interval_string: &str| {
        arguments.push(("interval", interval(interval_string)));
        arguments
    };
    let cases = [
        (
            "date_range of a zero interval",
            date_range(with(backwards("2024-02-01", "2024-01-01"), "0d")),
        ),
        (
            "date_range of a negative interval",
            date_range(with(backwards("2024-02-01", "2024-01-01"), "-1d")),
        ),
        (
            "datetime_range of a zero interval",
            datetime_range(with(
                vec![
                    ("start", datetime("2024-01-02 00:00:00")),
                    ("end", datetime("2024-01-01 00:00:00")),
                ],
                "0h",
            )),
        ),
        (
            "time_range of a negative interval",
            time_range(with(
                vec![("start", time("05:00:00")), ("end", time("00:00:00"))],
                "-1h",
            )),
        ),
    ];
    let polars_date = |day, month, interval| {
        native::date_range(
            Some(polars_datetime(month, day).cast(DataType::Date)),
            Some(polars_datetime(1, 1).cast(DataType::Date)),
            Some(Duration::parse(interval)),
            None,
            ClosedWindow::Both,
        )
        .expect("a native date range")
    };
    let native = [
        polars_date(1, 2, "0d"),
        polars_date(1, 2, "-1d"),
        native::datetime_range(
            Some(polars_datetime(1, 2)),
            Some(polars_datetime(1, 1)),
            Some(Duration::parse("0h")),
            None,
            ClosedWindow::Both,
            None,
            None,
        )
        .expect("a native datetime range"),
        native::time_range(
            polars_time(18_000_000_000),
            polars_time(0),
            Duration::parse("-1h"),
            ClosedWindow::Both,
        ),
    ];
    let mut found = Vec::new();
    for ((name, start), expression) in cases.into_iter().zip(native) {
        let report = select_of(vec![start]);
        let rows = match polars_rows([expression]) {
            Ok(rows) => rows.height(),
            Err(error) => {
                found.push(format!("{name}: Polars does not give the table: {error}"));
                continue;
            }
        };
        if rows != 0 {
            found.push(format!("{name}: Polars gives {rows} values"));
        }
        if !refused_by(&report, "range-is-valid") {
            found.push(format!("{name}: the walk says {:?}", walk_says(&report)));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_count_of_exactly_one_is_refused_as_every_argument_that_polars_broadcasts_it_to() {
    // Stricter by design, as for a select beside the rows: the streaming engine broadcasts a count
    // of one to each of the values of an operand, a fill and an exponent, where Python's in-memory
    // engine refuses it. A count is not a scalar, and the editor refuses all of them.
    let one = || {
        int_range(vec![
            ("start", integer_literal(0)),
            ("end", integer_literal(1)),
        ])
    };
    let four = || {
        int_range(vec![
            ("start", integer_literal(0)),
            ("end", integer_literal(4)),
        ])
    };
    let cases = [
        (
            "an operand",
            on_root(&four(), vec![call("Expr.add", json!({ "other": one() }))]),
        ),
        (
            "a fill",
            on_column("a", vec![call("Expr.fill_null", json!({ "value": one() }))]),
        ),
        (
            "an exponent",
            on_column("a", vec![call("Expr.pow", json!({ "exponent": one() }))]),
        ),
    ];
    let one = || polars_int_range(native::lit(0), native::lit(1));
    let four = polars_int_range(native::lit(0), native::lit(4));
    let native = [four + one(), col("a").fill_null(one()), col("a").pow(one())];
    let mut found = Vec::new();
    for ((name, expression), control) in cases.into_iter().zip(native) {
        let report = select_of(vec![expression]);
        let polars = polars_says(polars_rows([control]));
        if !polars.accepts() {
            found.push(format!(
                "{name}: the engine of steps refuses it too, which ends this exception: {:?}",
                polars
            ));
        }
        if walk_says(&report).accepts() {
            found.push(format!("{name}: the walk takes it"));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_condition_of_identical_branches_drops_its_predicate_only_where_they_are_a_scalar() {
    // Python Polars 2.2.0, in the in-memory and the streaming engine: where both values of a
    // condition are the same scalar, it is broadcast to the predicate, and the condition is as long
    // as the predicate; where they are the same many values or the same count, a predicate that is
    // not as many refuses it with "shapes of `self`, `mask` and `other` are not suitable for
    // `zip_with`" or "zip node received non-equal length inputs".
    let when = |predicate: Value, branch: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                call("When.then", json!({ "statement": branch.clone() })),
                call("Then.otherwise", json!({ "statement": branch })),
            ],
        )
    };
    let four = || {
        int_range(vec![
            ("start", integer_literal(0)),
            ("end", integer_literal(4)),
        ])
    };
    let sum = || on_column("a", vec![call("Expr.sum", json!({}))]);
    let cases = [
        ("a count in both", when(column_argument("f"), four()), false),
        (
            "a count as the predicate",
            when(
                on_root(
                    &four(),
                    vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
                ),
                column_argument("a"),
            ),
            false,
        ),
        (
            "the first four values in both",
            when(column_argument("f"), on_column("a", vec![head(4)])),
            false,
        ),
        (
            "the first two Booleans as the predicate",
            when(on_column("f", vec![head(2)]), column_argument("a")),
            false,
        ),
        (
            "the rows in both",
            when(column_argument("f"), column_argument("a")),
            true,
        ),
        (
            "an integer literal in both",
            when(column_argument("f"), integer_literal(1)),
            true,
        ),
        ("a sum in both", when(column_argument("f"), sum()), true),
    ];
    let choose = |predicate: Expr, branch: Expr| {
        native::when(predicate)
            .then(branch.clone())
            .otherwise(branch)
    };
    let four = || polars_int_range(native::lit(0), native::lit(4));
    let native = [
        choose(col("f"), four()),
        choose(four().gt(native::lit(1)), col("a")),
        choose(col("f"), col("a").head(Some(4))),
        choose(col("f").head(Some(2)), col("a")),
        choose(col("f"), col("a")),
        choose(col("f"), native::lit(1)),
        choose(col("f"), col("a").sum()),
    ];
    let mut found = Vec::new();
    for ((name, condition, allowed), control) in cases.into_iter().zip(native) {
        let report = select_of(vec![condition]);
        let (polars, walk) = (polars_says(polars_rows([control])), walk_says(&report));
        if polars.accepts() != allowed || walk.accepts() != allowed {
            found.push(format!(
                "{name}: Polars says {polars:?}, the walk says {walk:?}, and it is {}",
                if allowed { "allowed" } else { "refused" }
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_range_of_times_is_not_asked_of_polars_where_its_bounds_are_not_read() {
    // The walk runs on every edit, so it never makes a range it has not found the length of: bounds
    // of dtypes that are not read, unsigned integers, integers of 128 bits, and floats, make a
    // range of 25 million nanoseconds a count that is not known, as one of `Int64` is.
    let bound = |dtype: Option<&str>, number: Value| match dtype {
        Some(dtype) => lit(json!({ "value": number, "dtype": { "dtype": dtype } })),
        None => lit(json!({ "value": number })),
    };
    let cases = [
        ("UInt64", Some("UInt64")),
        ("UInt32", Some("UInt32")),
        ("UInt16", Some("UInt16")),
        ("Int128", Some("Int128")),
        ("Float32", Some("Float32")),
        ("Float64", Some("Float64")),
        ("a float literal without an explicit dtype", None),
        ("Int64", Some("Int64")),
    ];
    let mut found = Vec::new();
    for (name, dtype) in cases {
        let number = |at: i64| match dtype {
            Some("Float32" | "Float64") | None => json!({ "float": at as f64 }),
            Some(_) => json!({ "integer": at }),
        };
        let end = if dtype == Some("UInt16") {
            60_000
        } else {
            25_000_000
        };
        let start = time_range(vec![
            ("start", bound(dtype, number(0))),
            ("end", bound(dtype, number(end))),
            ("interval", interval("1ns")),
        ]);
        let report = planned("LazyFrame.select", json!({ "exprs": many(vec![start]) }));
        let counted = item(&report, 0).count();
        // 60,000 values are made and counted; more than a million are not asked.
        let expected = if dtype == Some("UInt16") {
            Some(Count::Exactly(60_001))
        } else {
            Some(Count::NotKnown)
        };
        if counted != expected {
            found.push(format!(
                "{name}: the walk says {counted:?}, not {expected:?}"
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_repeat_of_a_list_or_an_array_is_taken_as_polars_takes_it() {
    // Python Polars 2.2.0: `repeat(l.first(), 3)` of a column of lists gives three lists, and so do
    // arrays. The tables made one value of a dtype by casting an integer to it, which no list,
    // array or struct takes, and refused them with a reason that is not true of the value. A
    // struct is measured with the first value of a column of two fields, and a column of one
    // field is taken too.
    let mut found = Vec::new();
    for column in ["l", "arr", "st"] {
        let value = on_column(column, vec![call("Expr.first", json!({}))]);
        let report = select_of(vec![repeat(vec![
            ("value", value),
            ("n", integer_literal(3)),
        ])]);
        let control = native::repeat(col(column).first(), native::lit(3));
        let (polars, walk) = (polars_says(polars_rows([control])), walk_says(&report));
        if !polars.accepts() || !walk.accepts() {
            found.push(format!(
                "{column}: Polars says {polars:?}, the walk says {walk:?}"
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_repeat_of_a_struct_is_refused_as_another_dtype_where_polars_casts_a_struct_of_one_field() {
    // Stricter by design: Polars casts a struct of one field to the dtype of the field, so
    // `repeat(st.first(), 3, dtype=Int64)` of such a column gives three integers. The tables
    // measure a cast of a struct of two fields, which no dtype takes, and so refuse every struct
    // cast to a dtype: the editor does not know how many fields a column's struct has.
    let value = on_column("st", vec![call("Expr.first", json!({}))]);
    let report = select_of(vec![repeat(vec![
        ("value", value),
        ("n", integer_literal(3)),
        ("dtype", json!({ "dtype": "Int64" })),
    ])]);
    let control = native::repeat(col("st").first().cast(DataType::Int64), native::lit(3));
    let polars = polars_says(polars_rows([control]));
    assert!(polars.accepts(), "{polars:?}");
    assert!(!walk_says(&report).accepts(), "the walk takes it");
}
