//! A save that fails leaves the live document and the worked cache as they were.

use std::sync::Arc;

use dageist_engine_contract::RequestContext;

use super::{Fixture, set_steps};
use crate::document::{PreparedPublication, commit_edit};
use crate::graph::graph_view;
use crate::graph::tests::git;
use crate::graph::tests::recovery::{Operation, RecoveringEngine};
use crate::graph::workspace::Workspace;

#[test]
fn a_failed_save_leaves_the_live_document_and_worked_cache_unchanged() {
    let engine = Arc::new(RecoveringEngine::caching_frames());
    let fixture = Fixture::with_workspace(|session, source| {
        let kept = dageist::workspace::Workspace::create(
            &source.with_file_name("workspace"),
            &session.saved(),
            dageist::unsigned_author(),
            dageist::workspace::Options::default(),
        )
        .expect("the kept workspace");
        Workspace::kept(session, kept, engine.clone())
    });
    let workspace = &fixture.workspace;
    let store = fixture.source.with_file_name("workspace");
    let head = git(&store, &["rev-parse", "HEAD"]);
    let branch = git(&store, &["symbolic-ref", "HEAD"]);
    let lock = store.join(".git").join(format!("{}.lock", branch.trim()));
    std::fs::write(&lock, "").expect("hold the exact ref lock before committing");
    graph_view(workspace).expect("the saved graph is cached");
    assert_eq!(
        engine.take_operations(),
        [
            Operation::Scan(0),
            Operation::SchemaResolution(0),
            Operation::SchemaResolution(0)
        ],
    );
    let snapshot = workspace.worked_snapshot();
    let (before, revision) = snapshot.session.document(&fixture.ancestor).unwrap();
    let mut candidate = snapshot.session.clone();
    set_steps(&mut candidate, &fixture.ancestor, "LazyFrame.head");
    let edited = candidate.document(&fixture.ancestor).unwrap().0.clone();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = workspace.engine_context(&request);
    let (_, stage) = candidate
        .work_out_cached(context, &snapshot.cache)
        .expect("candidate is fully worked");
    assert_eq!(
        engine.take_operations(),
        [
            Operation::SchemaResolution(0),
            Operation::SchemaResolution(0)
        ]
    );

    let error = commit_edit(
        workspace,
        &fixture.ancestor,
        revision,
        &snapshot,
        edited,
        PreparedPublication {
            seed: None,
            worked: Some(stage),
        },
    )
    .expect_err("the held ref lock prevents the document save");
    assert!(
        serde_json::to_string(&error)
            .unwrap()
            .contains("committing")
    );
    std::fs::remove_file(lock).expect("release our ref lock");
    assert_eq!(git(&store, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        workspace.lock().document(&fixture.ancestor),
        Some((before, revision))
    );
    graph_view(workspace).expect("the previously saved graph still works");
    assert!(
        engine.take_operations().is_empty(),
        "the previous cache remains reusable"
    );
    candidate
        .work_out_cached(context, &snapshot.cache)
        .expect("inspect candidate keys without publishing");
    assert_eq!(
        engine.take_operations(),
        [
            Operation::SchemaResolution(0),
            Operation::SchemaResolution(0)
        ],
        "the failed save did not install either candidate plan",
    );
    let replacement = fixture.files.file("replacement.csv", "value\n4\n5\n");
    std::fs::rename(replacement, &fixture.source).expect("replace the same source path");
    graph_view(workspace).expect("the source replacement is discovered");
    assert_eq!(
        engine.take_operations(),
        [
            Operation::Scan(0),
            Operation::SchemaResolution(0),
            Operation::SchemaResolution(0)
        ],
    );
    let target_revision = snapshot.session.document(&fixture.target).unwrap().1;
    let rows = crate::node::rows_view(
        workspace,
        fixture.target.as_str(),
        target_revision,
        "step",
        5,
    )
    .expect("the same saved document previews the replaced source");
    assert_eq!(
        serde_json::to_value(rows).unwrap()["rows"],
        serde_json::json!([["4"], ["5"]])
    );
    assert_eq!(
        engine.take_operations(),
        [Operation::Collect(0), Operation::Preview(0)]
    );
    workspace.close().expect("the original workspace closes");
}
