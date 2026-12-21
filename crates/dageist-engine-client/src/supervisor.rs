//! The supervisor: the task that owns the worker process and every call on it.
//!
//! A Tokio task owns the child, its readiness and the correlation of requests. Callers block on
//! bounded plain channels. Separate tasks read stdout, write stdin and drain stderr. One writer
//! emits and flushes whole frames. The states of the worker are in `life`, and the admission of a
//! call is in `admission`.
//!
//! # Start and retry
//!
//! The first request starts negotiation, and engine work waits for a `Welcome` that the client has
//! validated. The handshake has a budget of five seconds. A failure before the first readiness
//! gives a typed error, which stays latched for ordinary requests. A worker that stops or misses
//! the startup deadline is a stopped engine. A worker that is incompatible or lacks a capability is
//! an unavailable engine. A retry starts a new attempt for a stopped engine, and an unavailable
//! engine allows no retry.
//!
//! A worker that was ready gets one automatic replacement after a failure. A replacement that fails
//! before it completes a request leaves one typed failure latched. Concurrent callers share the
//! same replacement. The supervisor reaps the child before it starts the replacement.
//!
//! # Deadlines
//!
//! The supervisor checks the deadline of a request when it queues a frame and when the worker is
//! silent. The caller chooses the deadline, as `RequestContext` says.
//!
//! The expiry or the cancellation of a request that is not sent removes the request from the queue.
//! After the request starts to go over the pipe, its expiry or cancellation retires the generation
//! of the worker. The calls on that generation end with a typed failure. The client discards late
//! replies, and it supervises the replacement before the next request goes out. A caller that drops
//! its reply receiver leaves the worker running.
//!
//! The question of the worker's memory is the exception. The documentation of the module `memory`
//! describes it.
//!
//! # Stop and settlement
//!
//! A worker can stop two kinds of call: a read of working rows and the schema resolution of a
//! document. A caller that stops before the request is sent gets `None`, and the request stays
//! unsent. After the request is sent, the client sends one stop control for that epoch and request.
//! The worker observes the stop at its checkpoint before Polars collects, and a stop that it
//! observes there gives `None`. After that checkpoint Polars completes the collection, and the
//! worker returns its result.
//!
//! After the worker answers a call and stays available, the client settles the stop scope of the
//! call. It writes a pending stop first. The worker accepts the settlement when its writer claims
//! the terminal reply. It releases the scope after the settlement and the acknowledgement of the
//! writer. The deadline of the request bounds the wait for the settlement.
//!
//! # Idle retirement
//!
//! After 60 seconds without a call, an active handle or a pending release, the supervisor closes
//! stdin and allows five seconds for a graceful exit. It kills and reaps a child that remains. A
//! worker that holds only parked lazy frames can retire, because a parked lazy frame does not keep
//! a worker running. After a clean idle retirement, the next engine request will start a worker.
//!
//! # A panic of Polars
//!
//! `engine_worker::panics` in `dageist-polars` says what the worker does with a panic of Polars.
//! The client retires the generation of a worker that answers a call with the typed failure
//! "Polars panicked", as it does for a missed deadline. The answer counts as completed work, so a
//! replacement that panics on its first question started correctly. The call that panicked is not
//! asked again until its caller asks again. An abort, a fault, the end of the memory that the
//! worker may use and a request past its deadline each end the worker too.

mod admission;
mod calls;
mod deadlines;
mod documents;
mod events;
mod life;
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
use life::Life;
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
    reply: Option<RetirementReply>,
    popped_ready: Option<Command>,
    /// Whether the calls that were running or waiting are asked again of the next worker, not
    /// failed: the worker ended by answering a panic of Polars, which is the fault of the one call
    /// it answered.
    replay: bool,
}

struct RetirementReply {
    reply: Reply<Result<Response, Failure>>,
    outcome: Result<Response, Failure>,
    permit: OwnedSemaphorePermit,
}

impl RetirementReply {
    fn publish(self) -> OwnedSemaphorePermit {
        let _ = self.reply.send(self.outcome);
        self.permit
    }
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
    let mut life = Life::Cold;
    let mut pure_answers = PureAnswers::default();
    let mut retirement: Option<Retirement> = None;
    // The calls of a worker that ended by answering a panic of Polars, asked of the next worker
    // before any that was waiting.
    let mut replays: VecDeque<Command> = VecDeque::new();
    loop {
        if let Some(mut retirement) = retirement.take() {
            let current = life.session_mut().expect("a worker generation to retire");
            let epoch = current.ready.epoch;
            let unproven = current.unproven_replacement();
            let waiting_failure = if unproven {
                retirement.cause.clone()
            } else {
                retired(epoch, None)
            };
            let sent_failure = if retirement.reply.is_some() {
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
            let latch = unproven.then(|| waiting_failure.after_retirement(epoch));
            let ended = life.retire(latch);
            // A Retry submitted in response to the failure belongs to the next generation.
            let initiating_permit = retirement.reply.take().map(RetirementReply::publish);
            close(Some(ended), &frames, false, &mut pure_answers)
                .await
                .map_err(|failure| failure.after_retirement(epoch))?;
            // Keep the initiating call's credit through the cohort snapshot and reaping.
            drop((retirement, initiating_permit));
        }
        if *stop.borrow() {
            break;
        }

        let event = if let Some(current) = life.session_mut() {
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
                let current = life.session().expect("an active worker may become idle");
                if current.can_idle(&inbox)
                    && let Some(activity) = current.idle_cutoff.reached(Instant::now())
                    && frames.retire_if_idle(current.ready.epoch, activity)
                {
                    close(Some(life.reap()), &frames, true, &mut pure_answers).await?;
                }
                continue;
            }
            Event::Read(result) => {
                retirement = life
                    .session_mut()
                    .expect("reading an active generation")
                    .observe(result, &frames);
                continue;
            }
            Event::Written(result) => {
                retirement = life
                    .session_mut()
                    .expect("writing an active generation")
                    .written(result, &frames);
                continue;
            }
            Event::Release => {
                let current = life
                    .session_mut()
                    .expect("releasing in an active generation");
                retirement = current.queue_release(&frames);
                continue;
            }
            Event::Probe(Some(command)) => {
                // A question of the worker's memory is not use of the worker: it neither starts
                // one nor restarts the minute after which an idle one retires, so a view that asks
                // every second does not keep it alive.
                retirement = admit_probe(life.session_mut(), command, &frames);
                continue;
            }
            Event::Command(Some(command)) => {
                if let Some(current) = life.session_mut() {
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
            && let Some(stale) = stale_binding(operation, life.epoch(), &frames)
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
        if let Some(failure) = life.latched() {
            if command.demand.retry_attempt_is(&attempt.borrow())
                && !matches!(failure, Failure::Backend(cause) if cause.prevents_replacement())
            {
                life.unlatch();
                retrying = true;
            } else {
                let _ = command.reply.send(Err(Failure::clone(failure)));
                continue;
            }
        }
        // A block on an already-selected table may reuse a verified replacement or follow
        // normal idle retirement. It is never the demand that replaces a failed worker.
        if life.is_replacing()
            && let Demand::Operation(operation) = &command.demand
            && let Some(table) = &operation.table_recovery
        {
            let _ = command.reply.send(Err(table.unavailable()));
            continue;
        }
        if life.session().is_none() {
            let opened = Session::open(
                &launch,
                &mut stop,
                life.is_replacing(),
                required_capabilities,
            )
            .await;
            if retrying {
                // A caller queued during this attempt cannot reset a later latch.
                attempt.send_replace(Arc::new(()));
            }
            match opened {
                Ok(mut opened) => {
                    frames.publish(opened.ready.epoch);
                    if let Some(process) = opened.pipes.process_id() {
                        frames.note_process(opened.ready.epoch, process);
                    }
                    pure_answers.select_build(opened.ready.welcome.build);
                    opened.pure_answers = std::mem::take(&mut pure_answers);
                    life.start(opened);
                }
                Err(failure) => {
                    life.failed_to_start(&failure);
                    fail_waiting(&mut inbox, &failure);
                    for replay in replays.drain(..) {
                        let _ = replay.reply.send(Err(failure.clone()));
                    }
                    let _ = command.reply.send(Err(failure));
                    continue;
                }
            }
        }
        let current = life.session_mut().expect("an active worker generation");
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
    if let Some(current) = life.session_mut() {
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
    close(life.into_session(), &frames, true, &mut pure_answers).await
}

async fn close(
    session: Option<Session>,
    frames: &FrameLeases,
    graceful: bool,
    pure_answers: &mut PureAnswers,
) -> Result<(), Failure> {
    if let Some(session) = session {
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
