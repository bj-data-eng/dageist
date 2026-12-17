//! What a worker generation does with what it reads and with what it has written.

use super::calls::stopped_response;
use super::deadlines::transfer_expiry;
use super::replies::decode_call_reply;
use super::{
    CallOwner, CallRecord, EndedProbe, GraceKind, Receipt, Retirement, Session, TerminalGrace,
    WritePhase, WriteRole,
};
use crate::failure::{Failure, ProtocolViolation, WorkerFailure};
use crate::frames::FrameLeases;
use crate::pipes::{CallSignal, Incoming, ReplyScope, WriteReceipt};
use dageist_engine_contract::wire::{ControlBody, StoppableCall, WireReply};
use std::sync::Arc;

impl Session {
    pub(super) fn observe(
        &mut self,
        incoming: Result<Incoming, WorkerFailure>,
        frames: &Arc<FrameLeases>,
    ) -> Option<Retirement> {
        let incoming = match incoming {
            Ok(incoming) => incoming,
            Err(fault) => return self.read_fault(fault, frames),
        };
        let scope = match &incoming {
            Incoming::Control(control) => control.request_id().map(|id| ReplyScope {
                epoch: control.epoch(),
                id,
            }),
            Incoming::Block { epoch, id, .. } => Some(ReplyScope {
                epoch: *epoch,
                id: *id,
            }),
        };
        let incoming = match incoming {
            Incoming::Control(control) if matches!(control.body(), ControlBody::Walk(_)) => {
                let ControlBody::Walk(turn) = control.into_body() else {
                    unreachable!("a checked Walk control");
                };
                return self.observe_walk(scope.expect("a checked Walk scope"), turn, frames);
            }
            incoming => incoming,
        };
        if let Some(parent) = scope.and_then(|scope| self.child_owner(scope)) {
            return self.observe_child(parent, incoming, frames);
        }
        if scope.is_some_and(|scope| {
            self.ended_probe
                .as_ref()
                .is_some_and(|ended| ended.scope == scope)
        }) {
            return self.drop_late_answer(&incoming);
        }
        let Some((scope, call)) =
            scope.and_then(|scope| self.calls.get_mut(&scope).map(|call| (scope, call)))
        else {
            let violation = if !self.calls.is_empty() {
                ProtocolViolation::UnrequestedReply
            } else if self.release_deadline().is_some() {
                ProtocolViolation::ReplyToRelease
            } else {
                ProtocolViolation::UnsolicitedMessage
            };
            if self.grace.is_some() {
                return self.finish_grace(frames);
            }
            return Some(self.generation_retirement(WorkerFailure::Protocol(violation).into()));
        };
        let reusable = call.reusable();
        if reusable == Some(StoppableCall::WorkingRows) {
            call.owner.state.close_stop();
        }
        let expiry_notice = transfer_expiry(&incoming);
        let result = decode_call_reply(
            incoming,
            &call.request,
            &call.owner.state,
            frames,
            &mut self.last_frame_token,
            call.question_key.as_ref(),
        );
        if reusable == Some(StoppableCall::SchemaResolution) && result.is_ok() {
            call.owner.state.close_stop();
        }
        if let Some(grace) = &self.grace {
            if scope != grace.scope {
                return match result {
                    Ok((answer, _)) => {
                        call.observed = Some(answer);
                        None
                    }
                    Err(Failure::Deadline) => None,
                    Err(_) => self.finish_grace(frames),
                };
            }
            let kind = grace.kind;
            return match (kind, result) {
                (kind, Err(Failure::Deadline)) if kind.matches_expiry(scope, expiry_notice) => {
                    self.grace = None;
                    self.fail_call(scope, Failure::Deadline, frames)
                }
                (GraceKind::Stop, Ok((answer, true))) => {
                    self.grace = None;
                    call.observed = Some(answer);
                    self.finish_observed(scope, true, frames)
                }
                (_, result) => {
                    if let Ok((answer, _)) = result {
                        call.observed = Some(answer);
                    }
                    self.finish_grace(frames)
                }
            };
        }
        match result {
            Ok((answer, retires)) => {
                call.observed = Some(answer);
                if retires {
                    return self.finish_observed(scope, true, frames);
                }
                None
            }
            Err(failure) => self.fail_call(scope, failure, frames),
        }
    }

    /// Reads the answer of a worker to a question of its memory that was given up, which is the
    /// answer that was expected and is not wanted, and frees the slot of the question.
    fn drop_late_answer(&mut self, incoming: &Incoming) -> Option<Retirement> {
        let answered = matches!(
            incoming,
            Incoming::Control(control)
                if matches!(control.body(), ControlBody::Reply(WireReply::Memory(_)))
        );
        if !answered {
            return Some(self.generation_retirement(
                WorkerFailure::Protocol(ProtocolViolation::MemoryReplyNotMemory).into(),
            ));
        }
        self.ended_probe = None;
        None
    }

    /// Ends a question of the worker's memory that its caller stopped waiting for.
    ///
    /// The worker is not retired for it: it is not the work of a call, and a worker that has not
    /// answered it may answer it late. When its question was written, the reservation and the slot
    /// stay as [`EndedProbe`] until the answer is read or the generation ends, so that a reading
    /// asked in the meantime reports no count and does not ask again.
    pub(super) fn end_probe(&mut self, scope: ReplyScope, local: Failure) -> Option<Retirement> {
        let call = self
            .calls
            .get_mut(&scope)
            .expect("the question being ended");
        if matches!(self.write.as_ref().map(|write| write.role), Some(WriteRole::Opening(open)) if open == scope)
        {
            // Its write has not ended, and ends the question when it does.
            call.phase = WritePhase::OpeningExpired;
            return None;
        }
        let CallRecord {
            owner, reservation, ..
        } = self.calls.remove(&scope).expect("the question being ended");
        let CallOwner {
            state,
            reply,
            permit,
        } = owner;
        let _ = reply.send(Err(local));
        if state.may_have_written() {
            self.ended_probe = Some(EndedProbe {
                scope,
                _reservation: reservation,
                _slot: permit,
            });
        }
        None
    }

    fn read_fault(&mut self, error: WorkerFailure, frames: &FrameLeases) -> Option<Retirement> {
        if self.grace.is_some() {
            return self.finish_grace(frames);
        }
        let scope = match error.correlation() {
            Some((epoch, Some(id))) => Some(ReplyScope { epoch, id }),
            Some((_, None)) => None,
            None => {
                // Only unframed transport faults lack an explicit scope.
                self.calls.iter().next().and_then(|(&scope, call)| {
                    (self.calls.len() == 1
                        && call.owner.state.may_have_written()
                        && call.document.as_ref().is_none_or(|doc| doc.child.is_none()))
                    .then_some(scope)
                })
            }
        };
        if let Some(scope) = scope {
            if self.calls.contains_key(&scope) {
                return self.fail_call(scope, error.into(), frames);
            }
            if let Some(parent) = self.child_owner(scope) {
                return self.fail_call(parent, error.into(), frames);
            }
        }
        Some(self.generation_retirement(error.into()))
    }

    pub(super) fn generation_retirement(&self, failure: Failure) -> Retirement {
        Retirement::generation(failure.correlated(self.ready.epoch, None))
    }

    pub(super) fn written(&mut self, result: Receipt, frames: &FrameLeases) -> Option<Retirement> {
        let role = self.write.take().expect("an outstanding worker write").role;
        let scope = match role {
            WriteRole::Child(scope, turn) => {
                return self.child_opened(scope, turn, result, frames);
            }
            WriteRole::Opening(scope)
            | WriteRole::Signal(scope, _)
            | WriteRole::Decide(scope, _) => scope,
            WriteRole::Release(_) => {
                return result
                    .and_then(|receipt| {
                        receipt.require(
                            WriteReceipt::Release(self.ready.epoch),
                            "sent worker release",
                        )
                    })
                    .err()
                    .map(|failure| self.generation_retirement(failure));
            }
        };
        let call = self
            .calls
            .get_mut(&scope)
            .expect("a call owns the outstanding write");
        // A write of a probe that failed retires the worker whether or not the probe had expired
        // by then: the expiry is the caller's, and the failed write is not.
        if call.is_probe()
            && call.owner.state.may_have_written()
            && let Err(failure) = &result
        {
            return self.fail_call(scope, failure.clone(), frames);
        }
        if let Some(failure) = call.owner.state.latch_failure() {
            if call.owner.state.may_have_written() {
                return self.fail_call(scope, failure, frames);
            }
            return self.finish_call(scope, Err(failure), None, frames);
        }
        let observed = call.observed.is_some();
        let result = match (role, result) {
            (WriteRole::Opening(_), Ok(WriteReceipt::Stopped(stopped)))
                if stopped == scope && !observed && call.owner.state.stopped_before_write() =>
            {
                let kind = call.reusable().expect("an unclaimed reusable operation");
                return self.finish_call(scope, Ok(stopped_response(kind)), None, frames);
            }
            (WriteRole::Opening(_), Ok(receipt)) => receipt
                .require(WriteReceipt::Open(scope), "sent worker operation")
                .map(|()| call.phase = WritePhase::Open),
            (WriteRole::Signal(_, signal @ CallSignal::Stop(_)), Ok(receipt)) => receipt
                .require(WriteReceipt::Signal(scope, signal), "sent cooperative stop")
                .map(|()| call.phase = WritePhase::Stopped),
            (WriteRole::Signal(_, signal @ CallSignal::Settle(_)), Ok(receipt)) => {
                match receipt.require(WriteReceipt::Signal(scope, signal), "sent settlement") {
                    Ok(()) => return self.finish_observed(scope, false, frames),
                    Err(failure) => Err(failure),
                }
            }
            (WriteRole::Decide(_, ordinal), Ok(WriteReceipt::DecideStopped(id, turn)))
                if (id, turn) == (scope, ordinal) && call.owner.state.stop_requested() =>
            {
                call.document
                    .as_mut()
                    .expect("the withheld decision owner")
                    .withhold_decision(ordinal)
            }
            (WriteRole::Decide(_, ordinal), Ok(receipt)) => call
                .document
                .as_mut()
                .expect("the document receipt owner")
                .acknowledge(scope, ordinal, receipt),
            (WriteRole::Decide(_, ordinal), Err(failure)) => {
                if !observed
                    && matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Io(..)))
                    && let Some(stream) = call
                        .document
                        .as_ref()
                        .and_then(|document| document.pending_decision(ordinal))
                        .and_then(|decision| decision.claim.publication().flatten())
                {
                    self.grace = Some(TerminalGrace::new(
                        scope,
                        GraceKind::StreamedWrite {
                            attempt: scope,
                            stream,
                        },
                        failure,
                    ));
                    return None;
                }
                Err(failure)
            }
            (WriteRole::Opening(_), Err(failure)) => {
                if let Failure::Backend(cause) = &failure
                    && matches!(cause.as_ref(), WorkerFailure::Io(..))
                {
                    if let Some((expected, received)) = call.reservation.unfinished_block() {
                        let failure = WorkerFailure::BlockIncomplete {
                            expected,
                            received,
                            cause: Some(Arc::clone(cause)),
                        };
                        return self.fail_call(scope, failure.into(), frames);
                    }
                    if !observed && let Some(stream) = call.owner.state.sent_stream() {
                        self.grace = Some(TerminalGrace::new(
                            scope,
                            GraceKind::StreamedWrite {
                                attempt: scope,
                                stream,
                            },
                            failure,
                        ));
                        return None;
                    }
                }
                Err(failure)
            }
            (WriteRole::Signal(_, CallSignal::Stop(_)), Err(failure)) if !observed => {
                self.grace = Some(TerminalGrace::new(scope, GraceKind::Stop, failure));
                return None;
            }
            (_, Err(failure)) => Err(failure),
            (WriteRole::Release(_) | WriteRole::Child(..), Ok(_)) => {
                unreachable!("a public writer role")
            }
        };
        result
            .err()
            .and_then(|failure| self.fail_call(scope, failure, frames))
    }

    pub(super) fn finish_grace(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        let TerminalGrace { scope, failure, .. } =
            self.grace.take().expect("an active terminal grace");
        self.fail_call(scope, failure, frames)
    }
}
