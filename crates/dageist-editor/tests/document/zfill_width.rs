//! The rule that refuses a string padded with zeros to more characters than Polars writes: it
//! panics on a padding wider than a format holds, in every build. The grid of the adapter's harness
//! holds the rule to Polars; these are the walk's own answers to the document.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::RangeCount;
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, integer_literal,
    schema, step,
};

const RULE: &str = "zfill-width-fits";

/// The widest a string is padded with zeros to that the engine takes.
const MOST_ZFILL: i64 = 65_535;

fn walked_document(written: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    Document::read(written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("s", Dtype::String), ("n", Dtype::Int64)]),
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

/// The walk of `select(s.str.zfill(length))`.
fn zero_padded(length: Value) -> Walk {
    walked_document(&document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": [col_then(
            "s",
            vec![call("Expr.str.zfill", json!({ "length": length }))],
        )] } }),
    )]))
}

#[test]
fn a_string_padded_with_zeros_past_the_width_polars_writes_is_refused_by_the_rule() {
    for length in [MOST_ZFILL + 1, 70_000, i64::from(i32::MAX)] {
        let walk = zero_padded(integer_literal(length));
        assert_eq!(the_rule_of(&walk), RULE, "{length}");
        let reason = walk
            .refusal()
            .expect("refused")
            .refusal()
            .reason()
            .to_owned();
        assert!(
            reason.contains(&length.to_string()),
            "the width is in the words: {reason}"
        );
    }
}

#[test]
fn a_string_padded_with_zeros_to_the_width_polars_writes_or_less_is_taken() {
    for length in [0, 1, MOST_ZFILL - 1, MOST_ZFILL] {
        assert_eq!(
            zero_padded(integer_literal(length)).refusal(),
            None,
            "{length}"
        );
    }
}

#[test]
fn a_width_the_rows_decide_is_left_to_the_run_where_the_call_is_built() {
    let walk = zero_padded(column_argument("n"));
    assert!(
        walk.refusal().is_none(),
        "the walk cannot tell a width the rows hold: {:?}",
        walk.refusal()
    );
}

#[test]
fn a_width_past_what_polars_writes_is_refused_in_every_context() {
    let padded = col_then(
        "s",
        vec![call(
            "Expr.str.zfill",
            json!({ "length": integer_literal(MOST_ZFILL + 1) }),
        )],
    );
    let expressions = [
        (
            "a select",
            "LazyFrame.select",
            json!({ "exprs": { "list": [padded.clone()] } }),
        ),
        (
            "with_columns",
            "LazyFrame.with_columns",
            json!({ "exprs": { "list": [padded.clone()] } }),
        ),
        (
            "a sort key",
            "LazyFrame.sort",
            json!({ "by": { "list": [padded.clone()] } }),
        ),
    ];
    for (context, entry, arguments) in expressions {
        let walk = walked_document(&document(vec![step("s", entry, arguments)]));
        assert_eq!(the_rule_of(&walk), RULE, "{context}");
    }
}
