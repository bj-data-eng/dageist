//! When a request expires, and what the connection does of a request that has.

use super::super::transport::{WriteCommand, WriteExpiry, WriteScope, WriteStatus};
use super::super::{EVENT_CAPACITY, Event, WorkerError, next_event};
use super::publication::{reply, send_control, send_write};
use super::settlement::check_receipt_scope;
use super::{Connection, DeadlineAction, EventInbox, Phase, RequestRecord, TERMINAL_WRITE_GRACE};
use dageist_engine_contract::wire::{
    ControlBody, Epoch, RequestId, StoppableCall, StreamId, WireControl,
};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::Instant;

impl RequestRecord {
    pub(super) fn terminal_ready(&self) -> bool {
        matches!(self.phase, Phase::Active { ready: Some(_), .. })
            && self
                .document
                .as_ref()
                .is_none_or(|document| !document.has_owned_turn_work())
    }

    pub(super) fn cutoff(&self) -> Instant {
        self.document
            .as_ref()
            .and_then(|document| document.lookup_cutoff())
            .map_or(self.deadline, |cutoff| self.deadline.min(cutoff))
    }
}

impl Connection {
    pub(super) fn due(&self) -> Option<(RequestId, Instant)> {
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

    pub(super) fn expired(&mut self, id: RequestId) -> Result<DeadlineAction, WorkerError> {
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

    pub(super) fn retire_expired(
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
}

pub(super) fn transfer_expired(
    epoch: Epoch,
    id: RequestId,
    stream: StreamId,
) -> Result<WireControl, WorkerError> {
    WireControl::new(epoch, Some(id), ControlBody::TransferExpired { stream })
        .map_err(WorkerError::Control)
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

impl<'a> EventInbox<'a> {
    pub(super) fn new(events: &'a Receiver<Event>) -> Self {
        Self {
            events,
            pending: VecDeque::new(),
        }
    }

    pub(super) fn next(&mut self, due: Option<Instant>) -> Result<Option<Event>, WorkerError> {
        if let Some(event) = self.pending.pop_front() {
            return Ok(Some(event));
        }
        receive(self.events, due)
    }

    pub(super) fn timely_settlement(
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

pub(in crate::engine_worker) fn wait_for_write(
    events: &Receiver<Event>,
    due: Instant,
    expected: WriteScope,
) -> Result<bool, WorkerError> {
    EventInbox::new(events).wait_for_write(due, expected, false)
}

pub(super) fn retire(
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
