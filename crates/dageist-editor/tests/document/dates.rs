//! Zone compatibility and date window placement in the walk.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::LiteralError;
use dageist_engine_contract::{
    DocumentDtype, Dtype, Inputs, LiteralValue, RefusalSource, Scalar, ScalarValue, TimeUnit,
    TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, document, expression_from, named, schema, step,
};

fn cast_literal(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    assert_eq!(value, &LiteralValue::Integer(1));
    let held = match dtype.as_dtype() {
        Dtype::Date => ScalarValue::Date(1),
        Dtype::Datetime(TimeUnit::Microseconds, Some(zone))
            if matches!(zone.as_str(), "UTC" | "Europe/Berlin") =>
        {
            ScalarValue::Datetime(1)
        }
        other => panic!("unexpected cast literal in a date walk: {other:?}"),
    };
    Ok(Scalar::new(dtype.as_dtype().clone(), held).expect("a checked value"))
}

fn walked(text: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_cast_literal(cast_literal);
    let context = engine.context(&request);
    let source = schema([
        ("document_id", Dtype::String),
        ("timestamp", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("step_to", Dtype::String),
        ("owner", Dtype::String),
        ("row_days", Dtype::Int64),
    ]);
    Document::read(text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &source,
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

/// The one-step document that selects `expression` as the column `out`.
fn selecting(expression: Value) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("out", expression)]) }),
    )])
}

/// A call whose argument `time_zone` is the zone `zone`, or no zone for `None`.
fn in_zone(id: &str, zone: Option<&str>) -> Value {
    call(id, json!({ "time_zone": { "time_zone": zone } }))
}

/// A call whose arguments are `time_zone` and the words `ambiguous` and `non_existent`.
fn datetimes_then_all(then: Vec<Value>) -> Value {
    col_then("timestamp", then)
}

/// The date 1970-01-02, a value of one row, with `then` after it.
fn a_date_then(then: Vec<Value>) -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({
                "value": { "integer": 1 },
                "dtype": { "dtype": "Date" },
            }),
        ),
        then,
    )
}

fn replaced_by_the_days_open() -> Value {
    call(
        "Expr.dt.replace",
        json!({ "month": crate::support::column_argument("row_days") }),
    )
}

fn over_the_owners() -> Value {
    call(
        "Expr.over",
        json!({ "partition_by": crate::support::many(vec![crate::support::column_argument("owner")]) }),
    )
}

#[test]
fn a_date_of_one_row_that_a_part_widens_is_no_input_of_a_window() {
    // Polars broadcasts the one date to each of the parts where it is selected, and refuses it when
    // a window must map it to as many values as the table has rows.
    let widened = selecting(a_date_then(vec![
        replaced_by_the_days_open(),
        over_the_owners(),
    ]));
    let walk = walked(&widened);
    let refusal = walk.refusal().expect("the walk refuses it");
    assert!(
        matches!(refusal.refusal().source(), RefusalSource::Rule(rule)
            if rule.name() == "window-input-is-not-widened"),
        "{:?}",
        refusal.refusal().source()
    );
    assert!(
        refusal.refusal().reason().contains("`over`"),
        "{}",
        refusal.refusal().reason()
    );
    // Selected alone it is broadcast to each part, and a value of many rows is no value that a part
    // widens, so a window takes it.
    let alone = selecting(a_date_then(vec![replaced_by_the_days_open()]));
    assert_eq!(walked(&alone).refusal(), None);
    let many = selecting(datetimes_then_all(vec![
        replaced_by_the_days_open(),
        over_the_owners(),
    ]));
    assert_eq!(walked(&many).refusal(), None);
}

#[test]
fn datetimes_in_different_zones_are_no_operands_of_a_comparison_a_difference_or_a_fill() {
    // 02:00 in Berlin and in UTC are not the same dtype to Polars, which finds no dtype the two
    // have in common, so it refuses to compare, subtract or fill them, as it does for any two
    // dtypes that have none.
    let berlin = || {
        vec![
            in_zone("Expr.dt.replace_time_zone", Some("UTC")),
            in_zone("Expr.dt.convert_time_zone", Some("Europe/Berlin")),
        ]
    };
    let utc = || datetimes_then_all(vec![in_zone("Expr.dt.replace_time_zone", Some("UTC"))]);
    for (id, parameter) in [
        ("Expr.le", "other"),
        ("Expr.eq", "other"),
        ("Expr.eq_missing", "other"),
        ("Expr.ne_missing", "other"),
        ("Expr.ne", "other"),
        ("Expr.lt", "other"),
        ("Expr.gt", "other"),
        ("Expr.ge", "other"),
        ("Expr.is_between", "lower_bound"),
        ("Expr.sub", "other"),
        ("Expr.fill_null", "value"),
    ] {
        let mut methods = berlin();
        methods.push(call(id, json!({ parameter: utc() })));
        let walk = walked(&selecting(datetimes_then_all(methods)));
        let walked = walk
            .refusal()
            .unwrap_or_else(|| panic!("{id}: the walk refuses it"));
        assert!(
            matches!(walked.refusal().source(), RefusalSource::Rule(rule)
                if rule.name() == "moments-share-a-zone"),
            "{id}: {:?}",
            walked.refusal().source()
        );
        assert!(
            walked.refusal().reason().contains("Europe/Berlin"),
            "{id}: {}",
            walked.refusal().reason()
        );
    }
    // The same zone is the same dtype, however the `Datetime` came to be in it.
    let mut methods = berlin();
    methods.push(call(
        "Expr.le",
        json!({ "other": datetimes_then_all(berlin()) }),
    ));
    let walk = walked(&selecting(datetimes_then_all(methods)));
    assert_eq!(walk.refusal(), None);
}

/// The `Datetime` 1 microsecond after the Unix epoch in `zone`, a literal that has the zone.
fn datetime_in(zone: &str) -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({
                "value": { "integer": 1 },
                "dtype": { "dtype": format!("Datetime(time_unit='us', time_zone='{zone}')") },
            }),
        ),
        vec![],
    )
}

fn in_utc() -> Vec<Value> {
    vec![in_zone("Expr.dt.replace_time_zone", Some("UTC"))]
}

fn refused_for_the_zones(walk: &Walk, id: &str, zones: &[&str]) {
    let walked = walk
        .refusal()
        .unwrap_or_else(|| panic!("{id}: the walk refuses it"));
    assert!(
        matches!(walked.refusal().source(), RefusalSource::Rule(rule)
            if rule.name() == "moments-share-a-zone"),
        "{id}: {:?}",
        walked.refusal().source()
    );
    for zone in zones {
        assert!(
            walked.refusal().reason().contains(zone),
            "{id}: {}",
            walked.refusal().reason()
        );
    }
}

#[test]
fn a_replacement_is_judged_by_its_new_values_and_its_default_and_not_by_the_value_it_follows() {
    // `replace_strict` of a `Datetime` in UTC by `Datetime` values in Berlin gives `Datetime`
    // values in Berlin, whatever zone the value it follows is in; its default is cast to a
    // supertype with the new values and must share their zone.
    let replace = |new: Value, default: Value| {
        let mut methods = in_utc();
        methods.push(call(
            "Expr.replace_strict",
            json!({ "old": datetime_in("UTC"), "new": new, "default": default }),
        ));
        selecting(datetimes_then_all(methods))
    };
    let same = replace(datetime_in("Europe/Berlin"), datetime_in("Europe/Berlin"));
    assert_eq!(walked(&same).refusal(), None);
    let apart = replace(datetime_in("Europe/Berlin"), datetime_in("UTC"));
    refused_for_the_zones(&walked(&apart), "replace_strict", &["Europe/Berlin", "UTC"]);
}

#[test]
fn the_values_of_a_condition_and_a_fill_value_are_datetimes_in_one_zone() {
    let berlin = || {
        let mut methods = in_utc();
        methods.push(in_zone("Expr.dt.convert_time_zone", Some("Europe/Berlin")));
        datetimes_then_all(methods)
    };
    let utc = || datetimes_then_all(in_utc());
    let condition = |then: Value, otherwise: Value| {
        selecting(expression_from(
            call(
                "polars.when",
                json!({ "predicates": crate::support::many(vec![col_then(
                    "owner",
                    vec![call("Expr.is_null", json!({}))],
                )]) }),
            ),
            vec![
                call("When.then", json!({ "statement": then })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        ))
    };
    let walk = walked(&condition(berlin(), utc()));
    refused_for_the_zones(&walk, "otherwise", &["Europe/Berlin", "UTC"]);
    assert_eq!(walked(&condition(utc(), utc())).refusal(), None);
    // A fill of a shift is one of the values, and Polars cannot place a `Datetime` of another zone
    // in it.
    let mut methods = berlin_methods();
    methods.push(call(
        "Expr.shift",
        json!({ "fill_value": datetime_in("UTC") }),
    ));
    let walk = walked(&selecting(datetimes_then_all(methods)));
    refused_for_the_zones(&walk, "shift", &["Europe/Berlin", "UTC"]);
}

#[test]
fn the_values_of_a_chained_condition_are_datetimes_in_one_zone_with_or_without_an_otherwise() {
    // Polars casts the values of a condition to their supertype at schema resolution, so a `then`
    // of an expression that has another zone than the values before it is refused, with an
    // `otherwise` after it or not.
    let berlin = || {
        let mut methods = in_utc();
        methods.push(in_zone("Expr.dt.convert_time_zone", Some("Europe/Berlin")));
        datetimes_then_all(methods)
    };
    let utc = || datetimes_then_all(in_utc());
    let predicate = || {
        crate::support::many(vec![col_then(
            "owner",
            vec![call("Expr.is_null", json!({}))],
        )])
    };
    let chained = |values: Vec<Value>, otherwise: Option<Value>| {
        let mut values = values.into_iter();
        let mut methods = vec![call(
            "When.then",
            json!({ "statement": values.next().expect("a first value") }),
        )];
        for (at, value) in values.enumerate() {
            let when = if at == 0 {
                "Then.when"
            } else {
                "ChainedThen.when"
            };
            methods.push(call(when, json!({ "predicates": predicate() })));
            methods.push(call("ChainedWhen.then", json!({ "statement": value })));
        }
        if let Some(value) = otherwise {
            let id = if methods.len() > 1 {
                "ChainedThen.otherwise"
            } else {
                "Then.otherwise"
            };
            methods.push(call(id, json!({ "statement": value })));
        }
        selecting(expression_from(
            call("polars.when", json!({ "predicates": predicate() })),
            methods,
        ))
    };
    // The second value, and a later one, and with an `otherwise` that agrees.
    for (values, otherwise) in [
        (vec![berlin(), utc()], None),
        (vec![utc(), utc(), berlin()], None),
        (vec![berlin(), utc()], Some(utc())),
    ] {
        let walk = walked(&chained(values, otherwise));
        refused_for_the_zones(&walk, "a chained condition", &["Europe/Berlin", "UTC"]);
    }
    // The same zone is one dtype, and a condition that stops at its first `then` has one value.
    for (values, otherwise) in [
        (vec![utc(), utc()], None),
        (vec![berlin(), berlin(), berlin()], None),
        (vec![berlin()], None),
    ] {
        let walk = walked(&chained(values, otherwise));
        assert_eq!(walk.refusal(), None);
    }
}

fn berlin_methods() -> Vec<Value> {
    let mut methods = in_utc();
    methods.push(in_zone("Expr.dt.convert_time_zone", Some("Europe/Berlin")));
    methods
}
