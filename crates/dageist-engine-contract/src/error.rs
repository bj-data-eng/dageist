//! The engine's error type.

use std::error::Error;
use std::fmt;
use std::io;

/// An operation the engine could not complete.
#[derive(Debug)]
pub struct EngineError {
    context: &'static str,
    source: EngineErrorSource,
}

#[derive(Debug)]
enum EngineErrorSource {
    Backend(Box<dyn Error + Send + Sync>),
    Io(io::Error),
    Request(String),
    Cancelled,
    DeadlineExceeded,
}

impl EngineError {
    /// Preserves an execution diagnostic without adding a context prefix.
    pub fn backend(source: impl Error + Send + Sync + 'static) -> Self {
        Self::with_backend("", source)
    }

    /// Preserves an execution error and its source under an operation's context.
    pub fn with_backend(context: &'static str, source: impl Error + Send + Sync + 'static) -> Self {
        Self {
            context,
            source: EngineErrorSource::Backend(Box::new(source)),
        }
    }

    /// Preserves an I/O error under an operation's context.
    pub fn io(context: &'static str, source: io::Error) -> Self {
        Self {
            context,
            source: EngineErrorSource::Io(source),
        }
    }

    /// Describes a request the engine could not accept.
    pub fn request(context: &'static str, detail: impl Into<String>) -> Self {
        Self {
            context,
            source: EngineErrorSource::Request(detail.into()),
        }
    }

    /// The caller cancelled the operation.
    pub const fn cancelled(context: &'static str) -> Self {
        Self {
            context,
            source: EngineErrorSource::Cancelled,
        }
    }

    /// The operation reached its deadline.
    pub const fn deadline_exceeded(context: &'static str) -> Self {
        Self {
            context,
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
            EngineErrorSource::Backend(source) => Some(source.as_ref()),
            EngineErrorSource::Io(source) => Some(source),
            EngineErrorSource::Request(_)
            | EngineErrorSource::Cancelled
            | EngineErrorSource::DeadlineExceeded => None,
        }
    }
}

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
