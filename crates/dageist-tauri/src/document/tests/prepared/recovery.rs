//! Reads recover from an engine whose handle owner retired, through the host's own paths.

use std::path::PathBuf;
use std::sync::Arc;

use dageist::Session;
use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::RequestContext;
use serde_json::{Value, json};

use super::Fixture;
use crate::document::{PreparedRead, document_state_view, prepared_state};
use crate::graph::tests::git;
use crate::graph::tests::recovery::{
    Operation, RecoveringEngine, retired_worker_failure, saved_files,
};
use crate::graph::workspace::Workspace;
use crate::node::rows_view;

struct SavedFixture {
    fixture: Fixture,
    engine: Arc<RecoveringEngine>,
    retired_rows: Arc<WorkerFailure>,
    store: PathBuf,
    before: Session,
    head: String,
    bytes: Vec<(String, Vec<u8>)>,
}

impl SavedFixture {
    fn new() -> Self {
        let engine = Arc::new(RecoveringEngine::preparing_rows());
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
        let store = fixture.source.with_file_name("workspace");
        // Initialize the peer before the first key is read. Creating its spill directory must
        // not change any source-parent stamp between the test's publication checkpoints.
        let retired_rows = retired_worker_failure(fixture.source.parent().unwrap());
        Self {
            before: fixture.workspace.snapshot(),
            head: git(&store, &["rev-parse", "HEAD"]),
            bytes: saved_files(&store),
            fixture,
            engine,
            retired_rows,
            store,
        }
    }

    fn retire(&self) {
        self.engine.retire_rows(Arc::clone(&self.retired_rows));
    }

    fn retire_for_memory(&self) {
        self.engine
            .retire_rows_for_memory(Arc::clone(&self.retired_rows));
    }

    fn report(&self) -> Result<Value, crate::failure::ErrorView> {
        document_state_view(&self.fixture.workspace, self.fixture.target.as_str())
            .map(|view| serde_json::to_value(view).unwrap())
    }

    fn preview(&self) -> Result<Value, crate::failure::ErrorView> {
        let fixture = &self.fixture;
        rows_view(
            &fixture.workspace,
            fixture.target.as_str(),
            self.revision(),
            "step",
            5,
        )
        .map(|view| serde_json::to_value(view).unwrap())
    }

    fn revision(&self) -> u64 {
        self.before.document(&self.fixture.target).unwrap().1
    }

    fn assert_preserved(&self) {
        let current = self.fixture.workspace.snapshot();
        assert_eq!(current.saved(), self.before.saved());
        assert_eq!(current.graph_revision(), self.before.graph_revision());
        assert_eq!(current.layout_revision(), self.before.layout_revision());
        for node in [&self.fixture.ancestor, &self.fixture.target] {
            assert_eq!(current.document(node), self.before.document(node));
        }
        assert!(!self.bytes.is_empty());
        assert_eq!(git(&self.store, &["rev-parse", "HEAD"]), self.head);
        assert_eq!(git(&self.store, &["status", "--porcelain"]), "");
        assert_eq!(saved_files(&self.store), self.bytes);
    }

    fn assert_report(&self, report: &Value) {
        let columns = json!([{ "name": "value", "dtype": "Int64" }]);
        assert_eq!(report["revision"], self.revision());
        assert_eq!(report["run"]["source"], columns);
        let steps = report["run"]["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0]["id"], "step");
        assert_eq!(steps[0]["outcome"]["status"], "valid");
        assert_eq!(steps[0]["outcome"]["columns"], columns);
        assert_eq!(
            steps[0]["count"],
            json!({ "kind": "counted", "received": 3, "kept": 3, "first": [] }),
        );
    }

    fn assert_preview(preview: &Value) {
        assert_eq!(
            *preview,
            json!({
                "columns": [{ "name": "value", "dtype": "Int64" }],
                "rows": [["1"], ["2"], ["3"]],
            })
        );
    }
}

#[derive(Clone, Copy)]
enum FirstRead {
    Report,
    Preview,
}

fn a_read_recollects_ready_rows(first: FirstRead) {
    let saved = SavedFixture::new();
    let fixture = &saved.fixture;
    let before = saved
        .report()
        .expect("the report seeds the actual working input");
    saved.assert_report(&before);
    SavedFixture::assert_preview(&saved.preview().expect("the ready input has the exact rows"));
    let preexisting = fixture.ready().expect("the row input is ready");
    assert_eq!(
        saved.engine.take_operations(),
        [
            Operation::Scan(0),
            Operation::SchemaResolution(0),
            Operation::SchemaResolution(0),
            Operation::Collect(0),
            Operation::Count(0),
            Operation::Preview(0),
        ],
    );

    saved.retire();
    // The retirement leaves the request's generation and key as they were.
    assert!(Arc::ptr_eq(
        &fixture.ready().expect("the same input is still ready"),
        &preexisting
    ));
    let result = match first {
        FirstRead::Report => saved.report(),
        FirstRead::Preview => saved.preview(),
    };
    saved.assert_preserved();
    let result = result.expect("the first read after retirement rebuilds the same-key input");
    let operation = match first {
        FirstRead::Report => {
            saved.assert_report(&result);
            assert_eq!(result, before);
            Operation::Count(1)
        }
        FirstRead::Preview => {
            SavedFixture::assert_preview(&result);
            Operation::Preview(1)
        }
    };
    assert_eq!(
        saved.engine.take_operations(),
        [
            Operation::Scan(1),
            Operation::SchemaResolution(1),
            Operation::SchemaResolution(1),
            Operation::Collect(1),
            operation,
        ],
    );

    // Preview is allowed to return its uncached answer. A successful report publishes
    // the replacement, and the following preview must use it without recollecting.
    assert_eq!(
        saved.report().expect("the report works after retirement"),
        before
    );
    let replacement = fixture.ready().expect("the new input is ready");
    assert!(!Arc::ptr_eq(&preexisting, &replacement));
    saved.engine.take_operations();
    SavedFixture::assert_preview(&saved.preview().expect("preview uses the replacement"));
    assert_eq!(saved.engine.take_operations(), [Operation::Preview(1)]);
    saved.assert_preserved();
    fixture
        .workspace
        .close()
        .expect("the recovered workspace closes");
}

fn a_read_is_not_asked_again_when_the_engine_ran_out_of_memory(first: FirstRead) {
    let saved = SavedFixture::new();
    saved
        .report()
        .expect("the report seeds the actual working input");
    SavedFixture::assert_preview(&saved.preview().expect("the ready input has the exact rows"));
    saved.engine.take_operations();

    saved.retire_for_memory();
    let error = match first {
        FirstRead::Report => saved.report(),
        FirstRead::Preview => saved.preview(),
    }
    .expect_err("a read whose rows ended with the engine's memory is not made again");
    assert_eq!(
        serde_json::to_value(error).unwrap()["kind"],
        "engineOutOfMemory"
    );
    assert!(
        saved
            .engine
            .take_operations()
            .iter()
            .all(|operation| !matches!(operation, Operation::Scan(_))),
        "the read did not start its working input again by itself"
    );
    saved.assert_preserved();
}

#[test]
fn a_report_is_not_asked_again_when_the_engine_ran_out_of_memory() {
    a_read_is_not_asked_again_when_the_engine_ran_out_of_memory(FirstRead::Report);
}

#[test]
fn a_preview_is_not_asked_again_when_the_engine_ran_out_of_memory() {
    a_read_is_not_asked_again_when_the_engine_ran_out_of_memory(FirstRead::Preview);
}

#[test]
fn a_report_recollects_ready_rows_from_a_retired_generation() {
    a_read_recollects_ready_rows(FirstRead::Report);
}

#[test]
fn a_preview_recollects_ready_rows_from_a_retired_generation() {
    a_read_recollects_ready_rows(FirstRead::Preview);
}

#[test]
fn a_late_foreground_completion_cannot_publish_retired_rows_at_the_same_key() {
    let saved = SavedFixture::new();
    let fixture = &saved.fixture;
    // Collect both before the engine retires, and hold one across the report's handoff of
    // fresh input.
    let late = fixture.seed();
    let warm = fixture.seed();
    fixture.assert_rows(late.input(), &["1", "2", "3"]);
    fixture.assert_rows(warm.input(), &["1", "2", "3"]);
    fixture.publish(warm);
    let ready = fixture.ready().expect("the warm rows are ready");
    fixture.assert_rows(&ready, &["1", "2", "3"]);
    saved.engine.take_operations();

    saved.retire();
    let request = fixture.request();
    let snapshot = fixture.workspace.worked_snapshot();
    let (document, revision) = snapshot.session.document(&fixture.target).unwrap();
    let engine_request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = fixture.workspace.engine_context(&engine_request);
    // Use the normal report path and hold its successful result before publication.
    let (report, publication) = prepared_state(
        &fixture.workspace,
        &snapshot,
        request,
        document,
        revision,
        PreparedRead::Report { join: false },
        context,
    )
    .expect("the report gets a fresh seed before the old completion");
    saved.assert_report(&serde_json::to_value(report).unwrap());
    assert!(
        publication.seed.is_some(),
        "the report collected fresh working rows"
    );
    assert!(matches!(
        saved.engine.take_operations().as_slice(),
        [Operation::Scan(1), plans @ .., Operation::Collect(1), Operation::Count(1)]
            if plans.len() >= 2 && plans.iter().all(|operation| *operation == Operation::SchemaResolution(1))
    ));
    assert!(fixture.ready().is_none());
    saved.assert_preserved();

    fixture.publish(late);
    assert!(
        fixture.ready().is_none(),
        "a same-key completion cannot offer rows from a now-retired generation",
    );
    publication.publish(&fixture.workspace, &snapshot);
    SavedFixture::assert_preview(&saved.preview().expect("preview sees the fresh publication"));
    assert_eq!(saved.engine.take_operations(), [Operation::Preview(1)]);
    saved.assert_preserved();
    fixture
        .workspace
        .close()
        .expect("the workspace and pending controller close");
}
