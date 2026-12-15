//! How a failed command is told to the view: a closed list of kinds the view
//! decides on, and the message that says in words what went wrong.

use dageist_editor::document::RunError;
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::QueryError;
use serde::Serialize;

/// What a failed command ended in, a closed list the view decides on instead
/// of reading the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// The document has no step of the name asked for.
    NoSuchStep,
    /// A step before the one asked for was refused, so the one asked for was
    /// not run.
    NotRun,
    /// The step asked for was refused.
    Refused,
    /// More was asked for than the window of a command holds.
    Limit,
    /// The document is at another revision than the one the request was made for.
    Stale,
    /// The request names an entry or a parameter the catalogue lacks, or a way
    /// down to an expression that starts at no position of a step. A position
    /// or a dtype that the engine has no word for is not an argument at all, and
    /// Tauri and the bridge refuse it as one.
    UnknownName,
    /// Anything else: the command could not do what it was asked.
    Failed,
    /// The command failed because the engine stopped, or a handle it held belonged to an
    /// engine that ended. Asking the engine to start again, or asking again, can succeed.
    EngineStopped,
    /// The command failed because the engine ran out of memory: the worker passed the memory it
    /// is launched to stop at, and ended. Asking the engine to start again can succeed, and the
    /// same work can run out of memory again.
    EngineOutOfMemory,
    /// The command failed because Polars panicked on it. The worker answered with Polars'
    /// message and finished, and the next request meets another, so there is nothing to start
    /// again: the same work panics Polars again, and only a person asks it again.
    EnginePanicked,
    /// The engine cannot be started: it is incompatible with the application, or lacks what the
    /// application needs. Asking again cannot help.
    EngineUnavailable,
}

#[cfg(test)]
impl ErrorKind {
    /// Every kind, in the order the contract lists them, for the vocabulary
    /// snapshot.
    pub(crate) const ALL: [Self; 11] = [
        Self::NoSuchStep,
        Self::NotRun,
        Self::Refused,
        Self::Limit,
        Self::Stale,
        Self::UnknownName,
        Self::Failed,
        Self::EngineStopped,
        Self::EngineOutOfMemory,
        Self::EnginePanicked,
        Self::EngineUnavailable,
    ];
}

/// A failed command, as presented to the view: its kind, and the message that
/// says what went wrong in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorView {
    kind: ErrorKind,
    message: String,
}

impl ErrorView {
    /// A failure of no particular kind.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self::of(ErrorKind::Failed, message)
    }

    /// A failure of `kind`.
    pub(crate) fn of(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub(crate) fn with_context(mut self, operation: &str) -> Self {
        self.message = format!("{operation}: {}", self.message);
        self
    }
}

impl From<QueryError<EngineError>> for ErrorView {
    fn from(error: QueryError<EngineError>) -> Self {
        match error {
            QueryError::Rejected(error) => {
                let kind = if error.limit().is_some() {
                    ErrorKind::Limit
                } else {
                    ErrorKind::Failed
                };
                Self::of(kind, error.to_string())
            }
            QueryError::Engine(error) => error.into(),
        }
    }
}

impl From<EngineError> for ErrorView {
    fn from(error: EngineError) -> Self {
        Self::from(&error)
    }
}

impl From<&EngineError> for ErrorView {
    fn from(error: &EngineError) -> Self {
        Self::of(engine_error_kind(error), error.to_string())
    }
}

impl From<RunError> for ErrorView {
    fn from(error: RunError) -> Self {
        let kind = match &error {
            RunError::Planning(_) => ErrorKind::Failed,
            RunError::Engine(error) => engine_error_kind(error),
        };
        Self::of(kind, format!("step document execution failed: {error}"))
    }
}

fn engine_error_kind(error: &EngineError) -> ErrorKind {
    if error.limit().is_some() {
        ErrorKind::Limit
    } else if error.is_out_of_memory() {
        ErrorKind::EngineOutOfMemory
    } else if error.is_panicked() {
        ErrorKind::EnginePanicked
    } else if error.is_engine_ended() {
        ErrorKind::EngineStopped
    } else if error.is_unavailable() {
        ErrorKind::EngineUnavailable
    } else {
        ErrorKind::Failed
    }
}

#[cfg(test)]
mod tests;
