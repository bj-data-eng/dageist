//! Drive the production worker through saves, collection, and workspace replacement.

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_contract::{EngineContext, RequestContext};
use dageist_graph::NodeId;

use super::super::{Preparations, TestHooks, TestPhase};
use super::{Fixture, set_steps};
use crate::document::{PreparedPublication, commit_edit};
use crate::graph::tests::{
    git,
    recovery::{Operation, RecoveringEngine},
};
use crate::graph::{Workspace, graph_view};

struct Observation {
    phase: TestPhase,
    target: Option<NodeId>,
    _resume: Option<SyncSender<()>>,
}

struct Worker {
    clock: Arc<Mutex<Instant>>,
    observations: Receiver<Observation>,
}

impl Worker {
    fn follow(actor: &Preparations) -> Self {
        let clock = Arc::new(Mutex::new(Instant::now()));
        let observed_clock = Arc::clone(&clock);
        let (send, observations) = mpsc::channel();
        actor.set_test_hooks(TestHooks {
            now: Arc::new(move || *observed_clock.lock().expect("the worker clock")),
            phase: Arc::new(move |phase, target| {
                let (resume, paused) = if matches!(
                    phase,
                    TestPhase::WalkStarted | TestPhase::CollectEntered | TestPhase::BeforePublish
                ) {
                    let (resume, paused) = mpsc::sync_channel(0);
                    (Some(resume), Some(paused))
                } else {
                    (None, None)
                };
                let _ = send.send(Observation {
                    phase,
                    target: target.cloned(),
                    _resume: resume,
                });
                if let Some(paused) = paused {
                    // Dropping the observation releases the worker, including during unwinding.
                    let _ = paused.recv();
                }
            }),
        });
        Self {
            clock,
            observations,
        }
    }

    fn elapse_quiet_period(&self, actor: &Preparations) {
        // Use the same lock order as scheduling, so notification cannot miss the worker's wait.
        let _state = actor.lock();
        *self.clock.lock().expect("the worker clock") += Duration::from_millis(200);
        actor.changed.notify_all();
    }

    fn at(&self, phase: TestPhase, target: &NodeId) -> Observation {
        loop {
            let observed = self
                .observations
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|error| panic!("the worker should reach {phase:?}: {error}"));
            if observed.phase == TestPhase::Waiting && phase != TestPhase::Waiting {
                // A condition variable may wake a joiner while the reservation is still active.
                continue;
            }
            assert_eq!(observed.phase, phase);
            let target = (phase != TestPhase::WalkStarted).then_some(target);
            assert_eq!(observed.target.as_ref(), target);
            return observed;
        }
    }
}

/// Follow the accepted-save handoff used by the document command under the session lock.
fn save_upstream(fixture: &Fixture, entry: &str) {
    let workspace = &fixture.workspace;
    let mut live = workspace.lock();
    set_steps(&mut live, &fixture.ancestor, entry);
    workspace
        .save(&live, "Edit the upstream steps")
        .expect("saved");
    workspace.preparations().schedule_edit(
        workspace.preparation_session(),
        &live,
        &fixture.ancestor,
    );
}

fn run_replacement(fixture: &Fixture, worker: &Worker, walk: Observation) {
    let target = &fixture.target;
    drop(walk);
    drop(worker.at(TestPhase::BeforeCollect, target));
    drop(worker.at(TestPhase::CollectEntered, target));
    drop(worker.at(TestPhase::CollectReturned, target));
    let publish = worker.at(TestPhase::BeforePublish, target);
    let request = fixture.request();
    let workspace = &fixture.workspace;
    let rows = thread::scope(|scope| {
        let reader = scope.spawn(|| request.ready(workspace, true));
        drop(worker.at(TestPhase::Waiting, target));
        drop(publish);
        reader
            .join()
            .expect("the matching reader returned")
            .expect("the matching reader received the current preparation")
    });
    fixture.assert_ready(&rows, &["1", "2", "3"]);
}

fn save_supersedes_old_preparation(pause_at: TestPhase) {
    let fixture = Fixture::new();
    let actor = fixture.workspace.preparations();
    let worker = Worker::follow(actor);

    // This first eligible miss is the only reason for remembering the target. Simulate a save
    // during the uncached read by scheduling before that read has seeded any prepared rows.
    let uncached = fixture.request();
    assert!(uncached.key.is_some());
    assert!(uncached.ready(&fixture.workspace, false).is_none());
    save_upstream(&fixture, "LazyFrame.head");
    let old_key = fixture.request().key.expect("the first saved upstream key");
    assert_ne!(uncached.key.as_ref(), Some(&old_key));
    worker.elapse_quiet_period(actor);

    let target = &fixture.target;
    let walk = worker.at(TestPhase::WalkStarted, target);
    let paused = if pause_at == TestPhase::CollectEntered {
        drop(walk);
        drop(worker.at(TestPhase::BeforeCollect, target));
        worker.at(TestPhase::CollectEntered, target)
    } else {
        walk
    };

    save_upstream(&fixture, "LazyFrame.reverse");
    assert_ne!(fixture.request().key.as_ref(), Some(&old_key));
    assert!(fixture.request().ready(&fixture.workspace, false).is_none());
    worker.elapse_quiet_period(actor);

    drop(paused);
    if pause_at == TestPhase::CollectEntered {
        drop(worker.at(TestPhase::CollectReturned, target));
    }
    // A walk superseded before collection goes straight to completion. A collection already
    // admitted may finish, but neither old result can publish.
    drop(worker.at(TestPhase::BeforePublish, target));
    let replacement = worker.at(TestPhase::WalkStarted, target);
    assert!(fixture.stored(&old_key).is_none());
    run_replacement(&fixture, &worker, replacement);
}

#[test]
fn saving_during_the_walk_skips_the_superseded_collection() {
    save_supersedes_old_preparation(TestPhase::WalkStarted);
}

#[test]
fn saving_after_collection_is_admitted_drains_the_superseded_collection() {
    save_supersedes_old_preparation(TestPhase::CollectEntered);
}

#[test]
fn reopening_the_workspace_retires_a_waiting_reader_and_discards_the_old_collection() {
    let fixture = Fixture::new();
    let workspace = &fixture.workspace;
    let actor = workspace.preparations();

    // Prepare a separate workspace on disk that will reopen with the same input key.
    let folder = fixture.source.with_file_name("reopened");
    let (saved, revision) = {
        let mut copy = workspace.snapshot();
        set_steps(&mut copy, &fixture.ancestor, "LazyFrame.head");
        let revision = copy
            .document(&fixture.ancestor)
            .expect("the upstream document")
            .1;
        (copy.saved(), revision)
    };
    dageist::workspace::Workspace::create(
        &folder,
        &saved,
        dageist::unsigned_author(),
        dageist::workspace::Options::default(),
    )
    .expect("the next workspace exists on disk")
    .close()
    .expect("the next workspace can reopen");

    let worker = Worker::follow(actor);
    assert!(fixture.request().ready(workspace, false).is_none());
    save_upstream(&fixture, "LazyFrame.head");
    let old = fixture.request();
    let old_key = old.key.clone().expect("the old workspace key");
    worker.elapse_quiet_period(actor);

    let target = &fixture.target;
    drop(worker.at(TestPhase::WalkStarted, target));
    drop(worker.at(TestPhase::BeforeCollect, target));
    let collecting = worker.at(TestPhase::CollectEntered, target);
    thread::scope(|scope| {
        let reader = scope.spawn(|| old.ready(workspace, true));
        drop(worker.at(TestPhase::Waiting, target));
        workspace
            .open(&folder, revision, |session| {
                session.work_out(workspace.engine())
            })
            .expect("opened the next workspace");
        assert!(reader.join().expect("the old reader returned").is_none());
    });
    let reopened = fixture.request();
    assert_ne!(reopened.generation, old.generation);
    assert_eq!(reopened.key.as_ref(), Some(&old_key));
    assert!(reopened.ready(workspace, false).is_none());

    save_upstream(&fixture, "LazyFrame.reverse");
    worker.elapse_quiet_period(actor);
    drop(collecting);
    // A timeout would deliver WaitTimedOut here, rather than the collection's return.
    drop(worker.at(TestPhase::CollectReturned, target));
    drop(worker.at(TestPhase::BeforePublish, target));
    let replacement = worker.at(TestPhase::WalkStarted, target);
    assert!(fixture.stored(&old_key).is_none());
    run_replacement(&fixture, &worker, replacement);
    workspace.close().expect("the reopened workspace closes");
}

#[test]
fn a_cancelled_preparation_cannot_retain_the_graph_it_finished() {
    let engine = Arc::new(RecoveringEngine::caching_frames());
    let fixture = Fixture::with_workspace(|session, _| Workspace::of(session, engine.clone()));
    let workspace = &fixture.workspace;
    let actor = workspace.preparations();
    let worker = Worker::follow(actor);
    graph_view(workspace).expect("the original graph is cached");
    assert_eq!(
        engine.take_operations(),
        [Operation::Scan(0), Operation::Plan(0), Operation::Plan(0)],
    );
    assert!(fixture.request().ready(workspace, false).is_none());
    save_upstream(&fixture, "LazyFrame.head");
    let superseded = workspace.worked_snapshot();
    worker.elapse_quiet_period(actor);

    let target = &fixture.target;
    drop(worker.at(TestPhase::WalkStarted, target));
    drop(worker.at(TestPhase::BeforeCollect, target));
    drop(worker.at(TestPhase::CollectEntered, target));
    drop(worker.at(TestPhase::CollectReturned, target));
    let publish = worker.at(TestPhase::BeforePublish, target);
    assert_eq!(
        engine.take_operations(),
        [
            Operation::Plan(0),
            Operation::Plan(0),
            Operation::Collect(0)
        ],
        "the old walk and native collection really completed",
    );

    save_upstream(&fixture, "LazyFrame.reverse");
    worker.elapse_quiet_period(actor);
    drop(publish);
    let replacement = worker.at(TestPhase::WalkStarted, target);
    let request = RequestContext::local();
    superseded
        .session
        .work_out_cached(
            EngineContext::new(workspace.engine(), &request),
            &superseded.cache,
        )
        .expect("inspect exact old keys without publishing");
    assert_eq!(
        engine.take_operations(),
        [Operation::Plan(0), Operation::Plan(0)],
        "the discarded stage would have made both old plans cache hits",
    );
    assert!(fixture.request().ready(workspace, false).is_none());
    run_replacement(&fixture, &worker, replacement);
}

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
        [Operation::Scan(0), Operation::Plan(0), Operation::Plan(0)],
    );
    let snapshot = workspace.worked_snapshot();
    let (before, revision) = snapshot.session.document(&fixture.ancestor).unwrap();
    let mut candidate = snapshot.session.clone();
    set_steps(&mut candidate, &fixture.ancestor, "LazyFrame.head");
    let edited = candidate.document(&fixture.ancestor).unwrap().0.clone();
    let request = RequestContext::local();
    let context = EngineContext::new(workspace.engine(), &request);
    let (_, stage) = candidate
        .work_out_cached(context, &snapshot.cache)
        .expect("candidate is fully worked");
    assert_eq!(
        engine.take_operations(),
        [Operation::Plan(0), Operation::Plan(0)]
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
        [Operation::Plan(0), Operation::Plan(0)],
        "the failed save did not install either candidate plan",
    );
    let replacement = fixture.files.file("replacement.csv", "value\n4\n5\n");
    std::fs::rename(replacement, &fixture.source).expect("replace the same source path");
    graph_view(workspace).expect("the source replacement is discovered");
    assert_eq!(
        engine.take_operations(),
        [Operation::Scan(0), Operation::Plan(0), Operation::Plan(0)],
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
