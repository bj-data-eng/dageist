//! The rule that refuses a group by of keys all typed in, one of which makes values, where it goes
//! on to count its groups: Polars' streaming engine panics on the plan of its groups. The grid of the
//! adapter's harness holds the rule to Polars; these are the walk's own answers to the document.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::RangeCount;
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, chain, document, field, field_then, grouping, schema,
    whole,
};

const RULE: &str = "group-keys-read-a-column";

fn walked_document(written: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    // Every range or repeat typed in makes three values.
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    Document::read(written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("a", Dtype::Int64), ("n", Dtype::Int64)]),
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

/// The walk of a group by of `keys` finished by `then`.
fn walked_grouping(keys: Vec<Value>, then: Vec<Value>) -> Walk {
    walked_document(&document(vec![grouping(
        "g",
        json!({ "by": { "many": keys } }),
        then,
    )]))
}

fn range() -> Value {
    chain(
        call(
            "polars.int_range",
            json!({ "start": whole(0), "end": whole(3) }),
        ),
        vec![],
    )
}

fn repeat() -> Value {
    chain(
        call("polars.repeat", json!({ "value": whole(1), "n": whole(3) })),
        vec![],
    )
}

fn space() -> Value {
    chain(
        call(
            "polars.linear_space",
            json!({ "start": whole(0), "end": whole(1), "num_samples": whole(3) }),
        ),
        vec![],
    )
}

fn count_of_the_groups() -> Vec<Value> {
    vec![call("LazyGroupBy.len", json!({}))]
}

#[test]
fn a_group_by_of_keys_all_typed_in_one_of_which_makes_values_is_refused_where_it_counts_its_groups()
{
    for (label, keys) in [
        ("a range", vec![range()]),
        ("a repeat", vec![repeat()]),
        ("a linear space", vec![space()]),
        ("a repeat and a range", vec![repeat(), range()]),
        ("a literal and a range", vec![whole(1), range()]),
    ] {
        let walk = walked_grouping(keys, count_of_the_groups());
        assert_eq!(the_rule_of(&walk), RULE, "{label}");
    }
}

#[test]
fn a_group_by_with_a_key_that_reads_a_column_or_of_one_literal_that_counts_is_taken() {
    for (label, keys) in [
        ("a column", vec![field("a")]),
        ("a range and a column", vec![range(), field("a")]),
        ("a literal", vec![whole(1)]),
    ] {
        let walk = walked_grouping(keys, count_of_the_groups());
        // Another rule may refuse the keys, but not this one.
        if walk.refusal().is_some() {
            assert_ne!(the_rule_of(&walk), RULE, "{label}");
        }
    }
}

#[test]
fn a_group_by_of_keys_typed_in_that_aggregates_a_column_or_a_literal_is_taken() {
    let of_a_column = call(
        "LazyGroupBy.agg",
        json!({ "aggs": { "many": [field_then("a", vec![call("Expr.sum", json!({}))])] } }),
    );
    let of_a_literal = call(
        "LazyGroupBy.agg",
        json!({ "named_aggs": { "pairs": [[{ "columns": ["out"] }, whole(1)]] } }),
    );
    let of_none = call("LazyGroupBy.agg", json!({}));
    // Polars' streaming engine panics only where no aggregate reads a column either, as the count of
    // the groups does.
    for (label, then) in [
        ("an aggregate of a column", of_a_column),
        ("an aggregate of a literal", of_a_literal),
        ("no aggregate", of_none),
    ] {
        let walk = walked_grouping(vec![range()], vec![then]);
        if walk.refusal().is_some() {
            assert_ne!(the_rule_of(&walk), RULE, "{label}");
        }
    }
}

/// The literal 1 followed by the call `entry` given `other` as `parameter`.
fn literal_then(entry: &str, parameter: &str, other: Value) -> Value {
    chain(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![call(entry, json!({ parameter: other }))],
    )
}

/// The expression `expression` followed by the call `entry` given `arguments`.
fn followed_by(expression: &Value, entry: &str, arguments: Value) -> Value {
    let mut links = expression["expression"]["then"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    links.push(call(entry, arguments));
    chain(expression["expression"]["start"].clone(), links)
}

/// A condition of `predicate` that gives `then` where it holds and `otherwise` where it does not.
fn when_then_otherwise(predicate: Value, then: Value, otherwise: Value) -> Value {
    chain(
        call(
            "polars.when",
            json!({ "predicates": { "many": [predicate] } }),
        ),
        vec![
            call("When.then", json!({ "statement": then })),
            call("Then.otherwise", json!({ "statement": otherwise })),
        ],
    )
}

fn flag(flag: bool) -> Value {
    chain(
        call("polars.lit", json!({ "value": { "flag": flag } })),
        vec![],
    )
}

/// The range cast to text and split into lists, which a method of a list then reads.
fn lists_of_the_range(last: &str) -> Value {
    let text = followed_by(
        &range(),
        "Expr.cast",
        json!({ "dtype": { "dtype": "String" } }),
    );
    let split = followed_by(
        &text,
        "Expr.str.split",
        json!({ "by": crate::support::text(" ") }),
    );
    followed_by(&split, last, json!({}))
}

#[test]
fn a_group_by_of_a_key_that_makes_values_of_a_call_it_is_given_is_refused_where_it_counts_its_groups()
 {
    // The walk reckons the count of a key as it does where the values of items meet: a key that reads
    // no column and is not one value is planned by Polars as the call itself is, whether the call
    // starts the key or stands in it, and whatever the methods that follow it do per value.
    let sum = || followed_by(&range(), "Expr.sum", json!({}));
    for (label, key) in [
        (
            "a literal that the range is added to",
            literal_then("Expr.add", "other", range()),
        ),
        (
            "a literal filled by the range",
            literal_then("Expr.fill_null", "value", range()),
        ),
        (
            "a literal gathered by the range",
            literal_then("Expr.gather", "indices", range()),
        ),
        (
            "a literal clipped by the range",
            literal_then("Expr.clip", "upper_bound", range()),
        ),
        (
            "a literal that a repeat is added to",
            literal_then("Expr.add", "other", repeat()),
        ),
        (
            "a range with a literal added to it",
            followed_by(&range(), "Expr.add", json!({ "other": whole(1) })),
        ),
        (
            "the head of a range",
            followed_by(&range(), "Expr.head", json!({ "n": whole(1) })),
        ),
        (
            "the length of the lists a range's text splits into",
            lists_of_the_range("Expr.list.len"),
        ),
        (
            "the largest of the lists a range's text splits into",
            lists_of_the_range("Expr.list.max"),
        ),
        (
            "a condition compared on a range",
            when_then_otherwise(
                followed_by(&range(), "Expr.gt", json!({ "other": whole(1) })),
                whole(1),
                whole(2),
            ),
        ),
        (
            "a condition of a range",
            when_then_otherwise(flag(true), range(), whole(2)),
        ),
        (
            "a condition of one value or a range",
            when_then_otherwise(flag(true), whole(1), range()),
        ),
        (
            "the sum of a range, a range added to it",
            followed_by(&sum(), "Expr.add", json!({ "other": range() })),
        ),
    ] {
        let walk = walked_grouping(vec![key], count_of_the_groups());
        assert!(walk.refusal().is_some(), "{label}: the walk takes it");
        assert_eq!(the_rule_of(&walk), RULE, "{label}");
    }
}

#[test]
fn a_group_by_of_a_key_that_gives_one_value_of_a_range_is_taken() {
    let sum = || followed_by(&range(), "Expr.sum", json!({}));
    for (label, key) in [
        ("the sum of a range", sum()),
        (
            "a literal added to the sum of a range",
            literal_then("Expr.add", "other", sum()),
        ),
        (
            "the absolute value of the sum of a range",
            followed_by(&sum(), "Expr.abs", json!({})),
        ),
        (
            "the sum of a range and a literal",
            followed_by(&sum(), "Expr.add", json!({ "other": whole(1) })),
        ),
        (
            "the largest of a range and a literal",
            followed_by(
                &followed_by(&range(), "Expr.max", json!({})),
                "Expr.add",
                json!({ "other": whole(1) }),
            ),
        ),
        (
            "the first of a range and a literal",
            followed_by(
                &followed_by(&range(), "Expr.first", json!({})),
                "Expr.add",
                json!({ "other": whole(1) }),
            ),
        ),
        (
            "the sum of a range and the sum of a range",
            followed_by(&sum(), "Expr.add", json!({ "other": sum() })),
        ),
        (
            "a literal that a range replaces by a range",
            chain(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call(
                    "Expr.replace",
                    json!({ "old": range(), "new": range() }),
                )],
            ),
        ),
        (
            "a condition of one value and the sum of a range",
            when_then_otherwise(flag(true), whole(1), sum()),
        ),
    ] {
        let walk = walked_grouping(vec![key], count_of_the_groups());
        assert_eq!(walk.refusal(), None, "{label}");
    }
}

#[test]
fn a_group_by_of_a_key_that_reads_a_column_is_not_refused_by_the_rule() {
    let key = chain(
        call("polars.col", json!({ "name": { "columns": ["a"] } })),
        vec![call("Expr.add", json!({ "other": range() }))],
    );
    let walk = walked_grouping(vec![key], count_of_the_groups());
    // The values of the range are met with the rows by another rule.
    if walk.refusal().is_some() {
        assert_ne!(the_rule_of(&walk), RULE);
    }
}
