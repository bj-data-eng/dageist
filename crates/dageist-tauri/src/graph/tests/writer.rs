//! Nothing in the application writes a file for the writer of a query: the opening of a
//! workspace, an edit, a report, a preview and an offer each leave its path without one.

use std::path::{Path, PathBuf};

use dageist::Session;
use dageist_editor::document::Writer;
use dageist_engine_contract::{Call, NamedArgument, StepId, Value as Argument};
use serde_json::json;

use super::{NODE, folder, kept_corpus, starting_transform};
use crate::graph::workspace::Workspace;
use crate::node::tests::invoke_on;

/// A writer of `path`, with `mkdir`, so that a run would make its folder.
fn writer(path: &str) -> Writer {
    Writer::new(
        StepId::new("sink_parquet").expect("an identifier"),
        Call::from_parts(
            "LazyFrame.sink_parquet",
            vec![
                NamedArgument::new("path", Argument::Path(path.to_owned())),
                NamedArgument::new("mkdir", Argument::Boolean(Some(true))),
            ],
        ),
    )
    .expect("a writer")
}

/// Every file and folder inside `folder`, at any depth.
fn inside(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(inside(&path));
        }
        found.push(path);
    }
    found
}

/// The workspace in `kept`, opened as the application opens it.
fn opened(kept: &Path) -> Workspace {
    let workspace = Workspace::of(
        Session::new(0),
        crate::test_support::fixture_engine().clone(),
    );
    crate::graph::open_workspace_view(&workspace, kept.to_str().expect("a UTF-8 path"))
        .expect("the workspace opens");
    workspace
}

#[test]
fn a_query_that_ends_in_a_writer_is_edited_reported_previewed_and_offered_and_writes_no_file() {
    // The writer writes into a folder of the workspace that does not exist, or to a path beside
    // the workspace. Each path is held while each action runs.
    for beside in [false, true] {
        leaves_no_file(beside);
    }
}

/// Saves a writer into the workspace of the corpus, of a path inside it or `beside` it, then
/// opens the workspace, edits it, reports, previews and offers, and asserts that the path has no
/// file and no folder.
fn leaves_no_file(beside: bool) {
    let folder = folder();
    let workspace = kept_corpus(&folder, 1);
    let kept = folder.join("workspace");
    let path = if beside {
        let beside = folder.join("beside/out.parquet");
        beside.to_str().expect("a UTF-8 path").to_owned()
    } else {
        "data/written/out.parquet".to_owned()
    };
    {
        let mut live = workspace.lock();
        let mut candidate = live.clone();
        let revision = candidate
            .document(&starting_transform())
            .expect("the transform")
            .1;
        candidate
            .edit_document(&starting_transform(), revision, |document| {
                document.with_writer(Some(writer(&path)))
            })
            .expect("at its revision")
            .expect("an identifier of its own");
        workspace
            .save_candidate(&mut live, candidate, "Set the writer")
            .expect("saved");
    }
    workspace.close().expect("closed");

    let workspace = opened(&kept);
    let state = crate::document::document_state_view(&workspace, NODE).expect("a report");
    let state = serde_json::to_value(state).expect("JSON");
    assert_eq!(state["document"]["writer"]["id"], "sink_parquet");
    let revision = state["revision"].as_u64().expect("a revision");
    let edit: crate::document::EditRequest = serde_json::from_value(json!({
        "kind": "removeStep",
        "step": { "stepIndex": 0, "stepId": "sort", "path": [] },
    }))
    .expect("a request");
    crate::document::edit_view(&workspace, NODE, revision, std::slice::from_ref(&edit))
        .expect("edited");
    let held = workspace.lock().clone();
    let (document, revision) = held.document(&starting_transform()).expect("the transform");
    assert!(
        document.writer().is_some(),
        "an edit of the steps keeps the writer"
    );
    let step = document.steps()[0].id().as_str().to_owned();
    let on = |workspace: &Workspace| {
        Workspace::of(
            workspace.lock().clone(),
            crate::test_support::fixture_engine().clone(),
        )
    };
    let rows = invoke_on(
        on(&workspace),
        "rows_after_step",
        json!({ "revision": revision, "step": step, "limit": 5 }),
    )
    .expect("a preview");
    assert!(rows["rows"].as_array().is_some_and(|rows| !rows.is_empty()));
    let positions =
        serde_json::from_value::<Vec<_>>(json!([{ "kind": "outer", "name": "select" }]))
            .expect("positions");
    let after = serde_json::from_value(json!({ "kind": "root" })).expect("an insertion point");
    let offers = crate::offers::offers_answer(&workspace, &positions, after).expect("offers");
    let offers = serde_json::to_value(offers).expect("JSON");
    assert!(
        offers["entries"]
            .as_array()
            .is_some_and(|entries| !entries.is_empty())
    );
    let entries = crate::offers::step_entries_view(&["timestamp".to_owned()], &[]);
    let entries = serde_json::to_value(entries).expect("JSON");
    assert!(
        entries["entries"].as_array().is_some_and(|entries| entries
            .iter()
            .all(|entry| entry["entry"] != "LazyFrame.sink_parquet")),
        "no list adds a writer as a step"
    );
    workspace.close().expect("closed");

    let found: Vec<PathBuf> = inside(&folder)
        .into_iter()
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str());
            matches!(name, Some("out.parquet" | "written" | "beside"))
        })
        .collect();
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(
        found,
        Vec::<PathBuf>::new(),
        "nothing is written or made: {path}"
    );
}
