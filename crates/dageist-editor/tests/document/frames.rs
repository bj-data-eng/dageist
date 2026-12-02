//! What the walk decides about the column kinds a frame operation examines.

use dageist_editor::document::Document;
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, Stage, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{RequestContext, document, engine_context, schema, step};

fn columns(names: &[&str]) -> Value {
    json!({ "columns": names })
}

fn one(entry: &str, arguments: Value) -> String {
    document(vec![step("s", entry, arguments)])
}

/// What the tables say of the one step of `text` on the table, before any row is read.
fn walked(text: &str) -> dageist_editor::document::Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(text, TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            &schema([
                ("a", Dtype::Int64),
                ("f", Dtype::Float64),
                ("s", Dtype::String),
            ]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

#[test]
fn the_walk_refuses_a_column_drop_nans_looks_at_where_a_test_for_a_nan_is_refused() {
    let looking_at = |names: &[&str]| {
        walked(&one(
            "LazyFrame.drop_nans",
            json!({ "subset": columns(names) }),
        ))
    };
    // `is_nan` of text is refused when the rows run, which the tables say of it as Python Polars
    // does of the step: `is_nan operation not supported for dtype str`.
    let walk = looking_at(&["a", "s"]);
    let refusal = walk.refusal().expect("a text column is refused");
    assert_eq!(refusal.place().to_string(), "step \"s\", subset");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Rows)
    );
    assert_eq!(
        refusal.refusal().reason(),
        "`is_nan` operation not supported for dtype `str`"
    );
    // A whole number and a float hold no NaN, or may, and are accepted, as is a table of no name.
    assert!(looking_at(&["a", "f"]).refusal().is_none());
    assert!(
        walked(&one("LazyFrame.drop_nans", json!({})))
            .refusal()
            .is_none()
    );
    // The other steps that look at columns refuse none by their dtype.
    assert!(
        walked(&one(
            "LazyFrame.drop_nulls",
            json!({ "subset": columns(&["s"]) })
        ))
        .refusal()
        .is_none()
    );
}
