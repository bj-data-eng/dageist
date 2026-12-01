use std::path::PathBuf;
use std::sync::Arc;

use dageist::Session;
use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::{EngineContext, RequestContext};
use dageist_graph::{Kind, NodeId};
use serde_json::{Value, json};

use super::super::ENTRY_LIMIT;
use super::{Entry, Fixture, Key, PreparedInput, Route, Workspace};
use crate::document::prepared_input::tests::add;
use crate::document::{PreparedRead, document_state_view, prepared_state};
use crate::graph::tests::git;
use crate::graph::tests::recovery::{
    Operation, RecoveringEngine, retired_worker_failure, saved_files,
};
use crate::node::rows_view;

struct SavedFixture {
    fixture: Fixture,
    engine: Arc<RecoveringEngine>,
    retired_rows: Arc<WorkerFailure>,
    store: PathBuf,
    before: Session,
    head: String,
    bytes: Vec<(String, Vec<u8>)>,
    cache_neighbors: Vec<NodeId>,
}

impl SavedFixture {
    fn new() -> Self {
        Self::with_cache_neighbors(0)
    }

    fn with_cache_neighbors(count: usize) -> Self {
        let engine = Arc::new(RecoveringEngine::preparing_rows());
        let mut cache_neighbors = Vec::new();
        let fixture = Fixture::with_workspace(|mut session, source| {
            let ancestor: NodeId = session.graph().order()[1].clone();
            for _ in 0..count {
                cache_neighbors.push(add(&mut session, Kind::Transform, Some(&ancestor)));
            }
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
            cache_neighbors,
        }
    }

    fn retire(&self) {
        self.engine.retire_rows(Arc::clone(&self.retired_rows));
    }

    fn report(&self) -> Result<Value, crate::sample_table::ErrorView> {
        document_state_view(&self.fixture.workspace, self.fixture.target.as_str())
            .map(|view| serde_json::to_value(view).unwrap())
    }

    fn preview(&self) -> Result<Value, crate::sample_table::ErrorView> {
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
        let fields = json!([{ "name": "value", "dtype": "Int64" }]);
        assert_eq!(report["revision"], self.revision());
        assert_eq!(report["run"]["source"], fields);
        let steps = report["run"]["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0]["id"], "step");
        assert_eq!(steps[0]["outcome"]["status"], "valid");
        assert_eq!(steps[0]["outcome"]["columns"], fields);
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
    let old = fixture.request();
    let key = old.key.as_ref().expect("an eligible preparation");
    let preexisting = old
        .ready(&fixture.workspace, false)
        .expect("the row input is ready");
    assert_eq!(
        saved.engine.take_operations(),
        [
            Operation::Scan(0),
            Operation::Plan(0),
            Operation::Plan(0),
            Operation::Collect(0),
            Operation::Count(0),
            Operation::Preview(0),
        ],
    );

    saved.retire();
    let request = fixture.request();
    assert_eq!(request.generation, old.generation);
    assert_eq!(request.key.as_ref(), Some(key));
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
            Operation::Plan(1),
            Operation::Plan(1),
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
    let replacement = request
        .ready(&fixture.workspace, false)
        .expect("the new input is ready");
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

#[test]
fn a_report_recollects_ready_rows_from_a_retired_generation() {
    a_read_recollects_ready_rows(FirstRead::Report);
}

#[test]
fn a_preview_recollects_ready_rows_from_a_retired_generation() {
    a_read_recollects_ready_rows(FirstRead::Preview);
}

/// Each neighboring target starts from the same ancestor, so these collected rows are a
/// complete input for its distinct key. Normal bounded publication evicts the oldest entry.
fn evict_while_the_reader_holds_the_input(saved: &SavedFixture, warm: &Arc<PreparedInput>) {
    let fixture = &saved.fixture;
    let (snapshot, generation) = fixture.workspace.preparation_snapshot();
    assert_eq!(saved.cache_neighbors.len(), ENTRY_LIMIT);
    let attempt = fixture.workspace.preparations().current_attempt();
    let neighbors: Vec<_> = saved
        .cache_neighbors
        .iter()
        .map(|target| {
            Entry {
                target: target.clone(),
                key: Key::read(&snapshot, target).expect("a valid sibling preparation"),
                attempt,
                input: Arc::clone(warm),
            }
            .revalidate()
            .expect("the neighboring file observation is current")
        })
        .collect();
    let actor = Arc::clone(fixture.workspace.preparations());
    let session = Arc::clone(fixture.workspace.preparation_session());
    let target = fixture.target.clone();
    let key = Key::read(&snapshot, &target).expect("the observed input key");
    let observed = Arc::clone(warm);
    saved.engine.before_stale_rows(move || {
        let session = session.try_lock().expect("the report runs on a snapshot");
        assert!(Arc::ptr_eq(
            &actor
                .lock()
                .ready(&target, &key)
                .expect("the reader holds a cache hit"),
            &observed,
        ));
        for entry in neighbors {
            actor.publish(&session, generation, entry);
        }
        let state = actor.lock();
        assert!(state.accepts(generation));
        assert_eq!(state.ready.len(), ENTRY_LIMIT);
        assert!(
            state.ready(&target, &key).is_none(),
            "ordinary capacity eviction"
        );
    });
}

fn late_completion_after_retirement(late_route: Route, evicted_during_hit: bool) {
    let saved =
        SavedFixture::with_cache_neighbors(if evicted_during_hit { ENTRY_LIMIT } else { 0 });
    let fixture = &saved.fixture;
    // Admit both collections before retirement, holding one completion across the report's
    // handoff of fresh input.
    let late = fixture.candidate(late_route);
    let warm = fixture.candidate(Route::Foreground);
    let key = late.entry.key.clone();
    let late_input = Arc::clone(&late.entry.input);
    assert_eq!(warm.entry.key, key);
    let ready = Arc::clone(&warm.entry.input);
    fixture.assert_rows(&late_input, &["1", "2", "3"]);
    fixture.finish(warm);
    fixture.assert_ready(&ready, &["1", "2", "3"]);
    saved.engine.take_operations();

    saved.retire();
    if evicted_during_hit {
        evict_while_the_reader_holds_the_input(&saved, &ready);
    }
    let request = fixture.request();
    let snapshot = fixture.workspace.worked_snapshot();
    assert_eq!(late.generation, snapshot.generation);
    assert_eq!(request.key.as_ref(), Some(&key));
    let (document, revision) = snapshot.session.document(&fixture.target).unwrap();
    let engine_request = RequestContext::local();
    let context = EngineContext::new(fixture.workspace.engine(), &engine_request);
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
            if plans.len() >= 2 && plans.iter().all(|operation| *operation == Operation::Plan(1))
    ));
    assert!(fixture.stored(&key).is_none());
    saved.assert_preserved();

    fixture.finish(late);
    assert!(
        fixture
            .stored(&key)
            .is_none_or(|offered| !Arc::ptr_eq(&offered, &late_input)),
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

#[test]
fn a_late_completion_cannot_publish_retired_rows_at_the_same_key() {
    for route in Route::BOTH {
        late_completion_after_retirement(route, false);
    }
}

#[test]
fn an_evicted_hit_still_fences_a_late_foreground_completion() {
    late_completion_after_retirement(Route::Foreground, true);
}

#[test]
fn an_evicted_hit_still_fences_a_late_background_completion() {
    late_completion_after_retirement(Route::Background, true);
}
