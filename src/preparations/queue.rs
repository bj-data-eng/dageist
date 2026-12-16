//! Workspace-local scheduling for prepared document input.
//!
//! The caller serializes transitions under one workspace lock and supplies accepted save times.
//! It owns the worker, condition variable, exact live-key recheck, and cache publication.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

/// Give successive relevant saves time to coalesce before walking the graph again.
const QUIET_PERIOD: Duration = Duration::from_millis(200);
/// The maximum number of targets retained for the next batch, or admitted in one batch.
const TARGET_LIMIT: usize = 16;

#[derive(Clone)]
pub(super) struct WorkerToken(Arc<()>);

#[derive(Clone, Debug)]
pub(super) struct PreparationToken(Arc<AtomicBool>);

impl PreparationToken {
    pub(super) fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}

impl PartialEq for PreparationToken {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for PreparationToken {}

pub(super) struct Preparation<T> {
    pub(super) target: T,
    pub(super) token: PreparationToken,
}

pub(super) enum WorkerAction<T> {
    WaitUntil(Instant),
    Prepare(Vec<Preparation<T>>),
    /// A prior batch still has reservations outstanding.
    Busy,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Completion {
    /// A registered reservation was current. Publication still needs the caller's live-key check.
    Publishable,
    /// The reservation was retired because it was cancelled or had no registered key.
    Discarded,
    /// The token held no live reservation and no state changed.
    Ignored,
}

struct Pending<T> {
    target: T,
    ready_at: Instant,
}

struct Active<T, K> {
    target: T,
    token: PreparationToken,
    key: Option<K>,
}

enum Worker {
    Idle,
    Claimed(WorkerToken),
    Retired,
}

pub(super) struct PreparationQueue<T, K> {
    worker: Worker,
    pending: Vec<Pending<T>>,
    active: Vec<Active<T, K>>,
}

impl<T, K> Default for PreparationQueue<T, K> {
    fn default() -> Self {
        Self {
            worker: Worker::Idle,
            pending: Vec::new(),
            active: Vec::new(),
        }
    }
}

impl<T: Clone + Eq, K: PartialEq> PreparationQueue<T, K> {
    /// Record a relevant accepted save and supersede any earlier reservation for this target.
    ///
    /// At the pending limit, already queued targets keep their positions. A newly affected target
    /// can still prepare through the ordinary foreground path.
    pub(super) fn schedule(&mut self, target: T, saved_at: Instant) {
        if matches!(self.worker, Worker::Retired) {
            return;
        }
        if let Some(active) = self.active.iter().find(|active| active.target == target) {
            active.token.cancel();
        }
        let ready_at = saved_at + QUIET_PERIOD;
        if let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.target == target)
        {
            pending.ready_at = pending.ready_at.max(ready_at);
        } else if self.pending.len() < TARGET_LIMIT {
            self.pending.push(Pending { target, ready_at });
        }
    }

    /// Give one worker ownership of pending work.
    pub(super) fn claim_worker(&mut self) -> Option<WorkerToken> {
        if self.pending.is_empty() || !matches!(self.worker, Worker::Idle) {
            return None;
        }
        let token = WorkerToken(Arc::new(()));
        self.worker = Worker::Claimed(token.clone());
        Some(token)
    }

    /// Admit the ready targets and reserve their cancellation tokens before taking a snapshot.
    pub(super) fn poll(&mut self, worker: &WorkerToken, now: Instant) -> WorkerAction<T> {
        if !self.owns_worker(worker) {
            return WorkerAction::Stop;
        }
        if !self.active.is_empty() {
            return WorkerAction::Busy;
        }
        let Some(earliest) = self.pending.iter().map(|pending| pending.ready_at).min() else {
            self.worker = Worker::Idle;
            return WorkerAction::Stop;
        };
        if now < earliest {
            return WorkerAction::WaitUntil(earliest);
        }

        let mut batch = Vec::new();
        for pending in self
            .pending
            .extract_if(.., |pending| pending.ready_at <= now)
        {
            let token = PreparationToken(Arc::new(AtomicBool::new(false)));
            self.active.push(Active {
                target: pending.target.clone(),
                token: token.clone(),
                key: None,
            });
            batch.push(Preparation {
                target: pending.target,
                token,
            });
        }
        WorkerAction::Prepare(batch)
    }

    /// Advertise the exact key once the worker has established it from its admitted snapshot.
    pub(super) fn register_key(&mut self, token: &PreparationToken, key: K) -> bool {
        let Some(active) = self.active.iter_mut().find(|active| &active.token == token) else {
            return false;
        };
        if active.token.is_cancelled() || active.key.is_some() {
            return false;
        }
        active.key = Some(key);
        true
    }

    /// Targets queued or reserved for preparation. A superseded target can appear in both.
    pub(super) fn targets(&self) -> impl Iterator<Item = &T> {
        self.pending
            .iter()
            .map(|pending| &pending.target)
            .chain(self.active.iter().map(|active| &active.target))
    }

    /// Return the registered input key for the target's uncancelled reservation.
    #[cfg(test)]
    pub(super) fn registered_key(&self, target: &T) -> Option<&K> {
        self.active
            .iter()
            .find(|active| &active.target == target && !active.token.is_cancelled())
            .and_then(|active| active.key.as_ref())
    }

    /// Return the current registered reservation for a foreground request's exact input key.
    pub(super) fn matching(&self, target: &T, key: &K) -> Option<PreparationToken> {
        self.active
            .iter()
            .find(|active| {
                &active.target == target
                    && active.key.as_ref() == Some(key)
                    && !active.token.is_cancelled()
            })
            .map(|active| active.token.clone())
    }

    /// Remove the exact reservation and decide whether its result remains eligible to publish.
    pub(super) fn finish(&mut self, token: &PreparationToken) -> Completion {
        let Some(index) = self.active.iter().position(|active| &active.token == token) else {
            return Completion::Ignored;
        };
        let active = self.active.swap_remove(index);
        if active.token.is_cancelled() || active.key.is_none() {
            Completion::Discarded
        } else {
            Completion::Publishable
        }
    }

    /// Release an owner after a failed spawn or abnormal worker exit, preserving pending work.
    pub(super) fn release_worker(&mut self, worker: &WorkerToken) -> bool {
        if !self.owns_worker(worker) {
            return false;
        }
        self.cancel_active();
        self.worker = Worker::Idle;
        true
    }

    /// Clear a replaced session's work while letting its worker drain any native collection.
    pub(super) fn reset(&mut self) {
        self.pending.clear();
        self.cancel_active();
    }

    /// Cancel active work and permanently retire this workspace's queue.
    pub(super) fn retire(&mut self) {
        self.reset();
        self.worker = Worker::Retired;
    }

    fn owns_worker(&self, worker: &WorkerToken) -> bool {
        matches!(&self.worker, Worker::Claimed(current) if Arc::ptr_eq(&current.0, &worker.0))
    }

    fn cancel_active(&mut self) {
        for active in self.active.drain(..) {
            active.token.cancel();
        }
    }
}

#[cfg(test)]
mod campaign;

#[cfg(test)]
mod tests {
    use super::*;

    type Queue = PreparationQueue<u8, u8>;

    fn ready(queue: &mut Queue, worker: &WorkerToken, now: Instant) -> Vec<Preparation<u8>> {
        let WorkerAction::Prepare(batch) = queue.poll(worker, now) else {
            panic!("expected a ready batch");
        };
        batch
    }

    #[test]
    fn saves_move_only_the_affected_targets_deadline() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut queue = Queue::default();
        queue.schedule(1, at(0));
        queue.schedule(2, at(80));
        queue.schedule(1, at(150));
        let worker = queue.claim_worker().expect("one worker");

        assert!(matches!(
            queue.poll(&worker, at(279)),
            WorkerAction::WaitUntil(deadline) if deadline == at(280)
        ));
        let first = ready(&mut queue, &worker, at(280));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].target, 2);
        assert_eq!(queue.finish(&first[0].token), Completion::Discarded);
        assert!(matches!(
            queue.poll(&worker, at(349)),
            WorkerAction::WaitUntil(deadline) if deadline == at(350)
        ));
        let second = ready(&mut queue, &worker, at(350));
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].target, 1);
        assert_eq!(queue.finish(&second[0].token), Completion::Discarded);
        assert!(matches!(queue.poll(&worker, at(350)), WorkerAction::Stop));
        assert!(queue.claim_worker().is_none());
    }

    #[test]
    fn a_save_before_registration_invalidates_the_admitted_reservation() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut queue = Queue::default();
        queue.schedule(1, at(0));
        let worker = queue.claim_worker().expect("one worker");
        let old = ready(&mut queue, &worker, at(200)).pop().unwrap().token;
        queue.schedule(1, at(250));

        assert!(old.is_cancelled());
        assert!(!queue.register_key(&old, 10));
        assert_eq!(queue.matching(&1, &10), None);
        assert!(matches!(queue.poll(&worker, at(500)), WorkerAction::Busy));
        assert!(queue.claim_worker().is_none());
        assert_eq!(queue.finish(&old), Completion::Discarded);

        let new = ready(&mut queue, &worker, at(500)).pop().unwrap().token;
        assert!(queue.register_key(&new, 11));
        assert_eq!(queue.finish(&old), Completion::Ignored);
        assert_eq!(queue.matching(&1, &11), Some(new.clone()));
        assert_eq!(queue.finish(&new), Completion::Publishable);
        assert_eq!(queue.matching(&1, &11), None);
    }

    #[test]
    fn foreground_matches_only_the_active_registered_key() {
        let start = Instant::now();
        let mut queue = Queue::default();
        queue.schedule(1, start);
        assert_eq!(queue.matching(&1, &10), None);
        let worker = queue.claim_worker().expect("one worker");
        let admitted = ready(&mut queue, &worker, start + Duration::from_millis(200));
        let token = &admitted[0].token;
        assert_eq!(queue.matching(&1, &10), None);
        assert!(queue.register_key(token, 10));
        assert!(!queue.register_key(token, 11));
        assert_eq!(queue.matching(&1, &11), None);
        assert_eq!(queue.matching(&2, &10), None);
        let waiter = queue.matching(&1, &10).expect("the exact key");

        queue.schedule(1, start + Duration::from_millis(201));
        assert!(waiter.is_cancelled());
        assert_eq!(queue.matching(&1, &10), None);
        assert_eq!(queue.finish(token), Completion::Discarded);
    }

    #[test]
    fn reset_cancels_old_work_while_the_single_worker_drains() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut queue = Queue::default();
        queue.schedule(1, at(0));
        queue.schedule(2, at(100));
        let worker = queue.claim_worker().expect("one worker");
        let old = ready(&mut queue, &worker, at(200)).pop().unwrap().token;
        assert!(queue.register_key(&old, 10));

        queue.reset();
        assert!(old.is_cancelled());
        assert_eq!(queue.matching(&1, &10), None);
        queue.schedule(1, at(210));
        assert!(queue.claim_worker().is_none());
        assert_eq!(queue.finish(&old), Completion::Ignored);
        assert!(matches!(
            queue.poll(&worker, at(409)),
            WorkerAction::WaitUntil(deadline) if deadline == at(410)
        ));

        let batch = ready(&mut queue, &worker, at(410));
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].target, 1);
        let new = &batch[0].token;
        assert!(queue.register_key(new, 10));
        assert_eq!(queue.finish(&old), Completion::Ignored);
        assert_eq!(queue.finish(new), Completion::Publishable);
    }

    #[test]
    fn worker_release_preserves_a_bounded_pending_batch() {
        let start = Instant::now();
        let mut queue = Queue::default();
        queue.schedule(99, start);
        let old_worker = queue.claim_worker().expect("one worker");
        let now = start + Duration::from_millis(200);
        let old = ready(&mut queue, &old_worker, now).pop().unwrap().token;
        for target in 0..18 {
            queue.schedule(target, now);
        }

        assert!(queue.release_worker(&old_worker));
        assert!(old.is_cancelled());
        let new_worker = queue.claim_worker().expect("pending work");
        assert!(!queue.release_worker(&old_worker));
        let now = now + Duration::from_millis(200);
        assert!(matches!(queue.poll(&old_worker, now), WorkerAction::Stop));
        let batch = ready(&mut queue, &new_worker, now);
        assert_eq!(
            batch.iter().map(|work| work.target).collect::<Vec<_>>(),
            (0..16).collect::<Vec<_>>()
        );
        assert!(queue.claim_worker().is_none());
        assert_eq!(queue.finish(&old), Completion::Ignored);
    }

    #[test]
    fn retirement_discards_work_and_disallows_new_owners() {
        let start = Instant::now();
        let mut queue = Queue::default();
        queue.schedule(1, start);
        let worker = queue.claim_worker().expect("one worker");
        let now = start + Duration::from_millis(200);
        let token = ready(&mut queue, &worker, now).pop().unwrap().token;
        assert!(queue.register_key(&token, 10));
        queue.schedule(2, now);

        queue.retire();
        assert!(token.is_cancelled());
        assert_eq!(queue.matching(&1, &10), None);
        assert_eq!(queue.finish(&token), Completion::Ignored);
        assert!(matches!(queue.poll(&worker, now), WorkerAction::Stop));
        queue.reset();
        queue.schedule(3, now);
        assert!(queue.claim_worker().is_none());
    }
}
