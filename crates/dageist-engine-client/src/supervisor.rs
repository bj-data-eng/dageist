use std::collections::{HashMap, VecDeque};
use std::future::pending;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    Capability, ControlBody, Epoch, Hello, PROTOCOL_VERSION, RequestId, Welcome, WireControl,
    WireDocumentMode, WireHandle, WireInput, WireInputs, WireOperation, WireReply, WireTableRef,
    WireWalkTurn,
};
use dageist_engine_contract::wire::{StoppableCall, StreamId, WireContinuation, WireDocumentTurn};
use tokio::sync::{Notify, OwnedSemaphorePermit, mpsc, watch};
use tokio::time::Instant;

use crate::document::{
    ChildOperation, ChildRequest, DocumentAction, DocumentPort, ObservedWalk, TurnAction,
    stopped_plan_child,
};
use crate::failure::{Failure, ProtocolViolation, WorkerFailure};
use crate::frames::{FrameLeases, IdleActivity};
use crate::pipes::{
    CallSignal, DecisionClaim, Incoming, Outgoing, Pipes, PreparedRequest, ReplyReservation,
    ReplyScope, WriteReceipt,
};
use crate::pure_answers::{PureAnswers, QuestionKey, QuestionReply};
use crate::questions::{Answer, engine_error};
use crate::reply::Reply;
use crate::request::{
    CALL_CAPACITY, CallState, Command, Demand, InputPin, OperationDemand, Response,
};
use crate::{WorkerLaunch, WorkerReadiness};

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

impl IdleCutoff {
    fn observe(&mut self, now: Instant, activity: Option<IdleActivity>) -> Option<Instant> {
        let Some(activity) = activity else {
            self.0 = None;
            return None;
        };
        if let Some((previous, cutoff)) = self.0
            && previous == activity
        {
            return Some(cutoff);
        }
        let cutoff = now + WORKER_IDLE_BUDGET;
        self.0 = Some((activity, cutoff));
        Some(cutoff)
    }

    fn reached(&self, now: Instant) -> Option<IdleActivity> {
        self.0
            .filter(|(_, cutoff)| now >= *cutoff)
            .map(|(activity, _)| activity)
    }
}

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

impl Retirement {
    fn generation(cause: Failure) -> Self {
        Self {
            cause,
            permit: None,
            popped_ready: None,
            replay: false,
        }
    }
}

impl CallOwner {
    fn complete(
        self,
        outcome: Result<Response, Failure>,
        retirement: Option<Failure>,
    ) -> Option<Retirement> {
        let _ = self.reply.send(outcome);
        retirement.map(|cause| Retirement {
            cause,
            permit: Some(self.permit),
            popped_ready: None,
            replay: false,
        })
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

impl ChildProgress {
    fn acknowledge(
        &mut self,
        scope: ReplyScope,
        turn: WireDocumentTurn,
        stream: Option<StreamId>,
        receipt: WriteReceipt,
    ) -> Result<(), Failure> {
        receipt.require(
            WriteReceipt::OpenChild(scope, turn, stream),
            "sent document child",
        )?;
        self.opened = true;
        Ok(())
    }

    fn take_ready(&mut self) -> Option<Response> {
        if self.opened {
            self.observed.take()
        } else {
            None
        }
    }
}

impl DocumentCall {
    fn new(port: DocumentPort) -> Self {
        Self {
            port,
            walk: None,
            awaiting: None,
            action: None,
            child: None,
            deciding: None,
        }
    }

    fn finish_child(&mut self, cache: &mut PureAnswers, parent: &CallState) {
        let Some(mut response) = self
            .child
            .as_mut()
            .and_then(|child| child.progress.take_ready())
        else {
            return;
        };
        let child = self.child.take().expect("the completed child");
        drop(child.reservation);
        if parent.latch_failure().is_none() && !parent.stop_requested() {
            cache.remember(child.question_key, &mut response);
        }
        let _ = child.reply.send(Ok(response));
    }

    fn fail_children(&mut self, make_error: impl Fn() -> EngineError) {
        if let Some(child) = self.child.take() {
            let _ = child.reply.send(Err(make_error()));
        }
        self.discard_actions(make_error);
    }

    fn discard_actions(&mut self, make_error: impl Fn() -> EngineError) {
        for action in [self.action.take(), self.port.actions.try_recv().ok()]
            .into_iter()
            .flatten()
        {
            if let TurnAction::Child(child) = action.action {
                let _ = child.reply.send(Err(make_error()));
            }
        }
    }

    fn receipt_cleared(&self) -> bool {
        self.deciding.is_none() && self.child.is_none()
    }

    fn pending_decision(&self, ordinal: u64) -> Option<&PendingDecision> {
        self.deciding
            .as_ref()
            .filter(|decision| decision.ordinal == ordinal)
    }

    fn withhold_decision(&mut self, ordinal: u64) -> Result<(), Failure> {
        if !self
            .pending_decision(ordinal)
            .is_some_and(|decision| decision.claim.publication().is_none())
        {
            return Err(WorkerFailure::Unexpected("withheld document decision").into());
        }
        self.deciding = None;
        Ok(())
    }

    fn acknowledge(
        &mut self,
        scope: ReplyScope,
        ordinal: u64,
        receipt: WriteReceipt,
    ) -> Result<(), Failure> {
        let publication = self
            .pending_decision(ordinal)
            .and_then(|decision| decision.claim.publication())
            .ok_or(WorkerFailure::Unexpected(
                "receipt for the active document decision",
            ))?;
        receipt.require(
            WriteReceipt::Decide(scope, ordinal, publication),
            "sent document decision",
        )?;
        self.deciding = None;
        Ok(())
    }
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

/// Gives a question of the worker's memory to the running worker, or answers it at once that
/// there is none: it is not a reason to start one, and no failure that is latched for the calls
/// is its concern.
fn admit_probe(
    session: Option<&mut Session>,
    command: Command,
    frames: &FrameLeases,
) -> Option<Retirement> {
    if let Some(failure) = command.admission_failure() {
        let _ = command.reply.send(Err(failure));
        return None;
    }
    let Some(session) = session else {
        let _ = command
            .reply
            .send(Err(Failure::from(WorkerFailure::GenerationRetired)));
        return None;
    };
    let Demand::Operation(operation) = command.demand else {
        unreachable!("the channel of the memory carries only its question");
    };
    let owner = CallOwner {
        state: command.state,
        reply: command.reply,
        permit: command._permit,
    };
    session.admit(operation, owner, frames)
}

fn stale_binding(
    operation: &OperationDemand,
    current: Option<Epoch>,
    frames: &FrameLeases,
) -> Option<Failure> {
    let stale = |handle: WireHandle, fallback| {
        (Some(handle.epoch()) != current)
            .then(|| frames.stale_binding_failure(handle, &operation.pins, fallback))
    };
    let stale_inputs = |WireInputs(bindings): &WireInputs| {
        bindings.iter().find_map(|binding| match binding {
            WireInput::Table { frame, .. } => stale(*frame, Failure::StaleFrame),
            WireInput::List { column, .. } => stale(*column, Failure::StaleColumn),
            WireInput::Value { .. } => None,
        })
    };
    match operation.wire.as_ref() {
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
        WireOperation::Document(document) => {
            let source = match document.mode {
                WireDocumentMode::Plan { source } => stale(source, Failure::StaleFrame),
                WireDocumentMode::Counted { source } | WireDocumentMode::Preview { source, .. } => {
                    stale(source, Failure::StaleRows)
                }
            };
            source.or_else(|| stale_inputs(&document.inputs))
        }
        WireOperation::DescribeInputs(inputs) => stale_inputs(inputs),
        WireOperation::Scan { .. }
        | WireOperation::ReadParameter { .. }
        | WireOperation::GenerateSample { .. }
        | WireOperation::LoadKeys { .. }
        | WireOperation::OpenParquet { .. }
        | WireOperation::Ask(_)
        | WireOperation::Memory => None,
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

/// Ends the calls of a worker generation that is retired. Each running or waiting call is failed,
/// unless `replays` is given: then a call that can be asked of another worker is put there, and
/// the calls that were waiting stay in the inbox for the next worker.
fn retire_waiting(
    session: Option<&mut Session>,
    inbox: &mut mpsc::Receiver<Command>,
    frames: &FrameLeases,
    waiting_failure: &Failure,
    sent_failure: &Failure,
    popped_ready: Option<&Command>,
    mut replays: Option<&mut VecDeque<Command>>,
) {
    let waiting = inbox.len();
    let mut waiting_failure = waiting_failure.clone();
    if let Some(session) = session {
        let epoch = session.ready.epoch;
        frames.retire_failed(epoch);
        waiting_failure = waiting_failure.after_retirement(epoch);
        let sent_failure = sent_failure.clone().after_retirement(epoch);
        // The calls are asked again in the order they were admitted.
        let mut calls = session.calls.drain().collect::<Vec<_>>();
        calls.sort_by_key(|(scope, _)| scope.id.get());
        for (_, mut call) in calls {
            if let Some(replays) = replays.as_deref_mut() {
                match call.replay() {
                    Ok(command) => {
                        replays.push_back(command);
                        continue;
                    }
                    Err(returned) => call = returned,
                }
            }
            let failure = if call.owner.state.may_have_written() {
                &sent_failure
            } else {
                &waiting_failure
            };
            if let Some(document) = &mut call.document {
                document.fail_children(|| failure.clone().into());
            }
            let _ = call.owner.reply.send(Err(failure.clone()));
        }
    }
    if replays.is_none() {
        fail_waiting_snapshot(inbox, waiting, &waiting_failure);
    }
    if let Some(ready) = popped_ready {
        let _ = ready.reply.send(Err(waiting_failure.clone()));
    }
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

impl Session {
    fn unproven_replacement(&self) -> bool {
        self.replacement && !self.completed_operation
    }

    async fn open(
        launch: &WorkerLaunch,
        stop: &mut watch::Receiver<bool>,
        replacement: bool,
        required_capabilities: &[Capability],
    ) -> Result<Self, Failure> {
        let deadline = Instant::now() + STARTUP_BUDGET;
        let number = NEXT_EPOCH
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |number| {
                number.checked_add(1)
            })
            .map_err(|_| WorkerFailure::IdentityExhausted)?;
        let epoch = Epoch::new(number).ok_or(WorkerFailure::IdentityExhausted)?;
        let mut pipes = Pipes::spawn(launch, epoch)
            .map_err(|error| Failure::from(error).correlated(epoch, None).of_start())?;
        let welcome = tokio::select! {
            biased;
            () = stopped(stop) => Err(WorkerFailure::Shutdown.into()),
            () = tokio::time::sleep_until(deadline) => Err(WorkerFailure::StartupDeadline.into()),
            result = negotiate(&mut pipes, launch, epoch, required_capabilities) => result,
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
                ended_probe: None,
                write: None,
                grace: None,
                activity: Arc::new(Notify::new()),
                idle_cutoff: IdleCutoff::default(),
                pure_answers: PureAnswers::default(),
            }),
            Err(failure) => {
                let graceful = matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Shutdown));
                pipes
                    .close(graceful)
                    .await
                    .map_err(|error| Failure::from(error).correlated(epoch, None))?;
                Err(failure.correlated(epoch, None).of_start())
            }
        }
    }

    fn queue_release(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        let epoch = self.ready.epoch;
        let handles = frames.take_releases(epoch);
        if handles.is_empty() {
            return None;
        }
        match WireControl::new(epoch, None, ControlBody::Release(handles)) {
            Ok(control) => {
                let role = WriteRole::Release(Instant::now() + RELEASE_BUDGET);
                self.start_write(role, Outgoing::Control(control));
                None
            }
            Err(error) => Some(self.generation_retirement(WorkerFailure::Control(error).into())),
        }
    }

    fn take_request_id(&mut self) -> Option<RequestId> {
        let id = RequestId::new(self.next_request)?;
        self.next_request = self.next_request.checked_add(1).unwrap_or(0);
        Some(id)
    }

    fn admit(
        &mut self,
        operation: OperationDemand,
        owner: CallOwner,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let epoch = self.ready.epoch;
        let OperationDemand {
            wire,
            pins,
            document,
            table_recovery: _,
        } = operation;
        let wire = *wire;
        let question_key = QuestionKey::of(&wire);
        if let Some(cached) = question_key
            .as_ref()
            .and_then(|key| self.pure_answers.lookup(key))
            && self.can_write()
        {
            let outcome = owner.state.latch_failure().map_or(Ok(cached), Err);
            // A local hit does not prove an automatic replacement completed native work.
            return owner.complete(outcome, None);
        }
        let id = self.take_request_id();
        let prepared = (|| {
            let id = id.ok_or(WorkerFailure::IdentityExhausted)?;
            let scope = ReplyScope { epoch, id };
            let full = if matches!(wire, WireOperation::Memory) {
                self.probe_open()
            } else {
                self.query_calls() >= CALL_CAPACITY
            };
            if full || self.calls.contains_key(&scope) {
                return Err(WorkerFailure::Unexpected("bounded scoped engine calls"));
            }
            let request = Arc::new(PreparedRequest::new(scope, wire)?);
            let reservation = self
                .pipes
                .expect_reply(&request, Arc::clone(&owner.state))?;
            Ok((scope, request, reservation))
        })();
        let (scope, request, reservation) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let failure = Failure::from(error).correlated(epoch, id);
                frames.retire_failed(epoch);
                return owner.complete(Err(failure.clone().after_retirement(epoch)), Some(failure));
            }
        };
        owner.state.attach(&self.activity);
        let outgoing = Outgoing::Operation {
            request: Arc::clone(&request),
            state: Arc::clone(&owner.state),
        };
        self.calls.insert(
            scope,
            CallRecord {
                owner,
                request,
                reservation,
                phase: WritePhase::Opening,
                observed: None,
                question_key,
                _pins: pins,
                document: document.map(DocumentCall::new),
            },
        );
        self.start_write(WriteRole::Opening(scope), outgoing);
        None
    }

    fn start_write(&mut self, role: WriteRole, outgoing: Outgoing) {
        assert!(self.write.is_none());
        if self.pipes.stdout_closed() {
            // The latched reader event owns retirement and the admitted caller.
            return;
        }
        self.write = Some(PendingWrite {
            role,
            receipt: Box::pin(self.pipes.writer().send(outgoing)),
        });
    }

    fn advance(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        if let Some(grace) = &self.grace {
            let scope = grace.scope;
            if let Some(failure) = self.calls[&scope].owner.state.latch_failure() {
                return self.fail_call(scope, failure, frames);
            }
            if grace.deadline <= Instant::now() {
                return self.finish_grace(frames);
            }
            return None;
        }
        // A submitted but unclaimed writer stays owned until its receipt.
        while let Some(scope) = self.expired_scope() {
            let call = self.calls.get_mut(&scope).expect("the expired call");
            let failure = call.owner.state.latch_failure().expect("a failed call");
            if call.owner.state.may_have_written() {
                return self.fail_call(scope, failure, frames);
            }
            call.phase = WritePhase::OpeningExpired;
        }
        if self
            .release_deadline()
            .is_some_and(|end| end <= Instant::now())
        {
            return Some(self.generation_retirement(WorkerFailure::ReleaseDeadline.into()));
        }

        if let Some((scope, failure)) = self.handoff_documents() {
            return self.fail_call(scope, failure, frames);
        }
        while let Some(scope) = self
            .calls
            .iter()
            .filter(|(_, call)| call.ready_to_finish() && call.reusable().is_none())
            .min_by_key(|(scope, _)| scope.id.get())
            .map(|(&scope, _)| scope)
        {
            if let Some(retirement) = self.finish_observed(scope, false, frames) {
                return Some(retirement);
            }
        }
        if self.write.is_some() || self.pipes.stdout_closed() {
            return None;
        }

        let next = self
            .calls
            .iter()
            .filter_map(|(&scope, call)| call.next_signal().map(|signal| (scope, signal)))
            .min_by_key(|(scope, signal)| {
                (!matches!(signal, CallSignal::Settle(_)), scope.id.get())
            });
        if let Some((scope, signal)) = next {
            let call = self.calls.get_mut(&scope).expect("the reusable call");
            call.phase = match signal {
                CallSignal::Stop(_) => WritePhase::Stopping,
                CallSignal::Settle(_) => WritePhase::Settling,
            };
            let request = Arc::clone(&call.request);
            let state = Arc::clone(&call.owner.state);
            self.start_write(
                WriteRole::Signal(scope, signal),
                Outgoing::Signal {
                    request,
                    state,
                    signal,
                },
            );
            return None;
        }
        self.schedule_document_action(frames)
    }

    fn handoff_documents(&mut self) -> Option<(ReplyScope, Failure)> {
        for (&scope, call) in &mut self.calls {
            let Some(document) = &mut call.document else {
                continue;
            };
            if call.owner.state.stop_requested() {
                document.walk = None;
                document.discard_actions(stopped_plan_child);
                continue;
            }
            // An unclaimed opening stays owned until its writer reports it.
            if call.phase != WritePhase::Open || call.observed.is_some() {
                continue;
            }
            if document.receipt_cleared()
                && let Some(walk) = document.walk.take()
            {
                if document.awaiting.replace(walk.ordinal).is_some() {
                    return Some((
                        scope,
                        WorkerFailure::Unexpected("one active document turn").into(),
                    ));
                }
                if document.port.walks.try_send(walk).is_err() {
                    return Some((scope, Failure::Cancelled));
                }
            }
            if document.action.is_none() {
                match document.port.actions.try_recv() {
                    Ok(action) => document.action = Some(action),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        return Some((scope, Failure::Cancelled));
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        None
    }

    fn schedule_document_action(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        let scope = self
            .calls
            .iter()
            .filter(|(_, call)| {
                call.document
                    .as_ref()
                    .is_some_and(|doc| doc.action.is_some() && doc.child.is_none())
            })
            .map(|(&scope, _)| scope)
            .min_by_key(|scope| scope.id.get())?;
        let call = self.calls.get_mut(&scope).expect("the document parent");
        let doc = call.document.as_mut().expect("the document conversation");
        if call.owner.state.stop_requested() {
            doc.discard_actions(stopped_plan_child);
            return None;
        }
        let action = doc.action.take().expect("the pending document action");
        if action.scope != scope || doc.awaiting != Some(action.ordinal) {
            let fault = WorkerFailure::Unexpected("action for the active document turn").into();
            return self.fail_call(scope, fault, frames);
        }
        match action.action {
            TurnAction::Child(request) => self.open_child(scope, action.ordinal, request, frames),
            TurnAction::Decide(body) => {
                doc.awaiting = None;
                let decision = match body {
                    Ok(decision) => decision,
                    Err(failure) => return self.fail_call(scope, failure, frames),
                };
                let ordinal = action.ordinal;
                let continuation = WireContinuation {
                    remaining_ms: 0,
                    ordinal,
                    decision,
                };
                let claimed = match call.request.prepare_decision(&continuation) {
                    Ok(claimed) => claimed,
                    Err(failure) => return self.fail_call(scope, failure.into(), frames),
                };
                doc.deciding = Some(PendingDecision {
                    ordinal,
                    claim: Arc::clone(&claimed),
                });
                let state = Arc::clone(&call.owner.state);
                self.start_write(
                    WriteRole::Decide(scope, ordinal),
                    Outgoing::DocumentDecision {
                        scope,
                        continuation: Box::new(continuation),
                        state,
                        claimed,
                    },
                );
                None
            }
        }
    }

    fn open_child(
        &mut self,
        scope: ReplyScope,
        ordinal: u64,
        child: ChildRequest,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let call = self.calls.get(&scope).expect("the child's document parent");
        let operation = match child.operation {
            ChildOperation::Question(query) => Ok(WireOperation::Ask(query)),
            ChildOperation::Schema { name, frame } => {
                let WireOperation::Document(document) = call.request.operation() else {
                    unreachable!("a child belongs to a document request");
                };
                if document.inputs.0.iter().any(|binding| {
                    matches!(
                        binding, WireInput::Table { name: table, frame: handle, .. }
                            if *table == name && *handle == frame
                    )
                }) {
                    Ok(WireOperation::Schema { frame })
                } else {
                    Err(WorkerFailure::Unexpected(
                        "named table bound to the document",
                    ))
                }
            }
        };
        let parent_state = Arc::clone(&call.owner.state);
        let question_key = operation.as_ref().ok().and_then(QuestionKey::of);
        if let Some(cached) = question_key
            .as_ref()
            .and_then(|key| self.pure_answers.lookup(key))
            && self.can_write()
        {
            if let Some(failure) = parent_state.latch_failure() {
                let _ = child.reply.send(Err(failure.clone().into()));
                return self.fail_call(scope, failure, frames);
            }
            let outcome = if parent_state.stop_requested() {
                Err(stopped_plan_child())
            } else {
                Ok(cached)
            };
            let _ = child.reply.send(outcome);
            return None;
        }
        let turn = WireDocumentTurn {
            request: scope.id,
            ordinal,
        };
        let prepared = (|| {
            let operation = operation?;
            let id = self
                .take_request_id()
                .ok_or(WorkerFailure::IdentityExhausted)?;
            let child_scope = ReplyScope {
                epoch: scope.epoch,
                id,
            };
            let state = Arc::new(parent_state.document_child());
            let request = Arc::new(PreparedRequest::child(child_scope, operation, turn)?);
            let reservation = self.pipes.expect_reply(&request, Arc::clone(&state))?;
            Ok::<_, WorkerFailure>((request, state, reservation))
        })();
        let (request, state, reservation) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let failure = Failure::from(error).correlated(scope.epoch, Some(scope.id));
                let _ = child.reply.send(Err(failure.clone().into()));
                return self.fail_call(scope, failure, frames);
            }
        };
        let child_scope = request.scope();
        let doc = self
            .calls
            .get_mut(&scope)
            .expect("the child's document parent")
            .document
            .as_mut()
            .expect("the child's document turn");
        doc.child = Some(DocumentChild {
            request: Arc::clone(&request),
            state: Arc::clone(&state),
            reply: child.reply,
            reservation,
            question_key,
            progress: ChildProgress::default(),
        });
        self.start_write(
            WriteRole::Child(child_scope, turn),
            Outgoing::DocumentChild {
                request,
                state,
                parent_state,
            },
        );
        None
    }

    fn child_owner(&self, child: ReplyScope) -> Option<ReplyScope> {
        self.calls.iter().find_map(|(&scope, call)| {
            let owned = call.document.as_ref()?.child.as_ref()?;
            (owned.request.scope() == child).then_some(scope)
        })
    }

    fn observe_child(
        &mut self,
        parent: ReplyScope,
        incoming: Incoming,
        frames: &Arc<FrameLeases>,
    ) -> Option<Retirement> {
        let call = self
            .calls
            .get_mut(&parent)
            .expect("the child's document parent");
        if let Some(failure) = call.owner.state.latch_failure()
            && self.grace.is_none()
        {
            return self.fail_call(parent, failure, frames);
        }
        let doc = call.document.as_mut().expect("the child's document turn");
        let child = doc.child.as_mut().expect("the reserved document child");
        let scope = child.request.scope();
        let expiry_notice = transfer_expiry(&incoming);
        let outcome = decode_call_reply(
            incoming,
            &child.request,
            &child.state,
            frames,
            &mut self.last_frame_token,
            child.question_key.as_ref(),
        );
        let (response, retires) = match outcome {
            Ok(outcome) => outcome,
            Err(Failure::Deadline) => {
                if let Some(grace) = &self.grace
                    && !grace.kind.matches_expiry(scope, expiry_notice)
                {
                    return None;
                }
                self.grace = None;
                return self.expire_child_transfer(parent, scope, frames);
            }
            Err(_) if self.grace.is_some() => return self.finish_grace(frames),
            Err(failure) => {
                return self.fail_call(
                    parent,
                    failure.correlated(scope.epoch, Some(scope.id)),
                    frames,
                );
            }
        };
        if retires && self.grace.is_none() {
            let error = match &response {
                Response::Question(reply) => reply.answer.engine_error(),
                Response::Schema(outcome) => engine_error(outcome),
                _ => None,
            }
            .expect("a typed retiring child error");
            let error = error.duplicate();
            let child = doc.child.take().expect("the retiring child");
            let retired = self.finish_call(
                parent,
                Ok(Response::Document(Err(QueryError::Engine(error)))),
                Some(retired(scope.epoch, Some(scope.id))),
                frames,
            );
            let _ = child.reply.send(Ok(response));
            return retired;
        }
        child.progress.observed = Some(response);
        if let Some(grace) = &self.grace {
            return if grace.kind.is_stream_attempt(scope) {
                self.finish_grace(frames)
            } else {
                None
            };
        }
        doc.finish_child(&mut self.pure_answers, &call.owner.state);
        None
    }

    fn expire_child_transfer(
        &mut self,
        parent: ReplyScope,
        child: ReplyScope,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        if let Some(failure) = self.calls[&parent].owner.state.latch_failure() {
            return self.fail_call(parent, failure, frames);
        }
        self.finish_call(
            parent,
            Err(Failure::Deadline),
            Some(retired(child.epoch, Some(child.id))),
            frames,
        )
    }

    fn child_opened(
        &mut self,
        scope: ReplyScope,
        turn: WireDocumentTurn,
        result: Receipt,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let parent = ReplyScope {
            epoch: scope.epoch,
            id: turn.request,
        };
        let call = self
            .calls
            .get_mut(&parent)
            .expect("the child's document parent");
        if let Some(failure) = call.owner.state.latch_failure() {
            return self.fail_call(parent, failure, frames);
        }
        let doc = call.document.as_mut().expect("the child's document turn");
        let child = doc.child.as_mut().expect("the reserved document child");
        assert_eq!(child.request.scope(), scope);
        if matches!(result, Ok(WriteReceipt::ChildStopped(found, owner))
            if (found, owner) == (scope, turn))
            && !child.state.may_have_written()
            && call.owner.state.stop_requested()
        {
            let child = doc.child.take().expect("the withheld document child");
            drop(child.reservation);
            let _ = child.reply.send(Err(stopped_plan_child()));
            return None;
        }
        let stream = child.state.sent_stream();
        let receipt = result.and_then(|receipt| {
            if !child.state.may_have_written() {
                return Err(WorkerFailure::Unexpected("claimed document child write").into());
            }
            child.progress.acknowledge(scope, turn, stream, receipt)
        });
        if let Err(failure) = receipt {
            let failure = failure.correlated(scope.epoch, Some(scope.id));
            if child.progress.observed.is_none()
                && let Some(stream) = stream
                && matches!(&failure, Failure::Backend(cause) if matches!(cause.underlying(), WorkerFailure::Io(..)))
            {
                self.grace = Some(TerminalGrace::new(
                    parent,
                    GraceKind::StreamedWrite {
                        attempt: scope,
                        stream,
                    },
                    failure,
                ));
                return None;
            }
            return self.fail_call(parent, failure, frames);
        }
        doc.finish_child(&mut self.pure_answers, &call.owner.state);
        None
    }

    fn observe_walk(
        &mut self,
        scope: ReplyScope,
        turn: WireWalkTurn,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let observed = match ObservedWalk::decode(scope, turn) {
            Ok(observed) => observed,
            Err(fault) => return self.fail_call(scope, fault.into(), frames),
        };
        let call = self
            .calls
            .get_mut(&scope)
            .expect("the reader verified the document parent");
        if call.owner.state.stop_requested() {
            return None;
        }
        let doc = call.document.as_mut().expect("the document parent");
        if doc.walk.is_some() {
            let failure = WorkerFailure::Unexpected("one pending document walk");
            return self.fail_call(scope, failure.into(), frames);
        }
        doc.walk = Some(observed);
        None
    }

    fn expired_scope(&self) -> Option<ReplyScope> {
        self.calls
            .iter()
            .filter(|(_, call)| {
                call.phase != WritePhase::OpeningExpired && call.owner.state.failure().is_some()
            })
            .min_by_key(|(scope, call)| (call.owner.state.deadline(), scope.id.get()))
            .map(|(&scope, _)| scope)
    }

    fn release_deadline(&self) -> Option<Instant> {
        match self.write.as_ref()?.role {
            WriteRole::Release(deadline) => Some(deadline),
            _ => None,
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let deadline = |call: &CallRecord| Instant::from_std(call.owner.state.deadline());
        if let Some(grace) = &self.grace {
            return Some(grace.deadline.min(deadline(&self.calls[&grace.scope])));
        }
        self.calls
            .values()
            .filter(|call| call.phase != WritePhase::OpeningExpired)
            .map(deadline)
            .chain(self.release_deadline())
            .min()
    }

    fn can_write(&self) -> bool {
        self.write.is_none() && self.grace.is_none() && !self.pipes.stdout_closed()
    }

    /// Whether the worker has no work in flight, the question of its memory aside.
    ///
    /// That question is not work, and is not waited for: the worker retires at the end of the
    /// minute without any other, however often it is asked, and the question that is open then
    /// ends with the generation. Writing it, too, is not what an idle worker is kept from; no test
    /// holds that write open, as it is a frame of a few bytes, so the reading of `write` here is
    /// held by the idle tests that poll the memory, which write it again and again.
    fn can_idle(&self, inbox: &mpsc::Receiver<Command>) -> bool {
        let writing_only_a_probe = self.write.as_ref().is_none_or(|write| {
            matches!(write.role, WriteRole::Opening(scope)
                if self.calls.get(&scope).is_some_and(CallRecord::is_probe))
        });
        self.calls.values().all(CallRecord::is_probe)
            && writing_only_a_probe
            && self.grace.is_none()
            && !self.pipes.stdout_closed()
            && inbox.is_empty()
    }

    /// How many calls hold a slot of the calls, which the question of the worker's memory does
    /// not.
    fn query_calls(&self) -> usize {
        self.calls.values().filter(|call| !call.is_probe()).count()
    }

    /// Whether a question of the worker's memory is open, or its caller stopped waiting and the
    /// worker has not answered it.
    fn probe_open(&self) -> bool {
        self.ended_probe.is_some() || self.calls.values().any(CallRecord::is_probe)
    }

    async fn next_event(
        &mut self,
        inbox: &mut mpsc::Receiver<Command>,
        probes: &mut mpsc::Receiver<Command>,
        stop: &mut watch::Receiver<bool>,
        frames: &FrameLeases,
        replays: &mut VecDeque<Command>,
    ) -> Event {
        let deadline = self.next_deadline();
        let idle_activity = if self.can_idle(inbox) {
            frames.idle_activity(self.ready.epoch)
        } else {
            None
        };
        let idle_at = self.idle_cutoff.observe(Instant::now(), idle_activity);
        let can_write = self.can_write();
        let can_admit = can_write && self.query_calls() < CALL_CAPACITY;
        let can_probe = can_write && !self.probe_open();
        let can_replay = can_admit && !replays.is_empty();
        let admission = async {
            tokio::select! {
                biased;
                () = frames.wait_for_releases(), if can_write => Event::Release,
                () = std::future::ready(()), if can_replay => Event::Command(replays.pop_front()),
                command = inbox.recv(), if can_admit => Event::Command(command),
                command = probes.recv(), if can_probe => Event::Probe(command),
                () = frames.wait_for_activity() => Event::Changed,
            }
        };
        next_actor_event(
            stop,
            &self.activity,
            deadline,
            idle_at,
            transport_event(&mut self.pipes, self.write.as_mut()),
            admission,
        )
        .await
    }

    fn observe(
        &mut self,
        incoming: Result<Incoming, WorkerFailure>,
        frames: &Arc<FrameLeases>,
    ) -> Option<Retirement> {
        let incoming = match incoming {
            Ok(incoming) => incoming,
            Err(fault) => return self.read_fault(fault, frames),
        };
        let scope = match &incoming {
            Incoming::Control(control) => control.request_id().map(|id| ReplyScope {
                epoch: control.epoch(),
                id,
            }),
            Incoming::Block { epoch, id, .. } => Some(ReplyScope {
                epoch: *epoch,
                id: *id,
            }),
        };
        let incoming = match incoming {
            Incoming::Control(control) if matches!(control.body(), ControlBody::Walk(_)) => {
                let ControlBody::Walk(turn) = control.into_body() else {
                    unreachable!("a checked Walk control");
                };
                return self.observe_walk(scope.expect("a checked Walk scope"), turn, frames);
            }
            incoming => incoming,
        };
        if let Some(parent) = scope.and_then(|scope| self.child_owner(scope)) {
            return self.observe_child(parent, incoming, frames);
        }
        if scope.is_some_and(|scope| {
            self.ended_probe
                .as_ref()
                .is_some_and(|ended| ended.scope == scope)
        }) {
            return self.drop_late_answer(&incoming);
        }
        let Some((scope, call)) =
            scope.and_then(|scope| self.calls.get_mut(&scope).map(|call| (scope, call)))
        else {
            let violation = if !self.calls.is_empty() {
                ProtocolViolation::UnrequestedReply
            } else if self.release_deadline().is_some() {
                ProtocolViolation::ReplyToRelease
            } else {
                ProtocolViolation::UnsolicitedMessage
            };
            if self.grace.is_some() {
                return self.finish_grace(frames);
            }
            return Some(self.generation_retirement(WorkerFailure::Protocol(violation).into()));
        };
        let reusable = call.reusable();
        if reusable == Some(StoppableCall::WorkingRows) {
            call.owner.state.close_stop();
        }
        let expiry_notice = transfer_expiry(&incoming);
        let result = decode_call_reply(
            incoming,
            &call.request,
            &call.owner.state,
            frames,
            &mut self.last_frame_token,
            call.question_key.as_ref(),
        );
        if reusable == Some(StoppableCall::Plan) && result.is_ok() {
            call.owner.state.close_stop();
        }
        if let Some(grace) = &self.grace {
            if scope != grace.scope {
                return match result {
                    Ok((answer, _)) => {
                        call.observed = Some(answer);
                        None
                    }
                    Err(Failure::Deadline) => None,
                    Err(_) => self.finish_grace(frames),
                };
            }
            let kind = grace.kind;
            return match (kind, result) {
                (kind, Err(Failure::Deadline)) if kind.matches_expiry(scope, expiry_notice) => {
                    self.grace = None;
                    self.fail_call(scope, Failure::Deadline, frames)
                }
                (GraceKind::Stop, Ok((answer, true))) => {
                    self.grace = None;
                    call.observed = Some(answer);
                    self.finish_observed(scope, true, frames)
                }
                (_, result) => {
                    if let Ok((answer, _)) = result {
                        call.observed = Some(answer);
                    }
                    self.finish_grace(frames)
                }
            };
        }
        match result {
            Ok((answer, retires)) => {
                call.observed = Some(answer);
                if retires {
                    return self.finish_observed(scope, true, frames);
                }
                None
            }
            Err(failure) => self.fail_call(scope, failure, frames),
        }
    }

    /// Reads the answer of a worker to a question of its memory that was given up, which is the
    /// answer that was expected and is not wanted, and frees the slot of the question.
    fn drop_late_answer(&mut self, incoming: &Incoming) -> Option<Retirement> {
        let answered = matches!(
            incoming,
            Incoming::Control(control)
                if matches!(control.body(), ControlBody::Reply(WireReply::Memory(_)))
        );
        if !answered {
            return Some(self.generation_retirement(
                WorkerFailure::Protocol(ProtocolViolation::MemoryReplyNotMemory).into(),
            ));
        }
        self.ended_probe = None;
        None
    }

    /// Ends a question of the worker's memory that its caller stopped waiting for.
    ///
    /// The worker is not retired for it: it is not the work of a call, and a worker that has not
    /// answered it may answer it late. When its question was written, the reservation and the slot
    /// stay as [`EndedProbe`] until the answer is read or the generation ends, so that a reading
    /// asked in the meantime reports no count and does not ask again.
    fn end_probe(&mut self, scope: ReplyScope, local: Failure) -> Option<Retirement> {
        let call = self
            .calls
            .get_mut(&scope)
            .expect("the question being ended");
        if matches!(self.write.as_ref().map(|write| write.role), Some(WriteRole::Opening(open)) if open == scope)
        {
            // Its write has not ended, and ends the question when it does.
            call.phase = WritePhase::OpeningExpired;
            return None;
        }
        let CallRecord {
            owner, reservation, ..
        } = self.calls.remove(&scope).expect("the question being ended");
        let CallOwner {
            state,
            reply,
            permit,
        } = owner;
        let _ = reply.send(Err(local));
        if state.may_have_written() {
            self.ended_probe = Some(EndedProbe {
                scope,
                _reservation: reservation,
                _slot: permit,
            });
        }
        None
    }

    fn read_fault(&mut self, error: WorkerFailure, frames: &FrameLeases) -> Option<Retirement> {
        if self.grace.is_some() {
            return self.finish_grace(frames);
        }
        let scope = match error.correlation() {
            Some((epoch, Some(id))) => Some(ReplyScope { epoch, id }),
            Some((_, None)) => None,
            None => {
                // Only unframed transport faults lack an explicit scope.
                self.calls.iter().next().and_then(|(&scope, call)| {
                    (self.calls.len() == 1
                        && call.owner.state.may_have_written()
                        && call.document.as_ref().is_none_or(|doc| doc.child.is_none()))
                    .then_some(scope)
                })
            }
        };
        if let Some(scope) = scope {
            if self.calls.contains_key(&scope) {
                return self.fail_call(scope, error.into(), frames);
            }
            if let Some(parent) = self.child_owner(scope) {
                return self.fail_call(parent, error.into(), frames);
            }
        }
        Some(self.generation_retirement(error.into()))
    }

    fn generation_retirement(&self, failure: Failure) -> Retirement {
        Retirement::generation(failure.correlated(self.ready.epoch, None))
    }

    fn written(&mut self, result: Receipt, frames: &FrameLeases) -> Option<Retirement> {
        let role = self.write.take().expect("an outstanding worker write").role;
        let scope = match role {
            WriteRole::Child(scope, turn) => {
                return self.child_opened(scope, turn, result, frames);
            }
            WriteRole::Opening(scope)
            | WriteRole::Signal(scope, _)
            | WriteRole::Decide(scope, _) => scope,
            WriteRole::Release(_) => {
                return result
                    .and_then(|receipt| {
                        receipt.require(
                            WriteReceipt::Release(self.ready.epoch),
                            "sent worker release",
                        )
                    })
                    .err()
                    .map(|failure| self.generation_retirement(failure));
            }
        };
        let call = self
            .calls
            .get_mut(&scope)
            .expect("a call owns the outstanding write");
        // A write of a probe that failed retires the worker whether or not the probe had expired
        // by then: the expiry is the caller's, and the failed write is not.
        if call.is_probe()
            && call.owner.state.may_have_written()
            && let Err(failure) = &result
        {
            return self.fail_call(scope, failure.clone(), frames);
        }
        if let Some(failure) = call.owner.state.latch_failure() {
            if call.owner.state.may_have_written() {
                return self.fail_call(scope, failure, frames);
            }
            return self.finish_call(scope, Err(failure), None, frames);
        }
        let observed = call.observed.is_some();
        let result = match (role, result) {
            (WriteRole::Opening(_), Ok(WriteReceipt::Stopped(stopped)))
                if stopped == scope && !observed && call.owner.state.stopped_before_write() =>
            {
                let kind = call.reusable().expect("an unclaimed reusable operation");
                return self.finish_call(scope, Ok(stopped_response(kind)), None, frames);
            }
            (WriteRole::Opening(_), Ok(receipt)) => receipt
                .require(WriteReceipt::Open(scope), "sent worker operation")
                .map(|()| call.phase = WritePhase::Open),
            (WriteRole::Signal(_, signal @ CallSignal::Stop(_)), Ok(receipt)) => receipt
                .require(WriteReceipt::Signal(scope, signal), "sent cooperative stop")
                .map(|()| call.phase = WritePhase::Stopped),
            (WriteRole::Signal(_, signal @ CallSignal::Settle(_)), Ok(receipt)) => {
                match receipt.require(WriteReceipt::Signal(scope, signal), "sent settlement") {
                    Ok(()) => return self.finish_observed(scope, false, frames),
                    Err(failure) => Err(failure),
                }
            }
            (WriteRole::Decide(_, ordinal), Ok(WriteReceipt::DecideStopped(id, turn)))
                if (id, turn) == (scope, ordinal) && call.owner.state.stop_requested() =>
            {
                call.document
                    .as_mut()
                    .expect("the withheld decision owner")
                    .withhold_decision(ordinal)
            }
            (WriteRole::Decide(_, ordinal), Ok(receipt)) => call
                .document
                .as_mut()
                .expect("the document receipt owner")
                .acknowledge(scope, ordinal, receipt),
            (WriteRole::Decide(_, ordinal), Err(failure)) => {
                if !observed
                    && matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Io(..)))
                    && let Some(stream) = call
                        .document
                        .as_ref()
                        .and_then(|document| document.pending_decision(ordinal))
                        .and_then(|decision| decision.claim.publication().flatten())
                {
                    self.grace = Some(TerminalGrace::new(
                        scope,
                        GraceKind::StreamedWrite {
                            attempt: scope,
                            stream,
                        },
                        failure,
                    ));
                    return None;
                }
                Err(failure)
            }
            (WriteRole::Opening(_), Err(failure)) => {
                if let Failure::Backend(cause) = &failure
                    && matches!(cause.as_ref(), WorkerFailure::Io(..))
                {
                    if let Some((expected, received)) = call.reservation.unfinished_block() {
                        let failure = WorkerFailure::BlockIncomplete {
                            expected,
                            received,
                            cause: Some(Arc::clone(cause)),
                        };
                        return self.fail_call(scope, failure.into(), frames);
                    }
                    if !observed && let Some(stream) = call.owner.state.sent_stream() {
                        self.grace = Some(TerminalGrace::new(
                            scope,
                            GraceKind::StreamedWrite {
                                attempt: scope,
                                stream,
                            },
                            failure,
                        ));
                        return None;
                    }
                }
                Err(failure)
            }
            (WriteRole::Signal(_, CallSignal::Stop(_)), Err(failure)) if !observed => {
                self.grace = Some(TerminalGrace::new(scope, GraceKind::Stop, failure));
                return None;
            }
            (_, Err(failure)) => Err(failure),
            (WriteRole::Release(_) | WriteRole::Child(..), Ok(_)) => {
                unreachable!("a public writer role")
            }
        };
        result
            .err()
            .and_then(|failure| self.fail_call(scope, failure, frames))
    }

    fn finish_grace(&mut self, frames: &FrameLeases) -> Option<Retirement> {
        let TerminalGrace { scope, failure, .. } =
            self.grace.take().expect("an active terminal grace");
        self.fail_call(scope, failure, frames)
    }

    fn fail_call(
        &mut self,
        scope: ReplyScope,
        failure: Failure,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let call = &self.calls[&scope];
        // Only the caller's own deadline or cancellation ends a probe alone: any other failure of
        // it is a fault of the worker, and retires it.
        if call.is_probe()
            && matches!(failure, Failure::Deadline | Failure::Cancelled)
            && let Some(local) = call.owner.state.latch_failure()
        {
            return self.end_probe(scope, local);
        }
        let state = &call.owner.state;
        if let Some(local) = state.latch_failure() {
            let retirement = state
                .may_have_written()
                .then(|| retired(scope.epoch, Some(scope.id)));
            return self.finish_call(scope, Err(local), retirement, frames);
        }
        let unsent_encode = !state.may_have_written()
            && matches!(&failure, Failure::Backend(cause) if matches!(cause.underlying(), WorkerFailure::Encode(_)));
        let failure = failure.correlated(scope.epoch, Some(scope.id));
        let retirement = (!unsent_encode).then(|| match &failure {
            Failure::Backend(_) => failure.clone(),
            _ => retired(scope.epoch, Some(scope.id)),
        });
        self.finish_call(scope, Err(failure), retirement, frames)
    }

    fn finish_observed(
        &mut self,
        scope: ReplyScope,
        retires: bool,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        let call = self.calls.get_mut(&scope).expect("the observed call");
        if let Some(failure) = call.owner.state.latch_failure() {
            return self.fail_call(scope, failure, frames);
        }
        let answer = call.observed.take().expect("a validated reply");
        let retirement = retires.then(|| retired(scope.epoch, Some(scope.id)));
        self.finish_call(scope, Ok(answer), retirement, frames)
    }

    fn finish_call(
        &mut self,
        scope: ReplyScope,
        outcome: Result<Response, Failure>,
        retirement: Option<Failure>,
        frames: &FrameLeases,
    ) -> Option<Retirement> {
        // A worker that answers a panic of Polars works: it is the call that panicked it.
        let panicked = matches!(&outcome, Ok(response) if response.panicked());
        if panicked {
            self.completed_operation = true;
        }
        let mut outcome = if retirement.is_some() {
            frames.retire_failed(scope.epoch);
            outcome.map_err(|failure| failure.after_retirement(scope.epoch))
        } else {
            // The answer to a question of the worker's memory is no work: a replacement that has
            // only answered it has not shown that it can do any.
            if outcome.is_ok() && !self.calls[&scope].is_probe() {
                self.completed_operation = true;
            }
            outcome
        };
        let mut call = self.calls.remove(&scope).expect("the call being completed");
        if retirement.is_none()
            && let Ok(response) = &mut outcome
        {
            self.pure_answers
                .remember(call.question_key.take(), response);
        }
        if let Some(document) = &mut call.document {
            match &outcome {
                Err(failure) => document.fail_children(|| failure.clone().into()),
                Ok(Response::Document(Err(QueryError::Engine(error)))) if retirement.is_some() => {
                    document.fail_children(|| error.duplicate());
                }
                _ => {}
            }
        }
        call.owner
            .complete(outcome, retirement)
            .map(|retirement| Retirement {
                replay: panicked,
                ..retirement
            })
    }
}

/// What a caller receives of a call that was stopped before it opened.
fn stopped_response(call: StoppableCall) -> Response {
    match call {
        StoppableCall::WorkingRows => Response::WorkingRows(Ok(None)),
        StoppableCall::Plan => Response::Document(Ok(None)),
    }
}

impl CallRecord {
    /// The command that asks the call again of another worker, or the call itself when it cannot
    /// be asked again: a document is walked by its caller, turn by turn, and a question of the
    /// worker's memory is its own.
    fn replay(self) -> Result<Command, Self> {
        if self.document.is_some() || self.is_probe() {
            return Err(self);
        }
        let Self {
            owner,
            request,
            _pins: pins,
            ..
        } = self;
        owner.state.reopen();
        Ok(Command {
            demand: Demand::operation(request.operation().clone(), pins),
            state: owner.state,
            reply: owner.reply,
            _permit: owner.permit,
        })
    }

    fn is_probe(&self) -> bool {
        matches!(self.request.operation(), WireOperation::Memory)
    }

    fn reusable(&self) -> Option<StoppableCall> {
        self.request.operation().stoppable_call()
    }

    fn ready_to_finish(&self) -> bool {
        self.observed.is_some()
            && matches!(self.phase, WritePhase::Open | WritePhase::Stopped)
            && self
                .document
                .as_ref()
                .is_none_or(DocumentCall::receipt_cleared)
    }

    fn next_signal(&self) -> Option<CallSignal> {
        let kind = self.reusable()?;
        let wants_stop = self.phase == WritePhase::Open && self.owner.state.stop_requested();
        if wants_stop && kind == StoppableCall::Plan {
            return Some(CallSignal::Stop(kind));
        }
        if self.ready_to_finish() {
            return Some(CallSignal::Settle(kind));
        }
        wants_stop.then_some(CallSignal::Stop(kind))
    }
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

async fn next_actor_event(
    stop: &mut watch::Receiver<bool>,
    activity: &Notify,
    deadline: Option<Instant>,
    idle_at: Option<Instant>,
    transport: impl Future<Output = Event>,
    admission: impl Future<Output = Event>,
) -> Event {
    tokio::select! {
        biased;
        () = stopped(stop) => Event::Shutdown,
        () = activity.notified() => Event::Changed,
        () = wait_until(deadline) => Event::Changed,
        event = transport => event,
        event = admission => event,
        () = wait_until(idle_at) => Event::Idle,
    }
}

async fn read_event(pipes: &mut Pipes) -> Event {
    pipes
        .receive_event()
        .await
        .map_or(Event::Changed, Event::Read)
}

async fn transport_event(pipes: &mut Pipes, write: Option<&mut PendingWrite>) -> Event {
    let Some(write) = write.filter(|_| !pipes.stdout_closed()) else {
        return read_event(pipes).await;
    };
    if matches!(write.role, WriteRole::Signal(_, CallSignal::Settle(_))) {
        tokio::select! {
            biased;
            receipt = &mut write.receipt => Event::Written(receipt),
            event = read_event(pipes) => event,
        }
    } else {
        tokio::select! {
            biased;
            event = read_event(pipes) => event,
            receipt = &mut write.receipt => Event::Written(receipt),
        }
    }
}

#[derive(Clone, Copy)]
enum GraceKind {
    StreamedWrite {
        attempt: ReplyScope,
        stream: StreamId,
    },
    Stop,
}

impl GraceKind {
    fn matches_expiry(self, scope: ReplyScope, notice: Option<StreamId>) -> bool {
        matches!(self, Self::StreamedWrite { attempt, stream } if attempt == scope && notice == Some(stream))
    }

    fn is_stream_attempt(self, scope: ReplyScope) -> bool {
        matches!(self, Self::StreamedWrite { attempt, .. } if attempt == scope)
    }
}

fn transfer_expiry(incoming: &Incoming) -> Option<StreamId> {
    match incoming {
        Incoming::Control(control) => match control.body() {
            ControlBody::TransferExpired { stream } => Some(*stream),
            _ => None,
        },
        _ => None,
    }
}

struct TerminalGrace {
    scope: ReplyScope,
    kind: GraceKind,
    deadline: Instant,
    failure: Failure,
}

impl TerminalGrace {
    fn new(scope: ReplyScope, kind: GraceKind, failure: Failure) -> Self {
        Self {
            scope,
            kind,
            deadline: Instant::now() + TERMINAL_REPLY_GRACE,
            failure,
        }
    }
}

async fn wait_until(deadline: Option<Instant>) {
    if let Some(deadline) = deadline {
        tokio::time::sleep_until(deadline).await;
    } else {
        pending().await
    }
}

fn decode_call_reply(
    incoming: Incoming,
    request: &PreparedRequest,
    state: &CallState,
    frames: &Arc<FrameLeases>,
    last_frame_token: &mut u64,
    question_key: Option<&QuestionKey>,
) -> Result<(Response, bool), Failure> {
    validate_request_reply(&incoming, request, state)?;
    let control = match incoming {
        Incoming::Control(control) => control,
        Incoming::Block { block, .. } => {
            return Ok((Response::Block(Ok(block.into_model())), false));
        }
    };
    let ControlBody::Reply(reply) = control.into_body() else {
        return Err(WorkerFailure::Protocol(ProtocolViolation::NotAReply).into());
    };
    match reply {
        WireReply::Ask(answer) => {
            let captured = question_key.and_then(|key| key.capture(&answer));
            let (answer, retire) = Answer::decode(answer).map_err(WorkerFailure::Model)?;
            let reply = QuestionReply::new(answer, captured);
            Ok((Response::Question(Box::new(reply)), retire))
        }
        reply => frames
            .decode_reply(reply, request.scope().epoch, last_frame_token)
            .map_err(Into::into),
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
                return Err(WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply).into());
            }
            if let ControlBody::Reply(reply) = control.body() {
                reply
                    .validate_for(request.operation())
                    .map_err(WorkerFailure::Model)?;
                return Ok(());
            }
            check_response_role(reply, request, state)
        }
        Incoming::Block { epoch, id, .. }
            if (*epoch, *id) == (scope.epoch, scope.id)
                && matches!(request.operation(), WireOperation::Block { .. }) =>
        {
            Ok(())
        }
        Incoming::Block { .. } => {
            Err(WorkerFailure::Protocol(ProtocolViolation::BlockReplyForOtherRequest).into())
        }
    }
}

fn check_response_role(
    reply: &Incoming,
    request: &PreparedRequest,
    state: &CallState,
) -> Result<(), Failure> {
    let Incoming::Control(control) = reply else {
        return Ok(());
    };
    match control.body() {
        ControlBody::TransferExpired { stream } => {
            if request.active_outgoing_stream(state.sent_stream())? != Some(*stream) {
                return Err(
                    WorkerFailure::Protocol(ProtocolViolation::ExpiryForUnwrittenStream).into(),
                );
            }
            Err(Failure::Deadline)
        }
        ControlBody::Reply(_) => Ok(()),
        _ => Err(WorkerFailure::Protocol(ProtocolViolation::NotAReply).into()),
    }
}

async fn negotiate(
    pipes: &mut Pipes,
    launch: &WorkerLaunch,
    epoch: Epoch,
    required_capabilities: &[Capability],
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
        return Err(WorkerFailure::Protocol(ProtocolViolation::NotWelcome).into());
    };
    if control.epoch() != epoch || control.request_id().is_some() {
        return Err(WorkerFailure::Protocol(ProtocolViolation::WelcomeForOtherEpoch).into());
    }
    let ControlBody::Welcome(welcome) = control.into_body() else {
        return Err(WorkerFailure::Protocol(ProtocolViolation::NotWelcome).into());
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
    for required in std::iter::once(&Capability::Questions).chain(required_capabilities) {
        if !welcome.capabilities.contains(required) {
            return Err(WorkerFailure::unavailable(*required).into());
        }
    }
    Ok(welcome)
}

#[cfg(test)]
mod tests {
    use std::future::ready;

    use super::*;
    use crate::reply::reply_channel;

    const TEST_BUDGET: Duration = Duration::from_secs(30);

    #[test]
    fn hosted_child_grace_requires_the_child_attempt_and_stream() {
        let epoch = Epoch::new(7).unwrap();
        let parent = ReplyScope {
            epoch,
            id: RequestId::new(3).unwrap(),
        };
        let child = ReplyScope {
            epoch,
            id: RequestId::new(5).unwrap(),
        };
        let stream = StreamId::new(5).unwrap();
        let grace = TerminalGrace::new(
            parent,
            GraceKind::StreamedWrite {
                attempt: child,
                stream,
            },
            WorkerFailure::Unexpected("controlled writer fault").into(),
        );

        assert_eq!(grace.scope, parent);
        assert!(!grace.kind.matches_expiry(parent, Some(stream)));
        assert!(!grace.kind.matches_expiry(child, StreamId::new(4)));
        assert!(grace.kind.matches_expiry(child, Some(stream)));
    }

    #[test]
    fn an_early_child_result_requires_its_exact_opening_receipt() {
        let epoch = Epoch::new(7).unwrap();
        let child = ReplyScope {
            epoch,
            id: RequestId::new(9).unwrap(),
        };
        let parent = WireDocumentTurn {
            request: RequestId::new(8).unwrap(),
            ordinal: 1,
        };
        let sibling_turn = WireDocumentTurn {
            ordinal: 0,
            ..parent
        };
        let stream = StreamId::new(9);
        let mut progress = ChildProgress::default();
        let schema = dageist_engine_contract::Schema::try_from_fields(vec![]).unwrap();
        progress.observed = Some(Response::Schema(Ok(schema.clone())));

        assert!(progress.take_ready().is_none());
        assert!(
            progress
                .acknowledge(child, parent, stream, WriteReceipt::Open(child))
                .is_err()
        );
        assert!(
            progress
                .acknowledge(
                    child,
                    parent,
                    stream,
                    WriteReceipt::OpenChild(child, sibling_turn, stream)
                )
                .is_err()
        );
        assert!(
            progress
                .acknowledge(
                    child,
                    parent,
                    stream,
                    WriteReceipt::OpenChild(child, parent, None)
                )
                .is_err()
        );
        assert!(
            progress
                .acknowledge(
                    child,
                    parent,
                    stream,
                    WriteReceipt::OpenChild(child, parent, StreamId::new(2))
                )
                .is_err()
        );
        assert!(progress.take_ready().is_none());
        progress
            .acknowledge(
                child,
                parent,
                stream,
                WriteReceipt::OpenChild(child, parent, stream),
            )
            .unwrap();
        assert!(
            matches!(progress.take_ready(), Some(Response::Schema(Ok(result))) if result == schema)
        );
        assert!(progress.take_ready().is_none());
    }

    #[test]
    fn an_earlier_decide_receipt_cannot_unlock_the_pending_document_result() {
        let (walks, _walk) = reply_channel();
        let (_action, actions) = std::sync::mpsc::sync_channel(1);
        let mut document = DocumentCall::new(DocumentPort { walks, actions });
        let scope = ReplyScope {
            epoch: Epoch::new(1).unwrap(),
            id: RequestId::new(2).unwrap(),
        };
        let stream = StreamId::new(3);
        let claim = Arc::new(DecisionClaim::default());
        document.deciding = Some(PendingDecision {
            ordinal: 2,
            claim: Arc::clone(&claim),
        });
        assert!(
            document
                .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, stream))
                .is_err()
        );
        claim.commit(stream).unwrap();
        assert!(
            document
                .acknowledge(scope, 1, WriteReceipt::Decide(scope, 1, stream))
                .is_err()
        );
        assert!(
            document
                .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, None))
                .is_err()
        );
        assert!(
            document
                .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, StreamId::new(4)))
                .is_err()
        );
        assert!(!document.receipt_cleared());
        document
            .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, stream))
            .unwrap();
        assert!(document.receipt_cleared());
    }

    #[test]
    fn retirement_snapshot_discards_only_the_observed_queued_calls() {
        let (inbox_tx, mut inbox) = mpsc::channel(CALL_CAPACITY);
        let capacity = Arc::new(tokio::sync::Semaphore::new(CALL_CAPACITY));
        let enqueue = || {
            let state = Arc::new(CallState::new(std::time::Instant::now() + TEST_BUDGET));
            let (reply, response) = reply_channel();
            inbox_tx
                .try_send(Command {
                    demand: Demand::operation(crate::questions::any_question(), Vec::new()),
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
        for pop_ready in [false, true] {
            assert_retirement_cohort_credits(pop_ready);
        }
    }

    fn assert_retirement_cohort_credits(pop_ready: bool) {
        let (inbox_tx, mut inbox) = mpsc::channel(CALL_CAPACITY);
        let capacity = Arc::new(tokio::sync::Semaphore::new(CALL_CAPACITY));
        let deadline = std::time::Instant::now() + TEST_BUDGET;
        let (reply, trigger_reply) = reply_channel();
        let trigger = CallOwner {
            state: Arc::new(CallState::new(deadline)),
            reply,
            permit: Arc::clone(&capacity).try_acquire_owned().unwrap(),
        };
        trigger.state.claim(None).unwrap();

        let cohort = (1..CALL_CAPACITY)
            .map(|_| {
                let (reply, response) = reply_channel();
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
        let mut retirement = trigger
            .complete(Err(Failure::Deadline), Some(cause))
            .unwrap();
        if pop_ready {
            retirement.popped_ready = Some(inbox.try_recv().unwrap());
        }
        assert!(matches!(
            trigger_reply.try_recv(),
            Ok(Err(Failure::Deadline))
        ));
        assert!(Arc::clone(&capacity).try_acquire_owned().is_err());

        let waiting_failure = retired(epoch, None);
        retire_waiting(
            None,
            &mut inbox,
            &FrameLeases::new(),
            &waiting_failure,
            &waiting_failure,
            retirement.popped_ready.as_ref(),
            None,
        );
        assert!(inbox.is_empty());
        for reply in cohort {
            assert!(matches!(
                reply.try_recv(),
                Ok(Err(Failure::Backend(cause))) if cause.correlation() == Some((epoch, None))
                    && matches!(cause.underlying(), WorkerFailure::GenerationRetired)
            ));
        }
        let held = 1 + usize::from(pop_ready);
        assert_eq!(capacity.available_permits(), CALL_CAPACITY - held);
        drop(retirement);
        assert_eq!(capacity.available_permits(), CALL_CAPACITY);
    }

    #[test]
    fn idle_cutoff_requires_a_continuous_minute() {
        let frames = FrameLeases::new();
        let epoch = Epoch::new(1).unwrap();
        frames.publish(epoch);
        let activity = frames.idle_activity(epoch);
        assert!(activity.is_some());
        let start = Instant::now();
        let mut idle = IdleCutoff::default();
        let first = start + Duration::from_secs(60);
        assert_eq!(idle.observe(start, activity), Some(first));
        assert!(idle.reached(first - Duration::from_millis(1)).is_none());
        assert_eq!(idle.reached(first), activity);

        assert_eq!(idle.observe(first, None), None);
        assert!(idle.reached(first).is_none());
        let later = first + Duration::from_secs(1);
        let cutoff = later + Duration::from_secs(60);
        assert_eq!(idle.observe(later, activity), Some(cutoff));
        assert_eq!(
            idle.observe(first + Duration::from_secs(10), activity),
            Some(cutoff)
        );
        assert!(idle.reached(cutoff - Duration::from_millis(1)).is_none());
        assert_eq!(idle.reached(cutoff), activity);
    }

    #[test]
    fn idle_cutoff_starts_over_after_activity_between_observations() {
        use std::num::NonZeroU64;

        use dageist_engine_contract::wire::{HandleKind, WireResult};

        let frames = Arc::new(FrameLeases::new());
        let epoch = Epoch::new(1).unwrap();
        frames.publish(epoch);
        let start = Instant::now();
        let expired = start + WORKER_IDLE_BUDGET;
        let mut idle = IdleCutoff::default();
        assert_eq!(
            idle.observe(start, frames.idle_activity(epoch)),
            Some(expired)
        );

        let handle = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
        let (received, _) = frames
            .decode_reply(WireReply::Scan(WireResult::Value(handle)), epoch, &mut 0)
            .unwrap();
        drop(received);
        assert_eq!(frames.take_releases(epoch), [handle]);

        assert!(!frames.retire_if_idle(epoch, idle.reached(expired).unwrap()));
        let postpone_to = expired + WORKER_IDLE_BUDGET;
        assert_eq!(
            idle.observe(expired, frames.idle_activity(epoch)),
            Some(postpone_to)
        );
        assert!(
            idle.reached(postpone_to - Duration::from_nanos(1))
                .is_none()
        );
        assert!(frames.retire_if_idle(epoch, idle.reached(postpone_to).unwrap()));
    }

    #[tokio::test]
    async fn expired_idle_cutoff_waits_for_admission_and_observed_transport() {
        let (_stop, mut receiver) = watch::channel(false);
        let activity = Notify::new();
        let expired = Some(Instant::now() - Duration::from_secs(1));
        let capacity = Arc::new(tokio::sync::Semaphore::new(1));
        let (reply, _result) = reply_channel();
        let command = Command {
            demand: Demand::Ready,
            state: Arc::new(CallState::new(std::time::Instant::now() + TEST_BUDGET)),
            reply,
            _permit: capacity.try_acquire_owned().unwrap(),
        };
        let event = next_actor_event(
            &mut receiver,
            &activity,
            None,
            expired,
            pending(),
            ready(Event::Command(Some(command))),
        )
        .await;
        assert!(matches!(event, Event::Command(Some(_))));

        let event = next_actor_event(
            &mut receiver,
            &activity,
            None,
            expired,
            ready(Event::Read(Err(WorkerFailure::Exited {
                status: None,
                stderr: Vec::new(),
            }))),
            pending(),
        )
        .await;
        assert!(matches!(
            event,
            Event::Read(Err(WorkerFailure::Exited { .. }))
        ));

        let event = tokio::time::timeout(
            Duration::from_secs(2),
            next_actor_event(
                &mut receiver,
                &activity,
                None,
                expired,
                pending(),
                pending(),
            ),
        )
        .await;
        assert!(
            matches!(event, Ok(Event::Idle)),
            "an elapsed idle cutoff must be selected once transport and the inbox are quiet"
        );
    }

    #[tokio::test]
    async fn stalled_release_observes_supervisor_shutdown() {
        let (stop, mut receiver) = watch::channel(false);
        let activity = Notify::new();
        let release = next_actor_event(&mut receiver, &activity, None, None, pending(), pending());
        let shutdown = async { stop.send_replace(true) };
        let (result, _) = tokio::join!(release, shutdown);
        assert!(matches!(result, Event::Shutdown));
    }

    #[tokio::test]
    async fn stalled_release_observes_eof_and_its_own_budget() {
        let (_stop, mut receiver) = watch::channel(false);
        let activity = Notify::new();
        let eof = Event::Read(Err(WorkerFailure::Exited {
            status: None,
            stderr: Vec::new(),
        }));
        let event = next_actor_event(
            &mut receiver,
            &activity,
            Some(Instant::now() + TEST_BUDGET),
            None,
            ready(eof),
            pending(),
        )
        .await;
        assert!(matches!(
            event,
            Event::Read(Err(WorkerFailure::Exited { .. }))
        ));

        let event = next_actor_event(
            &mut receiver,
            &activity,
            Some(Instant::now()),
            None,
            pending(),
            pending(),
        )
        .await;
        assert!(matches!(event, Event::Changed));
    }

    /// A launch whose worker ends at once, and writes a line for each time it was started.
    fn failing_launch(root: &std::path::Path) -> WorkerLaunch {
        WorkerLaunch {
            executable: "/bin/sh".into(),
            arguments: vec![
                "-c".into(),
                format!(
                    "echo started >> '{}'; exit 1",
                    root.join("starts").display()
                )
                .into(),
            ],
            spill_root: root.join("spill"),
            environment: Vec::new(),
            compatibility: dageist_engine_contract::wire::CompatibilityDigest::from_bytes([0; 32]),
            time_zone_policy: dageist_engine_contract::TimeZonePolicy::Validate,
        }
    }

    #[test]
    fn a_question_of_the_memory_with_no_worker_and_a_failure_latched_starts_none() {
        use dageist_engine_contract::RequestContext;

        let root =
            std::env::temp_dir().join(format!("dageist-client-probe-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let client = crate::EngineClient::new(failing_launch(&root)).unwrap();
        let context = || RequestContext::new(std::time::Instant::now() + Duration::from_secs(5));
        // The first start fails, which is latched until a retry.
        assert!(client.readiness(&context()).is_err());
        assert_eq!(
            std::fs::read_to_string(root.join("starts"))
                .unwrap()
                .lines()
                .count(),
            1
        );

        let started = std::time::Instant::now();
        // The actor has no worker to ask, and answers at once without starting one.
        assert!(crate::request::probe(&client, &context()).is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
        // Its slot is free again.
        assert!(crate::request::probe(&client, &context()).is_none());
        assert_eq!(
            std::fs::read_to_string(root.join("starts"))
                .unwrap()
                .lines()
                .count(),
            1
        );
        client.shutdown().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }
}
