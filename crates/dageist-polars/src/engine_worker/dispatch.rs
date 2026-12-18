//! Serial question admission and deadlines, independent of both pipe threads.

mod admission;
pub(super) mod deadlines;
pub(super) mod publication;
mod settlement;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, Instant};

use dageist_engine_contract::wire::{
    ControlTransfer, Epoch, RequestId, StoppableCall, StreamId, WireControl, WireDocumentTurn,
    WireReply, WireRequest,
};
use dageist_engine_contract::{RequestContext, TimeZonePolicy};

use super::{
    Event, Lifecycle, ResumeInput, WorkerError,
    document::Conversation,
    lookup::ActiveDocument,
    operations::{self, Operation, StopSignal},
    output::ReadyReply,
    resources::Resources,
    transport::{FirstWriteClaim, WriteCommand, WriteScope, WriteStatus},
};
use deadlines::retire;
use settlement::check_receipt_scope;

pub(super) const TERMINAL_WRITE_GRACE: Duration = Duration::from_secs(1);

pub(super) struct Pending {
    id: RequestId,
    pub(super) deadline: Instant,
    pub(super) operation: Operation,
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
            let stop = operation
                .schema_resolution_stop()
                .or_else(|| operation.stop())
                .cloned();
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
                    document.stop_schema_resolution();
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

struct EventInbox<'a> {
    events: &'a Receiver<Event>,
    pending: VecDeque<Event>,
}

#[cfg(test)]
mod tests;
