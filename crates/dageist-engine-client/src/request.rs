use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use dageist_engine_contract::wire::{StreamId, WireOperation};
use dageist_engine_contract::{
    ColumnDescription, EngineError, Frame, OperationResult, RequestContext, Schema,
};
use tokio::sync::{Notify, OwnedSemaphorePermit};

use crate::failure::{Failure, WorkerFailure};
use crate::questions::Answer;
use crate::{EngineClient, WorkerReadiness};

pub(crate) const CALL_CAPACITY: usize = 8;
const CONTEXT_POLL: Duration = Duration::from_millis(5);
pub(crate) const DEFAULT_BUDGET: Duration = Duration::from_secs(30);
const SENDING: u8 = 1;
const CANCELLED: u8 = 2;
const EXPIRED: u8 = 4;

pub(crate) enum Demand {
    Ready,
    Operation(Box<WireOperation>),
}

pub(crate) enum Response {
    Ready(WorkerReadiness),
    Question(Box<Answer>),
    Frame(OperationResult<Frame>),
    Schema(OperationResult<Schema>),
    Columns(OperationResult<Vec<ColumnDescription>>),
}

pub(crate) struct Command {
    pub(crate) demand: Demand,
    pub(crate) state: Arc<CallState>,
    pub(crate) reply: SyncSender<Result<Response, Failure>>,
    pub(crate) _permit: OwnedSemaphorePermit,
}

pub(crate) struct CallState {
    deadline: Instant,
    phase: AtomicU8,
    sent_stream: AtomicU64,
    wake: Notify,
}

impl CallState {
    pub(crate) fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            phase: AtomicU8::new(0),
            sent_stream: AtomicU64::new(0),
            wake: Notify::new(),
        }
    }

    fn stop(&self, reason: u8) {
        self.phase.fetch_or(reason, Ordering::AcqRel);
        self.wake.notify_one();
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

    pub(crate) fn claim(&self, stream: Option<StreamId>) -> Result<(), Failure> {
        if self.remaining_ms() == 0 {
            self.stop(EXPIRED);
        }
        self.phase
            .compare_exchange(0, SENDING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| {
                self.failure()
                    .unwrap_or_else(|| WorkerFailure::Unexpected("unsent engine call").into())
            })?;
        if let Some(stream) = stream {
            self.sent_stream.store(stream.get(), Ordering::Release);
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

    pub(crate) async fn ended(&self) -> Failure {
        loop {
            if let Some(failure) = self.failure() {
                let flag = if matches!(failure, Failure::Cancelled) {
                    CANCELLED
                } else {
                    EXPIRED
                };
                self.stop(flag);
                return failure;
            }
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep_until(self.deadline.into()) => {}
            }
        }
    }

    fn wait_interval(&self) -> Duration {
        CONTEXT_POLL.min(self.deadline.saturating_duration_since(Instant::now()))
    }

    fn check_caller(&self, context: &RequestContext) -> Result<(), Failure> {
        if context.is_cancelled() {
            self.stop(CANCELLED);
        }
        self.failure().map_or(Ok(()), Err)
    }
}

pub(crate) fn call(
    client: &EngineClient,
    context: &RequestContext,
    demand: impl FnOnce() -> Result<Demand, EngineError>,
) -> Result<Response, EngineError> {
    let deadline = context
        .deadline()
        .unwrap_or_else(|| Instant::now() + DEFAULT_BUDGET);
    let state = Arc::new(CallState::new(deadline));
    let permit = acquire(client, context, &state)?;
    let demand = demand()?;
    state.check_caller(context)?;
    let (reply, response) = mpsc::sync_channel(1);
    client
        .commands
        .try_send(Command {
            demand,
            state: Arc::clone(&state),
            reply,
            _permit: permit,
        })
        .map_err(|error| match error {
            tokio::sync::mpsc::error::TrySendError::Closed(_) => WorkerFailure::Shutdown,
            tokio::sync::mpsc::error::TrySendError::Full(_) => {
                WorkerFailure::Unexpected("available worker request queue slot")
            }
        })?;
    loop {
        state.check_caller(context)?;
        match response.recv_timeout(state.wait_interval()) {
            Ok(result) => {
                state.check_caller(context)?;
                return Ok(result?);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(WorkerFailure::Shutdown.into()),
        }
    }
}

fn acquire(
    client: &EngineClient,
    context: &RequestContext,
    state: &CallState,
) -> Result<OwnedSemaphorePermit, EngineError> {
    loop {
        state.check_caller(context)?;
        if *client.shutdown.borrow() {
            return Err(WorkerFailure::Shutdown.into());
        }
        if let Ok(permit) = Arc::clone(&client.capacity).try_acquire_owned() {
            return Ok(permit);
        }
        std::thread::park_timeout(state.wait_interval());
    }
}
