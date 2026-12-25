//! Rows prepared from a connected table, which a query that starts empty never reads.

use dageist_editor::document::{Document, Start};
use dageist_engine_contract::TimeZonePolicy;
use dageist_graph::{Edit, Slot};
use serde_json::json;

use super::{Fixture, change};
use crate::document::document_state_view;
use crate::node::{node_view, rows_view};

/// A query that starts empty and selects the count of its rows, which is 0 there and 3 on the
/// rows of the source.
fn count_from_empty() -> Document {
    Document::read(
        &json!({
            "version": 1,
            "start": { "empty": {} },
            "steps": [{
                "id": "step",
                "call": {
                    "entry": "LazyFrame.select",
                    "arguments": { "exprs": { "list": [{ "expression": {
                        "root": { "entry": "polars.len", "arguments": {} },
                        "methods": [],
                    } }] } },
                },
            }],
        })
        .to_string(),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
}

/// Gives the target of `fixture` the document `document`, and returns its new revision.
fn set_document(fixture: &Fixture, document: Document) -> u64 {
    let mut session = fixture.workspace.lock();
    let revision = session.document(&fixture.target).expect("a transform").1;
    session
        .edit_document(&fixture.target, revision, |_| {
            Ok::<_, std::convert::Infallible>(document)
        })
        .expect("the current revision")
        .expect("a valid edit")
}

#[test]
fn a_query_that_starts_empty_reads_no_rows_prepared_from_its_table() {
    let fixture = Fixture::new();
    let target = fixture.target.as_str().to_owned();
    fixture.publish(fixture.seed());
    let prepared = fixture.ready().expect("rows are prepared from the table");
    fixture.assert_rows(&prepared, &["1", "2", "3"]);

    // The start is edited, and the table stays connected: the node is refused at the start, and
    // neither a preview nor a report reads the prepared rows of the table.
    let revision = set_document(&fixture, count_from_empty());
    assert!(fixture.ready().is_none());
    for error in [
        rows_view(&fixture.workspace, &target, revision, "step", 5)
            .expect_err("a preview of a refused query"),
        document_state_view(&fixture.workspace, &target).expect_err("a report of a refused query"),
    ] {
        let message = serde_json::to_value(error).expect("an error serializes")["message"]
            .as_str()
            .expect("a message")
            .to_owned();
        assert!(
            message.contains("the start: the query gives its table at its start"),
            "{message}"
        );
    }

    // With the table disconnected, the query runs on the empty table.
    change(
        &mut fixture.workspace.lock(),
        Edit::Disconnect {
            node: fixture.target.clone(),
            slot: Slot::Table,
        },
    );
    assert!(fixture.ready().is_none());
    let rows = rows_view(&fixture.workspace, &target, revision, "step", 5)
        .expect("a preview from the empty table");
    let rows = serde_json::to_value(rows).expect("rows serialize");
    assert_eq!(rows["rows"], json!([["0"]]));
    assert_eq!(
        rows["columns"],
        json!([{ "name": "len", "dtype": "UInt32" }])
    );

    let state = document_state_view(&fixture.workspace, &target).expect("a report");
    let state = serde_json::to_value(state).expect("a state serializes");
    assert_eq!(state["document"]["start"], json!({ "kind": "empty" }));
    assert_eq!(state["run"]["source"], json!([]));
    let node = node_view(&fixture.workspace, &target).expect("what the node is connected to");
    assert_eq!(
        serde_json::to_value(node).expect("a node serializes")["source"],
        json!(null)
    );
    assert!(fixture.ready().is_none());
}

#[test]
fn a_query_that_starts_from_a_reader_previews_and_reports_the_rows_of_its_file() {
    let fixture = Fixture::new();
    let target = fixture.target.as_str().to_owned();
    // The first two of the four rows of `orders.csv`, which `orders.parquet` holds.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/orders.parquet")
        .canonicalize()
        .expect("the corpus file");
    let path = path.to_str().expect("a UTF-8 path");
    let document = Document::read(
        &json!({
            "version": 1,
            "start": { "reader": { "id": "scan_parquet", "call": {
                "entry": "polars.scan_parquet",
                "arguments": { "source": { "path": path } },
            } } },
            "steps": [{
                "id": "step",
                "call": {
                    "entry": "LazyFrame.head",
                    "arguments": { "n": { "integer": 2 } },
                },
            }],
        })
        .to_string(),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let revision = set_document(&fixture, document);
    change(
        &mut fixture.workspace.lock(),
        Edit::Disconnect {
            node: fixture.target.clone(),
            slot: Slot::Table,
        },
    );
    assert!(
        fixture.ready().is_none(),
        "no rows are prepared for a reader"
    );

    let rows = rows_view(&fixture.workspace, &target, revision, "step", 5)
        .expect("a preview from the reader");
    let rows = serde_json::to_value(rows).expect("rows serialize");
    assert_eq!(
        rows["rows"],
        json!([["1", "ada", "120"], ["2", "bo", "35"]])
    );

    let state = document_state_view(&fixture.workspace, &target).expect("a report");
    let state = serde_json::to_value(state).expect("a state serializes");
    assert_eq!(
        state["document"]["start"],
        json!({ "kind": "reader", "id": "scan_parquet", "call": {
            "entry": "polars.scan_parquet",
            "arguments": [{ "parameter": "source", "value": { "kind": "path", "value": path } }],
        } })
    );
    let count = &state["run"]["steps"][0]["count"];
    assert_eq!(count["kind"], json!("counted"));
    assert_eq!(count["received"], json!(4));
    assert_eq!(count["kept"], json!(2));
}

#[test]
fn a_document_that_starts_from_its_table_shows_no_start() {
    let fixture = Fixture::new();
    let state = document_state_view(&fixture.workspace, fixture.target.as_str()).expect("a report");
    let state = serde_json::to_value(state).expect("a state serializes");
    assert_eq!(state["document"]["start"], json!(null));
    let (document, _) = fixture
        .workspace
        .snapshot()
        .document(&fixture.target)
        .map(|(document, revision)| (document.clone(), revision))
        .expect("the target");
    assert_eq!(document.start(), &Start::ConnectedTable);
}
