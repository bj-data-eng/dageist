//! Serial question admission and deadlines, independent of both pipe threads.

use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use dageist_engine_contract::RequestContext;
use dageist_engine_contract::wire::{
    ControlBody, ControlTransfer, Epoch, RequestId, StreamId, TransferRole, WireControl, WireReply,
    WireRequest,
};

use super::{
    Event, Lifecycle, WorkerError, next_event,
    operations::{self, Operation, StopSignal},
    resources::Resources,
    transport::WriteCommand,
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

struct Computing {
    id: RequestId,
    deadline: Instant,
    expired: WireReply,
    stop: Option<StopSignal>,
}

enum Output {
    Idle,
    Computing(Computing),
    Writing,
}

struct Receiving {
    id: RequestId,
    stream: StreamId,
    deadline: Instant,
}

enum Input {
    Receiving(Receiving),
    Ready(Pending),
}

struct Connection {
    epoch: Epoch,
    last_id: u64,
    late_stop: Option<RequestId>,
    resources: Resources,
    input: Option<Input>,
    output: Output,
}

impl Connection {
    fn available(&self) -> Result<(), WorkerError> {
        if matches!(self.output, Output::Computing(_)) {
            return Err(WorkerError::Protocol(
                "another control while a request is active",
            ));
        }
        if self.input.is_some() {
            return Err(WorkerError::Protocol(
                "another control while a request is reserved",
            ));
        }
        Ok(())
    }

    fn accept(&mut self, control: WireControl, received: Instant) -> Result<(), WorkerError> {
        if matches!(control.body(), ControlBody::StopWorkingRows {}) {
            return self.stop_working_rows(&control);
        }
        if let ControlBody::Release(handles) = control.body() {
            if control.epoch() != self.epoch {
                return Err(WorkerError::Protocol("release has the wrong epoch"));
            }
            if matches!(self.output, Output::Computing(_)) {
                return Err(WorkerError::Protocol("release while a request is active"));
            }
            if matches!(self.input, Some(Input::Receiving(_))) {
                return Err(WorkerError::Protocol("release while a transfer is active"));
            }
            return self.resources.release(handles);
        }
        self.available()?;
        let pending =
            Pending::accept(control, received, self.epoch, self.last_id, &self.resources)?;
        self.late_stop = None;
        self.last_id = pending.id.get();
        self.input = Some(Input::Ready(pending));
        Ok(())
    }

    fn stop_working_rows(&mut self, control: &WireControl) -> Result<(), WorkerError> {
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol("stop has the wrong epoch"));
        }
        let id = control
            .request_id()
            .ok_or(WorkerError::Protocol("stop needs a request ID"))?;
        if let Some(Input::Ready(pending)) = &self.input
            && pending.id == id
        {
            return mark_stop(pending.operation.stop());
        }
        if let Output::Computing(work) = &self.output
            && work.id == id
        {
            return mark_stop(work.stop.as_ref());
        }
        if self.late_stop == Some(id) {
            self.late_stop = None;
            return Ok(());
        }
        Err(WorkerError::Protocol(
            "stop does not name an admitted working rows request",
        ))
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
        self.late_stop = None;
        self.last_id = id.get();
        self.input = Some(Input::Receiving(Receiving {
            id,
            stream: metadata.stream,
            deadline,
        }));
        if Instant::now() >= deadline {
            return Ok(());
        }
        approve
            .send(transfer)
            .map_err(|_| WorkerError::Protocol("transfer receiver closed"))
    }

    fn completed(&mut self, control: WireControl) -> Result<(), WorkerError> {
        let Some(Input::Receiving(receiving)) = self.input.take() else {
            return Err(WorkerError::Protocol("no transfer is reserved"));
        };
        if control.epoch() != self.epoch || control.request_id() != Some(receiving.id) {
            return Err(WorkerError::Protocol(
                "reassembled control has the wrong correlation",
            ));
        }
        let ControlBody::Request(request) = control.into_body() else {
            return Err(WorkerError::Protocol("expected a reassembled request"));
        };
        let pending =
            Pending::from_request(receiving.id, receiving.deadline, request, &self.resources)?;
        self.input = Some(Input::Ready(pending));
        Ok(())
    }

    fn due(&self) -> Option<Instant> {
        match (&self.output, &self.input) {
            (Output::Computing(work), _) => Some(work.deadline),
            (_, Some(Input::Receiving(receiving))) => Some(receiving.deadline),
            (_, Some(Input::Ready(pending))) => Some(pending.deadline),
            _ => None,
        }
    }

    fn expired(self) -> Result<WireControl, WorkerError> {
        if let Output::Computing(work) = self.output {
            return reply(self.epoch, work.id, work.expired);
        }
        match self.input {
            Some(Input::Receiving(transfer)) => WireControl::new(
                self.epoch,
                Some(transfer.id),
                ControlBody::TransferExpired {
                    stream: transfer.stream,
                },
            )
            .map_err(WorkerError::Control),
            Some(Input::Ready(pending)) => {
                reply(self.epoch, pending.id, pending.operation.expired())
            }
            None => Err(WorkerError::Protocol("no request has a deadline")),
        }
    }

    fn ready(&mut self) -> Option<Pending> {
        if matches!(self.output, Output::Idle)
            && matches!(self.input, Some(Input::Ready(_)))
            && let Some(Input::Ready(pending)) = self.input.take()
        {
            Some(pending)
        } else {
            None
        }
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
    lifecycle: &Lifecycle,
    writes: &SyncSender<WriteCommand>,
    writing_welcome: bool,
) -> Result<(), WorkerError> {
    let mut connection = Connection {
        epoch,
        last_id: 0,
        late_stop: None,
        resources: Resources::new(epoch),
        input: None,
        output: if writing_welcome {
            Output::Writing
        } else {
            Output::Idle
        },
    };
    loop {
        let due = connection.due();
        if due.is_some_and(|deadline| Instant::now() >= deadline) {
            let writing = matches!(connection.output, Output::Writing);
            return retire(events, writes, writing, connection.expired()?);
        }
        if let Some(pending) = connection.ready() {
            if pending.operation.is_empty_batch() {
                send_control(
                    writes,
                    reply(epoch, pending.id, WireReply::AskBatch(Vec::new()))?,
                )?;
                connection.output = Output::Writing;
            } else {
                if !lifecycle.start_native() {
                    return Ok(());
                }
                let expired = pending.operation.expired();
                let stop = pending.operation.stop().cloned();
                if jobs
                    .send(operations::Job {
                        operation: pending.operation,
                        context: RequestContext::new(Some(pending.deadline)),
                    })
                    .is_err()
                {
                    lifecycle.finish_native();
                    return Err(WorkerError::Protocol("native operation thread closed"));
                }
                connection.output = Output::Computing(Computing {
                    id: pending.id,
                    deadline: pending.deadline,
                    expired,
                    stop,
                });
            }
            continue;
        }

        let Some(event) = receive(events, due)? else {
            continue;
        };
        match event {
            Event::InputEnded => return Ok(()),
            Event::Received(control, received) => connection.accept(control, received)?,
            Event::Announced(control, received, approve) => {
                connection.reserve(control, received, approve)?;
            }
            Event::Reassembled(control) => connection.completed(control)?,
            Event::Answered(answers) => {
                let Output::Computing(work) = connection.output else {
                    return Err(WorkerError::Protocol("unexpected native answer"));
                };
                if Instant::now() >= work.deadline {
                    return retire(events, writes, false, reply(epoch, work.id, work.expired)?);
                }
                let command = answers.map_err(WorkerError::Model)?.into_write(
                    &mut connection.resources,
                    epoch,
                    work.id,
                )?;
                send_write(writes, command)?;
                connection.late_stop = work.stop.filter(|stop| !stop.requested()).map(|_| work.id);
                connection.output = Output::Writing;
            }
            Event::Written(written) => {
                if !matches!(connection.output, Output::Writing) {
                    return Err(WorkerError::Protocol("unexpected stdout acknowledgement"));
                }
                if !written? {
                    return Ok(());
                }
                connection.output = Output::Idle;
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
) -> Result<(), WorkerError> {
    send_write(writes, WriteCommand::Control(control))
}

fn send_write(writes: &SyncSender<WriteCommand>, command: WriteCommand) -> Result<(), WorkerError> {
    writes
        .try_send(command)
        .map_err(|_| WorkerError::Protocol("stdout writer is unavailable"))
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

pub(super) fn wait_for_write(events: &Receiver<Event>, due: Instant) -> Result<bool, WorkerError> {
    while Instant::now() < due {
        match receive(events, Some(due))? {
            Some(Event::Written(written)) => return written,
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
    writing: bool,
    notice: WireControl,
) -> Result<(), WorkerError> {
    let due = Instant::now() + TERMINAL_WRITE_GRACE;
    if writing && !wait_for_write(events, due)? {
        return Ok(());
    }
    send_control(writes, notice)?;
    wait_for_write(events, due)?;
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
        let mut connection = Connection {
            epoch,
            last_id: 0,
            late_stop: None,
            resources: Resources::new(epoch),
            input: None,
            output: Output::Idle,
        };
        let (approve, grant) = mpsc::sync_channel(1);
        connection
            .reserve(declared, Instant::now(), approve)
            .expect("a reserved transfer");
        assert!(matches!(grant.try_recv(), Err(TryRecvError::Disconnected)));
        assert_eq!(connection.last_id, id.get());
        let notice = connection.expired().expect("a terminal notice");
        assert_eq!(notice.request_id(), Some(id));
        assert!(matches!(
            notice.into_body(),
            ControlBody::TransferExpired { stream: actual } if actual == stream
        ));
    }

    #[test]
    fn only_an_exact_once_only_stop_marks_admitted_work() {
        use dageist_engine_contract::EngineError;

        let epoch = Epoch::new(1).expect("an epoch");
        let other = Epoch::new(2).expect("another epoch");
        let id = RequestId::new(3).expect("a request");
        let next = RequestId::new(4).expect("another request");
        let flag = StopSignal::default();
        let input = Pending {
            id: next,
            deadline: Instant::now() + Duration::from_secs(1),
            operation: Operation::WorkingRows {
                frame: Err(EngineError::request(
                    "test",
                    "the stop does not resolve a frame",
                )),
                rows: 1,
                stop: flag.clone(),
            },
        };
        let mut connection = Connection {
            epoch,
            last_id: next.get(),
            late_stop: Some(id),
            resources: Resources::new(epoch),
            input: Some(Input::Ready(input)),
            output: Output::Writing,
        };
        let control = |epoch, id| {
            WireControl::new(epoch, Some(id), ControlBody::StopWorkingRows {})
                .expect("a correlated stop")
        };
        assert!(connection.stop_working_rows(&control(other, next)).is_err());
        assert!(connection.stop_working_rows(&control(epoch, id)).is_ok());
        assert!(connection.stop_working_rows(&control(epoch, id)).is_err());
        assert!(!flag.requested());
        assert!(connection.stop_working_rows(&control(epoch, next)).is_ok());
        assert!(flag.requested());
        assert!(connection.stop_working_rows(&control(epoch, next)).is_err());
    }

    #[test]
    fn a_ready_input_is_ineligible_until_prior_stdout_acknowledgement() {
        let epoch = Epoch::new(1).expect("an epoch");
        let id = RequestId::new(3).expect("a request");
        let mut connection = Connection {
            epoch,
            last_id: id.get(),
            late_stop: None,
            resources: Resources::new(epoch),
            input: Some(Input::Ready(Pending {
                id,
                deadline: Instant::now() + Duration::from_secs(1),
                operation: Operation::AskBatch(Vec::new()),
            })),
            output: Output::Writing,
        };
        assert!(connection.ready().is_none());
        connection.output = Output::Idle;
        assert_eq!(connection.ready().map(|pending| pending.id), Some(id));
        assert!(connection.input.is_none());
    }
}
