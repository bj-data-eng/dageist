//! Editing a step document through its public interface. Each test begins with
//! a document written by hand, makes an edit, and compares the document it gives
//! with the JSON the document format says that edit makes.

mod arguments;
mod conditions;
mod expressions;
mod groups;
mod refusals;
mod round_trip;
mod steps;
mod values;

use dageist_editor::document::{Document, EditError};
use dageist_engine_contract::{Location, Segment, TimeZonePolicy};
use serde_json::{Value, json};

pub use crate::support::hole;
use crate::support::{column_argument, document, step};

/// The document the JSON of `steps` reads as.
pub fn read(steps: Vec<Value>) -> Document {
    Document::read(&document(steps), TimeZonePolicy::Validate).expect("a document")
}

/// The JSON a document is written as.
pub fn json_of(document: &Document) -> Value {
    serde_json::from_str(&document.write()).expect("JSON")
}

/// Asserts that `edited` is the document of `steps`, and that it reads back as itself.
pub fn assert_steps(edited: &Document, steps: Vec<Value>) {
    let expected: Value = serde_json::from_str(&document(steps)).expect("JSON");
    assert_eq!(json_of(edited), expected);
    assert_eq!(
        &Document::read(&edited.write(), TimeZonePolicy::Validate)
            .expect("the edited document reads"),
        edited
    );
}

/// The `Location` of the step `id`, which is the `index`th.
pub fn step_at(index: usize, id: &str) -> Location {
    Location::of_step(
        index,
        Some(dageist_engine_contract::StepId::new(id).expect("an id")),
    )
}

pub fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

/// The `Location` of a way inside the step `id`, which is the `index`th.
pub fn inside(index: usize, id: &str, way: Vec<Segment>) -> Location {
    way.into_iter()
        .fold(step_at(index, id), |location, segment| {
            location.then(segment)
        })
}

/// A step that selects the fields `names`.
pub fn select(id: &str, names: &[&str]) -> Value {
    step(
        id,
        "LazyFrame.select",
        json!({ "exprs": { "list": names.iter().map(|name| column_argument(name)).collect::<Vec<_>>() } }),
    )
}

/// The refusal an edit gave, which it must have.
pub fn refused(result: Result<Document, EditError>) -> EditError {
    result.expect_err("the edit is refused")
}
