//! The locations of default arguments carried by native step reports.

use crate::support::{
    RequestContext, column_argument, document, engine_context, fixture_engine, many, step,
};
use dageist_editor::document::Document;
use dageist_engine_contract::{Inputs, Location, Segment, TimeZonePolicy};
use polars::prelude::*;
use serde_json::{Value as Json, json};

fn read(steps: Vec<Json>) -> Document {
    Document::read(&document(steps), TimeZonePolicy::Validate).expect("a document")
}

fn words(location: &Location) -> String {
    location
        .path()
        .iter()
        .map(|segment| match segment {
            Segment::Start => "the start".to_owned(),
            Segment::Writer => "the writer".to_owned(),
            Segment::Parameter(name) => name.clone(),
            Segment::Item(at) => format!("item {at}"),
            Segment::Key(at) => format!("key {at}"),
            Segment::Value(at) => format!("value {at}"),
            Segment::Root => "start".to_owned(),
            Segment::Method(at) => format!("link {at}"),
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn boolean(value: bool) -> Json {
    json!({ "boolean": value })
}

#[test]
fn a_step_report_carries_the_default_locations_whether_or_not_the_step_ran() {
    let sort = |id: &str, by: &str| {
        step(
            id,
            "LazyFrame.sort",
            json!({ "by": many(vec![column_argument(by)]), "descending": boolean(false) }),
        )
    };
    let document = read(vec![sort("first", "a"), sort("second", "missing")]);
    let source = df!("a" => [1_i64, 2]).expect("a table").lazy();
    let report = document
        .run_frame(
            &Inputs::new(),
            &fixture_engine().frame_from_lazy(source),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a report");
    let [first, second] = report.steps() else {
        panic!("two steps");
    };
    assert!(first.schema().is_some());
    // Polars refuses the column the second step names, and its default locations are still given.
    assert!(second.schema().is_none());
    for (index, (reported, id)) in [(first, "first"), (second, "second")]
        .into_iter()
        .enumerate()
    {
        let locations = reported.at_default();
        assert_eq!(locations.len(), 1);
        assert_eq!(locations[0].step_id().map(|step| step.as_str()), Some(id));
        assert_eq!(locations[0].step_index(), Some(index));
        assert_eq!(words(&locations[0]), "descending");
    }
}
