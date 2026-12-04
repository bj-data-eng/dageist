//! Ending the calls of a worker generation that is retired.

use super::{Retirement, Session};
use crate::failure::{Failure, WorkerFailure};
use crate::frames::FrameLeases;
use crate::request::Command;
use dageist_engine_contract::wire::{Epoch, RequestId};
use std::collections::VecDeque;
use tokio::sync::mpsc;

impl Retirement {
    pub(super) fn generation(cause: Failure) -> Self {
        Self {
            cause,
            permit: None,
            popped_ready: None,
            replay: false,
        }
    }
}

pub(super) fn retired(epoch: Epoch, id: Option<RequestId>) -> Failure {
    Failure::from(WorkerFailure::GenerationRetired).correlated(epoch, id)
}

pub(super) fn fail_waiting(inbox: &mut mpsc::Receiver<Command>, failure: &Failure) {
    let waiting = inbox.len();
    fail_waiting_snapshot(inbox, waiting, failure);
}

pub(super) fn fail_waiting_snapshot(
    inbox: &mut mpsc::Receiver<Command>,
    waiting: usize,
    failure: &Failure,
) {
    for _ in 0..waiting {
        if let Ok(command) = inbox.try_recv() {
            let _ = command.reply.send(Err(failure.clone()));
        }
    }
}

/// Ends the calls of a worker generation that is retired. Each running or waiting call is failed,
/// unless `replays` is given: then a call that can be asked of another worker is put there, and
/// the calls that were waiting stay in the inbox for the next worker.
pub(super) fn retire_waiting(
    session: Option<&mut Session>,
    inbox: &mut mpsc::Receiver<Command>,
    frames: &FrameLeases,
    waiting_failure: &Failure,
    sent_failure: &Failure,
    popped_ready: Option<&Command>,
    mut replays: Option<&mut VecDeque<Command>>,
) {
    let waiting = inbox.len();
    let mut waiting_failure = waiting_failure.clone();
    if let Some(session) = session {
        let epoch = session.ready.epoch;
        frames.retire_failed(epoch);
        waiting_failure = waiting_failure.after_retirement(epoch);
        let sent_failure = sent_failure.clone().after_retirement(epoch);
        // The calls are asked again in the order they were admitted.
        let mut calls = session.calls.drain().collect::<Vec<_>>();
        calls.sort_by_key(|(scope, _)| scope.id.get());
        for (_, mut call) in calls {
            if let Some(replays) = replays.as_deref_mut()
                && call.is_replayable()
            {
                replays.push_back(call.replay());
                continue;
            }
            let failure = if call.owner.state.may_have_written() {
                &sent_failure
            } else {
                &waiting_failure
            };
            if let Some(document) = &mut call.document {
                document.fail_children(|| failure.clone().into());
            }
            let _ = call.owner.reply.send(Err(failure.clone()));
        }
    }
    if replays.is_none() {
        fail_waiting_snapshot(inbox, waiting, &waiting_failure);
    }
    if let Some(ready) = popped_ready {
        let _ = ready.reply.send(Err(waiting_failure.clone()));
    }
}
