//! The walk of a step over the table `a` (`Int64`), `b` (`String`), `f` (`Boolean`) and `k`
//! (`Int64`), which asks the tables what each of these functions may be given and what each
//! gives. The expected dtypes are what Python Polars documents, and the reasons are Polars'.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    fixture_engine, integer_literal, many, schema, step,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, Ending, InsertionPoint};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Rule, Schema, Segment, Stage, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

use dageist_engine_contract::polars::{DurationError, DurationUse, TemporalDtype};

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("b", Dtype::String),
        ("f", Dtype::Boolean),
        ("k", Dtype::Int64),
    ])
}

/// The walk of `LazyFrame.select(function(**arguments))`.
fn walk_of(function: &str, arguments: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(call(function, arguments), vec![])]) }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

/// The select item whose root is the function. The walk reports the item after the arguments it
/// holds.
fn selected(walk: &Walk) -> &WalkedExpression {
    walk.expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
        })
        .expect("the select item")
}

/// Where a method added after the function would stand: what the function gives.
fn gives(walk: &Walk) -> Option<InsertionPoint> {
    selected(walk).insertion_points().last().copied().flatten()
}

fn select_after(dtype: Representative, result_length: ResultLength) -> Option<InsertionPoint> {
    Some(InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype,
            result_length,
        },
    ))
}

#[test]
fn what_a_function_is_given_as_a_string_is_refused_where_and_at_the_stage_polars_refuses_it() {
    // `duration` takes numeric values: Polars refuses the string at schema resolution.
    let walk = walk_of("polars.duration", json!({ "days": column_argument("b") }));
    let refusal = walk.refusal().expect("a string is no number of days");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::SchemaResolution)
    );
    assert!(
        refusal
            .refusal()
            .reason()
            .contains("expected integer or float dtype"),
        "{}",
        refusal.refusal().reason()
    );
    let of_integers = walk_of("polars.duration", json!({ "days": column_argument("a") }));
    assert_eq!(of_integers.refusal(), None);
    assert_eq!(selected(&of_integers).ending(), Some(&Ending::Allowed));
    // `from_epoch` of a string multiplies it for seconds, which Polars refuses when it works out
    // the schema, and casts it to a date for days, which it refuses only at execution.
    for (unit, stage) in [
        (None, Stage::SchemaResolution),
        (Some("d"), Stage::Execution),
    ] {
        let mut arguments = json!({ "column": column_argument("b") });
        if let Some(unit) = unit {
            arguments["time_unit"] = json!({ "choice": unit });
        }
        let counted = walk_of("polars.from_epoch", arguments);
        let refusal = counted.refusal().unwrap_or_else(|| panic!("{unit:?}"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Polars(stage),
            "{unit:?}"
        );
    }
    let epoch = walk_of(
        "polars.from_epoch",
        json!({ "column": column_argument("a") }),
    );
    assert_eq!(epoch.refusal(), None);
}

#[test]
fn what_a_function_gives_is_a_scalar_of_a_scalar_parts_and_a_value_for_each_row_of_a_column() {
    let literal = |function: &str, extra: Value| {
        let mut arguments = json!({ "year": integer_literal(2026), "month": integer_literal(3), "day": integer_literal(5) });
        arguments
            .as_object_mut()
            .expect("an object")
            .extend(extra.as_object().expect("an object").clone());
        walk_of(function, arguments)
    };
    assert_eq!(
        gives(&literal("polars.date", json!({}))),
        select_after(Representative::Date, ResultLength::Scalar)
    );
    assert_eq!(
        gives(&literal(
            "polars.date",
            json!({ "day": column_argument("a") })
        )),
        select_after(Representative::Date, ResultLength::FrameLength)
    );
    assert_eq!(
        gives(&literal("polars.datetime", json!({}))),
        select_after(Representative::Datetime, ResultLength::Scalar)
    );
    assert_eq!(
        gives(&walk_of(
            "polars.time",
            json!({ "hour": column_argument("a") })
        )),
        select_after(Representative::Time, ResultLength::FrameLength)
    );
    assert_eq!(
        gives(&walk_of("polars.time", json!({}))),
        select_after(Representative::Time, ResultLength::Scalar)
    );
    assert_eq!(
        gives(&walk_of(
            "polars.duration",
            json!({ "days": integer_literal(1) })
        )),
        select_after(Representative::Duration, ResultLength::Scalar)
    );
}

#[test]
fn a_datetime_made_with_a_zone_is_in_it_and_a_count_of_days_is_a_date() {
    let zoned = walk_of(
        "polars.datetime",
        json!({
            "year": integer_literal(2026),
            "month": integer_literal(3),
            "day": integer_literal(5),
            "time_zone": { "time_zone": "UTC" },
        }),
    );
    assert_eq!(
        gives(&zoned),
        select_after(Representative::DatetimeZoned, ResultLength::Scalar)
    );
    let days = walk_of(
        "polars.from_epoch",
        json!({ "column": column_argument("a"), "time_unit": { "choice": "d" } }),
    );
    assert_eq!(
        gives(&days),
        select_after(Representative::Date, ResultLength::FrameLength)
    );
    let seconds = walk_of(
        "polars.from_epoch",
        json!({ "column": column_argument("a") }),
    );
    assert_eq!(
        gives(&seconds),
        select_after(Representative::Datetime, ResultLength::FrameLength)
    );
}

/// The function `function` given `arguments`, as an expression.
fn made_by(function: &str, arguments: Value) -> Value {
    expression_from(call(function, arguments), vec![])
}

/// The walk of `LazyFrame.join(other, left_on=[key], right_on=[rk])`, which a table `other` of
/// integers `rk` is joined to.
fn join_walk(key: Value) -> Walk {
    join_keys_walk(vec![key], vec![column_argument("rk")])
}

/// The walk of `LazyFrame.join(other, left_on=left, right_on=right)`.
fn join_keys_walk(left: Vec<Value>, right: Vec<Value>) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame(schema([("rk", Dtype::Int64)])),
        )
        .expect("a first input");
    let written = document(vec![step(
        "s",
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(left),
            "right_on": many(right),
        }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &source(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

#[test]
fn a_key_of_a_function_given_an_aggregate_alone_is_elementwise_and_beside_a_column_is_not() {
    // Polars joins on a `Duration` of a sum: the sum is a scalar and no column is beside it.
    let alone = join_walk(made_by(
        "polars.duration",
        json!({ "days": col_then("a", vec![call("Expr.sum", json!({}))]) }),
    ));
    assert_eq!(alone.refusal(), None);
    // And refuses one that has a column beside the sum: the key is not elementwise.
    let beside = join_walk(made_by(
        "polars.duration",
        json!({
            "days": col_then("a", vec![call("Expr.sum", json!({}))]),
            "hours": column_argument("k"),
        }),
    ));
    let refusal = beside.refusal().expect("a sum beside a column");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::KeyIsElementwise)
    );
}

#[test]
fn a_boolean_is_a_part_of_a_date_because_true_is_one_and_what_the_rows_hold_is_the_rows() {
    // A Boolean column of true is the month and the day 1, which Polars makes a date of: that a
    // row of false is no day is the rows' to say, so the walk does not refuse the dtype.
    for part in ["month", "day"] {
        let mut arguments = json!({ "year": integer_literal(2026), "month": integer_literal(1), "day": integer_literal(1) });
        arguments[part] = column_argument("f");
        for function in ["polars.date", "polars.datetime"] {
            let walk = walk_of(function, arguments.clone());
            assert_eq!(walk.refusal(), None, "{function} {part}");
        }
    }
}

#[test]
fn a_datetime_and_a_duration_are_named_as_their_first_part_for_the_keys_of_a_join() {
    // Polars names a function that is made of parts by the first of them, so two keys made of
    // `rk` are both named `rk`, and a join that pairs `a` with it twice repeats a pair of names.
    let datetime = || {
        made_by(
            "polars.datetime",
            json!({ "year": column_argument("rk"), "month": integer_literal(1), "day": integer_literal(1) }),
        )
    };
    let walk = join_keys_walk(
        vec![column_argument("a"), column_argument("a")],
        vec![datetime(), datetime()],
    );
    let refusal = walk.refusal().expect("the pair of names comes twice");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::JoinKeyNamesAreNotRepeated)
    );
    // A `Duration` is named by its weeks, which are the numeric literal 0 and so `literal` where
    // none are given, whatever else is.
    let length = || made_by("polars.duration", json!({ "days": column_argument("rk") }));
    let walk = join_keys_walk(
        vec![column_argument("a"), column_argument("a")],
        vec![length(), length()],
    );
    let refusal = walk.refusal().expect("the pair of names comes twice");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::JoinKeyNamesAreNotRepeated)
    );
}

#[test]
fn a_datetime_or_a_duration_of_numeric_literals_is_no_join_key_because_polars_aliases_it() {
    // Polars makes a literal of the call and names it by an alias, which a join's key may not hold.
    let folded = [
        ("polars.duration", json!({})),
        (
            "polars.duration",
            json!({ "days": integer_literal(1), "hours": integer_literal(2) }),
        ),
        (
            "polars.datetime",
            json!({ "year": integer_literal(2026), "month": integer_literal(3), "day": integer_literal(5) }),
        ),
    ];
    for (function, arguments) in folded {
        let walk = join_walk(made_by(function, arguments.clone()));
        let refusal = walk
            .refusal()
            .unwrap_or_else(|| panic!("{function} {arguments}"));
        let RefusalSource::Rule(rule) = refusal.refusal().source() else {
            panic!("{function}: {refusal:?}");
        };
        assert_eq!(
            rule.name(),
            "folded-function-is-no-join-key",
            "{function} {arguments}"
        );
        assert!(
            refusal
                .refusal()
                .reason()
                .contains("`pl.datetime` or `pl.duration` of literals only"),
            "{}",
            refusal.refusal().reason()
        );
    }
    // A column among the parts, or a zone, leaves the call a call, which has no alias.
    let kept = [
        ("polars.duration", json!({ "days": column_argument("a") })),
        (
            "polars.datetime",
            json!({
                "year": integer_literal(2026),
                "month": integer_literal(3),
                "day": integer_literal(5),
                "time_zone": { "time_zone": "UTC" },
            }),
        ),
        (
            "polars.datetime",
            json!({ "year": column_argument("a"), "month": integer_literal(3), "day": integer_literal(5) }),
        ),
    ];
    for (function, arguments) in kept {
        let walk = join_walk(made_by(function, arguments.clone()));
        assert_eq!(walk.refusal(), None, "{function} {arguments}");
    }
}

#[test]
fn what_a_function_gives_is_not_said_where_the_dtype_of_an_argument_is_not_known() {
    // A column the table does not have has no dtype, so the tables are not asked of the argument,
    // and Polars, which may refuse the argument for its dtype, is not said to give a date.
    let walk = walk_of(
        "polars.date",
        json!({ "year": integer_literal(2026), "month": integer_literal(1), "day": column_argument("missing") }),
    );
    assert_eq!(gives(&walk), None);
    assert!(walk.not_known().is_some());
    // Where every argument is known, it is.
    let known = walk_of(
        "polars.date",
        json!({ "year": integer_literal(2026), "month": integer_literal(1), "day": column_argument("k") }),
    );
    assert_eq!(
        gives(&known),
        select_after(Representative::Date, ResultLength::FrameLength)
    );
}

/// The walk of `select(polars.datetime(2026, 3, 5, time_zone=zone).dt.truncate(every))`.
fn truncated_in(zone: &str, every: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = crate::support::FixtureEngine::with_duration(truncate_reply);
    let context = engine.context(&request);
    let datetime = call(
        "polars.datetime",
        json!({
            "year": integer_literal(2026),
            "month": integer_literal(3),
            "day": integer_literal(5),
            "time_zone": { "time_zone": zone },
        }),
    );
    let truncate = call(
        "Expr.dt.truncate",
        json!({ "every": crate::support::string_literal(every) }),
    );
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(datetime, vec![truncate])]) }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

#[test]
fn a_duration_of_days_and_hours_is_refused_for_a_datetime_in_a_zone_that_is_not_utc() {
    // Polars truncates a `Datetime` in UTC by two days and a half, and refuses a `Datetime` in any
    // other zone, for a day there is not always 24 hours, so a `Duration` of days cannot be
    // mixed with hours.
    for zone in ["Europe/Berlin", "Australia/Lord_Howe", "Asia/Kolkata"] {
        let walk = truncated_in(zone, "2d12h");
        let refusal = walk.refusal().unwrap_or_else(|| panic!("{zone}"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(Rule::DurationIsValid),
            "{zone}"
        );
        assert!(
            refusal.refusal().reason().contains("cannot mix"),
            "{}",
            refusal.refusal().reason()
        );
        // A length of hours alone has no day to vary, in any zone.
        assert_eq!(truncated_in(zone, "36h").refusal(), None, "{zone}");
    }
    assert_eq!(truncated_in("UTC", "2d12h").refusal(), None);
}

#[test]
fn a_folded_duration_is_no_part_of_a_join_key_either() {
    // Polars refuses an alias anywhere in a key, so a condition that gives the folded call as a
    // value is refused as the call alone is.
    let folded = || made_by("polars.duration", json!({}));
    let key = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": folded() })),
            call("Then.otherwise", json!({ "statement": folded() })),
        ],
    );
    let walk = join_walk(key);
    let refusal = walk.refusal().expect("an alias in the key");
    let RefusalSource::Rule(rule) = refusal.refusal().source() else {
        panic!("{refusal:?}");
    };
    assert_eq!(rule.name(), "folded-function-is-no-join-key");
}

#[test]
fn a_duration_of_a_null_is_named_by_its_first_part_as_polars_does_not_fold_it() {
    // A null is no numeric value to make a literal of, so the call stays a call and is named by its
    // first part, which is `literal` where the weeks are not given: two such keys repeat the
    // name.
    let length = || {
        made_by(
            "polars.duration",
            json!({ "milliseconds": expression_from(
                call(
                    "polars.lit",
                    json!({ "value": { "boolean": null }, "dtype": { "dtype": "UInt8" } })
                ),
                vec![]
            ) }),
        )
    };
    let walk = join_keys_walk(
        vec![column_argument("a"), column_argument("a")],
        vec![length(), length()],
    );
    let refusal = walk.refusal().expect("the pair of names comes twice");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::JoinKeyNamesAreNotRepeated)
    );
}

/// Fixed answers for the duration inputs of the truncation rule below.
fn truncate_reply(text: &str, using: DurationUse, on: &TemporalDtype) -> Result<(), DurationError> {
    assert_eq!(using, DurationUse::Truncate);
    let TemporalDtype::Datetime(TimeUnit::Microseconds, Some(zone)) = on else {
        panic!("unexpected duration receiver {on:?}");
    };
    match (text, zone.as_str()) {
        ("2d12h", "Europe/Berlin" | "Australia/Lord_Howe" | "Asia/Kolkata") => Err(
            DurationError::new("cannot mix days and hours for this time zone".to_owned()),
        ),
        ("36h", "Europe/Berlin" | "Australia/Lord_Howe" | "Asia/Kolkata") | ("2d12h", "UTC") => {
            Ok(())
        }
        _ => panic!("unexpected duration question {text:?} for {zone:?}"),
    }
}
