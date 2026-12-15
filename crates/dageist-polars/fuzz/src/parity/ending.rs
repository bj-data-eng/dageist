//! How a worker that ended did, told from what it left: the status it exited with and what it
//! printed.
//!
//! The worker answers a panic of Polars that unwinds to the thread of a native question, and ends
//! the process, from the hook it installs, on any other panic: one in dageist's own code, and one
//! raised on a thread the worker does not run a question on. It exits with a status of its own and
//! the panic on its standard error. An abort, a fault and the end of the memory it is allowed leave
//! no panic. A panic is of Polars only where the location it names is in the source of Polars that
//! dageist builds, `vendor/polars`, and an end of any other kind is not told as one.

use std::fmt;
use std::sync::Arc;

use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::EngineError;

/// The status the worker exits with on a panic.
const PANIC_STATUS: i32 = 70;
/// The words the worker's standard error opens a panic with, and those the panic's own report
/// opens with, which name where it happened.
const PANIC_MARK: &str = "panic: ";
const PANIC_AT: &str = "panicked at ";
/// The source of Polars that dageist builds, which the location of a panic of Polars names.
const POLARS_SOURCE: &str = "vendor/polars/";
/// How many lines of the panic's message are kept.
const MESSAGE_LINES: usize = 3;
/// How many characters of what the worker printed are kept where no panic is in it.
const STDERR_CHARS: usize = 300;

/// How a worker ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ending {
    /// It ended on a panic whose location is in the source of Polars.
    PolarsPanic { location: String, message: String },
    /// It ended on a panic whose location is not: dageist's own code, or the language's.
    OtherPanic { location: String, message: String },
    /// It ended with another status, or with none, or with no panic printed.
    Other { status: Option<i32>, said: String },
}

impl Ending {
    /// How a worker ended that exited with `status` and printed `stderr`.
    pub(super) fn of(status: Option<i32>, stderr: &[u8]) -> Self {
        let text = String::from_utf8_lossy(stderr);
        let panic = (status == Some(PANIC_STATUS))
            .then(|| text.split_once(PANIC_MARK))
            .flatten();
        let Some((_, panic)) = panic else {
            let said = text.trim();
            return Self::Other {
                status,
                said: said.chars().take(STDERR_CHARS).collect(),
            };
        };
        let report = panic.strip_prefix(PANIC_AT).unwrap_or(panic);
        let mut lines = report.lines();
        let location = lines
            .next()
            .unwrap_or_default()
            .trim_end_matches(':')
            .to_owned();
        let message = lines.take(MESSAGE_LINES).collect::<Vec<_>>().join(" ");
        let path = location.replace('\\', "/");
        if path
            .match_indices(POLARS_SOURCE)
            .any(|(start, _)| start == 0 || path.as_bytes()[start - 1] == b'/')
        {
            Self::PolarsPanic { location, message }
        } else {
            Self::OtherPanic { location, message }
        }
    }

    /// How the worker ended that an engine error says ended it, or `None` where it says that of no
    /// worker that exited.
    pub(super) fn of_error(error: &EngineError) -> Option<Self> {
        let failure = std::error::Error::source(error)?.downcast_ref::<Arc<WorkerFailure>>()?;
        let WorkerFailure::Exited { status, stderr } = failure.underlying() else {
            return None;
        };
        Some(Self::of(status.and_then(|status| status.code()), stderr))
    }

    /// Whether Polars panicked.
    pub(super) const fn is_polars(&self) -> bool {
        matches!(self, Self::PolarsPanic { .. })
    }

    /// Whether the panic that ended the worker was raised in dageist's own code, which is a fault
    /// of dageist and no way an application's engine meets Polars.
    pub(super) const fn is_dageist_panic(&self) -> bool {
        matches!(self, Self::OtherPanic { .. })
    }
}

impl fmt::Display for Ending {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PolarsPanic { location, message } => {
                write!(formatter, "a panic of Polars at {location}: {message}")
            }
            Self::OtherPanic { location, message } => {
                write!(formatter, "a panic outside Polars at {location}: {message}")
            }
            Self::Other { status, said } => match status {
                Some(status) => write!(formatter, "status {status} with {said:?} printed"),
                None => write!(
                    formatter,
                    "no status, signalled or closed, with {said:?} printed"
                ),
            },
        }
    }
}
