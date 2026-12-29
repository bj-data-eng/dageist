//! The node's document and its edits through the host: what a window receives of the document,
//! each edit as the view sends it, and what the host answers when an edit is refused or stale.
//! Every expected value is written out by hand from the documents below and the engine's
//! document format.

use dageist_editor::document::Document;
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Location, RequestContext, Segment, TimeZonePolicy};
use serde_json::{Value, json};

use super::{
    EditAnswerView, EditRequest, ProblemView, ThingView, ValueKindView, WantedView,
    document_state_view, edit_view,
};
use crate::failure::{ErrorKind, ErrorView};
use crate::graph::tests::NODE;
use crate::graph::workspace::Workspace;
use crate::node::tests::{documents_of, invoke_on, json};

#[cfg(unix)]
mod prepared;

fn column(name: &str) -> Value {
    json!({ "expression": { "root": {
        "entry": "polars.col",
        "arguments": { "name": { "columns": [name] } }
    }, "methods": [] } })
}

/// A sort by `document_id`, then a column `earlier` that is the timestamp shifted by a row.
fn small_text() -> String {
    json!({ "version": 1, "steps": [
        { "id": "sort", "call": { "entry": "LazyFrame.sort", "arguments": {
            "by": { "list": [column("document_id")] },
            "descending": { "list": [{ "boolean": false }] }
        } } },
        { "id": "earlier", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["earlier"] },
                { "expression": { "root": {
                    "entry": "polars.col",
                    "arguments": { "name": { "columns": ["timestamp"] } }
                }, "methods": [{ "entry": "Expr.shift", "arguments": {
                    "n": { "expression": { "root": {
                        "entry": "polars.lit",
                        "arguments": { "value": { "integer": 1 } }
                    }, "methods": [] } }
                } }] } }
            ]] }
        } } }
    ] })
    .to_string()
}

fn state(documents: &Workspace) -> Value {
    json(&document_state_view(documents, NODE).expect("a state"))
}

/// Sends `edit` against `revision` on the transform of `documents`, as the view's IPC does.
fn edit(documents: Workspace, revision: u64, edit: Value) -> Result<Value, Value> {
    invoke_on(
        documents,
        "edit_document",
        json!({ "revision": revision, "edits": [edit] }),
    )
}

fn step_location(index: usize, id: &str) -> Value {
    json!({ "stepIndex": index, "stepId": id, "path": [] })
}

fn location(index: usize, id: &str, path: Value) -> Value {
    json!({ "stepIndex": index, "stepId": id, "path": path })
}

/// A workspace holding a copy of the session `documents` holds, for a command sent through IPC,
/// which takes the workspace it is sent to.
fn documents_clone(documents: &Workspace) -> Workspace {
    Workspace::of(
        documents.lock().clone(),
        crate::test_support::fixture_engine().clone(),
    )
}

#[test]
fn replacing_the_workspace_invalidates_a_document_edit_at_the_same_revision() {
    let workspace = documents_of(&small_text());
    let node = super::known_id(NODE).expect("the transform id");
    let snapshot = workspace.worked_snapshot();
    let (document, revision) = snapshot
        .session
        .document(&node)
        .expect("the original document");
    let first = Location::of_step(0, Some(document.steps()[0].id().clone()));
    let edited = document
        .remove_step(&first)
        .expect("an edit of the original");

    let replacement = documents_of(r#"{"version":1,"steps":[]}"#).snapshot();
    let (expected, replacement_revision) = replacement.document(&node).expect("the same node id");
    assert_eq!(replacement_revision, revision);
    let expected = expected.clone();
    {
        let mut session = workspace.lock();
        *session = replacement;
        drop(
            workspace
                .preparations()
                .replace_worked_workspace(true, std::sync::Arc::default()),
        );
    }

    let result = super::commit_edit(
        &workspace,
        &node,
        revision,
        &snapshot,
        edited,
        super::PreparedPublication::default(),
    );
    assert_eq!(
        result,
        Err(ErrorView::of(
            ErrorKind::Stale,
            "the workspace changed while reporting the document edit",
        ))
    );
    assert_eq!(
        workspace.lock().document(&node),
        Some((&expected, revision))
    );
}

#[test]
fn the_document_is_sent_as_the_calls_it_holds_with_numeric_literals_as_the_engine_words_them() {
    let documents = documents_of(&small_text());
    let sent = state(&documents);
    assert_eq!(sent["revision"], 1);
    let steps = &sent["document"]["steps"];
    assert_eq!(steps[0]["id"], "sort");
    assert_eq!(
        steps[0]["call"],
        json!({
            "entry": "LazyFrame.sort",
            "arguments": [
                { "parameter": "by", "value": { "kind": "list", "items": [{
                    "kind": "expression",
                    "root": { "kind": "call", "call": {
                        "entry": "polars.col",
                        "arguments": [{ "parameter": "name", "value": {
                            "kind": "columns", "names": ["document_id"]
                        } }]
                    } },
                    "methods": []
                }] } },
                { "parameter": "descending", "value": { "kind": "list", "items": [
                    { "kind": "boolean", "value": false }
                ] } }
            ]
        })
    );
    // The shift's argument is a literal one, with the words the engine shows it as.
    let method = &steps[1]["call"]["arguments"][0]["value"]["pairs"][0]["value"]["methods"][0];
    assert_eq!(method["entry"], "Expr.shift");
    assert_eq!(
        method["arguments"][0]["value"]["root"]["call"]["arguments"][0]["value"],
        json!({ "kind": "integer", "shown": "1" })
    );
    // And what running it reported comes with it.
    assert_eq!(sent["run"]["steps"][0]["id"], "sort");
    assert_eq!(sent["run"]["steps"][0]["outcome"]["status"], "valid");
}

#[test]
fn a_step_added_is_started_by_the_engine_and_the_revision_moves_on() {
    let answer = edit(
        documents_of(&small_text()),
        1,
        json!({
            "kind": "addStep",
            "at": 1,
            "entry": "LazyFrame.filter",
            "frame": { "columns": ["document_id", "timestamp"], "tables": [] }
        }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "edited");
    assert_eq!(answer["revision"], 2);
    let steps = answer["document"]["steps"].as_array().expect("steps");
    let ids: Vec<&str> = steps
        .iter()
        .filter_map(|step| step["id"].as_str())
        .collect();
    assert_eq!(ids, ["sort", "filter", "earlier"]);
    // A new filter starts as an equality of a column and a value still to be picked.
    assert_eq!(
        steps[1]["call"]["arguments"][0],
        json!({ "parameter": "predicates", "value": { "kind": "list", "items": [{
            "kind": "expression",
            "root": { "kind": "hole" },
            "methods": [{ "entry": "Expr.eq", "arguments": [{
                "parameter": "other",
                "value": { "kind": "expression", "root": { "kind": "hole" }, "methods": [] }
            }] }]
        }] } })
    );
    // The run is of the edited document: the filter is incomplete, and the step after it waits.
    let run = answer["run"]["steps"].as_array().expect("a run");
    assert_eq!(run.len(), 3);
    assert_eq!(run[1]["outcome"]["status"], "incomplete");
    assert_eq!(run[2]["outcome"]["status"], "notRun");
}

#[test]
fn an_argument_is_set_from_what_the_view_sends_and_the_next_edit_follows_the_new_revision() {
    let documents = documents_of(&small_text());
    let shift_n = location(
        1,
        "earlier",
        json!([
            { "kind": "parameter", "name": "named_exprs" },
            { "kind": "value", "index": 0 },
            { "kind": "method", "index": 0 },
            { "kind": "parameter", "name": "n" }
        ]),
    );
    let sent = invoke_on(
        documents,
        "edit_document",
        json!({ "revision": 1, "edits": [{
            "kind": "setArgument",
            "location": shift_n,
            "value": { "kind": "expression", "expression": {
                "kind": "literal", "literal": { "kind": "integer", "value": 3 }
            } }
        }] }),
    )
    .expect("an answer");
    assert_eq!(sent["revision"], 2);
    let method = &sent["document"]["steps"][1]["call"]["arguments"][0]["value"]["pairs"][0]["value"]
        ["methods"][0];
    assert_eq!(
        method["arguments"][0]["value"]["root"]["call"]["arguments"][0]["value"],
        json!({ "kind": "integer", "shown": "3" })
    );
}

#[test]
fn a_boolean_and_a_list_the_view_sends_as_a_literal_are_held_as_the_value_of_lit() {
    let argument_after = |literal: Value| {
        let documents = documents_of(&small_text());
        let sent = invoke_on(
            documents,
            "edit_document",
            json!({ "revision": 1, "edits": [{
                "kind": "setArgument",
                "location": location(1, "earlier", shifted_by()),
                "value": { "kind": "expression", "expression": {
                    "kind": "literal", "literal": literal
                } }
            }] }),
        )
        .expect("an answer");
        sent["document"]["steps"][1]["call"]["arguments"][0]["value"]["pairs"][0]["value"]
            ["methods"][0]["arguments"][0]["value"]["root"]["call"]["arguments"][0]["value"]
            .clone()
    };
    assert_eq!(
        argument_after(json!({ "kind": "boolean", "value": true })),
        json!({ "kind": "boolean", "value": true })
    );
    assert_eq!(
        argument_after(json!({ "kind": "list", "items": [
            { "kind": "integer", "value": 1 },
            { "kind": "string", "value": "a" },
            { "kind": "boolean", "value": false }
        ] })),
        json!({ "kind": "list", "items": [
            { "kind": "integer", "shown": "1" },
            { "kind": "string", "value": "a" },
            { "kind": "boolean", "value": false }
        ] })
    );
}

#[test]
fn a_method_inserted_at_the_insertion_point_the_report_gives_gets_the_default_the_tables_allow() {
    let documents = documents_of(&small_text());
    let insertion_point = json!({
        "contextPositions": [{ "kind": "outer", "name": "select" }],
        "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
        "scalarAtSchemaResolution": false
    });
    let sent = invoke_on(
        documents,
        "edit_document",
        json!({ "revision": 1, "edits": [{
            "kind": "insertMethod",
            "expression": location(1, "earlier", json!([
                { "kind": "parameter", "name": "named_exprs" },
                { "kind": "value", "index": 0 }
            ])),
            "at": 1,
            "entry": "Expr.dt.date",
            "insertionPoint": insertion_point
        }] }),
    )
    .expect("an answer");
    let methods = &sent["document"]["steps"][1]["call"]["arguments"][0]["value"]["pairs"][0]["value"]
        ["methods"];
    assert_eq!(methods[1]["entry"], "Expr.dt.date");
    assert_eq!(methods[1]["arguments"], json!([]));
}

/// The way to the numeric literal that the shift of `small_text` is given.
fn shifted_by() -> Value {
    json!([
        { "kind": "parameter", "name": "named_exprs" },
        { "kind": "value", "index": 0 },
        { "kind": "method", "index": 0 },
        { "kind": "parameter", "name": "n" }
    ])
}

/// The expression the shift of `small_text` is given, in a state the host sent.
fn shift_count(sent: &Value) -> &Value {
    &sent["document"]["steps"][1]["call"]["arguments"][0]["value"]["pairs"][0]["value"]["methods"]
        [0]["arguments"][0]["value"]
}

#[test]
fn a_method_inserted_after_a_literal_leaves_the_literal_as_the_root() {
    let sent = edit(
        documents_of(&small_text()),
        1,
        json!({
            "kind": "insertMethod",
            "expression": location(1, "earlier", shifted_by()),
            "at": 0,
            "entry": "Expr.abs",
            "insertionPoint": null
        }),
    )
    .expect("an answer");
    let count = shift_count(&sent);
    assert_eq!(
        count["root"],
        json!({ "kind": "call", "call": {
            "entry": "polars.lit",
            "arguments": [{ "parameter": "value", "value": { "kind": "integer", "shown": "1" } }]
        } })
    );
    assert_eq!(
        count["methods"],
        json!([{ "entry": "Expr.abs", "arguments": [] }])
    );
}

#[test]
fn a_literal_root_with_methods_is_retyped_with_its_methods_kept() {
    let documents = documents_of(&small_text());
    let make = |revision: u64, edit: Value| {
        edit_view(
            &documents,
            NODE,
            revision,
            &[serde_json::from_value::<EditRequest>(edit).expect("a request")],
        )
        .expect("an answer")
    };
    make(
        1,
        json!({
            "kind": "insertMethod",
            "expression": location(1, "earlier", shifted_by()),
            "at": 0,
            "entry": "Expr.abs",
            "insertionPoint": null
        }),
    );
    // The integer literal is entered again at its location: the root is another literal and
    // the method stays.
    make(
        2,
        json!({
            "kind": "setRoot",
            "expression": location(1, "earlier", shifted_by()),
            "root": { "kind": "literal", "literal": { "kind": "integer", "value": 7 } }
        }),
    );
    let sent = state(&documents);
    let count = shift_count(&sent);
    assert_eq!(
        count["root"]["call"]["arguments"],
        json!([{ "parameter": "value", "value": { "kind": "integer", "shown": "7" } }])
    );
    assert_eq!(
        count["methods"],
        json!([{ "entry": "Expr.abs", "arguments": [] }])
    );
}

#[test]
fn an_expression_wrapped_in_a_function_is_its_first_argument_and_the_methods_after_it_follow() {
    // `abs` is added after the shift, so that something follows what is wrapped.
    let wrapped = documents_of(&small_text());
    let make = |revision: u64, edit: Value| {
        edit_view(
            &wrapped,
            NODE,
            revision,
            &[serde_json::from_value::<EditRequest>(edit).expect("a request")],
        )
        .expect("an answer")
    };
    make(
        1,
        json!({
            "kind": "insertMethod",
            "expression": location(1, "earlier", json!([
                { "kind": "parameter", "name": "named_exprs" },
                { "kind": "value", "index": 0 }
            ])),
            "at": 1,
            "entry": "Expr.abs",
            "insertionPoint": null
        }),
    );
    // The expression up to and including the shift goes inside `coalesce`; the `abs` stays after
    // it.
    make(
        2,
        json!({
            "kind": "wrapExpression",
            "location": location(1, "earlier", json!([
                { "kind": "parameter", "name": "named_exprs" },
                { "kind": "value", "index": 0 },
                { "kind": "method", "index": 0 }
            ])),
            "entry": "polars.coalesce"
        }),
    );
    let sent = state(&wrapped);
    assert_eq!(sent["revision"], 3);
    let held = &sent["document"]["steps"][1]["call"]["arguments"][0]["value"]["pairs"][0]["value"];
    assert_eq!(held["root"]["call"]["entry"], "polars.coalesce");
    let first = &held["root"]["call"]["arguments"][0];
    assert_eq!(first["parameter"], "exprs");
    assert_eq!(first["value"]["root"]["call"]["entry"], "polars.col");
    assert_eq!(first["value"]["methods"][0]["entry"], "Expr.shift");
    assert_eq!(
        held["methods"],
        json!([{ "entry": "Expr.abs", "arguments": [] }])
    );
}

/// A filter `kept` of two tests, the second a group of two.
fn filtered_text() -> String {
    let test = |name: &str, integer: i64| {
        json!({ "expression": { "root": {
            "entry": "polars.col",
            "arguments": { "name": { "columns": [name] } }
        }, "methods": [{ "entry": "Expr.gt", "arguments": { "other": { "expression": { "root": {
            "entry": "polars.lit",
            "arguments": { "value": { "integer": integer } }
        }, "methods": [] } } } }] } })
    };
    json!({ "version": 1, "steps": [
        { "id": "kept", "call": { "entry": "LazyFrame.filter", "arguments": {
            "predicates": { "list": [
                test("timestamp", 1),
                { "expression": { "root": {
                    "entry": "polars.any_horizontal",
                    "arguments": { "exprs": { "list": [test("document_id", 2), test("timestamp", 3)] } }
                }, "methods": [] } }
            ] }
        } } }
    ] })
    .to_string()
}

fn predicates_of_kept() -> Value {
    json!([{ "kind": "parameter", "name": "predicates" }])
}

#[test]
fn the_tests_of_a_filter_are_grouped_and_a_group_is_taken_apart_through_the_host() {
    let documents = documents_of(&filtered_text());
    let make = |revision: u64, edit: Value| {
        edit_view(
            &documents,
            NODE,
            revision,
            &[serde_json::from_value::<EditRequest>(edit).expect("a request")],
        )
        .expect("an answer")
    };
    make(
        1,
        json!({ "kind": "ungroupItem", "item": location(0, "kept", json!([
            { "kind": "parameter", "name": "predicates" },
            { "kind": "item", "index": 1 }
        ])) }),
    );
    let apart = state(&documents);
    let items = &apart["document"]["steps"][0]["call"]["arguments"][0]["value"]["items"];
    assert_eq!(items.as_array().map(Vec::len), Some(3));
    make(
        2,
        json!({ "kind": "groupItems", "list": location(0, "kept", predicates_of_kept()),
            "entry": "polars.all_horizontal" }),
    );
    let grouped = state(&documents);
    assert_eq!(grouped["revision"], 3);
    let items = &grouped["document"]["steps"][0]["call"]["arguments"][0]["value"]["items"];
    assert_eq!(items.as_array().map(Vec::len), Some(1));
    assert_eq!(items[0]["root"]["call"]["entry"], "polars.all_horizontal");
    let held = &items[0]["root"]["call"]["arguments"][0];
    assert_eq!(held["parameter"], "exprs");
    assert_eq!(held["value"]["items"].as_array().map(Vec::len), Some(3));
    make(
        3,
        json!({ "kind": "swapGroup", "group": location(0, "kept", json!([
            { "kind": "parameter", "name": "predicates" },
            { "kind": "item", "index": 0 }
        ])), "entry": "polars.any_horizontal" }),
    );
    make(
        4,
        json!({ "kind": "insertGroup", "list": location(0, "kept", predicates_of_kept()),
            "at": 1, "entry": "polars.all_horizontal" }),
    );
    let made = state(&documents);
    let items = &made["document"]["steps"][0]["call"]["arguments"][0]["value"]["items"];
    assert_eq!(items[0]["root"]["call"]["entry"], "polars.any_horizontal");
    assert_eq!(items[1]["root"]["call"]["entry"], "polars.all_horizontal");
}

#[test]
fn what_is_no_group_is_refused_as_no_group_and_what_is_no_condition_as_no_condition() {
    let documents = documents_of(&filtered_text());
    let at = location(
        0,
        "kept",
        json!([
            { "kind": "parameter", "name": "predicates" },
            { "kind": "item", "index": 0 }
        ]),
    );
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "ungroupItem", "item": at }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "refused");
    assert_eq!(answer["location"], at);
    assert_eq!(
        answer["problem"],
        json!({ "kind": "notAGroup", "entry": "polars.col" })
    );
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "insertCase", "condition": at, "at": 0 }),
    )
    .expect("an answer");
    assert_eq!(
        answer["problem"],
        json!({ "kind": "notACondition", "entry": "polars.col" })
    );
}

#[test]
fn a_function_that_takes_no_expression_is_refused_as_a_function_that_holds_no_expression() {
    let documents = documents_of(&small_text());
    let at = location(
        1,
        "earlier",
        json!([
            { "kind": "parameter", "name": "named_exprs" },
            { "kind": "value", "index": 0 },
            { "kind": "method", "index": 0 }
        ]),
    );
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "wrapExpression", "location": at, "entry": "polars.col" }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "refused");
    assert_eq!(answer["location"], at);
    assert_eq!(
        answer["problem"],
        json!({ "kind": "takesNoExpression", "entry": "polars.col" })
    );
    assert_eq!(
        answer["message"].as_str().map(|message| message
            .ends_with("`polars.col` takes no expression to pass the expression to")),
        Some(true),
        "{answer}"
    );
    assert_eq!(state(&documents)["revision"], 1);
}

#[test]
fn an_edit_made_against_an_older_revision_is_refused_and_changes_nothing() {
    let documents = documents_of(&small_text());
    // The edit at the right revision is made; the host now holds revision 2.
    let after = edit_view(
        &documents,
        NODE,
        1,
        &[serde_json::from_value::<EditRequest>(
            json!({ "kind": "removeStep", "step": step_location(1, "earlier") }),
        )
        .expect("a request")],
    )
    .expect("an answer");
    assert_eq!(json(&after)["revision"], 2);
    // A second edit that was made against revision 1 is stale, whatever it says.
    let again = json(
        &edit_view(
            &documents,
            NODE,
            1,
            &[serde_json::from_value::<EditRequest>(
                json!({ "kind": "removeStep", "step": step_location(0, "sort") }),
            )
            .expect("a request")],
        )
        .expect_err("a rejection"),
    );
    assert_eq!(again["kind"], "stale");
    assert!(
        again["message"]
            .as_str()
            .is_some_and(|message| message.contains("revision 2")),
        "{again}"
    );
    // The document is as the first edit left it.
    assert_eq!(state(&documents)["revision"], 2);
    assert_eq!(
        state(&documents)["document"]["steps"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

/// Sends `edits` as one request against `revision` and gives the answer, or the failure, as JSON.
fn edits_together(documents: &Workspace, revision: u64, edits: Value) -> Result<Value, Value> {
    let edits: Vec<EditRequest> = serde_json::from_value(edits).expect("requests");
    edit_view(documents, NODE, revision, &edits)
        .map(|answer| json(&answer))
        .map_err(|error| json(&error))
}

#[test]
fn a_list_of_edits_is_made_whole_and_moves_the_revision_once() {
    let documents = documents_of(&small_text());
    let answer = edits_together(
        &documents,
        1,
        json!([
            { "kind": "removeStep", "step": step_location(1, "earlier") },
            { "kind": "removeStep", "step": step_location(0, "sort") }
        ]),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "edited");
    assert_eq!(answer["revision"], 2);
    assert_eq!(
        answer["document"]["steps"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(state(&documents)["revision"], 2);
    assert_eq!(state(&documents), {
        let mut held = answer.clone();
        held.as_object_mut().expect("an answer").remove("status");
        held
    });
}

#[test]
fn a_list_refused_at_its_second_edit_keeps_nothing_and_says_which_edit_it_was() {
    let documents = documents_of(&small_text());
    let before = state(&documents);
    // The first edit is made on the copy; the second names the step it removed.
    let answer = edits_together(
        &documents,
        1,
        json!([
            { "kind": "removeStep", "step": step_location(1, "earlier") },
            { "kind": "removeStep", "step": step_location(1, "earlier") }
        ]),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "refused");
    assert_eq!(answer["index"], 1);
    assert_eq!(answer["revision"], 1);
    assert_eq!(answer["location"], step_location(1, "earlier"));
    assert_eq!(state(&documents), before);
    // The list that was refused did not use up the revision.
    let again = edits_together(
        &documents,
        1,
        json!([{ "kind": "removeStep", "step": step_location(1, "earlier") }]),
    )
    .expect("an answer");
    assert_eq!(again["status"], "edited");
    assert_eq!(again["revision"], 2);
}

#[test]
fn a_list_made_against_an_older_revision_is_stale_and_changes_nothing() {
    let documents = documents_of(&small_text());
    edits_together(
        &documents,
        1,
        json!([{ "kind": "removeStep", "step": step_location(1, "earlier") }]),
    )
    .expect("an answer");
    let after = state(&documents);
    let stale = edits_together(
        &documents,
        1,
        json!([
            { "kind": "removeStep", "step": step_location(0, "sort") },
            { "kind": "removeStep", "step": step_location(0, "sort") }
        ]),
    )
    .expect_err("a rejection");
    assert_eq!(stale["kind"], "stale");
    assert_eq!(state(&documents), after);
}

#[test]
fn a_list_of_no_edits_is_a_failed_command() {
    let documents = documents_of(&small_text());
    let failed = edits_together(&documents, 1, json!([])).expect_err("a rejection");
    assert_eq!(failed["kind"], "failed");
    assert_eq!(state(&documents)["revision"], 1);
}

#[test]
fn an_edit_the_engine_refuses_is_answered_with_its_location_and_its_kind_and_changes_nothing() {
    let documents = documents_of(&small_text());
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "removeStep", "step": step_location(7, "nowhere") }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "refused");
    assert_eq!(answer["revision"], 1);
    assert_eq!(answer["location"], step_location(7, "nowhere"));
    assert_eq!(answer["problem"], json!({ "kind": "noStep", "steps": 2 }));
    assert_eq!(
        answer["message"],
        "step \"nowhere\": no step at the index given: the step document has 2 steps"
    );
    // A location that is out of date names the step that is there.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "removeStep", "step": step_location(1, "sort") }),
    )
    .expect("an answer");
    assert_eq!(
        answer["problem"],
        json!({ "kind": "stepChanged", "found": "earlier" })
    );
    // What the engine says of a part that is not what the edit needs is a kind of thing, not words.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "insertItem",
            "list": location(0, "sort", json!([{ "kind": "parameter", "name": "descending" }, { "kind": "item", "index": 0 }])),
            "at": 0,
            "item": { "kind": "boolean", "value": true } }),
    )
    .expect("an answer");
    assert_eq!(
        answer["problem"],
        json!({ "kind": "wrongLocation", "needs": "list", "found": { "kind": "value", "of": "boolean" } })
    );
    // The model's own refusal says why in words.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "setArgument",
            "location": location(0, "sort", json!([{ "kind": "parameter", "name": "descending" }])),
            "value": { "kind": "integer", "value": 1 } }),
    )
    .expect("an answer");
    assert_eq!(answer["problem"]["kind"], "refused");
    assert!(
        answer["problem"]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("descending")),
        "{answer}"
    );
    // None of them moved the revision.
    assert_eq!(state(&documents)["revision"], 1);
}

#[test]
fn an_option_that_needs_its_value_is_refused_with_the_parameter_it_needs_it_for() {
    let documents = documents_of(
        &json!({ "version": 1, "steps": [
            { "id": "indexed", "call": { "entry": "LazyFrame.with_row_index", "arguments": {} } }
        ] })
        .to_string(),
    );
    let answer = edit(
        documents,
        1,
        json!({ "kind": "addOption", "call": step_location(0, "indexed"), "parameter": "name" }),
    )
    .expect("an answer");
    assert_eq!(
        answer["problem"],
        json!({ "kind": "needsValue", "parameter": "name" })
    );
    assert_eq!(
        answer["location"],
        location(
            0,
            "indexed",
            json!([{ "kind": "parameter", "name": "name" }])
        )
    );
}

#[test]
fn the_rows_are_asked_of_the_document_at_a_revision_and_a_stale_ask_is_refused() {
    let documents = documents_of(&small_text());
    let rows = invoke_on(
        documents_clone(&documents),
        "rows_after_step",
        json!({ "revision": 1, "step": "sort", "limit": 2 }),
    )
    .expect("rows");
    assert_eq!(rows["rows"].as_array().map(Vec::len), Some(2));
    let stale = invoke_on(
        documents,
        "rows_after_step",
        json!({ "revision": 9, "step": "sort", "limit": 2 }),
    )
    .expect_err("a rejection");
    assert_eq!(stale["kind"], "stale");
}

#[test]
fn a_request_that_names_a_dtype_the_engine_has_no_word_for_is_a_failed_command() {
    let documents = documents_of(&small_text());
    let failed = edit(
        documents,
        1,
        json!({ "kind": "setArgument",
            "location": location(0, "sort", json!([{ "kind": "parameter", "name": "descending" }])),
            "value": { "kind": "dtype", "dtype": { "kind": "simple", "name": "Quark" } } }),
    )
    .expect_err("a rejection");
    assert_eq!(failed["kind"], "unknownName");
}

#[test]
fn a_dtype_is_sent_and_read_by_its_parts() {
    let text = json!({ "version": 1, "steps": [
        { "id": "cast", "call": { "entry": "LazyFrame.cast", "arguments": {
            "dtypes": { "dtype": "Int64" }
        } } }
    ] })
    .to_string();
    let int = json!({ "kind": "simple", "name": "Int64" });
    let datetime = json!({ "kind": "datetime", "timeUnit": "ms", "timeZone": "Europe/Paris" });
    for dtype in [
        int.clone(),
        datetime.clone(),
        json!({ "kind": "datetime", "timeUnit": "ns", "timeZone": null }),
        json!({ "kind": "duration", "timeUnit": "us" }),
        json!({ "kind": "list", "inner": int }),
        json!({ "kind": "list", "inner": { "kind": "list", "inner": datetime } }),
    ] {
        let value = json!({ "kind": "dtype", "dtype": dtype });
        let answer = edit(
            documents_of(&text),
            1,
            json!({ "kind": "setArgument",
                "location": location(0, "cast", json!([{ "kind": "parameter", "name": "dtypes" }])),
                "value": value }),
        )
        .expect("an answer");
        assert_eq!(answer["status"], "edited", "{answer}");
        assert_eq!(
            answer["document"]["steps"][0]["call"]["arguments"][0]["value"], value,
            "{answer}"
        );
    }
}

#[test]
fn a_dtype_of_an_unknown_unit_or_with_too_many_lists_is_refused_with_the_reason() {
    let set = |dtype: Value| {
        edit(
            documents_of(&small_text()),
            1,
            json!({ "kind": "setArgument",
                "location": location(0, "sort", json!([{ "kind": "parameter", "name": "by" }])),
                "value": { "kind": "dtype", "dtype": dtype } }),
        )
        .expect_err("a rejection")
    };
    // A unit that Polars lacks is refused as the request is read.
    let unit = set(json!({ "kind": "duration", "timeUnit": "s" })).to_string();
    assert!(unit.contains("unknown variant `s`"), "{unit}");
    // A document nests up to thirty-two lists.
    let nested = (0..33).fold(
        json!({ "kind": "simple", "name": "Int64" }),
        |inner, _| json!({ "kind": "list", "inner": inner }),
    );
    let lists = set(nested);
    assert_eq!(lists["kind"], "unknownName");
    assert!(
        lists["message"]
            .as_str()
            .is_some_and(|words| words.contains("is not a dtype of a document")),
        "{lists}"
    );
}

#[test]
fn a_dtype_with_parameters_is_not_read_from_the_name_of_a_simple_one() {
    for name in [
        "List(Int64)",
        "Datetime(time_unit='us', time_zone=None)",
        "Datetime",
    ] {
        let failed = edit(
            documents_of(&small_text()),
            1,
            json!({ "kind": "setArgument",
                "location": location(0, "sort", json!([{ "kind": "parameter", "name": "by" }])),
                "value": { "kind": "dtype", "dtype": { "kind": "simple", "name": name } } }),
        )
        .expect_err("a rejection");
        assert_eq!(failed["kind"], "unknownName", "{name}");
    }
}

#[test]
fn a_dtype_in_a_zone_outside_the_database_is_read_under_the_policy_the_engine_was_launched_under() {
    let dtype = json!({ "kind": "datetime", "timeUnit": "us", "timeZone": "Not/AZone" });
    let request: EditRequest = serde_json::from_value(json!({
        "kind": "setArgument",
        "location": location(0, "sort", json!([{ "kind": "parameter", "name": "descending" }])),
        "value": { "kind": "dtype", "dtype": dtype },
    }))
    .expect("an edit");
    let document = Document::read(&small_text(), TimeZonePolicy::Validate).expect("a document");
    let asked = RequestContext::within(std::time::Duration::from_secs(60));
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        let engine = crate::test_support::engine_under(policy);
        let made = request.make(&document, None, QuestionContext::new(&engine, &asked));
        match policy {
            // The dtype is refused as a name the engine has no word for, before the edit is made.
            TimeZonePolicy::Validate => {
                let failed = made.expect_err("validation refuses the zone");
                assert_eq!(json(&failed)["kind"], "unknownName");
                assert!(
                    json(&failed)["message"]
                        .as_str()
                        .is_some_and(|words| words.contains("\"Not/AZone\" is not a time zone")),
                    "{failed:?}"
                );
            }
            // The bypass keeps the zone, so the request parses as an edit, which the engine then
            // refuses for the location it names: a parameter that holds no dtype.
            TimeZonePolicy::Bypass => {
                assert!(made.expect("the request reads").is_err());
            }
        }
        engine.shutdown().expect("the idle supervisor stops");
    }
}

/// A sort by `document_id` then `timestamp`, descending the first only, and a rename of two
/// columns.
fn ordered_text() -> String {
    json!({ "version": 1, "steps": [
        { "id": "sort", "call": { "entry": "LazyFrame.sort", "arguments": {
            "by": { "list": [column("document_id"), column("timestamp")] },
            "descending": { "list": [{ "boolean": true }, { "boolean": false }] }
        } } },
        { "id": "renamed", "call": { "entry": "LazyFrame.rename", "arguments": {
            "mapping": { "pairs": [
                [{ "columns": ["document_id"] }, { "string": "id" }],
                [{ "columns": ["timestamp"] }, { "string": "time" }]
            ] }
        } } }
    ] })
    .to_string()
}

#[test]
fn an_item_and_an_entry_moved_are_edited_by_their_locations_and_the_order_follows() {
    let documents = documents_of(&ordered_text());
    // The first key of the sort goes after the second, and takes its `descending` Boolean along.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "moveItem",
            "item": location(0, "sort", json!([
                { "kind": "parameter", "name": "by" }, { "kind": "item", "index": 0 }
            ])),
            "to": 1 }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "edited");
    assert_eq!(answer["revision"], 2);
    let arguments = &answer["document"]["steps"][0]["call"]["arguments"];
    let booleans: Vec<&Value> = arguments
        .as_array()
        .expect("arguments")
        .iter()
        .filter(|held| held["parameter"] == "descending")
        .flat_map(|held| held["value"]["items"].as_array().expect("items"))
        .collect();
    assert_eq!(
        booleans,
        [
            &json!({ "kind": "boolean", "value": false }),
            &json!({ "kind": "boolean", "value": true })
        ]
    );
    let keys: Vec<&str> = arguments
        .as_array()
        .expect("arguments")
        .iter()
        .filter(|held| held["parameter"] == "by")
        .flat_map(|held| held["value"]["items"].as_array().expect("items"))
        .filter_map(|item| item["root"]["call"]["arguments"][0]["value"]["names"][0].as_str())
        .collect();
    assert_eq!(keys, ["timestamp", "document_id"]);
    // The second entry of the rename goes first, by its value.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "movePair",
            "pair": location(1, "renamed", json!([
                { "kind": "parameter", "name": "mapping" }, { "kind": "value", "index": 1 }
            ])),
            "to": 0 }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "edited");
    let entries = &answer["document"]["steps"][1]["call"]["arguments"][0]["value"]["pairs"];
    let names: Vec<&str> = entries
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["key"]["names"][0].as_str())
        .collect();
    assert_eq!(names, ["timestamp", "document_id"]);
    // A position that is no entry's is refused, and the engine says so.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "movePair",
            "pair": location(1, "renamed", json!([
                { "kind": "parameter", "name": "mapping" }, { "kind": "key", "index": 0 }
            ])),
            "to": 2 }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "refused");
    assert_eq!(answer["problem"]["kind"], "outOfBounds");
}

#[test]
fn every_edit_the_engine_makes_is_a_request_the_host_reads() {
    // Each request, written out as the view sends it, reads; applying them is the engine's own.
    let requests = [
        json!({ "kind": "addStep", "at": 0, "entry": "LazyFrame.head", "frame": { "columns": [], "tables": [] } }),
        json!({ "kind": "swapStep", "step": step_location(0, "sort"), "entry": "LazyFrame.head", "frame": { "columns": [], "tables": [] } }),
        json!({ "kind": "removeStep", "step": step_location(0, "sort") }),
        json!({ "kind": "moveStep", "step": step_location(0, "sort"), "to": 1 }),
        json!({ "kind": "setArgument", "location": step_location(0, "sort"), "value": { "kind": "list", "items": [] } }),
        json!({ "kind": "clearArgument", "location": step_location(0, "sort") }),
        json!({ "kind": "addOption", "call": step_location(0, "sort"), "parameter": "descending" }),
        json!({ "kind": "setForItem", "call": step_location(0, "sort"), "parameter": "descending", "item": 0, "value": { "kind": "boolean", "value": true } }),
        json!({ "kind": "insertItem", "list": step_location(0, "sort"), "at": 0, "item": { "kind": "columns", "names": ["a"] } }),
        json!({ "kind": "removeItem", "item": step_location(0, "sort") }),
        json!({ "kind": "moveItem", "item": step_location(0, "sort"), "to": 0 }),
        json!({ "kind": "insertPredicate", "list": step_location(0, "sort"), "at": 0 }),
        json!({ "kind": "insertGroup", "list": step_location(0, "sort"), "at": 0, "entry": "polars.any_horizontal" }),
        json!({ "kind": "groupItems", "list": step_location(0, "sort"), "entry": "polars.all_horizontal" }),
        json!({ "kind": "ungroupItem", "item": step_location(0, "sort") }),
        json!({ "kind": "swapGroup", "group": step_location(0, "sort"), "entry": "polars.all_horizontal" }),
        json!({ "kind": "insertCase", "condition": step_location(0, "sort"), "at": 0 }),
        json!({ "kind": "removeCase", "condition": step_location(0, "sort"), "at": 0 }),
        json!({ "kind": "insertPair", "pairs": step_location(0, "sort"), "at": 0,
            "key": { "kind": "columns", "names": ["a"] }, "value": { "kind": "string", "value": "b" } }),
        json!({ "kind": "removePair", "pair": step_location(0, "sort") }),
        json!({ "kind": "movePair", "pair": step_location(0, "sort"), "to": 0 }),
        json!({ "kind": "setRoot", "expression": step_location(0, "sort"), "root": { "kind": "column", "name": "a" } }),
        json!({ "kind": "setRootFunction", "expression": step_location(0, "sort"), "entry": "polars.when" }),
        json!({ "kind": "wrapExpression", "location": step_location(0, "sort"), "entry": "polars.coalesce" }),
        json!({ "kind": "insertMethod", "expression": step_location(0, "sort"), "at": 0, "entry": "Expr.abs", "insertionPoint": null }),
        json!({ "kind": "swapMethod", "method": step_location(0, "sort"), "entry": "Expr.abs", "insertionPoint": null }),
        json!({ "kind": "removeMethod", "method": step_location(0, "sort") }),
        json!({ "kind": "moveMethod", "method": step_location(0, "sort"), "to": 0 }),
        json!({ "kind": "insertGroupCall", "step": step_location(0, "sort"), "at": 0, "entry": "LazyGroupBy.having" }),
        json!({ "kind": "swapGroupCall", "call": step_location(0, "sort"), "entry": "LazyGroupBy.sum" }),
        json!({ "kind": "removeGroupCall", "call": step_location(0, "sort") }),
    ];
    for request in requests {
        serde_json::from_value::<EditRequest>(request.clone())
            .unwrap_or_else(|error| panic!("{request}: {error}"));
    }
}

/// A grouping of the documents by `document_id` that counts the rows of each group.
fn grouped_text() -> String {
    json!({ "version": 1, "steps": [
        { "id": "group_by", "call": { "entry": "LazyFrame.group_by", "arguments": {
            "by": { "list": [column("document_id")] }
        } }, "methods": [
            { "entry": "LazyGroupBy.len", "arguments": { "name": { "string": "rows" } } }
        ] }
    ] })
    .to_string()
}

#[test]
fn a_step_that_groups_is_sent_with_the_calls_after_group_by_and_a_step_that_does_not_with_none() {
    let sent = state(&documents_of(&grouped_text()));
    let step = &sent["document"]["steps"][0];
    assert_eq!(step["call"]["entry"], "LazyFrame.group_by");
    // The calls after group_by are sent as the methods of an expression are, in order.
    assert_eq!(
        step["methods"],
        json!([{ "entry": "LazyGroupBy.len", "arguments": [
            { "parameter": "name", "value": { "kind": "string", "value": "rows" } }
        ] }])
    );
    // The run names the table the expression gives.
    let run = &sent["run"]["steps"][0];
    assert_eq!(run["outcome"]["status"], "valid");
    let sorted = state(&documents_of(&small_text()));
    assert_eq!(sorted["document"]["steps"][0]["methods"], json!([]));
}

#[test]
fn the_calls_after_group_by_are_edited_by_their_locations_in_the_step() {
    let documents = documents_of(&grouped_text());
    // A having goes in before the call that finishes the grouping, started by the engine.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "insertGroupCall", "step": step_location(0, "group_by"),
            "at": 0, "entry": "LazyGroupBy.having" }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "edited");
    assert_eq!(answer["revision"], 2);
    let methods = answer["document"]["steps"][0]["methods"]
        .as_array()
        .expect("methods");
    let entries: Vec<&str> = methods
        .iter()
        .filter_map(|method| method["entry"].as_str())
        .collect();
    assert_eq!(entries, ["LazyGroupBy.having", "LazyGroupBy.len"]);
    // The step is incomplete, for the test of the having is still to be picked.
    assert_eq!(answer["run"]["steps"][0]["outcome"]["status"], "incomplete");
    // The call that finishes the grouping is swapped for another, which keeps nothing of the first
    // that it has no parameter for.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "swapGroupCall",
            "call": location(0, "group_by", json!([{ "kind": "method", "index": 0 }])),
            "entry": "LazyGroupBy.sum" }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "edited");
    assert_eq!(
        answer["document"]["steps"][0]["methods"],
        json!([{ "entry": "LazyGroupBy.sum", "arguments": [] }])
    );
    // An argument of a call after group_by is set at the location of the call.
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "setArgument",
            "location": location(0, "group_by", json!([
                { "kind": "method", "index": 0 }, { "kind": "parameter", "name": "name" }
            ])),
            "value": { "kind": "string", "value": "count" } }),
    )
    .expect("an answer");
    assert_eq!(
        answer["document"]["steps"][0]["methods"][0]["arguments"][0]["value"],
        json!({ "kind": "string", "value": "count" })
    );
    // Taking away the call that finishes the grouping leaves it unfinished, which is refused.
    let refused = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "removeGroupCall",
            "call": location(0, "group_by", json!([{ "kind": "method", "index": 0 }])) }),
    )
    .expect("an answer");
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["revision"], 1);
    assert_eq!(refused["problem"]["kind"], "refused");
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|words| words.contains("finish the grouping with `agg`")),
        "{refused}"
    );
}

#[test]
fn a_request_with_a_field_the_edit_lacks_or_a_kind_it_has_not_does_not_parse() {
    for request in [
        json!({ "kind": "removeStep", "step": step_location(0, "sort"), "extra": 1 }),
        json!({ "kind": "levitate" }),
        json!({ "kind": "addStep", "at": -1, "entry": "LazyFrame.head", "frame": { "columns": [], "tables": [] } }),
    ] {
        assert!(
            serde_json::from_value::<EditRequest>(request.clone()).is_err(),
            "{request}"
        );
    }
}

/// A new `match_to_schema` starts from the columns of the table before it, each at its dtype,
/// which the host reads from the run of the steps before it: the step gives that table as it is.
/// The step after `with_columns` has its column too.
#[test]
fn a_new_match_to_schema_is_added_with_the_columns_of_the_table_before_it() {
    let documents = documents_of(&small_text());
    let source = invoke_on(documents_clone(&documents), "node_inputs", json!({}))
        .expect("the inputs")["source"]["columns"]
        .as_array()
        .expect("the columns")
        .iter()
        .map(|column| column["name"].as_str().expect("a name").to_owned())
        .collect::<Vec<_>>();
    for (at, added) in [(0, None), (2, Some("earlier"))] {
        let answer = edit(
            documents_clone(&documents),
            1,
            json!({ "kind": "addStep", "at": at, "entry": "LazyFrame.match_to_schema",
                "frame": { "columns": [], "tables": [] } }),
        )
        .expect("an answer");
        assert_eq!(answer["status"], "edited", "{answer}");
        let step = &answer["document"]["steps"][at];
        let matched: Vec<&str> = step["call"]["arguments"][0]["value"]["pairs"]
            .as_array()
            .unwrap_or_else(|| panic!("pairs: {step}"))
            .iter()
            .map(|pair| pair["key"]["names"][0].as_str().expect("a name"))
            .collect();
        let mut wanted: Vec<&str> = source.iter().map(String::as_str).collect();
        wanted.extend(added);
        assert_eq!(matched, wanted);
        assert_eq!(
            answer["run"]["results"][at]["refusal"],
            Value::Null,
            "{answer}"
        );
    }
}

/// The name and dtype of each pair of the `schema` of the `match_to_schema` step at `at`.
fn matched_at(answer: &Value, at: usize) -> Vec<(Value, Value)> {
    let step = &answer["document"]["steps"][at];
    step["call"]["arguments"][0]["value"]["pairs"]
        .as_array()
        .unwrap_or_else(|| panic!("pairs: {step}"))
        .iter()
        .map(|pair| {
            (
                pair["key"]["names"][0].clone(),
                pair["value"]["dtype"].clone(),
            )
        })
        .collect()
}

/// A step swapped to `match_to_schema` starts from the columns of the table before its place, each
/// at its dtype, and not from those the step it replaces gives: that `with_columns` adds a column.
#[test]
fn a_step_swapped_to_match_to_schema_starts_from_the_table_before_it() {
    let documents = documents_of(&small_text());
    let answer = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "swapStep", "step": step_location(1, "earlier"),
            "entry": "LazyFrame.match_to_schema", "frame": { "columns": [], "tables": [] } }),
    )
    .expect("an answer");
    assert_eq!(answer["status"], "edited", "{answer}");
    let simple = |name: &str| json!({ "kind": "simple", "name": name });
    let source = [
        ("document_id", simple("String")),
        (
            "timestamp",
            json!({ "kind": "datetime", "timeUnit": "us", "timeZone": null }),
        ),
        ("step_to", simple("String")),
        ("owner", simple("String")),
        ("row_days", simple("Int64")),
    ]
    .map(|(name, dtype)| (json!(name), dtype));
    assert_eq!(matched_at(&answer, 1), source);
    assert_eq!(
        answer["run"]["results"][1]["refusal"],
        Value::Null,
        "{answer}"
    );
}

/// Where a step before is refused, and so gives no table, `match_to_schema` starts with no column,
/// added or swapped in.
#[test]
fn a_match_to_schema_after_a_refused_step_starts_with_no_column() {
    let refused = json!({ "version": 1, "steps": [
        { "id": "pick", "call": { "entry": "LazyFrame.select", "arguments": {
            "exprs": { "list": [column("missing")] }
        } } },
        { "id": "first", "call": { "entry": "LazyFrame.head", "arguments": {} } }
    ] })
    .to_string();
    for request in [
        json!({ "kind": "addStep", "at": 1, "entry": "LazyFrame.match_to_schema",
            "frame": { "columns": [], "tables": [] } }),
        json!({ "kind": "swapStep", "step": step_location(1, "first"),
            "entry": "LazyFrame.match_to_schema", "frame": { "columns": [], "tables": [] } }),
    ] {
        let answer = edit(documents_of(&refused), 1, request).expect("an answer");
        assert_eq!(answer["status"], "edited", "{answer}");
        assert_eq!(
            matched_at(&answer, 1),
            Vec::<(Value, Value)>::new(),
            "{answer}"
        );
    }
}

/// The documents the snapshots are written from: the small document, after one edit that was made
/// and after a list of two whose second edit was refused.
fn made_and_refused() -> (Value, Value) {
    let documents = documents_of(&small_text());
    let made = edit(
        documents_clone(&documents),
        1,
        json!({ "kind": "addStep", "at": 1, "entry": "LazyFrame.head",
            "frame": { "columns": ["document_id", "timestamp"], "tables": [] } }),
    )
    .expect("an answer");
    // The first edit of the list is made on the copy, and the second is refused.
    let refused = edits_together(
        &documents,
        1,
        json!([
            { "kind": "addStep", "at": 1, "entry": "LazyFrame.head",
                "frame": { "columns": ["document_id", "timestamp"], "tables": [] } },
            { "kind": "removeStep", "step": step_location(7, "nowhere") }
        ]),
    )
    .expect("an answer");
    (made, refused)
}

/// The words of the closed lists of an edit's refusal.
pub(crate) fn vocabulary() -> Value {
    json!({
        "valueKinds": ValueKindView::ALL.map(|kind| json(&kind)),
        "wanted": WantedView::ALL.map(|word| json(&word)),
        "thingKinds": ThingView::KINDS,
        "problemKinds": ProblemView::KINDS,
    })
}

#[test]
fn the_snapshots_are_what_the_commands_return() {
    let (made, refused) = made_and_refused();
    let snapshots: [(&str, Value); 2] =
        [("edit-edited.json", made), ("edit-refused.json", refused)];
    for (file, returned) in &snapshots {
        crate::snapshot::check(&crate::snapshot::EDITS, file, returned);
    }
}

#[test]
fn the_locations_an_edit_is_asked_at_are_the_locations_a_report_gives() {
    // A report's location and a request's location are one shape, so a location is sent back as it
    // came.
    let sent = location(
        1,
        "earlier",
        json!([{ "kind": "parameter", "name": "named_exprs" }]),
    );
    let view: crate::report::EditLocation =
        serde_json::from_value(sent.clone()).expect("a location");
    let made: Location = view.location().expect("a location");
    assert_eq!(made.step_index(), Some(1));
    assert_eq!(made.step_id().map(|id| id.as_str()), Some("earlier"));
    assert_eq!(made.path(), [Segment::Parameter("named_exprs".to_owned())]);
    assert_eq!(json(&crate::report::location_view(&made)), sent);
}

#[test]
fn a_location_that_names_no_step_or_names_one_without_its_identifier_is_not_a_request() {
    // An edit works inside a step. A location with no step, or one without the identifier that
    // checks it is the step the person saw, is refused when it is read, not answered as a step
    // that is not there.
    for location in [
        json!({ "path": [] }),
        json!({ "stepIndex": 0, "path": [] }),
        json!({ "stepId": "sort", "path": [] }),
        json!({ "stepIndex": 0, "stepId": null, "path": [] }),
        json!({ "stepIndex": null, "stepId": "sort", "path": [] }),
    ] {
        assert!(
            serde_json::from_value::<EditRequest>(
                json!({ "kind": "removeStep", "step": location })
            )
            .is_err(),
            "{location}"
        );
    }
    // A step named by an empty identifier is a failed command.
    let refused = edit(
        documents_of(&small_text()),
        1,
        json!({ "kind": "removeStep", "step": step_location(0, "") }),
    )
    .expect_err("a failed command");
    assert_eq!(refused["kind"], "unknownName");
}

#[test]
fn an_edit_whose_answer_cannot_be_given_is_not_made() {
    let editor_request =
        dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(60));
    let questions = dageist_engine_contract::polars::QuestionContext::new(
        crate::test_support::fixture_engine().as_ref(),
        &editor_request,
    );
    // The document is held only once the answer to it has been made, so an answer that fails
    // leaves the document and its revision as they were.
    let documents = documents_of(&small_text());
    let before = state(&documents);
    let request: EditRequest = serde_json::from_value(
        json!({ "kind": "removeStep", "step": step_location(1, "earlier") }),
    )
    .expect("a request");

    // The edit is made, and then its answer fails.
    let failed =
        documents
            .lock()
            .edit_document(&crate::graph::tests::starting_transform(), 1, |document| {
                let _edited = request.make(document, None, questions);
                Err::<dageist_editor::document::Document, _>(ErrorView::of(
                    ErrorKind::Failed,
                    "the run failed",
                ))
            });

    assert!(matches!(failed, Ok(Err(_))));
    assert_eq!(state(&documents), before);
    // The same edit then goes through, against the same revision.
    let made =
        super::edit_view(&documents, NODE, 1, std::slice::from_ref(&request)).expect("an answer");
    assert!(matches!(made, EditAnswerView::Edited(_)));
    assert_eq!(state(&documents)["revision"], 2);
}

#[test]
fn two_writers_on_one_revision_make_one_edit_and_the_other_is_stale() {
    // Eight clients send an edit against revision 1 at once: one wins, and the revision moves by
    // exactly one.
    let documents = documents_of(&small_text());
    let outcomes: Vec<Result<Value, Value>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let request: EditRequest = serde_json::from_value(json!({
                        "kind": "removeStep",
                        "step": step_location(1, "earlier")
                    }))
                    .expect("a request");
                    super::edit_view(&documents, NODE, 1, std::slice::from_ref(&request))
                        .map(|answer| json(&answer))
                        .map_err(|error| json(&error))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("a client"))
            .collect()
    });

    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    for outcome in outcomes.iter().filter_map(|outcome| outcome.as_ref().err()) {
        assert_eq!(outcome["kind"], "stale");
    }
    let held = state(&documents);
    assert_eq!(held["revision"], 2);
    assert_eq!(held["document"]["steps"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_host_starts_at_a_revision_that_no_other_lifetime_of_it_does() {
    use std::time::{Duration, UNIX_EPOCH};

    // A page that outlives its host holds a revision of that host. If every host started at the
    // same revision, the next one could be at it, and an edit made on the old document would
    // land on the new one as if nothing had changed.
    let start = |now| {
        let folder = crate::graph::tests::folder();
        let host = crate::graph::tests::kept_corpus(&folder, super::first_revision(now));
        let revision = state(&host)["revision"].as_u64().expect("an integer");
        host.close().expect("close the host's workspace");
        std::fs::remove_dir_all(folder).expect("remove the host's fixture");
        revision
    };
    let now = UNIX_EPOCH + Duration::from_millis(1_750_000_000_000);
    let first = start(now);
    let second = start(now + Duration::from_millis(5));
    assert!(first > 1);
    assert_eq!(second, first + 5);
    // An integer the view can hold exactly.
    assert!(second < 1 << 53);
}
