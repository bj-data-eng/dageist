//! When a worker generation next needs attention: the idle cutoff, the release, the
//! terminal grace and the expiry of a call.

use super::{
    CallRecord, GraceKind, IdleCutoff, Session, TERMINAL_REPLY_GRACE, TerminalGrace,
    WORKER_IDLE_BUDGET, WritePhase, WriteRole,
};
use crate::failure::Failure;
use crate::frames::IdleActivity;
use crate::pipes::{Incoming, ReplyScope};
use crate::request::Command;
use dageist_engine_contract::wire::{ControlBody, StreamId};
use std::future::pending;
use tokio::sync::mpsc;
use tokio::time::Instant;

impl IdleCutoff {
    pub(super) fn observe(
        &mut self,
        now: Instant,
        activity: Option<IdleActivity>,
    ) -> Option<Instant> {
        let Some(activity) = activity else {
            self.0 = None;
            return None;
        };
        if let Some((previous, cutoff)) = self.0
            && previous == activity
        {
            return Some(cutoff);
        }
        let cutoff = now + WORKER_IDLE_BUDGET;
        self.0 = Some((activity, cutoff));
        Some(cutoff)
    }

    pub(super) fn reached(&self, now: Instant) -> Option<IdleActivity> {
        self.0
            .filter(|(_, cutoff)| now >= *cutoff)
            .map(|(activity, _)| activity)
    }
}

impl Session {
    pub(super) fn expired_scope(&self) -> Option<ReplyScope> {
        self.calls
            .iter()
            .filter(|(_, call)| {
                call.phase != WritePhase::OpeningExpired && call.owner.state.failure().is_some()
            })
            .min_by_key(|(scope, call)| (call.owner.state.deadline(), scope.id.get()))
            .map(|(&scope, _)| scope)
    }

    pub(super) fn release_deadline(&self) -> Option<Instant> {
        match self.write.as_ref()?.role {
            WriteRole::Release(deadline) => Some(deadline),
            _ => None,
        }
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        let deadline = |call: &CallRecord| Instant::from_std(call.owner.state.deadline());
        if let Some(grace) = &self.grace {
            return Some(grace.deadline.min(deadline(&self.calls[&grace.scope])));
        }
        self.calls
            .values()
            .filter(|call| call.phase != WritePhase::OpeningExpired)
            .map(deadline)
            .chain(self.release_deadline())
            .min()
    }

    pub(super) fn can_write(&self) -> bool {
        self.write.is_none() && self.grace.is_none() && !self.pipes.stdout_closed()
    }

    /// Whether the worker has no work in flight, the question of its memory aside.
    ///
    /// That question is not work, and is not waited for: the worker retires at the end of the
    /// minute without any other, however often it is asked, and the question that is open then
    /// ends with the generation. Writing it, too, is not what an idle worker is kept from; no test
    /// holds that write open, as it is a frame of a few bytes, so the reading of `write` here is
    /// held by the idle tests that poll the memory, which write it again and again.
    pub(super) fn can_idle(&self, inbox: &mpsc::Receiver<Command>) -> bool {
        let writing_only_a_probe = self.write.as_ref().is_none_or(|write| {
            matches!(write.role, WriteRole::Opening(scope)
                if self.calls.get(&scope).is_some_and(CallRecord::is_probe))
        });
        self.calls.values().all(CallRecord::is_probe)
            && writing_only_a_probe
            && self.grace.is_none()
            && !self.pipes.stdout_closed()
            && inbox.is_empty()
    }

    /// How many calls hold a slot of the calls, which the question of the worker's memory does
    /// not.
    pub(super) fn query_calls(&self) -> usize {
        self.calls.values().filter(|call| !call.is_probe()).count()
    }

    /// Whether a question of the worker's memory is open, or its caller stopped waiting and the
    /// worker has not answered it.
    pub(super) fn probe_open(&self) -> bool {
        self.ended_probe.is_some() || self.calls.values().any(CallRecord::is_probe)
    }
}

impl GraceKind {
    pub(super) fn matches_expiry(self, scope: ReplyScope, notice: Option<StreamId>) -> bool {
        matches!(self, Self::StreamedWrite { attempt, stream } if attempt == scope && notice == Some(stream))
    }

    pub(super) fn is_stream_attempt(self, scope: ReplyScope) -> bool {
        matches!(self, Self::StreamedWrite { attempt, .. } if attempt == scope)
    }
}

pub(super) fn transfer_expiry(incoming: &Incoming) -> Option<StreamId> {
    match incoming {
        Incoming::Control(control) => match control.body() {
            ControlBody::TransferExpired { stream } => Some(*stream),
            _ => None,
        },
        _ => None,
    }
}

impl TerminalGrace {
    pub(super) fn new(scope: ReplyScope, kind: GraceKind, failure: Failure) -> Self {
        Self {
            scope,
            kind,
            deadline: Instant::now() + TERMINAL_REPLY_GRACE,
            failure,
        }
    }
}

pub(super) async fn wait_until(deadline: Option<Instant>) {
    if let Some(deadline) = deadline {
        tokio::time::sleep_until(deadline).await;
    } else {
        pending().await
    }
}
