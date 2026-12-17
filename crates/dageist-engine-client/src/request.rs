use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{Epoch, StreamId, WireOperation};
use dageist_engine_contract::{
    Block, CancelHook, CancellationObserver, ColumnDescription, ConnectedColumn, DocumentExecution,
    EngineError, EngineMemory, Frame, InputDescription, InputError, OperationResult, ParquetTable,
    Preview, RequestContext, Scalar, Schema, Table, TableMetadata, WorkingRows,
};
use tokio::sync::{Notify, OwnedSemaphorePermit};

use crate::document::DocumentPort;
use crate::failure::{Failure, WorkerFailure};
use crate::frames::TableRecovery;
use crate::pure_answers::QuestionReply;
use crate::questions::engine_error;
use crate::reply::{Reply, reply_channel};
use crate::{EngineClient, WorkerReadiness};

pub(crate) const CALL_CAPACITY: usize = dageist_engine_contract::wire::MAX_OUTSTANDING_REQUESTS;
/// How many questions of the worker's memory may be open at once, beside the calls.
pub(crate) const PROBE_CAPACITY: usize = 1;
/// How often a caller looks again at what it cannot be woken by: a stop predicate, which is an
/// opaque function of the caller.
pub(crate) const CONTEXT_POLL: Duration = Duration::from_millis(5);
const SENDING: u8 = 1;
const CANCELLED: u8 = 2;
const EXPIRED: u8 = 4;
const STOP_REQUESTED: u8 = 8;
const STOP_CLOSED: u8 = 16;
const CLAIMING: u8 = 32;

pub(crate) enum Demand {
    Ready,
    Retry {
        attempt: Arc<()>,
        cancellation: CancellationObserver,
    },
    Operation(OperationDemand),
}

impl Demand {
    pub(crate) fn retry(attempt: Arc<()>, context: &RequestContext) -> Self {
        Self::Retry {
            attempt,
            cancellation: context.cancellation_observer(),
        }
    }

    pub(crate) fn retry_attempt_is(&self, current: &Arc<()>) -> bool {
        matches!(self, Self::Retry { attempt, .. } if Arc::ptr_eq(attempt, current))
    }

    /// The question of the worker's memory, which is asked only of a worker that is running.
    ///
    /// It is not a call: it has a slot and a channel of its own, so it neither waits behind the
    /// calls nor takes a slot from them. It never starts a worker, is not the work that keeps a
    /// worker from retiring when it has been idle, does not prove a replacement and does not retire
    /// the worker when the caller stops waiting for it.
    pub(crate) fn probe() -> Self {
        Self::operation(WireOperation::Memory, Vec::new())
    }

    pub(crate) fn operation(wire: WireOperation, pins: Vec<InputPin>) -> Self {
        Self::Operation(OperationDemand {
            wire: Box::new(wire),
            pins,
            document: None,
            table_recovery: None,
        })
    }

    pub(crate) fn reopen_table(wire: WireOperation, recovery: TableRecovery) -> Self {
        Self::Operation(OperationDemand {
            wire: Box::new(wire),
            pins: Vec::new(),
            document: None,
            table_recovery: Some(recovery),
        })
    }

    pub(crate) fn document(
        wire: WireOperation,
        pins: Vec<InputPin>,
        document: DocumentPort,
    ) -> Self {
        Self::Operation(OperationDemand {
            wire: Box::new(wire),
            pins,
            document: Some(document),
            table_recovery: None,
        })
    }
}

pub(crate) struct OperationDemand {
    pub(crate) wire: Box<WireOperation>,
    pub(crate) pins: Vec<InputPin>,
    pub(crate) document: Option<DocumentPort>,
    pub(crate) table_recovery: Option<TableRecovery>,
}

/// A neutral handle kept alive by its queued or admitted call.
pub(crate) enum InputPin {
    Frame { _lease: Frame },
    WorkingRows { _lease: WorkingRows },
    ConnectedColumn { _lease: ConnectedColumn },
    Table { _lease: Table },
    ParquetTable { _lease: ParquetTable },
}

pub(crate) enum Response {
    Ready(WorkerReadiness),
    Question(Box<QuestionReply>),
    Frame(OperationResult<Frame>),
    Schema(OperationResult<Schema>),
    Columns(OperationResult<Vec<ColumnDescription>>),
    WorkingRows(OperationResult<Option<WorkingRows>>),
    Document(OperationResult<Option<DocumentExecution>>),
    Preview(OperationResult<Preview>),
    ReadColumn(Result<ConnectedColumn, QueryError<InputError>>),
    ParseParameter(Result<Scalar, QueryError<InputError>>),
    DescribeInputs(Result<Vec<InputDescription>, QueryError<InputError>>),
    GenerateSample(OperationResult<Vec<PathBuf>>),
    LoadKeys(OperationResult<Table>),
    OpenParquet(OperationResult<ParquetTable>),
    TableMetadata(OperationResult<TableMetadata>),
    Block(OperationResult<Block>),
    /// What the worker of the generation says of its memory.
    Memory(Epoch, EngineMemory),
}

impl Response {
    /// Whether the response is the failure of an operation on which Polars panicked.
    pub(crate) fn panicked(&self) -> bool {
        let error = match self {
            Self::Ready(_) | Self::Memory(..) => None,
            Self::Question(reply) => reply.answer.engine_error(),
            Self::Frame(outcome) => engine_error(outcome),
            Self::Schema(outcome) => engine_error(outcome),
            Self::Columns(outcome) => engine_error(outcome),
            Self::WorkingRows(outcome) => engine_error(outcome),
            Self::Document(outcome) => engine_error(outcome),
            Self::Preview(outcome) => engine_error(outcome),
            Self::ReadColumn(outcome) => engine_error(outcome),
            Self::ParseParameter(outcome) => engine_error(outcome),
            Self::DescribeInputs(outcome) => engine_error(outcome),
            Self::GenerateSample(outcome) => engine_error(outcome),
            Self::LoadKeys(outcome) => engine_error(outcome),
            Self::OpenParquet(outcome) => engine_error(outcome),
            Self::TableMetadata(outcome) => engine_error(outcome),
            Self::Block(outcome) => engine_error(outcome),
        };
        error.is_some_and(EngineError::is_panicked)
    }
}

pub(crate) struct Command {
    pub(crate) demand: Demand,
    pub(crate) state: Arc<CallState>,
    pub(crate) reply: Reply<Result<Response, Failure>>,
    pub(crate) _permit: OwnedSemaphorePermit,
}

impl Command {
    pub(crate) fn admission_failure(&self) -> Option<Failure> {
        if matches!(&self.demand, Demand::Retry { cancellation, .. } if cancellation.is_cancelled())
        {
            return Some(Failure::Cancelled);
        }
        self.state.latch_failure()
    }
}

pub(crate) enum WriteClaim {
    Started,
    Stopped,
}

pub(crate) struct CallState {
    deadline: Instant,
    phase: AtomicU8,
    sent_stream: AtomicU64,
    /// The actor of the worker generation that holds the call, which the call wakes.
    activity: Mutex<Option<Arc<Notify>>>,
    cancellation: Option<CancellationObserver>,
    /// How many times the caller has parked, which the tests of a wait read.
    #[cfg(test)]
    parks: AtomicU64,
}

impl CallState {
    pub(crate) fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            phase: AtomicU8::new(0),
            sent_stream: AtomicU64::new(0),
            activity: Mutex::new(None),
            cancellation: None,
            #[cfg(test)]
            parks: AtomicU64::new(0),
        }
    }

    pub(crate) fn document(deadline: Instant, cancellation: CancellationObserver) -> Self {
        Self {
            cancellation: Some(cancellation),
            ..Self::new(deadline)
        }
    }

    pub(crate) fn document_child(&self) -> Self {
        Self {
            cancellation: self.cancellation.clone(),
            ..Self::new(self.deadline)
        }
    }

    pub(crate) fn observe_cancellation(&self) {
        if self
            .cancellation
            .as_ref()
            .is_some_and(CancellationObserver::is_cancelled)
        {
            self.stop(CANCELLED);
        }
    }

    fn stop(&self, reason: u8) {
        let previous = self.phase.fetch_or(reason, Ordering::AcqRel);
        if previous & reason == 0 {
            self.wake_actor();
        }
    }

    /// Gives the call to the generation of the worker that admits it, which is another than the
    /// last when the call is asked again.
    pub(crate) fn attach(&self, activity: &Arc<Notify>) {
        *self
            .activity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(activity));
    }

    /// Makes the call as it was before it was written, for the worker that replaces the one it was
    /// written to and asks it again. What the caller cancelled or let expire stays so.
    pub(crate) fn reopen(&self) {
        self.phase
            .fetch_and(!(SENDING | CLAIMING), Ordering::AcqRel);
        self.sent_stream.store(0, Ordering::Release);
    }

    pub(crate) fn wake_actor(&self) {
        let activity = self
            .activity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(activity) = activity {
            activity.notify_one();
        }
    }

    pub(crate) fn deadline(&self) -> Instant {
        self.deadline
    }

    // Publish expiry before the actor decides whether a first write won the race.
    pub(crate) fn latch_failure(&self) -> Option<Failure> {
        self.observe_cancellation();
        let failure = self.failure()?;
        if matches!(failure, Failure::Deadline) {
            self.stop(EXPIRED);
        }
        self.failure()
    }

    pub(crate) fn failure(&self) -> Option<Failure> {
        let phase = self.phase.load(Ordering::Acquire);
        if phase & CANCELLED != 0 {
            return Some(Failure::Cancelled);
        }
        if phase & EXPIRED != 0 || Instant::now() >= self.deadline {
            return Some(Failure::Deadline);
        }
        None
    }

    pub(crate) fn may_have_written(&self) -> bool {
        self.phase.load(Ordering::Acquire) & SENDING != 0
    }

    pub(crate) fn claim(&self, stream: Option<StreamId>) -> Result<WriteClaim, Failure> {
        if self.remaining_ms() == 0 {
            self.stop(EXPIRED);
        }
        let first_phase = if self.cancellation.is_some() {
            CLAIMING
        } else {
            SENDING
        };
        if self
            .phase
            .compare_exchange(0, first_phase, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return self.refused_claim();
        }
        if first_phase == CLAIMING {
            return self.commit_document_claim(stream);
        }
        Ok(self.record_stream(stream))
    }

    fn commit_document_claim(&self, stream: Option<StreamId>) -> Result<WriteClaim, Failure> {
        // The original signal is sampled under an exclusive writer reservation.
        // Until commit, neither the actor nor the caller sees a sent request.
        let _ = self.latch_failure();
        if self
            .phase
            .compare_exchange(CLAIMING, SENDING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.phase.fetch_and(!CLAIMING, Ordering::AcqRel);
            return self.refused_claim();
        }
        Ok(self.record_stream(stream))
    }

    fn refused_claim(&self) -> Result<WriteClaim, Failure> {
        if let Some(failure) = self.failure() {
            return Err(failure);
        }
        if self.stopped_before_write() {
            return Ok(WriteClaim::Stopped);
        }
        Err(WorkerFailure::Unexpected("unsent engine call").into())
    }

    fn record_stream(&self, stream: Option<StreamId>) -> WriteClaim {
        if let Some(stream) = stream {
            self.sent_stream.store(stream.get(), Ordering::Release);
        }
        WriteClaim::Started
    }

    pub(crate) fn stopped_before_write(&self) -> bool {
        self.phase.load(Ordering::Acquire) & (STOP_REQUESTED | SENDING) == STOP_REQUESTED
    }

    pub(crate) fn stop_requested(&self) -> bool {
        self.phase.load(Ordering::Acquire) & STOP_REQUESTED != 0
    }

    pub(crate) fn close_stop(&self) {
        self.phase.fetch_or(STOP_CLOSED, Ordering::AcqRel);
    }

    pub(crate) fn observe_caller(
        &self,
        context: &RequestContext,
        stop: Option<&dyn Fn() -> bool>,
    ) -> Result<(), Failure> {
        self.check_caller(context)?;
        if self.phase.load(Ordering::Acquire) & (STOP_REQUESTED | STOP_CLOSED) == 0
            && let Some(stop) = stop
        {
            let requested = stop();
            self.check_caller(context)?;
            if requested
                && self
                    .phase
                    .try_update(Ordering::AcqRel, Ordering::Acquire, |phase| {
                        (phase & STOP_CLOSED == 0).then_some(phase | STOP_REQUESTED)
                    })
                    .is_ok()
            {
                self.wake_actor();
            }
        }
        Ok(())
    }

    pub(crate) fn sent_stream(&self) -> Option<StreamId> {
        StreamId::new(self.sent_stream.load(Ordering::Acquire))
    }

    pub(crate) fn remaining_ms(&self) -> u64 {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        u64::try_from(remaining.as_millis()).unwrap_or(u64::MAX)
    }

    /// Parks the calling thread until something wakes it or the deadline arrives.
    ///
    /// An answer, the end of a channel and the cancellation of the request wake it, so a caller
    /// that has nothing opaque to look at sleeps to its deadline. `polling` is for the caller
    /// that does, a stop predicate, and looks again after [`CONTEXT_POLL`].
    pub(crate) fn wait(&self, polling: bool) {
        #[cfg(test)]
        self.parks.fetch_add(1, Ordering::Relaxed);
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        thread::park_timeout(if polling {
            CONTEXT_POLL.min(remaining)
        } else {
            remaining
        });
    }

    pub(crate) fn check_caller(&self, context: &RequestContext) -> Result<(), Failure> {
        if context.is_cancelled() {
            self.stop(CANCELLED);
        }
        self.latch_failure().map_or(Ok(()), Err)
    }
}

pub(crate) fn call(
    client: &EngineClient,
    context: &RequestContext,
    demand: impl FnOnce() -> Result<Demand, EngineError>,
) -> Result<Response, EngineError> {
    call_impl(client, context, None, demand)
}

pub(crate) fn call_with_stop(
    client: &EngineClient,
    context: &RequestContext,
    stop: &dyn Fn() -> bool,
    demand: impl FnOnce() -> Result<Demand, EngineError>,
) -> Result<Response, EngineError> {
    call_impl(client, context, Some(stop), demand)
}

fn call_impl(
    client: &EngineClient,
    context: &RequestContext,
    stop: Option<&dyn Fn() -> bool>,
    demand: impl FnOnce() -> Result<Demand, EngineError>,
) -> Result<Response, EngineError> {
    // The caller chose the deadline; the client has none of its own to fall back on.
    let state = Arc::new(CallState::new(context.deadline()));
    let _wake = wake_on_cancel(context);
    let Some(permit) = acquire(client, context, &state, stop)? else {
        return no_work(&state, context);
    };
    let demand = demand()?;
    state.observe_caller(context, stop)?;
    if state.stopped_before_write() {
        return no_work(&state, context);
    }
    let response = enqueue(client, &state, demand, permit)?;
    loop {
        state.observe_caller(context, stop)?;
        if state.stopped_before_write() {
            return no_work(&state, context);
        }
        match response.try_recv() {
            Ok(result) => {
                state.check_caller(context)?;
                return Ok(result?);
            }
            Err(TryRecvError::Empty) => state.wait(stop.is_some()),
            Err(TryRecvError::Disconnected) => return Err(WorkerFailure::Shutdown.into()),
        }
    }
}

/// Wakes the calling thread when the request is cancelled, while the guard is held.
pub(crate) fn wake_on_cancel(context: &RequestContext) -> CancelHook {
    let waiter = thread::current();
    context
        .cancellation_observer()
        .on_cancel(move || waiter.unpark())
}

/// Asks the running worker how much memory it counts as its own, and gives the generation that
/// answered, or `None` when the caller stopped waiting, the worker is not running or a question
/// of its memory is still open.
///
/// It takes the one slot of the question and does not wait for it, so it never queues behind the
/// calls and a worker that does not answer is asked no second time. The client ends the question
/// at the caller's deadline or on its cancellation, and keeps the slot until the worker answers
/// or its generation ends.
pub(crate) fn probe(
    client: &EngineClient,
    context: &RequestContext,
) -> Option<(Epoch, EngineMemory)> {
    if *client.shutdown.borrow() {
        return None;
    }
    let permit = Arc::clone(&client.probe_slot).try_acquire_owned().ok()?;
    let state = Arc::new(CallState::new(context.deadline()));
    let _wake = wake_on_cancel(context);
    let (reply, response) = reply_channel();
    client
        .probes
        .try_send(Command {
            demand: Demand::probe(),
            state: Arc::clone(&state),
            reply,
            _permit: permit,
        })
        .ok()?;
    loop {
        state.check_caller(context).ok()?;
        match response.try_recv() {
            Ok(Ok(Response::Memory(epoch, memory))) => return Some((epoch, memory)),
            Ok(_) | Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => state.wait(false),
        }
    }
}

pub(crate) fn enqueue(
    client: &EngineClient,
    state: &Arc<CallState>,
    demand: Demand,
    permit: OwnedSemaphorePermit,
) -> Result<Receiver<Result<Response, Failure>>, Failure> {
    let (reply, response) = reply_channel();
    client
        .commands
        .try_send(Command {
            demand,
            state: Arc::clone(state),
            reply,
            _permit: permit,
        })
        .map_err(|error| match error {
            tokio::sync::mpsc::error::TrySendError::Closed(_) => WorkerFailure::Shutdown,
            tokio::sync::mpsc::error::TrySendError::Full(_) => {
                WorkerFailure::Unexpected("available worker request queue slot")
            }
        })?;
    Ok(response)
}

fn no_work(state: &CallState, context: &RequestContext) -> Result<Response, EngineError> {
    state.check_caller(context)?;
    Ok(Response::WorkingRows(Ok(None)))
}

/// A waker that unparks the thread which waits on a future.
struct ThreadWaker(thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// Takes one of the slots for calls, waiting for one to be freed.
///
/// The wait is for the semaphore's own wake: the thread parks, the semaphore unparks it when a
/// permit is released or when the client closes the semaphore at its shutdown, the request's
/// cancellation hook unparks it, and the deadline ends the park. Only a stop predicate, which is
/// an opaque function of the caller, makes it look again after [`CONTEXT_POLL`].
pub(crate) fn acquire(
    client: &EngineClient,
    context: &RequestContext,
    state: &CallState,
    stop: Option<&dyn Fn() -> bool>,
) -> Result<Option<OwnedSemaphorePermit>, EngineError> {
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut wake = Context::from_waker(&waker);
    let mut slot = Box::pin(Arc::clone(&client.capacity).acquire_owned());
    loop {
        state.observe_caller(context, stop)?;
        if *client.shutdown.borrow() {
            return Err(WorkerFailure::Shutdown.into());
        }
        if state.stopped_before_write() {
            return Ok(None);
        }
        if let Poll::Ready(permit) = slot.as_mut().poll(&mut wake) {
            // The semaphore is closed only when the client shuts down.
            return permit.map(Some).map_err(|_| WorkerFailure::Shutdown.into());
        }
        state.wait(stop.is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_BUDGET: Duration = Duration::from_secs(30);

    /// The longest a test waits for a wake that has to come; the deadlines in these tests are far
    /// beyond it, so a caller that is not woken fails them instead of hanging.
    const WAKE_BOUND: Duration = Duration::from_secs(20);

    #[test]
    fn cancelling_a_request_wakes_a_caller_that_is_waiting_for_its_deadline() {
        let request = RequestContext::within(Duration::from_secs(600));
        let state = CallState::new(request.deadline());
        let _wake = wake_on_cancel(&request);
        let started = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(30));
                request.cancel();
            });
            while !request.is_cancelled() {
                assert!(
                    started.elapsed() < WAKE_BOUND,
                    "the caller was not woken by the cancellation"
                );
                state.wait(false);
            }
        });
        assert!(matches!(
            state.check_caller(&request),
            Err(Failure::Cancelled)
        ));
    }

    #[test]
    fn cancellation_after_reservation_prevents_sent_disposition_and_stream_authority() {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let parent = CallState::document(
            Instant::now() + TEST_BUDGET,
            request.cancellation_observer(),
        );
        let child = parent.document_child();
        let stream = StreamId::new(3);
        for state in [&parent, &child] {
            assert!(
                state
                    .phase
                    .compare_exchange(0, CLAIMING, Ordering::AcqRel, Ordering::Acquire,)
                    .is_ok()
            );
            assert!(!state.may_have_written());
        }

        request.cancel();
        for state in [&parent, &child] {
            assert!(matches!(
                state.commit_document_claim(stream),
                Err(Failure::Cancelled)
            ));
            assert_eq!(state.phase.load(Ordering::Acquire), CANCELLED);
            assert!(!state.may_have_written());
            assert_eq!(state.sent_stream(), None);
        }
    }

    #[test]
    fn reserved_opening_preserves_an_already_latched_expiry() {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let state = CallState::document(
            Instant::now() + TEST_BUDGET,
            request.cancellation_observer(),
        );
        state.phase.store(CLAIMING, Ordering::Release);
        state.stop(EXPIRED);

        assert!(matches!(
            state.commit_document_claim(StreamId::new(4)),
            Err(Failure::Deadline)
        ));
        assert_eq!(state.phase.load(Ordering::Acquire), EXPIRED);
        assert!(!state.may_have_written());
        assert_eq!(state.sent_stream(), None);
    }

    #[test]
    fn cancellation_after_document_claim_preserves_sent_disposition_and_stream_authority() {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let state = CallState::document(
            Instant::now() + TEST_BUDGET,
            request.cancellation_observer(),
        );
        let stream = StreamId::new(5);
        assert!(matches!(state.claim(stream), Ok(WriteClaim::Started)));
        request.cancel();
        assert!(matches!(state.latch_failure(), Some(Failure::Cancelled)));
        assert!(state.may_have_written());
        assert_eq!(state.sent_stream(), stream);
    }

    #[tokio::test]
    async fn elapsed_claimed_caller_notifies_the_actor_before_returning() {
        let mut state = CallState::new(Instant::now() + Duration::from_secs(30));
        let activity = Arc::new(tokio::sync::Notify::new());
        state.attach(&activity);
        assert!(matches!(state.claim(None), Ok(WriteClaim::Started)));
        assert!(state.may_have_written());

        // Only this fixture owns the state. Model the deadline advancing after the
        // claim without sleeping or requiring the runtime timer to be ready.
        state.deadline = Instant::now();
        let request = RequestContext::new(state.deadline);
        assert!(matches!(
            state.check_caller(&request),
            Err(Failure::Deadline)
        ));
        assert!(state.may_have_written());

        let wake_before_followup_is_ready = tokio::select! {
            biased;
            () = activity.notified() => true,
            () = std::future::ready(()) => false,
        };
        assert!(
            wake_before_followup_is_ready,
            "the actor must learn of the claimed deadline before the caller's follow-up can arrive"
        );
    }

    #[test]
    fn a_delayed_retry_cannot_claim_the_next_attempt() {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let failed = Arc::new(());
        let delayed = Demand::retry(Arc::clone(&failed), &request);
        assert!(delayed.retry_attempt_is(&failed));

        let current = Arc::new(());
        assert!(!delayed.retry_attempt_is(&current));
        let fresh = Demand::retry(Arc::clone(&current), &request);
        assert!(fresh.retry_attempt_is(&current));
    }

    #[test]
    fn a_queued_retry_observes_cancellation_before_admission() {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let state = Arc::new(CallState::new(Instant::now() + TEST_BUDGET));
        let (outbox, mut inbox) = tokio::sync::mpsc::channel(1);
        let (reply, _answer) = reply_channel();
        let permit = Arc::new(tokio::sync::Semaphore::new(1))
            .try_acquire_owned()
            .unwrap();
        assert!(
            outbox
                .try_send(Command {
                    demand: Demand::retry(Arc::new(()), &request),
                    state,
                    reply,
                    _permit: permit,
                })
                .is_ok()
        );

        request.cancel();
        let queued = inbox.try_recv().unwrap();
        assert!(queued.state.failure().is_none(), "the caller did not poll");
        assert!(
            matches!(queued.admission_failure(), Some(Failure::Cancelled)),
            "a queued Retry must observe cancellation before clearing a terminal latch"
        );
    }

    #[test]
    fn a_queued_call_pins_its_frame_after_the_caller_cancels() {
        use std::num::NonZeroU64;
        use std::sync::Mutex;

        use dageist_engine_contract::wire::{Epoch, HandleKind, WireHandle, WireReply, WireResult};
        use tokio::sync::{Semaphore, watch};

        let epoch = Epoch::new(91).unwrap();
        let handle = WireHandle::new(epoch, NonZeroU64::new(1).unwrap(), HandleKind::Frame);
        let frames = Arc::new(crate::frames::FrameLeases::new());
        frames.publish(epoch);
        let (response, _) = frames
            .decode_reply(WireReply::Scan(WireResult::Value(handle)), epoch, &mut 0)
            .unwrap();
        let Response::Frame(Ok(frame)) = response else {
            panic!("expected a frame lease");
        };

        let (commands, mut inbox) = tokio::sync::mpsc::channel(CALL_CAPACITY);
        let (probes, _probe_inbox) = tokio::sync::mpsc::channel(PROBE_CAPACITY);
        let (shutdown, _stop) = watch::channel(false);
        let (_attempt, retry_attempt) = watch::channel(Arc::new(()));
        let client = EngineClient {
            commands,
            probes,
            frames: Arc::clone(&frames),
            capacity: Arc::new(Semaphore::new(CALL_CAPACITY)),
            probe_slot: Arc::new(Semaphore::new(PROBE_CAPACITY)),
            shutdown,
            retry_attempt,
            thread: Mutex::new(None),
            time_zone_policy: dageist_engine_contract::TimeZonePolicy::Validate,
            meter: crate::memory::Meter::new(),
        };
        let request = RequestContext::new(Instant::now() + Duration::from_secs(5));
        let actor = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();

        std::thread::scope(|scope| {
            let (client, request) = (&client, &request);
            let caller = scope.spawn(move || client.schema(request, &frame));
            let queued = actor.block_on(async {
                tokio::time::timeout(Duration::from_secs(5), inbox.recv())
                    .await
                    .expect("schema command reached the actor")
                    .expect("actor received a command")
            });
            assert!(!queued.state.may_have_written());
            request.cancel();
            assert!(matches!(
                caller.join().unwrap(),
                Err(QueryError::Engine(error)) if error.is_cancelled()
            ));

            assert!(
                frames.take_releases(epoch).is_empty(),
                "the queued command released its input before the actor discarded it"
            );
            drop(queued);
            assert_eq!(frames.take_releases(epoch), [handle]);
            assert!(frames.take_releases(epoch).is_empty());
        });
    }

    /// Cancels its request when it is dropped, so that a test that fails while its waiter is parked
    /// does not wait for the waiter's deadline.
    struct CancelOnDrop<'a>(&'a RequestContext);

    impl Drop for CancelOnDrop<'_> {
        fn drop(&mut self) {
            self.0.cancel();
        }
    }

    /// A client whose slots the test holds, with nothing behind it.
    fn client_without_a_worker() -> EngineClient {
        use tokio::sync::{Semaphore, watch};

        let (commands, _inbox) = tokio::sync::mpsc::channel(CALL_CAPACITY);
        let (probes, _probe_inbox) = tokio::sync::mpsc::channel(PROBE_CAPACITY);
        let (shutdown, _stop) = watch::channel(false);
        let (_attempt, retry_attempt) = watch::channel(Arc::new(()));
        EngineClient {
            commands,
            probes,
            frames: Arc::new(crate::frames::FrameLeases::new()),
            capacity: Arc::new(Semaphore::new(CALL_CAPACITY)),
            probe_slot: Arc::new(Semaphore::new(PROBE_CAPACITY)),
            shutdown,
            retry_attempt,
            thread: std::sync::Mutex::new(None),
            time_zone_policy: dageist_engine_contract::TimeZonePolicy::Validate,
            meter: crate::memory::Meter::new(),
        }
    }

    #[test]
    fn a_caller_waiting_for_a_slot_is_woken_when_one_frees_and_does_not_poll() {
        let client = client_without_a_worker();
        let mut held: Vec<_> = (0..CALL_CAPACITY)
            .map(|_| Arc::clone(&client.capacity).try_acquire_owned().unwrap())
            .collect();
        let request = RequestContext::within(Duration::from_secs(600));
        let state = CallState::new(request.deadline());
        let started = Instant::now();
        thread::scope(|scope| {
            let _unwedge = CancelOnDrop(&request);
            let waiter = scope.spawn(|| acquire(&client, &request, &state, None));
            thread::sleep(Duration::from_millis(250));
            // A caller that polled every few milliseconds would have parked dozens of times.
            let parked = state.parks.load(Ordering::Relaxed);
            assert!(parked <= 4, "the caller polled for a slot: {parked} parks");
            drop(held.pop());
            while !waiter.is_finished() {
                assert!(
                    started.elapsed() < WAKE_BOUND,
                    "the caller was not woken by a freed slot"
                );
                thread::sleep(Duration::from_millis(5));
            }
            assert!(matches!(waiter.join().unwrap(), Ok(Some(_))));
        });
    }

    #[test]
    fn a_caller_waiting_for_a_slot_is_woken_by_the_cancellation_and_by_the_shutdown() {
        let client = client_without_a_worker();
        let _held: Vec<_> = (0..CALL_CAPACITY)
            .map(|_| Arc::clone(&client.capacity).try_acquire_owned().unwrap())
            .collect();
        let request = RequestContext::within(Duration::from_secs(600));
        let state = CallState::new(request.deadline());
        let started = Instant::now();
        thread::scope(|scope| {
            let _unwedge = CancelOnDrop(&request);
            let waiter = scope.spawn(|| {
                let _wake = wake_on_cancel(&request);
                acquire(&client, &request, &state, None)
            });
            thread::sleep(Duration::from_millis(100));
            let parked = state.parks.load(Ordering::Relaxed);
            assert!(parked <= 4, "the caller polled for a slot: {parked} parks");
            request.cancel();
            while !waiter.is_finished() {
                assert!(
                    started.elapsed() < WAKE_BOUND,
                    "the cancellation did not wake"
                );
                thread::sleep(Duration::from_millis(5));
            }
            assert!(matches!(waiter.join().unwrap(), Err(error) if error.is_cancelled()));
        });

        let request = RequestContext::within(Duration::from_secs(600));
        let state = CallState::new(request.deadline());
        let started = Instant::now();
        thread::scope(|scope| {
            let _unwedge = CancelOnDrop(&request);
            let waiter = scope.spawn(|| acquire(&client, &request, &state, None));
            thread::sleep(Duration::from_millis(100));
            let parked = state.parks.load(Ordering::Relaxed);
            assert!(parked <= 4, "the caller polled for a slot: {parked} parks");
            client.shutdown.send_replace(true);
            client.capacity.close();
            while !waiter.is_finished() {
                assert!(started.elapsed() < WAKE_BOUND, "the shutdown did not wake");
                thread::sleep(Duration::from_millis(5));
            }
            assert!(waiter.join().unwrap().is_err());
        });
    }

    #[test]
    fn a_terminal_reply_closes_stop_while_the_callback_is_running() {
        let state = CallState::new(Instant::now() + Duration::from_secs(5));
        assert!(matches!(state.claim(None).unwrap(), WriteClaim::Started));
        let context = RequestContext::within(std::time::Duration::from_secs(60));
        state
            .observe_caller(
                &context,
                Some(&|| {
                    state.close_stop();
                    true
                }),
            )
            .unwrap();
        assert!(!state.stop_requested());
        state
            .observe_caller(
                &context,
                Some(&|| panic!("terminal reply closed the callback")),
            )
            .unwrap();
    }
}
