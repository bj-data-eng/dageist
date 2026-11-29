//! Counting ranges and repeats from authored constants.

use std::error::Error;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use polars::prelude::{
    AnyValue, Duration, Expr, IntoLazy, NamedFrom, Series, TimeUnit as NativeTimeUnit,
};

use crate::catalog::{self, Argument, Build, time_of_day};
use crate::document::polars_types::try_to_polars_dtype;
use crate::document::{Dtype, LiteralValue, TimeUnit};

use super::literal::literal_argument;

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
    /// A time-of-day constructor.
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
}

/// The authored information needed to count a range or a repeat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RangeRequest {
    /// A range of whole numbers.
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
    /// A range of calendar dates.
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
    /// A range of times of day.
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
    /// The chosen dtype does not hold whole numbers.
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
    /// A clock range uses a calendar unit.
    TimeIntervalUnit(&'static str),
    /// The interval would round down to zero at the requested precision.
    IntervalBelowUnit {
        /// The authored interval.
        interval: String,
        /// The unit the interval is counted in.
        unit: TimeUnit,
    },
    /// The diagnostic from the native dtype conversion or range probe.
    Polars(String),
}

impl fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroStep => formatter.write_str("step must not be zero"),
            Self::IntegerDtype(dtype) => {
                write!(formatter, "a range of {dtype} is no range of whole numbers")
            }
            Self::BoundOutsideDtype { endpoint, value, dtype, least, most } => {
                let name = match endpoint {
                    RangeEndpoint::Start => "start",
                    RangeEndpoint::End => "end",
                };
                write!(
                    formatter,
                    "the {name} {value} is no whole number {dtype} holds, which are from {least} to {most}"
                )
            }
            Self::TooManyValues(count) => write!(
                formatter,
                "{count} values are more than Polars holds in a column, which is at most {MOST_HELD}"
            ),
            Self::NegativeSamples(count) => {
                write!(formatter, "num_samples must be a non-negative integer, got {count}")
            }
            Self::NegativeRepeats(count) => {
                write!(formatter, "n must not be negative, got {count}")
            }
            Self::NonPositiveInterval => formatter.write_str(
                "`interval` must be positive: Polars refuses an interval of nothing or below nothing, \
                 unless the end is before the start, where it gives no value",
            ),
            Self::DateInterval(text) => write!(
                formatter,
                "`interval` input for `date_range` must consist of full days, got: {text}"
            ),
            Self::TimeIntervalUnit(unit) => {
                write!(formatter, "invalid interval unit for time_range: found '{unit}'")
            }
            Self::IntervalBelowUnit { interval, unit } => write!(
                formatter,
                "interval {interval} is too small for time unit {} and was rounded down to zero",
                unit_word(*unit)
            ),
            Self::Polars(reason) => formatter.write_str(reason),
        }
    }
}

impl Error for RangeError {}

/// The most temporal values the engine asks Polars to make to establish a count.
const MOST_ASKED: u128 = 1_000_000;
/// The largest column in the engine's 32-bit index build.
const MOST_HELD: u64 = u32::MAX as u64;

/// Counts a range from authored constants and the range's defaults.
///
/// # Errors
///
/// Returns the refusal of an invalid step, bound, interval or native probe.
pub fn range_count(request: &RangeRequest) -> Result<RangeCount, RangeError> {
    match request {
        RangeRequest::Integer {
            start,
            end,
            step,
            dtype,
        } => whole_numbers(
            start,
            end,
            step.unwrap_or(1),
            dtype.as_ref().unwrap_or(&Dtype::Int64),
        ),
        RangeRequest::LinearSpace { samples } => times(samples, RangeError::NegativeSamples),
        RangeRequest::Repeat { count } => times(count, RangeError::NegativeRepeats),
        RangeRequest::Date(range) => moments(TemporalKind::Date, range, None, None),
        RangeRequest::Datetime {
            range,
            time_unit,
            time_zone,
        } => moments(
            TemporalKind::Datetime,
            range,
            *time_unit,
            time_zone.as_deref(),
        ),
        RangeRequest::Time(range) => moments(TemporalKind::Time, range, None, None),
    }
}

fn held(count: u64) -> Result<RangeCount, RangeError> {
    if count > MOST_HELD {
        Err(RangeError::TooManyValues(count))
    } else {
        Ok(RangeCount::Exact(count))
    }
}

fn times(
    count: &RangeBound<i64>,
    negative: fn(i64) -> RangeError,
) -> Result<RangeCount, RangeError> {
    match count {
        RangeBound::Constant(number) if *number < 0 => Err(negative(*number)),
        RangeBound::Constant(number) => held(number.unsigned_abs()),
        RangeBound::Omitted | RangeBound::Dynamic => Ok(RangeCount::Unknown),
    }
}

fn limits_of(dtype: &Dtype) -> Option<(i128, i128)> {
    Some(match dtype {
        Dtype::Int8 => (i128::from(i8::MIN), i128::from(i8::MAX)),
        Dtype::Int16 => (i128::from(i16::MIN), i128::from(i16::MAX)),
        Dtype::Int32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
        Dtype::Int64 => (i128::from(i64::MIN), i128::from(i64::MAX)),
        Dtype::Int128 => (i128::MIN, i128::MAX),
        Dtype::UInt8 => (0, i128::from(u8::MAX)),
        Dtype::UInt16 => (0, i128::from(u16::MAX)),
        Dtype::UInt32 => (0, i128::from(u32::MAX)),
        Dtype::UInt64 => (0, i128::from(u64::MAX)),
        Dtype::UInt128 => (0, i128::MAX),
        _ => return None,
    })
}

fn whole_numbers(
    start: &RangeBound<i64>,
    end: &RangeBound<i64>,
    step: i64,
    dtype: &Dtype,
) -> Result<RangeCount, RangeError> {
    if step == 0 {
        return Err(RangeError::ZeroStep);
    }
    let Some((least, most)) = limits_of(dtype) else {
        try_to_polars_dtype(dtype).map_err(|error| RangeError::Polars(error.to_string()))?;
        return Err(RangeError::IntegerDtype(dtype.clone()));
    };
    let first = match start {
        RangeBound::Omitted => Some(0),
        RangeBound::Constant(value) => Some(*value),
        RangeBound::Dynamic => None,
    };
    // A single bound is the end of a range whose start is zero.
    let (start, end) = match end {
        RangeBound::Omitted => (Some(0), first),
        RangeBound::Constant(value) => (first, Some(*value)),
        RangeBound::Dynamic => (first, None),
    };
    for (endpoint, bound) in [(RangeEndpoint::Start, start), (RangeEndpoint::End, end)] {
        if let Some(value) = bound
            && !(least..=most).contains(&i128::from(value))
        {
            return Err(RangeError::BoundOutsideDtype {
                endpoint,
                value,
                dtype: dtype.clone(),
                least,
                most,
            });
        }
    }
    let (Some(start), Some(end)) = (start.map(i128::from), end.map(i128::from)) else {
        return Ok(RangeCount::Unknown);
    };
    let step = i128::from(step);
    let (distance, by) = if step > 0 {
        (end - start, step)
    } else {
        (start - end, -step)
    };
    let count = if distance > 0 {
        (distance + by - 1) / by
    } else {
        0
    };
    u64::try_from(count).map_or_else(|_| held(u64::MAX), held)
}

const fn unit_word(unit: TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Nanoseconds => "ns",
        TimeUnit::Microseconds => "us",
        TimeUnit::Milliseconds => "ms",
    }
}

fn closed_word(closed: RangeClosed) -> &'static str {
    match closed {
        RangeClosed::Both => "both",
        RangeClosed::Left => "left",
        RangeClosed::Right => "right",
        RangeClosed::None => "none",
    }
}

fn build_constant(constant: &TemporalConstant) -> Option<Expr> {
    let mut given = Vec::new();
    let id = match constant {
        TemporalConstant::Literal {
            value,
            dtype,
            allow_object,
        } => {
            given.push(("value", literal_argument(value)));
            if let Some(dtype) = dtype {
                given.push(("dtype", Argument::Dtype(try_to_polars_dtype(dtype).ok()?)));
            }
            if *allow_object {
                given.push(("allow_object", Argument::Flag(Some(true))));
            }
            "polars.lit"
        }
        TemporalConstant::Date(date) => {
            date_arguments(date, &mut given)?;
            "polars.date"
        }
        TemporalConstant::Datetime {
            date,
            time,
            time_unit,
            time_zone,
            ambiguous,
        } => {
            date_arguments(date, &mut given)?;
            time_arguments(time, &mut given)?;
            datetime_arguments(*time_unit, time_zone.as_deref(), &mut given);
            if let Some(ambiguous) = ambiguous {
                let word = match ambiguous {
                    RangeAmbiguity::Raise => "raise",
                    RangeAmbiguity::Earliest => "earliest",
                    RangeAmbiguity::Latest => "latest",
                    RangeAmbiguity::Null => "null",
                };
                given.push(("ambiguous", Argument::Choice(word.to_owned())));
            }
            "polars.datetime"
        }
        TemporalConstant::Time(time) => {
            time_arguments(time, &mut given)?;
            "polars.time"
        }
    };
    built(id, given)
}

fn date_arguments(date: &DateParts, given: &mut Vec<(&'static str, Argument)>) -> Option<()> {
    for (name, value) in [
        ("year", &date.year),
        ("month", &date.month),
        ("day", &date.day),
    ] {
        given.push((name, Argument::Expression(build_constant(value)?)));
    }
    Some(())
}

fn time_arguments(time: &TimeParts, given: &mut Vec<(&'static str, Argument)>) -> Option<()> {
    for (name, value) in [
        ("hour", &time.hour),
        ("minute", &time.minute),
        ("second", &time.second),
        ("microsecond", &time.microsecond),
    ] {
        if let Some(value) = value {
            given.push((name, Argument::Expression(build_constant(value)?)));
        }
    }
    Some(())
}

fn datetime_arguments(
    time_unit: Option<TimeUnit>,
    time_zone: Option<&str>,
    given: &mut Vec<(&'static str, Argument)>,
) {
    if let Some(unit) = time_unit {
        given.push(("time_unit", Argument::Choice(unit_word(unit).to_owned())));
    }
    if let Some(zone) = time_zone {
        given.push(("time_zone", Argument::TimeZone(Some(zone.to_owned()))));
    }
}

fn built(id: &str, given: Vec<(&str, Argument)>) -> Option<Expr> {
    let entry = catalog::entry(id).expect("the range or constructor has a catalogue entry");
    let arguments = catalog::Arguments::for_entry(entry, given).ok()?;
    match catalog::builder(&entry.id()).expect("catalogue entry has a builder") {
        Build::Function(build) => build(&arguments).ok(),
        _ => None,
    }
}

#[derive(PartialEq, Eq)]
enum TemporalKind {
    Date,
    Datetime,
    Time,
}

impl TemporalKind {
    const fn id(&self) -> &'static str {
        match self {
            Self::Date => "polars.date_range",
            Self::Datetime => "polars.datetime_range",
            Self::Time => "polars.time_range",
        }
    }
}

fn moments(
    kind: TemporalKind,
    request: &TemporalRange,
    time_unit: Option<TimeUnit>,
    time_zone: Option<&str>,
) -> Result<RangeCount, RangeError> {
    let default = if kind == TemporalKind::Time {
        "1h"
    } else {
        "1d"
    };
    let text = request.interval.as_deref().unwrap_or(default);
    let interval = Duration::try_parse(text)
        .map_err(|error| RangeError::Polars(first_paragraph(&error.to_string())))?;
    if interval.is_zero() || interval.negative() {
        return Err(RangeError::NonPositiveInterval);
    }
    if kind == TemporalKind::Date && !interval.is_full_days() {
        return Err(RangeError::DateInterval(text.to_owned()));
    }
    if kind == TemporalKind::Time
        && let Some(unit) = ["y", "mo", "w", "d"]
            .into_iter()
            .find(|unit| text.contains(unit))
    {
        return Err(RangeError::TimeIntervalUnit(unit));
    }
    // An interval below the requested tick rounds down to zero.
    if let Some(unit) = time_unit
        && interval.months() == 0
        && interval.weeks() == 0
        && interval.days() == 0
    {
        let tick = match unit {
            TimeUnit::Nanoseconds => 1,
            TimeUnit::Microseconds => 1_000,
            TimeUnit::Milliseconds => 1_000_000,
        };
        if interval.nanoseconds() < tick {
            return Err(RangeError::IntervalBelowUnit {
                interval: text.to_owned(),
                unit,
            });
        }
    }
    let bound = |declared: &RangeBound<Box<TemporalConstant>>, endpoint| match declared {
        RangeBound::Constant(constant) => build_constant(constant),
        RangeBound::Omitted if kind == TemporalKind::Time => Some(match endpoint {
            RangeEndpoint::Start => time_of_day(0, 0, 0, 0),
            RangeEndpoint::End => time_of_day(23, 59, 59, 999_999),
        }),
        RangeBound::Omitted | RangeBound::Dynamic => None,
    };
    let (Some(start), Some(end)) = (
        bound(&request.start, RangeEndpoint::Start),
        bound(&request.end, RangeEndpoint::End),
    ) else {
        return Ok(RangeCount::Unknown);
    };
    let mut given = vec![
        ("start", Argument::Expression(start.clone())),
        ("end", Argument::Expression(end.clone())),
    ];
    if let Some(text) = &request.interval {
        given.push(("interval", Argument::Duration(text.clone())));
    }
    if let Some(closed) = request.closed {
        given.push(("closed", Argument::Choice(closed_word(closed).to_owned())));
    }
    datetime_arguments(time_unit, time_zone, &mut given);
    if request.eager {
        given.push(("eager", Argument::Flag(Some(true))));
    }
    let Some(range) = built(kind.id(), given) else {
        return Ok(RangeCount::Unknown);
    };

    let (first, last) = match asked(vec![start.alias("start"), end.alias("end")]) {
        Asked::Made(frame) => {
            let read = |name: &str| {
                frame
                    .column(name)
                    .ok()?
                    .get(0)
                    .ok()
                    .map(|value| bound_of(&value))
            };
            match (read("start"), read("end")) {
                (Some(Bound::At(first)), Some(Bound::At(last))) => (first, last),
                // A null is refused at once, by whichever bound holds it.
                (Some(Bound::Null), _) | (_, Some(Bound::Null)) => {
                    return match asked(vec![range]) {
                        Asked::Refused(reason) => Err(RangeError::Polars(reason)),
                        _ => Ok(RangeCount::Unknown),
                    };
                }
                _ => return Ok(RangeCount::Unknown),
            }
        }
        Asked::Refused(reason) => return Err(RangeError::Polars(reason)),
        Asked::Panicked => return Ok(RangeCount::Unknown),
    };
    // Keep the same cap without overflowing for extreme signed bounds.
    let step = shortest_step(&interval).max(1).unsigned_abs();
    if exceeds_temporal_cap(first, last, step) {
        return Ok(RangeCount::Unknown);
    }
    match asked(vec![range]) {
        Asked::Made(frame) => Ok(RangeCount::Exact(frame.height() as u64)),
        Asked::Refused(reason) => Err(RangeError::Polars(reason)),
        Asked::Panicked => Ok(RangeCount::Unknown),
    }
}

fn exceeds_temporal_cap(first: i128, last: i128, step: u128) -> bool {
    last.abs_diff(first) / step > MOST_ASKED - 2
}

/// What a bound of a range is.
enum Bound {
    /// The nanoseconds from the start of 1970 or of the day that it is, where it is a moment, a time
    /// of day or a number that a range of times reads so.
    At(i128),
    /// A null, which Polars refuses at once.
    Null,
    /// A value that is not read: no range is made of it.
    Unread,
}

fn bound_of(value: &AnyValue<'_>) -> Bound {
    const DAY: i128 = 86_400_000_000_000;
    let whole = |count: i128| Bound::At(count);
    match value {
        AnyValue::Null => Bound::Null,
        AnyValue::Date(days) => whole(i128::from(*days) * DAY),
        AnyValue::Datetime(count, unit, _) | AnyValue::DatetimeOwned(count, unit, _) => whole(
            i128::from(*count)
                * match unit {
                    NativeTimeUnit::Nanoseconds => 1,
                    NativeTimeUnit::Microseconds => 1_000,
                    NativeTimeUnit::Milliseconds => 1_000_000,
                },
        ),
        AnyValue::Time(count) | AnyValue::Int64(count) => whole(i128::from(*count)),
        AnyValue::Int8(count) => whole(i128::from(*count)),
        AnyValue::Int16(count) => whole(i128::from(*count)),
        AnyValue::Int32(count) => whole(i128::from(*count)),
        AnyValue::Int128(count) => whole(*count),
        AnyValue::UInt8(count) => whole(i128::from(*count)),
        AnyValue::UInt16(count) => whole(i128::from(*count)),
        AnyValue::UInt32(count) => whole(i128::from(*count)),
        AnyValue::UInt64(count) => whole(i128::from(*count)),
        AnyValue::UInt128(count) => i128::try_from(*count).map_or(Bound::Unread, whole),
        // A float that is a number is read as the nanoseconds it counts, as far as an `i128` holds.
        #[allow(clippy::cast_possible_truncation)]
        AnyValue::Float64(number) if number.is_finite() => whole(*number as i128),
        #[allow(clippy::cast_possible_truncation)]
        AnyValue::Float32(number) if number.is_finite() => whole(*number as i128),
        _ => Bound::Unread,
    }
}

/// The shortest step an interval makes, in nanoseconds: a month is 28 days, a day 23 hours.
fn shortest_step(interval: &Duration) -> i128 {
    const HOUR: i128 = 3_600_000_000_000;
    i128::from(interval.months()) * 28 * 24 * HOUR
        + i128::from(interval.weeks()) * 7 * 24 * HOUR
        + i128::from(interval.days()) * 23 * HOUR
        + i128::from(interval.nanoseconds())
}

/// What came of asking Polars to make a table of one row of some expressions.
enum Asked {
    /// Polars made the table.
    Made(polars::prelude::DataFrame),
    /// Polars refused, in these words, up to its first blank line.
    Refused(String),
    /// Polars panicked, which is no answer: a build with debug assertions asserts on a range of
    /// days across the clocks changing, which the release builds.
    Panicked,
}

/// Asks Polars to make `expressions` as the columns of a table of one row.
fn asked(expressions: Vec<Expr>) -> Asked {
    crate::startup::ensure();
    let made = catch_unwind(AssertUnwindSafe(|| {
        polars::prelude::DataFrame::new(1, vec![Series::new("row".into(), [0_i64]).into()])
            .map_err(|error| error.to_string())?
            .lazy()
            .select(expressions)
            .collect()
            .map_err(|error| first_paragraph(&error.to_string()))
    }));
    match made {
        Ok(Ok(frame)) => Asked::Made(frame),
        Ok(Err(said)) => Asked::Refused(said),
        Err(_) => Asked::Panicked,
    }
}

fn first_paragraph(text: &str) -> String {
    text.split("\n\n").next().unwrap_or(text).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        DateParts, RangeBound, RangeClosed, RangeCount, RangeEndpoint, RangeError, RangeRequest,
        TemporalConstant, TemporalRange, exceeds_temporal_cap, range_count,
    };
    use crate::document::{Dtype, LiteralValue, TimeUnit};

    #[test]
    fn a_single_integer_bound_is_the_end_and_must_fit_the_dtype() {
        let request = |bound, dtype| RangeRequest::Integer {
            start: RangeBound::Constant(bound),
            end: RangeBound::Omitted,
            step: Some(2),
            dtype: Some(dtype),
        };
        assert_eq!(
            range_count(&request(5, Dtype::Int8)),
            Ok(RangeCount::Exact(3))
        );
        assert_eq!(
            range_count(&request(128, Dtype::Int8)),
            Err(RangeError::BoundOutsideDtype {
                endpoint: RangeEndpoint::End,
                value: 128,
                dtype: Dtype::Int8,
                least: -128,
                most: 127,
            })
        );
    }

    #[test]
    fn counts_of_samples_and_repeats_are_checked_before_running() {
        let samples = RangeRequest::LinearSpace {
            samples: RangeBound::Constant(-1),
        };
        assert_eq!(range_count(&samples), Err(RangeError::NegativeSamples(-1)));
        let count = i64::from(u32::MAX) + 1;
        let repeat = RangeRequest::Repeat {
            count: RangeBound::Constant(count),
        };
        assert_eq!(
            range_count(&repeat),
            Err(RangeError::TooManyValues(u64::from(u32::MAX) + 1))
        );
        let repeat = RangeRequest::Repeat {
            count: RangeBound::Dynamic,
        };
        assert_eq!(range_count(&repeat), Ok(RangeCount::Unknown));
    }

    #[test]
    fn date_constants_and_closure_reach_the_native_probe() {
        let literal = |value| {
            Box::new(TemporalConstant::Literal {
                value: LiteralValue::Integer(value),
                dtype: None,
                allow_object: false,
            })
        };
        let date = |day| {
            RangeBound::Constant(Box::new(TemporalConstant::Date(DateParts {
                year: literal(2025),
                month: literal(1),
                day: literal(day),
            })))
        };
        let range = RangeRequest::Date(TemporalRange {
            start: date(1),
            end: date(3),
            interval: None,
            closed: Some(RangeClosed::Left),
            eager: false,
        });
        assert_eq!(range_count(&range), Ok(RangeCount::Exact(2)));
    }

    #[test]
    fn omitted_clock_bounds_default_and_dynamic_bounds_remain_unknown() {
        let mut range = TemporalRange {
            start: RangeBound::Omitted,
            end: RangeBound::Omitted,
            interval: Some("6h".to_owned()),
            closed: Some(RangeClosed::Right),
            eager: false,
        };
        assert_eq!(
            range_count(&RangeRequest::Time(range.clone())),
            Ok(RangeCount::Exact(3))
        );

        range.interval = Some("1ns".to_owned());
        assert_eq!(
            range_count(&RangeRequest::Time(range.clone())),
            Ok(RangeCount::Unknown)
        );

        range.interval = Some("6h".to_owned());
        range.start = RangeBound::Dynamic;
        assert_eq!(
            range_count(&RangeRequest::Time(range)),
            Ok(RangeCount::Unknown)
        );
    }

    #[test]
    fn the_temporal_cap_handles_extreme_distances_and_keeps_its_cutoff() {
        assert!(exceeds_temporal_cap(i128::MIN, i128::MAX, 1));
        assert!(exceeds_temporal_cap(i128::MAX, i128::MIN, 1));
        assert!(!exceeds_temporal_cap(0, 999_998, 1));
        assert!(exceeds_temporal_cap(0, 999_999, 1));
    }

    #[test]
    fn an_interval_below_precision_is_refused_with_dynamic_bounds() {
        let range = RangeRequest::Datetime {
            range: TemporalRange {
                start: RangeBound::Dynamic,
                end: RangeBound::Dynamic,
                interval: Some("1ns".to_owned()),
                closed: None,
                eager: false,
            },
            time_unit: Some(TimeUnit::Microseconds),
            time_zone: Some("Europe/London".to_owned()),
        };
        let error = range_count(&range).unwrap_err();
        assert_eq!(
            error,
            RangeError::IntervalBelowUnit {
                interval: "1ns".to_owned(),
                unit: TimeUnit::Microseconds,
            }
        );
        assert_eq!(
            error.to_string(),
            "interval 1ns is too small for time unit us and was rounded down to zero"
        );
    }
}
