//! Serial question admission and deadlines, independent of both pipe threads.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use dageist_engine_contract::wire::{
    ControlBody, ControlStream, ControlTransfer, Epoch, MAX_OUTSTANDING_REQUESTS, ModelError,
    RequestId, StoppableCall, StreamId, TransferRole, WireControl, WireDocumentTurn, WireOperation,
    WireReply, WireRequest,
};
use dageist_engine_contract::{RequestContext, TimeZonePolicy};

use super::{
    EVENT_CAPACITY, Event, Lifecycle, ResumeInput, WorkerError,
    document::Conversation,
    lookup::ActiveDocument,
    next_event,
    operations::{self, Operation, StopSignal},
    output::{DirectCandidate, DirectChoice, ReadyReply},
    resources::Resources,
    transport::{FirstWriteClaim, WriteCommand, WriteExpiry, WriteScope, WriteStatus},
};

pub(super) const TERMINAL_WRITE_GRACE: Duration = Duration::from_secs(1);

pub(super) struct Pending {
    id: RequestId,
    pub(super) deadline: Instant,
    pub(super) operation: Operation,
}

impl Pending {
    #[cfg(test)]
    pub(super) fn accept(
        control: WireControl,
        received: Instant,
        epoch: Epoch,
        last_id: u64,
        resources: &Resources,
    ) -> Result<Self, WorkerError> {
        let (id, deadline, request) = direct_request(control, received, epoch, last_id)?;
        Self::from_request(id, deadline, request, resources, false)
    }

    fn from_request(
        id: RequestId,
        deadline: Instant,
        request: WireRequest,
        resources: &Resources,
        document_plans: bool,
    ) -> Result<Self, WorkerError> {
        if request.parent_document.is_some() {
            return Err(WorkerError::Protocol("document requests are unavailable"));
        }
        if matches!(request.operation, WireOperation::Document(_)) && !document_plans {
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

fn deadline(received: Instant, remaining_ms: u64) -> Result<Instant, WorkerError> {
    received
        .checked_add(Duration::from_millis(remaining_ms))
        .ok_or(WorkerError::Protocol("request deadline is out of range"))
}

/// The stop signal that a stop of this kind of call addresses in an operation, when it has one.
fn stop_of(call: StoppableCall, operation: &Operation) -> Option<&StopSignal> {
    match call {
        StoppableCall::WorkingRows => operation.stop(),
        StoppableCall::Plan => operation.plan_stop(),
    }
}

struct SettlementScope {
    kind: StoppableCall,
    stop: StopSignal,
    first_write: FirstWriteClaim,
}

enum Phase {
    Receiving(StreamId),
    Queued(Operation),
    Active {
        expired: WireReply,
        stop: Option<StopSignal>,
        ready: Option<Box<ReadyReply>>,
    },
    Writing {
        deadline: Option<WritingDeadline>,
        settlement: Option<SettlementScope>,
    },
    AwaitingSettlement(SettlementScope),
}

impl Phase {
    fn settlement(&self) -> Option<&SettlementScope> {
        match self {
            Self::Writing {
                settlement: Some(scope),
                ..
            }
            | Self::AwaitingSettlement(scope) => Some(scope),
            _ => None,
        }
    }

    fn has_deadline(&self) -> bool {
        match self {
            Self::Writing { deadline: None, .. } => false,
            Self::Writing {
                deadline: Some(deadline),
                settlement: None,
            } => !deadline.claim.flushed_in_time(),
            _ => true,
        }
    }
}

struct WritingDeadline {
    claim: FirstWriteClaim,
    expired: WireReply,
}

enum DeadlineAction {
    Retire(Option<WireControl>),
    Flushed,
}

enum Publication {
    None,
    Started,
    Expired(WireControl),
}

struct RequestRecord {
    deadline: Instant,
    phase: Phase,
    document: Option<Box<ActiveDocument>>,
}

impl RequestRecord {
    fn terminal_ready(&self) -> bool {
        matches!(self.phase, Phase::Active { ready: Some(_), .. })
            && self
                .document
                .as_ref()
                .is_none_or(|document| !document.has_owned_turn_work())
    }

    fn cutoff(&self) -> Instant {
        self.document
            .as_ref()
            .and_then(|document| document.lookup_cutoff())
            .map_or(self.deadline, |cutoff| self.deadline.min(cutoff))
    }
}

struct Opening {
    id: RequestId,
    deadline: Instant,
    body: OpeningBody,
}

enum OpeningBody {
    Direct {
        request: WireRequest,
        resume: ResumeInput,
    },
    Transfer {
        stream: StreamId,
        transfer: ControlTransfer,
        approve: SyncSender<ControlTransfer>,
    },
}

impl Opening {
    fn asks_memory(&self) -> bool {
        matches!(
            &self.body,
            OpeningBody::Direct { request, .. } if matches!(request.operation, WireOperation::Memory)
        )
    }
}

struct ParkedOpening {
    opening: Opening,
    expiry: WireControl,
}

struct ArrowOutput {
    id: RequestId,
    next_is_final: bool,
    offer_direct: bool,
}

struct DocumentTransferScope {
    turn: WireDocumentTurn,
    child: Option<RequestId>,
}

impl DocumentTransferScope {
    fn address(&self) -> RequestId {
        self.child.unwrap_or(self.turn.request)
    }

    fn role(&self) -> TransferRole {
        match self.child {
            Some(_) => TransferRole::ChildRequest { parent: self.turn },
            None => TransferRole::Decide {
                ordinal: self.turn.ordinal,
            },
        }
    }
}

struct DocumentTransfer {
    scope: DocumentTransferScope,
    stream: StreamId,
    received: Instant,
    cutoff: Instant,
    approval: Option<DocumentTransferApproval>,
}

struct DocumentTransferApproval {
    after: Option<WriteScope>,
    transfer: ControlTransfer,
    send: SyncSender<ControlTransfer>,
}

impl DocumentTransfer {
    fn approve(&mut self, receipt: Option<WriteScope>) -> Result<(), WorkerError> {
        if Instant::now() < self.cutoff
            && let Some(approval) = self.approval.take_if(|approval| approval.after == receipt)
        {
            approval
                .send
                .try_send(approval.transfer)
                .map_err(|_| WorkerError::Protocol("transfer receiver closed"))?;
        }
        Ok(())
    }
}

struct Connection {
    epoch: Epoch,
    last_id: u64,
    resources: Resources,
    requests: HashMap<RequestId, RequestRecord>,
    /// The requests of the worker's memory, which the limit on outstanding requests does not count
    /// and which are answered without a lane. At most one is open; another may still be held while
    /// its reply is written, as any request is until its write is acknowledged.
    memory: HashSet<RequestId>,
    writer: Option<WriteScope>,
    arrow: Option<ArrowOutput>,
    parked: Option<ParkedOpening>,
    document_transfer: Option<DocumentTransfer>,
    document_policy: Option<TimeZonePolicy>,
}

impl Connection {
    fn new(epoch: Epoch, writing_welcome: bool) -> Self {
        Self {
            epoch,
            last_id: 0,
            resources: Resources::new(epoch),
            requests: HashMap::new(),
            memory: HashSet::new(),
            writer: writing_welcome.then_some(WriteScope::Connection),
            arrow: None,
            parked: None,
            document_transfer: None,
            document_policy: None,
        }
    }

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
            // It has a place of its own beside the outstanding requests: a worker that holds as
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
    fn outstanding(&self) -> usize {
        let memory = self
            .memory
            .iter()
            .filter(|id| self.requests.contains_key(id))
            .count();
        self.requests.len() - memory
    }

    fn promote_parked(&mut self) -> Result<(), WorkerError> {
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

    fn open(&mut self, id: RequestId, deadline: Instant, phase: Phase) {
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

    fn accept(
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

    fn queue_lookup(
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

    fn decide_document(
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

    fn queue_walk(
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

    fn stop_request(
        &mut self,
        control: &WireControl,
        kind: StoppableCall,
    ) -> Result<(), WorkerError> {
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol("stop has the wrong epoch"));
        }
        let id = control
            .request_id()
            .ok_or(WorkerError::Protocol("stop needs a request ID"))?;
        let missing = || {
            WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "stop does not name an admitted working rows request",
                StoppableCall::Plan => "stop does not name an admitted Plan request",
            })
        };
        let record = self.requests.get_mut(&id).ok_or_else(missing)?;
        let stop = match &record.phase {
            Phase::Queued(operation) => stop_of(kind, operation),
            Phase::Active { stop, .. }
                if record.document.is_some() == (kind == StoppableCall::Plan) =>
            {
                stop.as_ref()
            }
            Phase::Writing {
                settlement: Some(scope),
                ..
            }
            | Phase::AwaitingSettlement(scope)
                if scope.kind == kind =>
            {
                Some(&scope.stop)
            }
            _ => return Err(missing()),
        };
        let Some(stop) = stop else {
            return Err(WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "only working rows can be stopped",
                StoppableCall::Plan => "only a Plan can be stopped",
            }));
        };
        if !stop.request() {
            return Err(WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "working rows has already received a stop",
                StoppableCall::Plan => "Plan has already received a stop",
            }));
        }
        if let Some(document) = &mut record.document {
            document.stop_plan();
        }
        Ok(())
    }

    fn settle_request(
        &mut self,
        control: &WireControl,
        received: Instant,
        kind: StoppableCall,
    ) -> Result<(), WorkerError> {
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol("settlement has the wrong epoch"));
        }
        let missing_scope = || {
            WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "settlement does not name unsettled working rows",
                StoppableCall::Plan => "settlement does not name an unsettled Plan",
            })
        };
        let id = control.request_id().ok_or_else(missing_scope)?;
        let record = self.requests.get_mut(&id).ok_or_else(missing_scope)?;
        let scope = record
            .phase
            .settlement()
            .filter(|scope| scope.kind == kind)
            .ok_or_else(missing_scope)?;
        if received >= record.deadline {
            return Err(WorkerError::Protocol(
                "settlement arrived after its request deadline",
            ));
        }
        if !scope
            .first_write
            .first()
            .is_some_and(|claimed| claimed <= received)
        {
            return Err(WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => {
                    "settlement arrived before the working rows reply write"
                }
                StoppableCall::Plan => "settlement arrived before the Plan reply write",
            }));
        }
        if let Phase::Writing { settlement, .. } = &mut record.phase {
            *settlement = None;
        } else {
            self.requests.remove(&id);
        }
        Ok(())
    }

    fn acknowledge(
        &mut self,
        receipt: WriteScope,
        written: Result<WriteStatus, WorkerError>,
    ) -> Result<bool, WorkerError> {
        let scope = self
            .writer
            .ok_or(WorkerError::Protocol("unexpected stdout acknowledgement"))?;
        check_receipt_scope(scope, receipt)?;
        match written? {
            WriteStatus::Flushed => {}
            WriteStatus::InputClosed | WriteStatus::ExpiredAfterStart => return Ok(false),
            WriteStatus::ExpiredBeforeStart => {
                return Err(WorkerError::Protocol("unexpected skipped stdout reply"));
            }
        }
        if let WriteScope::Walk(turn) = scope {
            let record = self
                .requests
                .get_mut(&turn.request)
                .ok_or(WorkerError::Protocol("no document owns the walk receipt"))?;
            let policy = self
                .document_policy
                .ok_or(WorkerError::Protocol("document requests are unavailable"))?;
            let live = Instant::now() < record.cutoff();
            record
                .document
                .as_mut()
                .ok_or(WorkerError::Protocol("no document owns the walk receipt"))?
                .acknowledged_walk(turn.ordinal, live, policy)?;
        }
        if let WriteScope::Lookup { turn, id } = scope {
            let policy = self
                .document_policy
                .ok_or(WorkerError::Protocol("document requests are unavailable"))?;
            let record = self
                .requests
                .get_mut(&turn.request)
                .ok_or(WorkerError::Protocol("no document owns the lookup receipt"))?;
            let document = record
                .document
                .as_mut()
                .ok_or(WorkerError::Protocol("no document owns the lookup receipt"))?;
            document.acknowledged_lookup(turn, id, policy)?;
        }
        if let WriteScope::Request(id) = scope {
            if let Some(arrow) = self.arrow.as_ref().filter(|arrow| arrow.id == id) {
                if !arrow.next_is_final {
                    return Err(WorkerError::Protocol(
                        "a nonfinal Arrow turn cannot acknowledge the reply",
                    ));
                }
                self.arrow = None;
            }
            let record = self
                .requests
                .get_mut(&id)
                .ok_or(WorkerError::Protocol("no request owns the stdout write"))?;
            let Phase::Writing { settlement, .. } = &mut record.phase else {
                return Err(WorkerError::Protocol("no request owns the stdout write"));
            };
            if let Some(settlement) = settlement.take() {
                record.phase = Phase::AwaitingSettlement(settlement);
            } else {
                self.requests.remove(&id);
            }
        }
        if let Some(transfer) = &mut self.document_transfer {
            transfer.approve(Some(scope))?;
        }
        self.writer = None;
        Ok(true)
    }

    fn reserve(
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

    fn completed(&mut self, control: WireControl, resume: ResumeInput) -> Result<(), WorkerError> {
        if let Some(transfer) = self.document_transfer.take() {
            if transfer.approval.is_some() {
                return Err(WorkerError::Protocol(
                    "document transfer body was not approved",
                ));
            }
            if control.epoch() != self.epoch
                || control.request_id() != Some(transfer.scope.address())
            {
                return Err(WorkerError::Protocol(
                    "reassembled document control has the wrong scope",
                ));
            }
            let turn = transfer.scope.turn;
            match (transfer.scope.child, control.body()) {
                (Some(child), ControlBody::Request(request))
                    if request.parent_document == Some(turn) =>
                {
                    let ControlBody::Request(request) = control.into_body() else {
                        unreachable!("checked reassembled lookup");
                    };
                    self.queue_lookup(
                        turn,
                        child,
                        transfer.received,
                        transfer.cutoff,
                        request.operation,
                    )?;
                }
                (None, ControlBody::Decide(decision)) if decision.ordinal == turn.ordinal => {
                    self.decide_document(control, transfer.received)?;
                }
                _ => {
                    return Err(WorkerError::Protocol(
                        "reassembled document control has the wrong scope",
                    ));
                }
            }
            resume.resume();
            return Ok(());
        }
        let Some((id, opening_stream, record)) =
            self.requests
                .iter_mut()
                .find_map(|(&id, record)| match record.phase {
                    Phase::Receiving(stream) => Some((id, stream, record)),
                    _ => None,
                })
        else {
            return Err(WorkerError::Protocol("no transfer is reserved"));
        };
        if control.epoch() != self.epoch || control.request_id() != Some(id) {
            return Err(WorkerError::Protocol(
                "reassembled control has the wrong correlation",
            ));
        }
        let ControlBody::Request(request) = control.into_body() else {
            return Err(WorkerError::Protocol("expected a reassembled request"));
        };
        let mut pending = Pending::from_request(
            id,
            record.deadline,
            request,
            &self.resources,
            self.document_policy.is_some(),
        )?;
        if let Operation::Document(execution) = &mut pending.operation {
            execution.opening_stream = Some(opening_stream);
        }
        record.phase = Phase::Queued(pending.operation);
        resume.resume();
        Ok(())
    }

    fn due(&self) -> Option<(RequestId, Instant)> {
        self.requests
            .iter()
            .filter(|(_, record)| record.phase.has_deadline())
            .map(|(&id, record)| (id, record.cutoff()))
            .chain(
                self.parked
                    .iter()
                    .map(|parked| (parked.opening.id, parked.opening.deadline)),
            )
            .chain(
                self.document_transfer
                    .iter()
                    .map(|transfer| (transfer.scope.turn.request, transfer.cutoff)),
            )
            .min_by_key(|(id, due)| (*due, id.get()))
    }

    fn expired(&mut self, id: RequestId) -> Result<DeadlineAction, WorkerError> {
        if self
            .parked
            .as_ref()
            .is_some_and(|parked| parked.opening.id == id)
        {
            return Ok(DeadlineAction::Retire(
                self.parked.take().map(|parked| parked.expiry),
            ));
        }
        if let Some(RequestRecord {
            phase:
                Phase::Writing {
                    deadline: Some(deadline),
                    settlement,
                },
            ..
        }) = self.requests.get(&id)
        {
            match deadline.claim.expire(settlement.is_some()) {
                WriteExpiry::Begun => return Ok(DeadlineAction::Retire(None)),
                WriteExpiry::Flushed => return Ok(DeadlineAction::Flushed),
                WriteExpiry::Withheld => {}
            }
        }
        if self
            .requests
            .get(&id)
            .and_then(|record| record.document.as_ref())
            .is_some_and(|document| {
                document.conversation.expire_walk_write() == Some(WriteExpiry::Begun)
                    || document.lookup_write_begun()
            })
        {
            return Ok(DeadlineAction::Retire(None));
        }
        // A flushed Walk or lookup answer is an intermediate writer boundary.
        // The parent still needs its typed terminal after the exact receipt.
        let record = self
            .requests
            .remove(&id)
            .ok_or(WorkerError::Protocol("no request has a deadline"))?;
        if let Some(transfer) = self
            .document_transfer
            .take_if(|transfer| transfer.scope.turn.request == id)
        {
            let notice = transfer_expired(self.epoch, transfer.scope.address(), transfer.stream)?;
            return Ok(DeadlineAction::Retire(Some(notice)));
        }
        let notice = match record.phase {
            Phase::Receiving(stream) => transfer_expired(self.epoch, id, stream)?,
            Phase::Queued(operation) => reply(self.epoch, id, operation.expired())?,
            Phase::Active { expired, .. } => reply(self.epoch, id, expired)?,
            Phase::AwaitingSettlement(_) => return Ok(DeadlineAction::Retire(None)),
            Phase::Writing {
                deadline: Some(deadline),
                ..
            } => reply(self.epoch, id, deadline.expired)?,
            Phase::Writing { deadline: None, .. } => {
                return Err(WorkerError::Protocol("no request has a deadline"));
            }
        };
        Ok(DeadlineAction::Retire(Some(notice)))
    }

    fn answered_lookup(
        &mut self,
        turn: WireDocumentTurn,
        id: RequestId,
        answer: Result<WireReply, ModelError>,
    ) -> Result<(), WorkerError> {
        let Some(RequestRecord {
            phase: Phase::Active { ready: None, .. },
            document: Some(document),
            ..
        }) = self.requests.get_mut(&turn.request)
        else {
            return Err(WorkerError::Protocol(
                "no active document owns the lookup answer",
            ));
        };
        document.answered_lookup(self.epoch, turn, id, answer.map_err(WorkerError::Model)?)
    }

    fn answered(
        &mut self,
        id: RequestId,
        answer: Result<operations::Outcome, ModelError>,
        now: Instant,
    ) -> Result<Option<WireControl>, WorkerError> {
        let cutoff = self.requests.get(&id).map(RequestRecord::cutoff);
        let Some(RequestRecord {
            phase: Phase::Active { ready, stop, .. },
            document,
            ..
        }) = self.requests.get_mut(&id)
        else {
            if self
                .requests
                .values()
                .any(|record| matches!(record.phase, Phase::Active { ready: None, .. }))
            {
                return Err(WorkerError::Protocol(
                    "native answer has the wrong request ID",
                ));
            }
            return Err(WorkerError::Protocol("unexpected native answer"));
        };
        if ready.is_some() {
            return Err(WorkerError::Protocol("unexpected native answer"));
        }
        // A panic of Polars answers its request and ends the worker, whatever the deadline.
        let answer = match answer {
            Ok(operations::Outcome::Panicked(panicked)) => {
                return reply(self.epoch, id, panicked).map(Some);
            }
            other => other,
        };
        if let Ok(outcome) = &answer
            && let Some(retiring) = outcome.working_rows_retirement()
        {
            return reply(self.epoch, id, retiring).map(Some);
        }
        if cutoff.is_some_and(|deadline| now >= deadline) {
            let DeadlineAction::Retire(notice) = self.expired(id)? else {
                unreachable!("a native result has no flushed reply");
            };
            return Ok(notice);
        }
        if let Ok(outcome) = &answer {
            if let Some(retiring) = outcome.document_retirement() {
                return reply(self.epoch, id, retiring).map(Some);
            }
            let stopped = outcome.is_cooperatively_stopped_plan();
            if stopped && !(document.is_some() && stop.as_ref().is_some_and(StopSignal::requested))
            {
                return Err(WorkerError::Protocol(
                    "Plan stopped without a matching request",
                ));
            }
            if document.as_ref().is_some_and(|document| {
                document.has_owned_turn_work() && !(stopped && document.is_stopping())
            }) {
                return Err(WorkerError::Protocol(
                    "document answered with an active walk",
                ));
            }
        }
        *ready = Some(Box::new(ReadyReply::new(
            self.epoch,
            id,
            answer.map_err(WorkerError::Model)?,
        )?));
        Ok(None)
    }

    fn arrow_boundary(&mut self, id: RequestId, next_is_final: bool) -> Result<(), WorkerError> {
        check_receipt_scope(
            self.writer
                .ok_or(WorkerError::Protocol("unexpected Arrow boundary"))?,
            WriteScope::Request(id),
        )?;
        let Some(arrow) = self
            .arrow
            .as_mut()
            .filter(|arrow| arrow.id == id && !arrow.next_is_final)
        else {
            return Err(WorkerError::Protocol(
                "Arrow boundary has the wrong scope or turn",
            ));
        };
        arrow.next_is_final = next_is_final;
        arrow.offer_direct = true;
        self.writer = None;
        Ok(())
    }

    fn publish_ready(
        &mut self,
        writes: &SyncSender<WriteCommand>,
    ) -> Result<Publication, WorkerError> {
        if self.writer.is_some() {
            return Ok(Publication::None);
        }
        if let Some(arrow) = &self.arrow {
            let id = arrow.id;
            if arrow.offer_direct {
                let direct = self.publish_direct(writes)?;
                if !matches!(direct, Publication::None) {
                    self.arrow
                        .as_mut()
                        .expect("the open Arrow reply")
                        .offer_direct = false;
                    return Ok(direct);
                }
            }
            self.writer = Some(send_write(writes, WriteCommand::AdvanceArrow(id))?);
            return Ok(Publication::Started);
        }
        if self.publish_lookup(writes)? {
            return Ok(Publication::Started);
        }
        let id = self
            .requests
            .iter()
            .filter(|(_, record)| {
                record.terminal_ready()
                    || record
                        .document
                        .as_ref()
                        .is_some_and(|document| document.conversation.queued())
            })
            .map(|(&id, _)| id)
            .min_by_key(|id| id.get());
        let Some(id) = id else {
            return Ok(Publication::None);
        };
        let record = self.requests.get_mut(&id).expect("selected live request");
        if let Some(document) = record
            .document
            .as_mut()
            .filter(|document| document.conversation.queued())
        {
            let command = document
                .conversation
                .publish(self.epoch, id, record.deadline)?;
            self.writer = Some(send_write(writes, command)?);
            return Ok(Publication::Started);
        }
        let claim = FirstWriteClaim::new(self.requests[&id].deadline);
        self.publish_reply(id, claim, None, writes)
    }

    fn publish_lookup(&mut self, writes: &SyncSender<WriteCommand>) -> Result<bool, WorkerError> {
        let direct_only = self.arrow.is_some();
        for document in self
            .requests
            .values_mut()
            .filter_map(|record| record.document.as_mut())
        {
            if let Some(command) = document.publish_lookup(direct_only)? {
                self.writer = Some(send_write(writes, command)?);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn publish_direct(
        &mut self,
        writes: &SyncSender<WriteCommand>,
    ) -> Result<Publication, WorkerError> {
        if self.publish_lookup(writes)? {
            return Ok(Publication::Started);
        }
        let mut ready_ids: Vec<_> = self
            .requests
            .iter()
            .filter(|(_, record)| record.terminal_ready())
            .map(|(&id, _)| id)
            .collect();
        ready_ids.sort_unstable_by_key(|id| id.get());
        for id in ready_ids {
            let record = &self.requests[&id];
            let Phase::Active {
                ready: Some(ready), ..
            } = &record.phase
            else {
                unreachable!("selected ready output");
            };
            let claim = FirstWriteClaim::new(record.deadline);
            match ready.preview_direct(&self.resources, Some(&claim))? {
                DirectChoice::Fits(direct) => {
                    return self.publish_reply(id, claim, Some(direct), writes);
                }
                DirectChoice::Deferred => {}
                DirectChoice::Expired => {
                    let DeadlineAction::Retire(Some(notice)) = self.expired(id)? else {
                        unreachable!("an unpublished reply has a typed terminal");
                    };
                    return Ok(Publication::Expired(notice));
                }
            }
        }
        Ok(Publication::None)
    }

    fn publish_reply(
        &mut self,
        id: RequestId,
        claim: FirstWriteClaim,
        direct: Option<DirectCandidate>,
        writes: &SyncSender<WriteCommand>,
    ) -> Result<Publication, WorkerError> {
        let record = self.requests.remove(&id).expect("the selected request");
        let Phase::Active {
            stop,
            ready: Some(ready),
            expired,
        } = record.phase
        else {
            unreachable!("selected native output");
        };
        if claim.expired() {
            return reply(self.epoch, id, expired).map(Publication::Expired);
        }
        let command = match direct {
            Some(direct) => {
                Some((*ready).commit_direct(&mut self.resources, direct, Some(claim.clone()))?)
            }
            None => (*ready).select(&mut self.resources, Some(claim.clone()))?,
        };
        let Some(command) = command else {
            return reply(self.epoch, id, expired).map(Publication::Expired);
        };
        if let WriteCommand::Block(packet, _) = &command {
            self.arrow = Some(ArrowOutput {
                id,
                next_is_final: packet.first_is_final(),
                offer_direct: false,
            });
        }
        let settlement = stop.map(|stop| SettlementScope {
            kind: if record.document.is_some() {
                StoppableCall::Plan
            } else {
                StoppableCall::WorkingRows
            },
            stop,
            first_write: claim.clone(),
        });
        self.writer = Some(send_write(writes, command)?);
        self.requests.insert(
            id,
            RequestRecord {
                deadline: record.deadline,
                document: None,
                phase: Phase::Writing {
                    deadline: Some(WritingDeadline { claim, expired }),
                    settlement,
                },
            },
        );
        Ok(Publication::Started)
    }

    fn retire_expired(
        &mut self,
        id: RequestId,
        inbox: &mut EventInbox<'_>,
        writes: &SyncSender<WriteCommand>,
        writer_at_boundary: bool,
    ) -> Result<bool, WorkerError> {
        match self.expired(id)? {
            DeadlineAction::Retire(Some(notice)) => {
                let writing = if writer_at_boundary {
                    None
                } else {
                    self.writer
                };
                retire(
                    inbox,
                    writes,
                    writing,
                    self.arrow.as_ref().map(|arrow| arrow.id),
                    notice,
                )?;
                Ok(true)
            }
            DeadlineAction::Retire(None) => Ok(true),
            DeadlineAction::Flushed => Ok(false),
        }
    }

    fn ready(&mut self) -> Option<Pending> {
        if self.writer == Some(WriteScope::Connection) {
            return None;
        }
        let id = self
            .requests
            .iter()
            .filter(|(_, record)| matches!(record.phase, Phase::Queued(_)))
            .map(|(&id, _)| id)
            .min_by_key(|id| id.get())?;
        let RequestRecord {
            deadline,
            phase: Phase::Queued(operation),
            ..
        } = self.requests.remove(&id).expect("the queued request")
        else {
            unreachable!("selected queued input");
        };
        Some(Pending {
            id,
            deadline,
            operation,
        })
    }
}

fn transfer_expired(
    epoch: Epoch,
    id: RequestId,
    stream: StreamId,
) -> Result<WireControl, WorkerError> {
    WireControl::new(epoch, Some(id), ControlBody::TransferExpired { stream })
        .map_err(WorkerError::Control)
}

pub(super) fn serve(
    epoch: Epoch,
    events: &Receiver<Event>,
    mut launch: impl FnMut(operations::Job) -> Result<(), WorkerError>,
    lifecycle: &Arc<Lifecycle>,
    writes: &SyncSender<WriteCommand>,
    writing_welcome: bool,
    document_policy: Option<TimeZonePolicy>,
) -> Result<(), WorkerError> {
    let mut connection = Connection::new(epoch, writing_welcome);
    connection.document_policy = document_policy;
    let mut inbox = EventInbox::new(events);
    loop {
        let due = connection.due();
        if let Some((id, deadline)) = due
            && Instant::now() >= deadline
        {
            if let Some(scope) = connection
                .requests
                .get(&id)
                .and_then(|record| record.phase.settlement())
                && let Some(Event::Received(control, received, resume)) =
                    inbox.timely_settlement(epoch, id, deadline, scope.kind)
            {
                connection.accept(control, received, resume)?;
                continue;
            }
            if connection.retire_expired(id, &mut inbox, writes, false)? {
                return Ok(());
            }
        }
        connection.promote_parked()?;
        match connection.publish_ready(writes)? {
            Publication::None => {}
            Publication::Started => continue,
            Publication::Expired(notice) => {
                return retire(
                    &mut inbox,
                    writes,
                    None,
                    connection.arrow.as_ref().map(|arrow| arrow.id),
                    notice,
                );
            }
        }
        if let Some(Pending {
            id,
            deadline,
            mut operation,
        }) = connection.ready()
        {
            let expired = operation.expired();
            let stop = operation.plan_stop().or_else(|| operation.stop()).cloned();
            let (document, decisions) = if let Operation::Document(execution) = &mut operation {
                let (decisions, receiver) = std::sync::mpsc::sync_channel(1);
                let mut document = ActiveDocument::new(
                    Conversation::new(decisions),
                    execution.take_named_frames(),
                );
                if let Some(stream) = execution.opening_stream.take() {
                    document.retain_input_stream(stream)?;
                }
                if stop.as_ref().is_some_and(StopSignal::requested) {
                    document.stop_plan();
                }
                (Some(Box::new(document)), Some(receiver))
            } else {
                (None, None)
            };
            let ready = if let Some(reply) = operation.inline_reply() {
                Some(Box::new(ReadyReply::new(
                    epoch,
                    id,
                    operations::Outcome::Reply(reply),
                )?))
            } else {
                let Some(permit) = lifecycle.start_native(id)? else {
                    return Ok(());
                };
                launch(operations::Job {
                    permit,
                    operation,
                    context: RequestContext::new(deadline),
                    decisions,
                })?;
                None
            };
            let phase = Phase::Active {
                expired,
                stop,
                ready,
            };
            connection.requests.insert(
                id,
                RequestRecord {
                    deadline,
                    phase,
                    document,
                },
            );
            continue;
        }

        let Some(event) = inbox.next(due.map(|(_, deadline)| deadline))? else {
            continue;
        };
        if let Event::Written {
            scope,
            written: Err(error),
        } = event
        {
            let expected = connection
                .writer
                .ok_or(WorkerError::Protocol("unexpected stdout acknowledgement"))?;
            check_receipt_scope(expected, scope)?;
            return Err(error);
        }
        if let Some((id, deadline)) = due
            && Instant::now() >= deadline
            && connection.requests.get(&id).is_some_and(|record| {
                matches!(
                    record.phase,
                    Phase::Writing { .. } | Phase::AwaitingSettlement(_)
                ) || record.document.is_some()
            })
        {
            // Re-run expiry arbitration with the received event still in hand.
            // Retirement may need this exact writer receipt to reach a safe boundary.
            inbox.pending.push_front(event);
            continue;
        }
        match event {
            Event::InputEnded => return Ok(()),
            Event::Received(control, received, resume) => {
                connection.accept(control, received, resume)?
            }
            Event::Announced(control, received, approve) => {
                connection.reserve(control, received, approve)?;
            }
            Event::Reassembled(control, resume) => connection.completed(control, resume)?,
            Event::WalkReady {
                parent,
                observation,
            } => connection.queue_walk(parent, observation)?,
            Event::LookupAnswered { scope, id, answer } => {
                connection.answered_lookup(scope, id, answer)?;
            }
            Event::Answered { id, answer } => {
                if let Some(notice) = connection.answered(id, answer, Instant::now())? {
                    return retire(
                        &mut inbox,
                        writes,
                        connection.writer,
                        connection.arrow.as_ref().map(|arrow| arrow.id),
                        notice,
                    );
                }
            }
            Event::ArrowBoundary { id, next_is_final } => {
                connection.arrow_boundary(id, next_is_final)?
            }
            Event::Written { scope, written } => {
                if matches!(written, Ok(WriteStatus::ExpiredBeforeStart)) {
                    let expected = connection
                        .writer
                        .ok_or(WorkerError::Protocol("unexpected stdout acknowledgement"))?;
                    check_receipt_scope(expected, scope)?;
                    let id = match scope {
                        WriteScope::Request(id) => id,
                        WriteScope::Walk(turn) | WriteScope::Lookup { turn, .. } => turn.request,
                        WriteScope::Connection => {
                            return Err(WorkerError::Protocol(
                                "a connection reply cannot expire before writing",
                            ));
                        }
                    };
                    if connection.retire_expired(id, &mut inbox, writes, true)? {
                        return Ok(());
                    }
                    return Err(WorkerError::Protocol(
                        "a skipped stdout reply was already flushed",
                    ));
                }
                if !connection.acknowledge(scope, written)? {
                    return Ok(());
                }
            }
        }
    }
}

pub(super) fn reply(
    epoch: Epoch,
    id: RequestId,
    reply: WireReply,
) -> Result<WireControl, WorkerError> {
    WireControl::new(epoch, Some(id), ControlBody::Reply(reply)).map_err(WorkerError::Control)
}

pub(super) fn send_control(
    writes: &SyncSender<WriteCommand>,
    control: WireControl,
) -> Result<WriteScope, WorkerError> {
    send_write(writes, WriteCommand::Control(control, None))
}

fn send_write(
    writes: &SyncSender<WriteCommand>,
    command: WriteCommand,
) -> Result<WriteScope, WorkerError> {
    let scope = command.scope();
    writes
        .try_send(command)
        .map_err(|_| WorkerError::Protocol("stdout writer is unavailable"))?;
    Ok(scope)
}

fn receive(events: &Receiver<Event>, due: Option<Instant>) -> Result<Option<Event>, WorkerError> {
    let Some(due) = due else {
        return next_event(events).map(Some);
    };
    match events.recv_timeout(due.saturating_duration_since(Instant::now())) {
        Ok(event) => Ok(Some(event)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => {
            Err(WorkerError::Protocol("worker event channel closed"))
        }
    }
}

fn check_receipt_scope(expected: WriteScope, receipt: WriteScope) -> Result<(), WorkerError> {
    if receipt != expected {
        return Err(WorkerError::Protocol(
            "stdout acknowledgement has the wrong scope",
        ));
    }
    Ok(())
}

struct EventInbox<'a> {
    events: &'a Receiver<Event>,
    pending: VecDeque<Event>,
}

impl<'a> EventInbox<'a> {
    fn new(events: &'a Receiver<Event>) -> Self {
        Self {
            events,
            pending: VecDeque::new(),
        }
    }

    fn next(&mut self, due: Option<Instant>) -> Result<Option<Event>, WorkerError> {
        if let Some(event) = self.pending.pop_front() {
            return Ok(Some(event));
        }
        receive(self.events, due)
    }

    fn timely_settlement(
        &mut self,
        epoch: Epoch,
        id: RequestId,
        due: Instant,
        kind: StoppableCall,
    ) -> Option<Event> {
        let qualifies = |event: &Event| {
            matches!(event,
                Event::Received(control, received, _)
                    if *received < due && control.epoch() == epoch && control.request_id() == Some(id)
                        && matches!(control.body(), ControlBody::Settle { call } if *call == kind)
            )
        };
        if let Some(index) = self.pending.iter().position(qualifies) {
            return self.pending.remove(index);
        }
        // Do not wait for the reader. At most the admitted mailbox is retained, and
        // every other event remains in its original relative order.
        while self.pending.len() < EVENT_CAPACITY {
            let Ok(event) = self.events.try_recv() else {
                break;
            };
            if qualifies(&event) {
                return Some(event);
            }
            self.pending.push_back(event);
        }
        None
    }

    fn wait_for_write(
        &mut self,
        due: Instant,
        expected: WriteScope,
        arrow_boundary: bool,
    ) -> Result<bool, WorkerError> {
        while Instant::now() < due {
            match self.next(Some(due))? {
                Some(Event::Written { scope, written }) => {
                    check_receipt_scope(expected, scope)?;
                    return written.map(|status| {
                        matches!(
                            status,
                            WriteStatus::Flushed
                                | WriteStatus::ExpiredBeforeStart
                                | WriteStatus::ExpiredAfterStart
                        )
                    });
                }
                Some(Event::ArrowBoundary { id, .. }) => {
                    check_receipt_scope(expected, WriteScope::Request(id))?;
                    if !arrow_boundary {
                        return Err(WorkerError::Protocol("unexpected Arrow boundary"));
                    }
                    return Ok(true);
                }
                Some(Event::InputEnded) => return Ok(false),
                Some(_) => {}
                None => break,
            }
        }
        Err(WorkerError::Protocol("timed out flushing terminal control"))
    }
}

pub(super) fn wait_for_write(
    events: &Receiver<Event>,
    due: Instant,
    expected: WriteScope,
) -> Result<bool, WorkerError> {
    EventInbox::new(events).wait_for_write(due, expected, false)
}

fn retire(
    inbox: &mut EventInbox<'_>,
    writes: &SyncSender<WriteCommand>,
    writing: Option<WriteScope>,
    arrow: Option<RequestId>,
    notice: WireControl,
) -> Result<(), WorkerError> {
    let due = Instant::now() + TERMINAL_WRITE_GRACE;
    if let Some(scope) = writing
        && !inbox.wait_for_write(
            due,
            scope,
            arrow.is_some_and(|id| scope == WriteScope::Request(id)),
        )?
    {
        return Ok(());
    }
    let terminal = if arrow.is_some() {
        // A direct terminal can pass at a completed Arrow frame boundary. Do not
        // convert it to a contiguous control transfer while the body is open.
        let id = notice.request_id().ok_or(WorkerError::Protocol(
            "Arrow retirement needs a request scope",
        ))?;
        let frame = notice.encode().map_err(WorkerError::Control)?;
        send_write(
            writes,
            WriteCommand::Direct {
                id,
                frame,
                first_write: None,
            },
        )?
    } else {
        send_control(writes, notice)?
    };
    inbox.wait_for_write(due, terminal, false)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_plan_engine_error_requires_its_exact_writer_receipt_and_settlement() {
        use super::super::document::NamedFrames;
        use dageist_engine_contract::EngineError;
        use dageist_engine_contract::polars::QueryError;
        use dageist_engine_contract::wire::{WireEngineError, WireResult};
        use std::sync::mpsc;

        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(2).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let terminal = WriteScope::Request(id);
        let settle = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Settle {
                call: StoppableCall::Plan,
            },
        )
        .unwrap();
        let wrong = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            },
        )
        .unwrap();

        for settle_before_receipt in [false, true] {
            let mut connection = Connection::new(epoch, false);
            connection.document_policy = Some(TimeZonePolicy::Validate);
            connection.open(
                id,
                deadline,
                Phase::Active {
                    expired: WireReply::Document(WireResult::Engine(WireEngineError::from_model(
                        &EngineError::deadline_exceeded("engine request"),
                    ))),
                    stop: Some(StopSignal::default()),
                    ready: None,
                },
            );
            let (decisions, _native) = mpsc::sync_channel(1);
            connection.requests.get_mut(&id).unwrap().document = Some(Box::new(
                ActiveDocument::new(Conversation::new(decisions), NamedFrames::default()),
            ));
            let answer = operations::Outcome::Document(Err(QueryError::Engine(
                EngineError::request("deciding the Plan", "ordinary gate error"),
            )));
            assert!(
                connection
                    .answered(id, Ok(answer), Instant::now())
                    .unwrap()
                    .is_none()
            );

            let (writes, writer) = mpsc::sync_channel(1);
            assert!(matches!(
                connection.publish_ready(&writes).unwrap(),
                Publication::Started
            ));
            assert!(
                connection
                    .settle_request(&settle, Instant::now(), StoppableCall::Plan)
                    .is_err()
            );
            let command = writer.try_recv().unwrap();
            assert_eq!(command.scope(), terminal);
            let mut bytes = Vec::new();
            let written = command.write(&mut bytes, &Lifecycle::default()).unwrap();
            assert_eq!(written, WriteStatus::Flushed);
            let (control, _) = super::super::transport::read_control(&mut bytes.as_slice())
                .unwrap()
                .unwrap();
            let ControlBody::Reply(WireReply::Document(WireResult::Engine(error))) =
                control.into_body()
            else {
                panic!("expected the ordinary typed Engine result");
            };
            let error = error.into_model();
            assert!(error.is_invalid_request());
            assert_eq!(error.to_string(), "deciding the Plan: ordinary gate error");
            assert!(
                connection
                    .settle_request(&wrong, Instant::now(), StoppableCall::WorkingRows)
                    .is_err()
            );

            if settle_before_receipt {
                connection
                    .settle_request(&settle, Instant::now(), StoppableCall::Plan)
                    .unwrap();
                assert!(connection.requests.contains_key(&id));
                connection.acknowledge(terminal, Ok(written)).unwrap();
            } else {
                connection.acknowledge(terminal, Ok(written)).unwrap();
                assert!(connection.requests.contains_key(&id));
                connection
                    .settle_request(&settle, Instant::now(), StoppableCall::Plan)
                    .unwrap();
            }
            assert!(!connection.requests.contains_key(&id));
            assert!(
                connection
                    .settle_request(&settle, Instant::now(), StoppableCall::Plan)
                    .is_err()
            );
        }
    }

    #[test]
    fn successive_decide_transfers_reject_a_reused_stream_before_approval() {
        use super::super::document::{GateCommand, NamedFrames};
        use dageist_engine_contract::wire::{
            ChunkAddress, WireCall, WireChunk, WireContinuation, WireDecision, WireResult,
            WireSchema, WireStepId, WireWalkTurn,
        };
        use dageist_engine_contract::{Call, Schema, StepId};
        use std::sync::mpsc;

        let epoch = Epoch::new(1).unwrap();
        let parent = RequestId::new(2).unwrap();
        let due = Instant::now() + Duration::from_secs(15);
        let mut connection = Connection::new(epoch, false);
        connection.document_policy = Some(TimeZonePolicy::Validate);
        let (decisions, native) = mpsc::sync_channel(1);
        connection.open(
            parent,
            due,
            Phase::Active {
                expired: WireReply::Document(WireResult::Value(None)),
                stop: None,
                ready: None,
            },
        );
        connection.requests.get_mut(&parent).unwrap().document = Some(Box::new(
            ActiveDocument::new(Conversation::new(decisions), NamedFrames::default()),
        ));
        let (writes, writer) = mpsc::sync_channel(1);
        let step = StepId::new("step").unwrap();
        let begin_turn = |connection: &mut Connection, ordinal| {
            connection
                .queue_walk(
                    parent,
                    WireWalkTurn {
                        index: ordinal,
                        id: WireStepId::from_model(&step),
                        ordinal,
                        schema: WireSchema::from_model(&Schema::default()).unwrap(),
                    },
                )
                .unwrap();
            assert!(matches!(
                connection.publish_ready(&writes).unwrap(),
                Publication::Started
            ));
            let command = writer.try_recv().unwrap();
            let scope = WriteScope::Walk(WireDocumentTurn {
                request: parent,
                ordinal,
            });
            assert_eq!(command.scope(), scope);
            let written = command.write(&mut Vec::new(), &Lifecycle::default());
            assert!(matches!(written, Ok(WriteStatus::Flushed)));
            (scope, written)
        };

        let allow = WireDecision::Allow {
            index: 0,
            id: WireStepId::from_model(&step),
            ordinal: 0,
            call: WireCall::from_model(&Call::from_parts("LazyFrame.head", Vec::new())).unwrap(),
            links: Vec::new(),
            unjudged: false,
        };
        let decision = |ordinal, decision| {
            WireControl::new(
                epoch,
                Some(parent),
                ControlBody::Decide(WireContinuation {
                    ordinal,
                    remaining_ms: 15_000,
                    decision,
                }),
            )
            .unwrap()
        };
        let declare = |ordinal, stream, payload_len| {
            let stream = StreamId::new(stream).unwrap();
            let metadata = ControlStream {
                stream,
                role: TransferRole::Decide { ordinal },
                length: u64::try_from(payload_len).unwrap(),
                remaining_ms: Some(15_000),
            };
            let announcement =
                WireControl::new(epoch, Some(parent), ControlBody::Transfer(metadata)).unwrap();
            (stream, announcement)
        };
        let complete = |connection: &mut Connection,
                        mut transfer: ControlTransfer,
                        stream,
                        frame: &dageist_engine_contract::wire::WireFrame| {
            let chunk =
                WireChunk::encode(ChunkAddress::new(epoch, parent, stream, 0), frame.payload())
                    .unwrap();
            let assembled = transfer.push(&chunk).unwrap().unwrap();
            let (resume, ready) = ResumeInput::pause();
            connection.completed(assembled, resume).unwrap();
            assert_eq!(ready.try_recv(), Ok(()));
        };

        let (first_receipt, written) = begin_turn(&mut connection, 0);
        let first = decision(0, allow).encode().unwrap();
        let (stream, declaration) = declare(0, 44, first.payload().len());
        let (approve, reader) = mpsc::sync_channel(1);
        let announced = Instant::now();
        connection.reserve(declaration, announced, approve).unwrap();
        let reserved = connection.document_transfer.as_ref().unwrap();
        assert_eq!(
            (reserved.stream, reserved.received, reserved.cutoff),
            (stream, announced, due)
        );
        assert!(matches!(reader.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(
            connection
                .acknowledge(
                    WriteScope::Walk(WireDocumentTurn {
                        request: parent,
                        ordinal: 1
                    }),
                    Ok(WriteStatus::Flushed),
                )
                .is_err()
        );
        assert!(matches!(reader.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(connection.acknowledge(first_receipt, written).unwrap());
        complete(&mut connection, reader.try_recv().unwrap(), stream, &first);
        assert!(matches!(native.try_recv(), Ok(GateCommand::Decide(_))));

        let (second_receipt, written) = begin_turn(&mut connection, 1);
        assert!(connection.acknowledge(second_receipt, written).unwrap());
        let next = decision(1, WireDecision::Stop {}).encode().unwrap();
        let (_, repeated) = declare(1, 44, next.payload().len());
        let (approve, reader) = mpsc::sync_channel(1);
        assert!(matches!(
            connection.reserve(repeated, Instant::now(), approve),
            Err(WorkerError::Protocol("document decision stream was reused"))
        ));
        assert!(matches!(
            reader.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        assert!(matches!(native.try_recv(), Err(mpsc::TryRecvError::Empty)));

        let (lower, declaration) = declare(1, 17, next.payload().len());
        let (approve, reader) = mpsc::sync_channel(1);
        connection
            .reserve(declaration, Instant::now(), approve)
            .unwrap();
        complete(&mut connection, reader.try_recv().unwrap(), lower, &next);
        assert!(matches!(native.try_recv(), Ok(GateCommand::Decide(_))));
        assert_eq!(connection.last_id, parent.get());
    }

    #[test]
    fn a_native_answer_at_cutoff_waits_for_the_flushed_walk_receipt() {
        use std::sync::mpsc;

        use dageist_engine_contract::polars::QueryError;
        use dageist_engine_contract::wire::{
            WireEngineError, WireResult, WireSchema, WireStepId, WireWalkTurn,
        };
        use dageist_engine_contract::{EngineError, Schema, StepId};

        let epoch = Epoch::new(1).unwrap();
        let parent = RequestId::new(2).unwrap();
        let turn = WireDocumentTurn {
            request: parent,
            ordinal: 0,
        };
        let due = Instant::now() + Duration::from_secs(5);
        let mut connection = Connection::new(epoch, false);
        connection.document_policy = Some(TimeZonePolicy::Validate);
        let (decisions, _native) = mpsc::sync_channel(1);
        let mut document = Conversation::new(decisions);
        document
            .queue(WireWalkTurn {
                index: 0,
                id: WireStepId::from_model(&StepId::new("first").unwrap()),
                ordinal: 0,
                schema: WireSchema::from_model(&Schema::default()).unwrap(),
            })
            .unwrap();
        connection.open(
            parent,
            due,
            Phase::Active {
                expired: WireReply::Document(WireResult::Engine(WireEngineError::from_model(
                    &EngineError::deadline_exceeded("engine request"),
                ))),
                stop: None,
                ready: None,
            },
        );
        connection.requests.get_mut(&parent).unwrap().document = Some(Box::new(
            ActiveDocument::new(document, super::super::document::NamedFrames::default()),
        ));
        let (writes, writer) = mpsc::sync_channel(1);
        assert!(matches!(
            connection.publish_ready(&writes).unwrap(),
            Publication::Started
        ));
        assert_eq!(connection.due(), Some((parent, due)));
        let mut frames = Vec::new();
        let command = writer.recv().unwrap();
        assert_eq!(command.scope(), WriteScope::Walk(turn));
        assert_eq!(
            command.write(&mut frames, &Lifecycle::default()).unwrap(),
            WriteStatus::Flushed,
        );
        // The native Plan may time out while the completed Walk's receipt
        // is still in transit. The parent cutoff must remain armed.
        assert_eq!(connection.due(), Some((parent, due)));
        let wrong = WireDocumentTurn { ordinal: 1, ..turn };
        assert!(
            connection
                .acknowledge(WriteScope::Walk(wrong), Ok(WriteStatus::Flushed))
                .is_err()
        );
        assert_eq!(connection.writer, Some(WriteScope::Walk(turn)));
        let answer = operations::Outcome::Document(Err(QueryError::Engine(
            EngineError::deadline_exceeded("document walk"),
        )));
        let notice = connection
            .answered(parent, Ok(answer), due)
            .unwrap()
            .unwrap();
        assert!(connection.due().is_none());
        assert_eq!(connection.writer, Some(WriteScope::Walk(turn)));
        assert!(writer.try_recv().is_err());

        let (events, inbound) = mpsc::sync_channel(2);
        for scope in [WriteScope::Walk(turn), WriteScope::Request(parent)] {
            events
                .send(Event::Written {
                    scope,
                    written: Ok(WriteStatus::Flushed),
                })
                .unwrap();
        }
        retire(
            &mut EventInbox::new(&inbound),
            &writes,
            connection.writer,
            None,
            notice,
        )
        .unwrap();
        let WriteCommand::Control(terminal, None) = writer.try_recv().unwrap() else {
            panic!("expected the typed Plan retirement control after the Walk receipt");
        };
        assert_eq!(terminal.epoch(), epoch);
        assert_eq!(terminal.request_id(), Some(parent));
        let ControlBody::Reply(WireReply::Document(WireResult::Engine(error))) =
            terminal.into_body()
        else {
            panic!("expected the original Plan deadline");
        };
        let error = error.into_model();
        assert!(error.is_deadline_exceeded());
        assert_eq!(error.to_string(), "engine request: deadline exceeded");
    }

    #[test]
    fn a_queued_walk_follows_the_final_arrow_acknowledgement() {
        use dageist_engine_contract::wire::{WireSchema, WireStepId, WireWalkTurn};
        use dageist_engine_contract::{Schema, StepId};

        let epoch = Epoch::new(1).unwrap();
        let arrow = RequestId::new(2).unwrap();
        let plan = RequestId::new(3).unwrap();
        let mut connection = Connection::new(epoch, false);
        connection.document_policy = Some(TimeZonePolicy::Validate);
        let deadline = Instant::now() + Duration::from_secs(5);
        connection.open(
            arrow,
            deadline,
            Phase::Writing {
                deadline: None,
                settlement: None,
            },
        );
        connection.arrow = Some(ArrowOutput {
            id: arrow,
            next_is_final: true,
            offer_direct: true,
        });
        let (decisions, _native) = std::sync::mpsc::sync_channel(1);
        let mut document = Conversation::new(decisions);
        document
            .queue(WireWalkTurn {
                index: 0,
                id: WireStepId::from_model(&StepId::new("first").unwrap()),
                ordinal: 0,
                schema: WireSchema::from_model(&Schema::try_from_fields(Vec::new()).unwrap())
                    .unwrap(),
            })
            .unwrap();
        connection.open(
            plan,
            deadline,
            Phase::Active {
                expired: WireReply::Document(dageist_engine_contract::wire::WireResult::Value(
                    None,
                )),
                stop: None,
                ready: None,
            },
        );
        connection.requests.get_mut(&plan).unwrap().document = Some(Box::new(ActiveDocument::new(
            document,
            super::super::document::NamedFrames::default(),
        )));
        let (sender, writer) = std::sync::mpsc::sync_channel(1);
        assert!(matches!(
            connection.publish_ready(&sender).unwrap(),
            Publication::Started
        ));
        assert!(matches!(writer.try_recv(), Ok(WriteCommand::AdvanceArrow(id)) if id == arrow));
        assert!(matches!(
            connection.publish_ready(&sender).unwrap(),
            Publication::None
        ));
        connection
            .acknowledge(WriteScope::Request(arrow), Ok(WriteStatus::Flushed))
            .unwrap();
        assert!(matches!(
            connection.publish_ready(&sender).unwrap(),
            Publication::Started
        ));
        assert!(
            matches!(writer.try_recv(), Ok(WriteCommand::Walk { scope, .. }) if scope.request == plan && scope.ordinal == 0)
        );
        assert_eq!(connection.requests[&plan].deadline, deadline);
    }

    #[test]
    fn a_zero_budget_reserves_the_id_without_granting_chunk_retention() {
        use dageist_engine_contract::wire::{ControlStream, FrameKind};
        use std::sync::mpsc::{self, TryRecvError};

        let epoch = Epoch::new(1).expect("an epoch");
        let id = RequestId::new(3).expect("a request");
        let stream = StreamId::new(5).expect("a stream");
        let declared = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Transfer(ControlStream {
                stream,
                length: u64::try_from(FrameKind::Control.payload_limit()).unwrap() + 1,
                remaining_ms: Some(0),
                role: TransferRole::Request,
            }),
        )
        .expect("a correlated declaration");
        let mut connection = Connection::new(epoch, false);
        let (approve, grant) = mpsc::sync_channel(1);
        connection
            .reserve(declared, Instant::now(), approve)
            .expect("a reserved transfer");
        assert!(matches!(grant.try_recv(), Err(TryRecvError::Disconnected)));
        assert_eq!(connection.last_id, id.get());
        let DeadlineAction::Retire(Some(notice)) = connection.expired(id).unwrap() else {
            panic!("a terminal notice")
        };
        assert_eq!(notice.request_id(), Some(id));
        assert!(matches!(
            notice.into_body(),
            ControlBody::TransferExpired { stream: actual } if actual == stream
        ));
    }

    #[test]
    fn working_rows_settlement_closes_only_its_scope_in_either_ack_order() {
        use dageist_engine_contract::EngineError;

        let epoch = Epoch::new(1).expect("an epoch");
        let other = Epoch::new(2).expect("another epoch");
        let id = RequestId::new(3).expect("a request");
        let next = RequestId::new(4).expect("another request");
        let stop = |epoch, id| {
            WireControl::new(
                epoch,
                Some(id),
                ControlBody::Stop {
                    call: StoppableCall::WorkingRows,
                },
            )
            .unwrap()
        };
        let settle = |epoch, id| {
            WireControl::new(
                epoch,
                Some(id),
                ControlBody::Settle {
                    call: StoppableCall::WorkingRows,
                },
            )
            .unwrap()
        };
        let next_request = || {
            WireControl::new(
                epoch,
                Some(next),
                ControlBody::Request(WireRequest {
                    remaining_ms: 5_000,
                    parent_document: None,
                    operation: operations::examples::question(),
                }),
            )
            .unwrap()
        };

        for ack_first in [false, true] {
            let deadline = Instant::now() + Duration::from_secs(1);
            let mut connection = Connection::new(epoch, false);
            connection.open(
                id,
                deadline,
                Phase::Active {
                    expired: Operation::WorkingRows {
                        frame: Err(EngineError::request("test", "an unused frame")),
                        rows: 0,
                        stop: StopSignal::default(),
                    }
                    .expired(),
                    stop: Some(StopSignal::default()),
                    ready: None,
                },
            );
            let early = Instant::now();
            assert!(
                connection
                    .settle_request(&settle(epoch, id), early, StoppableCall::WorkingRows)
                    .is_err()
            );
            let first_write = FirstWriteClaim::new(deadline);
            let scope = WriteScope::Request(id);
            connection.writer = Some(scope);
            connection.requests.get_mut(&id).unwrap().phase = Phase::Writing {
                deadline: Some(WritingDeadline {
                    claim: first_write.clone(),
                    expired: operations::examples::answer(),
                }),
                settlement: Some(SettlementScope {
                    kind: StoppableCall::WorkingRows,
                    stop: StopSignal::default(),
                    first_write: first_write.clone(),
                }),
            };
            let command = WriteCommand::Control(
                reply(epoch, id, operations::examples::answer()).unwrap(),
                Some(first_write.clone()),
            );
            assert_eq!(
                command
                    .write(&mut Vec::new(), &Lifecycle::default())
                    .unwrap(),
                WriteStatus::Flushed
            );
            let claimed = first_write.first().unwrap();
            let early = claimed - Duration::from_nanos(1);
            if ack_first {
                assert!(
                    connection
                        .acknowledge(scope, Ok(WriteStatus::Flushed))
                        .unwrap()
                );
            }
            assert_eq!(connection.due(), Some((id, deadline)));
            assert!(
                connection
                    .settle_request(&settle(epoch, id), early, StoppableCall::WorkingRows)
                    .is_err()
            );
            assert!(
                connection
                    .settle_request(&settle(other, id), claimed, StoppableCall::WorkingRows)
                    .is_err()
            );
            assert!(
                connection
                    .settle_request(&settle(epoch, next), claimed, StoppableCall::WorkingRows)
                    .is_err()
            );
            let next_received = Instant::now();
            connection
                .accept(next_request(), next_received, ResumeInput::detached())
                .unwrap();
            assert!(
                connection
                    .stop_request(&stop(other, id), StoppableCall::WorkingRows)
                    .is_err()
            );
            assert!(
                connection
                    .stop_request(&stop(epoch, next), StoppableCall::WorkingRows)
                    .is_err()
            );
            assert!(
                connection
                    .stop_request(&stop(epoch, id), StoppableCall::WorkingRows)
                    .is_ok()
            );
            assert!(
                connection
                    .stop_request(&stop(epoch, id), StoppableCall::WorkingRows)
                    .is_err()
            );

            connection
                .accept(settle(epoch, id), claimed, ResumeInput::detached())
                .unwrap();
            assert_eq!(
                connection.due(),
                Some((next, next_received + Duration::from_secs(5)))
            );
            assert_eq!(connection.requests.contains_key(&id), !ack_first);
            assert!(
                connection
                    .stop_request(&stop(epoch, id), StoppableCall::WorkingRows)
                    .is_err()
            );
            assert!(
                connection
                    .settle_request(&settle(epoch, id), claimed, StoppableCall::WorkingRows)
                    .is_err()
            );
            assert!(
                connection
                    .settle_request(&settle(epoch, next), claimed, StoppableCall::WorkingRows)
                    .is_err()
            );
            if !ack_first {
                assert!(connection.requests.contains_key(&id));
                assert!(
                    connection
                        .acknowledge(scope, Ok(WriteStatus::Flushed))
                        .unwrap()
                );
            }
            assert!(!connection.requests.contains_key(&id));
            assert_eq!(connection.ready().map(|pending| pending.id), Some(next));
        }
    }

    #[test]
    fn working_rows_rejects_settlement_while_the_terminal_is_unclaimed() {
        use std::num::NonZeroU64;
        use std::sync::mpsc;
        use std::thread;

        use dageist_engine_contract::wire::{HandleKind, WireHandle, WireOperation, WireResult};

        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let lifecycle = &Arc::new(Lifecycle::default());
        let (events, incoming) = mpsc::sync_channel(4);
        let (jobs, tasks) = mpsc::sync_channel(1);
        let (writes, outgoing) = mpsc::sync_channel(1);
        thread::scope(move |scope| {
            let dispatch = scope.spawn(move || {
                serve(
                    epoch,
                    &incoming,
                    |job| {
                        jobs.try_send(job)
                            .map_err(|_| WorkerError::Protocol("native test lane unavailable"))
                    },
                    lifecycle,
                    &writes,
                    false,
                    None,
                )
            });
            let request = WireControl::new(
                epoch,
                Some(id),
                ControlBody::Request(WireRequest {
                    remaining_ms: 5_000,
                    parent_document: None,
                    operation: WireOperation::WorkingRows {
                        frame: WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame),
                        rows: 1,
                    },
                }),
            )
            .unwrap();
            events
                .send(Event::Received(
                    request,
                    Instant::now(),
                    ResumeInput::detached(),
                ))
                .unwrap();
            let job = tasks
                .recv_timeout(Duration::from_secs(2))
                .expect("native job is admitted");
            let completed_id = job.permit.request_id();
            drop(job);
            events
                .send(Event::Answered {
                    id: completed_id,
                    answer: Ok(operations::Outcome::Materialized(Ok(None))),
                })
                .unwrap();
            let WriteCommand::Direct {
                id: written_id,
                frame: terminal,
                first_write: Some(claim),
            } = outgoing
                .recv_timeout(Duration::from_secs(2))
                .expect("the terminal is queued")
            else {
                panic!("the terminal reply needs its first-write claim");
            };
            let terminal = WireControl::decode(&terminal).unwrap();
            assert_eq!(written_id, id);
            assert_eq!(terminal.request_id(), Some(id));
            assert!(matches!(
                terminal.body(),
                ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(None)))
            ));
            assert!(claim.first().is_none());

            let early = WireControl::new(
                epoch,
                Some(id),
                ControlBody::Settle {
                    call: StoppableCall::WorkingRows,
                },
            )
            .unwrap();
            events
                .send(Event::Received(
                    early,
                    Instant::now(),
                    ResumeInput::detached(),
                ))
                .unwrap();
            let _ = events.send(Event::InputEnded);
            assert!(matches!(
                dispatch.join().unwrap(),
                Err(WorkerError::Protocol(
                    "settlement arrived before the working rows reply write"
                ))
            ));
        });
    }

    #[test]
    fn retirement_checks_the_prior_and_terminal_receipt_scopes() {
        use std::sync::mpsc;

        use dageist_engine_contract::EngineError;
        use dageist_engine_contract::wire::{WireEngineError, WireResult};

        let epoch = Epoch::new(1).unwrap();
        let previous = WriteScope::Request(RequestId::new(1).unwrap());
        let expired = RequestId::new(2).unwrap();
        let terminal = WriteScope::Request(expired);
        let connection = WriteScope::Connection;
        for (prior_receipt, terminal_receipt, sends_terminal, succeeds) in [
            (terminal, terminal, false, false),
            (previous, connection, true, false),
            (previous, terminal, true, true),
        ] {
            let (events, inbound) = mpsc::sync_channel(2);
            let (writes, outbound) = mpsc::sync_channel(1);
            for scope in [prior_receipt, terminal_receipt] {
                events
                    .send(Event::Written {
                        scope,
                        written: Ok(WriteStatus::Flushed),
                    })
                    .unwrap();
            }
            let notice = reply(
                epoch,
                expired,
                WireReply::Schema(WireResult::Engine(WireEngineError::from_model(
                    &EngineError::deadline_exceeded("engine request"),
                ))),
            )
            .unwrap();
            let result = retire(
                &mut EventInbox::new(&inbound),
                &writes,
                Some(previous),
                None,
                notice,
            );
            if succeeds {
                result.unwrap();
            } else {
                assert!(matches!(
                    result,
                    Err(WorkerError::Protocol(
                        "stdout acknowledgement has the wrong scope"
                    ))
                ));
            }
            if sends_terminal {
                let command = outbound.try_recv().unwrap();
                assert_eq!(command.scope(), terminal);
                let WriteCommand::Control(control, None) = command else {
                    panic!("expected the existing typed retirement control");
                };
                let ControlBody::Reply(WireReply::Schema(WireResult::Engine(error))) =
                    control.into_body()
                else {
                    panic!("expected the original typed deadline");
                };
                assert!(error.into_model().is_deadline_exceeded());
            } else {
                assert!(outbound.try_recv().is_err());
            }
        }
    }

    #[test]
    fn expiry_withholds_an_unclaimed_reply_and_preserves_its_typed_terminal() {
        use dageist_engine_contract::EngineError;
        use dageist_engine_contract::wire::{WireEngineError, WireResult};

        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let scope = WriteScope::Request(id);
        let deadline = Instant::now();
        let claim = FirstWriteClaim::new(deadline);
        let mut connection = Connection::new(epoch, false);
        connection.open(
            id,
            deadline,
            Phase::Writing {
                deadline: Some(WritingDeadline {
                    claim: claim.clone(),
                    expired: WireReply::Schema(WireResult::Engine(WireEngineError::from_model(
                        &EngineError::deadline_exceeded("engine request"),
                    ))),
                }),
                settlement: None,
            },
        );
        connection.writer = Some(scope);
        let original = WriteCommand::Control(
            reply(epoch, id, operations::examples::answer()).unwrap(),
            Some(claim.clone()),
        );
        let DeadlineAction::Retire(Some(notice)) = connection.expired(id).unwrap() else {
            panic!("an unclaimed reply has a typed retirement terminal");
        };
        assert_eq!(notice.request_id(), Some(id));
        let ControlBody::Reply(WireReply::Schema(WireResult::Engine(error))) = notice.into_body()
        else {
            panic!("the request keeps its typed deadline");
        };
        assert!(error.into_model().is_deadline_exceeded());
        let mut wire = Vec::new();
        assert_eq!(
            original.write(&mut wire, &Lifecycle::default()).unwrap(),
            WriteStatus::ExpiredBeforeStart
        );
        assert!(wire.is_empty());
        assert!(claim.first().is_none());
    }

    #[test]
    fn timely_settlement_is_found_behind_other_events_without_reordering_them() {
        use std::sync::mpsc;

        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let later = RequestId::new(2).unwrap();
        let scope = WriteScope::Request(id);
        let deadline = Instant::now() + Duration::from_secs(5);
        let claim = FirstWriteClaim::new(deadline);
        let mut connection = Connection::new(epoch, false);
        connection.open(
            id,
            deadline,
            Phase::Writing {
                deadline: Some(WritingDeadline {
                    claim: claim.clone(),
                    expired: operations::examples::answer(),
                }),
                settlement: Some(SettlementScope {
                    kind: StoppableCall::WorkingRows,
                    stop: StopSignal::default(),
                    first_write: claim.clone(),
                }),
            },
        );
        connection.writer = Some(scope);
        let command = WriteCommand::Control(
            reply(epoch, id, operations::examples::answer()).unwrap(),
            Some(claim.clone()),
        );
        assert_eq!(
            command
                .write(&mut Vec::new(), &Lifecycle::default())
                .unwrap(),
            WriteStatus::Flushed
        );
        let received = claim.first().unwrap();
        let (sender, events) = mpsc::sync_channel(EVENT_CAPACITY);
        let mut inbox = EventInbox::new(&events);
        let settled = || {
            WireControl::new(
                epoch,
                Some(id),
                ControlBody::Settle {
                    call: StoppableCall::WorkingRows,
                },
            )
            .unwrap()
        };
        let (resume, wait) = ResumeInput::pause();
        sender
            .send(Event::Answered {
                id: later,
                answer: Ok(operations::Outcome::Reply(operations::examples::answer())),
            })
            .unwrap();
        sender
            .send(Event::Written {
                scope,
                written: Ok(WriteStatus::Flushed),
            })
            .unwrap();
        sender
            .send(Event::Received(settled(), received, resume))
            .unwrap();

        let Some(Event::Received(control, stamped, resume)) =
            inbox.timely_settlement(epoch, id, deadline, StoppableCall::WorkingRows)
        else {
            panic!("the already queued timely settlement must be found")
        };
        assert_eq!(stamped, received);
        connection.accept(control, stamped, resume).unwrap();
        assert_eq!(wait.try_recv(), Ok(()));
        assert_eq!(connection.due(), None);
        assert!(connection.requests.contains_key(&id));
        assert!(
            matches!(inbox.next(None).unwrap(), Some(Event::Answered { id, .. }) if id == later)
        );
        let Some(Event::Written { scope, written }) = inbox.next(None).unwrap() else {
            panic!("the original ACK stays after the unrelated completion")
        };
        assert!(connection.acknowledge(scope, written).unwrap());
        assert!(!connection.requests.contains_key(&id));
        sender
            .send(Event::Received(
                settled(),
                deadline,
                ResumeInput::detached(),
            ))
            .unwrap();
        assert!(
            inbox
                .timely_settlement(epoch, id, deadline, StoppableCall::WorkingRows)
                .is_none()
        );
        assert!(
            matches!(inbox.next(None).unwrap(), Some(Event::Received(_, received, _)) if received == deadline)
        );
    }

    #[test]
    fn a_timely_settlement_keeps_the_original_deadline_for_an_incomplete_write() {
        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let claim = FirstWriteClaim::new(deadline);
        assert!(claim.try_begin());
        let mut connection = Connection::new(epoch, false);
        connection.open(
            id,
            deadline,
            Phase::Writing {
                deadline: Some(WritingDeadline {
                    claim: claim.clone(),
                    expired: operations::examples::answer(),
                }),
                settlement: Some(SettlementScope {
                    kind: StoppableCall::WorkingRows,
                    stop: StopSignal::default(),
                    first_write: claim.clone(),
                }),
            },
        );
        connection.writer = Some(WriteScope::Request(id));
        let control = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            },
        )
        .unwrap();
        connection
            .accept(control, claim.first().unwrap(), ResumeInput::detached())
            .unwrap();
        assert!(
            connection
                .requests
                .get(&id)
                .unwrap()
                .phase
                .settlement()
                .is_none()
        );
        assert_eq!(connection.due(), Some((id, deadline)));
        assert!(matches!(
            connection.expired(id).unwrap(),
            DeadlineAction::Retire(None)
        ));
    }

    #[test]
    fn retirement_uses_an_in_hand_writer_error_without_waiting_for_another_receipt() {
        use std::sync::mpsc;

        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let scope = WriteScope::Request(id);
        let deadline = Instant::now();
        let claim = FirstWriteClaim::new(deadline);
        let mut connection = Connection::new(epoch, false);
        connection.open(
            id,
            deadline,
            Phase::Writing {
                deadline: Some(WritingDeadline {
                    claim,
                    expired: operations::examples::answer(),
                }),
                settlement: None,
            },
        );
        connection.writer = Some(scope);
        let (_sender, events) = mpsc::sync_channel(EVENT_CAPACITY);
        let (writes, commands) = mpsc::sync_channel(1);
        let mut inbox = EventInbox::new(&events);
        inbox.pending.push_front(Event::Written {
            scope,
            written: Err(WorkerError::Protocol("synthetic writer failure")),
        });
        assert!(matches!(
            connection.retire_expired(id, &mut inbox, &writes, false),
            Err(WorkerError::Protocol("synthetic writer failure"))
        ));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn a_timely_ordinary_flush_disarms_its_deadline_but_ack_releases_credit() {
        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let scope = WriteScope::Request(id);
        let deadline = Instant::now() + Duration::from_secs(5);
        let claim = FirstWriteClaim::new(deadline);
        let mut connection = Connection::new(epoch, false);
        connection.open(
            id,
            deadline,
            Phase::Writing {
                deadline: Some(WritingDeadline {
                    claim: claim.clone(),
                    expired: operations::examples::answer(),
                }),
                settlement: None,
            },
        );
        connection.writer = Some(scope);
        let command = WriteCommand::Control(
            reply(epoch, id, operations::examples::answer()).unwrap(),
            Some(claim),
        );
        assert_eq!(connection.due(), Some((id, deadline)));
        let mut wire = Vec::new();
        assert_eq!(
            command.write(&mut wire, &Lifecycle::default()).unwrap(),
            WriteStatus::Flushed
        );
        assert!(!wire.is_empty());
        assert_eq!(connection.due(), None);
        assert!(matches!(
            connection.expired(id).unwrap(),
            DeadlineAction::Flushed
        ));
        assert!(connection.requests.contains_key(&id));
        assert!(
            connection
                .acknowledge(scope, Ok(WriteStatus::Flushed))
                .unwrap()
        );
        assert!(!connection.requests.contains_key(&id));
    }

    #[test]
    fn nonfinal_arrow_turn_holds_credit_and_keeps_the_original_deadline() {
        use std::sync::mpsc::{self, TryRecvError};

        let epoch = Epoch::new(1).unwrap();
        let first = RequestId::new(1).unwrap();
        let scope = WriteScope::Request(first);
        let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
        let now = Instant::now();
        let deadline = now + Duration::from_secs(5);
        let mut connection = full_credit(epoch, deadline, None);
        let claim = FirstWriteClaim::new(deadline);
        assert!(claim.try_begin());
        connection.requests.get_mut(&first).unwrap().phase = Phase::Writing {
            deadline: Some(WritingDeadline {
                claim,
                expired: operations::examples::answer(),
            }),
            settlement: None,
        };
        connection.arrow = Some(ArrowOutput {
            id: first,
            next_is_final: false,
            offer_direct: false,
        });
        let opening = || {
            WireControl::new(
                epoch,
                Some(next),
                ControlBody::Request(WireRequest {
                    remaining_ms: 10_000,
                    parent_document: None,
                    operation: operations::examples::question(),
                }),
            )
            .unwrap()
        };
        assert!(
            connection
                .acknowledge(scope, Ok(WriteStatus::Flushed))
                .is_err()
        );
        assert!(
            connection
                .accept(opening(), now, ResumeInput::detached())
                .is_err()
        );
        connection.arrow_boundary(first, true).unwrap();
        assert!(connection.writer.is_none());
        assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
        assert_eq!(connection.due(), Some((first, deadline)));

        let (writes, commands) = mpsc::sync_channel(1);
        assert!(matches!(
            connection.publish_ready(&writes).unwrap(),
            Publication::Started
        ));
        assert!(matches!(commands.try_recv(), Ok(WriteCommand::AdvanceArrow(id)) if id == first));
        let (resume, wait) = ResumeInput::pause();
        connection.accept(opening(), now, resume).unwrap();
        assert!(matches!(wait.try_recv(), Err(TryRecvError::Empty)));
        assert!(
            connection
                .acknowledge(scope, Ok(WriteStatus::Flushed))
                .unwrap()
        );
        assert!(connection.arrow.is_none());
        connection.promote_parked().unwrap();
        assert_eq!(wait.try_recv(), Ok(()));
        assert!(connection.requests.contains_key(&next));
    }

    #[test]
    fn typed_retirement_uses_a_matching_arrow_boundary_without_acking_its_body() {
        use std::sync::mpsc;

        use dageist_engine_contract::EngineError;
        use dageist_engine_contract::wire::WireResult;
        let epoch = Epoch::new(1).unwrap();
        let arrow = RequestId::new(1).unwrap();
        let expired = RequestId::new(2).unwrap();
        let operation = Operation::Schema(Err(EngineError::request("test", "unused frame")));
        let notice = reply(epoch, expired, operation.expired()).unwrap();
        let (events, incoming) = mpsc::sync_channel(2);
        let (writes, outgoing) = mpsc::sync_channel(1);
        events
            .send(Event::ArrowBoundary {
                id: arrow,
                next_is_final: false,
            })
            .unwrap();
        events
            .send(Event::Written {
                scope: WriteScope::Request(expired),
                written: Ok(WriteStatus::Flushed),
            })
            .unwrap();
        retire(
            &mut EventInbox::new(&incoming),
            &writes,
            Some(WriteScope::Request(arrow)),
            Some(arrow),
            notice,
        )
        .unwrap();
        let WriteCommand::Direct {
            id,
            frame,
            first_write: None,
        } = outgoing.try_recv().unwrap()
        else {
            panic!("an independent retirement must use a direct control on open Arrow");
        };
        assert_eq!(id, expired);
        let terminal = WireControl::decode(&frame).unwrap();
        assert_eq!(terminal.request_id(), Some(expired));
        let ControlBody::Reply(WireReply::Schema(WireResult::Engine(error))) = terminal.into_body()
        else {
            panic!("the independent terminal keeps its typed deadline");
        };
        assert!(error.into_model().is_deadline_exceeded());
        assert!(outgoing.try_recv().is_err());
    }

    fn full_credit(
        epoch: Epoch,
        deadline: Instant,
        settlement: Option<SettlementScope>,
    ) -> Connection {
        let mut connection = Connection::new(epoch, false);
        let first = RequestId::new(1).unwrap();
        let output_deadline = settlement.as_ref().map(|scope| WritingDeadline {
            claim: scope.first_write.clone(),
            expired: operations::examples::answer(),
        });
        connection.open(
            first,
            deadline,
            Phase::Writing {
                deadline: output_deadline,
                settlement,
            },
        );
        connection.writer = Some(WriteScope::Request(first));
        for id in 2..=u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() {
            connection.open(
                RequestId::new(id).unwrap(),
                deadline,
                Phase::Active {
                    expired: operations::examples::answer(),
                    stop: None,
                    ready: None,
                },
            );
        }
        connection
    }

    #[test]
    fn the_memory_has_a_place_beside_the_outstanding_requests_and_is_open_once() {
        let epoch = Epoch::new(1).unwrap();
        let limit = u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap();
        let now = Instant::now();
        let deadline = now + Duration::from_secs(10);
        let ask = |id: u64, operation: WireOperation| {
            WireControl::new(
                epoch,
                RequestId::new(id),
                ControlBody::Request(WireRequest {
                    remaining_ms: 10_000,
                    parent_document: None,
                    operation,
                }),
            )
            .unwrap()
        };

        let mut connection = full_credit(epoch, deadline, None);
        assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);
        connection
            .accept(
                ask(limit + 1, WireOperation::Memory),
                now,
                ResumeInput::detached(),
            )
            .expect("the memory has a place of its own");
        assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS + 1);
        assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);
        assert!(
            connection
                .accept(
                    ask(limit + 2, WireOperation::Memory),
                    now,
                    ResumeInput::detached()
                )
                .is_err(),
            "a second request for the memory while one is open"
        );

        // A request that is not the memory's still waits for credit when eight are open.
        let mut full = full_credit(epoch, deadline, None);
        let (resume, _wait) = ResumeInput::pause();
        full.accept(
            ask(limit + 1, operations::examples::question()),
            now,
            resume,
        )
        .unwrap();
        assert_eq!(full.requests.len(), MAX_OUTSTANDING_REQUESTS);
        assert!(full.parked.is_some());
    }

    #[test]
    fn a_memory_request_may_arrive_while_the_reply_to_the_last_is_being_written() {
        let epoch = Epoch::new(1).unwrap();
        let limit = u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap();
        let now = Instant::now();
        let ask = |id: u64| {
            WireControl::new(
                epoch,
                RequestId::new(id),
                ControlBody::Request(WireRequest {
                    remaining_ms: 10_000,
                    parent_document: None,
                    operation: WireOperation::Memory,
                }),
            )
            .unwrap()
        };
        let mut connection = full_credit(epoch, now + Duration::from_secs(10), None);
        connection
            .accept(ask(limit + 1), now, ResumeInput::detached())
            .unwrap();
        // The client frees its slot when it reads the reply, which the worker keeps as a request
        // until its write is acknowledged, so the next one arrives while the last is written.
        let first = RequestId::new(limit + 1).unwrap();
        connection.requests.get_mut(&first).unwrap().phase = Phase::Writing {
            deadline: None,
            settlement: None,
        };
        assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);

        connection
            .accept(ask(limit + 2), now, ResumeInput::detached())
            .expect("a request for the memory while the last reply is written");
        assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS + 2);
        assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);
        // The one that is open is still the only one.
        assert!(
            connection
                .accept(ask(limit + 3), now, ResumeInput::detached())
                .is_err()
        );
    }

    #[test]
    fn full_credit_parks_only_after_settle_and_pins_only_after_the_exact_ack() {
        use super::super::resources::Resource;
        use dageist_engine_contract::wire::{HandleKind, WireOperation};
        use dageist_engine_contract::{Frame, HandleOwner};
        use std::sync::mpsc::TryRecvError;

        let epoch = Epoch::new(1).unwrap();
        let first = RequestId::new(1).unwrap();
        let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
        let received = Instant::now();
        let first_write = FirstWriteClaim::new(received + Duration::from_secs(10));
        assert!(first_write.try_begin());
        let claimed = first_write.first().unwrap();
        let mut connection = full_credit(
            epoch,
            received + Duration::from_secs(10),
            Some(SettlementScope {
                kind: StoppableCall::WorkingRows,
                stop: StopSignal::default(),
                first_write,
            }),
        );
        let handle = connection.resources.next_handle(HandleKind::Frame).unwrap();
        let opening = || {
            WireControl::new(
                epoch,
                Some(next),
                ControlBody::Request(WireRequest {
                    remaining_ms: 5_000,
                    parent_document: None,
                    operation: WireOperation::Schema { frame: handle },
                }),
            )
            .unwrap()
        };
        assert!(matches!(
            connection.accept(opening(), received, ResumeInput::detached()),
            Err(WorkerError::Protocol("too many outstanding requests"))
        ));
        assert!(connection.parked.is_none());

        let settle = WireControl::new(
            epoch,
            Some(first),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            },
        )
        .unwrap();
        connection
            .accept(settle, claimed, ResumeInput::detached())
            .unwrap();
        let (resume, wait) = ResumeInput::pause();
        connection.accept(opening(), received, resume).unwrap();
        assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
        assert!(!connection.requests.contains_key(&next));
        assert_eq!(connection.last_id, next.get() - 1);
        assert_eq!(
            connection.due(),
            Some((next, received + Duration::from_secs(5)))
        );
        connection.promote_parked().unwrap();
        assert!(
            connection
                .acknowledge(WriteScope::Request(next), Ok(WriteStatus::Flushed))
                .is_err()
        );
        assert!(matches!(wait.try_recv(), Err(TryRecvError::Empty)));

        assert!(
            connection
                .acknowledge(WriteScope::Request(first), Ok(WriteStatus::Flushed))
                .unwrap()
        );
        // If the dispatcher had resolved the prospective token earlier, the job would be a typed rejection.
        let owner = HandleOwner::new();
        connection
            .resources
            .publish(
                handle,
                Resource::Frame(Frame::with_payload(&owner, "after ACK")),
            )
            .unwrap();
        connection.promote_parked().unwrap();
        assert_eq!(wait.try_recv(), Ok(()));
        assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
        assert!(connection.parked.is_none());
        let pending = connection.ready().unwrap();
        assert_eq!(pending.id, next);
        assert_eq!(pending.deadline, received + Duration::from_secs(5));
        let Operation::Schema(Ok(frame)) = pending.operation else {
            panic!("pin on admission")
        };
        assert_eq!(frame.payload::<&str>(&owner).unwrap(), &"after ACK");
    }

    #[test]
    fn full_credit_defers_the_transfer_body_then_pins_only_on_completion() {
        use std::sync::mpsc::{self, TryRecvError};

        use dageist_engine_contract::wire::{ControlPacket, FrameKind, HandleKind, WireOperation};
        use dageist_engine_contract::{Frame, HandleOwner};

        use super::super::resources::Resource;

        let epoch = Epoch::new(1).unwrap();
        let prior = WriteScope::Request(RequestId::new(1).unwrap());
        let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
        let received = Instant::now();
        let mut connection = full_credit(epoch, received + Duration::from_secs(10), None);
        let handle = connection.resources.next_handle(HandleKind::Frame).unwrap();
        let column_len = FrameKind::Control.payload_limit();
        let stream = StreamId::new(17).unwrap();
        let request = WireControl::new(
            epoch,
            Some(next),
            ControlBody::Request(WireRequest {
                remaining_ms: 5_000,
                parent_document: None,
                operation: WireOperation::ReadColumn {
                    frame: handle,
                    column: "c".repeat(column_len),
                },
            }),
        )
        .unwrap();
        let mut packet = ControlPacket::encode(&request, stream).unwrap();
        drop(request);
        let declaration = WireControl::decode(&packet.next_frame().unwrap().unwrap()).unwrap();
        let (approve, grant) = mpsc::sync_channel(1);
        connection.reserve(declaration, received, approve).unwrap();
        assert!(matches!(grant.try_recv(), Err(TryRecvError::Empty)));
        assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
        assert!(!connection.requests.contains_key(&next));
        assert_eq!(
            connection.due(),
            Some((next, received + Duration::from_secs(5)))
        );
        connection.promote_parked().unwrap();
        assert!(
            connection
                .acknowledge(WriteScope::Request(next), Ok(WriteStatus::Flushed))
                .is_err()
        );
        assert!(matches!(grant.try_recv(), Err(TryRecvError::Empty)));

        assert!(
            connection
                .acknowledge(prior, Ok(WriteStatus::Flushed))
                .unwrap()
        );
        connection.promote_parked().unwrap();
        let mut transfer = grant
            .try_recv()
            .expect("the exact prior ACK now permits the body");
        assert!(
            matches!(connection.requests.get(&next).unwrap().phase, Phase::Receiving(found) if found == stream)
        );
        assert!(connection.ready().is_none());
        assert!(connection.resources.frame(handle).unwrap().is_err());
        // A still-prospective frame at grant time distinguishes body approval from pinning.
        let owner = HandleOwner::new();
        connection
            .resources
            .publish(
                handle,
                Resource::Frame(Frame::with_payload(&owner, "after body grant")),
            )
            .unwrap();
        let assembled = loop {
            let frame = packet.next_frame().unwrap().expect("a transfer chunk");
            if let Some(assembled) = transfer.push(&frame).unwrap() {
                break assembled;
            }
        };
        assert!(packet.next_frame().unwrap().is_none());
        let (resume, wait) = ResumeInput::pause();
        connection.completed(assembled, resume).unwrap();
        assert_eq!(wait.try_recv(), Ok(()));
        let release = WireControl::new(epoch, None, ControlBody::Release(vec![handle])).unwrap();
        connection
            .accept(release, received, ResumeInput::detached())
            .unwrap();
        let pending = connection.ready().unwrap();
        assert_eq!(pending.id, next);
        assert_eq!(pending.deadline, received + Duration::from_secs(5));
        let Operation::ReadColumn {
            frame: Ok(frame),
            column,
        } = pending.operation
        else {
            panic!("the completed operation now owns its frame pin");
        };
        assert_eq!(column.len(), column_len);
        assert_eq!(frame.payload::<&str>(&owner).unwrap(), &"after body grant");
    }

    #[test]
    fn parked_direct_expiry_is_typed_and_wakes_the_input() {
        use std::sync::mpsc::TryRecvError;

        let epoch = Epoch::new(1).unwrap();
        let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
        let received = Instant::now();
        let mut connection = full_credit(epoch, received + Duration::from_secs(10), None);
        let opening = WireControl::new(
            epoch,
            Some(next),
            ControlBody::Request(WireRequest {
                remaining_ms: 0,
                parent_document: None,
                operation: operations::examples::question(),
            }),
        )
        .unwrap();
        let (resume, wait) = ResumeInput::pause();
        connection.accept(opening, received, resume).unwrap();
        assert_eq!(connection.due(), Some((next, received)));
        let DeadlineAction::Retire(Some(notice)) = connection.expired(next).unwrap() else {
            panic!("a parked terminal notice")
        };
        assert_eq!(notice.request_id(), Some(next));
        assert!(
            matches!(notice.into_body(), ControlBody::Reply(WireReply::Ask(
                dageist_engine_contract::wire::WireQueryAnswer::ReadDate(
                    dageist_engine_contract::wire::WireResult::Engine(error)
                )
            )) if error.clone().into_model().is_deadline_exceeded())
        );
        assert!(matches!(wait.try_recv(), Err(TryRecvError::Disconnected)));
        assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
    }

    #[test]
    fn the_next_record_pins_and_computes_before_the_exact_prior_write_ack() {
        use dageist_engine_contract::wire::{HandleKind, WireOperation};
        use dageist_engine_contract::{Frame, HandleOwner};

        use super::super::resources::Resource;

        let epoch = Epoch::new(1).unwrap();
        let prior_id = RequestId::new(2).unwrap();
        let prior = WriteScope::Request(prior_id);
        let id = RequestId::new(3).unwrap();
        let received = Instant::now();
        let owner = HandleOwner::new();
        let frame = Frame::with_payload(&owner, "pinned before prior acknowledgement");
        let mut connection = Connection::new(epoch, false);
        let handle = connection.resources.next_handle(HandleKind::Frame).unwrap();
        connection
            .resources
            .publish(handle, Resource::Frame(frame))
            .unwrap();
        connection.open(
            prior_id,
            received,
            Phase::Writing {
                deadline: None,
                settlement: None,
            },
        );
        connection.writer = Some(prior);
        let request = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Request(WireRequest {
                remaining_ms: 5_000,
                parent_document: None,
                operation: WireOperation::Schema { frame: handle },
            }),
        )
        .unwrap();
        connection
            .accept(request, received, ResumeInput::detached())
            .unwrap();
        let release = WireControl::new(epoch, None, ControlBody::Release(vec![handle])).unwrap();
        connection
            .accept(release, received, ResumeInput::detached())
            .unwrap();
        assert!(connection.resources.frame(handle).unwrap().is_err());
        assert_eq!(connection.requests.len(), 2);
        assert_eq!(
            connection.due(),
            Some((id, received + Duration::from_secs(5)))
        );
        let pending = connection.ready().unwrap();
        assert_eq!(pending.id, id);
        let Operation::Schema(Ok(frame)) = pending.operation else {
            panic!("the next record kept its admitted frame pin");
        };
        assert_eq!(
            frame.payload::<&str>(&owner).unwrap(),
            &"pinned before prior acknowledgement"
        );

        assert!(matches!(
            connection.acknowledge(WriteScope::Request(id), Ok(WriteStatus::Flushed)),
            Err(WorkerError::Protocol(
                "stdout acknowledgement has the wrong scope"
            ))
        ));
        assert!(connection.requests.contains_key(&prior_id));
        assert!(
            connection
                .acknowledge(prior, Ok(WriteStatus::Flushed))
                .unwrap()
        );
        assert!(connection.requests.is_empty());
    }
}
