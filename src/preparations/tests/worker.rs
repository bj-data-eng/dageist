//! Drive the production worker through saves, collection, and workspace replacement.

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_contract::{EngineContext, RequestContext};
use dageist_graph::NodeId;

use super::super::{Preparations, TestHooks, TestPhase};
use super::{Fixture, set_steps};

mod recording;

use recording::{Operation, Recording};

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
    let rows = thread::scope(|scope| {
        let reader = scope.spawn(|| fixture.ready(&request, true));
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
    assert!(fixture.ready(&uncached, false).is_none());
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
    assert!(fixture.ready(&fixture.request(), false).is_none());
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

    // Prepare a session that will reopen with the same input key.
    let reopened_session = {
        let mut copy = workspace.snapshot();
        set_steps(&mut copy, &fixture.ancestor, "LazyFrame.head");
        copy
    };

    let worker = Worker::follow(actor);
    assert!(fixture.ready(&fixture.request(), false).is_none());
    save_upstream(&fixture, "LazyFrame.head");
    let old = fixture.request();
    let old_key = old.key.clone().expect("the old workspace key");
    worker.elapse_quiet_period(actor);

    let target = &fixture.target;
    drop(worker.at(TestPhase::WalkStarted, target));
    drop(worker.at(TestPhase::BeforeCollect, target));
    let collecting = worker.at(TestPhase::CollectEntered, target);
    thread::scope(|scope| {
        let reader = scope.spawn(|| fixture.ready(&old, true));
        drop(worker.at(TestPhase::Waiting, target));
        workspace.reopen(reopened_session);
        assert!(reader.join().expect("the old reader returned").is_none());
    });
    let reopened = fixture.request();
    assert_ne!(reopened.generation, old.generation);
    assert_eq!(reopened.key.as_ref(), Some(&old_key));
    assert!(fixture.ready(&reopened, false).is_none());

    save_upstream(&fixture, "LazyFrame.reverse");
    worker.elapse_quiet_period(actor);
    drop(collecting);
    // A timeout would deliver WaitTimedOut here, rather than the collection's return.
    drop(worker.at(TestPhase::CollectReturned, target));
    drop(worker.at(TestPhase::BeforePublish, target));
    let replacement = worker.at(TestPhase::WalkStarted, target);
    assert!(fixture.stored(&old_key).is_none());
    run_replacement(&fixture, &worker, replacement);
    workspace.close();
}

#[test]
fn a_cancelled_preparation_cannot_retain_the_graph_it_finished() {
    let engine = Arc::new(Recording::caching_frames());
    let fixture = Fixture::with_engine(engine.clone());
    let workspace = &fixture.workspace;
    let actor = workspace.preparations();
    let worker = Worker::follow(actor);
    workspace.work_graph_out();
    assert_eq!(
        engine.take_operations(),
        [
            Operation::Scan,
            Operation::SchemaResolution,
            Operation::SchemaResolution
        ],
    );
    assert!(fixture.ready(&fixture.request(), false).is_none());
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
            Operation::SchemaResolution,
            Operation::SchemaResolution,
            Operation::Collect
        ],
        "the old walk and native collection really completed",
    );

    save_upstream(&fixture, "LazyFrame.reverse");
    worker.elapse_quiet_period(actor);
    drop(publish);
    let replacement = worker.at(TestPhase::WalkStarted, target);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    superseded
        .session
        .work_out_cached(
            EngineContext::new(workspace.engine(), &request),
            &superseded.cache,
        )
        .expect("inspect exact old keys without publishing");
    assert_eq!(
        engine.take_operations(),
        [Operation::SchemaResolution, Operation::SchemaResolution],
        "the discarded stage would have made both old plans cache hits",
    );
    assert!(fixture.ready(&fixture.request(), false).is_none());
    run_replacement(&fixture, &worker, replacement);
}
