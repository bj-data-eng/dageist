//! The graph commands through Tauri's IPC layer and the snapshot of the graph view, on the
//! timing corpus in `crates/dageist-test-support/corpus/timing`: a graph of four tables, two
//! parameters, a transform and an output, as a workspace's files. The expected values are
//! written out by hand from that graph.

use dageist_engine_contract::TimeZonePolicy;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use dageist::{Bindings, Session};
use dageist_editor::document::Document;
use dageist_graph::NodeId;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use super::graph_view;
use super::workspace::Workspace;

#[cfg(unix)]
pub(crate) mod recovery;
#[cfg(unix)]
mod restart;
mod writer;

/// The ids of the corpus's nodes, in the order of their ids, as the view sends them.
pub(crate) const DOCUMENTS: &str = "00000000-0000-7000-8000-000000000001";
const SLA: &str = "00000000-0000-7000-8000-000000000002";
const NAMES: &str = "00000000-0000-7000-8000-000000000003";
const CALENDAR: &str = "00000000-0000-7000-8000-000000000004";
const PARAMETERS: &str = "00000000-0000-7000-8000-000000000005";
/// The id of the corpus's transform.
pub(crate) const NODE: &str = "00000000-0000-7000-8000-000000000006";
const OUTPUT: &str = "00000000-0000-7000-8000-000000000007";

/// A folder of its own for each workspace a test makes, so that tests running at once do not
/// write each other's tables.
pub(crate) fn folder() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "dageist-graph-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The timing corpus: a workspace's files, with its tables under `data/`.
fn corpus() -> PathBuf {
    dageist_test_support::corpus::timing_corpus()
}

/// The id of the corpus's transform.
pub(crate) fn starting_transform() -> NodeId {
    NodeId::new(NODE).expect("an id")
}

/// The corpus's steps, as the text of its file.
pub(crate) fn corpus_steps() -> String {
    std::fs::read_to_string(corpus().join("nodes").join(NODE).join("steps.json"))
        .expect("the corpus's steps")
}

/// The corpus made a workspace in `root`, and the session it holds, with every revision
/// starting at `first_revision`.
fn corpus_in(root: &Path, first_revision: u64) -> (dageist::workspace::Workspace, Session) {
    let (kept, saved) = dageist::workspace::Workspace::create_from_folder(
        &corpus(),
        root,
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("the corpus is a workspace");
    let session = Session::from_saved(saved, first_revision, TimeZonePolicy::Validate)
        .expect("the corpus's steps read");
    (kept, session)
}

/// The corpus kept in a workspace on disk in `workspace` under `folder`, as the application keeps
/// the workspace it opens, with every revision starting at `first_revision`.
pub(crate) fn kept_corpus(folder: &Path, first_revision: u64) -> Workspace {
    let (kept, session) = corpus_in(&folder.join("workspace"), first_revision);
    Workspace::kept(session, kept, crate::test_support::fixture_engine().clone())
}

/// What the corpus holds, made a workspace once in each run of the tests, in a folder the run's
/// tests share: they read its tables and write nothing there.
fn shared_corpus() -> &'static dageist::workspace::Saved {
    static SHARED: std::sync::OnceLock<dageist::workspace::Saved> = std::sync::OnceLock::new();
    SHARED.get_or_init(|| {
        let root =
            std::env::temp_dir().join(format!("dageist-graph-corpus-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (_, saved) = dageist::workspace::Workspace::create_from_folder(
            &corpus(),
            &root,
            dageist::unsigned_author(),
            dageist::workspace::Options::default(),
        )
        .expect("the corpus is a workspace");
        saved
    })
}

/// The corpus with `steps` as its transform's document, saved nowhere. Every revision starts at
/// 0, and the document, set once, is at revision 1.
pub(crate) fn sample_of(steps: Document) -> Workspace {
    let mut session = Session::from_saved(shared_corpus().clone(), 0, TimeZonePolicy::Validate)
        .expect("the corpus's steps read");
    session
        .edit_document(&starting_transform(), 0, |_| Ok::<_, ()>(steps))
        .expect("the transform's document")
        .expect("set");
    Workspace::of(session, crate::test_support::fixture_engine().clone())
}

/// The corpus with its own steps.
pub(crate) fn sample() -> Workspace {
    sample_of(
        Document::read(&corpus_steps(), TimeZonePolicy::Validate).expect("the corpus's steps"),
    )
}

/// What the corpus's transform runs on.
pub(crate) fn sample_bindings() -> Bindings {
    crate::node::bindings_of(
        &sample().lock(),
        &starting_transform(),
        crate::test_support::fixture_engine().as_ref(),
    )
    .expect("the bindings")
}

fn window(workspace: Workspace) -> WebviewWindow<MockRuntime> {
    let app = mock_builder()
        .manage(workspace)
        .invoke_handler(tauri::generate_handler![
            super::graph,
            crate::startup::retry_engine,
            crate::memory::engine_memory,
            super::edit_graph,
            super::set_node_bounds,
        ])
        .build(mock_context(noop_assets()))
        .expect("the mock application builds");
    WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("the mock window builds")
}

/// Calls `command` as the view's IPC does on `workspace`.
pub(crate) fn invoke(
    workspace: Workspace,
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
    match tauri::test::get_ipc_response(&window(workspace), request)? {
        InvokeResponseBody::Json(body) => Ok(serde_json::from_str(&body).expect("JSON")),
        other => panic!("expected JSON, got {other:?}"),
    }
}

fn node<'a>(graph: &'a Value, id: &str) -> &'a Value {
    graph["nodes"]
        .as_array()
        .expect("a list of nodes")
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("no node {id}"))
}

/// The graph view with each file's folder written as `/sample`, so that the snapshot does not
/// hold the folder of the machine it was written on.
fn without_folders(mut graph: Value) -> Value {
    for node in graph["nodes"].as_array_mut().expect("a list of nodes") {
        if let Some(path) = node["file"]["path"].as_str() {
            let name = std::path::Path::new(path)
                .file_name()
                .expect("a file name")
                .to_string_lossy()
                .into_owned();
            node["file"]["path"] = json!(format!("/sample/{name}"));
        }
    }
    graph
}

#[test]
fn the_starting_graph_lists_every_node_after_the_nodes_it_reads() {
    let graph = invoke(sample(), "graph", json!({})).expect("the graph");
    let order: Vec<_> = graph["nodes"]
        .as_array()
        .expect("a list of nodes")
        .iter()
        .map(|node| node["id"].as_str().expect("an id").to_owned())
        .collect();
    assert_eq!(
        order,
        [DOCUMENTS, SLA, NAMES, CALENDAR, PARAMETERS, NODE, OUTPUT]
    );
    let transform = node(&graph, NODE);
    assert_eq!(transform["kind"], "transform");
    assert_eq!(transform["summary"], "12 steps");
    assert_eq!(transform["problems"], json!([]));
    assert_eq!(
        transform["slots"][0],
        json!({
            "slot": { "kind": "table" },
            "takes": "table",
            "from": { "kind": "table", "node": DOCUMENTS },
            "feeds": [
                { "kind": "table", "node": DOCUMENTS },
                { "kind": "table", "node": SLA },
                { "kind": "table", "node": NAMES },
                { "kind": "table", "node": CALENDAR },
            ],
        })
    );
    let output = node(&graph, OUTPUT);
    assert_eq!(output["problems"], json!(["no file is chosen"]));
    assert_eq!(
        output["columns"][0],
        json!({ "name": "document_id", "dtype": "String" })
    );
}

#[test]
fn an_edit_answers_with_the_edited_graph_and_a_refusal_with_why() {
    let workspace = sample();
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    let added = invoke(
        workspace,
        "edit_graph",
        json!({ "revision": revision, "edit": { "edit": "add", "kind": "transform", "follows": DOCUMENTS } }),
    )
    .expect("an answer");
    assert_eq!(added["graph"]["revision"], revision + 1);
    assert_eq!(added["kind"], "edited");
    // The host mints the new node's id.
    let id = added["added"].as_str().expect("the id of the node added");
    assert!(![DOCUMENTS, SLA, NAMES, CALENDAR, PARAMETERS, NODE, OUTPUT].contains(&id));
    assert_eq!(node(&added["graph"], id)["name"], "Transform");
    assert_eq!(
        node(&added["graph"], id)["slots"][0]["from"],
        json!({ "kind": "table", "node": DOCUMENTS })
    );
    let workspace = sample();
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    let refused = invoke(
        workspace,
        "edit_graph",
        json!({ "revision": revision, "edit": {
            "edit": "connect", "node": DOCUMENTS, "slot": { "kind": "table" },
            "from": { "kind": "table", "node": NODE },
        } }),
    )
    .expect("an answer");
    assert_eq!(refused["kind"], "refused");
    assert_eq!(refused["revision"], revision);
}

#[test]
fn an_edit_against_another_revision_is_stale_and_an_id_that_is_not_one_is_unknown() {
    let stale = invoke(
        sample(),
        "edit_graph",
        json!({ "revision": 99_999, "edit": { "edit": "remove", "node": DOCUMENTS } }),
    )
    .expect_err("a rejection");
    assert_eq!(stale["kind"], "stale");
    let workspace = sample();
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    let unknown = invoke(
        workspace,
        "edit_graph",
        json!({ "revision": revision, "edit": { "edit": "remove", "node": "Not An Id" } }),
    )
    .expect_err("a rejection");
    assert_eq!(unknown["kind"], "unknownName");
}

#[test]
fn setting_the_bounds_of_a_box_moves_the_layout_on_and_leaves_the_graph_where_it_was() {
    let workspace = sample();
    let before = graph_view(&workspace).expect("the local graph view");
    let answered = super::set_bounds_view(
        &workspace,
        before.layout_revision,
        NODE,
        super::BoundsView {
            x: 40,
            y: -20,
            width: Some(320),
            height: Some(400),
        },
    )
    .expect("the bounds set");
    let after = graph_view(&workspace).expect("the local graph view");
    assert_eq!(answered.layout_revision, before.layout_revision + 1);
    assert_eq!(after.revision, before.revision);
    let graph = serde_json::to_value(&after).expect("a view");
    assert_eq!(
        node(&graph, NODE)["bounds"],
        json!({ "x": 40, "y": -20, "width": 320, "height": 400 })
    );
    let stale = invoke(
        sample(),
        "set_node_bounds",
        json!({ "revision": 99_999, "node": NODE, "bounds": { "x": 0, "y": 0, "width": null, "height": null } }),
    )
    .expect_err("a rejection");
    assert_eq!(stale["kind"], "stale");
}

#[test]
fn the_snapshot_is_what_the_command_returns() {
    let graph = without_folders(
        serde_json::to_value(graph_view(&sample()).expect("the local graph view")).expect("a view"),
    );
    crate::snapshot::check(&crate::snapshot::GRAPH, "graph.json", &graph);
}

#[test]
fn a_transform_with_nothing_to_start_from_says_so_and_a_stale_edit_on_it_is_stale() {
    let workspace = sample();
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    let request: super::GraphEditRequest = serde_json::from_value(
        json!({ "edit": "add", "kind": "transform", "follows": null, "name": "Loose" }),
    )
    .expect("a request");
    let super::GraphEditAnswerView::Edited {
        added: Some(loose), ..
    } = super::edit_graph_view(&workspace, revision, &request).expect("an answer")
    else {
        panic!("the transform was not added");
    };
    let state = crate::document::document_state_view(&workspace, &loose).expect_err("no state");
    let state = serde_json::to_value(&state).expect("a view");
    assert_eq!(state["kind"], "failed");
    assert!(
        state["message"].as_str().is_some_and(|message| {
            message.contains("the steps cannot run")
                && message.contains("the table the steps start from is not connected")
        }),
        "{state}"
    );
    // The document starts at revision 0, so an edit made against another is stale before the
    // missing table is mentioned.
    let edit: crate::document::EditRequest = serde_json::from_value(
        json!({ "kind": "removeStep", "step": { "stepIndex": 0, "stepId": "sort", "path": [] } }),
    )
    .expect("a request");
    let stale = crate::document::edit_view(&workspace, &loose, 7, std::slice::from_ref(&edit))
        .expect_err("stale");
    assert_eq!(
        serde_json::to_value(&stale).expect("a view")["kind"],
        "stale"
    );
}

#[test]
fn a_size_needs_both_its_width_and_its_height() {
    let workspace = sample();
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .layout_revision;
    let half = super::BoundsView {
        x: 0,
        y: 0,
        width: Some(300),
        height: None,
    };
    assert!(super::set_bounds_view(&workspace, revision, NODE, half).is_err());
    assert_eq!(
        graph_view(&workspace)
            .expect("the local graph view")
            .layout_revision,
        revision
    );
}

/// Runs git in `repository` and gives what it printed.
pub(crate) fn git(repository: &std::path::Path, arguments: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(arguments)
        .output()
        .expect("git runs; this test checks the workspace with git and needs it on the path");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("text")
}

fn interrupted_graph_work() -> dageist_engine_contract::EngineError {
    let request =
        dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(60));
    request.cancel();
    request.check().expect_err("cancelled")
}

#[test]
fn an_engine_failure_during_a_graph_edit_leaves_the_session_and_commit_retryable() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let kept = folder.join("workspace");
    let before = workspace.snapshot();
    let head = git(&kept, &["rev-parse", "HEAD"]);
    let request =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Prepared name" }))
            .expect("a request");
    let revision = before.graph_revision();
    let error = super::edit_graph_view_with(&workspace, revision, &request, |candidate| {
        assert_eq!(candidate.graph_revision(), revision + 1);
        assert_eq!(
            candidate
                .graph()
                .node(&starting_transform())
                .unwrap()
                .name()
                .as_str(),
            "Prepared name"
        );
        Err(interrupted_graph_work())
    })
    .expect_err("the engine could not work out the edit");
    assert_eq!(serde_json::to_value(error).unwrap()["kind"], "failed");
    assert_eq!(workspace.lock().graph_revision(), revision);
    assert_eq!(workspace.lock().saved(), before.saved());
    assert_eq!(git(&kept, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&kept, &["status", "--porcelain"]), "");

    let answer = super::edit_graph_view(&workspace, revision, &request).expect("retry");
    let super::GraphEditAnswerView::Edited { graph, .. } = answer else {
        panic!("the edit was accepted on retry");
    };
    assert_eq!(graph.revision, revision + 1);
    assert_eq!(
        git(&kept, &["log", "--format=%s"]),
        "Rename Document timing to Prepared name\nMake the workspace\n",
    );
    workspace.close().expect("closed");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_worker_exit_during_a_graph_edit_reports_the_stop_and_keeps_the_workspace() {
    use dageist_engine_client::WorkerFailure;
    use dageist_engine_contract::wire::{Epoch, RequestId};

    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let kept = folder.join("workspace");
    let before = workspace.snapshot();
    let revision = before.graph_revision();
    let head = git(&kept, &["rev-parse", "HEAD"]);
    let request = serde_json::from_value(json!({
        "edit": "rename", "node": NODE, "name": "Prepared name"
    }))
    .unwrap();
    let error = super::edit_graph_view_with(&workspace, revision, &request, |candidate| {
        assert_eq!(candidate.graph_revision(), revision + 1);
        let cause = WorkerFailure::Correlated {
            epoch: Epoch::new(1).unwrap(),
            request: RequestId::new(1),
            cause: std::sync::Arc::new(WorkerFailure::Exited {
                status: None,
                stderr: Vec::new(),
            }),
        };
        Err(dageist_engine_contract::EngineError::stopped(
            "engine subprocess",
            std::sync::Arc::new(cause),
        ))
    })
    .unwrap_err();

    let after = workspace.snapshot();
    assert_eq!(after.saved(), before.saved());
    assert_eq!(after.graph_revision(), revision);
    assert_eq!(after.layout_revision(), before.layout_revision());
    let transform = starting_transform();
    assert_eq!(
        after.document(&transform).unwrap().1,
        before.document(&transform).unwrap().1,
    );
    assert_eq!(git(&kept, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&kept, &["status", "--porcelain"]), "");
    workspace.close().unwrap();
    std::fs::remove_dir_all(folder).unwrap();

    assert_eq!(
        serde_json::to_value(error).unwrap()["kind"],
        "engineStopped"
    );
}

#[test]
fn a_graph_edit_keeps_separate_layout_and_document_edits_made_while_it_is_worked_out() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let kept = folder.join("workspace");
    let before = workspace.snapshot();
    let revision = before.graph_revision();
    let node = starting_transform();
    let document_revision = before.document(&node).expect("the document").1;
    let rename =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Rebased graph" }))
            .expect("a request");
    let remove = serde_json::from_value(json!({
        "kind": "removeStep",
        "step": { "stepIndex": 0, "stepId": "sort", "path": [] },
    }))
    .expect("a request");
    let attempts = std::cell::Cell::new(0);
    let answer = super::edit_graph_view_with(&workspace, revision, &rename, |candidate| {
        let attempt = attempts.get();
        attempts.set(attempt + 1);
        match attempt {
            0 => {
                super::set_bounds_view(
                    &workspace,
                    before.layout_revision(),
                    NODE,
                    super::BoundsView {
                        x: 41,
                        y: -21,
                        width: None,
                        height: None,
                    },
                )
                .expect("the bounds set during preparation");
            }
            1 => {
                crate::document::edit_view(
                    &workspace,
                    NODE,
                    document_revision,
                    std::slice::from_ref(&remove),
                )
                .expect("edited during preparation");
            }
            _ => {}
        }
        candidate
            .work_out_cached(
                dageist_engine_contract::EngineContext::new(
                    workspace.engine(),
                    &dageist_engine_contract::RequestContext::within(
                        std::time::Duration::from_secs(60),
                    ),
                ),
                &dageist::WorkedCache::default(),
            )
            .map(|(workings, _)| workings)
    })
    .expect("the independent edits keep their own revisions");
    let super::GraphEditAnswerView::Edited { graph, .. } = answer else {
        panic!("the graph edit was accepted");
    };
    assert_eq!(attempts.get(), 3);
    assert_eq!(graph.revision, revision + 1);
    assert_eq!(graph.layout_revision, before.layout_revision() + 1);
    let session = workspace.snapshot();
    assert_eq!(
        session.document(&node).expect("the document").1,
        document_revision + 1
    );
    assert_eq!(
        git(&kept, &["log", "--format=%s"]),
        "Rename Document timing to Rebased graph\nChange the steps of Document timing\nMove Document timing\nMake the workspace\n",
    );
    workspace.close().expect("closed");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn every_edit_the_host_makes_is_saved_as_a_commit_and_the_workspace_opens_as_it_was() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let kept = folder.join("workspace");
    let subjects = || git(&kept, &["log", "--format=%s"]);
    assert_eq!(subjects(), "Make the workspace\n");
    let rename: super::GraphEditRequest =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Step timing" }))
            .expect("a request");
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    super::edit_graph_view(&workspace, revision, &rename).expect("renamed");
    let layout = graph_view(&workspace)
        .expect("the local graph view")
        .layout_revision;
    let bounds = super::BoundsView {
        x: 40,
        y: -20,
        width: None,
        height: None,
    };
    super::set_bounds_view(&workspace, layout, NODE, bounds).expect("the bounds set");
    // A refused edit makes no commit.
    let refused: super::GraphEditRequest =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Documents" }))
            .expect("a request");
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    super::edit_graph_view(&workspace, revision, &refused).expect("an answer");
    // An edit of the steps is saved, and one against another revision of them is not.
    let remove: crate::document::EditRequest = serde_json::from_value(json!({
        "kind": "removeStep",
        "step": { "stepIndex": 0, "stepId": "sort", "path": [] },
    }))
    .expect("a request");
    crate::document::edit_view(&workspace, NODE, 7, std::slice::from_ref(&remove))
        .expect_err("stale");
    crate::document::edit_view(&workspace, NODE, 1, std::slice::from_ref(&remove))
        .expect("removed");
    assert_eq!(
        subjects(),
        "Change the steps of Step timing\nMove Step timing\n\
         Rename Document timing to Step timing\nMake the workspace\n"
    );
    let steps =
        std::fs::read_to_string(kept.join(format!("nodes/{NODE}/steps.json"))).expect("the steps");
    assert!(!steps.contains("\"sort\""), "{steps}");
    assert_eq!(
        git(&kept, &["log", "-1", "--format=%an <%ae>"]).trim(),
        "dageist <workspace@dageist.invalid>"
    );
    assert_eq!(git(&kept, &["status", "--porcelain"]), "");
    let held = workspace.lock().saved();
    workspace.close().expect("closed");
    // A closed workspace refuses a graph edit before it can commit.
    let late: super::GraphEditRequest =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Late" }))
            .expect("a request");
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    super::edit_graph_view(&workspace, revision, &late).expect_err("not saved");
    assert_eq!(
        workspace
            .lock()
            .graph()
            .node(&starting_transform())
            .expect("the transform")
            .name()
            .as_str(),
        "Step timing"
    );
    let (_, saved) = dageist::workspace::Workspace::open(
        &kept,
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("opens");
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(saved, held);
}

struct SaveFailureFolder(PathBuf);

impl Drop for SaveFailureFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn blocked_mirror_file(kept: &Path, leaf: &str) -> PathBuf {
    let path = kept.join("nodes").join(NODE).join(leaf);
    std::fs::remove_file(&path).expect("remove the checkout copy");
    std::fs::create_dir(&path).expect("a directory occupies the file path");
    path
}

fn remove_first_step() -> crate::document::EditRequest {
    serde_json::from_value(json!({
        "kind": "removeStep",
        "step": { "stepIndex": 0, "stepId": "sort", "path": [] },
    }))
    .expect("a request to remove the first step")
}

fn reopen_after_save_failure(workspace: &Workspace, kept: &Path) -> dageist::workspace::Saved {
    let held = workspace.lock().saved();
    workspace.close().expect("close the repaired workspace");
    let (_, saved) = dageist::workspace::Workspace::open(
        kept,
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("reopen the latest commit");
    assert_eq!(saved, held);
    assert_eq!(git(kept, &["status", "--porcelain"]), "");
    saved
}

#[test]
fn a_document_edit_committed_before_checkout_failure_survives_the_next_save() {
    let folder = SaveFailureFolder(folder());
    let workspace = kept_corpus(&folder.0, 1);
    let kept = folder.0.join("workspace");
    let before_head = git(&kept, &["rev-parse", "HEAD"]);
    let path = blocked_mirror_file(&kept, "steps.json");
    let error = crate::document::edit_view(&workspace, NODE, 1, &[remove_first_step()])
        .expect_err("the steps cannot be written to the checkout");
    assert!(
        serde_json::to_value(error).unwrap()["message"]
            .as_str()
            .unwrap()
            .contains("steps.json")
    );
    assert_ne!(git(&kept, &["rev-parse", "HEAD"]), before_head);
    let saved_steps = git(&kept, &["show", &format!("HEAD:nodes/{NODE}/steps.json")]);
    let expected =
        Document::read(&saved_steps, TimeZonePolicy::Validate).expect("the committed document");
    assert!(
        expected
            .steps()
            .iter()
            .all(|step| step.id().as_str() != "sort")
    );
    std::fs::remove_dir(&path).expect("remove the checkout obstruction");
    let node = starting_transform();
    assert_eq!(workspace.lock().document(&node), Some((&expected, 2)));

    let rename: super::GraphEditRequest = serde_json::from_value(json!({
        "edit": "rename", "node": DOCUMENTS, "name": "Records",
    }))
    .expect("an unrelated edit");
    let graph_revision = workspace.lock().graph_revision();
    super::edit_graph_view(&workspace, graph_revision, &rename).expect("save the unrelated edit");
    assert_eq!(std::fs::read_to_string(path).unwrap(), saved_steps);
    let reopened = reopen_after_save_failure(&workspace, &kept);
    assert_eq!(
        Document::read(&reopened.documents[&node], TimeZonePolicy::Validate).unwrap(),
        expected
    );
}

#[test]
fn a_graph_edit_committed_before_checkout_failure_survives_the_next_save() {
    let folder = SaveFailureFolder(folder());
    let workspace = kept_corpus(&folder.0, 1);
    let kept = folder.0.join("workspace");
    let before_head = git(&kept, &["rev-parse", "HEAD"]);
    let path = blocked_mirror_file(&kept, "node.json");
    let rename: super::GraphEditRequest = serde_json::from_value(json!({
        "edit": "rename", "node": NODE, "name": "Step timing",
    }))
    .expect("an edit");
    let revision = workspace.lock().graph_revision();
    let error = super::edit_graph_view(&workspace, revision, &rename)
        .expect_err("the node cannot be written to the checkout");
    assert!(
        serde_json::to_value(error).unwrap()["message"]
            .as_str()
            .unwrap()
            .contains("node.json")
    );
    assert_ne!(git(&kept, &["rev-parse", "HEAD"]), before_head);
    let saved_node = git(&kept, &["show", &format!("HEAD:nodes/{NODE}/node.json")]);
    assert_eq!(
        serde_json::from_str::<Value>(&saved_node).unwrap()["name"],
        "Step timing"
    );
    std::fs::remove_dir(&path).expect("remove the checkout obstruction");
    let node = starting_transform();
    {
        let live = workspace.lock();
        assert_eq!(live.graph_revision(), revision + 1);
        assert_eq!(
            live.graph().node(&node).unwrap().name().as_str(),
            "Step timing"
        );
    }

    crate::document::edit_view(&workspace, NODE, 1, &[remove_first_step()])
        .expect("save an unrelated document edit");
    assert_eq!(std::fs::read_to_string(path).unwrap(), saved_node);
    let reopened = reopen_after_save_failure(&workspace, &kept);
    assert_eq!(
        reopened.graph.node(&node).unwrap().name().as_str(),
        "Step timing"
    );
}

/// Makes a workspace on disk in `folder` holding one transform whose steps hold a dtype in a time
/// zone outside the database, which only the bypass reads.
fn workspace_with_a_zone_outside_the_database(folder: &std::path::Path) -> NodeId {
    let zone = "Datetime(time_unit='us', time_zone='Not/AZone')";
    let json = json!({ "version": 1, "steps": [{
        "id": "literal",
        "call": { "entry": "LazyFrame.select", "arguments": { "exprs": { "list": [
            { "expression": { "root": {
                "entry": "polars.lit",
                "arguments": { "value": { "integer": 1 }, "dtype": { "dtype": zone } }
            }, "methods": [] } }
        ] } } }
    }] })
    .to_string();
    let document =
        Document::read(&json, TimeZonePolicy::Bypass).expect("the bypass keeps the zone");
    let mut session = Session::new(0);
    let id = NodeId::mint();
    session
        .edit_graph(
            0,
            &dageist_graph::Edit::Add {
                id: id.clone(),
                kind: dageist_graph::Kind::Transform,
                follows: None,
                name: None,
            },
        )
        .expect("at its revision")
        .expect("added");
    session
        .edit_document(&id, 0, |_| Ok::<_, ()>(document))
        .expect("the transform's document")
        .expect("set");
    dageist::workspace::Workspace::create(
        folder,
        &session.saved(),
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("made")
    .close()
    .expect("closed");
    id
}

#[test]
fn a_workspace_is_read_under_the_policy_the_engine_was_launched_under() {
    let folder = folder();
    let other = folder.join("other");
    let node = workspace_with_a_zone_outside_the_database(&other);
    let path = other.to_str().expect("a path");
    let data = folder.join("data");
    workspace_with_a_zone_outside_the_database(&crate::sample_workspace::sample_root(&data));
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        let engine = std::sync::Arc::new(crate::test_support::engine_under(policy));
        let workspace = Workspace::of(Session::new(0), engine.clone());
        let mut read = false;
        let opened = super::open_workspace_view_with(&workspace, path, |candidate| {
            read = true;
            let (steps, _) = candidate.document(&node).expect("the transform's steps");
            assert!(steps.write().contains("Not/AZone"));
            Err(interrupted_graph_work())
        });
        let error = opened.expect_err("the closure stops the open, or the steps are refused");
        match policy {
            // The steps are refused as the engine's validation refuses the zone, before the
            // workspace is worked out.
            TimeZonePolicy::Validate => {
                assert!(!read, "validation read the zone");
                let error = serde_json::to_value(error).unwrap();
                assert_eq!(error["kind"], "failed");
                assert!(
                    error["message"]
                        .as_str()
                        .is_some_and(|words| words.contains("Not/AZone")),
                    "{error}"
                );
            }
            // The bypass keeps the zone, so the steps are read and the work-out is reached.
            TimeZonePolicy::Bypass => assert!(read, "the bypass did not read the zone: {error:?}"),
        }
        workspace.close().expect("closed");

        // The sample the application starts on is read under the same policy.
        let sample = Workspace::sample(&data, 0, engine.clone());
        match policy {
            TimeZonePolicy::Validate => {
                let error = sample.expect_err("validation refuses the zone");
                assert!(
                    serde_json::to_value(error).unwrap()["message"]
                        .as_str()
                        .is_some_and(|words| words.contains("Not/AZone"))
                );
            }
            TimeZonePolicy::Bypass => sample
                .expect("the bypass keeps the zone")
                .close()
                .expect("closed"),
        }
        engine.shutdown().expect("the idle supervisor stops");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// Makes a workspace on disk in `folder` holding one source, `Elsewhere`.
pub(crate) fn other_workspace(folder: &std::path::Path) -> dageist_graph::NodeId {
    let mut session = dageist::Session::new(0);
    let id = dageist_graph::NodeId::mint();
    session
        .edit_graph(
            0,
            &dageist_graph::Edit::Add {
                id: id.clone(),
                kind: dageist_graph::Kind::Source,
                follows: None,
                name: Some(dageist_graph::Name::new("Elsewhere").expect("a name")),
            },
        )
        .expect("at its revision")
        .expect("added");
    dageist::workspace::Workspace::create(
        folder,
        &session.saved(),
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("made")
    .close()
    .expect("closed");
    id
}

#[test]
fn an_engine_failure_during_workspace_open_leaves_the_held_workspace_and_releases_the_candidate() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let kept = folder.join("workspace");
    let other = folder.join("other");
    let elsewhere = other_workspace(&other);
    let before = workspace.snapshot();
    let generation = workspace.preparations().generation();
    let kept_head = git(&kept, &["rev-parse", "HEAD"]);
    let other_head = git(&other, &["rev-parse", "HEAD"]);
    let path = other.to_str().expect("a path");
    let error = super::open_workspace_view_with(&workspace, path, |candidate| {
        assert!(candidate.graph().node(&elsewhere).is_some());
        Err(interrupted_graph_work())
    })
    .expect_err("the engine could not work out the workspace");
    assert_eq!(serde_json::to_value(error).unwrap()["kind"], "failed");
    assert!(workspace.holds(&kept));
    assert_eq!(workspace.preparations().generation(), generation);
    assert_eq!(workspace.lock().saved(), before.saved());
    assert_eq!(workspace.lock().graph_revision(), before.graph_revision());
    assert_eq!(git(&kept, &["rev-parse", "HEAD"]), kept_head);
    assert_eq!(git(&other, &["rev-parse", "HEAD"]), other_head);

    let opened = super::open_workspace_view(&workspace, path).expect("retry");
    assert!(workspace.holds(&other));
    assert_eq!(opened.nodes[0].id, elsewhere.to_string());
    assert_eq!(workspace.preparations().generation(), generation + 1);
    workspace.close().expect("closed");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn replacing_the_workspace_invalidates_a_graph_edit_even_at_the_same_graph_revision() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let kept = folder.join("workspace");
    let other = folder.join("other");
    let elsewhere = other_workspace(&other);
    let revision = workspace.lock().graph_revision();
    let rename =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Obsolete edit" }))
            .expect("a request");
    let error = super::edit_graph_view_with(&workspace, revision, &rename, |candidate| {
        let opened = workspace
            .open(&other, revision, |opened| {
                opened
                    .work_out_cached(
                        dageist_engine_contract::EngineContext::new(
                            workspace.engine(),
                            &dageist_engine_contract::RequestContext::within(
                                std::time::Duration::from_secs(60),
                            ),
                        ),
                        &dageist::WorkedCache::default(),
                    )
                    .map(|(workings, _)| workings)
            })
            .expect("replaced while preparing the edit");
        assert_eq!(opened.revision, revision);
        candidate
            .work_out_cached(
                dageist_engine_contract::EngineContext::new(
                    workspace.engine(),
                    &dageist_engine_contract::RequestContext::within(
                        std::time::Duration::from_secs(60),
                    ),
                ),
                &dageist::WorkedCache::default(),
            )
            .map(|(workings, _)| workings)
    })
    .expect_err("an edit cannot be installed in a different workspace");
    assert_eq!(serde_json::to_value(error).unwrap()["kind"], "stale");
    assert!(workspace.holds(&other));
    assert!(workspace.lock().graph().node(&elsewhere).is_some());
    assert_eq!(workspace.lock().graph_revision(), revision);
    assert_eq!(git(&kept, &["log", "--format=%s"]), "Make the workspace\n");
    assert_eq!(git(&other, &["log", "--format=%s"]), "Make the workspace\n");
    workspace.close().expect("closed");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_pending_open_coalesces_the_same_folder_and_leaves_other_folders_free_to_open() {
    use std::sync::mpsc::{self, TryRecvError};
    use std::time::Duration;

    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let slow = folder.join("slow");
    let fast = folder.join("fast");
    let slow_node = other_workspace(&slow);
    let fast_node = other_workspace(&fast);
    let generation = workspace.preparations().generation();
    let timeout = Duration::from_secs(10);

    std::thread::scope(|threads| {
        let workspace = &workspace;
        let slow = slow.as_path();
        let (preparing, prepared) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let first = threads.spawn(move || {
            workspace.open(slow, 10, |candidate| {
                preparing.send(()).unwrap();
                released.recv_timeout(timeout).expect("release the open");
                candidate
                    .work_out_cached(
                        dageist_engine_contract::EngineContext::new(
                            workspace.engine(),
                            &dageist_engine_contract::RequestContext::within(
                                std::time::Duration::from_secs(60),
                            ),
                        ),
                        &dageist::WorkedCache::default(),
                    )
                    .map(|(workings, _)| workings)
            })
        });
        prepared
            .recv_timeout(timeout)
            .expect("holding the candidate");
        let (attempting, attempted) = mpsc::channel();
        let (answered, answer) = mpsc::channel();
        let same = threads.spawn(move || {
            attempting.send(()).unwrap();
            let result = workspace.open(slow, 20, |candidate| {
                candidate
                    .work_out_cached(
                        dageist_engine_contract::EngineContext::new(
                            workspace.engine(),
                            &dageist_engine_contract::RequestContext::within(
                                std::time::Duration::from_secs(60),
                            ),
                        ),
                        &dageist::WorkedCache::default(),
                    )
                    .map(|(workings, _)| workings)
            });
            answered.send(result).unwrap();
        });
        attempted.recv_timeout(timeout).expect("second open begins");

        let (opened, other) = mpsc::channel();
        let fast = fast.as_path();
        let distinct = threads.spawn(move || {
            let result = workspace.open(fast, 30, |candidate| {
                candidate
                    .work_out_cached(
                        dageist_engine_contract::EngineContext::new(
                            workspace.engine(),
                            &dageist_engine_contract::RequestContext::within(
                                std::time::Duration::from_secs(60),
                            ),
                        ),
                        &dageist::WorkedCache::default(),
                    )
                    .map(|(workings, _)| workings)
            });
            opened.send(result).unwrap();
        });
        let fast_graph = other
            .recv_timeout(timeout)
            .expect("independent open")
            .unwrap();
        assert_eq!(fast_graph.nodes[0].id, fast_node.to_string());
        assert!(workspace.holds(fast));
        assert!(matches!(answer.try_recv(), Err(TryRecvError::Empty)));

        release.send(()).unwrap();
        let first = first.join().expect("first open ends").expect("open");
        let same_graph = answer.recv_timeout(timeout).expect("second open").unwrap();
        assert_eq!(first.nodes[0].id, slow_node.to_string());
        assert_eq!(first.revision, 10);
        assert_eq!(same_graph.revision, first.revision);
        assert_eq!(same_graph.nodes[0].id, first.nodes[0].id);
        assert!(workspace.holds(slow));
        assert_eq!(workspace.preparations().generation(), generation + 2);
        same.join().expect("second open ends");
        distinct.join().expect("independent open ends");
    });
    workspace.close().expect("closed");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn closing_while_an_open_is_being_worked_out_leaves_the_workspace_closed() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let other = folder.join("other");
    other_workspace(&other);
    let before = workspace.snapshot();
    let error = workspace
        .open(&other, 10, |candidate| {
            workspace.close().expect("close during graph work");
            candidate
                .work_out_cached(
                    dageist_engine_contract::EngineContext::new(
                        workspace.engine(),
                        &dageist_engine_contract::RequestContext::within(
                            std::time::Duration::from_secs(60),
                        ),
                    ),
                    &dageist::WorkedCache::default(),
                )
                .map(|(workings, _)| workings)
        })
        .expect_err("close is authoritative");
    let shown = serde_json::to_value(error).unwrap();
    assert_eq!(shown["kind"], "failed");
    assert_eq!(
        shown["message"],
        "the application is closing, so no workspace is opened"
    );
    assert_eq!(workspace.lock().saved(), before.saved());
    let (opened, _) = dageist::workspace::Workspace::open(
        &other,
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("the candidate lock was released");
    opened.close().expect("closed");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn closing_releases_queued_and_new_same_folder_opens_before_the_candidate_finishes() {
    use std::sync::mpsc;
    use std::time::Duration;

    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let candidate = folder.join("candidate");
    other_workspace(&candidate);
    let canonical = candidate.canonicalize().expect("a workspace folder");
    let timeout = Duration::from_secs(10);

    std::thread::scope(|threads| {
        let workspace = &workspace;
        let candidate = candidate.as_path();
        let (preparing, prepared) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let first = threads.spawn(move || {
            workspace.open(candidate, 10, |held| {
                preparing.send(()).unwrap();
                released.recv().expect("release the candidate");
                held.work_out_cached(
                    dageist_engine_contract::EngineContext::new(
                        workspace.engine(),
                        &dageist_engine_contract::RequestContext::within(
                            std::time::Duration::from_secs(60),
                        ),
                    ),
                    &dageist::WorkedCache::default(),
                )
                .map(|(workings, _)| workings)
            })
        });
        prepared.recv_timeout(timeout).expect("candidate is held");

        let (waiting, waited) = mpsc::channel();
        let (queued_answer, queued) = mpsc::channel();
        let waiter = threads.spawn(move || {
            let admitted = workspace.begin_open(canonical, || waiting.send(()).unwrap());
            queued_answer.send(admitted.is_none()).unwrap();
        });
        waited
            .recv_timeout(timeout)
            .expect("same-folder open is queued");

        workspace
            .close()
            .expect("close does not wait for the candidate");
        let (new_answer, new) = mpsc::channel();
        let later = threads.spawn(move || {
            let answer = workspace.open(candidate, 20, |_| panic!("closed workspace worked out"));
            new_answer.send(answer).unwrap();
        });
        let queued_result = queued.recv_timeout(timeout);
        let new_result = new.recv_timeout(timeout);
        release.send(()).unwrap();

        assert!(queued_result.expect("close wakes the queued open"));
        let closing_message = "the application is closing, so no workspace is opened";
        let refused = new_result
            .expect("a new open returns before the candidate")
            .expect_err("the workspace was closed");
        assert_eq!(
            serde_json::to_value(refused).unwrap()["message"],
            closing_message
        );
        let refused = first
            .join()
            .unwrap()
            .expect_err("the candidate cannot publish");
        assert_eq!(
            serde_json::to_value(refused).unwrap()["message"],
            closing_message
        );
        waiter.join().unwrap();
        later.join().unwrap();
    });
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn opening_a_workspace_holds_its_graph_saves_edits_to_it_and_packs_the_one_let_go() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let first = folder.join("workspace");
    let other = folder.join("other");
    let elsewhere = other_workspace(&other);
    let before = graph_view(&workspace).expect("the local graph view");

    let opened =
        super::open_workspace_view(&workspace, other.to_str().expect("a path")).expect("opened");
    let nodes: Vec<(String, String)> = serde_json::to_value(&opened).expect("a view")["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .map(|node| {
            (
                node["id"].as_str().expect("an id").to_owned(),
                node["name"].as_str().expect("a name").to_owned(),
            )
        })
        .collect();
    assert_eq!(nodes, [(elsewhere.to_string(), "Elsewhere".to_owned())]);
    // A view of the workspace let go is stale against the one opened.
    assert_ne!(opened.revision, before.revision);
    let stale: super::GraphEditRequest =
        serde_json::from_value(json!({ "edit": "remove", "node": NODE })).expect("a request");
    let refused = super::edit_graph_view(&workspace, before.revision, &stale).expect_err("stale");
    assert_eq!(
        serde_json::to_value(&refused).expect("a view")["kind"],
        "stale"
    );

    let rename: super::GraphEditRequest = serde_json::from_value(
        json!({ "edit": "rename", "node": elsewhere.to_string(), "name": "Here" }),
    )
    .expect("a request");
    super::edit_graph_view(&workspace, opened.revision, &rename).expect("renamed");
    assert_eq!(
        git(&other, &["log", "--format=%s"]),
        "Rename Elsewhere to Here\nMake the workspace\n"
    );
    // The workspace let go took no edit, and was packed whole as it was closed.
    assert_eq!(git(&first, &["log", "--format=%s"]), "Make the workspace\n");
    let counted = git(&first, &["count-objects", "-v"]);
    assert!(counted.contains("count: 0\n"), "{counted}");
    assert!(counted.contains("packs: 1\n"), "{counted}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn no_workspace_is_opened_once_the_one_held_is_closed() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let other = folder.join("other");
    other_workspace(&other);
    workspace.close().expect("closed");
    let refused = super::open_workspace_view(&workspace, other.to_str().expect("a path"))
        .expect_err("closing");
    assert!(
        serde_json::to_value(&refused).expect("a view")["message"]
            .as_str()
            .is_some_and(|message| message.contains("closing")),
        "{refused:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_folder_that_holds_no_workspace_is_not_opened_and_leaves_the_one_held() {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let empty = folder.join("empty");
    std::fs::create_dir_all(&empty).expect("a folder");
    let before = serde_json::to_value(graph_view(&workspace).expect("the local graph view"))
        .expect("a view");
    super::open_workspace_view(&workspace, empty.to_str().expect("a path"))
        .expect_err("no workspace");
    assert_eq!(
        serde_json::to_value(graph_view(&workspace).expect("the local graph view"))
            .expect("a view"),
        before
    );
    // The workspace held still takes edits.
    let rename: super::GraphEditRequest =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Still here" }))
            .expect("a request");
    let revision = graph_view(&workspace)
        .expect("the local graph view")
        .revision;
    super::edit_graph_view(&workspace, revision, &rename).expect("renamed");
    assert_eq!(
        git(&folder.join("workspace"), &["log", "-1", "--format=%s"]).trim(),
        "Rename Document timing to Still here"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// The names of the nodes of `view`, in its order.
fn names(view: &Value) -> Vec<String> {
    view["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .map(|node| node["name"].as_str().expect("a name").to_owned())
        .collect()
}

#[test]
fn the_application_starts_on_the_sample_workspace_and_keeps_it_from_one_start_to_the_next() {
    let data = folder();
    let first = Workspace::sample(&data, 0, crate::test_support::fixture_engine().clone())
        .expect("the sample");
    let root = data.join("samples").join("orders");
    let view =
        serde_json::to_value(graph_view(&first).expect("the local graph view")).expect("a view");
    let mut shown = names(&view);
    shown.sort();
    assert_eq!(
        shown,
        [
            "Categories",
            "Category names",
            "Customer lines",
            "Customers",
            "Order lines",
            "Orders",
            "Parameters",
            "Products",
            "Region summary",
            "Region summary output",
        ]
    );
    for node in view["nodes"].as_array().expect("nodes") {
        if node["kind"] != "output" {
            assert_eq!(node["problems"], json!([]), "{}", node["name"]);
        }
    }
    // The data was unpacked beside the graph, where git does not see it.
    for file in [
        "orders.parquet",
        "products.parquet",
        "customers.csv",
        "categories.csv",
    ] {
        assert!(root.join("data").join(file).is_file(), "{file}");
    }
    assert_eq!(git(&root, &["log", "--format=%s"]), "Make the workspace\n");
    assert_eq!(git(&root, &["status", "--porcelain"]), "");

    let summary = view["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|node| node["name"] == "Region summary")
        .expect("the summary")["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let rename: super::GraphEditRequest = serde_json::from_value(
        json!({ "edit": "rename", "node": summary, "name": "Totals by region" }),
    )
    .expect("a request");
    super::edit_graph_view(
        &first,
        graph_view(&first).expect("the local graph view").revision,
        &rename,
    )
    .expect("renamed");
    first.close().expect("closed");

    // The next start opens the sample as it was left, and makes no new one.
    let second = Workspace::sample(&data, 1, crate::test_support::fixture_engine().clone())
        .expect("the sample again");
    let again = names(
        &serde_json::to_value(graph_view(&second).expect("the local graph view")).expect("a view"),
    );
    assert!(again.contains(&"Totals by region".to_owned()), "{again:?}");
    assert_eq!(
        git(&root, &["log", "--format=%s"]),
        "Rename Region summary to Totals by region\nMake the workspace\n"
    );
    second.close().expect("closed");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_copy_of_a_workspace_folder_is_edited_and_the_folder_stays_as_it_was() {
    let data = folder();
    let files = data.join("files");
    let made = |copy: &str, revision| {
        Workspace::copied(
            &files,
            &data.join(copy),
            revision,
            crate::test_support::fixture_engine().clone(),
        )
    };
    // The folder holds a workspace's files and no history, as a sample in the repository does.
    std::fs::create_dir_all(files.join("nodes").join(NODE)).expect("a folder");
    for (file, text) in [
        ("workspace.json", "{\n  \"version\": 1\n}\n"),
        ("layout.json", "{}\n"),
        (
            &*format!("nodes/{NODE}/node.json"),
            "{\n  \"kind\": \"parameters\",\n  \"name\": \"Limits\",\n  \"values\": {}\n}\n",
        ),
    ] {
        std::fs::write(files.join(file), text).expect("written");
    }
    let before = std::fs::read(files.join("nodes").join(NODE).join("node.json")).expect("read");

    let first = made("first", 5).expect("a copy");
    let rename: super::GraphEditRequest =
        serde_json::from_value(json!({ "edit": "rename", "node": NODE, "name": "Edited" }))
            .expect("a request");
    super::edit_graph_view(&first, 5, &rename).expect("renamed");

    let after = std::fs::read(files.join("nodes").join(NODE).join("node.json")).expect("read");
    assert_eq!(after, before);
    let mut held: Vec<_> = std::fs::read_dir(&files)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    held.sort();
    assert_eq!(held, ["layout.json", "nodes", "workspace.json"]);

    // The next copy begins from the folder again, beside the one that is still held.
    let second = made("second", 9).expect("another copy");
    let shown = |workspace: &Workspace| {
        names(&serde_json::to_value(graph_view(workspace).expect("the graph")).expect("a view"))
    };
    assert_eq!(shown(&first), ["Edited"]);
    assert_eq!(shown(&second), ["Limits"]);
    first.close().expect("closed");
    second.close().expect("closed");
    Workspace::copied(
        &data.join("missing"),
        &data.join("none"),
        0,
        crate::test_support::fixture_engine().clone(),
    )
    .expect_err("no such folder");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_relative_path_of_a_reader_is_read_inside_the_folder_of_the_workspace_that_is_open() {
    let data = folder();
    let files = data.join("files");
    std::fs::create_dir_all(files.join("nodes").join(NODE)).expect("a folder");
    std::fs::create_dir_all(files.join("data")).expect("a folder");
    let reader = json!({
        "version": 1,
        "start": { "reader": { "id": "scan_parquet", "call": {
            "entry": "polars.scan_parquet",
            "arguments": { "source": { "path": "data/orders.parquet" } },
        } } },
        "steps": [],
    });
    for (file, text) in [
        ("workspace.json", "{\n  \"version\": 1\n}\n".to_owned()),
        ("layout.json", "{}\n".to_owned()),
        (
            &*format!("nodes/{NODE}/node.json"),
            "{\n  \"kind\": \"transform\",\n  \"name\": \"Orders\",\n  \"table\": null,\n  \"inputs\": {}\n}\n".to_owned(),
        ),
        (
            &*format!("nodes/{NODE}/steps.json"),
            format!("{reader:#}\n"),
        ),
    ] {
        std::fs::write(files.join(file), text).expect("written");
    }
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/orders.parquet"),
        files.join("data").join("orders.parquet"),
    )
    .expect("copied");
    let made = |copy: &str| {
        Workspace::copied(
            &files,
            &data.join(copy),
            1,
            crate::test_support::fixture_engine().clone(),
        )
        .expect("a copy")
    };
    let first = made("first");
    let other = made("other");
    other.close().expect("closed");
    // Each copy holds the files of `data` itself, so the folder it was made from is not read.
    std::fs::remove_dir_all(files.join("data")).expect("removed");
    let shown = |graph: super::GraphView| {
        let graph = serde_json::to_value(graph).expect("a view");
        let node = graph["nodes"][0].clone();
        (node["problems"].clone(), node["columns"][0]["name"].clone())
    };
    let read = (json!([]), json!("order_id"));
    assert_eq!(shown(graph_view(&first).expect("the graph")), read);

    // The other copy is opened in its place, and its path is read inside its own folder.
    std::fs::remove_dir_all(data.join("first").join("data")).expect("removed");
    let opened = first
        .open(&data.join("other"), 9, |session| {
            session
                .work_out_cached(
                    dageist_engine_contract::EngineContext::new(
                        first.engine(),
                        &dageist_engine_contract::RequestContext::within(
                            std::time::Duration::from_secs(60),
                        ),
                    ),
                    &dageist::WorkedCache::default(),
                )
                .map(|(workings, _)| workings)
        })
        .expect("opened");
    assert_eq!(shown(opened), read);
    first.close().expect("closed");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_sample_folder_with_files_but_no_workspace_is_not_overwritten() {
    let data = folder();
    let root = data.join("samples").join("orders");
    std::fs::create_dir_all(&root).expect("a folder");
    std::fs::write(root.join("notes.txt"), b"mine").expect("written");
    Workspace::sample(&data, 0, crate::test_support::fixture_engine().clone())
        .expect_err("not a workspace");
    assert_eq!(
        std::fs::read(root.join("notes.txt")).expect("kept"),
        b"mine"
    );
    let left: Vec<_> = std::fs::read_dir(data.join("samples"))
        .expect("the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(left, ["orders"], "the files unpacked beside it are removed");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn two_starts_that_unpack_the_sample_at_once_leave_one_whole_sample() {
    let data = folder();
    let root = crate::sample_workspace::sample_root(&data);
    // An empty folder at the sample's destination is no sample.
    std::fs::create_dir_all(&root).expect("a folder");
    let ready = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let starts: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    ready.wait();
                    crate::sample_workspace::unpack(&root)
                })
            })
            .collect();
        for root in starts {
            root.join().expect("the start ends").expect("unpacked");
        }
    });
    let sample = Workspace::sample(&data, 0, crate::test_support::fixture_engine().clone())
        .expect("the sample opens");
    assert_eq!(git(&root, &["log", "--format=%s"]), "Make the workspace\n");
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
    let left: Vec<_> = std::fs::read_dir(data.join("samples"))
        .expect("the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(left, ["orders"], "what each start unpacked into is removed");
    drop(sample);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_second_host_on_the_sample_is_refused_while_the_first_holds_it() {
    let data = folder();
    let first = Workspace::sample(&data, 0, crate::test_support::fixture_engine().clone())
        .expect("the sample");
    let refused = Workspace::sample(&data, 1, crate::test_support::fixture_engine().clone())
        .expect_err("held");
    let message = serde_json::to_value(&refused).expect("a view")["message"]
        .as_str()
        .expect("a message")
        .to_owned();
    assert!(message.contains("open in another dageist"), "{message}");
    // Opening the workspace held, in the host that holds it, keeps it as it is.
    let root = crate::sample_workspace::sample_root(&data);
    let before = graph_view(&first).expect("the local graph view").revision;
    let same = first
        .open(&root, 99, |held| {
            held.work_out_cached(
                dageist_engine_contract::EngineContext::new(
                    first.engine(),
                    &dageist_engine_contract::RequestContext::within(
                        std::time::Duration::from_secs(60),
                    ),
                ),
                &dageist::WorkedCache::default(),
            )
            .map(|(workings, _)| workings)
        })
        .expect("the same workspace");
    assert_eq!(same.revision, before);
    assert_eq!(
        graph_view(&first).expect("the local graph view").revision,
        before
    );
    first.close().expect("closed");
    Workspace::sample(&data, 2, crate::test_support::fixture_engine().clone())
        .expect("the sample once it is closed");
    let _ = std::fs::remove_dir_all(&data);
}

#[cfg(any(unix, windows))]
#[test]
fn what_a_start_that_stopped_left_beside_the_sample_is_removed_once_it_is_old() {
    let data = folder();
    let samples = data.join("samples");
    let left = samples.join(".unpacking-files-1-1");
    let recent = samples.join(".unpacking-files-2-2");
    for folder in [&left, &recent] {
        std::fs::create_dir_all(folder).expect("a folder");
    }
    // A folder's age is its last change: the one left was changed two hours ago.
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 60 * 60);
    let mut options = std::fs::File::options();
    #[cfg(unix)]
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;

        // Win32 requires backup semantics to open a directory and write-attributes access
        // to change its timestamps.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x0000_0100;
        options
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    options
        .open(&left)
        .expect("the folder")
        .set_modified(two_hours_ago)
        .expect("aged");
    crate::sample_workspace::unpack(&crate::sample_workspace::sample_root(&data))
        .expect("the sample");
    assert!(!left.exists(), "the old folder is removed");
    assert!(recent.exists(), "a recent one may be another start's");
    let _ = std::fs::remove_dir_all(&data);
}
