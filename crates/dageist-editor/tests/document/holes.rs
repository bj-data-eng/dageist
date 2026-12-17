//! A hole is where the editor has not picked what an expression begins with.

use crate::support::{
    RequestContext, call, document, engine_context, expression_from, many, schema, step,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint};
use dageist_editor::document::{Document, ReadError};
use dageist_engine_contract::{Dtype, Inputs, Segment, TimeZonePolicy};
use serde_json::{Value, json};

/// The expression argument that begins with no function picked and continues with `then`.
fn hole(then: Vec<Value>) -> Value {
    expression_from(json!({ "hole": null }), then)
}

fn shift_by_a_hole() -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": ["a"] } })),
        vec![call("Expr.shift", json!({ "n": hole(vec![]) }))],
    )
}

#[test]
fn a_hole_is_read_and_written_back_as_it_was() {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![shift_by_a_hole()]) }),
    )]);
    let read = Document::read(&text, TimeZonePolicy::Validate).expect("a document with a hole");
    let written: Value = serde_json::from_str(&read.write()).expect("JSON");
    let expected: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(written, expected);
}

#[test]
fn a_hole_that_is_not_null_is_refused_with_its_location() {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(json!({ "hole": 1 }), vec![])]) }),
    )]);
    let ReadError::Refused(refusal) =
        Document::read(&text, TimeZonePolicy::Validate).expect_err("refused")
    else {
        panic!("a syntax error");
    };
    assert_eq!(refusal.location().step_index(), Some(0));
    assert!(refusal.cause().to_string().contains("hole"), "{refusal}");
}

#[test]
fn a_hole_keeps_the_expression_walked_before_its_argument() {
    let text = document(vec![step(
        "first",
        "LazyFrame.select",
        json!({ "exprs": many(vec![shift_by_a_hole()]) }),
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let walk = document.steps()[0]
        .walk(
            0,
            &schema([("a", Dtype::Int64), ("b", Dtype::String)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions");
    let item = walk
        .expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
        })
        .expect("the item before the hole");
    assert_eq!(
        item.insertion_points()[0],
        Some(InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Int64,
                result_length: ResultLength::FrameLength,
            },
        ))
    );
    assert_eq!(walk.refusal(), None);
}
