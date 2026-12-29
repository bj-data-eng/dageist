//! Where the commands' slow work runs. The runtime that serves the commands has few executor
//! workers, so a command that asks the engine or saves to disk on one holds up every other
//! command until it is done: each takes the blocking pool.
//!
//! The tests also hold the commands to the requests that the view sends through Tauri.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::thread::{self, ThreadId};
use std::time::Duration;

use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::utils::config::AppDirectoriesOverride;
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use dageist_engine_contract::sample::DOCUMENT_COLUMNS;
use dageist_engine_contract::{RequestContext, SampleSpec, SampleTables};

use super::NAMES;
use crate::bridge::tests::WINDOW_COMMANDS;
use crate::graph::tests::{DOCUMENTS, NODE, other_workspace, sample};
use crate::graph::workspace::Workspace;
use crate::sample_table::open_table::OpenTable;
use crate::sample_table::{Sample, SampleGate};
use crate::snapshot::{ViewRequest, view_requests};

/// Set in the process that runs the commands on a single executor worker.
const SINGLE_EXECUTOR_PEER: &str = "DAGEIST_TEST_COMMAND_SCHEDULING";
const SCHEDULING_TEST: &str =
    "commands::tests::every_command_that_does_slow_work_leaves_the_executor_free";

/// What is asked of the window before a command is measured, so that the command has what it reads.
type First = Option<(&'static str, Value)>;

/// The commands that ask the workspace for slow work, asked here with arguments that reach it.
///
/// Each is given the folder of a second workspace, which `open_workspace` opens. The sample table
/// commands read the sample in the application's cache, which this test has made small.
fn asked(other: &str) -> Vec<(&'static str, Value, First)> {
    let session = sample().snapshot();
    let select = json!([{ "kind": "outer", "name": "select" }]);
    let plain: Vec<(&'static str, Value)> = vec![
        ("graph", json!({})),
        (
            "edit_graph",
            json!({ "revision": session.graph_revision(), "edit": {
                "edit": "add", "kind": "transform", "follows": DOCUMENTS,
            } }),
        ),
        (
            "set_node_bounds",
            json!({ "revision": session.layout_revision(), "node": NODE, "bounds": { "x": 10, "y": 20 } }),
        ),
        ("open_workspace", json!({ "folder": other })),
        ("node_inputs", json!({ "node": NODE })),
        ("node_document", json!({ "node": NODE })),
        (
            "edit_document",
            json!({ "node": NODE, "revision": 1, "edits": [{ "kind": "removeStep", "step": {
                "stepIndex": 11, "stepId": "pivot", "path": [],
            } }] }),
        ),
        (
            "rows_after_step",
            json!({ "node": NODE, "revision": 1, "step": "days_open", "limit": 3 }),
        ),
        (
            "offers_at",
            json!({
                "contextPositions": select,
                "after": { "kind": "root" },
                "scalarAtSchemaResolution": false,
            }),
        ),
        (
            "wraps_at",
            json!({
                "contextPositions": select,
                "after": { "kind": "value", "dtype": "Int64", "resultLength": "frameLength" },
                "scalarAtSchemaResolution": false,
            }),
        ),
        (
            "candidate_fits",
            json!({
                "rootContextPositions": select,
                "argument": null,
                "candidates": [{ "kind": "column", "dtype": "String" }],
            }),
        ),
        (
            "read_literal",
            json!({ "text": "1", "target": { "kind": "expression" }, "rootContextPositions": null, "argument": null }),
        ),
    ];
    let mut asked: Vec<_> = plain
        .into_iter()
        .map(|(command, arguments)| (command, arguments, None))
        .collect();
    asked.extend([
        (
            "open_sample_working_window",
            json!({ "keys": SAMPLE_KEYS_OPENED }),
            None,
        ),
        ("open_sample_result", json!({}), None),
        (
            "table_block",
            json!({ "offset": 0, "length": 5, "columns": [DOCUMENT_COLUMNS[0]] }),
            // The table to read a block of is the one the view has open.
            Some((
                "open_sample_working_window",
                json!({ "keys": SAMPLE_KEYS_OPENED }),
            )),
        ),
    ]);
    asked
}

/// The sample the scheduling test makes in the application's cache: forty keys of a few rows, so
/// that the commands read a table of a few hundred rows and the test generates no more.
const SMALL_SAMPLE: SampleSpec = SampleSpec {
    keys: 40,
    filler_columns: 4,
};
/// The keys of the working window the test opens, within [`SMALL_SAMPLE`].
const SAMPLE_KEYS_OPENED: u32 = 10;

/// The commands that ask the workspace for no slow work this test sees, each with why.
const NOT_ASKED: [(&str, &str); 9] = [
    ("core_identity", "answers what the binary is"),
    ("operation_catalogue", "answers from the catalogue"),
    ("option_offers", "answers from the catalogue"),
    ("step_entries", "answers from the catalogue"),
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
];

#[test]
fn every_command_is_asked_here_or_said_why_not() {
    let asked = asked("");
    for name in NAMES {
        let is_asked = asked.iter().any(|(asked, ..)| asked == name);
        let not_asked = NOT_ASKED.iter().any(|(not_asked, _)| not_asked == name);
        assert!(
            is_asked ^ not_asked,
            "{name} is a command of the application, so it is asked here or said not to be, and not both",
        );
    }
    for name in asked
        .iter()
        .map(|(name, ..)| name)
        .chain(NOT_ASKED.iter().map(|(name, _)| name))
    {
        assert!(
            NAMES.contains(name),
            "{name} is not a command of the application"
        );
    }
}

/// A window whose application keeps its cache in `cache`, so that the sample table commands read
/// what the test put there and never the person's own cache.
fn window(workspace: Workspace, cache: &Path) -> WebviewWindow<MockRuntime> {
    let mut context = mock_context(noop_assets());
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Root(cache.to_owned()));
    let app = mock_builder()
        .manage(workspace)
        .manage(SampleGate::default())
        .manage(OpenTable::default())
        .invoke_handler(super::handler())
        .build(context)
        .expect("the mock application builds");
    WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("the mock window builds")
}

/// Calls `command` as the view's IPC does on `window`. A command that answers with bytes is
/// answered with how many.
fn invoke(
    window: &WebviewWindow<MockRuntime>,
    command: &str,
    arguments: Value,
) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: command.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: crate::test_support::invoke_origin(),
        body: InvokeBody::Json(arguments),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    match tauri::test::get_ipc_response(window, request)? {
        InvokeResponseBody::Json(body) => Ok(serde_json::from_str(&body).expect("JSON")),
        InvokeResponseBody::Raw(bytes) => Ok(json!({ "bytes": bytes.len() })),
    }
}

/// A value that no argument of a command can be read from.
fn unreadable() -> Value {
    json!({ "": null })
}

#[test]
fn the_view_sends_every_command_the_application_registers_and_no_other() {
    let sent: BTreeSet<String> = view_requests()
        .into_iter()
        .map(|request| request.command)
        .collect();
    let registered: BTreeSet<String> = NAMES.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(sent, registered);
}

/// Tauri ignores an argument that a command does not read, and gives a command `None` for an
/// optional argument that the view does not send. A command therefore shows that it reads an
/// argument when it refuses a value there that it cannot read. The refusal comes before the
/// command runs. The bridge reads the values themselves, with the same types.
#[test]
fn each_command_reads_each_argument_the_view_sends_it() {
    let window = window(sample(), Path::new("/no-such-cache"));
    let mut unread = BTreeSet::new();
    for ViewRequest { command, arguments } in view_requests() {
        for name in arguments.keys() {
            let mut arguments = arguments.clone();
            arguments.insert(name.clone(), unreadable());
            let answered = invoke(&window, &command, arguments.into());
            let refusal = format!("invalid args `{name}` for command `{command}`: ");
            let is_read = answered
                .as_ref()
                .is_err_and(|error| error.as_str().is_some_and(|it| it.starts_with(&refusal)));
            if !is_read {
                unread.insert(format!("{command} does not read `{name}`: {answered:?}"));
            }
        }
    }
    assert!(unread.is_empty(), "{unread:#?}");
}

#[test]
fn each_window_command_serves_the_requests_the_view_sends() {
    let window = window(sample(), Path::new("/no-such-cache"));
    for ViewRequest { command, arguments } in view_requests() {
        // The bridge serves every other command, and its tests read their requests.
        if WINDOW_COMMANDS.contains(&command.as_str()) {
            let answered = invoke(&window, &command, arguments.into());
            assert_eq!(answered, Ok(Value::Null), "{command}");
        }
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
    // The application's cache of this test, with the small sample where the application keeps its
    // own, which the sample table commands then find already made.
    let cache = folder.join("application");
    let sample_folder = Sample::in_cache(&cache.join("caches"))
        .directory()
        .to_owned();
    std::fs::create_dir_all(&sample_folder).expect("a folder for the small sample");
    crate::test_support::fixture_engine()
        .generate_sample(
            &RequestContext::within(Duration::from_secs(60)),
            &sample_folder,
            SMALL_SAMPLE,
        )
        .expect("the small sample is generated");
    let executor = executor_worker();
    let mut failures = Vec::new();
    for (command, arguments, first) in asked(&folder.to_string_lossy()) {
        let workspace = sample();
        let slow = Arc::clone(&workspace.slow_work_on());
        let window = window(workspace, &cache);
        if let Some((before, arguments)) = first {
            invoke(&window, before, arguments)
                .unwrap_or_else(|error| panic!("{before} before {command}: {error}"));
        }
        slow.lock().unwrap().clear();
        let answered = invoke(&window, command, arguments);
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
