//! Drive the real publication paths at explicit completion points.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use dageist_engine_contract::RequestContext;
use dageist_engine_contract::{EngineContext, GraphEngine, Inputs, StepId};
use dageist_graph::{Edit, File, Format, Kind, NodeId};
use dageist_polars::InProcessEngine;

use super::input::tests::{Directory, add, change, set_steps};
use super::{
    Entry, Key, PreparationToken, Preparations, PreparedInput, Request, WORKING_ROWS, WorkerAction,
    WorkerToken,
};
use crate::{Bindings, Session, WorkedCache};

mod campaign;
mod recovery;
mod worker;

/// The adapter that owns native handles shared by these tests.
pub(super) fn fixture_engine() -> &'static Arc<InProcessEngine> {
    static ENGINE: LazyLock<Arc<InProcessEngine>> =
        LazyLock::new(|| Arc::new(InProcessEngine::new()));
    &ENGINE
}

/// The working rows of the transform `node`, bound by working the session out.
fn bindings_of(session: &Session, node: &NodeId, engine: &dyn GraphEngine) -> Bindings {
    session
        .work_out_cached(
            dageist_engine_contract::EngineContext::new(
                engine,
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            &crate::WorkedCache::default(),
        )
        .map(|(workings, _)| workings)
        .expect("the session is worked out")
        .take(node)
        .and_then(|worked| worked.bindings)
        .expect("the working input is bound")
}

/// A worked snapshot of a workspace, as a host takes one.
struct WorkedSnapshot {
    session: Session,
    generation: u64,
    cache: Arc<WorkedCache>,
}

/// What a host's workspace holds for the preparations: the session, the engine and the
/// preparations themselves. Nothing is saved anywhere.
pub(super) struct Workspace {
    engine: Arc<dyn GraphEngine>,
    session: Arc<Mutex<Session>>,
    preparations: Arc<Preparations>,
}

impl Workspace {
    fn of(session: Session, engine: Arc<dyn GraphEngine>) -> Self {
        Self {
            engine: Arc::clone(&engine),
            session: Arc::new(Mutex::new(session)),
            preparations: Arc::new(Preparations::new(
                engine,
                std::time::Duration::from_secs(60),
            )),
        }
    }

    fn engine(&self) -> &dyn GraphEngine {
        self.engine.as_ref()
    }

    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn preparations(&self) -> &Arc<Preparations> {
        &self.preparations
    }

    fn preparation_session(&self) -> &Arc<Mutex<Session>> {
        &self.session
    }

    fn preparation_snapshot(&self) -> (Session, u64) {
        let session = self.lock();
        let generation = self.preparations.generation();
        (session.clone(), generation)
    }

    fn snapshot(&self) -> Session {
        self.lock().clone()
    }

    fn worked_snapshot(&self) -> WorkedSnapshot {
        let live = self.lock();
        let (generation, cache) = self.preparations.worked_snapshot();
        WorkedSnapshot {
            session: live.clone(),
            generation,
            cache,
        }
    }

    /// Works the whole graph out and retains its worked results, as a host's graph read does.
    fn work_graph_out(&self) {
        let snapshot = self.worked_snapshot();
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let (_, mut stage) = snapshot
            .session
            .work_out_cached(EngineContext::new(self.engine(), &request), &snapshot.cache)
            .expect("the graph is worked out");
        if stage.revalidate_files() {
            let live = self.lock();
            if self.preparations.current_workspace(snapshot.generation)
                && snapshot.session.same_work(&live)
            {
                snapshot.cache.publish(&mut stage, self.engine());
            }
        }
    }

    /// Replaces the workspace held, as a host does under the session lock when it opens one.
    fn reopen(&self, session: Session) {
        let mut live = self.lock();
        *live = session;
        self.preparations
            .replace_worked_workspace(true, Arc::default());
    }

    fn close(&self) {
        self.preparations.retire();
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.preparations.retire();
    }
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Foreground,
    Background,
}

impl Route {
    const BOTH: [Self; 2] = [Self::Foreground, Self::Background];

    const fn other(self) -> Self {
        match self {
            Self::Foreground => Self::Background,
            Self::Background => Self::Foreground,
        }
    }
}

struct Reservation {
    worker: WorkerToken,
    token: PreparationToken,
}

struct Candidate {
    generation: u64,
    entry: Entry,
    reservation: Option<Reservation>,
}

struct Fixture {
    workspace: Workspace,
    target: NodeId,
    ancestor: NodeId,
    source: PathBuf,
    files: Directory,
}

impl Fixture {
    fn new() -> Self {
        Self::with_engine(fixture_engine().clone())
    }

    fn with_engine(engine: Arc<dyn GraphEngine>) -> Self {
        Self::with_neighbors(engine, 0).0
    }

    /// A fixture with `count` more transforms that start from the target's ancestor.
    fn with_neighbors(engine: Arc<dyn GraphEngine>, count: usize) -> (Self, Vec<NodeId>) {
        let files = Directory::new();
        let source = files.file("source.csv", "value\n1\n2\n3\n");
        let mut session = Session::new(1);
        let node = add(&mut session, Kind::Source, None);
        change(
            &mut session,
            Edit::SetFile {
                node: node.clone(),
                file: Some(File {
                    path: source.to_str().expect("the source path").to_owned(),
                    format: Format::Csv,
                }),
            },
        );
        let ancestor = add(&mut session, Kind::Transform, Some(&node));
        let target = add(&mut session, Kind::Transform, Some(&ancestor));
        set_steps(&mut session, &ancestor, "LazyFrame.reverse");
        set_steps(&mut session, &target, "LazyFrame.reverse");
        let neighbors = (0..count)
            .map(|_| add(&mut session, Kind::Transform, Some(&ancestor)))
            .collect();
        let fixture = Self {
            workspace: Workspace::of(session, engine),
            target,
            ancestor,
            source,
            files,
        };
        (fixture, neighbors)
    }

    fn candidate(&self, route: Route) -> Candidate {
        let (snapshot, generation) = self.workspace.preparation_snapshot();
        let key = Key::read(&snapshot, &self.target).expect("an eligible lineage");
        let attempt = self.workspace.preparations().lock().attempt;
        let reservation = match route {
            Route::Foreground => None,
            Route::Background => Some(self.reserve(&key)),
        };
        let engine = self.workspace.engine();
        let bindings = bindings_of(&snapshot, &self.target, engine);
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = EngineContext::new(engine, &request);
        let input = Arc::new(
            PreparedInput::load(&bindings, WORKING_ROWS, context)
                .expect("the working input is collected"),
        );
        Candidate {
            generation,
            entry: Entry {
                target: self.target.clone(),
                key,
                attempt,
                input,
            },
            reservation,
        }
    }

    fn reserve(&self, key: &Key) -> Reservation {
        let mut state = self.workspace.preparations().lock();
        let saved = Instant::now();
        state.queue.schedule(self.target.clone(), saved);
        // The test takes the worker token so only it can advance this reservation. Poll once
        // at the accepted save and then exactly at the queue's reported deadline.
        let worker = state.queue.claim_worker().expect("the test worker");
        let WorkerAction::WaitUntil(deadline) = state.queue.poll(&worker, saved) else {
            panic!("a pending preparation waits for its quiet period");
        };
        let WorkerAction::Prepare(mut jobs) = state.queue.poll(&worker, deadline) else {
            panic!("a preparation is admitted at the deadline");
        };
        assert_eq!(jobs.len(), 1);
        let job = jobs.pop().expect("one job");
        assert_eq!(job.target, self.target);
        assert!(state.queue.register_key(&job.token, key.clone()));
        Reservation {
            worker,
            token: job.token,
        }
    }

    fn finish(&self, candidate: Candidate) {
        let actor = self.workspace.preparations();
        let entry = candidate.entry;
        if let Some(reservation) = candidate.reservation {
            actor.complete(
                self.workspace.preparation_session(),
                candidate.generation,
                &reservation.token,
                Some(entry),
            );
        } else if let Some(entry) = entry.revalidate() {
            actor.publish(&self.workspace.lock(), candidate.generation, entry);
        }
    }

    fn request(&self) -> Request {
        let (snapshot, generation) = self.workspace.preparation_snapshot();
        Request::new(&snapshot, generation, &self.target)
    }

    fn ready(&self, request: &Request, join: bool) -> Option<Arc<PreparedInput>> {
        request.ready(self.workspace.preparations(), join)
    }

    fn stored(&self, key: &Key) -> Option<Arc<PreparedInput>> {
        self.workspace
            .preparations()
            .lock()
            .ready(&self.target, key)
    }

    fn assert_ready(&self, expected: &Arc<PreparedInput>, values: &[&str]) {
        let ready = self
            .ready(&self.request(), false)
            .expect("the current input is ready");
        assert!(Arc::ptr_eq(&ready, expected));
        self.assert_rows(&ready, values);
    }

    fn assert_rows(&self, input: &PreparedInput, values: &[&str]) {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = EngineContext::new(self.workspace.engine(), &request);
        let snapshot = self.workspace.snapshot();
        let document = snapshot.document(&self.target).expect("the target").0;
        let through = StepId::new("step").expect("the step id");
        let preview = input
            .preview(
                document,
                &Inputs::new(),
                &through,
                values.len() + 1,
                context,
            )
            .expect("a preview of the published rows");
        let rows: Vec<_> = values
            .iter()
            .map(|value| vec![Some((*value).to_owned())])
            .collect();
        assert_eq!(preview.rows(), rows.as_slice());
    }
}

#[test]
fn old_completions_cannot_replace_current_rows_in_either_order() {
    for old_route in Route::BOTH {
        for old_first in [true, false] {
            let fixture = Fixture::new();
            let old = fixture.candidate(old_route);
            fixture.assert_rows(&old.entry.input, &["1", "2", "3"]);
            let old_key = old.entry.key.clone();
            // Keep the old reservation live to isolate publication's dependency check
            // from the separate check that its token has been superseded.
            set_steps(
                &mut fixture.workspace.lock(),
                &fixture.ancestor,
                "LazyFrame.head",
            );
            let new = fixture.candidate(old_route.other());
            assert_ne!(old_key, new.entry.key);
            assert!(!old_key.is_current(&fixture.workspace.snapshot()));
            let current = Arc::clone(&new.entry.input);

            if old_first {
                fixture.finish(old);
                assert!(fixture.stored(&old_key).is_none());
                assert!(fixture.ready(&fixture.request(), false).is_none());
                fixture.finish(new);
            } else {
                fixture.finish(new);
                fixture.finish(old);
            }
            assert!(fixture.stored(&old_key).is_none());
            fixture.assert_ready(&current, &["3", "2", "1"]);
        }
    }
}

#[test]
fn a_matching_completion_keeps_the_rows_already_published() {
    for first_route in Route::BOTH {
        let fixture = Fixture::new();
        let first = fixture.candidate(first_route);
        let second = fixture.candidate(first_route.other());
        assert_eq!(first.entry.key, second.entry.key);
        assert!(!Arc::ptr_eq(&first.entry.input, &second.entry.input));
        let current = Arc::clone(&first.entry.input);

        fixture.finish(first);
        fixture.finish(second);
        fixture.assert_ready(&current, &["1", "2", "3"]);
    }
}

#[test]
fn an_equal_key_does_not_cross_a_workspace_generation() {
    for old_route in Route::BOTH {
        for old_first in [true, false] {
            let fixture = Fixture::new();
            let old = fixture.candidate(old_route);
            let old_request = fixture.request();
            {
                // Preserve the exact session, as a reopened workspace can reproduce its key.
                let _session = fixture.workspace.lock();
                fixture.workspace.preparations().replace_workspace(true);
            }
            let new = fixture.candidate(Route::Foreground);
            assert_eq!(old.entry.key, new.entry.key);
            assert_ne!(old.generation, new.generation);
            let current = Arc::clone(&new.entry.input);

            if old_first {
                fixture.finish(old);
                assert!(fixture.ready(&fixture.request(), false).is_none());
                fixture.finish(new);
            } else {
                fixture.finish(new);
                fixture.finish(old);
            }
            assert!(fixture.ready(&old_request, false).is_none());
            fixture.assert_ready(&current, &["1", "2", "3"]);
        }
    }
}

#[test]
fn a_retired_workspace_drops_pending_work_and_refuses_late_publication() {
    let fixture = Fixture::new();
    let active = fixture.candidate(Route::Background);
    let foreground = fixture.candidate(Route::Foreground);
    fixture.finish(fixture.candidate(Route::Foreground));
    assert!(fixture.ready(&fixture.request(), false).is_some());
    let key = active.entry.key.clone();
    let reservation = active
        .reservation
        .as_ref()
        .expect("a background reservation");
    let worker = reservation.worker.clone();
    let token = reservation.token.clone();
    let pending = add(
        &mut fixture.workspace.lock(),
        Kind::Transform,
        Some(&fixture.ancestor),
    );
    let actor = fixture.workspace.preparations();
    let saved = Instant::now();
    {
        let mut state = actor.lock();
        state.queue.schedule(pending.clone(), saved);
        assert_eq!(state.queue.targets().count(), 2);
    }

    actor.retire();
    assert!(token.is_cancelled());
    fixture.finish(active);
    fixture.finish(foreground);
    let mut state = actor.lock();
    assert!(state.ready(&fixture.target, &key).is_none());
    assert_eq!(state.queue.targets().count(), 0);
    assert!(matches!(
        state.queue.poll(&worker, saved),
        WorkerAction::Stop
    ));
    state.queue.schedule(pending, saved);
    assert!(state.queue.claim_worker().is_none());
}

#[test]
fn replacing_a_source_before_publication_rejects_the_collected_rows() {
    for old_route in Route::BOTH {
        for old_first in [true, false] {
            let fixture = Fixture::new();
            let old = fixture.candidate(old_route);
            fixture.assert_rows(&old.entry.input, &["1", "2", "3"]);
            let old_key = old.entry.key.clone();
            let replacement = fixture.files.file("replacement.csv", "value\n4\n5\n6\n");
            fs::rename(replacement, &fixture.source).expect("replace the source at the same path");
            let new = fixture.candidate(old_route.other());
            let current = Arc::clone(&new.entry.input);

            assert!(!old_key.source_is_current());
            if old_first {
                fixture.finish(old);
                assert!(fixture.stored(&old_key).is_none());
                assert!(fixture.ready(&fixture.request(), false).is_none());
                fixture.finish(new);
            } else {
                fixture.finish(new);
                fixture.finish(old);
            }
            assert!(fixture.stored(&old_key).is_none());
            fixture.assert_ready(&current, &["4", "5", "6"]);
        }
    }
}
