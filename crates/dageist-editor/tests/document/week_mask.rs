//! The rules that refuse the week mask of a business-day call that Python or Polars refuse
//! whatever the dates are: a mask that is not seven Booleans, one with a Boolean left unset, and
//! one with no day on. The grid of the adapter's harness holds the rules to Polars; these are the
//! walk's own answers to the document.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::RangeCount;
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, expression_from,
    schema, step,
};

fn walked_document(written: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    Document::read(written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("d", Dtype::Date)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

fn the_rule_of(walk: &Walk) -> String {
    let refusal = walk.refusal().expect("the walk refuses it");
    match refusal.refusal().source() {
        RefusalSource::Rule(rule) => rule.name().to_owned(),
        other => panic!("a refusal of {other:?}, not of a rule: {refusal:?}"),
    }
}

fn booleans(mask: &[Option<bool>]) -> Value {
    json!({ "list": mask.iter().map(|boolean| json!({ "boolean": boolean })).collect::<Vec<_>>() })
}

/// The walk of `select(d.dt.is_business_day(week_mask=mask))`.
fn counted_by(mask: &[Option<bool>]) -> Walk {
    walked_document(&document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": [col_then(
            "d",
            vec![call("Expr.dt.is_business_day", json!({ "week_mask": booleans(mask) }))],
        )] } }),
    )]))
}

/// The walk of `select(business_day_count(d, d, week_mask=mask))`.
fn counted_between(mask: &[Option<bool>]) -> Walk {
    walked_document(&document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": [expression_from(
            call("polars.business_day_count", json!({
                "start": column_argument("d"),
                "end": column_argument("d"),
                "week_mask": booleans(mask),
            })),
            vec![],
        )] } }),
    )]))
}

#[test]
fn a_week_mask_with_no_day_on_is_refused_by_its_rule() {
    assert_eq!(
        the_rule_of(&counted_by(&[Some(false); 7])),
        "week-mask-has-a-business-day"
    );
    assert_eq!(
        the_rule_of(&counted_between(&[Some(false); 7])),
        "week-mask-has-a-business-day"
    );
}

#[test]
fn a_week_mask_of_another_length_or_with_an_unset_boolean_is_refused_by_its_rule() {
    for length in [0, 1, 6, 8] {
        assert_eq!(
            the_rule_of(&counted_by(&vec![Some(true); length])),
            "week-mask-is-seven-flags",
            "{length}"
        );
    }
    let mut unset = [Some(true); 7];
    unset[2] = None;
    assert_eq!(the_rule_of(&counted_by(&unset)), "week-mask-is-seven-flags");
    assert_eq!(
        the_rule_of(&counted_between(&unset)),
        "week-mask-is-seven-flags"
    );
}

#[test]
fn a_week_mask_of_seven_booleans_with_a_day_on_is_taken() {
    let monday_to_friday: Vec<Option<bool>> = (0..7).map(|day| Some(day < 5)).collect();
    assert_eq!(counted_by(&monday_to_friday).refusal(), None);
    assert_eq!(counted_between(&monday_to_friday).refusal(), None);
}
