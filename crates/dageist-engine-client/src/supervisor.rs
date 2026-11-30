use std::collections::HashMap;
use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Duration;

use dageist_engine_contract::wire::{
    Capability, ControlBody, Epoch, Hello, PROTOCOL_VERSION, RequestId, Welcome, WireControl,
    WireHandle, WireInput, WireInputs, WireOperation, WireReply, WireTableRef,
};
use tokio::sync::{OwnedSemaphorePermit, mpsc, watch};
use tokio::time::Instant;

use crate::failure::{Failure, WorkerFailure};
use crate::frames::FrameLeases;
use crate::pipes::{
    Incoming, Outgoing, Pipes, PreparedRequest, ReplyReservation, ReplyScope, WorkerWriter,
    WorkingRowsSignal, WriteReceipt,
};
use crate::questions::Answer;
use crate::request::{
    CALL_CAPACITY, CallState, Command, DEFAULT_BUDGET, Demand, InputPin, OperationDemand, Response,
};
use crate::{WorkerLaunch, WorkerReadiness};

const STARTUP_BUDGET: Duration = Duration::from_secs(5);
const TERMINAL_REPLY_GRACE: Duration = Duration::from_millis(50);
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

struct Session {
    pipes: Pipes,
    ready: WorkerReadiness,
    next_request: u64,
    replacement: bool,
    completed_operation: bool,
    last_frame_token: u64,
    calls: HashMap<ReplyScope, CallRecord>,
}

struct CallOwner {
    state: Arc<CallState>,
    reply: SyncSender<Result<Response, Failure>>,
    permit: OwnedSemaphorePermit,
}

struct CallRetirement {
    cause: Failure,
    permit: OwnedSemaphorePermit,
}

impl CallOwner {
    fn complete(
        self,
        outcome: Result<Response, Failure>,
        retirement: Option<Failure>,
    ) -> Option<CallRetirement> {
        let _ = self.reply.send(outcome);
        retirement.map(|cause| CallRetirement {
            cause,
            permit: self.permit,
        })
    }
}

struct CallRecord {
    owner: CallOwner,
    request: Arc<PreparedRequest>,
    reservation: ReplyReservation,
    _pins: Vec<InputPin>,
}

pub(crate) async fn run(
    launch: WorkerLaunch,
    mut inbox: mpsc::Receiver<Command>,
    mut stop: watch::Receiver<bool>,
    frames: Arc<FrameLeases>,
) -> Result<(), Failure> {
    let mut session = None;
    let mut replacing = false;
    let mut terminal_failure = None;
    loop {
        let next = tokio::select! {
            biased;
            () = stopped(&mut stop) => break,
            result = idle_message(&mut session) => {
                if session.as_ref().is_some_and(Session::unproven_replacement) {
                    terminal_failure = Some(result.clone());
                }
                retire_waiting(session.as_mut(), &mut inbox, &frames, &result);
                close(&mut session, &frames, false).await?;
                replacing = true;
                continue;
            }
            () = frames.wait_for_releases() => {
                if let Some(current) = &mut session {
                    let handles = frames.take_releases(current.ready.epoch);
                    if !handles.is_empty()
                        && let Err(failure) = current.release(handles, &mut stop).await
                    {
                        if *stop.borrow() {
                            break;
                        }
                        retire_waiting(session.as_mut(), &mut inbox, &frames, &failure);
                        close(&mut session, &frames, false).await?;
                        replacing = true;
                    }
                }
                continue;
            }
            next = inbox.recv() => next,
        };
        let Some(command) = next else { break };
        if let Some(failure) = command.state.failure() {
            let _ = command.reply.send(Err(failure));
            continue;
        }
        if let Demand::Operation(operation) = &command.demand
            && let Some(stale) = stale_binding(
                &operation.wire,
                session.as_ref().map(|session| session.ready.epoch),
            )
        {
            let _ = command.reply.send(Err(stale));
            continue;
        }
        if command.state.stopped_before_write() {
            let _ = command.reply.send(Ok(Response::WorkingRows(Ok(None))));
            continue;
        }
        if let Some(failure) = &terminal_failure {
            let _ = command.reply.send(Err(Failure::clone(failure)));
            continue;
        }
        if session.is_none() {
            match Session::open(&launch, &mut stop, replacing).await {
                Ok(opened) => {
                    frames.publish(opened.ready.epoch);
                    session = Some(opened);
                }
                Err(failure) => {
                    let terminal = replacing
                        || matches!(&failure, Failure::Backend(cause) if cause.prevents_replacement());
                    if terminal {
                        terminal_failure = Some(failure.clone());
                    }
                    replacing = true;
                    fail_waiting(&mut inbox, &failure);
                    let _ = command.reply.send(Err(failure));
                    continue;
                }
            }
        }
        let Some(current) = &mut session else {
            return Err(WorkerFailure::Unexpected("active worker generation").into());
        };
        if let Some(failure) = command.state.failure() {
            let _ = command.reply.send(Err(failure));
            continue;
        }
        match command.demand {
            Demand::Ready => {
                let _ = command
                    .reply
                    .send(Ok(Response::Ready(current.ready.clone())));
            }
            Demand::Operation(operation) => {
                let epoch = current.ready.epoch;
                if let Some((capability, failure)) = required_capability(&operation.wire)
                    && !current.ready.welcome.capabilities.contains(&capability)
                {
                    let failure = Failure::from(failure).correlated(epoch, None);
                    let _ = command.reply.send(Err(failure));
                    continue;
                }
                let owner = CallOwner {
                    state: command.state,
                    reply: command.reply,
                    permit: command._permit,
                };
                if let Some(CallRetirement { cause, permit }) =
                    current.execute(operation, owner, &mut stop, &frames).await
                {
                    let waiting_failure = if current.unproven_replacement() {
                        terminal_failure = Some(cause.clone());
                        cause
                    } else {
                        retired(epoch, None)
                    };
                    retire_waiting(session.as_mut(), &mut inbox, &frames, &waiting_failure);
                    close(&mut session, &frames, false).await?;
                    // Keep the triggering call's slot through the cohort snapshot and reaping.
                    drop(permit);
                    replacing = true;
                }
            }
        }
    }
    inbox.close();
    fail_waiting(&mut inbox, &WorkerFailure::Shutdown.into());
    close(&mut session, &frames, true).await
}

fn stale_binding(operation: &WireOperation, current: Option<Epoch>) -> Option<Failure> {
    let stale = |handle: WireHandle, failure| (Some(handle.epoch()) != current).then_some(failure);
    match operation {
        WireOperation::Schema { frame }
        | WireOperation::Columns { frame }
        | WireOperation::WorkingRows { frame, .. }
        | WireOperation::ReadColumn { frame, .. } => stale(*frame, Failure::StaleFrame),
        WireOperation::RenderPreview { rows } => stale(*rows, Failure::StaleRows),
        WireOperation::TableMetadata {
            table: WireTableRef::Window(table) | WireTableRef::Stored(table),
        }
        | WireOperation::Block {
            table: WireTableRef::Window(table) | WireTableRef::Stored(table),
            ..
        } => stale(*table, Failure::StaleTable),
        WireOperation::DescribeInputs(WireInputs(bindings)) => {
            bindings.iter().find_map(|binding| match binding {
                WireInput::Table { frame, .. } => stale(*frame, Failure::StaleFrame),
                WireInput::List { column, .. } => stale(*column, Failure::StaleColumn),
                WireInput::Value { .. } => None,
            })
        }
        _ => None,
    }
}

fn required_capability(operation: &WireOperation) -> Option<(Capability, WorkerFailure)> {
    match operation {
        WireOperation::Scan { .. }
        | WireOperation::Schema { .. }
        | WireOperation::Columns { .. }
        | WireOperation::WorkingRows { .. }
        | WireOperation::RenderPreview { .. }
        | WireOperation::ReadColumn { .. }
        | WireOperation::ReadParameter { .. }
        | WireOperation::DescribeInputs(_) => {
            Some((Capability::Frames, WorkerFailure::FramesUnavailable))
        }
        WireOperation::GenerateSample { .. }
        | WireOperation::LoadKeys { .. }
        | WireOperation::OpenParquet { .. }
        | WireOperation::TableMetadata { .. }
        | WireOperation::Block { .. } => {
            Some((Capability::Tables, WorkerFailure::TablesUnavailable))
        }
        _ => None,
    }
}

fn retired(epoch: Epoch, id: Option<RequestId>) -> Failure {
    Failure::from(WorkerFailure::GenerationRetired).correlated(epoch, id)
}

fn fail_waiting(inbox: &mut mpsc::Receiver<Command>, failure: &Failure) {
    let waiting = inbox.len();
    fail_waiting_snapshot(inbox, waiting, failure);
}

fn fail_waiting_snapshot(inbox: &mut mpsc::Receiver<Command>, waiting: usize, failure: &Failure) {
    for _ in 0..waiting {
        if let Ok(command) = inbox.try_recv() {
            let _ = command.reply.send(Err(failure.clone()));
        }
    }
}

fn retire_waiting(
    session: Option<&mut Session>,
    inbox: &mut mpsc::Receiver<Command>,
    frames: &FrameLeases,
    failure: &Failure,
) {
    let waiting = inbox.len();
    if let Some(session) = session {
        let epoch = session.ready.epoch;
        frames.retire(epoch);
        for (_, call) in session.calls.drain() {
            let error = if call.owner.state.may_have_written() {
                retired(epoch, None)
            } else {
                failure.clone()
            };
            let _ = call.owner.reply.send(Err(error));
        }
    }
    fail_waiting_snapshot(inbox, waiting, failure);
}

async fn close(
    session: &mut Option<Session>,
    frames: &FrameLeases,
    graceful: bool,
) -> Result<(), Failure> {
    if let Some(session) = session.take() {
        frames.retire(session.ready.epoch);
        session
            .pipes
            .close(graceful)
            .await
            .map_err(|error| Failure::from(error).correlated(session.ready.epoch, None))?;
    }
    Ok(())
}

async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|stopped| *stopped).await;
}

async fn idle_message(session: &mut Option<Session>) -> Failure {
    if let Some(session) = session {
        let error = match session.pipes.receive().await {
            Ok(_) => WorkerFailure::Unexpected("no unsolicited worker messages"),
            Err(failure) => failure,
        };
        Failure::from(error).correlated(session.ready.epoch, None)
    } else {
        pending().await
    }
}

impl Session {
    fn unproven_replacement(&self) -> bool {
        self.replacement && !self.completed_operation
    }

    async fn open(
        launch: &WorkerLaunch,
        stop: &mut watch::Receiver<bool>,
        replacement: bool,
    ) -> Result<Self, Failure> {
        let deadline = Instant::now() + STARTUP_BUDGET;
        let number = NEXT_EPOCH
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |number| {
                number.checked_add(1)
            })
            .map_err(|_| WorkerFailure::IdentityExhausted)?;
        let epoch = Epoch::new(number).ok_or(WorkerFailure::IdentityExhausted)?;
        let mut pipes =
            Pipes::spawn(launch).map_err(|error| Failure::from(error).correlated(epoch, None))?;
        let welcome = tokio::select! {
            biased;
            () = stopped(stop) => Err(WorkerFailure::Shutdown.into()),
            () = tokio::time::sleep_until(deadline) => Err(WorkerFailure::StartupDeadline.into()),
            result = negotiate(&mut pipes, launch, epoch) => result,
        };
        match welcome {
            Ok(welcome) => Ok(Self {
                pipes,
                ready: WorkerReadiness { epoch, welcome },
                next_request: 1,
                replacement,
                completed_operation: false,
                last_frame_token: 0,
                calls: HashMap::new(),
            }),
            Err(failure) => {
                let graceful = matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Shutdown));
                pipes
                    .close(graceful)
                    .await
                    .map_err(|error| Failure::from(error).correlated(epoch, None))?;
                Err(failure.correlated(epoch, None))
            }
        }
    }

    async fn release(
        &mut self,
        handles: Vec<WireHandle>,
        stop: &mut watch::Receiver<bool>,
    ) -> Result<(), Failure> {
        let epoch = self.ready.epoch;
        let control = WireControl::new(epoch, None, ControlBody::Release(handles))
            .map_err(WorkerFailure::Control)?;
        let writer = self.pipes.writer();
        let writing = async {
            writer
                .send(Outgoing::Control(control))
                .await?
                .require(WriteReceipt::Release(epoch), "sent worker release")
        };
        finish_release(writing, self.pipes.receive(), stop, DEFAULT_BUDGET)
            .await
            .map_err(|error| error.correlated(epoch, None))
    }

    async fn execute(
        &mut self,
        operation: OperationDemand,
        owner: CallOwner,
        stop: &mut watch::Receiver<bool>,
        frames: &Arc<FrameLeases>,
    ) -> Option<CallRetirement> {
        let epoch = self.ready.epoch;
        let id = RequestId::new(self.next_request);
        let OperationDemand { wire, pins } = operation;
        let prepared = (|| {
            let id = id.ok_or(WorkerFailure::IdentityExhausted)?;
            let scope = ReplyScope { epoch, id };
            self.next_request = self.next_request.checked_add(1).unwrap_or(0);
            if self.calls.len() >= CALL_CAPACITY || self.calls.contains_key(&scope) {
                return Err(WorkerFailure::Unexpected("bounded scoped engine calls"));
            }
            let request = Arc::new(PreparedRequest::new(scope, *wire)?);
            let reservation = self
                .pipes
                .expect_reply(&request, Arc::clone(&owner.state))?;
            Ok((scope, request, reservation))
        })();
        let (scope, request, reservation) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let failure = Failure::from(error).correlated(epoch, id);
                frames.retire(epoch);
                return owner.complete(Err(failure.clone()), Some(failure));
            }
        };
        self.calls.insert(
            scope,
            CallRecord {
                owner,
                request,
                reservation,
                _pins: pins,
            },
        );
        let call = self
            .calls
            .get(&scope)
            .expect("the admitted call is present");
        let (outcome, retirement) = execute_call(
            &mut self.pipes,
            call,
            stop,
            frames,
            &mut self.last_frame_token,
        )
        .await;
        if retirement.is_some() {
            frames.retire(epoch);
        } else if outcome.is_ok() {
            self.completed_operation = true;
        }
        let call = self
            .calls
            .remove(&scope)
            .expect("the settled call is present");
        call.owner.complete(outcome, retirement)
    }
}

async fn execute_call(
    pipes: &mut Pipes,
    call: &CallRecord,
    stop: &mut watch::Receiver<bool>,
    frames: &Arc<FrameLeases>,
    last_frame_token: &mut u64,
) -> (Result<Response, Failure>, Option<Failure>) {
    let ReplyScope { epoch, id } = call.request.scope();
    let state = &call.owner.state;
    let result = tokio::select! {
        biased;
        () = stopped(stop) => {
            let failure = Failure::from(WorkerFailure::Shutdown)
                .correlated(epoch, state.may_have_written().then_some(id));
            return (Err(failure), None);
        }

        failure = state.ended() => Err(failure),
        result = exchange(pipes, call, frames, last_frame_token) => result,
    };
    if let Some(failure) = state.failure() {
        let retirement = state.may_have_written().then(|| retired(epoch, Some(id)));
        return (Err(failure), retirement);
    }
    match result {
        Ok((answer, retires_worker)) => {
            (Ok(answer), retires_worker.then(|| retired(epoch, Some(id))))
        }
        Err(failure) => {
            let healthy_unsent = !state.may_have_written()
                && matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Encode(_)));
            let failure = failure.correlated(epoch, Some(id));
            let retirement = (!healthy_unsent).then(|| match &failure {
                Failure::Backend(_) => failure.clone(),
                _ => retired(epoch, Some(id)),
            });
            (Err(failure), retirement)
        }
    }
}

async fn exchange(
    pipes: &mut Pipes,
    call: &CallRecord,
    frames: &Arc<FrameLeases>,
    last_frame_token: &mut u64,
) -> Result<(Response, bool), Failure> {
    let request = &call.request;
    let state = &call.owner.state;
    let scope = request.scope();
    let epoch = scope.epoch;
    if matches!(request.operation(), WireOperation::WorkingRows { .. }) {
        return exchange_working_rows(pipes, call, frames, last_frame_token).await;
    }
    let expected = &call.reservation;
    let writing = pipes.writer().send(Outgoing::Operation {
        request: Arc::clone(request),
        state: Arc::clone(state),
    });
    let receiving = pipes.receive();
    tokio::pin!(writing, receiving);
    let control = tokio::select! {
        biased;
        response = &mut receiving => {
            let control = response?;
            validate_request_reply(&control, request, state)?;
            writing.await?.require(WriteReceipt::Open(scope), "sent worker operation")?;
            control
        }
        result = &mut writing => {
            match result {
                Ok(WriteReceipt::Stopped(stopped)) if stopped == scope => {
                    return Ok((Response::WorkingRows(Ok(None)), false));
                }
                Ok(sent) => sent.require(WriteReceipt::Open(scope), "sent worker operation")?,
                Err(failure) => {
                    if let Some((expected, received)) = expected.unfinished_block()
                        && let Failure::Backend(cause) = &failure
                        && matches!(cause.as_ref(), WorkerFailure::Io(..))
                    {
                        return Err(WorkerFailure::BlockIncomplete {
                            expected,
                            received,
                            cause: Some(Arc::clone(cause)),
                        }.into());
                    }
                    if state.sent_stream().is_some()
                        && matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Io(..)))
                        && let Ok(Ok(control)) = tokio::time::timeout(TERMINAL_REPLY_GRACE, &mut receiving).await
                    {
                        check_response_role(&control, state)?;
                    }
                    return Err(failure);
                }
            }
            let control = receiving.await?;
            validate_request_reply(&control, request, state)?;
            control
        }
    };
    let control = match control {
        Incoming::Control(control) => control,
        Incoming::Block { block, .. } => {
            return Ok((Response::Block(Ok(block.into_model())), false));
        }
    };
    let ControlBody::Reply(reply) = control.into_body() else {
        return Err(WorkerFailure::Unexpected("worker reply").into());
    };
    match reply {
        WireReply::AskBatch(mut answers) => {
            let answer = answers
                .pop()
                .ok_or(WorkerFailure::Unexpected("one engine answer"))?;
            let (answer, retire) = Answer::decode(answer).map_err(WorkerFailure::Model)?;
            Ok((Response::Question(Box::new(answer)), retire))
        }
        reply => frames
            .decode_reply(reply, epoch, last_frame_token)
            .map_err(Into::into),
    }
}

async fn exchange_working_rows(
    pipes: &mut Pipes,
    call: &CallRecord,
    frames: &Arc<FrameLeases>,
    last_frame_token: &mut u64,
) -> Result<(Response, bool), Failure> {
    let request = &call.request;
    let state = &call.owner.state;
    let scope = request.scope();
    let writer = pipes.writer();
    let outcome = {
        let writing = writer.clone().send(Outgoing::Operation {
            request: Arc::clone(request),
            state: Arc::clone(state),
        });
        let reading = async {
            let received = pipes.receive().await;
            state.close_stop();
            let received = received?;
            validate_request_reply(&received, request, state)?;
            let Incoming::Control(control) = received else {
                return Err(WorkerFailure::Unexpected("worker working rows reply").into());
            };
            let ControlBody::Reply(reply) = control.into_body() else {
                return Err(WorkerFailure::Unexpected("worker working rows reply").into());
            };
            frames
                .decode_reply(reply, scope.epoch, last_frame_token)
                .map_err(Into::into)
        };
        tokio::pin!(writing, reading);
        tokio::select! {
            biased;
            result = &mut reading => {
                let outcome = result?;
                if outcome.1 {
                    return Ok(outcome);
                }
                writing.await?.require(WriteReceipt::Open(scope), "sent worker operation")?;
                outcome
            }
            written = &mut writing => match written? {
                WriteReceipt::Stopped(stopped) if stopped == scope => {
                    return Ok((Response::WorkingRows(Ok(None)), false));
                }
                opened => {
                    opened.require(WriteReceipt::Open(scope), "sent worker operation")?;
                    receive_working_rows_reply(reading, writer.clone(), scope, state).await?
                }
            }
        }
    };
    if outcome.1 {
        return Ok(outcome);
    }

    let settling = write_working_rows_signal(writer, scope, state, WorkingRowsSignal::Settle);
    tokio::select! {
        biased;
        written = settling => written?,
        result = pipes.receive() => return Err(match result {
            Ok(_) => WorkerFailure::Unexpected("no reply to working rows settlement"),
            Err(error) => error,
        }.into()),
    }
    Ok(outcome)
}

async fn receive_working_rows_reply(
    receiving: impl Future<Output = Result<(Response, bool), Failure>>,
    writer: WorkerWriter,
    scope: ReplyScope,
    state: &Arc<CallState>,
) -> Result<(Response, bool), Failure> {
    tokio::pin!(receiving);
    tokio::select! {
        biased;
        result = &mut receiving => result,
        () = state.wait_for_stop() => {
            let writing = write_working_rows_signal(writer, scope, state, WorkingRowsSignal::Stop);
            tokio::pin!(writing);
            tokio::select! {
                biased;
                result = &mut receiving => {
                    let outcome = result?;
                    if !outcome.1 {
                        writing.await?;
                    }
                    Ok(outcome)
                }
                written = &mut writing => {
                    match written {
                        Ok(()) => receiving.await,
                        Err(failure) => {
                            if let Ok(Ok(outcome)) = tokio::time::timeout(TERMINAL_REPLY_GRACE, receiving).await
                                && outcome.1
                            {
                                return Ok(outcome);
                            }
                            Err(failure)
                        }
                    }
                }
            }
        }
    }
}

async fn write_working_rows_signal(
    writer: WorkerWriter,
    scope: ReplyScope,
    state: &Arc<CallState>,
    signal: WorkingRowsSignal,
) -> Result<(), Failure> {
    let receipt = writer
        .send(Outgoing::WorkingRowsSignal {
            scope,
            state: Arc::clone(state),
            signal,
        })
        .await?;
    receipt.require(signal.receipt(scope), "sent working rows control")
}

async fn finish_release(
    writing: impl Future<Output = Result<(), Failure>>,
    reading: impl Future<Output = Result<Incoming, WorkerFailure>>,
    stop: &mut watch::Receiver<bool>,
    budget: Duration,
) -> Result<(), Failure> {
    tokio::select! {
        biased;
        () = stopped(stop) => Err(WorkerFailure::Shutdown.into()),
        result = reading => Err(match result {
            Ok(_) => WorkerFailure::Unexpected("no reply to frame release"),
            Err(error) => error,
        }.into()),
        result = tokio::time::timeout(budget, writing) => {
            result.map_err(|_| WorkerFailure::ReleaseDeadline)?
        }
    }
}

fn validate_request_reply(
    reply: &Incoming,
    request: &PreparedRequest,
    state: &CallState,
) -> Result<(), Failure> {
    let scope = request.scope();
    match reply {
        Incoming::Control(control) => {
            if let Some(id) = control.request_id()
                && (control.epoch(), id) != (scope.epoch, scope.id)
            {
                return Err(
                    WorkerFailure::Unexpected("reply for the active worker request").into(),
                );
            }
            if let ControlBody::Reply(reply) = control.body() {
                reply
                    .validate_for(request.operation())
                    .map_err(WorkerFailure::Model)?;
                return Ok(());
            }
            check_response_role(reply, state)
        }
        Incoming::Block { epoch, id, .. }
            if (*epoch, *id) == (scope.epoch, scope.id)
                && matches!(request.operation(), WireOperation::Block { .. }) =>
        {
            Ok(())
        }
        Incoming::Block { .. } => {
            Err(WorkerFailure::Unexpected("reply for the block operation").into())
        }
    }
}

fn check_response_role(reply: &Incoming, state: &CallState) -> Result<(), Failure> {
    let Incoming::Control(control) = reply else {
        return Ok(());
    };
    match control.body() {
        ControlBody::TransferExpired { stream } => {
            if state.sent_stream() != Some(*stream) {
                return Err(
                    WorkerFailure::Unexpected("expiry for the written request stream").into(),
                );
            }
            Err(Failure::Deadline)
        }
        ControlBody::Reply(_) => Ok(()),
        _ => Err(WorkerFailure::Unexpected("worker reply").into()),
    }
}

async fn negotiate(
    pipes: &mut Pipes,
    launch: &WorkerLaunch,
    epoch: Epoch,
) -> Result<Welcome, Failure> {
    let hello = WireControl::new(
        epoch,
        None,
        ControlBody::Hello(Hello {
            version: PROTOCOL_VERSION,
            compatibility: launch.compatibility,
            time_zone_policy: launch.time_zone_policy,
        }),
    )
    .map_err(WorkerFailure::Control)?;
    pipes
        .writer()
        .send(Outgoing::Control(hello))
        .await?
        .require(WriteReceipt::Hello(epoch), "sent worker hello")?;
    let Incoming::Control(control) = pipes.receive().await? else {
        return Err(WorkerFailure::Unexpected("worker Welcome as the first message").into());
    };
    if control.epoch() != epoch || control.request_id().is_some() {
        return Err(WorkerFailure::Unexpected("Welcome for the new worker epoch").into());
    }
    let ControlBody::Welcome(welcome) = control.into_body() else {
        return Err(WorkerFailure::Unexpected("worker Welcome as the first message").into());
    };
    if welcome.version != PROTOCOL_VERSION {
        return Err(WorkerFailure::Version(welcome.version).into());
    }
    if welcome.compatibility != launch.compatibility {
        return Err(WorkerFailure::Compatibility.into());
    }
    if welcome.time_zone_policy != launch.time_zone_policy {
        return Err(WorkerFailure::TimeZonePolicy.into());
    }
    if !welcome.capabilities.contains(&Capability::Questions) {
        return Err(WorkerFailure::QuestionsUnavailable.into());
    }
    Ok(welcome)
}

#[cfg(test)]
mod tests {
    use std::future::ready;

    use super::*;

    #[test]
    fn retirement_snapshot_discards_only_the_observed_queued_calls() {
        let (inbox_tx, mut inbox) = mpsc::channel(CALL_CAPACITY);
        let capacity = Arc::new(tokio::sync::Semaphore::new(CALL_CAPACITY));
        let enqueue = || {
            let state = Arc::new(CallState::new(std::time::Instant::now() + DEFAULT_BUDGET));
            let (reply, response) = std::sync::mpsc::sync_channel(1);
            inbox_tx
                .try_send(Command {
                    demand: Demand::operation(WireOperation::AskBatch(Vec::new()), Vec::new()),
                    state: Arc::clone(&state),
                    reply,
                    _permit: Arc::clone(&capacity).try_acquire_owned().unwrap(),
                })
                .ok()
                .unwrap();
            (state, response)
        };

        let (discarded, discarded_reply) = enqueue();
        let waiting = inbox.len();
        let (later, later_reply) = enqueue();
        let epoch = Epoch::new(7).unwrap();
        fail_waiting_snapshot(&mut inbox, waiting, &retired(epoch, None));

        assert!(matches!(
            discarded_reply.try_recv(),
            Ok(Err(Failure::Backend(cause))) if cause.correlation() == Some((epoch, None))
                && matches!(cause.underlying(), WorkerFailure::GenerationRetired)
        ));
        assert!(!discarded.may_have_written());
        assert!(matches!(
            later_reply.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        let retained = inbox.try_recv().unwrap();
        assert!(Arc::ptr_eq(&later, &retained.state));
        assert_eq!(capacity.available_permits(), CALL_CAPACITY - 1);
    }

    #[test]
    fn a_completed_retirement_trigger_keeps_its_credit_through_the_full_cohort_snapshot() {
        let (inbox_tx, mut inbox) = mpsc::channel(CALL_CAPACITY);
        let capacity = Arc::new(tokio::sync::Semaphore::new(CALL_CAPACITY));
        let deadline = std::time::Instant::now() + DEFAULT_BUDGET;
        let (reply, trigger_reply) = std::sync::mpsc::sync_channel(1);
        let trigger = CallOwner {
            state: Arc::new(CallState::new(deadline)),
            reply,
            permit: Arc::clone(&capacity).try_acquire_owned().unwrap(),
        };
        trigger.state.claim(None).unwrap();

        let cohort = (1..CALL_CAPACITY)
            .map(|_| {
                let (reply, response) = std::sync::mpsc::sync_channel(1);
                inbox_tx
                    .try_send(Command {
                        demand: Demand::Ready,
                        state: Arc::new(CallState::new(deadline)),
                        reply,
                        _permit: Arc::clone(&capacity).try_acquire_owned().unwrap(),
                    })
                    .ok()
                    .unwrap();
                response
            })
            .collect::<Vec<_>>();

        let epoch = Epoch::new(7).unwrap();
        let cause = retired(epoch, RequestId::new(1));
        let retirement = trigger
            .complete(Err(Failure::Deadline), Some(cause))
            .unwrap();
        assert!(matches!(
            trigger_reply.try_recv(),
            Ok(Err(Failure::Deadline))
        ));
        assert!(Arc::clone(&capacity).try_acquire_owned().is_err());

        retire_waiting(None, &mut inbox, &FrameLeases::new(), &retired(epoch, None));
        assert!(inbox.is_empty());
        for reply in cohort {
            assert!(matches!(
                reply.try_recv(),
                Ok(Err(Failure::Backend(cause))) if cause.correlation() == Some((epoch, None))
                    && matches!(cause.underlying(), WorkerFailure::GenerationRetired)
            ));
        }
        assert_eq!(capacity.available_permits(), CALL_CAPACITY - 1);
        drop(retirement);
        assert_eq!(capacity.available_permits(), CALL_CAPACITY);
    }

    #[tokio::test]
    async fn stalled_release_observes_supervisor_shutdown() {
        let (stop, mut receiver) = watch::channel(false);
        let writing = finish_release(pending(), pending(), &mut receiver, DEFAULT_BUDGET);
        let shutdown = async { stop.send_replace(true) };
        let (result, _) = tokio::join!(writing, shutdown);
        assert!(
            matches!(result, Err(Failure::Backend(cause)) if matches!(cause.as_ref(), WorkerFailure::Shutdown))
        );
    }

    #[tokio::test]
    async fn stalled_release_observes_eof_and_its_own_budget() {
        let (_stop, mut receiver) = watch::channel(false);
        let error = WorkerFailure::Exited {
            status: None,
            stderr: Vec::new(),
        };
        let result =
            finish_release(pending(), ready(Err(error)), &mut receiver, DEFAULT_BUDGET).await;
        assert!(
            matches!(result, Err(Failure::Backend(cause)) if matches!(cause.as_ref(), WorkerFailure::Exited { .. }))
        );

        let result = finish_release(pending(), pending(), &mut receiver, Duration::ZERO).await;
        assert!(
            matches!(result, Err(Failure::Backend(cause)) if matches!(cause.as_ref(), WorkerFailure::ReleaseDeadline))
        );
    }
}
