mod admission;
mod calls;
mod deadlines;
mod documents;
mod events;
mod observe;
mod replies;
mod retirement;
mod startup;

use std::collections::{HashMap, VecDeque};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use dageist_engine_contract::EngineError;
use dageist_engine_contract::wire::Capability;
use dageist_engine_contract::wire::{StreamId, WireDocumentTurn};
use tokio::sync::{Notify, OwnedSemaphorePermit, mpsc, watch};
use tokio::time::Instant;

use crate::document::{DocumentAction, DocumentPort, ObservedWalk};
use crate::failure::{Failure, WorkerFailure};
use crate::frames::{FrameLeases, IdleActivity};
use crate::pipes::{
    CallSignal, DecisionClaim, Incoming, Pipes, PreparedRequest, ReplyReservation, ReplyScope,
    WriteReceipt,
};
use crate::pure_answers::{PureAnswers, QuestionKey};
use crate::reply::Reply;
use crate::request::{CallState, Command, Demand, InputPin, Response};
use crate::{WorkerLaunch, WorkerReadiness};
use admission::{admit_probe, stale_binding};
use calls::stopped_response;
use retirement::{fail_waiting, retire_waiting, retired};

const STARTUP_BUDGET: Duration = Duration::from_secs(5);
const WORKER_IDLE_BUDGET: Duration = Duration::from_secs(60);
/// How long a release of leases may take to write; it is the client's own message, which no
/// caller's request carries.
const RELEASE_BUDGET: Duration = Duration::from_secs(30);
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
    /// The question of the worker's memory that its caller stopped waiting for and the worker has
    /// not answered, which holds the slot of the question until it does.
    ended_probe: Option<EndedProbe>,
    write: Option<PendingWrite>,
    grace: Option<TerminalGrace>,
    activity: Arc<Notify>,
    idle_cutoff: IdleCutoff,
    pure_answers: PureAnswers,
}

#[derive(Default)]
struct IdleCutoff(Option<(IdleActivity, Instant)>);

struct CallOwner {
    state: Arc<CallState>,
    reply: Reply<Result<Response, Failure>>,
    permit: OwnedSemaphorePermit,
}

struct Retirement {
    cause: Failure,
    permit: Option<OwnedSemaphorePermit>,
    popped_ready: Option<Command>,
    /// Whether the calls that were running or waiting are asked again of the next worker, not
    /// failed: the worker ended by answering a panic of Polars, which is the fault of the one call
    /// it answered.
    replay: bool,
}

/// What stays of a question of the worker's memory once its caller stopped waiting: the
/// reservation that lets the worker's late answer be read as the answer it is, and the slot, until
/// that answer is read and dropped or the generation ends.
struct EndedProbe {
    scope: ReplyScope,
    _reservation: ReplyReservation,
    _slot: OwnedSemaphorePermit,
}

struct CallRecord {
    owner: CallOwner,
    request: Arc<PreparedRequest>,
    reservation: ReplyReservation,
    observed: Option<Response>,
    question_key: Option<QuestionKey>,
    phase: WritePhase,
    _pins: Vec<InputPin>,
    document: Option<DocumentCall>,
}

struct DocumentCall {
    port: DocumentPort,
    walk: Option<ObservedWalk>,
    awaiting: Option<u64>,
    action: Option<DocumentAction>,
    child: Option<DocumentChild>,
    deciding: Option<PendingDecision>,
}

struct PendingDecision {
    ordinal: u64,
    claim: Arc<DecisionClaim>,
}

struct DocumentChild {
    request: Arc<PreparedRequest>,
    state: Arc<CallState>,
    reply: Reply<Result<Response, EngineError>>,
    reservation: ReplyReservation,
    question_key: Option<QuestionKey>,
    progress: ChildProgress,
}

#[derive(Default)]
struct ChildProgress {
    opened: bool,
    observed: Option<Response>,
}

pub(crate) async fn run(
    launch: WorkerLaunch,
    mut inbox: mpsc::Receiver<Command>,
    mut probes: mpsc::Receiver<Command>,
    mut stop: watch::Receiver<bool>,
    frames: Arc<FrameLeases>,
    attempt: watch::Sender<Arc<()>>,
    required_capabilities: &[Capability],
) -> Result<(), Failure> {
    let mut session: Option<Session> = None;
    let mut welcomed = false;
    let mut pure_answers = PureAnswers::default();
    let mut replacing = false;
    let mut terminal_failure = None;
    let mut retirement: Option<Retirement> = None;
    // The calls of a worker that ended by answering a panic of Polars, asked of the next worker
    // before any that was waiting.
    let mut replays: VecDeque<Command> = VecDeque::new();
    loop {
        if let Some(retirement) = retirement.take() {
            let current = session.as_mut().expect("a worker generation to retire");
            let epoch = current.ready.epoch;
            let unproven = current.unproven_replacement();
            let waiting_failure = if unproven {
                retirement.cause.clone()
            } else {
                retired(epoch, None)
            };
            let sent_failure = if retirement.permit.is_some() {
                let id = match &retirement.cause {
                    Failure::Backend(cause) => cause.correlation().and_then(|(_, id)| id),
                    _ => None,
                };
                retired(epoch, id)
            } else {
                retirement.cause.clone()
            };
            retire_waiting(
                Some(current),
                &mut inbox,
                &frames,
                &waiting_failure,
                &sent_failure,
                retirement.popped_ready.as_ref(),
                retirement.replay.then_some(&mut replays),
            );
            if unproven {
                terminal_failure = Some(waiting_failure.after_retirement(epoch));
            }
            close(&mut session, &frames, false, &mut pure_answers)
                .await
                .map_err(|failure| failure.after_retirement(epoch))?;
            // Keep the initiating call's credit through the cohort snapshot and reaping.
            drop(retirement);
            replacing = true;
        }
        if *stop.borrow() {
            break;
        }

        let event = if let Some(current) = &mut session {
            if let Some(failure) = current.advance(&frames) {
                retirement = Some(failure);
                continue;
            }
            current
                .next_event(&mut inbox, &mut probes, &mut stop, &frames, &mut replays)
                .await
        } else if let Some(command) = replays.pop_front() {
            Event::Command(Some(command))
        } else {
            tokio::select! {
                biased;
                () = stopped(&mut stop) => Event::Shutdown,
                command = inbox.recv() => Event::Command(command),
                command = probes.recv() => Event::Probe(command),
            }
        };
        let command = match event {
            Event::Shutdown | Event::Command(None) | Event::Probe(None) => break,
            Event::Changed => continue,
            Event::Idle => {
                let current = session.as_ref().expect("an active worker may become idle");
                if current.can_idle(&inbox)
                    && let Some(activity) = current.idle_cutoff.reached(Instant::now())
                    && frames.retire_if_idle(current.ready.epoch, activity)
                {
                    close(&mut session, &frames, true, &mut pure_answers).await?;
                    replacing = false;
                }
                continue;
            }
            Event::Read(result) => {
                retirement = session
                    .as_mut()
                    .expect("reading an active generation")
                    .observe(result, &frames);
                continue;
            }
            Event::Written(result) => {
                retirement = session
                    .as_mut()
                    .expect("writing an active generation")
                    .written(result, &frames);
                continue;
            }
            Event::Release => {
                let current = session.as_mut().expect("releasing in an active generation");
                retirement = current.queue_release(&frames);
                continue;
            }
            Event::Probe(Some(command)) => {
                // A question of the worker's memory is not use of the worker: it neither starts
                // one nor restarts the minute after which an idle one retires, so a view that asks
                // every second does not keep it alive.
                retirement = admit_probe(session.as_mut(), command, &frames);
                continue;
            }
            Event::Command(Some(command)) => {
                if let Some(current) = &mut session {
                    current.idle_cutoff = IdleCutoff::default();
                }
                command
            }
        };

        if let Some(failure) = command.admission_failure() {
            let _ = command.reply.send(Err(failure));
            continue;
        }
        if let Demand::Operation(operation) = &command.demand
            && let Some(stale) = stale_binding(
                operation,
                session.as_ref().map(|session| session.ready.epoch),
                &frames,
            )
        {
            let _ = command.reply.send(Err(stale));
            continue;
        }
        if command.state.stopped_before_write() {
            let Demand::Operation(operation) = &command.demand else {
                unreachable!("only an operation can stop cooperatively");
            };
            let call = operation
                .wire
                .stoppable_call()
                .expect("a stoppable operation stopped before opening");
            let _ = command.reply.send(Ok(stopped_response(call)));
            continue;
        }
        let mut retrying = false;
        if let Some(failure) = &terminal_failure {
            if session.is_none()
                && command.demand.retry_attempt_is(&attempt.borrow())
                && !matches!(failure, Failure::Backend(cause) if cause.prevents_replacement())
            {
                terminal_failure = None;
                retrying = true;
            } else {
                let _ = command.reply.send(Err(Failure::clone(failure)));
                continue;
            }
        }
        // A block on an already-selected table may reuse a verified replacement or follow
        // normal idle retirement. It is never the demand that replaces a failed worker.
        if session.is_none()
            && replacing
            && let Demand::Operation(operation) = &command.demand
            && let Some(table) = &operation.table_recovery
        {
            let _ = command.reply.send(Err(table.unavailable()));
            continue;
        }
        if session.is_none() {
            let opened = Session::open(&launch, &mut stop, replacing, required_capabilities).await;
            if retrying {
                // A caller queued during this attempt cannot reset a later latch.
                attempt.send_replace(Arc::new(()));
            }
            match opened {
                Ok(mut opened) => {
                    welcomed = true;
                    frames.publish(opened.ready.epoch);
                    if let Some(process) = opened.pipes.process_id() {
                        frames.note_process(opened.ready.epoch, process);
                    }
                    pure_answers.select_build(opened.ready.welcome.build);
                    opened.pure_answers = std::mem::take(&mut pure_answers);
                    session = Some(opened);
                }
                Err(failure) => {
                    let terminal = !welcomed
                        || replacing
                        || matches!(&failure, Failure::Backend(cause) if cause.prevents_replacement());
                    if terminal {
                        terminal_failure = Some(failure.clone());
                    }
                    replacing = true;
                    fail_waiting(&mut inbox, &failure);
                    for replay in replays.drain(..) {
                        let _ = replay.reply.send(Err(failure.clone()));
                    }
                    let _ = command.reply.send(Err(failure));
                    continue;
                }
            }
        }
        let current = session.as_mut().expect("an active worker generation");
        if let Some(failure) = command.admission_failure() {
            let _ = command.reply.send(Err(failure));
            continue;
        }
        match command.demand {
            Demand::Ready | Demand::Retry { .. } => {
                // Expiry can be published between the select's activity check
                // and its admission poll. A Ready already popped belongs to
                // that generation's waiting cohort if it must now retire.
                if let Some(mut failure) = current.advance(&frames) {
                    failure.popped_ready = Some(command);
                    retirement = Some(failure);
                    continue;
                }
                let _ = command
                    .reply
                    .send(Ok(Response::Ready(current.ready.clone())));
            }
            Demand::Operation(operation) => {
                if let Some(capability) = operation.wire.capability()
                    && !current.ready.welcome.capabilities.contains(&capability)
                {
                    let failure = Failure::from(WorkerFailure::unavailable(capability))
                        .correlated(current.ready.epoch, None);
                    let _ = command.reply.send(Err(failure));
                    continue;
                }
                let owner = CallOwner {
                    state: command.state,
                    reply: command.reply,
                    permit: command._permit,
                };
                retirement = current.admit(operation, owner, &frames);
            }
        }
    }
    inbox.close();
    let shutdown = WorkerFailure::Shutdown.into();
    if let Some(current) = &mut session {
        let epoch = current.ready.epoch;
        frames.retire(epoch);
        for (scope, mut call) in current.calls.drain() {
            let id = call.owner.state.may_have_written().then_some(scope.id);
            let failure = Failure::clone(&shutdown).correlated(epoch, id);
            if let Some(document) = &mut call.document {
                document.fail_children(|| failure.clone().into());
            }
            let _ = call.owner.reply.send(Err(failure));
        }
    }
    fail_waiting(&mut inbox, &shutdown);
    for replay in replays.drain(..) {
        let _ = replay.reply.send(Err(Failure::clone(&shutdown)));
    }
    close(&mut session, &frames, true, &mut pure_answers).await
}

async fn close(
    session: &mut Option<Session>,
    frames: &FrameLeases,
    graceful: bool,
    pure_answers: &mut PureAnswers,
) -> Result<(), Failure> {
    if let Some(session) = session.take() {
        frames.retire(session.ready.epoch);
        *pure_answers = session.pure_answers;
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

impl Session {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WritePhase {
    Opening,
    OpeningExpired,
    Open,
    Stopping,
    Stopped,
    Settling,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WriteRole {
    Opening(ReplyScope),
    Signal(ReplyScope, CallSignal),
    Decide(ReplyScope, u64),
    Child(ReplyScope, WireDocumentTurn),
    Release(Instant),
}

type Receipt = Result<WriteReceipt, Failure>;

struct PendingWrite {
    role: WriteRole,
    receipt: Pin<Box<dyn Future<Output = Receipt>>>,
}

enum Event {
    Shutdown,
    Changed,
    Idle,
    Read(Result<Incoming, WorkerFailure>),
    Written(Receipt),
    Release,
    Command(Option<Command>),
    /// The question of the worker's memory, which is not a call.
    Probe(Option<Command>),
}

#[derive(Clone, Copy)]
enum GraceKind {
    StreamedWrite {
        attempt: ReplyScope,
        stream: StreamId,
    },
    Stop,
}

struct TerminalGrace {
    scope: ReplyScope,
    kind: GraceKind,
    deadline: Instant,
    failure: Failure,
}

#[cfg(test)]
mod tests;
