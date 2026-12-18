//! Neutral diagnostics for literal and date questions.

use std::fmt;

/// Why Polars could not resolve or cast a literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralError {
    reason: String,
}

impl LiteralError {
    /// The reason reported by the probe.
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

impl fmt::Display for LiteralError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.reason())
    }
}

impl std::error::Error for LiteralError {}

/// Why Polars could not parse a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateParseError {
    reason: String,
}

impl DateParseError {
    /// Records the reason given by a backend.
    #[must_use]
    pub fn new(reason: String) -> Self {
        Self { reason }
    }

    /// The reason reported by the probe.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for DateParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.reason())
    }
}

impl std::error::Error for DateParseError {}
