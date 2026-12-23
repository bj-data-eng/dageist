//! The neutral request, answer and diagnostic of a range question.

use std::{error::Error, fmt};

use crate::{Dtype, LiteralValue, TimeUnit};

/// The largest column in the engine's 32-bit index build.
pub const MAX_RANGE_VALUES: u64 = u32::MAX as u64;

/// A range argument, distinguished by whether the author supplied a constant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RangeBound<T> {
    /// The call leaves the argument out, so its default applies.
    Omitted,
    /// The call supplies an expression whose value the question cannot establish.
    Dynamic,
    /// The call supplies a constant the question can try.
    Constant(T),
}

/// Which endpoints a range includes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeClosed {
    /// Include both endpoints.
    Both,
    /// Include the start.
    Left,
    /// Include the end.
    Right,
    /// Exclude both endpoints.
    None,
}

/// How a datetime constructor resolves an ambiguous local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeAmbiguity {
    /// Refuse the ambiguous time.
    Raise,
    /// Use the earlier instant.
    Earliest,
    /// Use the later instant.
    Latest,
    /// Return a null for the ambiguous time.
    Null,
}

/// The required arguments of a calendar date or datetime constructor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateParts {
    /// Calendar year.
    pub year: Box<TemporalConstant>,
    /// Month of the year.
    pub month: Box<TemporalConstant>,
    /// Day of the month.
    pub day: Box<TemporalConstant>,
}

/// The optional clock arguments of a time or datetime constructor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimeParts {
    /// Hour of the day.
    pub hour: Option<Box<TemporalConstant>>,
    /// Minute of the hour.
    pub minute: Option<Box<TemporalConstant>>,
    /// Second of the minute.
    pub second: Option<Box<TemporalConstant>>,
    /// Microsecond of the second.
    pub microsecond: Option<Box<TemporalConstant>>,
}

/// A literal or temporal constructor that can be evaluated without input rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalConstant {
    /// A literal that may request a strict cast.
    Literal {
        /// The authored literal.
        value: LiteralValue,
        /// The requested cast, when supplied.
        dtype: Option<Dtype>,
        /// Whether the call asks for Python objects.
        allow_object: bool,
    },
    /// A date constructor.
    Date(DateParts),
    /// A datetime constructor.
    Datetime {
        /// Calendar arguments.
        date: DateParts,
        /// Clock arguments.
        time: TimeParts,
        /// The authored tick unit, when supplied.
        time_unit: Option<TimeUnit>,
        /// The authored zone spelling, when supplied.
        time_zone: Option<String>,
        /// The authored choice for ambiguous times, when supplied.
        ambiguous: Option<RangeAmbiguity>,
    },
    /// A time constructor.
    Time(TimeParts),
}

/// Arguments shared by the three temporal range functions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalRange {
    /// The start of the range.
    pub start: RangeBound<Box<TemporalConstant>>,
    /// The end of the range.
    pub end: RangeBound<Box<TemporalConstant>>,
    /// The authored interval, when supplied.
    pub interval: Option<String>,
    /// The authored closure, when supplied.
    pub closed: Option<RangeClosed>,
    /// Whether the call asks to run eagerly.
    pub eager: bool,
    /// Whether the range is made for each row, as `date_ranges`, `datetime_ranges` and
    /// `time_ranges` make it: a null bound, or a `Time` outside one day, then gives a null row,
    /// which the function of one range refuses.
    pub for_each_row: bool,
}

/// The authored information needed to count a range or a repeat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RangeRequest {
    /// A range of integers.
    Integer {
        /// The authored start or the only bound.
        start: RangeBound<i64>,
        /// The authored end, when present.
        end: RangeBound<i64>,
        /// The authored step, when supplied.
        step: Option<i64>,
        /// The requested integer dtype, when supplied.
        dtype: Option<Dtype>,
    },
    /// A fixed number of samples evenly spaced between two bounds.
    LinearSpace {
        /// The number of samples.
        samples: RangeBound<i64>,
    },
    /// A value repeated a given number of times.
    Repeat {
        /// The number of repeats.
        count: RangeBound<i64>,
    },
    /// A range of dates.
    Date(TemporalRange),
    /// A range of datetimes.
    Datetime {
        /// Range bounds and closure.
        range: TemporalRange,
        /// The authored tick unit, when supplied.
        time_unit: Option<TimeUnit>,
        /// The authored zone spelling, when supplied.
        time_zone: Option<String>,
    },
    /// A range of times.
    Time(TemporalRange),
}

/// The length that can be established without input rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeCount {
    /// The exact number of values.
    Exact(u64),
    /// The inputs or bounded probe do not determine a count.
    Unknown,
}

/// The bound named by an integer range diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeEndpoint {
    /// Where the range starts.
    Start,
    /// Where the range ends.
    End,
}

/// A range or repeat refused independently of its input rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RangeError {
    /// An integer range has a zero step.
    ZeroStep,
    /// The chosen dtype is not an integer dtype.
    IntegerDtype(Dtype),
    /// A constant bound does not fit the range's dtype.
    BoundOutsideDtype {
        /// The bound which does not fit.
        endpoint: RangeEndpoint,
        /// Its authored value.
        value: i64,
        /// The dtype requested by the range.
        dtype: Dtype,
        /// The least value of that dtype.
        least: i128,
        /// The greatest value the count can use.
        most: i128,
    },
    /// The number of values exceeds the build's column length limit.
    TooManyValues(u64),
    /// Linear spacing asks for a negative number of samples.
    NegativeSamples(i64),
    /// A value is repeated a negative number of times.
    NegativeRepeats(i64),
    /// A temporal interval is zero or negative.
    NonPositiveInterval,
    /// A date interval contains less than a full day.
    DateInterval(String),
    /// A time range uses a calendar unit.
    TimeIntervalUnit(&'static str),
    /// The interval would round down to zero at the requested precision.
    IntervalBelowUnit {
        /// The authored interval.
        interval: String,
        /// The unit the interval is counted in.
        unit: TimeUnit,
    },
    /// A `Datetime` built with time unit `ns` that is out of range for it, or with a
    /// component that is not a literal: Polars unwraps its conversion and panics on it.
    NanosecondDatetime(String),
    /// The diagnostic from the native dtype conversion or range probe.
    Polars(String),
}

impl fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroStep => formatter.write_str("step must not be zero"),
            Self::IntegerDtype(dtype) => {
                write!(formatter, "a range of {dtype} is not a range of integers")
            }
            Self::BoundOutsideDtype {
                endpoint,
                value,
                dtype,
                least,
                most,
            } => {
                let name = match endpoint {
                    RangeEndpoint::Start => "start",
                    RangeEndpoint::End => "end",
                };
                write!(
                    formatter,
                    "the {name} {value} is not an integer that {dtype} holds, which are from {least} to {most}"
                )
            }
            Self::TooManyValues(count) => write!(
                formatter,
                "{count} values are more than Polars holds in a column, which is at most {MAX_RANGE_VALUES}"
            ),
            Self::NegativeSamples(count) => {
                write!(
                    formatter,
                    "num_samples must be a non-negative integer, got {count}"
                )
            }
            Self::NegativeRepeats(count) => {
                write!(formatter, "n must not be negative, got {count}")
            }
            Self::NonPositiveInterval => formatter
                .write_str("`interval` must be positive: write a duration longer than zero"),
            Self::DateInterval(string) => write!(
                formatter,
                "`interval` input for `date_range` must consist of full days, got: {string}"
            ),
            Self::TimeIntervalUnit(unit) => {
                write!(
                    formatter,
                    "invalid interval unit for time_range: found '{unit}'"
                )
            }
            Self::IntervalBelowUnit { interval, unit } => write!(
                formatter,
                "interval {interval} is too small for time unit {} and was rounded down to zero",
                unit.to_ascii()
            ),
            Self::NanosecondDatetime(reason) | Self::Polars(reason) => formatter.write_str(reason),
        }
    }
}

impl Error for RangeError {}
