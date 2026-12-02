//! Counting ranges and repeats from authored constants.

use dageist_engine_contract::limits::{MAX_MADE_VALUES, Made};
use dageist_engine_contract::polars::{
    DateParts, RangeAmbiguity, RangeBound, RangeClosed, RangeCount, RangeEndpoint, RangeError,
    RangeRequest, TemporalConstant, TemporalRange, TimeParts,
};
use polars::prelude::{
    AnyValue, DataFrame, Duration, Expr, IntoLazy, NamedFrom, Series, TimeUnit as NativeTimeUnit,
    TimeZone,
};

use crate::catalog::{
    self, Argument, Build, Interval, is_zoned, most_values, tick_of, time_of_day, whole_values,
};
use crate::polars_types::try_to_polars_dtype;
use dageist_catalog::moment::{Part as MomentPart, Parts as MomentParts, nanosecond_refusal};
use dageist_engine_contract::{Dtype, LiteralValue, TimeUnit};

use super::literal::literal_argument;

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

/// A range of `count` values, which a call may make where it is no more than the budget.
fn held(count: u64) -> Result<RangeCount, RangeError> {
    Made::Values.check(count).map_err(RangeError::OverBudget)?;
    Ok(RangeCount::Exact(count))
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
    let count = whole_values(start, end, i128::from(step));
    u64::try_from(count).map_or_else(|_| held(u64::MAX), held)
}

fn native_unit(unit: TimeUnit) -> NativeTimeUnit {
    match unit {
        TimeUnit::Nanoseconds => NativeTimeUnit::Nanoseconds,
        TimeUnit::Microseconds => NativeTimeUnit::Microseconds,
        TimeUnit::Milliseconds => NativeTimeUnit::Milliseconds,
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
    // Polars adds the amounts of an interval up unchecked, which a build with overflow checks
    // panics on and one without wraps around, so that a length it cannot hold is not asked of it.
    if !catalog::fits_polars(text) {
        return Err(RangeError::Polars(catalog::TOO_LARGE.to_owned()));
    }
    for bound in [&request.start, &request.end] {
        if let RangeBound::Constant(constant) = bound
            && let Some(refusal) = moment_beyond_nanoseconds(constant)
        {
            return Err(RangeError::NanosecondMoment(refusal));
        }
    }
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
                (Some(Bound::At(first)), Some(Bound::At(last))) => (first, last, dtypes),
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
    if kind != TemporalKind::Time
        && let Some(refusal) = calendar_refusal(
            &interval,
            &Calendar {
                kind: &kind,
                text,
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
    // A range makes at most one value more than its width holds of its shortest step, so that one
    // of more values than the budget is refused from its bounds, and Polars is asked only to make
    // what the budget holds. A range that runs backwards makes none, and where it is too wide to be
    // asked, which a width that Polars sizes by a subtraction that wraps may be, its count is not
    // known.
    let zoned = is_zoned(
        time_zone
            .and_then(|zone| TimeZone::opt_try_new(Some(zone)).ok().flatten())
            .as_ref(),
        bounds.iter().flatten(),
    );
    // Polars cuts the nanoseconds of the interval to the unit it makes the range in: the one given,
    // nanoseconds where the interval of moments says them or the range is of times of day, and
    // otherwise the finest of the bounds'.
    let made_in = time_unit
        .map(native_unit)
        .or_else(|| {
            (kind == TemporalKind::Datetime && text.contains("ns"))
                .then_some(NativeTimeUnit::Nanoseconds)
        })
        .or_else(|| (kind == TemporalKind::Time).then_some(NativeTimeUnit::Nanoseconds));
    let tick = tick_of(made_in, bounds.iter().flatten());
    let step = Interval::of(&interval).shortest(zoned, tick);
    // Polars cuts the bounds to that unit too, down, so that the moments 900 microseconds and 10.1
    // milliseconds past 1970, in milliseconds, are the milliseconds 0 and 10.
    let (first, last) = (
        first.div_euclid(tick).saturating_mul(tick),
        last.div_euclid(tick).saturating_mul(tick),
    );
    // A step cut to nothing is refused by Polars before it makes a value.
    if step > 0 {
        match most_values(first, last, step) {
            Some(most) => Made::Values
                .check(u64::try_from(most).unwrap_or(u64::MAX))
                .map_err(RangeError::OverBudget)?,
            None if first.abs_diff(last) / step.unsigned_abs()
                >= u128::from(MAX_MADE_VALUES) - 1 =>
            {
                return Ok(RangeCount::Unknown);
            }
            None => {}
        }
    }
    match asked(vec![range]) {
        Asked::Made(frame) => Ok(RangeCount::Exact(frame.height() as u64)),
        Asked::Refused(reason) => Err(RangeError::Polars(reason)),
    }
}

/// The words that refuse a moment typed in, counted in nanoseconds, that nanoseconds cannot hold or
/// whose part the rows decide, which Polars panics on when it runs it.
fn moment_beyond_nanoseconds(constant: &TemporalConstant) -> Option<String> {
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
            value: LiteralValue::Integer(number),
            dtype: None,
            ..
        } => MomentPart::Whole(*number),
        TemporalConstant::Literal {
            value: LiteralValue::Float(number),
            dtype: None,
            ..
        } => MomentPart::Fraction(number.get()),
        _ => MomentPart::Rows,
    };
    let clock =
        |held: &Option<Box<TemporalConstant>>| held.as_deref().map_or(MomentPart::Whole(0), part);
    nanosecond_refusal(&MomentParts {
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
    kind: &'a TemporalKind,
    text: &'a str,
    time_unit: Option<TimeUnit>,
    time_zone: Option<&'a str>,
    closed: Option<RangeClosed>,
    /// The dtypes the bounds have, which Polars casts to the unit and the zone of the range.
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
    use polars::prelude::{DataType, TimeZone};
    // Bounds that are cast to a time zone other than UTC are read through chrono, whatever the
    // interval is, and Polars `expect`s each of them to be a moment it reads.
    let (calendar_first, calendar_last) = dageist_catalog::moment::calendar_bounds(1_000_000_000);
    if range.time_zone.is_some_and(|zone| zone != "UTC")
        && [first, last]
            .iter()
            .any(|bound| !(calendar_first..=calendar_last).contains(bound))
    {
        return Some(
            "a bound of the range is a moment out of range for the calendar of the time zone it \
             is cast to, that of the moments from -262143-01-01 to 262142-12-31"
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
    // through the offset of the zone at the moment, and computes the step after the last value as
    // well: a step, or the offset, that takes a moment out of the calendar panics. The offset is a
    // day at most, and the longest a step may be is what the interval bounds it by, so the engine
    // keeps both from the edge of the calendar, and refuses the range Polars makes within them. A
    // range that starts after it ends has no value, and Polars makes none of it without a step, so
    // that no step is taken out of the calendar.
    if !plain_zone && first <= last {
        const DAY: i128 = 86_400_000_000_000;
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
            (range.kind == &TemporalKind::Datetime && range.text.contains("ns"))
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
        dageist_catalog::moment::calendar_bounds(1_000_000_000 / tick);
    let from_dates = |at: usize| matches!(range.bounds[at], Some(DataType::Date));
    // A date is cast to microseconds without a check, which wraps; another moment, which a cast
    // that does not fit refuses itself, is Polars' to refuse.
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
             interval needs, that of the moments from -262143-01-01 to 262142-12-31"
        ));
    }
    if end > chrono_last {
        return Some(format!(
            "the range ends at {end} {word}, which is out of range for the calendar its interval \
             needs, that of the moments from -262143-01-01 to 262142-12-31"
        ));
    }
    // The size of the range is `(end - start) / duration + 1` in an `i64` that wraps, as a count
    // of a vector's places.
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

/// What came of asking Polars to make a table of one row of some expressions.
enum Asked {
    /// Polars made the table.
    Made(polars::prelude::DataFrame),
    /// Polars refused, in these words, up to its first blank line.
    Refused(String),
}

/// Asks Polars to make `expressions` as the columns of a table of one row.
///
/// A panic of Polars is not caught: the engine worker ends on one. What Polars panics on is
/// refused before this is asked, except where only a build with debug assertions panics, as it
/// does on a range of days in a zone across the clocks going forward, which the release builds.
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

fn first_paragraph(text: &str) -> String {
    text.split("\n\n").next().unwrap_or(text).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        DateParts, RangeBound, RangeClosed, RangeCount, RangeEndpoint, RangeError, RangeRequest,
        TemporalConstant, TemporalRange, range_count,
    };
    use dageist_engine_contract::limits::{Limit, LimitExceeded, MAX_MADE_VALUES};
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
        let count = i64::try_from(MAX_MADE_VALUES).unwrap() + 1;
        let repeat = RangeRequest::Repeat {
            count: RangeBound::Constant(count),
        };
        assert_eq!(
            range_count(&repeat),
            Err(RangeError::OverBudget(LimitExceeded::new(
                Limit::MadeValues,
                MAX_MADE_VALUES + 1
            )))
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
    fn omitted_clock_bounds_default_and_dynamic_bounds_remain_unknown_and_a_day_of_nanoseconds_is_over_the_budget()
     {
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

        // From midnight to the last microsecond of the day, a nanosecond apart, is more values than
        // the budget, whatever Polars would make of them.
        range.interval = Some("1ns".to_owned());
        assert_eq!(
            range_count(&RangeRequest::Time(range.clone())),
            Err(RangeError::OverBudget(LimitExceeded::new(
                Limit::MadeValues,
                86_399_999_999_001
            )))
        );

        range.interval = Some("6h".to_owned());
        range.start = RangeBound::Dynamic;
        assert_eq!(
            range_count(&RangeRequest::Time(range)),
            Ok(RangeCount::Unknown)
        );
    }

    #[test]
    fn a_range_of_times_is_taken_at_the_budget_and_refused_by_the_most_it_can_make_over_it() {
        let literal = |value| {
            Some(Box::new(TemporalConstant::Literal {
                value: LiteralValue::Integer(value),
                dtype: None,
                allow_object: false,
            }))
        };
        // From midnight to a number of microseconds past it, a microsecond apart: one value more
        // than the microseconds.
        let up_to = |microsecond| {
            RangeRequest::Time(TemporalRange {
                start: RangeBound::Omitted,
                end: RangeBound::Constant(Box::new(TemporalConstant::Time(
                    dageist_engine_contract::polars::TimeParts {
                        second: literal(microsecond / 1_000_000),
                        microsecond: literal(microsecond % 1_000_000),
                        ..dageist_engine_contract::polars::TimeParts::default()
                    },
                ))),
                interval: Some("1us".to_owned()),
                closed: None,
                eager: false,
            })
        };
        assert_eq!(
            range_count(&up_to(i64::try_from(MAX_MADE_VALUES).unwrap() - 1)),
            Ok(RangeCount::Exact(MAX_MADE_VALUES))
        );
        assert_eq!(
            range_count(&up_to(i64::try_from(MAX_MADE_VALUES).unwrap())),
            Err(RangeError::OverBudget(LimitExceeded::new(
                Limit::MadeValues,
                MAX_MADE_VALUES + 1
            )))
        );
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
