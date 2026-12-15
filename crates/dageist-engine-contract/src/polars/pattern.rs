//! Neutral diagnostics for pattern questions.

use std::fmt;

/// Why a string is no pattern, or no JSON path, in the words Polars gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError {
    reason: String,
}

impl PatternError {
    /// What Polars says of the string: where the regular expression or the path goes wrong and how.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Records the reason given by a backend.
    #[must_use]
    pub fn new(reason: String) -> Self {
        Self { reason }
    }
}

impl fmt::Display for PatternError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl std::error::Error for PatternError {}
