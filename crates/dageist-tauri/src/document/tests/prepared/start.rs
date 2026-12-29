//! Rows prepared from a connected table, which a query that starts empty never reads.

use std::fs;
use std::path::Path;

use dageist_editor::document::{Document, Start};
use dageist_engine_contract::{Inputs, RequestContext, StepId, TimeZonePolicy};
use dageist_graph::{Edit, Slot};
use polars::prelude::{Column, DataFrame, DataType, IntoColumn, NamedFrom, ParquetWriter, Series};
use serde_json::{Value, json};

use super::{Fixture, change};
use crate::document::document_state_view;
use crate::node::{node_view, rows_view};
use crate::offers::offers_answer;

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
    // The reader reads a copy, which the test replaces.
    let file = fixture.files.file("orders.parquet", "");
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    fs::copy(corpus.join("orders.parquet"), &file).expect("a copy of the corpus file");
    let path = file.to_str().expect("a UTF-8 path");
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
    assert!(fixture.ready().is_none(), "no rows are prepared yet");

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

    // The report prepared the rows of the reader, which a preview reads.
    let prepared = fixture.ready().expect("rows are prepared from the reader");
    let preview = |prepared: &dageist::PreparedInput| {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = fixture.workspace.engine_context(&request);
        let snapshot = fixture.workspace.snapshot();
        let document = snapshot.document(&fixture.target).expect("the target").0;
        let step = StepId::new("step").expect("the step id");
        prepared
            .preview(document, &Inputs::new(), &step, 5, context)
            .expect("a preview of the prepared rows")
            .rows()
            .to_vec()
    };
    let cells = |row: [&str; 3]| row.map(|cell| Some(cell.to_owned())).to_vec();
    assert_eq!(
        preview(&prepared),
        [cells(["1", "ada", "120"]), cells(["2", "bo", "35"])]
    );

    // Another file takes the name of the file, and the prepared rows are not read again.
    let staged = fixture.files.file("staged.parquet", "");
    fs::copy(corpus.join("customers.parquet"), &staged).expect("a copy of the corpus file");
    fs::rename(&staged, &file).expect("the file is replaced");
    assert!(fixture.ready().is_none());
    let rows = rows_view(&fixture.workspace, &target, revision, "step", 5)
        .expect("a preview of the new file");
    let rows = serde_json::to_value(rows).expect("rows serialize");
    assert_eq!(rows["columns"][0]["name"], json!("customer"));
}

/// Writes a Parquet file of a column `b` of `Binary` and a column `l` of lists of it.
fn write_bytes(path: &Path) {
    let binary = |name: &str, values: [&str; 2]| -> Column {
        Series::new(name.into(), values)
            .cast(&DataType::Binary)
            .expect("strings as bytes")
            .into_column()
    };
    let values = binary("l", ["4", "3"]).take_materialized_series();
    let lists = Series::new("l".into(), [values.clone(), values]);
    let mut frame = DataFrame::new(2, vec![binary("b", ["2", "1"]), lists.into_column()])
        .expect("two columns of two rows");
    let file = fs::File::create(path).expect("the fixture file");
    ParquetWriter::new(file)
        .finish(&mut frame)
        .expect("a Parquet file");
}

#[test]
fn a_binary_column_of_a_parquet_file_is_previewed_judged_and_offered_methods() {
    let fixture = Fixture::new();
    let target = fixture.target.as_str().to_owned();
    let file = fixture.files.file("bytes.parquet", "");
    write_bytes(&file);
    let call = |entry: &str, arguments: Value| json!({ "entry": entry, "arguments": arguments });
    let column = |name: &str, methods: Vec<Value>| {
        json!({ "expression": {
            "root": call("polars.col", json!({ "name": { "columns": [name] } })),
            "methods": methods,
        } })
    };
    let select = |id: &str, exprs: Vec<Value>| json!({ "id": id, "call": call("LazyFrame.select", json!({ "exprs": { "list": exprs } })) });
    let document = Document::read(
        &json!({
            "version": 1,
            "start": { "reader": { "id": "scan_parquet", "call": call(
                "polars.scan_parquet",
                json!({ "source": { "path": file.to_str().expect("a UTF-8 path") } }),
            ) } },
            "steps": [
                select("keep", vec![
                    column("b", vec![call("Expr.sort", json!({}))]),
                    column("l", vec![call("Expr.list.first", json!({}))]),
                ]),
                select("year", vec![column("b", vec![call("Expr.dt.year", json!({}))])]),
            ],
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

    let rows =
        rows_view(&fixture.workspace, &target, revision, "keep", 5).expect("a preview of the file");
    let rows = serde_json::to_value(rows).expect("rows serialize");
    // Python Polars writes these bytes as `b"1"` in a table.
    assert_eq!(
        rows["rows"],
        json!([["b\"1\"", "b\"4\""], ["b\"2\"", "b\"4\""]])
    );
    assert_eq!(
        rows["columns"],
        json!([{ "name": "b", "dtype": "Binary" }, { "name": "l", "dtype": "Binary" }])
    );

    let state = document_state_view(&fixture.workspace, &target).expect("a report");
    let state = serde_json::to_value(state).expect("a state serializes");
    let steps = &state["run"]["steps"];
    let walk = &steps[0]["walk"];
    assert_eq!(walk["refusal"], Value::Null, "{walk}");
    assert_eq!(walk["notKnown"], Value::Null, "{walk}");
    // The walk refuses the year of a `Binary`, as Polars does.
    assert_eq!(
        steps[1]["walk"]["refusal"]["refusal"]["reason"],
        "`year` operation not supported for dtype `binary`"
    );

    // The editor asks what may follow `b` where a method would be added after `sort`.
    let insertion_point = &walk["expressions"][0]["insertionPoints"][1];
    assert_eq!(
        insertion_point["after"],
        json!({ "kind": "value", "dtype": "Binary", "resultLength": "frameLength" })
    );
    let requested = serde_json::from_value(json!({
        "contextPositions": [{ "kind": "outer", "name": "select" }],
        "after": insertion_point["after"],
        "scalarAtSchemaResolution": insertion_point["scalarAtSchemaResolution"],
    }))
    .expect("an insertion point");
    let offers = offers_answer(&fixture.workspace, &requested).expect("the offers");
    let offers = serde_json::to_value(offers).expect("offers serialize");
    let verdict = |entry: &str| {
        offers["entries"]
            .as_array()
            .expect("the entries")
            .iter()
            .find(|offer| offer["entry"] == entry)
            .unwrap_or_else(|| panic!("{entry} is not listed"))["verdict"]["kind"]
            .clone()
    };
    assert_eq!(verdict("Expr.sort"), "allowed");
    assert_eq!(verdict("Expr.dt.year"), "refused");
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
