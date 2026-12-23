//! The rule that refuses the Booleans a call is given for each key when they do not pair with the
//! keys: a list of another length, and a list with a Boolean that is not set. Python refuses both
//! before it asks Polars. The grids of the adapter's harness hold the rule to Polars; these are the
//! walk's own answers to the document, for each of the seven entries that take Booleans for each
//! key.

use dageist_catalog::allowed::Representative;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, RefusalSource, Schema, TimeUnit, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    integer_literal, many, schema, step,
};

fn walked(written: &str) -> Walk {
    walked_over(&schema([("a", Dtype::Int64), ("b", Dtype::Int64)]), written)
}

fn walked_over(table: &Schema, written: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    Document::read(written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            table,
            &dageist_engine_contract::Inputs::new().facts(context.engine, context.request),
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

fn booleans(items: &[Option<bool>]) -> Value {
    many(
        items
            .iter()
            .map(|boolean| json!({ "boolean": boolean }))
            .collect(),
    )
}

/// The walk of the entry `id` with the keys `a` and `b` and the Booleans `given` for the parameter
/// `parameter`, each as the entry takes them.
fn walk_of(id: &str, parameter: &str, given: Value) -> Walk {
    let keys = many(vec![column_argument("a"), column_argument("b")]);
    match id {
        "LazyFrame.sort" => walked(&document(vec![step(
            "s",
            id,
            json!({ "by": keys, parameter: given }),
        )])),
        "LazyFrame.top_k" | "LazyFrame.bottom_k" => walked(&document(vec![step(
            "s",
            id,
            json!({ "k": { "integer": 2 }, "by": keys, parameter: given }),
        )])),
        "polars.arg_sort_by" => selected(expression_from(
            call(
                id,
                json!({ "exprs": column_argument("a"), "more_exprs": many(vec![column_argument("b")]), parameter: given }),
            ),
            vec![],
        )),
        "Expr.sort_by" => selected(col_then(
            "a",
            vec![call(
                id,
                json!({ "by": many(vec![column_argument("a")]), "more_by": many(vec![column_argument("b")]), parameter: given }),
            )],
        )),
        _ => selected(col_then(
            "a",
            vec![call(
                id,
                json!({ "by": keys, "k": integer_literal(2), parameter: given }),
            )],
        )),
    }
}

fn selected(expression: Value) -> Walk {
    walked(&document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )]))
}

/// Each entry with the parameter that holds its Booleans for each key.
const ENTRIES: [(&str, &str); 9] = [
    ("Expr.top_k_by", "reverse"),
    ("Expr.bottom_k_by", "reverse"),
    ("LazyFrame.top_k", "reverse"),
    ("LazyFrame.bottom_k", "reverse"),
    ("polars.arg_sort_by", "descending"),
    ("polars.arg_sort_by", "nulls_last"),
    ("Expr.sort_by", "descending"),
    ("LazyFrame.sort", "descending"),
    ("LazyFrame.sort", "nulls_last"),
];

#[test]
fn a_list_of_booleans_that_is_not_one_for_each_key_is_refused_by_its_rule() {
    for (id, parameter) in ENTRIES {
        for length in [0, 1, 3] {
            let walk = walk_of(id, parameter, booleans(&vec![Some(true); length]));
            assert_eq!(
                the_rule_of(&walk),
                "key-flags-are-one-for-each-key",
                "{id} {parameter} of {length}"
            );
        }
    }
}

#[test]
fn a_boolean_of_the_list_that_is_not_set_is_refused_by_the_same_rule() {
    for (id, parameter) in ENTRIES {
        let walk = walk_of(id, parameter, booleans(&[Some(true), None]));
        assert_eq!(
            the_rule_of(&walk),
            "key-flags-are-one-for-each-key",
            "{id} {parameter}"
        );
    }
}

#[test]
fn one_boolean_or_a_boolean_for_each_key_is_taken() {
    for (id, parameter) in ENTRIES {
        for given in [
            json!({ "boolean": true }),
            booleans(&[Some(false), Some(true)]),
            booleans(&[Some(true), Some(true)]),
        ] {
            assert_eq!(
                walk_of(id, parameter, given.clone()).refusal(),
                None,
                "{id} {parameter} {given}"
            );
        }
    }
}

#[test]
fn a_ranking_given_no_key_is_taken_as_a_step_given_none_is() {
    // Polars panics on a ranking of a column given no key where the table has rows, where it takes
    // the empty list of `sort_by` and of the steps, and its typing takes the list: the call it is
    // meant to accept stays allowed, and the grid `keys-empty` names the panic as a Polars bug.
    for id in ["Expr.top_k_by", "Expr.bottom_k_by"] {
        let walk = selected(col_then(
            "a",
            vec![call(
                id,
                json!({ "by": many(vec![]), "k": integer_literal(2) }),
            )],
        ));
        assert!(walk.refusal().is_none(), "{id}");
    }
    let walk = selected(col_then(
        "a",
        vec![call("Expr.sort_by", json!({ "by": many(vec![]) }))],
    ));
    assert!(walk.refusal().is_none(), "Expr.sort_by");
    for id in ["LazyFrame.top_k", "LazyFrame.bottom_k"] {
        let walk = walked(&document(vec![step(
            "s",
            id,
            json!({ "k": { "integer": 2 }, "by": many(vec![]) }),
        )]));
        assert!(walk.refusal().is_none(), "{id}");
    }
}

/// The dtype in full that the walk claims for the call that follows `before` others after the root
/// of the expression of the select, and the class of what it gives.
fn claimed_after(walk: &Walk, before: usize) -> (Option<Dtype>, Option<Representative>) {
    let expression = walk
        .expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len())
        .expect("an expression");
    let result = expression
        .calls()
        .get(before + 1)
        .and_then(|call| call.verdict())
        .and_then(|verdict| verdict.allowance())
        .and_then(|allowance| allowance.result())
        .expect("the walk says what the call gives");
    (result.dtype().cloned(), result.class())
}

#[test]
fn a_ranking_claims_the_datetime_of_its_column_with_the_unit_and_the_zone_the_column_has() {
    // Python Polars 2.2.0, `top_k_by(["b"], 1)` and `bottom_k_by(["b"], 1)` resolve the dtype of
    // the column in the unit and the zone it has: `Datetime('us', 'Asia/Tokyo')` of a column in
    // Tokyo, `Datetime('ms', 'UTC')`, `Datetime('ns', None)`, and a list of `Datetime` values in
    // Tokyo `List(Datetime('us', 'Asia/Tokyo'))`, of which the walk knows the class and no zone.
    // The tables measured the `Datetime` values in microseconds and in UTC alone.
    let tokyo = || Some("Asia/Tokyo".to_owned());
    let table = schema([
        ("b", Dtype::Int64),
        ("tokyo", Dtype::Datetime(TimeUnit::Microseconds, tokyo())),
        (
            "utc_ms",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
        ),
        ("plain_ns", Dtype::Datetime(TimeUnit::Nanoseconds, None)),
        (
            "tokyo_list",
            Dtype::List(Box::new(Dtype::Datetime(TimeUnit::Microseconds, tokyo()))),
        ),
    ]);
    for id in ["Expr.top_k_by", "Expr.bottom_k_by"] {
        let ranked = |column: &str, between: Vec<Value>| {
            let mut methods = between;
            methods.push(call(
                id,
                json!({ "by": many(vec![column_argument("b")]), "k": integer_literal(1) }),
            ));
            let walk = walked_over(
                &table,
                &document(vec![step(
                    "s",
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![col_then(column, methods)]) }),
                )]),
            );
            assert_eq!(walk.refusal(), None, "{id} {column}");
            walk
        };
        for (column, claimed) in [
            (
                "tokyo",
                Some(Dtype::Datetime(TimeUnit::Microseconds, tokyo())),
            ),
            (
                "utc_ms",
                Some(Dtype::Datetime(
                    TimeUnit::Milliseconds,
                    Some("UTC".to_owned()),
                )),
            ),
            (
                "plain_ns",
                Some(Dtype::Datetime(TimeUnit::Nanoseconds, None)),
            ),
            ("tokyo_list", None),
        ] {
            let (dtype, class) = claimed_after(&ranked(column, vec![]), 0);
            assert_eq!(dtype, claimed, "{id} {column}");
            assert!(class.is_some(), "{id} {column}");
        }
        // The first of a list of `Datetime` values in Tokyo is a `Datetime` in a zone that the
        // expression does not follow: Python resolves `Datetime('us', 'Asia/Tokyo')`, and the walk
        // claims the class alone, not the zone the tables measured.
        let (dtype, class) = claimed_after(
            &ranked("tokyo_list", vec![call("Expr.list.first", json!({}))]),
            1,
        );
        assert_eq!(dtype, None, "{id} the first of a list in Tokyo");
        assert_eq!(
            class,
            Some(Representative::DatetimeZoned),
            "{id} the first of a list in Tokyo"
        );
    }
}

/// The step `set_sorted` of the columns `a` and `b`, one in `column` and one in `more_columns`, or
/// both as a list in `column`, with its Booleans.
fn set_sorted_of(listed: bool, parameter: &str, given: Value) -> Walk {
    let mut arguments = if listed {
        json!({ "column": { "columns": ["a", "b"] } })
    } else {
        json!({
            "column": { "columns": ["a"] },
            "more_columns": { "list": [{ "columns": ["b"] }] },
        })
    };
    arguments[parameter] = given;
    walked(&document(vec![step(
        "s",
        "LazyFrame.set_sorted",
        arguments,
    )]))
}

#[test]
fn set_sorted_takes_one_boolean_a_list_of_one_or_a_boolean_for_each_column() {
    // Python Polars 2.2.0 compares the length of a list with the count of the names in `column`
    // and `more_columns`, and takes a list of one for any count.
    for listed in [false, true] {
        for parameter in ["descending", "nulls_last"] {
            for given in [
                json!({ "boolean": true }),
                booleans(&[Some(true)]),
                booleans(&[Some(false), Some(true)]),
            ] {
                assert_eq!(
                    set_sorted_of(listed, parameter, given.clone()).refusal(),
                    None,
                    "{parameter} {given}"
                );
            }
            for given in [
                booleans(&[]),
                booleans(&[Some(true); 3]),
                booleans(&[None]),
                booleans(&[Some(true), None]),
            ] {
                assert_eq!(
                    the_rule_of(&set_sorted_of(listed, parameter, given.clone())),
                    "key-flags-are-one-for-each-key",
                    "{parameter} {given}"
                );
            }
        }
    }
}
