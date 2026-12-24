//! Reports from edited steps, with the in-process engine.

use crate::support::{RequestContext, document, engine_context, fixture_engine};
use dageist_editor::catalog::StepFrame;
use dageist_editor::document::{Document, Outcome, column_expression};
use dageist_engine_contract::{Inputs, Location, Segment, TimeZonePolicy, Value as Argument};
use polars::prelude::*;

fn columns() -> Vec<String> {
    vec!["a".to_owned(), "b".to_owned()]
}

fn empty() -> Document {
    Document::read(&document(vec![]), TimeZonePolicy::Validate).expect("a document")
}

fn frame<'a>(columns: &'a [String], tables: &'a [String]) -> StepFrame<'a> {
    StepFrame {
        columns,
        schema: None,
        tables,
    }
}

/// The location of the step `id`, which is the `index`th.
pub fn step_at(index: usize, id: &str) -> Location {
    Location::of_step(
        index,
        Some(dageist_engine_contract::StepId::new(id).expect("an id")),
    )
}

pub fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

/// The location of a way inside the step `id`, which is the `index`th.
pub fn inside(index: usize, id: &str, way: Vec<Segment>) -> Location {
    way.into_iter()
        .fold(step_at(index, id), |location, segment| {
            location.then(segment)
        })
}

#[test]
fn a_join_with_no_table_to_bring_in_starts_without_one_and_is_refused_when_run() {
    let columns = columns();
    let document = empty()
        .add_step(0, "LazyFrame.join", &frame(&columns, &[]))
        .expect("a join");
    assert!(document.steps()[0].call().argument("other").is_none());
    // Its keys are still to be picked, which is what the report says first; with the keys
    // picked, it is the table that is missing.
    let key = |name: &str| {
        Argument::List(vec![Argument::Expression(
            column_expression(name).expect("a"),
        )])
    };
    let keyed = document
        .set_argument(&inside(0, "join", vec![parameter("left_on")]), key("a"))
        .and_then(|document| {
            document.set_argument(&inside(0, "join", vec![parameter("right_on")]), key("a"))
        })
        .expect("keys");
    let source = df!("a" => [1_i64, 2], "b" => ["x", "y"]).expect("a table");
    let report = keyed
        .run_frame(
            &Inputs::new(),
            &fixture_engine().frame_from_lazy(source.lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a report");
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Refused(_)),
        "{:?}",
        report.steps()[0].outcome()
    );
}

#[test]
fn a_step_that_is_added_is_incomplete_where_something_is_still_to_be_picked() {
    let columns = columns();
    let document = empty()
        .add_step(0, "LazyFrame.filter", &frame(&columns, &[]))
        .expect("a filter");
    let source = df!("a" => [1_i64, 2], "b" => ["x", "y"]).expect("a table");
    let report = document
        .run_frame(
            &Inputs::new(),
            &fixture_engine().frame_from_lazy(source.lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a report");
    let Outcome::Incomplete { location } = report.steps()[0].outcome() else {
        panic!("incomplete, not {:?}", report.steps()[0].outcome());
    };
    // The column at the root of the equality is the first thing still to be picked.
    assert_eq!(
        location,
        &inside(
            0,
            "filter",
            vec![
                parameter("predicates"),
                dageist_engine_contract::Segment::Item(0),
                dageist_engine_contract::Segment::Root,
            ]
        )
    );
}
