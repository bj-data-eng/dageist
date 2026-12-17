//! The walk resolves time zones under the policy the engine it is given reports, never under the
//! process environment: a name outside the time zone database is refused under validation and
//! kept, as Polars keeps it with its parse-error bypass, under the bypass.

use dageist_editor::document::{Cause, Document, ReadError, Walk};
use dageist_engine_contract::{Dtype, DtypeError, Inputs, RefusalSource, TimeUnit, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, expression_from,
    integer_literal, named, schema, step,
};

const UNKNOWN: &str = "Not/AZone";

fn walked_under(policy: TimeZonePolicy, text: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_time_zone_policy(policy);
    let context = engine.context(&request);
    let source = schema([
        ("timestamp", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("a", Dtype::Int64),
    ]);
    Document::read(text, policy).expect("a document").steps()[0]
        .walk(
            0,
            &source,
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

fn selecting(expression: Value) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("out", expression)]) }),
    )])
}

/// A `Datetime` of numeric literals, in the zone `zone`.
fn datetime_in(zone: &str) -> Value {
    call(
        "polars.datetime",
        json!({
            "year": integer_literal(2026),
            "month": integer_literal(3),
            "day": integer_literal(5),
            "time_zone": { "time_zone": zone },
        }),
    )
}

fn refused_by(walk: &Walk) -> Option<&'static str> {
    walk.refusal()
        .map(|walked| match walked.refusal().source() {
            RefusalSource::Rule(rule) => rule.name(),
            other => panic!("a rule was expected: {other:?}"),
        })
}

#[test]
fn a_zone_outside_the_database_is_refused_under_validation_and_kept_under_the_bypass() {
    let replaced = selecting(col_then(
        "timestamp",
        vec![call(
            "Expr.dt.replace_time_zone",
            json!({ "time_zone": { "time_zone": UNKNOWN } }),
        )],
    ));
    let validated = walked_under(TimeZonePolicy::Validate, &replaced);
    assert_eq!(refused_by(&validated), Some("time-zone-is-valid"));
    let reason = validated.refusal().expect("refused").refusal().reason();
    assert!(reason.contains(UNKNOWN), "{reason}");
    assert_eq!(
        walked_under(TimeZonePolicy::Bypass, &replaced).refusal(),
        None
    );
}

#[test]
fn a_datetime_made_in_a_zone_outside_the_database_has_that_zone_only_under_the_bypass() {
    // Two `Datetime` values in two zones are no operands of a comparison. The walk knows the zone a
    // `Datetime` is made in only where it resolves it, so the clash is found where the bypass keeps
    // the name, and the name is refused where validation does.
    let compared = selecting(expression_from(
        datetime_in(UNKNOWN),
        vec![call(
            "Expr.eq",
            json!({ "other": expression_from(datetime_in("UTC"), vec![]) }),
        )],
    ));
    let validated = walked_under(TimeZonePolicy::Validate, &compared);
    assert_eq!(refused_by(&validated), Some("time-zone-is-valid"));
    let bypassed = walked_under(TimeZonePolicy::Bypass, &compared);
    assert_eq!(refused_by(&bypassed), Some("moments-share-a-zone"));
    let reason = bypassed.refusal().expect("refused").refusal().reason();
    assert!(reason.contains(UNKNOWN), "{reason}");
}

#[test]
fn a_zone_the_database_names_is_read_alike_under_both_policies() {
    let compared = selecting(expression_from(
        datetime_in("Europe/Berlin"),
        vec![call(
            "Expr.eq",
            json!({ "other": expression_from(datetime_in("UTC"), vec![]) }),
        )],
    ));
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        let walk = walked_under(policy, &compared);
        assert_eq!(
            refused_by(&walk),
            Some("moments-share-a-zone"),
            "{policy:?}"
        );
    }
    let untouched = selecting(column_argument("a"));
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        assert_eq!(walked_under(policy, &untouched).refusal(), None);
    }
}

#[test]
fn a_dtype_in_a_zone_outside_the_database_is_read_under_the_bypass_only() {
    let literal = selecting(expression_from(
        call(
            "polars.lit",
            json!({
                "value": { "integer": 1 },
                "dtype": { "dtype": format!("Datetime(time_unit='us', time_zone='{UNKNOWN}')") },
            }),
        ),
        vec![],
    ));
    let ReadError::Refused(refusal) =
        Document::read(&literal, TimeZonePolicy::Validate).expect_err("validation refuses it")
    else {
        panic!("a refusal was expected");
    };
    assert!(
        matches!(refusal.cause(), Cause::Dtype(DtypeError::TimeZone { zone, .. }) if zone == UNKNOWN),
        "{refusal}"
    );
    let kept = Document::read(&literal, TimeZonePolicy::Bypass).expect("the bypass keeps the zone");
    // What is written reads back as the same document, under the policy that read it.
    assert_eq!(
        Document::read(&kept.write(), TimeZonePolicy::Bypass).expect("it reads back"),
        kept
    );
}
