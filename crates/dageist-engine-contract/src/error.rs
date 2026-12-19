//! The engine's error type.

use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::io;

use crate::limits::LimitExceeded;

/// An operation the engine could not complete.
///
/// A stopped engine, one that ran out of memory, an unavailable engine and a stale handle are
/// conclusions of the client of the engine about its worker, and only the client creates them. A
/// worker that reports one on the wire violates the protocol, and its message is refused when it
/// is read. The wire's error type cannot hold one, so a worker cannot write it. A panic of Polars
/// is the worker's own report, which it sends as the answer to the question that set it off.
#[derive(Debug)]
pub struct EngineError {
    context: Cow<'static, str>,
    source: EngineErrorSource,
}

#[derive(Debug)]
pub(crate) enum EngineErrorSource {
    Backend(Box<dyn Error + Send + Sync>),
    Io(io::Error),
    RemoteIo {
        source: Box<dyn Error + Send + Sync>,
        kind: IoKind,
        raw_os_error: Option<i32>,
    },
    Request(String),
    Cancelled,
    DeadlineExceeded,
    Stopped(Box<dyn Error + Send + Sync>),
    OutOfMemory(Box<dyn Error + Send + Sync>),
    Unavailable(Box<dyn Error + Send + Sync>),
    StaleHandle(StaleHandle),
    LimitExceeded(LimitExceeded),
    Panicked(PolarsPanic),
}

/// The most characters of a panic's message that an error keeps, so that a panic that prints a
/// whole table does not fill a frame.
const PANIC_MESSAGE_CHARS: usize = 2_000;
/// The most characters of a panic's location that an error keeps.
const PANIC_LOCATION_CHARS: usize = 500;

/// A panic of Polars that the worker caught at the question that set it off: what it said and where
/// it was raised.
///
/// The worker answers the question with it and then finishes, since a panic can leave Polars'
/// shared state broken, and the client starts another. Asking the same question again meets the
/// same panic, so it is asked again only by a person who chooses to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolarsPanic {
    message: String,
    location: Option<String>,
}

impl PolarsPanic {
    /// A panic that said `message` and was raised at `location`, where it is known. Both are kept
    /// to the length a frame can carry.
    #[must_use]
    pub fn new(message: impl AsRef<str>, location: Option<&str>) -> Self {
        Self {
            message: message.as_ref().chars().take(PANIC_MESSAGE_CHARS).collect(),
            location: location
                .map(|location| location.chars().take(PANIC_LOCATION_CHARS).collect()),
        }
    }

    /// What the panic said.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The source file, line and column where the panic was raised, when it is known.
    #[must_use]
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }
}

impl fmt::Display for PolarsPanic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        match &self.location {
            Some(location) => write!(f, " (at {location})"),
            None => Ok(()),
        }
    }
}

/// The kind of handle a request named after the engine that issued it ended.
///
/// The client of an engine concludes it, from the epoch of its worker; a worker does not send it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaleHandle {
    /// A lazy frame.
    Frame,
    /// Collected working rows.
    WorkingRows,
    /// A connected column.
    Column,
    /// A table, a working window or a stored result.
    Table,
}

impl fmt::Display for StaleHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Frame => "the frame belongs to an inactive worker generation",
            Self::WorkingRows => "the working rows belong to an inactive worker generation",
            Self::Column => "the connected column belongs to an inactive worker generation",
            Self::Table => "the table belongs to an inactive worker generation",
        })
    }
}

/// The message of a diagnostic whose original is not kept.
#[derive(Debug)]
pub(crate) struct DiagnosticText(pub(crate) String);

impl fmt::Display for DiagnosticText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for DiagnosticText {}

impl EngineError {
    /// A copy that keeps the context, the classification and the wording of the error.
    ///
    /// An error holds its original cause, which cannot be copied, so the copy holds the cause's
    /// message in its place.
    #[must_use]
    pub fn duplicate(&self) -> Self {
        let string = |source: &dyn Error| Box::new(DiagnosticText(source.to_string()));
        let source = match &self.source {
            EngineErrorSource::Backend(source) => {
                EngineErrorSource::Backend(string(source.as_ref()))
            }
            EngineErrorSource::Io(source) => EngineErrorSource::RemoteIo {
                source: string(source),
                kind: source.kind().into(),
                raw_os_error: source.raw_os_error(),
            },
            EngineErrorSource::RemoteIo {
                source,
                kind,
                raw_os_error,
            } => EngineErrorSource::RemoteIo {
                source: string(source.as_ref()),
                kind: *kind,
                raw_os_error: *raw_os_error,
            },
            EngineErrorSource::Request(message) => EngineErrorSource::Request(message.clone()),
            EngineErrorSource::Cancelled => EngineErrorSource::Cancelled,
            EngineErrorSource::DeadlineExceeded => EngineErrorSource::DeadlineExceeded,
            EngineErrorSource::Stopped(source) => {
                EngineErrorSource::Stopped(string(source.as_ref()))
            }
            EngineErrorSource::OutOfMemory(source) => {
                EngineErrorSource::OutOfMemory(string(source.as_ref()))
            }
            EngineErrorSource::Unavailable(source) => {
                EngineErrorSource::Unavailable(string(source.as_ref()))
            }
            EngineErrorSource::StaleHandle(handle) => EngineErrorSource::StaleHandle(*handle),
            EngineErrorSource::LimitExceeded(exceeded) => {
                EngineErrorSource::LimitExceeded(*exceeded)
            }
            EngineErrorSource::Panicked(panic) => EngineErrorSource::Panicked(panic.clone()),
        };
        Self {
            context: Cow::Owned(self.context.to_string()),
            source,
        }
    }

    pub(crate) fn parts(&self) -> (&str, &EngineErrorSource) {
        (&self.context, &self.source)
    }

    pub(crate) fn from_parts(context: String, source: EngineErrorSource) -> Self {
        Self {
            context: Cow::Owned(context),
            source,
        }
    }

    /// Preserves an execution diagnostic without adding a context prefix.
    pub fn backend(source: impl Error + Send + Sync + 'static) -> Self {
        Self::with_backend("", source)
    }

    /// Preserves an execution error and its source under an operation's context.
    pub fn with_backend(context: &'static str, source: impl Error + Send + Sync + 'static) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::Backend(Box::new(source)),
        }
    }

    /// Preserves an I/O error under an operation's context.
    pub fn io(context: &'static str, source: io::Error) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::Io(source),
        }
    }

    /// Describes a request the engine could not accept.
    pub fn request(context: &'static str, detail: impl Into<String>) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::Request(detail.into()),
        }
    }

    /// Describes a run of a document that the engine could not carry out, for `reason`.
    pub fn invalid_execution(reason: impl Into<String>) -> Self {
        Self::request("executing the document", reason)
    }

    /// The caller cancelled the operation.
    pub const fn cancelled(context: &'static str) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::Cancelled,
        }
    }

    /// The operation reached its deadline.
    pub const fn deadline_exceeded(context: &'static str) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::DeadlineExceeded,
        }
    }

    /// The engine ended before it could answer, or could not be started. Asking again starts it
    /// again: the next request meets a new engine.
    ///
    /// Only the client of an engine creates this kind, as its conclusion about the worker it
    /// supervises. A worker that sends it violates the protocol.
    pub fn stopped(context: &'static str, source: impl Error + Send + Sync + 'static) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::Stopped(Box::new(source)),
        }
    }

    /// The engine ended because it passed the memory it was launched to stop at. Asking again
    /// starts it again, as for any stopped engine, but the same work can pass the memory again.
    ///
    /// Only the client of an engine creates this kind, as its conclusion about the worker it
    /// supervises. A worker that sends it violates the protocol.
    pub fn out_of_memory(
        context: &'static str,
        source: impl Error + Send + Sync + 'static,
    ) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::OutOfMemory(Box::new(source)),
        }
    }

    /// The engine cannot be started, so asking again cannot help: it is incompatible with
    /// the application, lacks a capability the application needs or could not be cleaned up.
    ///
    /// Only the client of an engine creates this kind, as its conclusion about the worker it
    /// supervises. A worker that sends it violates the protocol.
    pub fn unavailable(context: &'static str, source: impl Error + Send + Sync + 'static) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::Unavailable(Box::new(source)),
        }
    }

    /// A request named a handle that an engine that has ended issued.
    ///
    /// Only the client of an engine creates this kind, as its conclusion about the worker it
    /// supervises. A worker that sends it violates the protocol.
    pub const fn stale_handle(context: &'static str, handle: StaleHandle) -> Self {
        Self {
            context: Cow::Borrowed(context),
            source: EngineErrorSource::StaleHandle(handle),
        }
    }

    /// A request asked for more than the engine allows. The engine refused it before doing the
    /// work, and goes on serving the requests that follow.
    #[must_use]
    pub const fn limit_exceeded(exceeded: LimitExceeded) -> Self {
        Self {
            context: Cow::Borrowed(""),
            source: EngineErrorSource::LimitExceeded(exceeded),
        }
    }

    /// Polars panicked at the question this error answers. The worker caught the panic and
    /// answered, and finished, so the next request meets a new engine; the same question panics it
    /// again.
    ///
    /// A worker sends this kind, so that the question that set the panic off is told from the
    /// questions that were beside it.
    #[must_use]
    pub const fn panicked(panic: PolarsPanic) -> Self {
        Self {
            context: Cow::Borrowed(""),
            source: EngineErrorSource::Panicked(panic),
        }
    }

    /// Whether the caller cancelled the operation.
    #[must_use]
    pub const fn is_cancelled(&self) -> bool {
        matches!(self.source, EngineErrorSource::Cancelled)
    }

    /// Whether the operation reached its deadline.
    #[must_use]
    pub const fn is_deadline_exceeded(&self) -> bool {
        matches!(self.source, EngineErrorSource::DeadlineExceeded)
    }

    /// Whether the engine ended before it answered, or could not be started, and asking again
    /// can start it. An engine that ran out of memory has ended.
    #[must_use]
    pub const fn is_stopped(&self) -> bool {
        matches!(
            self.source,
            EngineErrorSource::Stopped(_) | EngineErrorSource::OutOfMemory(_)
        )
    }

    /// Whether Polars panicked at the question this error answers.
    #[must_use]
    pub const fn is_panicked(&self) -> bool {
        matches!(self.source, EngineErrorSource::Panicked(_))
    }

    /// The panic of Polars this error answers a question with, when it does.
    #[must_use]
    pub const fn panic(&self) -> Option<&PolarsPanic> {
        match &self.source {
            EngineErrorSource::Panicked(panic) => Some(panic),
            _ => None,
        }
    }

    /// Whether the engine ended because it passed the memory it was launched to stop at.
    #[must_use]
    pub const fn is_out_of_memory(&self) -> bool {
        matches!(self.source, EngineErrorSource::OutOfMemory(_))
    }

    /// Whether the engine cannot be started and asking again cannot help.
    #[must_use]
    pub const fn is_unavailable(&self) -> bool {
        matches!(self.source, EngineErrorSource::Unavailable(_))
    }

    /// What the request asked for more of than the engine allows, when it was refused for that.
    #[must_use]
    pub const fn limit(&self) -> Option<LimitExceeded> {
        match self.source {
            EngineErrorSource::LimitExceeded(exceeded) => Some(exceeded),
            _ => None,
        }
    }

    /// The handle the request named, when the engine that issued it has ended.
    #[must_use]
    pub const fn stale(&self) -> Option<StaleHandle> {
        match self.source {
            EngineErrorSource::StaleHandle(handle) => Some(handle),
            _ => None,
        }
    }

    /// Whether the engine this request met has ended: it stopped, the request named a handle it
    /// had issued, or Polars panicked and the worker finished after answering. The next request
    /// meets a new engine.
    #[must_use]
    pub const fn is_engine_ended(&self) -> bool {
        self.is_stopped() || self.stale().is_some() || self.is_panicked()
    }

    /// Whether the engine this request met ended in a way that asking again by itself can mend: it
    /// stopped, or the request named a handle it had issued.
    ///
    /// An engine that ran out of memory has ended too, but the same work takes the same memory
    /// again and each attempt ends the engine, so that work is asked again only by a person who
    /// chooses to. So is work that panicked Polars: it panics it again.
    #[must_use]
    pub const fn is_worth_asking_again(&self) -> bool {
        self.is_engine_ended() && !self.is_out_of_memory() && !self.is_panicked()
    }

    /// Returns whether the caller asked for something that does not exist,
    /// such as an unknown column.
    #[must_use]
    pub fn is_invalid_request(&self) -> bool {
        matches!(self.source, EngineErrorSource::Request(_))
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.source {
            EngineErrorSource::Backend(source) if self.context.is_empty() => source.fmt(f),
            EngineErrorSource::Backend(source) => write!(f, "{}: {source}", self.context),
            EngineErrorSource::Io(source) => write!(f, "{}: {source}", self.context),
            EngineErrorSource::RemoteIo { source, .. } => write!(f, "{}: {source}", self.context),
            EngineErrorSource::Request(detail) if self.context.is_empty() => f.write_str(detail),
            EngineErrorSource::Request(detail) => write!(f, "{}: {detail}", self.context),
            EngineErrorSource::Cancelled => write!(f, "{}: cancelled", self.context),
            EngineErrorSource::DeadlineExceeded => {
                write!(f, "{}: deadline exceeded", self.context)
            }
            EngineErrorSource::Stopped(source)
            | EngineErrorSource::OutOfMemory(source)
            | EngineErrorSource::Unavailable(source) => {
                write!(f, "{}: {source}", self.context)
            }
            EngineErrorSource::StaleHandle(handle) => write!(f, "{}: {handle}", self.context),
            EngineErrorSource::LimitExceeded(exceeded) if self.context.is_empty() => {
                exceeded.fmt(f)
            }
            EngineErrorSource::LimitExceeded(exceeded) => {
                write!(f, "{}: {exceeded}", self.context)
            }
            EngineErrorSource::Panicked(panic) if self.context.is_empty() => {
                write!(f, "Polars panicked: {panic}")
            }
            EngineErrorSource::Panicked(panic) => {
                write!(f, "{}: Polars panicked: {panic}", self.context)
            }
        }
    }
}

impl Error for EngineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.source {
            EngineErrorSource::Backend(source)
            | EngineErrorSource::RemoteIo { source, .. }
            | EngineErrorSource::Stopped(source)
            | EngineErrorSource::OutOfMemory(source)
            | EngineErrorSource::Unavailable(source) => Some(source.as_ref()),
            EngineErrorSource::Io(source) => Some(source),
            EngineErrorSource::Request(_)
            | EngineErrorSource::Cancelled
            | EngineErrorSource::DeadlineExceeded
            | EngineErrorSource::StaleHandle(_)
            | EngineErrorSource::LimitExceeded(_)
            | EngineErrorSource::Panicked(_) => None,
        }
    }
}

macro_rules! io_kinds {
    ($($kind:ident),+ $(,)?) => {
        /// Portable classification of an I/O diagnostic.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum IoKind {
            $(
                #[doc = concat!("Corresponds to the standard library's `", stringify!($kind), "` kind.")]
                $kind,
            )+
            /// The originating platform or toolchain had no stable kind for this error.
            Uncategorized,
        }

        impl From<io::ErrorKind> for IoKind {
            fn from(kind: io::ErrorKind) -> Self {
                match kind {
                    $(io::ErrorKind::$kind => Self::$kind,)+
                    _ => Self::Uncategorized,
                }
            }
        }
    };
}

io_kinds!(
    NotFound,
    PermissionDenied,
    ConnectionRefused,
    ConnectionReset,
    HostUnreachable,
    NetworkUnreachable,
    ConnectionAborted,
    NotConnected,
    AddrInUse,
    AddrNotAvailable,
    NetworkDown,
    BrokenPipe,
    AlreadyExists,
    WouldBlock,
    NotADirectory,
    IsADirectory,
    DirectoryNotEmpty,
    ReadOnlyFilesystem,
    StaleNetworkFileHandle,
    InvalidInput,
    InvalidData,
    TimedOut,
    WriteZero,
    StorageFull,
    NotSeekable,
    QuotaExceeded,
    FileTooLarge,
    ResourceBusy,
    ExecutableFileBusy,
    Deadlock,
    CrossesDevices,
    TooManyLinks,
    InvalidFilename,
    ArgumentListTooLong,
    Interrupted,
    Unsupported,
    UnexpectedEof,
    OutOfMemory,
    Other,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_error_keeps_its_words_and_source() {
        let error = EngineError::backend(io::Error::other("backend diagnostic"));
        assert_eq!(error.to_string(), "backend diagnostic");
        assert!(
            error
                .source()
                .unwrap()
                .downcast_ref::<io::Error>()
                .is_some()
        );
        let contextual =
            EngineError::with_backend("reading a frame", io::Error::other("backend diagnostic"));
        assert_eq!(
            contextual.to_string(),
            "reading a frame: backend diagnostic"
        );
        assert_eq!(
            contextual.source().unwrap().to_string(),
            "backend diagnostic"
        );
    }

    #[test]
    fn an_ended_engine_is_told_from_one_that_cannot_start_and_from_a_bad_request() {
        let stopped = EngineError::stopped("running a request", io::Error::other("closed"));
        let unavailable = EngineError::unavailable("starting", io::Error::other("incompatible"));
        let stale = EngineError::stale_handle("engine handle", StaleHandle::Table);
        let invalid = EngineError::request("engine handle", "no such table");

        assert!(stopped.is_stopped() && stopped.is_engine_ended());
        assert!(!stopped.is_unavailable() && stopped.stale().is_none());
        assert!(unavailable.is_unavailable() && !unavailable.is_engine_ended());
        assert!(!unavailable.is_stopped());
        assert_eq!(stale.stale(), Some(StaleHandle::Table));
        assert!(stale.is_engine_ended() && !stale.is_invalid_request());
        assert!(!invalid.is_engine_ended() && !invalid.is_stopped());
        assert_eq!(
            stale.to_string(),
            "engine handle: the table belongs to an inactive worker generation"
        );
        assert_eq!(stopped.source().unwrap().to_string(), "closed");
        assert!(stale.source().is_none());
    }

    #[test]
    fn an_engine_that_ran_out_of_memory_has_stopped_and_is_told_from_any_other_stop() {
        let memory = EngineError::out_of_memory("running a request", io::Error::other("passed"));
        let other = EngineError::stopped("running a request", io::Error::other("closed"));

        assert!(memory.is_out_of_memory() && memory.is_stopped() && memory.is_engine_ended());
        assert!(!memory.is_worth_asking_again());
        assert!(!memory.is_unavailable() && memory.stale().is_none());
        assert!(other.is_stopped() && !other.is_out_of_memory() && other.is_worth_asking_again());
        assert_eq!(memory.to_string(), "running a request: passed");
        assert_eq!(memory.source().unwrap().to_string(), "passed");
    }

    #[test]
    fn request_failures_keep_distinct_kinds() {
        let stopped = EngineError::cancelled("running a request");
        let expired = EngineError::deadline_exceeded("running a request");
        let invalid = EngineError::request("", "there is no such column");
        assert!(stopped.is_cancelled());
        assert!(!stopped.is_deadline_exceeded());
        assert!(expired.is_deadline_exceeded());
        assert!(!expired.is_cancelled());
        assert!(invalid.is_invalid_request());
        assert_eq!(invalid.to_string(), "there is no such column");
        assert!(invalid.source().is_none());
    }
}
