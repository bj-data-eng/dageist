//! What the walk decides about the column kinds a frame operation examines.

use dageist_editor::document::Document;
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, Stage, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{RequestContext, call, chain, document, engine_context, field, schema, step};

fn columns(names: &[&str]) -> Value {
    json!({ "columns": names })
}

fn one(entry: &str, arguments: Value) -> String {
    document(vec![step("s", entry, arguments)])
}

/// What the tables say of the one step of `text` on the table, before any row is read.
fn walked(text: &str) -> dageist_editor::document::Walk {
    walked_over(
        text,
        &schema([
            ("a", Dtype::Int64),
            ("f", Dtype::Float64),
            ("s", Dtype::String),
        ]),
    )
}

fn walked_over(
    text: &str,
    source: &dageist_engine_contract::Schema,
) -> dageist_editor::document::Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(text, TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            source,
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

fn share(literal: Value) -> Value {
    chain(call("polars.lit", json!({ "value": literal })), vec![])
}

fn quantile(share: Value) -> String {
    one("LazyFrame.quantile", json!({ "quantile": share }))
}

/// Polars reads the share of `quantile` once for each column it computes a quantile of, and for
/// none where every column is a flag, text, a null or nested.
#[test]
fn the_walk_reads_the_share_of_a_frames_quantile_for_the_columns_polars_computes() {
    let number = share(json!({ "float": 0.5 }));
    assert!(walked(&quantile(number.clone())).refusal().is_none());
    // A text is no share, for the whole number and the float that Polars computes a quantile of.
    let walk = walked(&quantile(share(json!({ "string": "x" }))));
    let refusal = walk.refusal().expect("a text share is refused");
    assert_eq!(refusal.place().to_string(), "step \"s\", quantile");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Schema)
    );
    assert!(
        refusal.refusal().reason().contains("numeric"),
        "{}",
        refusal.refusal().reason()
    );
    assert!(
        walked(&quantile(share(json!({ "flag": true }))))
            .refusal()
            .is_some()
    );
    // The column itself is the rows, where one value is wanted.
    assert!(walked(&quantile(field("a"))).refusal().is_some());
    // Where no column is one Polars computes a quantile of, the share is read for none.
    let texts = schema([("s", Dtype::String), ("b", Dtype::Boolean)]);
    for text in [
        quantile(share(json!({ "string": "x" }))),
        quantile(share(json!({ "float": 7.5 }))),
        quantile(field("s")),
    ] {
        assert!(walked_over(&text, &texts).refusal().is_none(), "{text}");
    }
    // The interpolation is one of the six words, and the step takes no other option.
    let linear = one(
        "LazyFrame.quantile",
        json!({ "quantile": number, "interpolation": { "choice": "linear" } }),
    );
    assert!(walked(&linear).refusal().is_none());
}
