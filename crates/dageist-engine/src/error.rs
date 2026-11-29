//! The engine's error type.

use std::error::Error;
use std::fmt;
use std::io;

use polars::error::PolarsError;

/// An operation the engine could not complete.
#[derive(Debug)]
pub struct EngineError {
    context: &'static str,
    source: EngineErrorSource,
}

#[derive(Debug)]
enum EngineErrorSource {
    Polars(PolarsError),
    Io(io::Error),
    Request(String),
    Cancelled,
    DeadlineExceeded,
}

impl EngineError {
    pub(crate) fn backend(source: PolarsError) -> Self {
        Self::polars("", source)
    }

    pub(crate) fn polars(context: &'static str, source: PolarsError) -> Self {
        Self {
            context,
            source: EngineErrorSource::Polars(source),
        }
    }

    pub(crate) fn io(context: &'static str, source: io::Error) -> Self {
        Self {
            context,
            source: EngineErrorSource::Io(source),
        }
    }

    pub(crate) fn request(context: &'static str, detail: impl Into<String>) -> Self {
        Self {
            context,
            source: EngineErrorSource::Request(detail.into()),
        }
    }

    pub(crate) const fn cancelled(context: &'static str) -> Self {
        Self {
            context,
            source: EngineErrorSource::Cancelled,
        }
    }

    pub(crate) const fn deadline_exceeded(context: &'static str) -> Self {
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
            EngineErrorSource::Polars(source) if self.context.is_empty() => source.fmt(f),
            EngineErrorSource::Polars(source) => write!(f, "{}: {source}", self.context),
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
            EngineErrorSource::Polars(source) => Some(source),
            EngineErrorSource::Io(source) => Some(source),
            EngineErrorSource::Request(_)
            | EngineErrorSource::Cancelled
            | EngineErrorSource::DeadlineExceeded => None,
        }
    }
}
