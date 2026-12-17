//! The calls a worker generation holds, and how each ends.

use super::retirement::retired;
use super::{
    CallOwner, CallRecord, ChildProgress, DocumentCall, PendingDecision, Retirement,
    RetirementReply, Session, WritePhase,
};
use crate::document::{DocumentPort, TurnAction};
use crate::failure::{Failure, WorkerFailure};
use crate::frames::FrameLeases;
use crate::pipes::{CallSignal, ReplyScope, WriteReceipt};
use crate::pure_answers::PureAnswers;
use crate::request::{CallState, Command, Demand, Response};
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{StoppableCall, StreamId, WireDocumentTurn, WireOperation};

impl CallOwner {
    pub(super) fn complete(
        self,
        outcome: Result<Response, Failure>,
        retirement: Option<Failure>,
    ) -> Option<Retirement> {
        if let Some(cause) = retirement {
            return Some(Retirement {
                cause,
                reply: Some(RetirementReply {
                    reply: self.reply,
                    outcome,
                    permit: self.permit,
                }),
                popped_ready: None,
                replay: false,
            });
        }
        let _ = self.reply.send(outcome);
        None
    }
}

impl ChildProgress {
    pub(super) fn acknowledge(
        &mut self,
        scope: ReplyScope,
        turn: WireDocumentTurn,
        stream: Option<StreamId>,
        receipt: WriteReceipt,
    ) -> Result<(), Failure> {
        receipt.require(
            WriteReceipt::OpenChild(scope, turn, stream),
            "sent document child",
        )?;
        self.opened = true;
        Ok(())
    }

    pub(super) fn take_ready(&mut self) -> Option<Response> {
        if self.opened {
            self.observed.take()
        } else {
            None
        }
    }
}

impl DocumentCall {
    pub(super) fn new(port: DocumentPort) -> Self {
        Self {
            port,
            walk: None,
            awaiting: None,
            action: None,
            child: None,
            deciding: None,
        }
    }

    pub(super) fn finish_child(&mut self, cache: &mut PureAnswers, parent: &CallState) {
        let Some(mut response) = self
            .child
            .as_mut()
            .and_then(|child| child.progress.take_ready())
        else {
            return;
        };
        let child = self.child.take().expect("the completed child");
        drop(child.reservation);
        if parent.latch_failure().is_none() && !parent.stop_requested() {
            cache.remember(child.question_key, &mut response);
        }
        let _ = child.reply.send(Ok(response));
    }

    pub(super) fn fail_children(&mut self, make_error: impl Fn() -> EngineError) {
        if let Some(child) = self.child.take() {
            let _ = child.reply.send(Err(make_error()));
        }
        self.discard_actions(make_error);
    }

    pub(super) fn discard_actions(&mut self, make_error: impl Fn() -> EngineError) {
        for action in [self.action.take(), self.port.actions.try_recv().ok()]
            .into_iter()
            .flatten()
        {
            if let TurnAction::Child(child) = action.action {
                let _ = child.reply.send(Err(make_error()));
            }
        }
    }

    pub(super) fn receipt_cleared(&self) -> bool {
        self.deciding.is_none() && self.child.is_none()
    }

    pub(super) fn pending_decision(&self, ordinal: u64) -> Option<&PendingDecision> {
        self.deciding
            .as_ref()
            .filter(|decision| decision.ordinal == ordinal)
    }

    pub(super) fn withhold_decision(&mut self, ordinal: u64) -> Result<(), Failure> {
        if !self
            .pending_decision(ordinal)
            .is_some_and(|decision| decision.claim.publication().is_none())
        {
            return Err(WorkerFailure::Unexpected("withheld document decision").into());
        }
        self.deciding = None;
        Ok(())
    }

    pub(super) fn acknowledge(
        &mut self,
        scope: ReplyScope,
        ordinal: u64,
        receipt: WriteReceipt,
    ) -> Result<(), Failure> {
        let publication = self
            .pending_decision(ordinal)
            .and_then(|decision| decision.claim.publication())
            .ok_or(WorkerFailure::Unexpected(
                "receipt for the active document decision",
            ))?;
        receipt.require(
            WriteReceipt::Decide(scope, ordinal, publication),
            "sent document decision",
        )?;
        self.deciding = None;
        Ok(())
    }
}

impl Session {
    pub(super) fn fail_call(
        &mut self,
        scope: ReplyScope,
        failure: Failure,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let call = &self.calls[&scope];
        // Only the caller's own deadline or cancellation ends a probe alone: any other failure of
        // it is a fault of the worker, and retires it.
        if call.is_probe()
            && matches!(failure, Failure::Deadline | Failure::Cancelled)
            && let Some(local) = call.owner.state.latch_failure()
        {
            return self.end_probe(scope, local);
        }
        let state = &call.owner.state;
        if let Some(local) = state.latch_failure() {
            let retirement = state
                .may_have_written()
                .then(|| retired(scope.epoch, Some(scope.id)));
            return self.finish_call(scope, Err(local), retirement, frames);
        }
        let unsent_encode = !state.may_have_written()
            && matches!(&failure, Failure::Backend(cause) if matches!(cause.underlying(), WorkerFailure::Encode(_)));
        let failure = failure.correlated(scope.epoch, Some(scope.id));
        let retirement = (!unsent_encode).then(|| match &failure {
            Failure::Backend(_) => failure.clone(),
            _ => retired(scope.epoch, Some(scope.id)),
        });
        self.finish_call(scope, Err(failure), retirement, frames)
    }

    pub(super) fn finish_observed(
        &mut self,
        scope: ReplyScope,
        retires: bool,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let call = self.calls.get_mut(&scope).expect("the observed call");
        if let Some(failure) = call.owner.state.latch_failure() {
            return self.fail_call(scope, failure, frames);
        }
        let answer = call.observed.take().expect("a validated reply");
        let retirement = retires.then(|| retired(scope.epoch, Some(scope.id)));
        self.finish_call(scope, Ok(answer), retirement, frames)
    }

    pub(super) fn finish_call(
        &mut self,
        scope: ReplyScope,
        outcome: Result<Response, Failure>,
        retirement: Option<Failure>,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        // A worker that answers a panic of Polars works: it is the call that panicked it.
        let panicked = matches!(&outcome, Ok(response) if response.panicked());
        if panicked {
            self.completed_operation = true;
        }
        let mut outcome = if retirement.is_some() {
            frames.retire_failed(scope.epoch);
            outcome.map_err(|failure| failure.after_retirement(scope.epoch))
        } else {
            // The answer to a question of the worker's memory is no work: a replacement that has
            // only answered it has not shown that it can do any.
            if outcome.is_ok() && !self.calls[&scope].is_probe() {
                self.completed_operation = true;
            }
            outcome
        };
        let mut call = self.calls.remove(&scope).expect("the call being completed");
        if retirement.is_none()
            && let Ok(response) = &mut outcome
        {
            self.pure_answers
                .remember(call.question_key.take(), response);
        }
        if let Some(document) = &mut call.document {
            match &outcome {
                Err(failure) => document.fail_children(|| failure.clone().into()),
                Ok(Response::Document(Err(QueryError::Engine(error)))) if retirement.is_some() => {
                    document.fail_children(|| error.duplicate());
                }
                _ => {}
            }
        }
        call.owner
            .complete(outcome, retirement)
            .map(|retirement| Retirement {
                replay: panicked,
                ..retirement
            })
    }
}

/// What a caller receives of a call that was stopped before it opened.
pub(super) fn stopped_response(call: StoppableCall) -> Response {
    match call {
        StoppableCall::WorkingRows => Response::WorkingRows(Ok(None)),
        StoppableCall::SchemaResolution => Response::Document(Ok(None)),
    }
}

impl CallRecord {
    /// Whether the call can be asked again of another worker: a document is walked by its caller,
    /// turn by turn, and a question of the worker's memory is its own.
    pub(super) fn is_replayable(&self) -> bool {
        self.document.is_none() && !self.is_probe()
    }

    /// The command that asks the call again of another worker.
    ///
    /// Only a call that [`is_replayable`](Self::is_replayable) is asked again.
    pub(super) fn replay(self) -> Command {
        let Self {
            owner,
            request,
            _pins: pins,
            ..
        } = self;
        owner.state.reopen();
        Command {
            demand: Demand::operation(request.operation().clone(), pins),
            state: owner.state,
            reply: owner.reply,
            _permit: owner.permit,
        }
    }

    pub(super) fn is_probe(&self) -> bool {
        matches!(self.request.operation(), WireOperation::Memory)
    }

    pub(super) fn reusable(&self) -> Option<StoppableCall> {
        self.request.operation().stoppable_call()
    }

    pub(super) fn ready_to_finish(&self) -> bool {
        self.observed.is_some()
            && matches!(self.phase, WritePhase::Open | WritePhase::Stopped)
            && self
                .document
                .as_ref()
                .is_none_or(DocumentCall::receipt_cleared)
    }

    pub(super) fn next_signal(&self) -> Option<CallSignal> {
        let kind = self.reusable()?;
        let wants_stop = self.phase == WritePhase::Open && self.owner.state.stop_requested();
        if wants_stop && kind == StoppableCall::SchemaResolution {
            return Some(CallSignal::Stop(kind));
        }
        if self.ready_to_finish() {
            return Some(CallSignal::Settle(kind));
        }
        wants_stop.then_some(CallSignal::Stop(kind))
    }
}
