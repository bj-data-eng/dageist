use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dageist_engine_contract::wire::{
    Capability, ControlBody, Epoch, Hello, PROTOCOL_VERSION, RequestId, Welcome, WireControl,
    WireHandle, WireInput, WireInputs, WireOperation, WireReply, WireTableRef,
};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::failure::{Failure, WorkerFailure};
use crate::frames::FrameLeases;
use crate::pipes::{
    Incoming, Outgoing, Pipes, PreparedRequest, ReplyScope, WorkerWriter, WorkingRowsSignal,
    WriteReceipt,
};
use crate::questions::Answer;
use crate::request::{CallState, Command, DEFAULT_BUDGET, Demand, Response};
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
                fail_waiting(&mut inbox, &result);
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
                        fail_waiting(&mut inbox, &failure);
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
                operation,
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
                if let Some((capability, failure)) = required_capability(&operation)
                    && !current.ready.welcome.capabilities.contains(&capability)
                {
                    let failure = Failure::from(failure).correlated(epoch, None);
                    let _ = command.reply.send(Err(failure));
                    continue;
                }
                let (outcome, retirement) = current
                    .execute(operation, &command.state, &mut stop, &frames)
                    .await;
                if retirement.is_none() && outcome.is_ok() {
                    current.completed_operation = true;
                }
                let _ = command.reply.send(outcome);
                if let Some(retirement) = retirement {
                    let waiting_failure = if current.unproven_replacement() {
                        terminal_failure = Some(retirement.clone());
                        retirement
                    } else {
                        retired(epoch, None)
                    };
                    fail_waiting(&mut inbox, &waiting_failure);
                    close(&mut session, &frames, false).await?;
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
    for _ in 0..inbox.len() {
        if let Ok(command) = inbox.try_recv() {
            let _ = command.reply.send(Err(failure.clone()));
        }
    }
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
        operation: Box<WireOperation>,
        state: &Arc<CallState>,
        stop: &mut watch::Receiver<bool>,
        frames: &Arc<FrameLeases>,
    ) -> (Result<Response, Failure>, Option<Failure>) {
        let epoch = self.ready.epoch;
        let Some(id) = RequestId::new(self.next_request) else {
            let failure = Failure::from(WorkerFailure::IdentityExhausted).correlated(epoch, None);
            return (Err(failure.clone()), Some(failure));
        };
        self.next_request = self.next_request.checked_add(1).unwrap_or(0);
        let result = tokio::select! {
            biased;
            () = stopped(stop) => {
                let failure = Failure::from(WorkerFailure::Shutdown)
                    .correlated(epoch, state.may_have_written().then_some(id));
                return (Err(failure), None);
            }

            failure = state.ended() => Err(failure),
            result = self.exchange(id, operation, Arc::clone(state), frames) => result,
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
        &mut self,
        id: RequestId,
        operation: Box<WireOperation>,
        state: Arc<CallState>,
        frames: &Arc<FrameLeases>,
    ) -> Result<(Response, bool), Failure> {
        let epoch = self.ready.epoch;
        let scope = ReplyScope { epoch, id };
        let request = Arc::new(PreparedRequest::new(scope, *operation)?);
        if matches!(request.operation(), WireOperation::WorkingRows { .. }) {
            return self.exchange_working_rows(request, state, frames).await;
        }
        let expected = self.pipes.expect_reply(&request, Arc::clone(&state))?;
        let writing = self.pipes.writer().send(Outgoing::Operation {
            request: Arc::clone(&request),
            state: Arc::clone(&state),
        });
        let receiving = self.pipes.receive();
        tokio::pin!(writing, receiving);
        let control = tokio::select! {
            biased;
            response = &mut receiving => {
                let control = response?;
                validate_request_reply(&control, &request, &state)?;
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
                            check_response_role(&control, &state)?;
                        }
                        return Err(failure);
                    }
                }
                let control = receiving.await?;
                validate_request_reply(&control, &request, &state)?;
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
                .decode_reply(reply, epoch, &mut self.last_frame_token)
                .map_err(Into::into),
        }
    }

    async fn exchange_working_rows(
        &mut self,
        request: Arc<PreparedRequest>,
        state: Arc<CallState>,
        frames: &Arc<FrameLeases>,
    ) -> Result<(Response, bool), Failure> {
        let scope = request.scope();
        let _expected = self.pipes.expect_reply(&request, Arc::clone(&state))?;
        let writer = self.pipes.writer();
        let outcome = {
            let writing = writer.clone().send(Outgoing::Operation {
                request: Arc::clone(&request),
                state: Arc::clone(&state),
            });
            let reading = async {
                let received = self.pipes.receive().await;
                state.close_stop();
                let received = received?;
                validate_request_reply(&received, &request, &state)?;
                let Incoming::Control(control) = received else {
                    return Err(WorkerFailure::Unexpected("worker working rows reply").into());
                };
                let ControlBody::Reply(reply) = control.into_body() else {
                    return Err(WorkerFailure::Unexpected("worker working rows reply").into());
                };
                frames
                    .decode_reply(reply, scope.epoch, &mut self.last_frame_token)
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
                        receive_working_rows_reply(reading, writer.clone(), scope, &state).await?
                    }
                }
            }
        };
        if outcome.1 {
            return Ok(outcome);
        }

        let settling = write_working_rows_signal(writer, scope, &state, WorkingRowsSignal::Settle);
        tokio::select! {
            biased;
            written = settling => written?,
            result = self.pipes.receive() => return Err(match result {
                Ok(_) => WorkerFailure::Unexpected("no reply to working rows settlement"),
                Err(error) => error,
            }.into()),
        }
        Ok(outcome)
    }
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
