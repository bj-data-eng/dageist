use std::collections::TryReserveError;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io;
use std::process::ExitStatus;
use std::sync::Arc;

use dageist_engine_contract::polars::ended_for_memory;
use dageist_engine_contract::wire::{
    Capability, ChunkError, ControlError, Epoch, FrameError, ModelError, RequestId, TransferError,
};
use dageist_engine_contract::{EngineError, StaleHandle};

/// An error from a worker generation that the supervisor invalidated.
#[derive(Debug)]
pub struct RetiredGeneration {
    epoch: Epoch,
    correlation: Option<(Epoch, Option<RequestId>)>,
    cause: Arc<WorkerFailure>,
}

/// The cause of an engine error reported by the worker supervisor.
#[derive(Debug)]
#[non_exhaustive]
pub enum WorkerFailure {
    /// A failure associated with a specific worker generation.
    Correlated {
        /// The affected worker generation.
        epoch: Epoch,
        /// The affected request when one was active.
        request: Option<RequestId>,
        /// The original typed failure.
        cause: Arc<WorkerFailure>,
    },
    /// A failed generation was invalidated and its original failure is retained.
    Retired(RetiredGeneration),
    /// The worker or an owned pipe operation failed.
    Io(&'static str, io::Error),
    /// A worker could not be confirmed reaped.
    Cleanup(io::Error),
    /// A pipe frame did not match the shared framing contract.
    Frame(FrameError),
    /// A control message could not be encoded or decoded.
    Control(ControlError),
    /// The local message could not be encoded within transport bounds.
    Encode(TransferError),
    /// A received control transfer failed validation.
    Transfer(TransferError),
    /// A verified frame could not supply the next Arrow block chunk.
    BlockChunk(ChunkError),
    /// An Arrow chunk would take the block past its declaration.
    BlockOverrun {
        /// The block's announced byte length.
        expected: usize,
        /// The total bytes if the chunk were accepted.
        attempted: usize,
    },
    /// A claimed Arrow block ended before all announced bytes arrived.
    BlockIncomplete {
        /// The block's announced byte length.
        expected: usize,
        /// The number of bytes from accepted chunks.
        received: usize,
        /// The pipe fault, when the stream did not end at a frame boundary.
        cause: Option<Arc<WorkerFailure>>,
    },
    /// Reserving space for a validated block chunk failed.
    BlockAllocation(TryReserveError),
    /// A reply failed conversion to an engine value.
    Model(ModelError),
    /// The worker declared an incompatible protocol version.
    Version(u16),
    /// The worker's compatibility digest differed from the expected digest.
    Compatibility,
    /// The worker did not adopt the requested time-zone policy.
    TimeZonePolicy,
    /// The worker did not advertise the questions capability.
    QuestionsUnavailable,
    /// The worker did not advertise the document capability.
    DocumentsUnavailable,
    /// The worker did not advertise the lazy frame capability.
    FramesUnavailable,
    /// The worker did not advertise the table-read capability.
    TablesUnavailable,
    /// The first verified Welcome exceeded the startup budget.
    StartupDeadline,
    /// A connection-level release exhausted its transport budget.
    ReleaseDeadline,
    /// The worker closed its output.
    Exited {
        /// Process status if the operating system has already reported it.
        status: Option<ExitStatus>,
        /// Bounded tail of stderr from this worker generation.
        stderr: Vec<u8>,
    },
    /// The worker sent an unexpected message or correlation identity.
    Unexpected(&'static str),
    /// A worker generation was retired.
    GenerationRetired,
    /// The supervisor has shut down.
    Shutdown,
    /// A correlation identifier could not be allocated.
    IdentityExhausted,
}

impl WorkerFailure {
    /// The failure of a worker that did not advertise a capability the caller needs.
    #[must_use]
    pub const fn unavailable(capability: Capability) -> Self {
        match capability {
            Capability::Questions => Self::QuestionsUnavailable,
            Capability::Documents => Self::DocumentsUnavailable,
            Capability::Frames => Self::FramesUnavailable,
            Capability::Tables => Self::TablesUnavailable,
        }
    }

    /// The affected worker generation and optional request.
    #[must_use]
    pub const fn correlation(&self) -> Option<(Epoch, Option<RequestId>)> {
        match self {
            Self::Correlated { epoch, request, .. } => Some((*epoch, *request)),
            Self::Retired(retired) => retired.correlation,
            _ => None,
        }
    }

    /// The generation invalidated by the supervisor, when this error carries its retirement.
    #[must_use]
    pub fn retired_epoch(&self) -> Option<Epoch> {
        match self {
            Self::Retired(retired) => Some(retired.epoch),
            Self::Correlated { cause, .. } => cause.retired_epoch(),
            _ => None,
        }
    }

    /// The original failure after removing correlation and retirement wrappers.
    #[must_use]
    pub fn underlying(&self) -> &Self {
        match self {
            Self::Correlated { cause, .. } => cause.underlying(),
            Self::Retired(retired) => retired.cause.underlying(),
            other => other,
        }
    }

    pub(crate) fn prevents_replacement(&self) -> bool {
        matches!(
            self.underlying(),
            Self::Cleanup(_)
                | Self::Version(_)
                | Self::Compatibility
                | Self::TimeZonePolicy
                | Self::QuestionsUnavailable
                | Self::FramesUnavailable
                | Self::TablesUnavailable
                | Self::DocumentsUnavailable
        )
    }

    /// The outcome of a worker that ended: a stop for memory when what it wrote before it ended
    /// says it passed the memory it was launched to stop at, otherwise a stop. This is the one
    /// place that tells the two apart.
    fn ended(&self) -> Outcome {
        if matches!(self.underlying(), Self::Exited { stderr, .. } if ended_for_memory(stderr)) {
            Outcome::OutOfMemory
        } else {
            Outcome::Stopped
        }
    }

    /// What the failure means for the next request: whether another worker can be started.
    fn outcome(&self) -> Outcome {
        if self.prevents_replacement() {
            Outcome::Unavailable
        } else if self.retired_epoch().is_some()
            || matches!(
                self.underlying(),
                Self::Exited { .. } | Self::GenerationRetired | Self::ReleaseDeadline
            )
        {
            self.ended()
        } else {
            Outcome::Failed
        }
    }
}

/// What a failure of the worker means for the engine as a caller sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    /// The worker ended; the next request starts another.
    Stopped,
    /// The worker ended because it passed its memory threshold; the next request starts another.
    OutOfMemory,
    /// No worker can be started.
    Unavailable,
    /// The operation failed and the worker did not end.
    Failed,
}

impl Outcome {
    /// `cause` as the engine error this outcome gives, keeping it as the error's source.
    fn engine_error(self, cause: impl Error + Send + Sync + 'static) -> EngineError {
        const CONTEXT: &str = "engine subprocess";
        match self {
            Self::Stopped => EngineError::stopped(CONTEXT, cause),
            Self::OutOfMemory => EngineError::out_of_memory(CONTEXT, cause),
            Self::Unavailable => EngineError::unavailable(CONTEXT, cause),
            Self::Failed => EngineError::with_backend(CONTEXT, cause),
        }
    }
}

impl Display for WorkerFailure {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Correlated {
                epoch,
                request,
                cause,
            } => {
                write!(formatter, "worker epoch {}", epoch.get())?;
                if let Some(request) = request {
                    write!(formatter, " request {}", request.get())?;
                }
                write!(formatter, ": {cause}")
            }
            Self::Retired(retired) => retired.cause.fmt(formatter),
            Self::Io(action, error) => write!(formatter, "{action}: {error}"),
            Self::Cleanup(error) => write!(formatter, "reap engine worker: {error}"),
            Self::Frame(error) => write!(formatter, "worker frame: {error}"),
            Self::Control(error) => write!(formatter, "worker control message: {error}"),
            Self::Encode(error) => write!(formatter, "encode worker request: {error}"),
            Self::Transfer(error) => write!(formatter, "worker control transfer: {error}"),
            Self::BlockChunk(error) => write!(formatter, "worker block chunk: {error}"),
            Self::BlockOverrun {
                expected,
                attempted,
            } => {
                write!(
                    formatter,
                    "worker block declares {expected} bytes, got {attempted}"
                )
            }
            Self::BlockIncomplete {
                expected,
                received,
                cause,
            } => {
                write!(
                    formatter,
                    "worker block ended at {received} of {expected} bytes"
                )?;
                if let Some(cause) = cause {
                    write!(formatter, ": {cause}")?;
                }
                Ok(())
            }
            Self::BlockAllocation(error) => {
                write!(formatter, "reserve worker block bytes: {error}")
            }
            Self::Model(error) => write!(formatter, "worker reply value: {error}"),
            Self::Version(version) => write!(formatter, "incompatible worker version {version}"),
            Self::Compatibility => formatter.write_str("incompatible worker catalogue or wire"),
            Self::TimeZonePolicy => formatter.write_str("worker time-zone policy differs"),
            Self::QuestionsUnavailable => {
                formatter.write_str("worker cannot answer engine questions")
            }
            Self::DocumentsUnavailable => formatter.write_str("worker cannot execute documents"),
            Self::FramesUnavailable => formatter.write_str("worker cannot serve lazy frames"),
            Self::TablesUnavailable => formatter.write_str("worker cannot serve table reads"),
            Self::ReleaseDeadline => {
                formatter.write_str("worker missed the release write deadline")
            }
            Self::StartupDeadline => formatter.write_str("worker missed its startup deadline"),
            Self::Exited { status, .. } if self.ended() == Outcome::OutOfMemory => {
                formatter.write_str("worker ran out of memory and ended")?;
                match status {
                    Some(status) => write!(formatter, " with {status}"),
                    None => Ok(()),
                }
            }
            Self::Exited {
                status: Some(status),
                ..
            } => write!(formatter, "worker exited with {status}"),
            Self::Exited { status: None, .. } => formatter.write_str("worker closed its output"),
            Self::Unexpected(expected) => write!(formatter, "expected {expected}"),
            Self::GenerationRetired => formatter.write_str("worker generation retired"),
            Self::Shutdown => formatter.write_str("engine supervisor has shut down"),
            Self::IdentityExhausted => {
                formatter.write_str("worker correlation identifiers exhausted")
            }
        }
    }
}

impl Error for WorkerFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Correlated { cause, .. } => Some(cause.as_ref()),
            Self::Retired(retired) => Some(retired.cause.as_ref()),
            Self::Io(_, error) | Self::Cleanup(error) => Some(error),
            Self::Frame(error) => Some(error),
            Self::Control(error) => Some(error),
            Self::Encode(error) | Self::Transfer(error) => Some(error),
            Self::BlockChunk(error) => Some(error),
            Self::BlockIncomplete {
                cause: Some(cause), ..
            } => Some(cause.as_ref()),
            Self::BlockAllocation(error) => Some(error),
            Self::Model(error) => Some(error),
            _ => None,
        }
    }
}

impl From<WorkerFailure> for EngineError {
    fn from(cause: WorkerFailure) -> Self {
        cause.outcome().engine_error(cause)
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Failure {
    Cancelled,
    Deadline,
    StaleFrame,
    StaleRows,
    StaleColumn,
    StaleTable,
    Backend(Arc<WorkerFailure>),
    /// A worker could not be started, or failed before it was ready, and asking again can
    /// start another.
    Stopped(Arc<WorkerFailure>),
}

impl Failure {
    /// This failure of a worker to start, as one that asking again can recover from, unless
    /// no worker can start or the supervisor is shutting down.
    pub(crate) fn of_start(self) -> Self {
        match self {
            Self::Backend(cause)
                if !cause.prevents_replacement()
                    && !matches!(cause.underlying(), WorkerFailure::Shutdown) =>
            {
                Self::Stopped(cause)
            }
            failure => failure,
        }
    }

    pub(crate) fn correlated(self, epoch: Epoch, request: Option<RequestId>) -> Self {
        match self {
            Self::Backend(cause) if cause.correlation().is_none() => WorkerFailure::Correlated {
                epoch,
                request,
                cause,
            }
            .into(),
            failure => failure,
        }
    }

    pub(crate) fn after_retirement(self, epoch: Epoch) -> Self {
        match self {
            Self::Backend(cause) if cause.retired_epoch().is_none() => {
                WorkerFailure::Retired(RetiredGeneration {
                    epoch,
                    correlation: cause.correlation(),
                    cause,
                })
                .into()
            }
            failure => failure,
        }
    }
}

impl From<WorkerFailure> for Failure {
    fn from(cause: WorkerFailure) -> Self {
        Self::Backend(Arc::new(cause))
    }
}

impl From<Failure> for EngineError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Cancelled => Self::cancelled("engine request"),
            Failure::Deadline => Self::deadline_exceeded("engine request"),
            Failure::StaleFrame => Self::stale_handle("engine handle", StaleHandle::Frame),
            Failure::StaleRows => Self::stale_handle("engine handle", StaleHandle::WorkingRows),
            Failure::StaleColumn => Self::stale_handle("engine handle", StaleHandle::Column),
            Failure::StaleTable => Self::stale_handle("engine handle", StaleHandle::Table),
            Failure::Backend(cause) => cause.outcome().engine_error(cause),
            Failure::Stopped(cause) => cause.ended().engine_error(cause),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exited() -> WorkerFailure {
        WorkerFailure::Exited {
            status: None,
            stderr: Vec::new(),
        }
    }

    fn epoch() -> Epoch {
        Epoch::new(1).expect("a nonzero epoch")
    }

    #[test]
    fn a_worker_that_ended_is_a_stopped_engine_however_it_is_wrapped() {
        for failure in [
            exited(),
            WorkerFailure::GenerationRetired,
            WorkerFailure::ReleaseDeadline,
        ] {
            assert!(EngineError::from(failure).is_stopped());
        }
        let retired = Failure::from(WorkerFailure::Unexpected("a reply"))
            .correlated(epoch(), None)
            .after_retirement(epoch());
        let error = EngineError::from(retired);
        assert!(error.is_stopped() && error.is_engine_ended());
        assert!(!error.is_unavailable());
    }

    fn memory_stop() -> WorkerFailure {
        WorkerFailure::Exited {
            status: None,
            stderr: b"a diagnostic\npolars: memory usage exceeded POLARS_OOMKILL_THRESHOLD_MB or \
                POLARS_OOMKILL_THRESHOLD_FRACTION, aborting\n"
                .to_vec(),
        }
    }

    #[test]
    fn a_worker_that_wrote_polars_memory_message_before_it_ended_is_an_engine_out_of_memory() {
        let wrapped = Failure::from(memory_stop())
            .correlated(epoch(), None)
            .after_retirement(epoch());
        let stop_at_start = Failure::from(memory_stop())
            .correlated(epoch(), None)
            .of_start();
        for failure in [Failure::from(memory_stop()), wrapped, stop_at_start] {
            let error = EngineError::from(failure);
            assert!(error.is_out_of_memory(), "{error}");
            assert!(error.is_stopped() && error.is_engine_ended());
            assert!(!error.is_unavailable());
            assert!(
                error
                    .to_string()
                    .ends_with("worker ran out of memory and ended"),
                "{error}"
            );
        }
        let error = EngineError::from(memory_stop());
        assert!(error.is_out_of_memory());
    }

    #[test]
    fn a_worker_that_ended_without_that_message_is_a_stop_that_is_not_for_memory() {
        let other = WorkerFailure::Exited {
            status: None,
            stderr: b"dageist-polars-engine: panic: index out of bounds\n".to_vec(),
        };
        for failure in [other, exited(), WorkerFailure::GenerationRetired] {
            let error = EngineError::from(failure);
            assert!(error.is_stopped() && !error.is_out_of_memory(), "{error}");
        }
    }

    #[test]
    fn a_worker_that_cannot_start_is_an_unavailable_engine() {
        for failure in [
            WorkerFailure::Version(9),
            WorkerFailure::Compatibility,
            WorkerFailure::TimeZonePolicy,
            WorkerFailure::QuestionsUnavailable,
            WorkerFailure::DocumentsUnavailable,
            WorkerFailure::FramesUnavailable,
            WorkerFailure::TablesUnavailable,
            WorkerFailure::Cleanup(io::Error::other("still running")),
        ] {
            let error =
                EngineError::from(Failure::from(failure).correlated(epoch(), None).of_start());
            assert!(error.is_unavailable(), "{error}");
            assert!(!error.is_engine_ended());
        }
    }

    #[test]
    fn a_failed_start_is_a_stopped_engine_unless_no_worker_can_start() {
        for failure in [
            WorkerFailure::StartupDeadline,
            WorkerFailure::Io("start the worker", io::Error::other("no such file")),
            exited(),
            WorkerFailure::Unexpected("welcome"),
        ] {
            let error =
                EngineError::from(Failure::from(failure).correlated(epoch(), None).of_start());
            assert!(error.is_stopped(), "{error}");
        }
        let shutting_down = Failure::from(WorkerFailure::Shutdown).of_start();
        assert!(matches!(shutting_down, Failure::Backend(_)));
        let error = EngineError::from(shutting_down);
        assert!(!error.is_engine_ended() && !error.is_unavailable());
    }

    #[test]
    fn a_failed_operation_that_leaves_the_worker_running_is_an_ordinary_failure() {
        let error = EngineError::from(Failure::from(WorkerFailure::Unexpected("a reply")));
        assert!(!error.is_engine_ended() && !error.is_unavailable());
        assert!(error.source().is_some());
    }

    #[test]
    fn a_handle_of_an_ended_worker_names_its_kind() {
        let kinds = [
            (Failure::StaleFrame, StaleHandle::Frame),
            (Failure::StaleRows, StaleHandle::WorkingRows),
            (Failure::StaleColumn, StaleHandle::Column),
            (Failure::StaleTable, StaleHandle::Table),
        ];
        for (failure, kind) in kinds {
            let error = EngineError::from(failure);
            assert_eq!(error.stale(), Some(kind));
            assert!(error.is_engine_ended() && !error.is_invalid_request());
        }
    }
}
