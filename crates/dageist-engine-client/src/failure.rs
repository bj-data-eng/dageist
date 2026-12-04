use std::collections::TryReserveError;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io;
use std::process::ExitStatus;
use std::sync::Arc;

use dageist_engine_contract::polars::ended_for_memory;
use dageist_engine_contract::wire::{
    Capability, ChunkError, ControlError, Epoch, FrameError, HandleKind, ModelError, RequestId,
    TransferError,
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
    /// The worker broke the protocol.
    Protocol(ProtocolViolation),
    /// An invariant of the client itself did not hold.
    Unexpected(&'static str),
    /// A worker generation was retired.
    GenerationRetired,
    /// The supervisor has shut down.
    Shutdown,
    /// A correlation identifier could not be allocated.
    IdentityExhausted,
}

/// A way a worker broke the protocol after it was admitted: a message in the wrong place, from
/// the wrong request or out of order.
///
/// A fault of the client's own is [`WorkerFailure::Unexpected`] instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolViolation {
    /// The worker issued a handle of another generation.
    HandleFromOtherEpoch(HandleKind),
    /// The worker issued a handle whose token is not newer than the last it issued.
    HandleTokenNotNew(HandleKind),
    /// The worker replied to a request it was not holding open.
    UnrequestedReply,
    /// The worker replied while only the release of frames was awaited.
    ReplyToRelease,
    /// The worker sent a message nothing was waiting for.
    UnsolicitedMessage,
    /// The worker answered the question of its memory with something else.
    MemoryReplyNotMemory,
    /// The worker sent a message that is not a reply where a reply was due.
    NotAReply,
    /// A block arrived for a request that did not ask for one.
    BlockReplyForOtherRequest,
    /// The worker wrote a block's header as an ordinary reply.
    DirectBlockHeader,
    /// The worker reported the expiry of a stream the client had not written.
    ExpiryForUnwrittenStream,
    /// The worker opened a child of a document turn that is not the live one.
    ChildForSettledTurn,
    /// The worker opened a child with no active document parent.
    ChildWithoutParent,
    /// The worker replied to a child of a document parent that has failed.
    ChildReplyForSettledParent,
    /// The worker sent a walk with no active document parent.
    WalkWithoutParent,
    /// The worker sent a walk for a document parent that has failed.
    WalkForSettledParent,
    /// The worker sent a document's terminal reply for a parent that has failed.
    TerminalForSettledParent,
    /// The worker sent a document walk that is not the next one.
    WalkOutOfOrder,
    /// The worker used one stream for two document walks.
    RepeatedWalkStream,
    /// The worker used one stream for two terminal replies of a document.
    RepeatedTerminalStream,
    /// The worker sent a terminal reply after the client claimed a document decision.
    TerminalAfterDecisionClaim,
    /// The worker sent a reply in the middle of a block.
    DirectReplyDuringBlock,
    /// The worker sent a scoped reply in the middle of a block.
    ScopedReplyDuringBlock,
    /// The worker began a block while another was still being received.
    RepeatedBlockReply,
    /// The worker began a block for a request that did not ask for one.
    BlockReplyWithoutBlockRequest,
    /// The worker sent a block chunk that is not the next one of its block.
    BlockChunkOutOfOrder,
    /// The worker sent more block chunks than an ordinal can number.
    BlockChunkOrdinalOverflow,
    /// The worker's first message was not a welcome.
    NotWelcome,
    /// The worker's welcome was not for the generation just started.
    WelcomeForOtherEpoch,
}

impl Display for ProtocolViolation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::HandleFromOtherEpoch(kind) => {
                write!(formatter, "a {kind:?} handle from another generation")
            }
            Self::HandleTokenNotNew(kind) => {
                write!(formatter, "a {kind:?} handle whose token is not new")
            }
            Self::UnrequestedReply => formatter.write_str("a reply for no open request"),
            Self::ReplyToRelease => formatter.write_str("a reply to the release of frames"),
            Self::UnsolicitedMessage => {
                formatter.write_str("a message that nothing was waiting for")
            }
            Self::MemoryReplyNotMemory => {
                formatter.write_str("an answer to the memory question that is not its memory")
            }
            Self::NotAReply => formatter.write_str("a message that is not a reply"),
            Self::BlockReplyForOtherRequest => {
                formatter.write_str("a block for a request that did not ask for one")
            }
            Self::DirectBlockHeader => formatter.write_str("a block header as an ordinary reply"),
            Self::ExpiryForUnwrittenStream => {
                formatter.write_str("the expiry of a request stream that was not written")
            }
            Self::ChildForSettledTurn => {
                formatter.write_str("a child for a document turn that is not live")
            }
            Self::ChildWithoutParent => {
                formatter.write_str("a child with no active document parent")
            }
            Self::ChildReplyForSettledParent => {
                formatter.write_str("a child reply for a document parent that is not live")
            }
            Self::TerminalForSettledParent => {
                formatter.write_str("a terminal reply for a document parent that is not live")
            }
            Self::WalkWithoutParent => formatter.write_str("a walk with no active document parent"),
            Self::WalkForSettledParent => {
                formatter.write_str("a walk for a document parent that is not live")
            }
            Self::WalkOutOfOrder => formatter.write_str("a walk that is not the next one"),
            Self::RepeatedWalkStream => formatter.write_str("two document walks on one stream"),
            Self::RepeatedTerminalStream => {
                formatter.write_str("two terminal replies on one stream")
            }
            Self::TerminalAfterDecisionClaim => {
                formatter.write_str("a terminal reply after a claimed decision")
            }
            Self::DirectReplyDuringBlock => formatter.write_str("a reply in the middle of a block"),
            Self::ScopedReplyDuringBlock => {
                formatter.write_str("a scoped reply in the middle of a block")
            }
            Self::RepeatedBlockReply => formatter.write_str("a second block while one is received"),
            Self::BlockReplyWithoutBlockRequest => {
                formatter.write_str("a block for a request that did not ask for one")
            }
            Self::BlockChunkOutOfOrder => {
                formatter.write_str("a block chunk that is not the next one")
            }
            Self::BlockChunkOrdinalOverflow => {
                formatter.write_str("more block chunks than can be numbered")
            }
            Self::NotWelcome => formatter.write_str("a welcome as the first message"),
            Self::WelcomeForOtherEpoch => formatter.write_str("a welcome for the new generation"),
        }
    }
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
            Self::Protocol(violation) => {
                write!(formatter, "worker broke the protocol: {violation}")
            }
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

/// Whether the client ends the worker that gave this failure of an operation.
///
/// A worker is ended for a call it was asked to give up, as it cannot be told what it still holds
/// of it, and for a panic of Polars, which leaves what Polars shares broken.
pub(crate) fn retires_generation(error: &EngineError) -> bool {
    error.is_cancelled() || error.is_deadline_exceeded() || error.is_panicked()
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
    fn a_protocol_violation_names_itself_and_fails_only_its_request() {
        let violation = ProtocolViolation::HandleTokenNotNew(HandleKind::Frame);
        let failure = WorkerFailure::Protocol(violation);
        assert!(matches!(
            failure.underlying(),
            WorkerFailure::Protocol(ProtocolViolation::HandleTokenNotNew(HandleKind::Frame))
        ));
        assert!(!failure.prevents_replacement());
        assert_eq!(
            failure.to_string(),
            "worker broke the protocol: a Frame handle whose token is not new"
        );
        let error = EngineError::from(Failure::from(failure));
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
