//! Admitting a call to a worker generation, and the answers to a call that is not.

use super::{
    CallOwner, CallRecord, DocumentCall, PendingWrite, RELEASE_BUDGET, Retirement, Session,
    WritePhase, WriteRole,
};
use crate::failure::{Failure, WorkerFailure};
use crate::frames::FrameLeases;
use crate::pipes::{CallSignal, Outgoing, PreparedRequest, ReplyScope};
use crate::pure_answers::QuestionKey;
use crate::request::{CALL_CAPACITY, Command, Demand, OperationDemand};
use dageist_engine_contract::wire::{
    ControlBody, Epoch, RequestId, WireControl, WireDocumentMode, WireHandle, WireInput,
    WireInputs, WireOperation, WireTableRef,
};
use std::sync::Arc;
use tokio::time::Instant;

/// Gives a question of the worker's memory to the running worker, or answers it at once that
/// there is none: it is not a reason to start one, and no failure that is latched for the calls
/// is its concern.
pub(super) fn admit_probe(
    session: Option<&mut Session>,
    command: Command,
    frames: &FrameLeases,
) -> Option<Retirement> {
    if let Some(failure) = command.admission_failure() {
        let _ = command.reply.send(Err(failure));
        return None;
    }
    let Some(session) = session else {
        let _ = command
            .reply
            .send(Err(Failure::from(WorkerFailure::GenerationRetired)));
        return None;
    };
    let Demand::Operation(operation) = command.demand else {
        unreachable!("the channel of the memory carries only its question");
    };
    let owner = CallOwner {
        state: command.state,
        reply: command.reply,
        permit: command._permit,
    };
    session.admit(operation, owner, frames)
}

pub(super) fn stale_binding(
    operation: &OperationDemand,
    current: Option<Epoch>,
    frames: &FrameLeases,
) -> Option<Failure> {
    let stale = |handle: WireHandle, fallback| {
        (Some(handle.epoch()) != current)
            .then(|| frames.stale_binding_failure(handle, &operation.pins, fallback))
    };
    let stale_inputs = |WireInputs(bindings): &WireInputs| {
        bindings.iter().find_map(|binding| match binding {
            WireInput::Table { frame, .. } => stale(*frame, Failure::StaleFrame),
            WireInput::List { column, .. } => stale(*column, Failure::StaleColumn),
            WireInput::Value { .. } => None,
        })
    };
    match operation.wire.as_ref() {
        WireOperation::Schema { frame }
        | WireOperation::Columns { frame }
        | WireOperation::WorkingRows { frame, .. }
        | WireOperation::ReadColumn { frame, .. } => stale(*frame, Failure::StaleFrame),
        WireOperation::RenderPreview { rows } => stale(*rows, Failure::StaleRows),
        WireOperation::TableMetadata {
            table: WireTableRef::WorkingWindow(table) | WireTableRef::Stored(table),
        }
        | WireOperation::Block {
            table: WireTableRef::WorkingWindow(table) | WireTableRef::Stored(table),
            ..
        } => stale(*table, Failure::StaleTable),
        WireOperation::Document(document) => {
            let source = match document.mode {
                WireDocumentMode::SchemaResolution { source } => stale(source, Failure::StaleFrame),
                WireDocumentMode::Counted { source } | WireDocumentMode::Preview { source, .. } => {
                    stale(source, Failure::StaleRows)
                }
            };
            source.or_else(|| stale_inputs(&document.inputs))
        }
        WireOperation::DescribeInputs(inputs) => stale_inputs(inputs),
        WireOperation::Scan { .. }
        | WireOperation::ReadFile { .. }
        | WireOperation::EmptyFrame
        | WireOperation::ParseParameter { .. }
        | WireOperation::GenerateSample { .. }
        | WireOperation::LoadKeys { .. }
        | WireOperation::OpenParquet { .. }
        | WireOperation::Ask(_)
        | WireOperation::Memory => None,
    }
}

impl Session {
    pub(super) fn queue_release(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        let epoch = self.ready.epoch;
        let handles = frames.take_releases(epoch);
        if handles.is_empty() {
            return None;
        }
        match WireControl::new(epoch, None, ControlBody::Release(handles)) {
            Ok(control) => {
                let role = WriteRole::Release(Instant::now() + RELEASE_BUDGET);
                self.start_write(role, Outgoing::Control(control));
                None
            }
            Err(error) => Some(self.generation_retirement(WorkerFailure::Control(error).into())),
        }
    }

    pub(super) fn take_request_id(&mut self) -> Option<RequestId> {
        let id = RequestId::new(self.next_request)?;
        self.next_request = self.next_request.checked_add(1).unwrap_or(0);
        Some(id)
    }

    pub(super) fn admit(
        &mut self,
        operation: OperationDemand,
        owner: CallOwner,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let epoch = self.ready.epoch;
        let OperationDemand {
            wire,
            pins,
            document,
            table_recovery: _,
        } = operation;
        let wire = *wire;
        let question_key = QuestionKey::of(&wire);
        if let Some(cached) = question_key
            .as_ref()
            .and_then(|key| self.pure_answers.lookup(key))
            && self.can_write()
        {
            let outcome = owner.state.latch_failure().map_or(Ok(cached), Err);
            // A local hit does not prove an automatic replacement completed native work.
            return owner.complete(outcome, None);
        }
        let id = self.take_request_id();
        let prepared = (|| {
            let id = id.ok_or(WorkerFailure::IdentityExhausted)?;
            let scope = ReplyScope { epoch, id };
            let full = if matches!(wire, WireOperation::Memory) {
                self.probe_open()
            } else {
                self.query_calls() >= CALL_CAPACITY
            };
            if full || self.calls.contains_key(&scope) {
                return Err(WorkerFailure::Unexpected("bounded scoped engine calls"));
            }
            let request = Arc::new(PreparedRequest::new(scope, wire)?);
            let reservation = self
                .pipes
                .expect_reply(&request, Arc::clone(&owner.state))?;
            Ok((scope, request, reservation))
        })();
        let (scope, request, reservation) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let failure = Failure::from(error).correlated(epoch, id);
                frames.retire_failed(epoch);
                return owner.complete(Err(failure.clone().after_retirement(epoch)), Some(failure));
            }
        };
        owner.state.attach(&self.activity);
        let outgoing = Outgoing::Operation {
            request: Arc::clone(&request),
            state: Arc::clone(&owner.state),
        };
        self.calls.insert(
            scope,
            CallRecord {
                owner,
                request,
                reservation,
                phase: WritePhase::Opening,
                observed: None,
                question_key,
                _pins: pins,
                document: document.map(DocumentCall::new),
            },
        );
        self.start_write(WriteRole::Opening(scope), outgoing);
        None
    }

    pub(super) fn start_write(&mut self, role: WriteRole, outgoing: Outgoing) {
        assert!(self.write.is_none());
        if self.pipes.stdout_closed() {
            // The latched reader event owns retirement and the admitted caller.
            return;
        }
        self.write = Some(PendingWrite {
            role,
            receipt: Box::pin(self.pipes.writer().send(outgoing)),
        });
    }

    pub(super) fn advance(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        if let Some(grace) = &self.grace {
            let scope = grace.scope;
            if let Some(failure) = self.calls[&scope].owner.state.latch_failure() {
                return self.fail_call(scope, failure, frames);
            }
            if grace.deadline <= Instant::now() {
                return self.finish_grace(frames);
            }
            return None;
        }
        // A submitted but unclaimed writer stays owned until its receipt.
        while let Some(scope) = self.expired_scope() {
            let call = self.calls.get_mut(&scope).expect("the expired call");
            let failure = call.owner.state.latch_failure().expect("a failed call");
            if call.owner.state.may_have_written() {
                return self.fail_call(scope, failure, frames);
            }
            call.phase = WritePhase::OpeningExpired;
        }
        if self
            .release_deadline()
            .is_some_and(|end| end <= Instant::now())
        {
            return Some(self.generation_retirement(WorkerFailure::ReleaseDeadline.into()));
        }

        if let Some((scope, failure)) = self.handoff_documents() {
            return self.fail_call(scope, failure, frames);
        }
        while let Some(scope) = self
            .calls
            .iter()
            .filter(|(_, call)| call.ready_to_finish() && call.reusable().is_none())
            .min_by_key(|(scope, _)| scope.id.get())
            .map(|(&scope, _)| scope)
        {
            if let Some(retirement) = self.finish_observed(scope, false, frames) {
                return Some(retirement);
            }
        }
        if self.write.is_some() || self.pipes.stdout_closed() {
            return None;
        }

        let next = self
            .calls
            .iter()
            .filter_map(|(&scope, call)| call.next_signal().map(|signal| (scope, signal)))
            .min_by_key(|(scope, signal)| {
                (!matches!(signal, CallSignal::Settle(_)), scope.id.get())
            });
        if let Some((scope, signal)) = next {
            let call = self.calls.get_mut(&scope).expect("the reusable call");
            call.phase = match signal {
                CallSignal::Stop(_) => WritePhase::Stopping,
                CallSignal::Settle(_) => WritePhase::Settling,
            };
            let request = Arc::clone(&call.request);
            let state = Arc::clone(&call.owner.state);
            self.start_write(
                WriteRole::Signal(scope, signal),
                Outgoing::Signal {
                    request,
                    state,
                    signal,
                },
            );
            return None;
        }
        self.schedule_document_action(frames)
    }
}
