//! The neutral receiver, use and diagnostic of a duration question.

use std::fmt;

use crate::TimeUnit;

/// The receiver of a duration, with its unit and zone when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MomentDtype {
    /// A date without a time of day.
    Date,
    /// A datetime in the given unit and optional time zone.
    Datetime(TimeUnit, Option<String>),
    /// A whole number of 32 or 64 bits, which a window counts rows of, as `2i` does.
    Counted,
    /// Use a nanosecond datetime where the receiver is unknown.
    Unknown,
}

/// Why a text is no duration, in the words Polars gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DurationError {
    reason: String,
}

impl DurationError {
    /// Records the reason given by a backend.
    #[must_use]
    pub fn new(reason: String) -> Self {
        Self { reason }
    }

    /// What Polars says of the text: what it expected and did not find.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for DurationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl std::error::Error for DurationError {}

/// The method a duration string is given to, which is asked whether it reads the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationUse {
    /// `dt.offset_by`: the amount a moment is moved by.
    Offset,
    /// `dt.truncate`: the length of the periods a moment is cut to the start of.
    Cut,
    /// `dt.round`: the length of the periods a moment is rounded to the nearest of.
    Round,
    /// A rolling method of a length of time: the length of the window that follows a key. The key
    /// decides what the text may be: a count of rows in `i` where it is a whole number, and a
    /// length of time of the other units where it is a date or a moment. It is more than nothing.
    Window,
}
