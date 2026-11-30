//! Serial question admission and deadlines, independent of both pipe threads.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use dageist_engine_contract::RequestContext;
use dageist_engine_contract::wire::{
    ControlBody, ControlTransfer, Epoch, MAX_OUTSTANDING_REQUESTS, ModelError, RequestId, StreamId,
    TransferRole, WireControl, WireReply, WireRequest,
};

use super::{
    Event, Lifecycle, WorkerError, next_event,
    operations::{self, Operation, StopSignal},
    output::ReadyReply,
    resources::Resources,
    transport::{FirstWriteClaim, WriteCommand, WriteScope},
};

pub(super) const TERMINAL_WRITE_GRACE: Duration = Duration::from_secs(1);

pub(super) struct Pending {
    id: RequestId,
    pub(super) deadline: Instant,
    pub(super) operation: Operation,
}

impl Pending {
    pub(super) fn accept(
        control: WireControl,
        received: Instant,
        epoch: Epoch,
        last_id: u64,
        resources: &Resources,
    ) -> Result<Self, WorkerError> {
        let id = next_id(&control, epoch, last_id)?;
        let ControlBody::Request(request) = control.into_body() else {
            return Err(WorkerError::Protocol("expected a request"));
        };
        Self::from_request(
            id,
            deadline(received, request.remaining_ms)?,
            request,
            resources,
        )
    }

    fn from_request(
        id: RequestId,
        deadline: Instant,
        request: WireRequest,
        resources: &Resources,
    ) -> Result<Self, WorkerError> {
        if request.parent_document.is_some() {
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

struct WorkingRowsScope {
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
    Writing(Option<WorkingRowsScope>),
    AwaitingSettlement(WorkingRowsScope),
}

impl Phase {
    fn settlement(&self) -> Option<&WorkingRowsScope> {
        match self {
            Self::Writing(Some(scope)) | Self::AwaitingSettlement(scope) => Some(scope),
            _ => None,
        }
    }
}

struct RequestRecord {
    deadline: Instant,
    phase: Phase,
}

struct Connection {
    epoch: Epoch,
    last_id: u64,
    resources: Resources,
    requests: HashMap<RequestId, RequestRecord>,
    writer: Option<WriteScope>,
}

impl Connection {
    fn new(epoch: Epoch, writing_welcome: bool) -> Self {
        Self {
            epoch,
            last_id: 0,
            resources: Resources::new(epoch),
            requests: HashMap::new(),
            writer: writing_welcome.then_some(WriteScope::Connection),
        }
    }

    fn available(&self) -> Result<(), WorkerError> {
        if self
            .requests
            .values()
            .any(|record| matches!(record.phase, Phase::Active { .. }))
        {
            return Err(WorkerError::Protocol(
                "another control while a request is active",
            ));
        }
        if self
            .requests
            .values()
            .any(|record| record.phase.settlement().is_some())
        {
            return Err(WorkerError::Protocol(
                "another request before working rows settled",
            ));
        }
        if self
            .requests
            .values()
            .any(|record| matches!(record.phase, Phase::Receiving(_) | Phase::Queued(_)))
        {
            return Err(WorkerError::Protocol(
                "another control while a request is reserved",
            ));
        }
        if self.requests.len() >= MAX_OUTSTANDING_REQUESTS {
            return Err(WorkerError::Protocol("too many outstanding requests"));
        }
        Ok(())
    }

    fn open(&mut self, id: RequestId, deadline: Instant, phase: Phase) {
        self.last_id = id.get();
        let previous = self.requests.insert(id, RequestRecord { deadline, phase });
        debug_assert!(previous.is_none());
    }

    fn accept(&mut self, control: WireControl, received: Instant) -> Result<(), WorkerError> {
        if matches!(control.body(), ControlBody::StopWorkingRows {}) {
            return self.stop_working_rows(&control);
        }
        if matches!(control.body(), ControlBody::SettleWorkingRows {}) {
            return self.settle_working_rows(&control, received);
        }
        if let ControlBody::Release(handles) = control.body() {
            if control.epoch() != self.epoch {
                return Err(WorkerError::Protocol("release has the wrong epoch"));
            }
            if self
                .requests
                .values()
                .any(|record| matches!(record.phase, Phase::Active { .. }))
            {
                return Err(WorkerError::Protocol("release while a request is active"));
            }
            if self
                .requests
                .values()
                .any(|record| matches!(record.phase, Phase::Receiving(_)))
            {
                return Err(WorkerError::Protocol("release while a transfer is active"));
            }
            return self.resources.release(handles);
        }
        self.available()?;
        let pending =
            Pending::accept(control, received, self.epoch, self.last_id, &self.resources)?;
        self.open(
            pending.id,
            pending.deadline,
            Phase::Queued(pending.operation),
        );
        Ok(())
    }

    fn stop_working_rows(&mut self, control: &WireControl) -> Result<(), WorkerError> {
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol("stop has the wrong epoch"));
        }
        let id = control
            .request_id()
            .ok_or(WorkerError::Protocol("stop needs a request ID"))?;
        match self.requests.get(&id).map(|record| &record.phase) {
            Some(Phase::Queued(operation)) => mark_stop(operation.stop()),
            Some(Phase::Active { stop, .. }) => mark_stop(stop.as_ref()),
            Some(Phase::Writing(Some(scope)) | Phase::AwaitingSettlement(scope)) => {
                mark_stop(Some(&scope.stop))
            }
            _ => Err(WorkerError::Protocol(
                "stop does not name an admitted working rows request",
            )),
        }
    }

    fn settle_working_rows(
        &mut self,
        control: &WireControl,
        received: Instant,
    ) -> Result<(), WorkerError> {
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol("settlement has the wrong epoch"));
        }
        let missing_scope =
            || WorkerError::Protocol("settlement does not name unsettled working rows");
        let id = control.request_id().ok_or_else(missing_scope)?;
        let record = self.requests.get_mut(&id).ok_or_else(missing_scope)?;
        let scope = record.phase.settlement().ok_or_else(missing_scope)?;
        if !scope
            .first_write
            .get()
            .is_some_and(|claimed| *claimed <= received)
        {
            return Err(WorkerError::Protocol(
                "settlement arrived before the working rows reply write",
            ));
        }
        if let Phase::Writing(settlement) = &mut record.phase {
            *settlement = None;
        } else {
            self.requests.remove(&id);
        }
        Ok(())
    }

    fn acknowledge(
        &mut self,
        receipt: WriteScope,
        written: Result<bool, WorkerError>,
    ) -> Result<bool, WorkerError> {
        let scope = self
            .writer
            .ok_or(WorkerError::Protocol("unexpected stdout acknowledgement"))?;
        check_receipt_scope(scope, receipt)?;
        if !written? {
            return Ok(false);
        }
        if let WriteScope::Request(id) = scope {
            let record = self
                .requests
                .get_mut(&id)
                .ok_or(WorkerError::Protocol("no request owns the stdout write"))?;
            let Phase::Writing(settlement) = &mut record.phase else {
                return Err(WorkerError::Protocol("no request owns the stdout write"));
            };
            if let Some(settlement) = settlement.take() {
                record.phase = Phase::AwaitingSettlement(settlement);
            } else {
                self.requests.remove(&id);
            }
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
        self.available()?;
        let id = next_id(&control, self.epoch, self.last_id)?;
        let ControlBody::Transfer(metadata) = control.into_body() else {
            return Err(WorkerError::Protocol("expected a transfer declaration"));
        };
        let transfer = ControlTransfer::new(self.epoch, id, metadata, TransferRole::Request)
            .map_err(WorkerError::Transfer)?;
        let remaining_ms = metadata
            .remaining_ms
            .ok_or(WorkerError::Protocol("a request transfer needs a deadline"))?;
        let deadline = deadline(received, remaining_ms)?;
        self.open(id, deadline, Phase::Receiving(metadata.stream));
        if Instant::now() >= deadline {
            return Ok(());
        }
        approve
            .send(transfer)
            .map_err(|_| WorkerError::Protocol("transfer receiver closed"))
    }

    fn completed(&mut self, control: WireControl) -> Result<(), WorkerError> {
        let Some((&id, record)) = self
            .requests
            .iter_mut()
            .find(|(_, record)| matches!(record.phase, Phase::Receiving(_)))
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
        let pending = Pending::from_request(id, record.deadline, request, &self.resources)?;
        record.phase = Phase::Queued(pending.operation);
        Ok(())
    }

    fn due(&self) -> Option<(RequestId, Instant)> {
        self.requests
            .iter()
            .filter(|(_, record)| !matches!(record.phase, Phase::Writing(None)))
            .map(|(&id, record)| (id, record.deadline))
            .min_by_key(|(id, due)| (*due, id.get()))
    }

    fn expired(&mut self, id: RequestId) -> Result<Option<WireControl>, WorkerError> {
        let record = self
            .requests
            .remove(&id)
            .ok_or(WorkerError::Protocol("no request has a deadline"))?;
        let notice = match record.phase {
            Phase::Receiving(stream) => WireControl::new(
                self.epoch,
                Some(id),
                ControlBody::TransferExpired { stream },
            )
            .map_err(WorkerError::Control)?,
            Phase::Queued(operation) => reply(self.epoch, id, operation.expired())?,
            Phase::Active { expired, .. } => reply(self.epoch, id, expired)?,
            // The terminal is already queued or written. Never send a second one.
            Phase::Writing(Some(_)) | Phase::AwaitingSettlement(_) => return Ok(None),
            Phase::Writing(None) => return Err(WorkerError::Protocol("no request has a deadline")),
        };
        Ok(Some(notice))
    }

    fn answered(
        &mut self,
        id: RequestId,
        answer: Result<operations::Outcome, ModelError>,
    ) -> Result<Option<WireControl>, WorkerError> {
        let Some(RequestRecord {
            deadline,
            phase: Phase::Active { ready, .. },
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
        if let Ok(outcome) = &answer
            && let Some(retiring) = outcome.working_rows_retirement()
        {
            return reply(self.epoch, id, retiring).map(Some);
        }
        if Instant::now() >= *deadline {
            return self.expired(id);
        }
        *ready = Some(Box::new(ReadyReply::new(
            self.epoch,
            id,
            answer.map_err(WorkerError::Model)?,
        )?));
        Ok(None)
    }

    fn publish_ready(&mut self, writes: &SyncSender<WriteCommand>) -> Result<bool, WorkerError> {
        if self.writer.is_some() {
            return Ok(false);
        }
        for record in self.requests.values_mut() {
            let Phase::Active { stop, ready, .. } = &mut record.phase else {
                continue;
            };
            let Some(ready) = ready.take() else {
                continue;
            };
            let settlement = stop.take().map(|stop| WorkingRowsScope {
                stop,
                first_write: FirstWriteClaim::default(),
            });
            let first_write = settlement.as_ref().map(|scope| scope.first_write.clone());
            self.writer = Some(send_write(
                writes,
                (*ready).select(&mut self.resources, first_write)?,
            )?);
            record.phase = Phase::Writing(settlement);
            return Ok(true);
        }
        Ok(false)
    }

    fn ready(&mut self) -> Option<Pending> {
        if self.writer.is_some()
            || self.requests.values().any(|record| {
                matches!(
                    record.phase,
                    Phase::Active { .. } | Phase::AwaitingSettlement(_)
                )
            })
        {
            return None;
        }
        let id = self
            .requests
            .iter()
            .find_map(|(&id, record)| matches!(record.phase, Phase::Queued(_)).then_some(id))?;
        let RequestRecord {
            deadline,
            phase: Phase::Queued(operation),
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

fn mark_stop(stop: Option<&StopSignal>) -> Result<(), WorkerError> {
    let stop = stop.ok_or(WorkerError::Protocol("only working rows can be stopped"))?;
    if !stop.request() {
        return Err(WorkerError::Protocol(
            "working rows has already received a stop",
        ));
    }
    Ok(())
}

pub(super) fn serve(
    epoch: Epoch,
    events: &Receiver<Event>,
    jobs: &SyncSender<operations::Job>,
    lifecycle: &Arc<Lifecycle>,
    writes: &SyncSender<WriteCommand>,
    writing_welcome: bool,
) -> Result<(), WorkerError> {
    let mut connection = Connection::new(epoch, writing_welcome);
    loop {
        let due = connection.due();
        if let Some((id, deadline)) = due
            && Instant::now() >= deadline
        {
            let Some(notice) = connection.expired(id)? else {
                return Ok(());
            };
            return retire(events, writes, connection.writer, notice);
        }
        if connection.publish_ready(writes)? {
            continue;
        }
        if let Some(Pending {
            id,
            deadline,
            operation,
        }) = connection.ready()
        {
            let phase = if operation.is_empty_batch() {
                connection.writer = Some(send_control(
                    writes,
                    reply(epoch, id, WireReply::AskBatch(Vec::new()))?,
                )?);
                Phase::Writing(None)
            } else {
                let Some(permit) = lifecycle.start_native(id)? else {
                    return Ok(());
                };
                let expired = operation.expired();
                let stop = operation.stop().cloned();
                jobs.send(operations::Job {
                    permit,
                    operation,
                    context: RequestContext::new(Some(deadline)),
                })
                .map_err(|_| WorkerError::Protocol("native operation thread closed"))?;
                Phase::Active {
                    expired,
                    stop,
                    ready: None,
                }
            };
            connection
                .requests
                .insert(id, RequestRecord { deadline, phase });
            continue;
        }

        let Some(event) = receive(events, due.map(|(_, deadline)| deadline))? else {
            continue;
        };
        if let Some((id, deadline)) = due
            && Instant::now() >= deadline
            && connection
                .requests
                .get(&id)
                .is_some_and(|record| record.phase.settlement().is_some())
        {
            return Ok(());
        }
        match event {
            Event::InputEnded => return Ok(()),
            Event::Received(control, received) => connection.accept(control, received)?,
            Event::Announced(control, received, approve) => {
                connection.reserve(control, received, approve)?;
            }
            Event::Reassembled(control) => connection.completed(control)?,
            Event::Answered { id, answer } => {
                if let Some(notice) = connection.answered(id, answer)? {
                    return retire(events, writes, None, notice);
                }
            }
            Event::Written { scope, written } => {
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

pub(super) fn wait_for_write(
    events: &Receiver<Event>,
    due: Instant,
    expected: WriteScope,
) -> Result<bool, WorkerError> {
    while Instant::now() < due {
        match receive(events, Some(due))? {
            Some(Event::Written { scope, written }) => {
                check_receipt_scope(expected, scope)?;
                return written;
            }
            Some(Event::InputEnded) => return Ok(false),
            Some(_) => {}
            None => break,
        }
    }
    Err(WorkerError::Protocol("timed out flushing terminal control"))
}

fn retire(
    events: &Receiver<Event>,
    writes: &SyncSender<WriteCommand>,
    writing: Option<WriteScope>,
    notice: WireControl,
) -> Result<(), WorkerError> {
    let due = Instant::now() + TERMINAL_WRITE_GRACE;
    if let Some(scope) = writing
        && !wait_for_write(events, due, scope)?
    {
        return Ok(());
    }
    let terminal = send_control(writes, notice)?;
    wait_for_write(events, due, terminal)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let notice = connection.expired(id).unwrap().expect("a terminal notice");
        assert_eq!(notice.request_id(), Some(id));
        assert!(matches!(
            notice.into_body(),
            ControlBody::TransferExpired { stream: actual } if actual == stream
        ));
    }

    #[test]
    fn working_rows_settlement_closes_only_its_scope_in_either_ack_order() {
        use dageist_engine_contract::EngineError;
        use dageist_engine_contract::wire::WireOperation;

        let epoch = Epoch::new(1).expect("an epoch");
        let other = Epoch::new(2).expect("another epoch");
        let id = RequestId::new(3).expect("a request");
        let next = RequestId::new(4).expect("another request");
        let stop =
            |epoch, id| WireControl::new(epoch, Some(id), ControlBody::StopWorkingRows {}).unwrap();
        let settle = |epoch, id| {
            WireControl::new(epoch, Some(id), ControlBody::SettleWorkingRows {}).unwrap()
        };
        let next_request = || {
            WireControl::new(
                epoch,
                Some(next),
                ControlBody::Request(WireRequest {
                    remaining_ms: 5_000,
                    parent_document: None,
                    operation: WireOperation::AskBatch(Vec::new()),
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
                    .settle_working_rows(&settle(epoch, id), early)
                    .is_err()
            );
            let first_write = FirstWriteClaim::default();
            let scope = WriteScope::Request(id);
            connection.writer = Some(scope);
            connection.requests.get_mut(&id).unwrap().phase =
                Phase::Writing(Some(WorkingRowsScope {
                    stop: StopSignal::default(),
                    first_write: first_write.clone(),
                }));
            let claimed = early + Duration::from_nanos(1);
            first_write.set(claimed).unwrap();
            if ack_first {
                assert!(connection.acknowledge(scope, Ok(true)).unwrap());
            }
            assert_eq!(connection.due(), Some((id, deadline)));
            assert!(
                connection
                    .settle_working_rows(&settle(epoch, id), early)
                    .is_err()
            );
            assert!(
                connection
                    .settle_working_rows(&settle(other, id), claimed)
                    .is_err()
            );
            assert!(
                connection
                    .settle_working_rows(&settle(epoch, next), claimed)
                    .is_err()
            );
            assert!(connection.accept(next_request(), Instant::now()).is_err());
            assert!(connection.stop_working_rows(&stop(other, id)).is_err());
            assert!(connection.stop_working_rows(&stop(epoch, next)).is_err());
            assert!(connection.stop_working_rows(&stop(epoch, id)).is_ok());
            assert!(connection.stop_working_rows(&stop(epoch, id)).is_err());

            connection.accept(settle(epoch, id), claimed).unwrap();
            assert!(connection.due().is_none());
            assert_eq!(connection.requests.contains_key(&id), !ack_first);
            assert!(connection.stop_working_rows(&stop(epoch, id)).is_err());
            assert!(
                connection
                    .settle_working_rows(&settle(epoch, id), claimed)
                    .is_err()
            );
            connection.accept(next_request(), Instant::now()).unwrap();
            assert!(
                connection
                    .settle_working_rows(&settle(epoch, next), claimed)
                    .is_err()
            );
            if !ack_first {
                assert!(connection.ready().is_none());
                assert!(connection.acknowledge(scope, Ok(true)).unwrap());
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
            let dispatch =
                scope.spawn(move || serve(epoch, &incoming, &jobs, lifecycle, &writes, false));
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
                .send(Event::Received(request, Instant::now()))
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
            assert!(claim.get().is_none());

            let early =
                WireControl::new(epoch, Some(id), ControlBody::SettleWorkingRows {}).unwrap();
            events.send(Event::Received(early, Instant::now())).unwrap();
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
                        written: Ok(true),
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
            let result = retire(&inbound, &writes, Some(previous), notice);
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
    fn the_next_record_pins_before_release_and_waits_for_the_exact_prior_ack() {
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
        connection.open(prior_id, received, Phase::Writing(None));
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
        connection.accept(request, received).unwrap();
        let release = WireControl::new(epoch, None, ControlBody::Release(vec![handle])).unwrap();
        connection.accept(release, received).unwrap();
        assert!(connection.resources.frame(handle).unwrap().is_err());
        assert_eq!(connection.requests.len(), 2);
        assert_eq!(
            connection.due(),
            Some((id, received + Duration::from_secs(5)))
        );
        assert!(connection.ready().is_none());

        assert!(matches!(
            connection.acknowledge(WriteScope::Request(id), Ok(true)),
            Err(WorkerError::Protocol(
                "stdout acknowledgement has the wrong scope"
            ))
        ));
        assert!(connection.ready().is_none());
        assert!(connection.acknowledge(prior, Ok(true)).unwrap());
        assert!(!connection.requests.contains_key(&prior_id));
        let pending = connection.ready().unwrap();
        assert_eq!(pending.id, id);
        let Operation::Schema(Ok(frame)) = pending.operation else {
            panic!("the next record kept its admitted frame pin");
        };
        assert_eq!(
            frame.payload::<&str>(&owner).unwrap(),
            &"pinned before prior acknowledgement"
        );
        assert!(connection.requests.is_empty());
    }
}
