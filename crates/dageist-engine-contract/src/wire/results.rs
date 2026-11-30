//! Replies preserve the distinction between a rejection and an engine fault.

use serde::{Deserialize, Serialize};

use super::WireEngineError;

/// The result of a typed operation or pure question.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireResult<T, E> {
    /// A result produced by the requested operation.
    Value(T),
    /// An ordinary rejection in the operation's own domain.
    Rejected(E),
    /// An engine failure that interrupted the operation.
    Engine(WireEngineError),
}
