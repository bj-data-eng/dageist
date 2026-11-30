//! Replies preserve the distinction between a rejection and an engine fault.

use serde::{Deserialize, Serialize};

use crate::polars::QueryError;

use super::{ModelError, WireEngineError};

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

impl<V, R> WireResult<V, R> {
    pub(super) fn from_query<T, E>(
        result: Result<T, QueryError<E>>,
        success: impl FnOnce(T) -> Result<V, ModelError>,
        rejection: impl FnOnce(E) -> Result<R, ModelError>,
    ) -> Result<Self, ModelError> {
        match result {
            Ok(value) => success(value).map(Self::Value),
            Err(QueryError::Rejected(error)) => rejection(error).map(Self::Rejected),
            Err(QueryError::Engine(error)) => Ok(Self::Engine(WireEngineError::from_model(&error))),
        }
    }

    /// Reconstructs the value, domain rejection, or operational engine failure.
    ///
    /// # Errors
    ///
    /// Returns a model error if the wire value or the wire rejection is invalid.
    pub fn into_query<T, E>(
        self,
        success: impl FnOnce(V) -> Result<T, ModelError>,
        rejection: impl FnOnce(R) -> Result<E, ModelError>,
    ) -> Result<Result<T, QueryError<E>>, ModelError> {
        match self {
            Self::Value(value) => success(value).map(Ok),
            Self::Rejected(error) => rejection(error).map(|error| Err(QueryError::Rejected(error))),
            Self::Engine(error) => Ok(Err(QueryError::Engine(error.into_model()))),
        }
    }
}
