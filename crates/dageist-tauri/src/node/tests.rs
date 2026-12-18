//! The node commands through Tauri's IPC layer, and the snapshots of what they
//! return. Every expected value is written out by hand from the document-timing
//! sample's seven rows and its steps.

use dageist_engine_contract::GraphEngine;
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::{EngineContext, TimeZonePolicy};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use dageist_editor::document::Document;

use super::{node_view, rows_view, run_view};
use crate::document::document_state_view;
use crate::graph::tests::{NODE, sample_bindings, sample_of};
use crate::graph::workspace::Workspace;

/// Set to rewrite the snapshots instead of checking them.
const REFRESH: &str = "DAGEIST_REFRESH_STEP_REPORTS";

/// The command that refreshes the snapshots.
const REFRESH_COMMAND: &str = "cargo test --offline --locked -p dageist-tauri node::tests::the_snapshots_are_what_the_commands_return";

fn window(workspace: Workspace) -> WebviewWindow<MockRuntime> {
    let app = mock_builder()
        .manage(workspace)
        .invoke_handler(tauri::generate_handler![
            super::node_inputs,
            super::node_document,
            super::edit_document,
            super::rows_after_step,
        ])
        .build(mock_context(noop_assets()))
        .expect("the mock application builds");
    WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("the mock window builds")
}

/// The document written as `json`.
pub(crate) fn read(json: &str) -> Document {
    Document::read(json, TimeZonePolicy::Validate).expect("a document")
}

/// The starting graph, whose transform's steps are written as `json`.
pub(crate) fn documents_of(json: &str) -> Workspace {
    sample_of(Document::read(json, TimeZonePolicy::Validate).expect("a document"))
}

/// Calls `command` as the view's IPC does on a node whose steps are the sample's, and gives the
/// JSON it answers with or the JSON it rejects with.
fn invoke(command: &str, arguments: Value) -> Result<Value, Value> {
    invoke_on(documents_of(steps_text()), command, arguments)
}

/// What running the document written as `json` reports, as `node_document` answers it.
fn run_json(json: impl AsRef<str>) -> Value {
    invoke_on(documents_of(json.as_ref()), "node_document", json!({})).expect("a state")["run"]
        .clone()
}

/// Calls `command` on the starting graph's transform in `workspace`: its id is added to
/// `arguments` when they do not name a node.
pub(crate) fn invoke_on(
    workspace: Workspace,
    command: &str,
    mut arguments: Value,
) -> Result<Value, Value> {
    if let Some(fields) = arguments.as_object_mut() {
        fields.entry("node").or_insert_with(|| json!(NODE));
    }
    let request = InvokeRequest {
        cmd: command.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: crate::test_support::invoke_origin(),
        body: InvokeBody::Json(arguments),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    match tauri::test::get_ipc_response(&window(workspace), request)? {
        InvokeResponseBody::Json(body) => Ok(serde_json::from_str(&body).expect("JSON")),
        other => panic!("expected JSON, got {other:?}"),
    }
}

/// A view as the JSON it serializes to.
pub(crate) fn json(view: &impl serde::Serialize) -> Value {
    serde_json::to_value(view).expect("a view serializes")
}

/// The words of every closed vocabulary the views use.
fn vocabulary() -> Value {
    let mut words = crate::report::fixtures::vocabulary();
    let (Some(words), Value::Object(catalogue)) = (
        words.as_object_mut(),
        crate::catalogue::fixtures::vocabulary(),
    ) else {
        panic!("a vocabulary is an object");
    };
    words.extend(catalogue);
    let Value::Object(edits) = crate::document::tests::vocabulary() else {
        panic!("a vocabulary is an object");
    };
    words.extend(edits);
    Value::Object(words.clone())
}

/// The text form of the timing corpus's steps.
pub(crate) fn steps_text() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(crate::graph::tests::corpus_steps)
}

/// The documents sorted by key, then a column whose sum Polars refuses, then a
/// step that is never run.
fn refused_text() -> String {
    let column = |name: &str| {
        json!({ "expression": { "root": {
            "entry": "polars.col",
            "arguments": { "name": { "columns": [name] } }
        }, "methods": [] } })
    };
    json!({ "version": 1, "steps": [
        { "id": "sort", "call": { "entry": "LazyFrame.sort", "arguments": {
            "by": { "list": [column("document_id")] }
        } } },
        { "id": "total", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["total"] },
                { "expression": { "root": {
                    "entry": "polars.col",
                    "arguments": { "name": { "columns": ["document_id"] } }
                }, "methods": [{ "entry": "Expr.sum", "arguments": {} }] } }
            ]] }
        } } },
        { "id": "after", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["days"] }, column("row_days")
            ]] }
        } } }
    ] })
    .to_string()
}

/// A sort, a column whose shift is by something still to be picked, and a step that is never
/// run.
fn incomplete_text() -> String {
    let column = |name: &str| {
        json!({ "expression": { "root": {
            "entry": "polars.col",
            "arguments": { "name": { "columns": [name] } }
        }, "methods": [] } })
    };
    json!({ "version": 1, "steps": [
        { "id": "sort", "call": { "entry": "LazyFrame.sort", "arguments": {
            "by": { "list": [column("document_id")] }
        } } },
        { "id": "later", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["earlier"] },
                { "expression": { "root": {
                    "entry": "polars.col",
                    "arguments": { "name": { "columns": ["timestamp"] } }
                }, "methods": [{ "entry": "Expr.shift", "arguments": {
                    "n": { "expression": { "root": { "hole": null }, "methods": [] } }
                } }] } }
            ]] }
        } } },
        { "id": "after", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["days"] }, column("row_days")
            ]] }
        } } }
    ] })
    .to_string()
}

fn the_column(name: &str, dtype: &str) -> Value {
    json!({ "name": name, "dtype": dtype })
}

fn document_columns() -> Value {
    json!([
        the_column("document_id", "String"),
        the_column("timestamp", "Datetime(us)"),
        the_column("step_to", "String"),
        the_column("owner", "String"),
        the_column("row_days", "Int64"),
    ])
}

fn parameter() -> Value {
    json!({ "kind": "parameter" })
}

fn from_node(name: &str) -> Value {
    json!({ "kind": "node", "name": name })
}

#[test]
fn the_inputs_command_reports_the_source_and_every_input_by_name_with_what_supplies_it() {
    let answer = invoke("node_inputs", json!({})).expect("the inputs");
    assert_eq!(
        answer,
        json!({
            "source": {
                "name": "documents",
                "from": from_node("Documents"),
                "columns": document_columns()
            },
            "inputs": [
                { "kind": "value", "name": "as_of", "from": parameter(),
                  "dtype": "Date", "value": "2026-03-02" },
                { "kind": "list", "name": "holidays",
                  "from": { "kind": "column", "node": "Holiday calendar", "column": "date" },
                  "dtype": "Date",
                  "values": { "shown": ["2026-03-03", "2026-03-05"], "more": 0 } },
                { "kind": "value", "name": "sla_cutoff", "from": parameter(),
                  "dtype": "Int64", "value": "1" },
                { "kind": "table", "name": "step_names", "from": from_node("Step names"),
                  "columns": [the_column("step_to", "String")] },
                { "kind": "table", "name": "step_sla", "from": from_node("SLA by step"),
                  "columns": [the_column("step", "String"), the_column("sla_days", "Int64")] },
            ]
        })
    );
}

/// What a step added or replaced, as the report writes one change.
fn change(name: &str, how: &str) -> Value {
    json!({ "name": name, "change": how })
}

/// The first values of a column, as the report writes them.
fn values(name: &str, shown: Value, more: usize) -> Value {
    json!({ "name": name, "values": { "shown": shown, "more": more } })
}

/// A step that was given `received` rows, kept `kept` and has `first` values.
fn counted(received: usize, kept: usize, first: Value) -> Value {
    json!({ "kind": "counted", "received": received, "kept": kept, "first": first })
}

/// The documents kept where their days are over one, then a step that writes `owner` as it was
/// and adds a column of the same test.
fn filter_text() -> String {
    let column = |name: &str| {
        json!({ "expression": { "root": {
            "entry": "polars.col",
            "arguments": { "name": { "columns": [name] } }
        }, "methods": [] } })
    };
    let slow = json!({ "expression": { "root": {
        "entry": "polars.col",
        "arguments": { "name": { "columns": ["row_days"] } }
    }, "methods": [{ "entry": "Expr.gt", "arguments": { "other": { "expression": {
        "root": { "entry": "polars.lit", "arguments": { "value": { "integer": 1 } } },
        "methods": []
    } } } }] } });
    json!({ "version": 1, "steps": [
        { "id": "slow_only", "call": { "entry": "LazyFrame.filter", "arguments": {
            "predicates": { "list": [slow.clone()] }
        } } },
        { "id": "write", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [
                [{ "columns": ["owner"] }, column("owner")],
                [{ "columns": ["slow"] }, slow],
            ] }
        } } }
    ] })
    .to_string()
}

/// A date part of a string, which passes schema resolution and fails at execution, then a step
/// that waits for it.
fn failing_text() -> String {
    json!({ "version": 1, "steps": [
        { "id": "date", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["day"] },
                { "expression": { "root": {
                    "entry": "polars.col",
                    "arguments": { "name": { "columns": ["timestamp"] } }
                }, "methods": [{ "entry": "Expr.dt.offset_by", "arguments": {
                    "by": { "expression": { "root": {
                        "entry": "polars.col",
                        "arguments": { "name": { "columns": ["document_id"] } }
                    }, "methods": [] } }
                } }] } }
            ]] }
        } } },
        { "id": "after", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["days"] },
                { "expression": { "root": {
                    "entry": "polars.col",
                    "arguments": { "name": { "columns": ["row_days"] } }
                }, "methods": [] } }
            ]] }
        } } }
    ] })
    .to_string()
}

#[test]
fn the_run_command_reports_the_columns_a_step_added_or_replaced() {
    let answer = run_json(steps_text());
    let steps = &answer["steps"];
    // `resolved_day` is the fifth step, and adds the one column.
    assert_eq!(
        steps[4]["outcome"]["changes"],
        json!([change("resolved_day", "added")])
    );
    // The sort and the join: no change, then the days each step may take.
    assert_eq!(steps[0]["outcome"]["changes"], json!([]));
    assert_eq!(
        steps[7]["outcome"]["changes"],
        json!([change("sla_days", "added")])
    );
    // A pivot adds a column for each step name it was given, and keeps the index.
    assert_eq!(
        steps[11]["outcome"]["changes"],
        json!([
            change("Intake", "added"),
            change("Review", "added"),
            change("Pending", "added"),
            change("Complete", "added"),
        ])
    );
    // A column the step writes is replaced, even as the string it was.
    let written = run_json(filter_text());
    assert_eq!(
        written["steps"][1]["outcome"]["changes"],
        json!([change("owner", "replaced"), change("slow", "added")])
    );
}

#[test]
fn the_run_command_reports_the_rows_each_step_kept_with_the_first_values_it_added() {
    let answer = run_json(steps_text());
    let steps = &answer["steps"];
    assert_eq!(steps[0]["count"], counted(7, 7, json!([])));
    // After the sort A-1001 has four rows. The step before the first in a document has none.
    assert_eq!(
        steps[1]["count"],
        counted(
            7,
            7,
            json!([values("step_index", json!(["1", "2", "3", "4"]), 3)])
        )
    );
    assert_eq!(
        steps[4]["count"],
        counted(
            7,
            7,
            json!([values(
                "resolved_day",
                json!([null, "2026-03-02", "2026-03-03", "2026-03-05"]),
                3
            )])
        )
    );
    assert_eq!(
        steps[7]["count"],
        counted(
            7,
            7,
            json!([values("sla_days", json!(["1", "1", "2", "3"]), 3)])
        )
    );
    // Seven rows of two documents make a pivot of two rows, A-1001 first.
    let pivot = &steps[11]["count"];
    assert_eq!((&pivot["received"], &pivot["kept"]), (&json!(7), &json!(2)));
    assert_eq!(pivot["first"][2], values("Pending", json!(["2", null]), 0));
}

#[test]
fn a_filter_keeps_the_rows_that_pass_of_the_rows_it_received() {
    let answer = run_json(filter_text());
    // Four of the seven rows have more than one day; the step after is given those four.
    assert_eq!(answer["steps"][0]["count"], counted(7, 4, json!([])));
    assert_eq!(
        answer["steps"][1]["count"],
        counted(
            4,
            4,
            json!([
                values(
                    "owner",
                    json!(["Company A", "Company B", "Company A", "Company B"]),
                    0
                ),
                values("slow", json!(["true", "true", "true", "true"]), 0),
            ])
        )
    );
}

#[test]
fn a_step_that_is_refused_is_not_counted_and_nor_are_the_steps_after_it() {
    let answer = run_json(refused_text());
    let steps = &answer["steps"];
    assert_eq!(steps[0]["count"], counted(7, 7, json!([])));
    assert_eq!(steps[1]["count"], json!({ "kind": "notCounted" }));
    assert_eq!(steps[2]["count"], json!({ "kind": "notCounted" }));
}

#[test]
fn a_step_that_fails_at_execution_fails_there_and_the_steps_after_it_name_it() {
    let answer = run_json(failing_text());
    let steps = &answer["steps"];
    // The step is valid by its schema.
    assert_eq!(steps[0]["outcome"]["status"], "valid");
    assert_eq!(steps[0]["count"]["kind"], "failed");
    assert!(
        steps[0]["count"]["reason"]
            .as_str()
            .expect("a reason")
            .contains("duration"),
        "Polars says what it could not do: {}",
        steps[0]["count"]
    );
    // The step after it is valid and was not executed, which it says by naming the step.
    assert_eq!(steps[1]["outcome"]["status"], "valid");
    assert_eq!(
        steps[1]["count"],
        json!({ "kind": "notReached", "failed": "date" })
    );
}

#[test]
fn the_run_command_reports_each_step_with_its_columns_and_laziness() {
    let answer = run_json(steps_text());
    assert_eq!(answer["source"], document_columns());
    let steps = answer["steps"].as_array().expect("steps");
    let ids: Vec<&str> = steps
        .iter()
        .map(|step| step["id"].as_str().expect("an id"))
        .collect();
    assert_eq!(
        ids,
        [
            "sort",
            "step_index",
            "resolved_at",
            "received_at",
            "resolved_day",
            "days_open",
            "a_days",
            "join",
            "sla_status",
            "flag",
            "holiday_count",
            "pivot"
        ]
    );
    for step in steps {
        assert_eq!(step["outcome"]["status"], "valid", "{}", step["id"]);
        // Only the pivot needs a collect.
        assert_eq!(step["lazy"], step["id"] != "pivot", "{}", step["id"]);
    }
    assert_eq!(steps[0]["outcome"]["columns"], document_columns());
    // A pivot has the index, then a column for each step name it was given.
    assert_eq!(
        steps[11]["outcome"]["columns"],
        json!([
            the_column("document_id", "String"),
            the_column("Intake", "Int64"),
            the_column("Review", "Int64"),
            the_column("Pending", "Int64"),
            the_column("Complete", "Int64"),
        ])
    );
}

#[test]
fn the_run_command_reports_the_dtype_after_each_method_and_where_the_expression_is() {
    let answer = run_json(steps_text());
    // `resolved_day` is the fifth step: the timestamp column, then its date.
    let step = &answer["steps"][4];
    assert_eq!(
        step["expressions"],
        json!([{
            "location": {
                "stepIndex": 4,
                "stepId": "resolved_day",
                "path": [
                    { "kind": "parameter", "name": "named_exprs" },
                    { "kind": "value", "index": 0 }
                ]
            },
            "root": { "kind": "dtype", "dtype": "Datetime(us)" },
            "methods": [{ "kind": "dtype", "dtype": "Date" }]
        }])
    );
}

#[test]
fn the_run_command_reports_what_the_tables_say_of_each_call() {
    let answer = run_json(steps_text());
    let walked = &answer["steps"][4]["walk"]["expressions"][0];
    // A computed column is a select item. The date of a timestamp follows a
    // value of every row, and is allowed there and gives a date.
    assert_eq!(
        walked["context"],
        json!({ "outer": "select", "nested": null })
    );
    assert_eq!(
        walked["calls"][1]["follows"],
        json!({ "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" })
    );
    assert_eq!(walked["calls"][1]["verdict"]["kind"], "allowed");
    assert_eq!(walked["calls"][1]["verdict"]["result"], "Date");
    assert_eq!(walked["ending"], json!({ "kind": "allowed" }));
    assert_eq!(answer["steps"][4]["walk"]["refusal"], Value::Null);
}

#[test]
fn a_step_the_tables_record_polars_refusing_is_reported_at_its_method_and_the_next_is_not_run() {
    let answer = run_json(refused_text());
    let steps = &answer["steps"];
    assert_eq!(steps[0]["outcome"]["status"], "valid");
    let refused = &steps[1]["outcome"];
    assert_eq!(refused["status"], "refused");
    // The sum is the first method, after the first call, of the pair's value.
    assert_eq!(
        refused["location"],
        json!({
            "stepIndex": 1,
            "stepId": "total",
            "path": [
                { "kind": "parameter", "name": "named_exprs" },
                { "kind": "value", "index": 0 },
                { "kind": "method", "index": 0 }
            ]
        })
    );
    // The step is not run: it is refused with the words of the walk, which are Polars' for a call
    // that the tables record it refusing.
    assert_eq!(refused["cause"]["kind"], "notAllowed");
    assert_eq!(refused["cause"]["refusal"]["source"]["by"], "polars");
    assert!(
        refused["cause"]["refusal"]["reason"]
            .as_str()
            .expect("a reason")
            .contains("sum"),
        "Polars says which operation: {refused}"
    );
    assert_eq!(
        steps[2]["outcome"],
        json!({ "status": "notRun", "blockedBy": "total" })
    );
    // The refusal is the walk's, at the same location.
    let walk = &steps[1]["walk"];
    assert_eq!(walk["refusal"]["location"], refused["location"]);
    assert_eq!(walk["refusal"]["atEnd"], false);
    assert_eq!(walk["refusal"]["refusal"]["source"]["by"], "polars");
}

#[test]
fn a_step_with_something_still_to_be_picked_is_incomplete_at_it_and_the_next_is_not_run() {
    let answer = run_json(incomplete_text());
    let steps = &answer["steps"];
    assert_eq!(steps[0]["outcome"]["status"], "valid");
    // The shift's argument `n`, an expression still to be picked, in the first method of the pair's
    // value.
    assert_eq!(
        steps[1]["outcome"],
        json!({
            "status": "incomplete",
            "location": {
                "stepIndex": 1,
                "stepId": "later",
                "path": [
                    { "kind": "parameter", "name": "named_exprs" },
                    { "kind": "value", "index": 0 },
                    { "kind": "method", "index": 0 },
                    { "kind": "parameter", "name": "n" },
                    { "kind": "root" }
                ]
            }
        })
    );
    // The step is walked up to the hole: the shift follows a `Datetime`, for each row.
    let walked = &steps[1]["walk"]["expressions"];
    let item = walked
        .as_array()
        .expect("expressions")
        .iter()
        .find(|expression| {
            expression["location"]["path"]
                .as_array()
                .is_some_and(|path| path.len() == 2)
        })
        .expect("the value");
    assert_eq!(
        item["insertionPoints"][0],
        json!({
            "context": { "outer": "select", "nested": null },
            "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" }
        })
    );
    assert_eq!(
        steps[2]["outcome"],
        json!({ "status": "notRun", "blockedBy": "later" })
    );
}

#[test]
fn the_walk_reports_the_fields_of_the_struct_each_position_follows() {
    let json = json!({ "version": 1, "steps": [
        { "id": "counts", "call": { "entry": "LazyFrame.select", "arguments": {
            "exprs": { "list": [{ "expression": { "root": {
                "entry": "polars.col",
                "arguments": { "name": { "columns": ["document_id"] } }
            }, "methods": [{ "entry": "Expr.value_counts", "arguments": {} }] } }] }
        } } }
    ] })
    .to_string();
    let answer = run_json(json);
    let item = answer["steps"][0]["walk"]["expressions"]
        .as_array()
        .expect("expressions")
        .iter()
        .find(|expression| {
            expression["location"]["path"]
                .as_array()
                .is_some_and(|path| path.len() == 2)
        })
        .expect("the item");
    // The first position follows the string column, which holds no fields; the one a method added
    // at the end would follow is the struct of the values and their counts, written as the engine
    // writes it.
    assert_eq!(item["fields"][0], Value::Null);
    assert_eq!(
        item["fields"][1],
        json!({
            "dtype": "Struct(document_id: String, count: UInt32)",
            "fields": [
                { "name": "document_id", "dtype": "String" },
                { "name": "count", "dtype": "UInt32" }
            ]
        })
    );
}

#[test]
fn the_rows_of_an_incomplete_step_are_refused_and_those_after_it_are_not_run() {
    let rows = |step: &str| {
        invoke_on(
            documents_of(&incomplete_text()),
            "rows_after_step",
            json!({ "revision": 1, "step": step, "limit": 2 }),
        )
        .expect_err("no rows")
    };
    // The step that holds something still to be picked is refused, and the step after it is
    // not run.
    assert_eq!(rows("later")["kind"], "refused");
    assert_eq!(rows("after")["kind"], "notRun");
}

#[test]
fn the_rows_command_gives_cells_as_strings_and_a_null_as_null() {
    let answer = invoke(
        "rows_after_step",
        json!({ "revision": 1, "step": "days_open", "limit": 2 }),
    )
    .expect("rows");
    let columns = answer["columns"].as_array().expect("columns");
    let position = |name: &str| {
        columns
            .iter()
            .position(|column| column["name"] == name)
            .unwrap_or_else(|| panic!("no column {name}"))
    };
    assert_eq!(columns[position("resolved_day")]["dtype"], "Date");
    let rows = answer["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 2);
    // Sorted by key then time, the first row of A-1001 has no row before it.
    assert_eq!(rows[0][position("document_id")], "A-1001");
    assert_eq!(rows[0][position("timestamp")], "2026-03-02 09:15:00");
    assert_eq!(rows[0][position("resolved_day")], Value::Null);
    assert_eq!(rows[1][position("resolved_day")], "2026-03-02");
    assert_eq!(rows[1][position("days_open")], "1");
}

/// The cause a step is refused with, when it is the only step of the document.
fn cause_of(step: Value) -> Value {
    let json = json!({ "version": 1, "steps": [step] }).to_string();
    let answer = run_json(&json);
    assert_eq!(
        answer["steps"][0]["outcome"]["status"], "refused",
        "{answer}"
    );
    answer["steps"][0]["outcome"]["cause"].clone()
}

#[test]
fn a_step_is_refused_for_what_is_not_connected_or_not_allowed_at_its_location() {
    let column = |name: &str| {
        json!({ "expression": { "root": {
            "entry": "polars.col",
            "arguments": { "name": { "columns": [name] } }
        }, "methods": [] } })
    };
    let join = json!({ "id": "join", "call": { "entry": "LazyFrame.join", "arguments": {
        "other": { "table": "nope" },
        "left_on": { "list": [column("document_id")] },
        "right_on": { "list": [column("document_id")] },
    } } });
    assert_eq!(
        cause_of(join),
        json!({ "kind": "unknownTable", "name": "nope" })
    );
    let with = |root: Value| {
        json!({ "id": "with", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["x"] },
                { "expression": { "root": root, "methods": [] } }
            ]] }
        } } })
    };
    assert_eq!(
        cause_of(with(json!({ "input": "nope" }))),
        json!({ "kind": "unknownInput", "name": "nope" })
    );
    assert_eq!(
        cause_of(with(json!({ "entry": "polars.element", "arguments": {} }))),
        json!({
            "kind": "notAllowed",
            "refusal": {
                "source": { "by": "rule", "rule": "element-only-in-pivot-aggregate" },
                "reason": "`pl.element()` is allowed only in a `pivot` aggregate. Read a column with `pl.col` elsewhere.",
                "statement": "`pl.element()` is allowed only in a `pivot` aggregate. Read a column with `pl.col` elsewhere.",
                "detail": null,
                "polars": null
            }
        })
    );
}

/// What `rows_after_step` rejects with, as the JSON the view receives, on a node whose steps are
/// written as `json`.
fn rejection_on(json: &str, arguments: Value) -> Value {
    invoke_on(documents_of(json), "rows_after_step", arguments).expect_err("a rejection")
}

/// What `rows_after_step` rejects with on the sample's steps.
fn rejection(arguments: Value) -> Value {
    rejection_on(steps_text(), arguments)
}

/// The kind and the message of a rejection.
fn kind_and_message(rejection: &Value) -> (String, String) {
    let string_of = |field: &str| {
        rejection[field]
            .as_str()
            .unwrap_or_else(|| panic!("no {field} in {rejection}"))
            .to_owned()
    };
    (string_of("kind"), string_of("message"))
}

#[test]
fn a_preview_over_the_working_window_is_rejected_as_a_limit() {
    let (kind, message) = kind_and_message(&rejection(
        json!({ "revision": 1, "step": "sort", "limit": 1_001 }),
    ));
    assert_eq!(kind, "limit");
    assert_eq!(message, "a preview holds at most 1000 rows");
}

#[test]
fn a_step_the_document_lacks_is_rejected_as_no_such_step() {
    let (kind, message) = kind_and_message(&rejection(
        json!({ "revision": 1, "step": "nowhere", "limit": 1 }),
    ));
    assert_eq!(kind, "noSuchStep");
    assert!(
        message.contains("there is no step \"nowhere\""),
        "{message}"
    );
    // An identifier with no characters names no step either.
    let (kind, message) =
        kind_and_message(&rejection(json!({ "revision": 1, "step": "", "limit": 1 })));
    assert_eq!(kind, "noSuchStep");
    assert!(message.starts_with("naming the step"), "{message}");
}

#[test]
fn a_refused_step_is_rejected_as_refused_and_the_step_after_it_as_not_run() {
    let (kind, message) = kind_and_message(&rejection_on(
        &refused_text(),
        json!({ "revision": 1, "step": "total", "limit": 1 }),
    ));
    assert_eq!(kind, "refused");
    assert!(message.starts_with("previewing the rows"), "{message}");
    let (kind, message) = kind_and_message(&rejection_on(
        &refused_text(),
        json!({ "revision": 1, "step": "after", "limit": 1 }),
    ));
    assert_eq!(kind, "notRun");
    assert!(message.starts_with("previewing the rows"), "{message}");
}

#[test]
fn a_run_reports_the_summary_of_each_step() {
    let editor_request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn GraphEngine>::new(
        crate::test_support::fixture_engine().as_ref(),
        &editor_request,
    );
    let run = json(&run_view(&read(steps_text()), &sample_bindings(), context).expect("a report"));
    let steps = run["steps"].as_array().expect("steps");
    let said = |id: &str| {
        steps
            .iter()
            .find(|step| step["id"] == id)
            .unwrap_or_else(|| panic!("no step {id}"))["summary"]
            .as_str()
            .expect("a summary")
            .to_owned()
    };
    // Worked out by hand from the sample's steps: what each works on.
    assert_eq!(said("sort"), "by document_id, timestamp");
    assert_eq!(said("step_index"), "step_index");
    assert_eq!(said("join"), "step_sla on step_to");
    assert_eq!(said("pivot"), "on step_to");
}

#[test]
fn a_run_reports_the_arguments_of_each_step_that_are_at_their_default() {
    let editor_request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn GraphEngine>::new(
        crate::test_support::fixture_engine().as_ref(),
        &editor_request,
    );
    let run = json(&run_view(&read(steps_text()), &sample_bindings(), context).expect("a report"));
    let steps = run["steps"].as_array().expect("steps");
    // The sample gives `shift` its default of 1 as its first argument, which is the only
    // argument of its steps that equals what Polars holds when it is not given.
    for step in steps {
        let expected = if step["id"] == "resolved_at" {
            json!([{
                "stepIndex": 2,
                "stepId": "resolved_at",
                "path": [
                    { "kind": "parameter", "name": "named_exprs" },
                    { "kind": "value", "index": 0 },
                    { "kind": "method", "index": 0 },
                    { "kind": "parameter", "name": "n" }
                ]
            }])
        } else {
            json!([])
        };
        assert_eq!(step["atDefault"], expected, "{}", step["id"]);
    }
}

#[test]
fn the_snapshots_are_what_the_commands_return() {
    let editor_request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::<dyn GraphEngine>::new(
        crate::test_support::fixture_engine().as_ref(),
        &editor_request,
    );
    let snapshots: [(&str, Value); 8] = [
        (
            "node-inputs.json",
            json(&node_view(&documents_of(steps_text()), NODE).expect("the node")),
        ),
        (
            "node-document.json",
            json(&document_state_view(&documents_of(steps_text()), NODE).expect("a state")),
        ),
        (
            "step-report.json",
            json(&run_view(&read(steps_text()), &sample_bindings(), context).expect("a report")),
        ),
        (
            "step-report-refused.json",
            json(&run_view(&read(&refused_text()), &sample_bindings(), context).expect("a report")),
        ),
        (
            "step-report-incomplete.json",
            json(
                &run_view(&read(&incomplete_text()), &sample_bindings(), context)
                    .expect("a report"),
            ),
        ),
        (
            "step-report-variants.json",
            json(&crate::report::fixtures::variants()),
        ),
        ("vocabulary.json", vocabulary()),
        (
            "step-rows.json",
            json(&rows_view(&documents_of(steps_text()), NODE, 1, "days_open", 7).expect("rows")),
        ),
    ];
    for (file, returned) in &snapshots {
        crate::snapshot::check(file, returned, REFRESH, REFRESH_COMMAND);
    }
}
