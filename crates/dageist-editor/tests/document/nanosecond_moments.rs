//! The rule a moment in nanoseconds that nanoseconds cannot hold is refused by, where the walk
//! judges a call of `polars.datetime` and where the engine answers that a range's bound is one.
//! The refusals are the rule `nanosecond-moment-is-held`, not a reason without a rule, so that
//! the view names the rule.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::{RangeCount, RangeError, RangeRequest};
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, chain, document, field, schema, step, whole,
};

const RULE: &str = "nanosecond-moment-is-held";

/// The walk of `select(expression)` on a table of one column, `a`, of whole numbers, by an engine
/// that answers a question of a range with `reply`.
fn walked(expression: Value, reply: fn(&RangeRequest) -> Result<RangeCount, RangeError>) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_range(reply);
    let context = engine.context(&request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "many": [expression] } }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("a", Dtype::Int64)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

fn nothing_asked(request: &RangeRequest) -> Result<RangeCount, RangeError> {
    panic!("a call of polars.datetime asks no range: {request:?}")
}

fn the_rule_of(walk: &Walk) -> String {
    let refusal = walk.refusal().expect("the walk refuses it");
    match refusal.refusal().source() {
        RefusalSource::Rule(rule) => rule.name().to_owned(),
        other => panic!("a refusal of {other:?}, not of a rule: {refusal:?}"),
    }
}

fn moment_in_nanoseconds(year: Value) -> Value {
    chain(
        call(
            "polars.datetime",
            json!({
                "year": year,
                "month": whole(1),
                "day": whole(1),
                "time_unit": { "choice": "ns" },
            }),
        ),
        vec![],
    )
}

#[test]
fn a_moment_in_nanoseconds_of_a_year_they_do_not_hold_or_a_column_is_refused_by_the_rule() {
    // 2300 is past 2262, the last year nanoseconds hold, and a column may hold any year.
    for (probe, year) in [("2300", whole(2300)), ("a column", field("a"))] {
        let walk = walked(moment_in_nanoseconds(year), nothing_asked);
        assert_eq!(the_rule_of(&walk), RULE, "{probe}");
    }
    // A year they hold is made.
    let walk = walked(moment_in_nanoseconds(whole(2026)), nothing_asked);
    assert_eq!(walk.refusal(), None);
}

fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

fn range_of_moments(unit: &str) -> Value {
    let moment = |day: i64| {
        chain(
            call(
                "polars.datetime",
                json!({ "year": whole(2026), "month": whole(1), "day": whole(day) }),
            ),
            vec![],
        )
    };
    chain(
        call(
            "polars.datetime_range",
            json!({
                "start": moment(1),
                "end": moment(3),
                "interval": interval("1d"),
                "time_unit": { "choice": unit },
            }),
        ),
        vec![],
    )
}

#[test]
fn a_range_the_engine_says_has_a_moment_nanoseconds_do_not_hold_is_refused_by_the_rule() {
    let walk = walked(range_of_moments("ns"), |_| {
        Err(RangeError::NanosecondMoment(
            "the moment 2300-01-01 is outside the moments nanoseconds hold".to_owned(),
        ))
    });
    assert_eq!(the_rule_of(&walk), RULE);
    let reason = walk
        .refusal()
        .expect("refused")
        .refusal()
        .reason()
        .to_owned();
    assert!(reason.contains("2300-01-01"), "{reason}");
    // The same range the engine counts is made, and one it refuses for other words is refused by
    // the rule of ranges, which is another rule.
    let walk = walked(range_of_moments("ns"), |_| Ok(RangeCount::Exact(3)));
    assert_eq!(walk.refusal(), None);
    let walk = walked(range_of_moments("ns"), |_| {
        Err(RangeError::Polars("a range of no step".to_owned()))
    });
    assert_eq!(the_rule_of(&walk), "range-is-valid");
}
