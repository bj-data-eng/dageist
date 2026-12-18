//! The document turns of a call: the children it opens, what they ask and when they end.

use super::deadlines::transfer_expiry;
use super::replies::decode_call_reply;
use super::retirement::retired;
use super::{
    ChildProgress, DocumentChild, GraceKind, PendingDecision, Receipt, Retirement, Session,
    TerminalGrace, WritePhase, WriteRole,
};
use crate::document::{
    ChildOperation, ChildRequest, ObservedWalk, TurnAction, stopped_schema_resolution_child,
};
use crate::failure::{Failure, WorkerFailure};
use crate::frames::FrameLeases;
use crate::pipes::{Incoming, Outgoing, PreparedRequest, ReplyScope, WriteReceipt};
use crate::pure_answers::QuestionKey;
use crate::questions::engine_error;
use crate::request::Response;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    WireContinuation, WireDocumentTurn, WireInput, WireOperation, WireWalkTurn,
};
use std::sync::Arc;

impl Session {
    pub(super) fn handoff_documents(&mut self) -> Option<(ReplyScope, Failure)> {
        for (&scope, call) in &mut self.calls {
            let Some(document) = &mut call.document else {
                continue;
            };
            if call.owner.state.stop_requested() {
                document.walk = None;
                document.discard_actions(stopped_schema_resolution_child);
                continue;
            }
            // An unclaimed opening stays owned until its writer reports it.
            if call.phase != WritePhase::Open || call.observed.is_some() {
                continue;
            }
            if document.receipt_cleared()
                && let Some(walk) = document.walk.take()
            {
                if document.awaiting.replace(walk.ordinal).is_some() {
                    return Some((
                        scope,
                        WorkerFailure::Unexpected("one active document turn").into(),
                    ));
                }
                if document.port.walks.try_send(walk).is_err() {
                    return Some((scope, Failure::Cancelled));
                }
            }
            if document.action.is_none() {
                match document.port.actions.try_recv() {
                    Ok(action) => document.action = Some(action),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        return Some((scope, Failure::Cancelled));
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        None
    }

    pub(super) fn schedule_document_action(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        let scope = self
            .calls
            .iter()
            .filter(|(_, call)| {
                call.document
                    .as_ref()
                    .is_some_and(|doc| doc.action.is_some() && doc.child.is_none())
            })
            .map(|(&scope, _)| scope)
            .min_by_key(|scope| scope.id.get())?;
        let call = self.calls.get_mut(&scope).expect("the document parent");
        let doc = call.document.as_mut().expect("the document conversation");
        if call.owner.state.stop_requested() {
            doc.discard_actions(stopped_schema_resolution_child);
            return None;
        }
        let action = doc.action.take().expect("the pending document action");
        if action.scope != scope || doc.awaiting != Some(action.ordinal) {
            let fault = WorkerFailure::Unexpected("action for the active document turn").into();
            return self.fail_call(scope, fault, frames);
        }
        match action.action {
            TurnAction::Child(request) => self.open_child(scope, action.ordinal, request, frames),
            TurnAction::Decide(body) => {
                doc.awaiting = None;
                let decision = match body {
                    Ok(decision) => decision,
                    Err(failure) => return self.fail_call(scope, failure, frames),
                };
                let ordinal = action.ordinal;
                let continuation = WireContinuation {
                    remaining_ms: 0,
                    ordinal,
                    decision,
                };
                let claimed = match call.request.prepare_decision(&continuation) {
                    Ok(claimed) => claimed,
                    Err(failure) => return self.fail_call(scope, failure.into(), frames),
                };
                doc.deciding = Some(PendingDecision {
                    ordinal,
                    claim: Arc::clone(&claimed),
                });
                let state = Arc::clone(&call.owner.state);
                self.start_write(
                    WriteRole::Decide(scope, ordinal),
                    Outgoing::DocumentDecision {
                        scope,
                        continuation: Box::new(continuation),
                        state,
                        claimed,
                    },
                );
                None
            }
        }
    }

    fn open_child(
        &mut self,
        scope: ReplyScope,
        ordinal: u64,
        child: ChildRequest,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let call = self.calls.get(&scope).expect("the child's document parent");
        let operation = match child.operation {
            ChildOperation::Question(query) => Ok(WireOperation::Ask(query)),
            ChildOperation::Schema { name, frame } => {
                let WireOperation::Document(document) = call.request.operation() else {
                    unreachable!("a child belongs to a document request");
                };
                if document.inputs.0.iter().any(|binding| {
                    matches!(
                        binding, WireInput::Table { name: table, frame: handle, .. }
                            if *table == name && *handle == frame
                    )
                }) {
                    Ok(WireOperation::Schema { frame })
                } else {
                    Err(WorkerFailure::Unexpected(
                        "named table bound to the document",
                    ))
                }
            }
        };
        let parent_state = Arc::clone(&call.owner.state);
        let question_key = operation.as_ref().ok().and_then(QuestionKey::of);
        if let Some(cached) = question_key
            .as_ref()
            .and_then(|key| self.pure_answers.lookup(key))
            && self.can_write()
        {
            if let Some(failure) = parent_state.latch_failure() {
                let _ = child.reply.send(Err(failure.clone().into()));
                return self.fail_call(scope, failure, frames);
            }
            let outcome = if parent_state.stop_requested() {
                Err(stopped_schema_resolution_child())
            } else {
                Ok(cached)
            };
            let _ = child.reply.send(outcome);
            return None;
        }
        let turn = WireDocumentTurn {
            request: scope.id,
            ordinal,
        };
        let prepared = (|| {
            let operation = operation?;
            let id = self
                .take_request_id()
                .ok_or(WorkerFailure::IdentityExhausted)?;
            let child_scope = ReplyScope {
                epoch: scope.epoch,
                id,
            };
            let state = Arc::new(parent_state.document_child());
            let request = Arc::new(PreparedRequest::child(child_scope, operation, turn)?);
            let reservation = self.pipes.expect_reply(&request, Arc::clone(&state))?;
            Ok::<_, WorkerFailure>((request, state, reservation))
        })();
        let (request, state, reservation) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let failure = Failure::from(error).correlated(scope.epoch, Some(scope.id));
                let _ = child.reply.send(Err(failure.clone().into()));
                return self.fail_call(scope, failure, frames);
            }
        };
        let child_scope = request.scope();
        let doc = self
            .calls
            .get_mut(&scope)
            .expect("the child's document parent")
            .document
            .as_mut()
            .expect("the child's document turn");
        doc.child = Some(DocumentChild {
            request: Arc::clone(&request),
            state: Arc::clone(&state),
            reply: child.reply,
            reservation,
            question_key,
            progress: ChildProgress::default(),
        });
        self.start_write(
            WriteRole::Child(child_scope, turn),
            Outgoing::DocumentChild {
                request,
                state,
                parent_state,
            },
        );
        None
    }

    pub(super) fn child_owner(&self, child: ReplyScope) -> Option<ReplyScope> {
        self.calls.iter().find_map(|(&scope, call)| {
            let owned = call.document.as_ref()?.child.as_ref()?;
            (owned.request.scope() == child).then_some(scope)
        })
    }

    pub(super) fn observe_child(
        &mut self,
        parent: ReplyScope,
        incoming: Incoming,
        frames: &Arc<FrameLeases>,
    ) -> Option<Retirement> {
        let call = self
            .calls
            .get_mut(&parent)
            .expect("the child's document parent");
        if let Some(failure) = call.owner.state.latch_failure()
            && self.grace.is_none()
        {
            return self.fail_call(parent, failure, frames);
        }
        let doc = call.document.as_mut().expect("the child's document turn");
        let child = doc.child.as_mut().expect("the reserved document child");
        let scope = child.request.scope();
        let expiry_notice = transfer_expiry(&incoming);
        let outcome = decode_call_reply(
            incoming,
            &child.request,
            &child.state,
            frames,
            &mut self.last_frame_token,
            child.question_key.as_ref(),
        );
        let (response, retires) = match outcome {
            Ok(outcome) => outcome,
            Err(Failure::Deadline) => {
                if let Some(grace) = &self.grace
                    && !grace.kind.matches_expiry(scope, expiry_notice)
                {
                    return None;
                }
                self.grace = None;
                return self.expire_child_transfer(parent, scope, frames);
            }
            Err(_) if self.grace.is_some() => return self.finish_grace(frames),
            Err(failure) => {
                return self.fail_call(
                    parent,
                    failure.correlated(scope.epoch, Some(scope.id)),
                    frames,
                );
            }
        };
        if retires && self.grace.is_none() {
            let error = match &response {
                Response::Question(reply) => reply.answer.engine_error(),
                Response::Schema(outcome) => engine_error(outcome),
                _ => None,
            }
            .expect("a typed retiring child error");
            let error = error.duplicate();
            let child = doc.child.take().expect("the retiring child");
            let retired = self.finish_call(
                parent,
                Ok(Response::Document(Err(QueryError::Engine(error)))),
                Some(retired(scope.epoch, Some(scope.id))),
                frames,
            );
            let _ = child.reply.send(Ok(response));
            return retired;
        }
        child.progress.observed = Some(response);
        if let Some(grace) = &self.grace {
            return if grace.kind.is_stream_attempt(scope) {
                self.finish_grace(frames)
            } else {
                None
            };
        }
        doc.finish_child(&mut self.pure_answers, &call.owner.state);
        None
    }

    fn expire_child_transfer(
        &mut self,
        parent: ReplyScope,
        child: ReplyScope,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        if let Some(failure) = self.calls[&parent].owner.state.latch_failure() {
            return self.fail_call(parent, failure, frames);
        }
        self.finish_call(
            parent,
            Err(Failure::Deadline),
            Some(retired(child.epoch, Some(child.id))),
            frames,
        )
    }

    pub(super) fn child_opened(
        &mut self,
        scope: ReplyScope,
        turn: WireDocumentTurn,
        result: Receipt,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let parent = ReplyScope {
            epoch: scope.epoch,
            id: turn.request,
        };
        let call = self
            .calls
            .get_mut(&parent)
            .expect("the child's document parent");
        if let Some(failure) = call.owner.state.latch_failure() {
            return self.fail_call(parent, failure, frames);
        }
        let doc = call.document.as_mut().expect("the child's document turn");
        let child = doc.child.as_mut().expect("the reserved document child");
        assert_eq!(child.request.scope(), scope);
        if matches!(result, Ok(WriteReceipt::ChildStopped(found, owner))
            if (found, owner) == (scope, turn))
            && !child.state.may_have_written()
            && call.owner.state.stop_requested()
        {
            let child = doc.child.take().expect("the withheld document child");
            drop(child.reservation);
            let _ = child.reply.send(Err(stopped_schema_resolution_child()));
            return None;
        }
        let stream = child.state.sent_stream();
        let receipt = result.and_then(|receipt| {
            if !child.state.may_have_written() {
                return Err(WorkerFailure::Unexpected("claimed document child write").into());
            }
            child.progress.acknowledge(scope, turn, stream, receipt)
        });
        if let Err(failure) = receipt {
            let failure = failure.correlated(scope.epoch, Some(scope.id));
            if child.progress.observed.is_none()
                && let Some(stream) = stream
                && matches!(&failure, Failure::Backend(cause) if matches!(cause.underlying(), WorkerFailure::Io(..)))
            {
                self.grace = Some(TerminalGrace::new(
                    parent,
                    GraceKind::StreamedWrite {
                        attempt: scope,
                        stream,
                    },
                    failure,
                ));
                return None;
            }
            return self.fail_call(parent, failure, frames);
        }
        doc.finish_child(&mut self.pure_answers, &call.owner.state);
        None
    }

    pub(super) fn observe_walk(
        &mut self,
        scope: ReplyScope,
        turn: WireWalkTurn,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let observed = match ObservedWalk::decode(scope, turn) {
            Ok(observed) => observed,
            Err(fault) => return self.fail_call(scope, fault.into(), frames),
        };
        let call = self
            .calls
            .get_mut(&scope)
            .expect("the reader verified the document parent");
        if call.owner.state.stop_requested() {
            return None;
        }
        let doc = call.document.as_mut().expect("the document parent");
        if doc.walk.is_some() {
            let failure = WorkerFailure::Unexpected("one pending document walk");
            return self.fail_call(scope, failure.into(), frames);
        }
        doc.walk = Some(observed);
        None
    }
}
