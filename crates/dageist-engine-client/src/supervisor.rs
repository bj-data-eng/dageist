use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dageist_engine_contract::wire::{
    Capability, ControlBody, Epoch, Hello, PROTOCOL_VERSION, RequestId, Welcome, WireControl,
    WireOperation, WireQuery, WireReply,
};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::failure::{Failure, WorkerFailure};
use crate::pipes::{Outgoing, Pipes};
use crate::questions::Answer;
use crate::request::{CallState, Command, Demand, Response};
use crate::{WorkerLaunch, WorkerReadiness};

const STARTUP_BUDGET: Duration = Duration::from_secs(5);
const TRANSFER_NOTICE_GRACE: Duration = Duration::from_millis(50);
static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);

struct Session {
    pipes: Pipes,
    ready: WorkerReadiness,
    next_request: u64,
    replacement: bool,
    completed_question: bool,
}

pub(crate) async fn run(
    launch: WorkerLaunch,
    mut inbox: mpsc::Receiver<Command>,
    mut stop: watch::Receiver<bool>,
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
                close(&mut session, false).await?;
                replacing = true;
                continue;
            }
            next = inbox.recv() => next,
        };
        let Some(command) = next else { break };
        if let Some(failure) = command.state.failure() {
            let _ = command.reply.send(Err(failure));
            continue;
        }
        if let Some(failure) = &terminal_failure {
            let _ = command.reply.send(Err(Failure::clone(failure)));
            continue;
        }
        if session.is_none() {
            match Session::open(&launch, &mut stop, replacing).await {
                Ok(opened) => session = Some(opened),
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
            Demand::Question(query) => {
                let epoch = current.ready.epoch;
                let (outcome, retirement) = current.ask(*query, &command.state, &mut stop).await;
                if retirement.is_none() && outcome.is_ok() {
                    current.completed_question = true;
                }
                let _ = command
                    .reply
                    .send(outcome.map(|answer| Response::Question(Box::new(answer))));
                if let Some(retirement) = retirement {
                    let waiting_failure = if current.unproven_replacement() {
                        terminal_failure = Some(retirement.clone());
                        retirement
                    } else {
                        retired(epoch, None)
                    };
                    fail_waiting(&mut inbox, &waiting_failure);
                    close(&mut session, false).await?;
                    replacing = true;
                }
            }
        }
    }
    inbox.close();
    fail_waiting(&mut inbox, &WorkerFailure::Shutdown.into());
    close(&mut session, true).await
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

async fn close(session: &mut Option<Session>, graceful: bool) -> Result<(), Failure> {
    if let Some(session) = session.take() {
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
        self.replacement && !self.completed_question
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
                completed_question: false,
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

    async fn ask(
        &mut self,
        query: WireQuery,
        state: &Arc<CallState>,
        stop: &mut watch::Receiver<bool>,
    ) -> (Result<Answer, Failure>, Option<Failure>) {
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
            result = self.exchange(id, query, Arc::clone(state)) => result,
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
        query: WireQuery,
        state: Arc<CallState>,
    ) -> Result<(Answer, bool), Failure> {
        let epoch = self.ready.epoch;
        let _expected = self.pipes.expect_reply(epoch, id, Arc::clone(&state))?;
        let writing = self.pipes.writer().send(Outgoing::Question {
            epoch,
            id,
            operation: Box::new(WireOperation::AskBatch(vec![query])),
            state: Arc::clone(&state),
        });
        let receiving = self.pipes.receive();
        tokio::pin!(writing, receiving);
        let (sent, control) = tokio::select! {
            biased;
            response = &mut receiving => {
                let control = response?;
                check_response_scope(&control, epoch, id, &state)?;
                (writing.await?, control)
            }
            result = &mut writing => {
                let sent = match result {
                    Ok(sent) => sent,
                    Err(failure) => {
                        if state.sent_stream().is_some()
                            && matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Io(..)))
                            && let Ok(Ok(control)) = tokio::time::timeout(TRANSFER_NOTICE_GRACE, &mut receiving).await
                        {
                            check_response_scope(&control, epoch, id, &state)?;
                        }
                        return Err(failure);
                    }
                };
                let control = receiving.await?;
                check_response_scope(&control, epoch, id, &state)?;
                (sent, control)
            }
        };
        let operation = sent.ok_or(WorkerFailure::Unexpected("sent worker question"))?;
        let ControlBody::Reply(reply) = control.into_body() else {
            return Err(WorkerFailure::Unexpected("worker reply").into());
        };
        reply
            .validate_for(&operation)
            .map_err(WorkerFailure::Model)?;
        let WireReply::AskBatch(mut answers) = reply else {
            return Err(WorkerFailure::Unexpected("answer batch").into());
        };
        let answer = answers
            .pop()
            .ok_or(WorkerFailure::Unexpected("one engine answer"))?;
        Answer::decode(answer)
            .map_err(WorkerFailure::Model)
            .map_err(Into::into)
    }
}

fn check_response_scope(
    control: &WireControl,
    epoch: Epoch,
    id: RequestId,
    state: &CallState,
) -> Result<(), Failure> {
    if !state.may_have_written() || control.epoch() != epoch || control.request_id() != Some(id) {
        return Err(WorkerFailure::Unexpected("reply for the active worker request").into());
    }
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
    pipes.writer().send(Outgoing::Hello(hello)).await?;
    let control = pipes.receive().await?;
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
