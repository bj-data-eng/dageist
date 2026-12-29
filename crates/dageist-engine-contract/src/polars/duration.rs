//! The neutral receiver, use and diagnostic of a duration question.

use std::fmt;

use crate::{Dtype, TimeUnit};

/// What a duration is read against: the receiver of a method that offsets, truncates or rounds a
/// `Date` or `Datetime`, with its time unit and time zone when known, or the key a rolling window
/// follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalDtype {
    /// A `Date`.
    Date,
    /// A `Datetime` in the given time unit and optional time zone.
    Datetime(TimeUnit, Option<String>),
    /// An `Int32` or `Int64` key, whose window counts rows, as `2i` does.
    Counted,
    /// Use a `Datetime` in nanoseconds where the receiver is unknown.
    Unknown,
}

impl TemporalDtype {
    /// What the length of a rolling window is read against, by the dtype of the key it follows:
    /// `None` where the key is known and is not `Int32`, `Int64`, `Date` or `Datetime`, which no
    /// length is asked of, since the tables refuse every such key whatever the length is; the
    /// unknown receiver where the key is not known.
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

/// Why a string is no duration string, in the words Polars gives.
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

    /// What Polars says of the string: what it expected and did not find.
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

/// The method a duration string is given to, which is asked whether it parses the string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationUse {
    /// `dt.offset_by`: the offset a `Date` or `Datetime` is shifted by.
    Offset,
    /// `dt.truncate`: the length of the periods whose start a `Date` or `Datetime` is truncated to.
    Truncate,
    /// `dt.round`: the length of the periods a `Date` or `Datetime` is rounded to the nearest of.
    Round,
    /// A rolling method over a time-based window: the length of the window that follows a key.
    /// The key decides what the string may be: a count of rows in `i` where it is an integer, and
    /// a duration of the other units where it is a `Date` or a `Datetime`. It is positive.
    Window,
    /// An exponentially weighted method by a key (`ewm_mean_by`): the `half_life`, in which a
    /// weight falls to a half, which follows a key as a window's length does. It is a constant
    /// duration, as Polars reads it: no month, quarter or year, and for a time-zone-aware key no
    /// week and no day either, and it is not negative.
    HalfLife,
    /// `join_asof`: the `tolerance`, the largest distance of two matched keys of a `Date`,
    /// `Datetime`, `Duration` or `Time`. Polars reads it without a month, quarter or year and
    /// takes the absolute value of a negative one, which the engine refuses.
    Tolerance,
    /// `LazyFrame.rolling` and `Expr.rolling`: the `period`, the length of each window of a
    /// `Date`, `Datetime` or integer index. It is positive and an integer count of the time units
    /// of the index.
    RollingPeriod,
    /// `LazyFrame.rolling` and `Expr.rolling`: the `offset` of each window from its row, of any
    /// sign and an integer count of the time units of the index.
    RollingOffset,
    /// `LazyFrame.group_by_dynamic`: the `every`, the interval between the starts of its windows.
    /// It is positive and an integer count of the time units of the index.
    DynamicEvery {
        /// Whether the windows start where `every` truncates the index, as where `start_by` is
        /// `window`, which refuses `every` of months, weeks, days and shorter units together.
        aligned: bool,
    },
    /// `LazyFrame.group_by_dynamic`: the `period`, the length of each window. It is not negative
    /// and an integer count of the time units of the index.
    DynamicPeriod,
    /// `LazyFrame.group_by_dynamic`: the `offset` of the window starts, of any sign and an integer
    /// count of the time units of the index.
    DynamicOffset,
}

impl DurationUse {
    /// Whether the length follows a key, whose dtype decides what the string may be, and not the
    /// value the call follows: a window's length and a half-life.
    #[must_use]
    pub const fn follows_a_key(self) -> bool {
        matches!(self, Self::Window | Self::HalfLife)
    }

    /// Whether the length is read against the index column of the windows, whose dtype decides
    /// what the string may be, and not against the value the call follows: the `period` and the
    /// `offset` of `rolling`, and the durations of `group_by_dynamic`.
    #[must_use]
    pub const fn follows_an_index(self) -> bool {
        matches!(
            self,
            Self::RollingPeriod
                | Self::RollingOffset
                | Self::DynamicEvery { .. }
                | Self::DynamicPeriod
                | Self::DynamicOffset
        )
    }
}
