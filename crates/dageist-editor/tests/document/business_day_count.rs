//! What the walk knows of `business_day_count`: it gives the one dtype, the integers of 32
//! bits, whatever it is given, so a key that is its count is judged as the integer it is, and not
//! let through as a key whose dtype is not known. The grid of the adapter's harness holds the
//! walk to Polars; these are the walk's own answers to the document.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::RangeCount;
use dageist_engine_contract::{Dtype, Field, Inputs, RefusalSource, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, column_argument, document, expression_from, grouping,
    schema,
};

fn walked_having(predicate: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    let text = document(vec![grouping(
        "g",
        json!({ "by": { "list": [column_argument("k")] } }),
        vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": { "list": [predicate] } }),
            ),
            call("LazyGroupBy.len", json!({})),
        ],
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("k", Dtype::String), ("d", Dtype::Date)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

fn the_count() -> Value {
    expression_from(
        call(
            "polars.business_day_count",
            json!({ "start": column_argument("d"), "end": column_argument("d") }),
        ),
        vec![],
    )
}

/// The predicate `lit(True).over(partition_by=key)`.
fn over(key: Value) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": true } })),
        vec![call(
            "Expr.over",
            json!({ "partition_by": { "list": [key] } }),
        )],
    )
}

#[test]
fn the_days_between_two_columns_are_a_value_for_each_row_which_a_having_does_not_take() {
    for predicate in [the_count(), over(the_count())] {
        let walk = walked_having(predicate);
        let refusal = walk.refusal().expect("the walk refuses it");
        assert!(
            matches!(refusal.refusal().source(), RefusalSource::Rule(rule)
                if rule.name() == "having-gives-one-value"),
            "{refusal:?}"
        );
    }
}

/// The walk of a select of `items` over two columns of dates.
fn selected(items: Vec<Value>) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = crate::support::engine_context(&request);
    let text = document(vec![crate::support::step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": crate::support::many(items) }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([
                ("d", Dtype::Date),
                ("e", Dtype::Date),
                (
                    "s",
                    Dtype::Struct(vec![
                        Field::new("d", Dtype::Int64),
                        Field::new("x", Dtype::Int64),
                    ]),
                ),
            ]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

fn the_days(start: &str, end: &str) -> Value {
    expression_from(
        call(
            "polars.business_day_count",
            json!({ "start": column_argument(start), "end": column_argument(end) }),
        ),
        vec![],
    )
}

/// The field `name` of the struct column `s`, which writes the column `name`.
fn field_of_the_struct(name: &str) -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": ["s"] } })),
        vec![call(
            "Expr.struct.field",
            json!({ "name": { "field": name } }),
        )],
    )
}

#[test]
fn the_days_between_two_dates_are_named_as_the_start_argument_is() {
    // Python Polars 2.2.0: `pl.business_day_count("d", "e")` is the column `d`, so a field of a
    // struct of that name beside it is a name written twice, which the walk refuses where a field
    // read writes it, and a field of another name is not.
    let alike = selected(vec![the_days("d", "e"), field_of_the_struct("d")]);
    let refusal = alike.refusal().expect("the walk refuses two of one name");
    assert!(
        matches!(refusal.refusal().source(), RefusalSource::Rule(rule)
            if rule.name() == "written-names-are-distinct"),
        "{refusal:?}"
    );
    let apart = selected(vec![the_days("d", "e"), field_of_the_struct("x")]);
    assert_eq!(apart.refusal(), None);
    let other = selected(vec![the_days("e", "d"), field_of_the_struct("d")]);
    assert_eq!(other.refusal(), None);
}
