//! Where the commands' slow work runs. The runtime that serves the commands has few executor
//! workers, so a command that asks the engine or saves to disk on one holds up every other
//! command until it is done: each takes the blocking pool.

use std::sync::Arc;
use std::thread::{self, ThreadId};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use super::NAMES;
use crate::graph::Workspace;
use crate::graph::tests::{DOCUMENTS, NODE, other_workspace, sample};

/// Set in the process that runs the commands on a single executor worker.
const SINGLE_EXECUTOR_PEER: &str = "DAGEIST_TEST_COMMAND_SCHEDULING";
const SCHEDULING_TEST: &str =
    "commands::tests::every_command_that_does_slow_work_leaves_the_executor_free";

/// The commands that ask the workspace for slow work, asked here with arguments that reach it.
///
/// Each is given the folder of a second workspace, which `open_workspace` opens.
fn asked(other: &str) -> Vec<(&'static str, Value)> {
    let session = sample().snapshot();
    let select = json!([{ "kind": "outer", "name": "select" }]);
    vec![
        ("graph", json!({})),
        (
            "edit_graph",
            json!({ "revision": session.graph_revision(), "edit": {
                "edit": "add", "kind": "transform", "follows": DOCUMENTS,
            } }),
        ),
        (
            "place_node",
            json!({ "revision": session.layout_revision(), "node": NODE, "frame": { "x": 10, "y": 20 } }),
        ),
        ("open_workspace", json!({ "folder": other })),
        ("node_inputs", json!({ "node": NODE })),
        ("node_document", json!({ "node": NODE })),
        (
            "edit_document",
            json!({ "node": NODE, "revision": 1, "edit": { "kind": "removeStep", "step": {
                "stepIndex": 11, "stepId": "pivot", "path": [],
            } } }),
        ),
        (
            "rows_after_step",
            json!({ "node": NODE, "revision": 1, "step": "days_open", "limit": 3 }),
        ),
        (
            "offers_at",
            json!({ "positions": select, "after": { "kind": "start" } }),
        ),
        (
            "candidate_fits",
            json!({
                "start": select,
                "argument": null,
                "candidates": [{ "kind": "field", "dtype": "String" }],
            }),
        ),
        (
            "read_typed",
            json!({ "text": "1", "typed": { "kind": "expression" }, "start": null, "argument": null }),
        ),
    ]
}

/// The commands that ask the workspace for no slow work this test sees, each with why.
const NOT_ASKED: [(&str, &str); 12] = [
    ("core_identity", "answers what the binary is"),
    ("operation_catalogue", "answers from the catalogue"),
    ("option_offers", "answers from the catalogue"),
    ("step_starts", "answers from the catalogue"),
    ("choose_file", "asks the person, not the engine"),
    ("choose_folder", "asks the person, not the engine"),
    ("open_view_window", "opens a window"),
    (
        "retry_engine",
        "asks the worker that supervises the engine, which a fixture workspace has none of; it takes the blocking pool itself",
    ),
    (
        "engine_memory",
        "asks the worker that supervises the engine, which a fixture workspace has none of; it takes the blocking pool itself",
    ),
    (
        "open_sample_window",
        "reads the sample table generated into the application's cache",
    ),
    (
        "open_sample_result",
        "reads the sample table generated into the application's cache",
    ),
    (
        "table_block",
        "reads a block of the table the view has open, which a fixture has none of",
    ),
];

#[test]
fn every_command_is_asked_here_or_said_why_not() {
    let asked = asked("");
    for name in NAMES {
        let is_asked = asked.iter().any(|(asked, _)| asked == name);
        let not_asked = NOT_ASKED.iter().any(|(not_asked, _)| not_asked == name);
        assert!(
            is_asked ^ not_asked,
            "{name} is a command of the application, so it is asked here or said not to be, and not both",
        );
    }
    for name in asked
        .iter()
        .map(|(name, _)| name)
        .chain(NOT_ASKED.iter().map(|(name, _)| name))
    {
        assert!(
            NAMES.contains(name),
            "{name} is not a command of the application"
        );
    }
}

fn window(workspace: Workspace) -> WebviewWindow<MockRuntime> {
    let app = mock_builder()
        .manage(workspace)
        .invoke_handler(tauri::generate_handler![
            crate::graph::graph,
            crate::graph::edit_graph,
            crate::graph::place_node,
            crate::graph::open_workspace,
            crate::node::node_inputs,
            crate::node::node_document,
            crate::node::edit_document,
            crate::node::rows_after_step,
            crate::offers::offers_at,
            crate::offers::candidate_fits,
            crate::offers::read_typed,
        ])
        .build(mock_context(noop_assets()))
        .expect("the mock application builds");
    WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("the mock window builds")
}

/// Calls `command` as the view's IPC does on the workspace the window holds.
fn invoke(workspace: Workspace, command: &str, arguments: Value) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: command.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().expect("a valid origin"),
        body: InvokeBody::Json(arguments),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    match tauri::test::get_ipc_response(&window(workspace), request)? {
        InvokeResponseBody::Json(text) => Ok(serde_json::from_str(&text).expect("JSON")),
        other => panic!("expected JSON, got {other:?}"),
    }
}

/// The thread of the executor's one worker.
fn executor_worker() -> ThreadId {
    tauri::async_runtime::block_on(tauri::async_runtime::spawn(async {
        thread::current().id()
    }))
    .expect("the executor runs a task")
}

#[test]
fn every_command_that_does_slow_work_leaves_the_executor_free() {
    if std::env::var_os(SINGLE_EXECUTOR_PEER).is_none() {
        crate::test_support::in_a_single_executor_process(
            SCHEDULING_TEST,
            SINGLE_EXECUTOR_PEER,
            Duration::from_secs(120),
        );
        return;
    }

    let folder = std::env::temp_dir().join(format!("dageist-scheduling-{}", std::process::id()));
    other_workspace(&folder);
    let executor = executor_worker();
    let mut failures = Vec::new();
    for (command, arguments) in asked(&folder.to_string_lossy()) {
        let workspace = sample();
        let slow = Arc::clone(&workspace.slow_work_on());
        slow.lock().unwrap().clear();
        let answered = invoke(workspace, command, arguments);
        let threads = slow.lock().unwrap().clone();
        if threads.is_empty() {
            failures.push(format!("{command} did no slow work to see: {answered:?}"));
        } else if threads.contains(&executor) {
            failures.push(format!("{command} did slow work on the executor's worker"));
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
    assert!(failures.is_empty(), "{failures:#?}");
}
