//! A hole is where the editor has not picked what an expression begins with. A step that holds one
//! is walked up to it, reported incomplete at the hole's location, and not built; the steps after
//! it are not run.

use crate::support::{
    RequestContext, call, column_argument, document, engine_context, expression_from,
    fixture_engine, many, step, working_rows,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint};
use dageist_editor::document::{Document, Outcome, RowsError};
use dageist_engine_contract::{Inputs, Segment, TimeZonePolicy};
use polars::prelude::*;
use serde_json::{Value, json};

fn source() -> DataFrame {
    df!("a" => [1_i64, 2, 3], "b" => ["x", "y", "z"]).expect("the table")
}

/// The expression argument that begins with no call picked and continues with `then`.
fn hole(then: Vec<Value>) -> Value {
    expression_from(json!({ "hole": null }), then)
}

fn shift_by_a_hole() -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": ["a"] } })),
        vec![call("Expr.shift", json!({ "n": hole(vec![]) }))],
    )
}

fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

#[test]
fn a_step_with_a_hole_is_incomplete_at_the_hole_and_walked_up_to_it() {
    let text = document(vec![
        step(
            "first",
            "LazyFrame.select",
            json!({ "exprs": many(vec![shift_by_a_hole()]) }),
        ),
        step(
            "second",
            "LazyFrame.select",
            json!({ "exprs": many(vec![column_argument("a")]) }),
        ),
    ]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let report = document
        .run_frame(
            &Inputs::new(),
            &fixture_engine().frame_from_lazy(source().lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a report");
    let first = &report.steps()[0];
    let Outcome::Incomplete { location } = first.outcome() else {
        panic!("incomplete, not {:?}", first.outcome());
    };
    // The argument `n` of the shift, which is the first method, at the call it begins with.
    assert_eq!(
        location.path(),
        [
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(0),
            parameter("n"),
            Segment::Root
        ]
    );
    assert_eq!(location.step_id().map(|id| id.as_str()), Some("first"));
    // The expression is walked up to the hole: the method stands after an integer column.
    let walked = first
        .walk()
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == [parameter("exprs"), Segment::Item(0)])
        .expect("the item");
    let select = Context::step(Outer::Select);
    assert_eq!(
        walked.insertion_points()[0],
        Some(InsertionPoint::new(
            select,
            After::Value {
                dtype: Representative::Int64,
                result_length: ResultLength::FrameLength
            }
        ))
    );
    assert_eq!(first.walk().refusal(), None);
    // Nothing after it is run, and it says which step blocked it.
    assert!(matches!(
        report.steps()[1].outcome(),
        Outcome::NotRun { blocked_by } if blocked_by.as_str() == "first"
    ));
}

#[test]
fn a_step_with_a_hole_gives_no_rows() {
    let text = document(vec![step(
        "first",
        "LazyFrame.select",
        json!({ "exprs": many(vec![hole(vec![])]) }),
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let id = document.steps()[0].id().clone();
    let error = document
        .rows(
            &Inputs::new(),
            &working_rows(&source()),
            &id,
            10,
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect_err("a step with a hole gives no rows");
    let RowsError::Incomplete(location) = error else {
        panic!("incomplete, not {error:?}");
    };
    assert_eq!(location.step_id().map(|id| id.as_str()), Some("first"));
}
