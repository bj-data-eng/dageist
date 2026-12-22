//! `Expr.reinterpret`: the two rules that refuse it, which the walk says before and without asking
//! Polars of the rows. The grids of the adapter's harness hold both to Polars; these are the walk's
//! own answers to the document, each refused by exactly one named rule.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, Schema, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, document, engine_context, expression_from, schema, step,
};

const EXACTLY_ONE: &str = "reinterpret-takes-signed-or-a-dtype";
const OPEN_NUMBER: &str = "open-number-is-not-reinterpreted";

fn walked(written: &str, columns: Schema) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    Document::read(written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &columns,
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

/// The walk of `select(root.reinterpret(arguments))`, the methods in `methods` between `root` and
/// the call.
fn reinterpreted(root: Value, methods: Vec<Value>, arguments: Value) -> Walk {
    let mut then = methods;
    then.push(call("Expr.reinterpret", arguments));
    walked(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": { "list": [expression_from(root, then)] } }),
        )]),
        schema([("n", Dtype::Int64), ("f", Dtype::Float64)]),
    )
}

fn column(name: &str) -> Value {
    call("polars.col", json!({ "name": { "columns": [name] } }))
}

fn numeric_literal(value: Value, dtype: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(dtype) = dtype {
        arguments["dtype"] = json!({ "dtype": dtype });
    }
    call("polars.lit", arguments)
}

/// What the walk refused a step for: the name of the rule, and where it refused.
fn the_rule_of(walk: &Walk) -> (String, String) {
    let refusal = walk.refusal().expect("the walk refuses it");
    let rule = match refusal.refusal().source() {
        RefusalSource::Rule(rule) => rule.name().to_owned(),
        other => panic!("a refusal of {other:?}, not of a rule: {refusal:?}"),
    };
    (rule, format!("{:?}", refusal.location()))
}

fn signed(set: bool) -> Value {
    json!({ "signed": { "boolean": set } })
}

fn dtype(word: &str) -> Value {
    json!({ "dtype": { "dtype": word } })
}

fn merged(first: Value, second: Value) -> Value {
    let mut merged = first;
    for (name, value) in second.as_object().expect("arguments").clone() {
        merged[name] = value;
    }
    merged
}

#[test]
fn a_call_given_neither_signed_nor_a_dtype_is_refused_by_the_rule_at_the_call() {
    let walk = reinterpreted(column("n"), Vec::new(), json!({}));
    let (rule, location) = the_rule_of(&walk);
    assert_eq!(rule, EXACTLY_ONE);
    assert!(
        walk.refusal()
            .expect("refused")
            .refusal()
            .reason()
            .contains("reinterpret requires exactly one of `signed` or `dtype` to be specified")
    );
    assert!(
        !location.contains("dtype"),
        "refused at the call: {location}"
    );
}

#[test]
fn a_signed_written_as_none_is_not_given() {
    let none = json!({ "signed": { "boolean": null } });
    let alone = reinterpreted(column("n"), Vec::new(), none.clone());
    assert_eq!(the_rule_of(&alone).0, EXACTLY_ONE);
    let beside_a_dtype = reinterpreted(column("n"), Vec::new(), merged(none, dtype("UInt64")));
    assert_eq!(beside_a_dtype.refusal(), None);
}

#[test]
fn a_call_given_both_is_refused_by_the_rule_at_the_dtype() {
    for (set, word) in [
        (true, "UInt64"),
        (false, "Int64"),
        (true, "List(List(Int64))"),
    ] {
        let walk = reinterpreted(column("n"), Vec::new(), merged(signed(set), dtype(word)));
        let (rule, location) = the_rule_of(&walk);
        assert_eq!(rule, EXACTLY_ONE, "{set} {word}");
        assert!(
            location.contains("dtype"),
            "refused at the dtype: {location}"
        );
    }
}

#[test]
fn a_call_given_signed_or_a_dtype_alone_is_taken_of_a_numeric_column() {
    for arguments in [
        signed(true),
        signed(false),
        dtype("UInt64"),
        dtype("Float64"),
    ] {
        let walk = reinterpreted(column("n"), Vec::new(), arguments.clone());
        assert_eq!(walk.refusal(), None, "{arguments}");
    }
}

#[test]
fn a_numeric_literal_without_an_explicit_dtype_is_refused_by_the_rule_of_the_open_numbers() {
    for arguments in [signed(true), signed(false), dtype("Int32"), dtype("UInt64")] {
        for root in [
            numeric_literal(json!({ "integer": 1 }), None),
            numeric_literal(json!({ "float": 1.5 }), None),
        ] {
            let walk = reinterpreted(root, Vec::new(), arguments.clone());
            assert_eq!(the_rule_of(&walk).0, OPEN_NUMBER, "{arguments}");
        }
    }
    // What keeps the literal dynamic keeps it so.
    let walk = reinterpreted(
        numeric_literal(json!({ "integer": 1 }), None),
        vec![call("Expr.abs", json!({}))],
        signed(true),
    );
    assert_eq!(the_rule_of(&walk).0, OPEN_NUMBER);
    // An aggregate settles only the numeric literal it follows directly.
    let walk = reinterpreted(
        numeric_literal(json!({ "integer": 1 }), None),
        vec![call("Expr.abs", json!({})), call("Expr.sum", json!({}))],
        signed(true),
    );
    assert_eq!(the_rule_of(&walk).0, OPEN_NUMBER);
}

#[test]
fn a_numeric_literal_given_a_dtype_or_settled_is_taken() {
    let literal_with_dtype = numeric_literal(json!({ "integer": 1 }), Some("Int64"));
    assert_eq!(
        reinterpreted(literal_with_dtype, Vec::new(), signed(false)).refusal(),
        None
    );
    let cast = reinterpreted(
        numeric_literal(json!({ "integer": 1 }), None),
        vec![call("Expr.cast", json!({ "dtype": { "dtype": "Int64" } }))],
        dtype("Float64"),
    );
    assert_eq!(cast.refusal(), None);
    let summed = reinterpreted(
        numeric_literal(json!({ "integer": 1 }), None),
        vec![call("Expr.sum", json!({}))],
        signed(false),
    );
    assert_eq!(summed.refusal(), None);
    let running = reinterpreted(
        numeric_literal(json!({ "integer": 1 }), None),
        vec![call("Expr.cum_sum", json!({}))],
        signed(false),
    );
    assert_eq!(running.refusal(), None);
}

#[test]
fn the_rule_of_neither_and_both_wins_over_the_rule_of_the_open_numbers() {
    let neither = reinterpreted(
        numeric_literal(json!({ "integer": 1 }), None),
        Vec::new(),
        json!({}),
    );
    assert_eq!(the_rule_of(&neither).0, EXACTLY_ONE);
    let both = reinterpreted(
        numeric_literal(json!({ "integer": 1 }), None),
        Vec::new(),
        merged(signed(true), dtype("Int32")),
    );
    assert_eq!(the_rule_of(&both).0, EXACTLY_ONE);
}

#[test]
fn a_column_that_is_not_numeric_is_refused_by_the_tables_and_no_rule() {
    // A call that gives one of the two is Polars' to answer of a dtype it does not take.
    let walk = walked(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": { "list": [expression_from(
                column("s"),
                vec![call("Expr.reinterpret", signed(true))],
            )] } }),
        )]),
        schema([("s", Dtype::String)]),
    );
    let refusal = walk.refusal().expect("a string is not numeric");
    assert!(!matches!(
        refusal.refusal().source(),
        RefusalSource::Rule(_)
    ));
}
