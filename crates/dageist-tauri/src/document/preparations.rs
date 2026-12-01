//! Workspace-local working inputs and the worker that refreshes them.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use dageist::WorkedCache;
use dageist::{Bindings, Session};
use dageist_engine_contract::Engine;
use dageist_engine_contract::EngineContext;
use dageist_engine_contract::RequestContext;
use dageist_graph::NodeId;

use super::preparation_queue::{
    Completion, Preparation, PreparationQueue, PreparationToken, WorkerAction, WorkerToken,
};
use super::prepared_input::{Key, PreparedInput};
use crate::graph::Workspace;
use crate::node::WORKING_ROWS;
use crate::sample_table::ErrorView;

const ENTRY_LIMIT: usize = 16;
const BYTE_LIMIT: usize = 64 * 1024 * 1024;
const JOIN_LIMIT: Duration = Duration::from_secs(2);

type SessionLock = Arc<Mutex<Session>>;

struct Entry {
    target: NodeId,
    key: Key,
    attempt: u64,
    input: Arc<PreparedInput>,
}

struct RevalidatedEntry(Entry);

impl Entry {
    fn revalidate(self) -> Option<RevalidatedEntry> {
        self.key
            .source_matches_publication()
            .then_some(RevalidatedEntry(self))
    }
}

struct Batch {
    session: Session,
    generation: u64,
    jobs: Vec<Preparation<NodeId>>,
    worked: Arc<WorkedCache>,
}

struct State {
    enabled: bool,
    generation: u64,
    worked: Arc<WorkedCache>,
    attempt: u64,
    queue: PreparationQueue<NodeId, Key>,
    ready: VecDeque<Entry>,
    viewed: VecDeque<NodeId>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            enabled: true,
            generation: 0,
            worked: Arc::default(),
            attempt: 0,
            queue: PreparationQueue::default(),
            ready: VecDeque::new(),
            viewed: VecDeque::new(),
        }
    }
}

impl State {
    fn accepts(&self, generation: u64) -> bool {
        self.enabled && self.generation == generation
    }

    fn remember(&mut self, target: &NodeId) {
        self.viewed.retain(|prior| prior != target);
        self.viewed.push_back(target.clone());
        if self.viewed.len() > ENTRY_LIMIT {
            self.viewed.pop_front();
        }
    }

    fn ready(&self, target: &NodeId, key: &Key) -> Option<Arc<PreparedInput>> {
        self.ready
            .iter()
            .find(|entry| &entry.target == target && &entry.key == key)
            .map(|entry| Arc::clone(&entry.input))
    }

    fn store(&mut self, entry: Entry) {
        if entry.attempt != self.attempt || entry.input.estimated_bytes() > BYTE_LIMIT {
            return;
        }
        if self.ready(&entry.target, &entry.key).is_some() {
            return;
        }
        self.ready.retain(|prior| prior.target != entry.target);
        self.ready.push_back(entry);
        let mut bytes: usize = self
            .ready
            .iter()
            .map(|item| item.input.estimated_bytes())
            .sum();
        while self.ready.len() > ENTRY_LIMIT || bytes > BYTE_LIMIT {
            if let Some(oldest) = self.ready.pop_front() {
                bytes -= oldest.input.estimated_bytes();
            }
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TestPhase {
    WalkStarted,
    BeforeCollect,
    CollectEntered,
    CollectReturned,
    BeforePublish,
    Waiting,
    WaitTimedOut,
}

#[cfg(test)]
type TestObserver = dyn Fn(TestPhase, Option<&NodeId>) + Send + Sync;

#[cfg(test)]
struct TestHooks {
    now: Arc<dyn Fn() -> Instant + Send + Sync>,
    phase: Arc<TestObserver>,
}

pub(crate) struct Preparations {
    engine: Arc<dyn Engine>,
    state: Mutex<State>,
    changed: Condvar,
    #[cfg(test)]
    hooks: Mutex<Option<TestHooks>>,
}

#[cfg(test)]
impl Default for Preparations {
    fn default() -> Self {
        Self::new(crate::test_support::fixture_engine().clone())
    }
}

impl fmt::Debug for Preparations {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Preparations")
            .finish_non_exhaustive()
    }
}

impl Preparations {
    pub(crate) fn new(engine: Arc<dyn Engine>) -> Self {
        Self {
            engine,
            state: Mutex::default(),
            changed: Condvar::new(),
            #[cfg(test)]
            hooks: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(hooks) = self
            .hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            return (hooks.now)();
        }
        Instant::now()
    }

    #[cfg(test)]
    fn set_test_hooks(&self, hooks: TestHooks) {
        *self.hooks.lock().unwrap_or_else(PoisonError::into_inner) = Some(hooks);
    }

    #[cfg(test)]
    fn observe(&self, phase: TestPhase, target: Option<&NodeId>) {
        let observe = self
            .hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|hooks| Arc::clone(&hooks.phase));
        if let Some(observe) = observe {
            observe(phase, target);
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.lock().generation
    }

    pub(crate) fn worked_snapshot(&self) -> (u64, Arc<WorkedCache>) {
        let state = self.lock();
        (state.generation, Arc::clone(&state.worked))
    }

    pub(crate) fn current_workspace(&self, generation: u64) -> bool {
        self.lock().accepts(generation)
    }

    pub(super) fn current_attempt(&self) -> u64 {
        self.lock().attempt
    }

    /// The caller holds the session lock across replacing the workspace and its inputs.
    #[cfg(test)]
    pub(crate) fn replace_workspace(&self, enabled: bool) {
        self.replace_worked_workspace(enabled, Arc::default());
    }

    pub(crate) fn replace_worked_workspace(
        &self,
        enabled: bool,
        cache: Arc<WorkedCache>,
    ) -> Arc<WorkedCache> {
        let mut state = self.lock();
        let retired = std::mem::replace(&mut state.worked, cache);
        state.generation += 1;
        state.enabled = enabled;
        state.ready.clear();
        state.viewed.clear();
        state.queue.reset();
        self.changed.notify_all();
        retired
    }

    pub(crate) fn retire(&self) {
        let mut state = self.lock();
        state.enabled = false;
        state.ready.clear();
        state.viewed.clear();
        state.queue.retire();
        self.changed.notify_all();
    }

    /// The caller holds the session lock after installing a commit whose save failed.
    pub(crate) fn cancel_pending(&self) {
        self.lock().queue.reset();
        self.changed.notify_all();
    }

    /// Called under the session lock after a successful document save.
    pub(crate) fn schedule_edit(
        self: &Arc<Self>,
        session: &SessionLock,
        live: &Session,
        node: &NodeId,
    ) {
        self.schedule(session, |target| Key::affected_by_edit(live, target, node));
    }

    /// A graph edit only supersedes preparation when the target's bindings change.
    pub(crate) fn schedule_graph(
        self: &Arc<Self>,
        session: &SessionLock,
        prior: &Session,
        live: &Session,
    ) {
        self.schedule(session, |target| {
            Key::affected_by_graph(prior, live, target)
        });
    }

    fn schedule(self: &Arc<Self>, session: &SessionLock, affected: impl Fn(&NodeId) -> bool) {
        let mut state = self.lock();
        if !state.enabled {
            return;
        }
        let now = self.now();
        let targets: BTreeSet<_> = state
            .ready
            .iter()
            .map(|entry| &entry.target)
            .chain(state.viewed.iter())
            .chain(state.queue.targets())
            .filter(|target| affected(target))
            .cloned()
            .collect();
        if targets.is_empty() {
            return;
        }
        for target in targets {
            state.queue.schedule(target, now);
        }
        self.changed.notify_all();
        self.start_worker(session, &mut state);
    }

    fn start_worker(self: &Arc<Self>, session: &SessionLock, state: &mut State) {
        let Some(token) = state.queue.claim_worker() else {
            return;
        };
        let preparations = Arc::clone(self);
        let session = Arc::clone(session);
        let worker_token = token.clone();
        let worker = thread::Builder::new()
            .name("working-input".to_owned())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| {
                    preparations.drain(&session, &worker_token);
                }));
                if result.is_err() {
                    preparations.abandon_worker(&worker_token);
                }
            });
        if worker.is_err() {
            Self::abandon(state, &token);
            self.changed.notify_all();
        }
    }

    fn abandon_worker(&self, token: &WorkerToken) {
        Self::abandon(&mut self.lock(), token);
        self.changed.notify_all();
    }

    fn abandon(state: &mut State, token: &WorkerToken) {
        // Foreground requests keep their ordinary path if the worker cannot run.
        if state.queue.release_worker(token) {
            state.queue.reset();
        }
    }

    fn next_batch(&self, session: &SessionLock, token: &WorkerToken) -> Option<Batch> {
        loop {
            // Match the lock order used by accepted saves and workspace replacement.
            let session = session.lock().unwrap_or_else(PoisonError::into_inner);
            let mut state = self.lock();
            match state.queue.poll(token, self.now()) {
                WorkerAction::Prepare(batch) => {
                    return Some(Batch {
                        session: session.clone(),
                        generation: state.generation,
                        jobs: batch,
                        worked: Arc::clone(&state.worked),
                    });
                }
                WorkerAction::WaitUntil(ready) => {
                    drop(session);
                    let delay = ready.saturating_duration_since(self.now());
                    drop(
                        self.changed
                            .wait_timeout(state, delay)
                            .unwrap_or_else(PoisonError::into_inner),
                    );
                }
                WorkerAction::Stop | WorkerAction::Busy => {
                    state.queue.release_worker(token);
                    self.changed.notify_all();
                    return None;
                }
            }
        }
    }

    fn drain(&self, session: &SessionLock, worker: &WorkerToken) {
        while let Some(Batch {
            session: snapshot,
            generation,
            jobs: batch,
            worked,
        }) = self.next_batch(session, worker)
        {
            let mut active = Vec::new();
            for job in batch {
                let key = Key::read(&snapshot, &job.target);
                let mut state = self.lock();
                if let Some(key) = key
                    && state.accepts(generation)
                    && state.ready(&job.target, &key).is_none()
                    && state.queue.register_key(&job.token, key.clone())
                {
                    active.push((job, key, state.attempt));
                } else {
                    state.queue.finish(&job.token);
                    self.changed.notify_all();
                }
            }
            if active.is_empty() {
                continue;
            }
            let targets: Vec<_> = active
                .iter()
                .map(|(job, _, _)| job.target.clone())
                .collect();
            #[cfg(test)]
            self.observe(TestPhase::WalkStarted, None);
            // An interrupted or failed graph attempt leaves these jobs with no rows to publish.
            // They still finish normally so newer queued work can run.
            let worked_out = snapshot
                .work_out_targets_cached_until(
                    self.engine.as_ref(),
                    &targets,
                    &|| active.iter().all(|(job, _, _)| job.token.is_cancelled()),
                    &worked,
                )
                .ok()
                .flatten();
            let (mut workings, mut stage) = match worked_out {
                Some((workings, stage)) => (Some(workings), Some(stage)),
                None => (None, None),
            };
            let mut completed = Vec::with_capacity(active.len());
            for (job, key, attempt) in active {
                let entry = workings
                    .as_mut()
                    .and_then(|workings| workings.take(&job.target))
                    .and_then(|worked| worked.bindings)
                    .and_then(|bindings| self.collect(&job, key, attempt, &bindings));
                #[cfg(test)]
                self.observe(TestPhase::BeforePublish, Some(&job.target));
                let entry = entry.and_then(Entry::revalidate);
                self.complete_checked(session, generation, &job.token, entry);
                completed.push(job.token);
            }
            if let Some(stage) = stage.as_mut()
                && stage.revalidate_files()
            {
                let live = session.lock().unwrap_or_else(PoisonError::into_inner);
                let state = self.lock();
                if state.accepts(generation)
                    && completed.iter().all(|token| !token.is_cancelled())
                    && crate::graph::same_work(&snapshot, &live)
                {
                    worked.publish(stage, self.engine.as_ref());
                }
            }
        }
    }

    fn collect(
        &self,
        job: &Preparation<NodeId>,
        key: Key,
        attempt: u64,
        bindings: &Bindings,
    ) -> Option<Entry> {
        if job.token.is_cancelled() || !key.source_is_current() {
            return None;
        }
        #[cfg(test)]
        self.observe(TestPhase::BeforeCollect, Some(&job.target));
        let request = RequestContext::local();
        let context = EngineContext::new(self.engine.as_ref(), &request);
        let input = PreparedInput::load_until(
            bindings,
            WORKING_ROWS,
            &|| {
                let cancelled = job.token.is_cancelled();
                #[cfg(test)]
                if !cancelled {
                    self.observe(TestPhase::CollectEntered, Some(&job.target));
                }
                cancelled
            },
            context,
        );
        #[cfg(test)]
        if !matches!(&input, Ok(None)) {
            self.observe(TestPhase::CollectReturned, Some(&job.target));
        }
        input.ok().flatten().map(|input| Entry {
            target: job.target.clone(),
            key,
            attempt,
            input: Arc::new(input),
        })
    }

    #[cfg(test)]
    fn complete(
        &self,
        session: &SessionLock,
        generation: u64,
        token: &PreparationToken,
        entry: Option<Entry>,
    ) {
        let entry = entry.and_then(Entry::revalidate);
        self.complete_checked(session, generation, token, entry);
    }

    fn complete_checked(
        &self,
        session: &SessionLock,
        generation: u64,
        token: &PreparationToken,
        entry: Option<RevalidatedEntry>,
    ) {
        let session = session.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = entry.filter(|RevalidatedEntry(entry)| entry.key.matches_session(&session));
        let mut state = self.lock();
        let outcome = state.queue.finish(token);
        if outcome == Completion::Publishable
            && state.accepts(generation)
            && let Some(RevalidatedEntry(entry)) = entry
        {
            state.store(entry);
        }
        self.changed.notify_all();
    }

    fn publish(
        &self,
        session: &MutexGuard<'_, Session>,
        generation: u64,
        RevalidatedEntry(entry): RevalidatedEntry,
    ) {
        if !entry.key.matches_session(session) {
            return;
        }
        let mut state = self.lock();
        if state.accepts(generation) {
            state.store(entry);
            self.changed.notify_all();
        }
    }

    fn read(
        &self,
        generation: u64,
        target: &NodeId,
        key: &Key,
        join: bool,
    ) -> Option<Arc<PreparedInput>> {
        if join && !key.source_is_current() {
            return None;
        }
        let deadline = Instant::now() + JOIN_LIMIT;
        let mut state = self.lock();
        if !state.accepts(generation) {
            return None;
        }
        state.remember(target);
        let token = join.then(|| state.queue.matching(target, key)).flatten();
        loop {
            if !state.accepts(generation) {
                return None;
            }
            if let Some(input) = state.ready(target, key) {
                drop(state);
                return key.source_is_current().then_some(input);
            }
            if token.is_none() || state.queue.matching(target, key) != token {
                return None;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                #[cfg(test)]
                self.observe(TestPhase::WaitTimedOut, Some(target));
                return None;
            }
            #[cfg(test)]
            self.observe(TestPhase::Waiting, Some(target));
            (state, _) = self
                .changed
                .wait_timeout(state, remaining)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// The input identity belonging to a particular request snapshot.
pub(crate) struct Request {
    generation: u64,
    target: NodeId,
    key: Option<Key>,
}

impl Request {
    pub(crate) fn new(snapshot: &Session, generation: u64, target: &NodeId) -> Self {
        Self {
            generation,
            target: target.clone(),
            key: Key::read(snapshot, target),
        }
    }

    pub(super) const fn target(&self) -> &NodeId {
        &self.target
    }

    pub(crate) fn ready(&self, workspace: &Workspace, join: bool) -> Option<Arc<PreparedInput>> {
        workspace
            .preparations()
            .read(self.generation, &self.target, self.key.as_ref()?, join)
    }

    /// Collects rows for a foreground request, leaving publication to its caller.
    pub(crate) fn invalidate_ready(&self, workspace: &Workspace, observed: &Arc<PreparedInput>) {
        let Some(key) = &self.key else {
            return;
        };
        let actor = workspace.preparations();
        let mut state = actor.lock();
        if !state.accepts(self.generation) {
            return;
        }
        // Fence earlier candidates even if the observed input has already left the cache.
        state.attempt += 1;
        if let Some(index) = state.ready.iter().position(|entry| {
            entry.target == self.target && &entry.key == key && Arc::ptr_eq(&entry.input, observed)
        }) {
            state.ready.remove(index);
            actor.changed.notify_all();
        }
    }

    pub(super) fn seed(
        self,
        attempt: u64,
        bindings: &Bindings,
        context: EngineContext<'_>,
    ) -> Result<Option<Seed>, ErrorView> {
        let Some(key) = self.key.filter(Key::source_is_current) else {
            return Ok(None);
        };
        Ok(Some(Seed {
            generation: self.generation,
            entry: Entry {
                target: self.target,
                key,
                attempt,
                input: Arc::new(PreparedInput::load(bindings, WORKING_ROWS, context)?),
            },
        }))
    }
}

/// A foreground collection that can be published after its report succeeds.
pub(super) struct Seed {
    generation: u64,
    entry: Entry,
}

impl Seed {
    pub(super) fn input(&self) -> &PreparedInput {
        self.entry.input.as_ref()
    }

    pub(super) fn revalidate(self) -> Option<CheckedSeed> {
        Some(CheckedSeed {
            generation: self.generation,
            entry: self.entry.revalidate()?,
        })
    }
}

/// Prepared input whose file observation was rechecked outside the session lock.
pub(super) struct CheckedSeed {
    generation: u64,
    entry: RevalidatedEntry,
}

impl CheckedSeed {
    pub(super) fn publish(self, workspace: &Workspace, session: &MutexGuard<'_, Session>) {
        workspace
            .preparations()
            .publish(session, self.generation, self.entry);
    }
}

#[cfg(all(test, unix))]
mod tests;
