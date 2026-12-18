//! Admitting a request to the connection: opening it, or parking it until the credit that it
//! needs is free, and queueing the questions that belong to a document.

use super::super::operations::{Operation, StopSignal};
use super::super::resources::Resources;
use super::super::transport::WriteScope;
use super::super::{ResumeInput, WorkerError, operations};
use super::deadlines::transfer_expired;
use super::publication::reply;
use super::{
    Connection, DocumentTransfer, DocumentTransferApproval, DocumentTransferScope, Opening,
    OpeningBody, ParkedOpening, Pending, Phase, RequestRecord,
};
use dageist_engine_contract::wire::{
    ControlBody, ControlStream, ControlTransfer, Epoch, MAX_OUTSTANDING_REQUESTS, RequestId,
    StoppableCall, TransferRole, WireControl, WireDocumentTurn, WireOperation, WireRequest,
};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

impl Pending {
    #[cfg(test)]
    pub(in crate::engine_worker) fn accept(
        control: WireControl,
        received: Instant,
        epoch: Epoch,
        last_id: u64,
        resources: &Resources,
    ) -> Result<Self, WorkerError> {
        let (id, deadline, request) = direct_request(control, received, epoch, last_id)?;
        Self::from_request(id, deadline, request, resources, false)
    }

    pub(super) fn from_request(
        id: RequestId,
        deadline: Instant,
        request: WireRequest,
        resources: &Resources,
        document_schema_resolutions: bool,
    ) -> Result<Self, WorkerError> {
        if request.parent_document.is_some() {
            return Err(WorkerError::Protocol("document requests are unavailable"));
        }
        if matches!(request.operation, WireOperation::Document(_)) && !document_schema_resolutions {
            return Err(WorkerError::Protocol("document requests are unavailable"));
        }
        let operation = Operation::admit(request.operation, resources)?;
        Ok(Self {
            id,
            deadline,
            operation,
        })
    }
}

fn direct_request(
    control: WireControl,
    received: Instant,
    epoch: Epoch,
    last_id: u64,
) -> Result<(RequestId, Instant, WireRequest), WorkerError> {
    let id = next_id(&control, epoch, last_id)?;
    let ControlBody::Request(request) = control.into_body() else {
        return Err(WorkerError::Protocol("expected a request"));
    };
    Ok((id, deadline(received, request.remaining_ms)?, request))
}

fn next_id(control: &WireControl, epoch: Epoch, last_id: u64) -> Result<RequestId, WorkerError> {
    if control.epoch() != epoch {
        return Err(WorkerError::Protocol("control has the wrong epoch"));
    }
    let id = control
        .request_id()
        .ok_or(WorkerError::Protocol("expected a request ID"))?;
    if id.get() <= last_id {
        return Err(WorkerError::Protocol("request IDs must increase"));
    }
    Ok(id)
}

pub(super) fn deadline(received: Instant, remaining_ms: u64) -> Result<Instant, WorkerError> {
    received
        .checked_add(Duration::from_millis(remaining_ms))
        .ok_or(WorkerError::Protocol("request deadline is out of range"))
}

/// The stop signal that a stop of this kind of call addresses in an operation, when it has one.
pub(super) fn stop_of(call: StoppableCall, operation: &Operation) -> Option<&StopSignal> {
    match call {
        StoppableCall::WorkingRows => operation.stop(),
        StoppableCall::SchemaResolution => operation.schema_resolution_stop(),
    }
}

impl Opening {
    fn asks_memory(&self) -> bool {
        matches!(
            &self.body,
            OpeningBody::Direct { request, .. } if matches!(request.operation, WireOperation::Memory)
        )
    }
}

impl Connection {
    fn open_or_park(&mut self, opening: Opening) -> Result<(), WorkerError> {
        if self.parked.is_some()
            || self
                .requests
                .values()
                .any(|record| matches!(record.phase, Phase::Receiving(_)))
        {
            return Err(WorkerError::Protocol(
                "another control while a request is reserved",
            ));
        }
        if opening.asks_memory() {
            // It has a slot of its own beside the outstanding requests: a worker that holds as
            // many as it may is still asked its memory, once at a time.
            if self.memory_is_open() {
                return Err(WorkerError::Protocol("another request for the memory"));
            }
            self.memory.retain(|id| self.requests.contains_key(id));
            self.memory.insert(opening.id);
            return self.admit(opening);
        }
        if self.outstanding() < MAX_OUTSTANDING_REQUESTS {
            return self.admit(opening);
        }
        let Some(WriteScope::Request(prior)) = self.writer else {
            return Err(WorkerError::Protocol("too many outstanding requests"));
        };
        // A nonfinal chunk only releases a physical writer turn.
        if self
            .arrow
            .as_ref()
            .is_some_and(|arrow| arrow.id == prior && !arrow.next_is_final)
        {
            return Err(WorkerError::Protocol("too many outstanding requests"));
        }
        // This ACK can release credit without another read from the paused input.
        if !self.requests.get(&prior).is_some_and(|record| {
            matches!(
                record.phase,
                Phase::Writing {
                    settlement: None,
                    ..
                }
            )
        }) {
            return Err(WorkerError::Protocol("too many outstanding requests"));
        }
        let expiry = match &opening.body {
            OpeningBody::Direct { request, .. } => reply(
                self.epoch,
                opening.id,
                operations::parked_deadline(&request.operation)?,
            )?,
            OpeningBody::Transfer { stream, .. } => {
                transfer_expired(self.epoch, opening.id, *stream)?
            }
        };
        self.parked = Some(ParkedOpening { opening, expiry });
        Ok(())
    }

    /// Whether a request of the memory has not begun to be answered. One whose reply is being
    /// written is closed, as the client has freed its slot when it has read the reply.
    fn memory_is_open(&self) -> bool {
        self.memory.iter().any(|id| {
            self.requests
                .get(id)
                .is_some_and(|record| !matches!(record.phase, Phase::Writing { .. }))
        })
    }

    /// The requests that count against the limit: every one but those of the memory, which are
    /// held until their replies are written.
    pub(super) fn outstanding(&self) -> usize {
        let memory = self
            .memory
            .iter()
            .filter(|id| self.requests.contains_key(id))
            .count();
        self.requests.len() - memory
    }

    pub(super) fn promote_parked(&mut self) -> Result<(), WorkerError> {
        if self.outstanding() < MAX_OUTSTANDING_REQUESTS
            && let Some(parked) = self.parked.take()
        {
            self.admit(parked.opening)?;
        }
        Ok(())
    }

    fn admit(&mut self, opening: Opening) -> Result<(), WorkerError> {
        let Opening { id, deadline, body } = opening;
        match body {
            OpeningBody::Direct { request, resume } => {
                let pending = Pending::from_request(
                    id,
                    deadline,
                    request,
                    &self.resources,
                    self.document_policy.is_some(),
                )?;
                self.open(id, deadline, Phase::Queued(pending.operation));
                resume.resume();
            }
            OpeningBody::Transfer {
                stream,
                transfer,
                approve,
            } => {
                self.open(id, deadline, Phase::Receiving(stream));
                if Instant::now() < deadline {
                    approve
                        .try_send(transfer)
                        .map_err(|_| WorkerError::Protocol("transfer receiver closed"))?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn open(&mut self, id: RequestId, deadline: Instant, phase: Phase) {
        self.last_id = id.get();
        let previous = self.requests.insert(
            id,
            RequestRecord {
                deadline,
                phase,
                document: None,
            },
        );
        debug_assert!(previous.is_none());
    }

    pub(super) fn accept(
        &mut self,
        control: WireControl,
        received: Instant,
        resume: ResumeInput,
    ) -> Result<(), WorkerError> {
        if matches!(control.body(), ControlBody::Decide(_)) {
            self.decide_document(control, received)?;
            resume.resume();
            return Ok(());
        }
        match control.body() {
            ControlBody::Stop { call } => self.stop_request(&control, *call)?,
            ControlBody::Settle { call } => self.settle_request(&control, received, *call)?,
            ControlBody::Release(handles) => {
                if control.epoch() != self.epoch {
                    return Err(WorkerError::Protocol("release has the wrong epoch"));
                }
                if self
                    .requests
                    .values()
                    .any(|record| matches!(record.phase, Phase::Receiving(_)))
                {
                    return Err(WorkerError::Protocol("release while a transfer is active"));
                }
                self.resources.release(handles)?;
            }
            _ => {
                let (id, deadline, request) =
                    direct_request(control, received, self.epoch, self.last_id)?;
                if let Some(turn) = request.parent_document {
                    self.queue_lookup(turn, id, received, deadline, request.operation)?;
                    self.last_id = id.get();
                    resume.resume();
                    return Ok(());
                }
                if matches!(request.operation, WireOperation::Document(_))
                    && self.document_policy.is_none()
                {
                    return Err(WorkerError::Protocol("document requests are unavailable"));
                }
                return self.open_or_park(Opening {
                    id,
                    deadline,
                    body: OpeningBody::Direct { request, resume },
                });
            }
        }
        resume.resume();
        Ok(())
    }

    pub(super) fn queue_lookup(
        &mut self,
        turn: WireDocumentTurn,
        id: RequestId,
        received: Instant,
        deadline: Instant,
        operation: WireOperation,
    ) -> Result<(), WorkerError> {
        if self.document_policy.is_none() {
            return Err(WorkerError::Protocol("document requests are unavailable"));
        }
        let Some(RequestRecord {
            deadline: parent_deadline,
            phase: Phase::Active { ready: None, .. },
            document: Some(document),
        }) = self.requests.get_mut(&turn.request)
        else {
            return Err(WorkerError::Protocol("no active document owns the lookup"));
        };
        document.lookup(
            operation,
            turn,
            id,
            received,
            deadline.min(*parent_deadline),
        )
    }

    pub(super) fn decide_document(
        &mut self,
        control: WireControl,
        received: Instant,
    ) -> Result<(), WorkerError> {
        let policy = self
            .document_policy
            .ok_or(WorkerError::Protocol("document requests are unavailable"))?;
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol(
                "document decision has the wrong epoch",
            ));
        }
        let parent = control
            .request_id()
            .ok_or(WorkerError::Protocol("expected a document parent"))?;
        let record = self
            .requests
            .get_mut(&parent)
            .ok_or(WorkerError::Protocol("no document owns the decision"))?;
        let document = record
            .document
            .as_mut()
            .ok_or(WorkerError::Protocol("no document owns the decision"))?;
        let ControlBody::Decide(continuation) = control.into_body() else {
            return Err(WorkerError::Protocol("expected a document decision"));
        };
        let cutoff = record
            .deadline
            .min(deadline(received, continuation.remaining_ms)?);
        document.decide(continuation, policy, received, cutoff)?;
        record.deadline = cutoff;
        Ok(())
    }

    pub(super) fn queue_walk(
        &mut self,
        parent: RequestId,
        observation: dageist_engine_contract::wire::WireWalkTurn,
    ) -> Result<(), WorkerError> {
        let Some(RequestRecord {
            phase: Phase::Active { ready: None, .. },
            document: Some(document),
            ..
        }) = self.requests.get_mut(&parent)
        else {
            return Err(WorkerError::Protocol("no active document owns the walk"));
        };
        if document.is_stopping() {
            return Ok(());
        }
        document.conversation.queue(observation)
    }

    pub(super) fn reserve(
        &mut self,
        control: WireControl,
        received: Instant,
        approve: SyncSender<ControlTransfer>,
    ) -> Result<(), WorkerError> {
        let ControlBody::Transfer(metadata) = control.body() else {
            return Err(WorkerError::Protocol("expected a transfer declaration"));
        };
        let metadata = *metadata;
        match metadata.role {
            TransferRole::Decide { ordinal } => {
                if control.epoch() != self.epoch {
                    return Err(WorkerError::Protocol(
                        "document decision has the wrong epoch",
                    ));
                }
                let request = control
                    .request_id()
                    .ok_or(WorkerError::Protocol("expected a document parent"))?;
                let scope = DocumentTransferScope {
                    turn: WireDocumentTurn { request, ordinal },
                    child: None,
                };
                return self.reserve_document(scope, metadata, received, approve);
            }
            TransferRole::ChildRequest { parent } => {
                let child = next_id(&control, self.epoch, self.last_id)?;
                let scope = DocumentTransferScope {
                    turn: parent,
                    child: Some(child),
                };
                return self.reserve_document(scope, metadata, received, approve);
            }
            _ => {}
        }
        let id = next_id(&control, self.epoch, self.last_id)?;
        let transfer = ControlTransfer::new(self.epoch, id, metadata, TransferRole::Request)
            .map_err(WorkerError::Transfer)?;
        let remaining_ms = metadata
            .remaining_ms
            .ok_or(WorkerError::Protocol("a request transfer needs a deadline"))?;
        self.open_or_park(Opening {
            id,
            deadline: deadline(received, remaining_ms)?,
            body: OpeningBody::Transfer {
                stream: metadata.stream,
                transfer,
                approve,
            },
        })
    }

    fn reserve_document(
        &mut self,
        scope: DocumentTransferScope,
        metadata: ControlStream,
        received: Instant,
        approve: SyncSender<ControlTransfer>,
    ) -> Result<(), WorkerError> {
        if self.document_policy.is_none() {
            return Err(WorkerError::Protocol("document requests are unavailable"));
        }
        if self.document_transfer.is_some()
            || self.parked.is_some()
            || self
                .requests
                .values()
                .any(|record| matches!(record.phase, Phase::Receiving(_)))
        {
            return Err(WorkerError::Protocol(
                "another control while a request is reserved",
            ));
        }
        let turn = scope.turn;
        let Some(RequestRecord {
            deadline: parent_deadline,
            phase: Phase::Active { ready: None, .. },
            document: Some(document),
        }) = self.requests.get_mut(&turn.request)
        else {
            return Err(WorkerError::Protocol(
                "no active document owns the transfer",
            ));
        };
        if scope.child.is_some() {
            document.validate_lookup_opening(turn.ordinal, received)?;
        } else {
            document.validate_decision_opening(turn.ordinal, received)?;
        }
        let transfer = ControlTransfer::new(self.epoch, scope.address(), metadata, scope.role())
            .map_err(WorkerError::Transfer)?;
        let remaining_ms = metadata.remaining_ms.ok_or(WorkerError::Protocol(
            "a document transfer needs a deadline",
        ))?;
        let cutoff = (*parent_deadline).min(deadline(received, remaining_ms)?);
        if let Some(child) = scope.child {
            self.last_id = child.get();
        } else {
            document.retain_input_stream(metadata.stream)?;
            *parent_deadline = cutoff;
        }
        // An announcement can follow the physical write before its local
        // receipt. Leave body reads parked until that exact receipt is handled.
        let after = self.writer.filter(|scope| match scope {
            WriteScope::Walk(owner) | WriteScope::Lookup { turn: owner, .. } => *owner == turn,
            _ => false,
        });
        let mut reserved = DocumentTransfer {
            scope,
            stream: metadata.stream,
            received,
            cutoff,
            approval: Some(DocumentTransferApproval {
                after,
                transfer,
                send: approve,
            }),
        };
        reserved.approve(None)?;
        self.document_transfer = Some(reserved);
        Ok(())
    }
}
