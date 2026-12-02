//! The shared oracle's diagnostic when a Polars call panics.

dageist_polars::declare_polars_allocator!();

use dageist_editor::document::Document;
use dageist_engine_contract::TimeZonePolicy;
use dageist_polars_fuzz::ask;
use dageist_polars_fuzz::doc::{column, document, many, step};
use serde_json::json;

#[test]
#[should_panic(
    expected = "Polars panicked when it was asked of the step \"bad\" of LazyFrame.select: a thread broke"
)]
fn a_panic_of_polars_when_it_is_asked_of_a_step_fails_the_test_and_names_the_step() {
    let document = Document::read(
        &document(vec![step(
            "bad",
            "LazyFrame.select",
            json!({ "exprs": many(vec![column("document_id")]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    ask::guarded(&document.steps()[0], || panic!("a thread broke"));
}
