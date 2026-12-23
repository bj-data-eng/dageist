//! Counting ranges and repeats from authored constants.

use dageist_engine_contract::polars::{
    DateParts, MAX_RANGE_VALUES as MOST_HELD, RangeAmbiguity, RangeBound, RangeClosed, RangeCount,
    RangeEndpoint, RangeError, RangeRequest, TemporalConstant, TemporalRange, TimeParts,
};
use polars::prelude::{
    AnyValue, DataFrame, DataType, Duration, Expr, IntoLazy, NamedFrom, Series,
    TimeUnit as NativeTimeUnit,
};

use crate::catalog::{self, Argument, Build, time_literal};
use crate::polars_types::try_to_polars_dtype;
use dageist_catalog::datetime::{Part as DatetimePart, Parts as DatetimeParts, nanosecond_refusal};
use dageist_catalog::interval::range_interval;
use dageist_engine_contract::{Dtype, LiteralValue, TimeUnit};

use super::literal::literal_argument;

/// The most temporal values the engine asks Polars to make to establish a count.
const MOST_ASKED: u128 = 1_000_000;

/// The nanoseconds in a day, which every `Time` is less than.
const DAY: i128 = 86_400_000_000_000;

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
        } => integers(
            start,
            end,
            step.unwrap_or(1),
            dtype.as_ref().unwrap_or(&Dtype::Int64),
        ),
        RangeRequest::LinearSpace { samples } => times(samples, RangeError::NegativeSamples),
        RangeRequest::Repeat { count } => times(count, RangeError::NegativeRepeats),
        RangeRequest::Date(range) => {
            temporal_range_count(TemporalRangeDtype::Date, range, None, None)
        }
        RangeRequest::Datetime {
            range,
            time_unit,
            time_zone,
        } => temporal_range_count(
            TemporalRangeDtype::Datetime,
            range,
            *time_unit,
            time_zone.as_deref(),
        ),
        RangeRequest::Time(range) => {
            temporal_range_count(TemporalRangeDtype::Time, range, None, None)
        }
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
        RangeBound::Constant(integer) if *integer < 0 => Err(negative(*integer)),
        RangeBound::Constant(integer) => held(integer.unsigned_abs()),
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

fn integers(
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
                given.push(("allow_object", Argument::Boolean(Some(true))));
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
        given.push(("time_unit", Argument::Choice(unit.to_ascii().to_owned())));
    }
    if let Some(zone) = time_zone {
        given.push(("time_zone", Argument::TimeZone(Some(zone.to_owned()))));
    }
}

fn built(id: &str, given: Vec<(&str, Argument)>) -> Option<Expr> {
    let entry = dageist_catalog::entry(id).expect("the range or constructor has a catalogue entry");
    let arguments = catalog::Arguments::for_entry(entry, given).ok()?;
    match catalog::builder(&entry.id()).expect("catalogue entry has a builder") {
        Build::Function(build) => build(&arguments).ok(),
        _ => None,
    }
}

#[derive(PartialEq, Eq)]
enum TemporalRangeDtype {
    Date,
    Datetime,
    Time,
}

impl TemporalRangeDtype {
    const fn id(&self) -> &'static str {
        match self {
            Self::Date => "polars.date_range",
            Self::Datetime => "polars.datetime_range",
            Self::Time => "polars.time_range",
        }
    }
}

fn temporal_range_count(
    dtype: TemporalRangeDtype,
    request: &TemporalRange,
    time_unit: Option<TimeUnit>,
    time_zone: Option<&str>,
) -> Result<RangeCount, RangeError> {
    let default = if dtype == TemporalRangeDtype::Time {
        "1h"
    } else {
        "1d"
    };
    let normalized = request.interval.as_deref().map(range_interval);
    let interval_string = normalized.as_deref().unwrap_or(default);
    // Polars adds the amounts of an interval up unchecked, which a build with overflow checks
    // panics on and one without wraps around, so that a length it cannot hold is not asked of it.
    if !catalog::fits_polars(interval_string) {
        return Err(RangeError::Polars(catalog::TOO_LARGE.to_owned()));
    }
    for bound in [&request.start, &request.end] {
        if let RangeBound::Constant(constant) = bound
            && let Some(refusal) = datetime_beyond_nanoseconds(constant)
        {
            return Err(RangeError::NanosecondDatetime(refusal));
        }
    }
    let interval = Duration::try_parse(interval_string)
        .map_err(|error| RangeError::Polars(first_paragraph(&error.to_string())))?;
    if interval.is_zero() || interval.negative() {
        return Err(RangeError::NonPositiveInterval);
    }
    if dtype == TemporalRangeDtype::Date && !interval.is_full_days() {
        return Err(RangeError::DateInterval(interval_string.to_owned()));
    }
    if dtype == TemporalRangeDtype::Time
        && let Some(unit) = ["y", "mo", "w", "d"]
            .into_iter()
            .find(|unit| interval_string.contains(unit))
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
                interval: interval_string.to_owned(),
                unit,
            });
        }
    }
    let bound = |declared: &RangeBound<Box<TemporalConstant>>, endpoint| match declared {
        RangeBound::Constant(constant) => build_constant(constant),
        RangeBound::Omitted if dtype == TemporalRangeDtype::Time => Some(match endpoint {
            RangeEndpoint::Start => time_literal(0, 0, 0, 0),
            RangeEndpoint::End => time_literal(23, 59, 59, 999_999),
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
    if let Some(interval) = &request.interval {
        given.push(("interval", Argument::Duration(interval.clone())));
    }
    if let Some(closed) = request.closed {
        given.push(("closed", Argument::Choice(closed_word(closed).to_owned())));
    }
    datetime_arguments(time_unit, time_zone, &mut given);
    if request.eager {
        given.push(("eager", Argument::Boolean(Some(true))));
    }
    let Some(range) = built(dtype.id(), given) else {
        return Ok(RangeCount::Unknown);
    };

    let (first, last, bounds) = match asked(vec![start.alias("start"), end.alias("end")]) {
        Asked::Made(frame) => {
            let dtypes = ["start", "end"]
                .map(|name| frame.column(name).ok().map(|column| column.dtype().clone()));
            let read = |name: &str| {
                frame
                    .column(name)
                    .ok()?
                    .get(0)
                    .ok()
                    .map(|value| bound_of(&value))
            };
            match (read("start"), read("end")) {
                (Some(Bound::At(first)), Some(Bound::At(last))) => {
                    // A range for each row reads an integer or a float outside one day as a null
                    // `Time`.
                    if request.for_each_row
                        && dtype == TemporalRangeDtype::Time
                        && dtypes.iter().zip([first, last]).any(|(held, bound)| {
                            held.as_ref().is_some_and(|held| !held.is_temporal())
                                && !(0..DAY).contains(&bound)
                        })
                    {
                        return Ok(RangeCount::Unknown);
                    }
                    (first, last, dtypes)
                }
                // A range for each row gives a null row of a null bound.
                (Some(Bound::Null), _) | (_, Some(Bound::Null)) if request.for_each_row => {
                    return Ok(RangeCount::Unknown);
                }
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
    };
    if dtype != TemporalRangeDtype::Time
        && let Some(refusal) = calendar_refusal(
            &interval,
            &Calendar {
                dtype: &dtype,
                interval_string,
                time_unit,
                time_zone,
                closed: request.closed,
                bounds: &bounds,
            },
            first,
            last,
        )
    {
        return Err(RangeError::Polars(refusal));
    }
    // Keep the same cap without overflowing for extreme signed bounds.
    let step = shortest_step(&interval).max(1).unsigned_abs();
    if exceeds_temporal_cap(first, last, step) {
        return Ok(RangeCount::Unknown);
    }
    match asked(vec![range]) {
        Asked::Made(frame) => Ok(RangeCount::Exact(frame.height() as u64)),
        Asked::Refused(reason) => Err(RangeError::Polars(reason)),
    }
}

/// The words that refuse a literal `Datetime` in nanoseconds that is out of range for nanoseconds
/// or has a component that is not a literal, which Polars panics on at execution.
fn datetime_beyond_nanoseconds(constant: &TemporalConstant) -> Option<String> {
    let TemporalConstant::Datetime {
        date,
        time,
        time_unit: Some(TimeUnit::Nanoseconds),
        ..
    } = constant
    else {
        return None;
    };
    let part = |part: &TemporalConstant| match part {
        TemporalConstant::Literal {
            value: LiteralValue::Integer(integer),
            dtype: None,
            ..
        } => DatetimePart::Integer(*integer),
        TemporalConstant::Literal {
            value: LiteralValue::Float(float),
            dtype: None,
            ..
        } => DatetimePart::Float(float.get()),
        _ => DatetimePart::Rows,
    };
    let clock = |held: &Option<Box<TemporalConstant>>| {
        held.as_deref().map_or(DatetimePart::Integer(0), part)
    };
    nanosecond_refusal(&DatetimeParts {
        year: part(&date.year),
        month: part(&date.month),
        day: part(&date.day),
        hour: clock(&time.hour),
        minute: clock(&time.minute),
        second: clock(&time.second),
        microsecond: clock(&time.microsecond),
    })
}

/// What a range of intervals that need the calendar is made of.
struct Calendar<'a> {
    dtype: &'a TemporalRangeDtype,
    interval_string: &'a str,
    time_unit: Option<TimeUnit>,
    time_zone: Option<&'a str>,
    closed: Option<RangeClosed>,
    /// The dtypes the bounds have, which Polars casts to the time unit and the time zone of the
    /// range.
    bounds: &'a [Option<polars::prelude::DataType>; 2],
}

/// The words that refuse a range whose interval needs the calendar, where Polars would panic on it
/// before it makes a value, in every build: the interval of months, or of days and weeks in a
/// zone other than UTC, is stepped from the start through chrono, which `expect`s a start it
/// reads, and the range is sized by an `i64` subtraction of its ends that wraps and gives
/// `Vec::with_capacity` more than a vector holds.
fn calendar_refusal(
    interval: &Duration,
    range: &Calendar<'_>,
    first: i128,
    last: i128,
) -> Option<String> {
    use polars::prelude::TimeZone;
    // Bounds that are cast to a time zone other than UTC are read through chrono, whatever the
    // interval is, and Polars `expect`s each of them to be a datetime chrono represents.
    let (calendar_first, calendar_last) = dageist_catalog::datetime::calendar_bounds(1_000_000_000);
    if range.time_zone.is_some_and(|zone| zone != "UTC")
        && [first, last]
            .iter()
            .any(|bound| !(calendar_first..=calendar_last).contains(bound))
    {
        return Some(
            "a bound of the range is a `Datetime` out of range for the calendar of the time zone it \
             is cast to, that of the `Datetime` values from -262143-01-01 to 262142-12-31"
                .to_owned(),
        );
    }
    let plain_zone = match range.time_zone {
        Some(zone) => zone == "UTC",
        None => !range.bounds.iter().flatten().any(
            |dtype| matches!(dtype, DataType::Datetime(_, Some(zone)) if *zone != TimeZone::UTC),
        ),
    };
    let needs_the_calendar =
        interval.months() != 0 || (!plain_zone && (interval.weeks() != 0 || interval.days() != 0));
    if !needs_the_calendar {
        return None;
    }
    // In a zone other than UTC Polars steps the range in the local time of the zone, which it reads
    // through the offset of the zone at that instant, and computes the step after the last value as
    // well: a step, or the offset, that takes a datetime out of the calendar panics. The offset is
    // a day at most, and the longest a step may be is what the interval bounds it by, so the engine
    // keeps both from the edge of the calendar, and refuses the range Polars makes within them. A
    // range that starts after it ends has no value, and Polars makes none of it without a step, so
    // that no step is taken out of the calendar.
    if !plain_zone && first <= last {
        const HOUR: i128 = 3_600_000_000_000;
        let longest = i128::from(interval.months()) * (31 * 24 + 1) * HOUR
            + i128::from(interval.weeks()) * (6 * DAY + 25 * HOUR + 1)
            + i128::from(interval.days()) * (25 * HOUR + 1)
            + i128::from(interval.nanoseconds());
        if first < calendar_first + DAY || last + longest + DAY > calendar_last {
            return Some(
                "the range is within a day, and the longest step of its interval, of an edge of \
                 the calendar, from -262143-01-01 to 262142-12-31, which Polars steps a zone's \
                 local time out of, through the offset of the zone"
                    .to_owned(),
            );
        }
    }
    // The unit Polars makes the range in: the one given, nanoseconds where the interval says them,
    // and otherwise the finest of the bounds' own, microseconds for dates.
    let unit = range
        .time_unit
        .or_else(|| {
            (range.dtype == &TemporalRangeDtype::Datetime && range.interval_string.contains("ns"))
                .then_some(TimeUnit::Nanoseconds)
        })
        .or_else(|| {
            range
                .bounds
                .iter()
                .flatten()
                .filter_map(|dtype| match dtype {
                    DataType::Datetime(unit, _) => Some(match unit {
                        NativeTimeUnit::Nanoseconds => TimeUnit::Nanoseconds,
                        NativeTimeUnit::Microseconds => TimeUnit::Microseconds,
                        NativeTimeUnit::Milliseconds => TimeUnit::Milliseconds,
                    }),
                    _ => None,
                })
                .min_by_key(|unit| match unit {
                    TimeUnit::Nanoseconds => 0,
                    TimeUnit::Microseconds => 1,
                    TimeUnit::Milliseconds => 2,
                })
        })
        .unwrap_or(TimeUnit::Microseconds);
    let (tick, word) = match unit {
        TimeUnit::Nanoseconds => (1_i128, "nanoseconds"),
        TimeUnit::Microseconds => (1_000, "microseconds"),
        TimeUnit::Milliseconds => (1_000_000, "milliseconds"),
    };
    let held = i128::from(i64::MIN)..=i128::from(i64::MAX);
    let (start, end) = (first.div_euclid(tick), last.div_euclid(tick));
    let (chrono_first, chrono_last) =
        dageist_catalog::datetime::calendar_bounds(1_000_000_000 / tick);
    let from_dates = |at: usize| matches!(range.bounds[at], Some(DataType::Date));
    // A date is cast to microseconds without a check, which wraps; another `Datetime`, which a
    // cast that does not fit refuses itself, is Polars' to refuse.
    for (at, count) in [(0, start), (1, end)] {
        if !held.contains(&count) {
            return from_dates(at).then(|| {
                format!(
                    "the {} of the range is a date too far from 1970 to be counted in \
                     microseconds, as an i64 holds them, which Polars would wrap",
                    if at == 0 { "start" } else { "end" }
                )
            });
        }
    }
    if start > end {
        return None;
    }
    // Polars steps the range from its start, through chrono, for every value after the first.
    let steps_from_start = !(range.closed == Some(RangeClosed::Left) && start == end);
    if steps_from_start && !(chrono_first..=chrono_last).contains(&start) {
        return Some(format!(
            "the range starts at {start} {word}, which is out of range for the calendar its \
             interval needs, that of the `Datetime` values from -262143-01-01 to 262142-12-31"
        ));
    }
    if end > chrono_last {
        return Some(format!(
            "the range ends at {end} {word}, which is out of range for the calendar its interval \
             needs, that of the `Datetime` values from -262143-01-01 to 262142-12-31"
        ));
    }
    // The size of the range is `(end - start) / duration + 1` in an `i64` that wraps, as a count
    // of a vector's elements.
    let day = 86_400 * (1_000_000_000 / tick);
    let duration = i128::from(interval.months()) * 28 * day
        + i128::from(interval.weeks()) * 7 * day
        + i128::from(interval.days()) * day
        + i128::from(interval.nanoseconds()) / tick;
    let wide = end - start;
    if wide > i128::from(i64::MAX) && duration > 0 {
        let wrapped = wide - (1_i128 << 64);
        if wrapped / duration <= -2 {
            return Some(format!(
                "the range from {start} to {end} {word} is wider than an i64 of them holds, by \
                 which Polars sizes a range of intervals that need the calendar"
            ));
        }
    }
    None
}

fn exceeds_temporal_cap(first: i128, last: i128, step: u128) -> bool {
    last.abs_diff(first) / step > MOST_ASKED - 2
}

/// What a bound of a range is.
enum Bound {
    /// The nanoseconds since the Unix epoch or since midnight, where it is a `Datetime`, a `Time`
    /// or an integer that a time range reads so.
    At(i128),
    /// A null, which Polars refuses at once.
    Null,
    /// A value that is not read: no range is made of it.
    Unread,
}

fn bound_of(value: &AnyValue<'_>) -> Bound {
    let integer = |count: i128| Bound::At(count);
    match value {
        AnyValue::Null => Bound::Null,
        AnyValue::Date(days) => integer(i128::from(*days) * DAY),
        AnyValue::Datetime(count, unit, _) | AnyValue::DatetimeOwned(count, unit, _) => integer(
            i128::from(*count)
                * match unit {
                    NativeTimeUnit::Nanoseconds => 1,
                    NativeTimeUnit::Microseconds => 1_000,
                    NativeTimeUnit::Milliseconds => 1_000_000,
                },
        ),
        AnyValue::Time(count) | AnyValue::Int64(count) => integer(i128::from(*count)),
        AnyValue::Int8(count) => integer(i128::from(*count)),
        AnyValue::Int16(count) => integer(i128::from(*count)),
        AnyValue::Int32(count) => integer(i128::from(*count)),
        AnyValue::Int128(count) => integer(*count),
        AnyValue::UInt8(count) => integer(i128::from(*count)),
        AnyValue::UInt16(count) => integer(i128::from(*count)),
        AnyValue::UInt32(count) => integer(i128::from(*count)),
        AnyValue::UInt64(count) => integer(i128::from(*count)),
        AnyValue::UInt128(count) => i128::try_from(*count).map_or(Bound::Unread, integer),
        // A finite float is truncated to the nanoseconds it counts, as far as an `i128` holds.
        #[allow(clippy::cast_possible_truncation)]
        AnyValue::Float64(float) if float.is_finite() => integer(*float as i128),
        #[allow(clippy::cast_possible_truncation)]
        AnyValue::Float32(float) if float.is_finite() => integer(*float as i128),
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
}

/// Asks Polars to make `expressions` as the columns of a table of one row.
///
/// A panic of Polars is not caught here: the engine worker answers one as the failure "Polars
/// panicked" and is replaced, and the handles it held go stale. The lengths and the counts that
/// Polars panics on, which are values the arithmetic of the caller decides, are refused before
/// this is asked, so that the refusal names the part and no worker is replaced for it, except
/// where only a build with debug assertions panics, as it does on a range of days in a zone
/// across the clocks going forward, which the release builds.
fn asked(expressions: Vec<Expr>) -> Asked {
    crate::startup::ensure();
    let made = DataFrame::new(1, vec![Series::new("row".into(), [0_i64]).into()])
        .map_err(|error| error.to_string())
        .and_then(|frame| {
            frame
                .lazy()
                .select(expressions)
                .collect()
                .map_err(|error| first_paragraph(&error.to_string()))
        });
    match made {
        Ok(frame) => Asked::Made(frame),
        Err(said) => Asked::Refused(said),
    }
}

fn first_paragraph(message: &str) -> String {
    message.split("\n\n").next().unwrap_or(message).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        DateParts, RangeBound, RangeClosed, RangeCount, RangeEndpoint, RangeError, RangeRequest,
        TemporalConstant, TemporalRange, exceeds_temporal_cap, range_count,
    };
    use dageist_engine_contract::{Dtype, LiteralValue, TimeUnit};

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
            for_each_row: false,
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
            for_each_row: false,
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
                for_each_row: false,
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

    /// A range for each row gives a null row where a bound is null, or is no `Time` of one day,
    /// which the function of one range refuses.
    #[test]
    fn a_null_bound_is_a_null_row_of_a_range_for_each_row() {
        let literal = |value: LiteralValue| {
            Box::new(TemporalConstant::Literal {
                value,
                dtype: None,
                allow_object: false,
            })
        };
        let times = |start: LiteralValue, for_each_row| {
            range_count(&RangeRequest::Time(TemporalRange {
                start: RangeBound::Constant(literal(start)),
                end: RangeBound::Constant(literal(LiteralValue::Integer(3_600_000_000_000))),
                interval: Some("1h".to_owned()),
                closed: None,
                eager: false,
                for_each_row,
            }))
        };
        for start in [LiteralValue::Null, LiteralValue::Integer(-1)] {
            assert!(times(start.clone(), false).is_err(), "{start:?}");
            assert_eq!(
                times(start.clone(), true),
                Ok(RangeCount::Unknown),
                "{start:?}"
            );
        }
        assert_eq!(
            times(LiteralValue::Integer(0), true),
            Ok(RangeCount::Exact(2))
        );
    }
}
