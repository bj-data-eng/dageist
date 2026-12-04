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
mod tests;
