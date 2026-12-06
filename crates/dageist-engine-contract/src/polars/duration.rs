//! The neutral receiver, use and diagnostic of a duration question.

use std::fmt;

use crate::{Dtype, TimeUnit};

/// What a duration is read against: the receiver of a method that moves, cuts or rounds a moment,
/// with its unit and zone when known, or the key a rolling window follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MomentDtype {
    /// A date without a time of day.
    Date,
    /// A datetime in the given unit and optional time zone.
    Datetime(TimeUnit, Option<String>),
    /// A key that is a whole number of 32 or 64 bits, no moment, whose window counts rows, as `2i`
    /// does.
    Counted,
    /// Use a nanosecond datetime where the receiver is unknown.
    Unknown,
}

impl MomentDtype {
    /// What the length of a rolling window is read against, by the dtype of the key it follows:
    /// none where the key is known and is no whole number of 32 or 64 bits, no date and no moment,
    /// which no length is asked of, since the tables refuse every such key whatever the length is;
    /// the unknown receiver where the key is not known.
    #[must_use]
    pub fn of_a_window_key(key: Option<&Dtype>) -> Option<Self> {
        match key {
            None => Some(Self::Unknown),
            Some(Dtype::Int32 | Dtype::Int64 | Dtype::UInt32 | Dtype::UInt64) => {
                Some(Self::Counted)
            }
            Some(Dtype::Date) => Some(Self::Date),
            Some(Dtype::Datetime(unit, zone)) => Some(Self::Datetime(*unit, zone.clone())),
            Some(_) => None,
        }
    }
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
    /// An exponentially weighted method of a length of time: the length in which a weight falls to
    /// a half, which follows a key as a window's does. It is a constant length, as Polars reads
    /// it: no month, quarter or year, and for a key in a time zone no week and no day either, and
    /// it is not below nothing.
    HalfLife,
}

impl DurationUse {
    /// Whether the length follows a key, whose dtype decides what the text may be, and not the
    /// value the call follows: a window's length and a half-life.
    #[must_use]
    pub const fn follows_a_key(self) -> bool {
        matches!(self, Self::Window | Self::HalfLife)
    }
}
