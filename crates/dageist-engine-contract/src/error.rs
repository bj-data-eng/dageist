//! The engine's error type.

use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::io;

/// An operation the engine could not complete.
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
}

impl EngineError {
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
        }
    }
}

impl Error for EngineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.source {
            EngineErrorSource::Backend(source) | EngineErrorSource::RemoteIo { source, .. } => {
                Some(source.as_ref())
            }
            EngineErrorSource::Io(source) => Some(source),
            EngineErrorSource::Request(_)
            | EngineErrorSource::Cancelled
            | EngineErrorSource::DeadlineExceeded => None,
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
