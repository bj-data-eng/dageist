//! Diagnostics from argument admission and building a document operation.

use std::borrow::Cow;

use crate::limits::LimitExceeded;
use crate::polars::{DurationError, PatternError};
use crate::{EngineError, TimeZoneError};

/// Why an entry could not be built.
#[derive(Debug)]
pub enum BuildError {
    /// A required argument was not given.
    Missing {
        /// The parameter's name.
        parameter: Cow<'static, str>,
    },
    /// An argument of another kind was given.
    WrongKind {
        /// The parameter's name.
        parameter: Cow<'static, str>,
        /// What the parameter takes.
        expected: Cow<'static, str>,
        /// What it was given.
        found: Cow<'static, str>,
    },
    /// A string that is not one of the parameter's options.
    UnknownChoice {
        /// The parameter's name.
        parameter: Cow<'static, str>,
        /// The string given.
        word: String,
    },
    /// An argument for a name the entry has no parameter of.
    UnknownParameter {
        /// The name given.
        parameter: String,
    },
    /// Two arguments for the same parameter.
    Repeated {
        /// The parameter's name.
        parameter: Cow<'static, str>,
    },
    /// An argument for a parameter that stays at its default.
    Held {
        /// The parameter's name.
        parameter: Cow<'static, str>,
        /// Why it stays at its default.
        reason: Cow<'static, str>,
    },
    /// An integer outside the range its parameter takes, as Python's binding refuses it.
    OutOfRange {
        /// The parameter's name.
        parameter: Cow<'static, str>,
        /// What the parameter takes.
        expected: Cow<'static, str>,
    },
    /// A method of a `when`/`then`/`otherwise` expression that cannot follow the state of the
    /// expression it was given, such as a `then` after a `then`.
    OutOfOrder {
        /// The state the method needs, such as `then`.
        expected: Cow<'static, str>,
        /// The state it was given.
        found: Cow<'static, str>,
    },
    /// A pattern that Polars cannot compile as a regular expression.
    NotAPattern {
        /// The parameter's name.
        parameter: Cow<'static, str>,
        /// What Polars said of it.
        error: PatternError,
    },
    /// A time zone that Polars does not read.
    NotATimeZone {
        /// The parameter's name.
        parameter: Cow<'static, str>,
        /// What Polars said of it.
        error: TimeZoneError,
    },
    /// A duration string that Polars does not read, or cannot hold.
    NotADuration {
        /// The parameter's name.
        parameter: Cow<'static, str>,
        /// What Polars said of it.
        error: DurationError,
    },
    /// A `Datetime` built with time unit `ns` that is out of range for it, or with a component that
    /// is not a literal: Polars unwraps its conversion and panics on it.
    NanosecondDatetime(String),
    /// A count or a length given as a literal that exceeds a limit of one call, which Polars
    /// panics on.
    OverLimit {
        /// The parameter that holds the count or the length.
        parameter: Cow<'static, str>,
        /// What the call asks for, and the limit it exceeds.
        exceeded: LimitExceeded,
    },
    /// The engine rejected the arguments when it built the call.
    Rejected(EngineError),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing { parameter } => {
                write!(formatter, "Required parameter `{parameter}` is not set")
            }
            Self::WrongKind {
                parameter,
                expected,
                found,
            } => write!(formatter, "`{parameter}` takes {expected}, not {found}"),
            Self::UnknownChoice { parameter, word } => {
                write!(formatter, "`{parameter}` has no option {word:?}")
            }
            Self::UnknownParameter { parameter } => {
                write!(formatter, "Unknown parameter `{parameter}`")
            }
            Self::Repeated { parameter } => {
                write!(formatter, "`{parameter}` is given more than once")
            }
            Self::Held { parameter, reason } => write!(
                formatter,
                "`{parameter}` stays at its default: {reason}. Remove the argument"
            ),
            Self::OutOfRange {
                parameter,
                expected,
            } => write!(formatter, "`{parameter}` takes {expected}"),
            Self::OutOfOrder { expected, found } => {
                write!(formatter, "expected {expected}, found {found}")
            }
            Self::NotAPattern { parameter, error } => {
                write!(
                    formatter,
                    "`{parameter}` is not a valid regular expression: {error}"
                )
            }
            Self::NotATimeZone { parameter, error } => {
                write!(formatter, "`{parameter}` is not a valid time zone: {error}")
            }
            Self::NotADuration { parameter, error } => {
                write!(
                    formatter,
                    "`{parameter}` is not a valid duration string: {error}"
                )
            }
            Self::NanosecondDatetime(reason) => formatter.write_str(reason),
            // The limit's words name the method and the parameter they bound.
            Self::OverLimit { exceeded, .. } => write!(formatter, "{exceeded}"),
            Self::Rejected(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotAPattern { error, .. } => Some(error),
            Self::NotADuration { error, .. } => Some(error),
            Self::NotATimeZone { error, .. } => Some(error),
            Self::OverLimit { exceeded, .. } => Some(exceeded),
            Self::Rejected(error) => Some(error),
            _ => None,
        }
    }
}
