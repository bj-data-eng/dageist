//! What the walk knows of a list literal: `polars.lit` of a list is one value of the dtype of a
//! list, which Python types by its elements or takes as the dtype given, and the walk refuses by a
//! rule what Python refuses whatever the values are. The grid of the adapter's harness holds the
//! rules to Polars; these are the walk's own answers to the document.

use dageist_catalog::allowed::{Inner, Representative};
use dageist_editor::allowed::After;
use dageist_editor::document::Document;
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Schema, Segment, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_call, document, engine_context, expression_from, many, step,
};

fn schema() -> Schema {
    Schema::try_from_columns(vec![Field::new("n", Dtype::Int64)]).expect("distinct column names")
}

fn items(literals: &[&str]) -> Value {
    json!({
        "list": literals
            .iter()
            .map(|literal| match *literal {
                "integer" => json!({ "integer": 1 }),
                "float" => json!({ "float": 1.5 }),
                "string" => json!({ "string": "a" }),
                "boolean" => json!({ "boolean": true }),
                _ => json!({ "boolean": null }),
            })
            .collect::<Vec<_>>()
    })
}

fn lit(literals: &[&str], dtype: Option<&str>) -> Value {
    let mut arguments = json!({ "value": items(literals) });
    if let Some(dtype) = dtype {
        arguments["dtype"] = json!({ "dtype": dtype });
    }
    expression_from(call("polars.lit", arguments), vec![])
}

/// The walk of `select(expression)` over the one column `n`: its refusing rule, or its class.
fn walked(expression: Value) -> Result<Option<Representative>, String> {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let inputs = Inputs::new();
    let facts = inputs.facts(context.engine, context.request);
    let walk = document.steps()[0]
        .walk(0, &schema(), &facts, context.questions())
        .expect("a walk");
    if let Some(refusal) = walk.refusal() {
        return Err(match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        });
    }
    Ok(walk
        .expressions()
        .iter()
        .find(|walked| walked.location().path() == path)
        .and_then(|walked| walked.insertion_points().last().copied().flatten())
        .and_then(|insertion_point| match insertion_point.after() {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        }))
}

#[test]
fn a_list_literal_without_an_explicit_dtype_is_a_list_of_the_dtype_its_elements_give() {
    assert_eq!(
        walked(lit(&["integer", "integer"], None)),
        Ok(Some(Representative::List(Inner::Int64)))
    );
    assert_eq!(
        walked(lit(&["float", "integer", "boolean"], None)),
        Ok(Some(Representative::List(Inner::Float64)))
    );
    assert_eq!(
        walked(lit(&["null", "string"], None)),
        Ok(Some(Representative::List(Inner::String)))
    );
}

#[test]
fn a_list_literal_of_elements_python_does_not_read_as_one_dtype_is_refused_by_its_rule() {
    for literals in [
        vec!["integer", "string"],
        vec!["string", "integer"],
        vec!["boolean", "integer"],
        vec!["integer", "null", "string"],
    ] {
        assert_eq!(
            walked(lit(&literals, None)),
            Err("typed-list-meets-one-dtype".to_owned()),
            "{literals:?}"
        );
    }
}

#[test]
fn a_list_literal_given_the_dtype_of_a_scalar_is_refused_by_its_rule() {
    assert_eq!(
        walked(lit(&["integer"], Some("Int64"))),
        Err("typed-list-is-given-a-list-dtype".to_owned())
    );
}

#[test]
fn elements_a_dtype_given_does_not_read_are_refused_by_their_rule_and_the_others_are_allowed() {
    for (literals, dtype) in [
        (vec!["float"], "List(Int8)"),
        (vec!["string"], "List(Int64)"),
        (vec!["integer"], "List(String)"),
        (vec!["integer", "string"], "List(Date)"),
    ] {
        assert_eq!(
            walked(lit(&literals, Some(dtype))),
            Err("typed-list-elements-fit-their-dtype".to_owned()),
            "{literals:?} as {dtype}"
        );
    }
    assert_eq!(
        walked(lit(&["integer", "boolean"], Some("List(Int8)"))),
        Ok(Some(Representative::List(Inner::Int8)))
    );
}

#[test]
fn a_list_literal_is_what_is_in_looks_up_and_the_walk_gives_one_boolean_for_each_row() {
    let is_in = expression_from(
        col_call("n"),
        vec![call(
            "Expr.is_in",
            json!({ "other": lit(&["integer", "integer"], None) }),
        )],
    );
    assert_eq!(walked(is_in), Ok(Some(Representative::Boolean)));
}

#[test]
fn a_list_literal_of_what_is_no_value_is_no_document() {
    // An item that is an expression is refused where the document is read, by the type of the
    // value, so the walk never types a list of one.
    let item = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [crate::support::column_argument("n")] } }),
        ),
        vec![],
    );
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )]);
    let error = Document::read(&text, TimeZonePolicy::Validate).expect_err("no document");
    assert!(
        format!("{error:?}").contains("an integer, float, string or Boolean literal"),
        "{error:?}"
    );
}
