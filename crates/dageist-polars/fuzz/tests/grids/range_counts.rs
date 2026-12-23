//! The grid of this file asks about a range of `Date`, `Datetime` or `Time` values between literal
//! bounds. The engine counts the range, and Polars makes it.
//!
//! The shapes are `date_range`, `time_range` and `datetime_range` in every time unit and time zone,
//! the spans are those across a DST transition forward and back, and the intervals are the edges of
//! every unit. Polars, asked to make the range, is the oracle: the engine counts what Polars makes,
//! refuses what Polars refuses, and never asks Polars for what it panics on in a build that
//! executes it: where a build with debug assertions asserts on a range of days in a time zone
//! across a DST transition forward, which the release builds, the engine's answer is that panic,
//! and the cell is named by a line that only a build with debug assertions holds.

use dageist_engine_contract::polars::{
    DateParts, LocalPolarsQuestions, QueryError, RangeBound, RangeClosed, RangeCount, RangeError,
    RangeRequest, TemporalConstant, TemporalRange, TimeParts,
};
use dageist_engine_contract::{Dtype, TimeUnit};
use dageist_engine_contract::{LiteralValue, RequestContext};
use dageist_fuzz::grid::{Choices, Judged, Kind as GridKind, Known, Outcome, Pattern};
use dageist_polars_fuzz::fixture_engine;
use dageist_polars_fuzz::parity;
use polars::lazy::dsl::{date_range, time_range};
use polars::prelude::{
    AnyValue, ClosedWindow, DataFrame, DataType, DatetimeArgs, Duration, IntoLazy, NamedFrom,
    Scalar, Series, TimeUnit as NativeUnit, TimeZone, datetime, datetime_range, lit,
};

use super::support;

/// What a range is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    Date,
    Time,
    Datetime,
}

/// A shape of range: what it is of, the time unit it counts in where it says one, the time unit its
/// bounds are made in where it is not that, and its time zone.
#[derive(Clone)]
struct Shape {
    of: Of,
    unit: Option<TimeUnit>,
    /// The time unit of the `Datetime` bounds, which is `unit` unless it says otherwise.
    bounds: Option<TimeUnit>,
    zone: Option<&'static str>,
    /// The time zone the `Datetime` bounds are made in, which is `zone` unless it says otherwise:
    /// a naive bound, or one in UTC, is cast to the time zone of the range.
    bounds_zone: Option<&'static str>,
}

/// A span in local civil time: a date and an hour at each end, and microseconds after the end, or
/// the counts of microseconds that bound it as `Datetime` values of their own, which a date and an
/// hour do not reach.
#[derive(Clone, Copy)]
struct Span {
    start: (i64, i64, i64, i64),
    end: (i64, i64, i64, i64),
    microseconds: i64,
    raw: Option<[i64; 2]>,
}

/// The nanoseconds from the Unix epoch to a date and an hour, with no DST transition applied.
fn civil_nanoseconds((year, month, day, hour): (i64, i64, i64, i64)) -> i128 {
    const HOUR: i128 = 3_600_000_000_000;
    let (year, month) = if month <= 2 {
        (year - 1, month + 12)
    } else {
        (year, month)
    };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * (month - 3) + 2) / 5 + day - 1;
    let of_day = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    i128::from(era * 146_097 + of_day - 719_468) * 24 * HOUR + i128::from(hour) * HOUR
}

impl Span {
    /// The nanoseconds from the Unix epoch to its start and to its end, in the local time the range
    /// of `of` is made in.
    fn ends(&self, of: Of) -> (i128, i128) {
        const HOUR: i128 = 3_600_000_000_000;
        if let (Some([start, end]), Of::Datetime) = (self.raw, of) {
            return (i128::from(start) * 1_000, i128::from(end) * 1_000);
        }
        let micro = i128::from(self.microseconds) * 1_000;
        match of {
            Of::Time => (
                i128::from(self.start.3) * HOUR,
                i128::from(self.end.3) * HOUR + micro,
            ),
            Of::Date | Of::Datetime => (
                civil_nanoseconds(self.start),
                civil_nanoseconds(self.end) + micro,
            ),
        }
    }

    /// The length in nanoseconds of what the range of `of` goes over between the ends, with no DST
    /// transition applied: the days and the hours of a `Date` or a `Datetime`, the hours of a
    /// `Time`.
    fn nanoseconds(&self, of: Of) -> i128 {
        let (start, end) = self.ends(of);
        end - start
    }
}

/// An interval, the least it may be in nanoseconds where a day is 23 hours and a month 28 days,
/// and whether its amounts add up to more than an `i64` of nanoseconds, in the length of it or in
/// the longest it may be, which Polars adds unchecked.
#[derive(Clone)]
struct Interval {
    text: &'static str,
    least: i128,
    too_large: bool,
    /// Whether it is whole days at least, which a date range reads.
    whole_days: bool,
}

/// The words the engine refuses an interval that Polars cannot hold with.
const TOO_LARGE: &str =
    "Polars holds a `Duration` of at most `2^63 - 1` nanoseconds; write a shorter duration string";

#[derive(Default)]
struct Point {
    shape: Option<Shape>,
    span: Option<Span>,
    interval: Option<Interval>,
    closed: Option<Option<RangeClosed>>,
}

const SPANS: [(&str, Span); 20] = [
    (
        "across a DST transition forward in New York",
        Span {
            start: (2024, 3, 9, 0),
            end: (2024, 3, 12, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "across a DST transition back in New York",
        Span {
            start: (2024, 11, 2, 0),
            end: (2024, 11, 5, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "across a DST transition forward in Berlin",
        Span {
            start: (2024, 3, 29, 0),
            end: (2024, 4, 2, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "across a DST transition back in Berlin",
        Span {
            start: (2024, 10, 26, 0),
            end: (2024, 10, 29, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "four days of no change",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 5, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "four days back",
        Span {
            start: (2024, 1, 5, 0),
            end: (2024, 1, 1, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "no time",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 1, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "ten microseconds",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 1, 0),
            microseconds: 10,
            raw: None,
        },
    ),
    (
        "a year",
        Span {
            start: (2024, 1, 1, 0),
            end: (2025, 1, 1, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "five centuries",
        Span {
            start: (1700, 1, 1, 0),
            end: (2200, 1, 1, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "a million years",
        Span {
            start: (-262_000, 1, 1, 0),
            end: (262_000, 1, 1, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "datetimes past what the calendar reads",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 1, 0),
            microseconds: 0,
            raw: Some([9_000_000_000_000_000_000, 9_100_000_000_000_000_000]),
        },
    ),
    (
        "datetimes before what the calendar reads",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 1, 0),
            microseconds: 0,
            raw: Some([-9_100_000_000_000_000_000, -9_000_000_000_000_000_000]),
        },
    ),
    (
        "ending within a day of the calendar's last day",
        Span {
            start: (262_142, 12, 28, 0),
            end: (262_142, 12, 31, 1),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "ending a week before the calendar's last day",
        Span {
            start: (262_142, 12, 10, 0),
            end: (262_142, 12, 20, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "starting at the calendar's first day",
        Span {
            start: (-262_143, 1, 1, 0),
            end: (-262_143, 1, 4, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "starting four days after the calendar's first day",
        Span {
            start: (-262_143, 1, 5, 0),
            end: (-262_143, 1, 9, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "back from the calendar's last day",
        Span {
            start: (262_142, 12, 31, 1),
            end: (262_142, 12, 30, 0),
            microseconds: 0,
            raw: None,
        },
    ),
    (
        "in the last hour of the calendar's last day",
        Span {
            start: (262_142, 12, 31, 23),
            end: (262_142, 12, 31, 23),
            microseconds: 10,
            raw: None,
        },
    ),
    (
        "datetimes from the calendar to past it",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 1, 0),
            microseconds: 0,
            raw: Some([8_000_000_000_000_000_000, 9_000_000_000_000_000_000]),
        },
    ),
];

/// The spans that are far, whose end no range of a few values of the intervals above reaches, or
/// whose ends are out of the range of the calendar.
const FAR_SPANS: [&str; 10] = [
    "ending within a day of the calendar's last day",
    "in the last hour of the calendar's last day",
    "ending a week before the calendar's last day",
    "starting at the calendar's first day",
    "starting four days after the calendar's first day",
    "five centuries",
    "a million years",
    "datetimes past what the calendar reads",
    "datetimes before what the calendar reads",
    "datetimes from the calendar to past it",
];

/// The intervals at the edges of the time units, and the forms Polars refuses or panics on.
const INTERVALS: [(&str, i128); 28] = [
    ("1ns", 1),
    ("999ns", 999),
    ("1us", 1_000),
    ("1001ns", 1_001),
    ("1ms", 1_000_000),
    ("999us", 999_000),
    ("1s", 1_000_000_000),
    ("1h", 3_600_000_000_000),
    ("12h", 43_200_000_000_000),
    ("23h", 82_800_000_000_000),
    ("25h", 90_000_000_000_000),
    ("1d", 82_800_000_000_000),
    ("1d1h", 86_400_000_000_000),
    ("2d", 165_600_000_000_000),
    ("1w", 579_600_000_000_000),
    ("1mo", 2_419_200_000_000_000),
    ("1q", 7_257_600_000_000_000),
    ("1y", 29_030_400_000_000_000),
    ("0d", 0),
    ("0ns", 0),
    ("-1d", 0),
    ("1d1ns", 82_800_000_000_001),
    ("1mo1d", 2_502_000_000_000_000),
    ("1x", 0),
    ("99999999999y", 0),
    ("9223372036854775808ns", 0),
    ("106752d", 0),
    ("15250w", 0),
];

/// The intervals above that are whole days, weeks, months, quarters or years.
const WHOLE_DAYS: [&str; 7] = ["1d", "2d", "1w", "1mo", "1q", "1y", "1mo1d"];

/// The intervals above that are too large: 106752 days are more than an `i64` of nanoseconds, and
/// 15250 weeks, a week being at most 6 days and a day of 25 hours and a nanosecond, are more than
/// one as well.
const TOO_LARGE_INTERVALS: [&str; 4] =
    ["99999999999y", "9223372036854775808ns", "106752d", "15250w"];

/// How many values a range of more than the engine asks Polars to make is: a million.
const MOST_ASKED: i128 = 1_000_000;

fn shapes() -> Choices<Shape> {
    let mut shapes = vec![
        (
            "date_range".to_owned(),
            Shape {
                of: Of::Date,
                unit: None,
                bounds: None,
                zone: None,
                bounds_zone: None,
            },
        ),
        (
            "time_range".to_owned(),
            Shape {
                of: Of::Time,
                unit: None,
                bounds: None,
                zone: None,
                bounds_zone: None,
            },
        ),
    ];
    for (unit, word) in [
        (None, "a unit of its own"),
        (Some(TimeUnit::Nanoseconds), "ns"),
        (Some(TimeUnit::Microseconds), "us"),
        (Some(TimeUnit::Milliseconds), "ms"),
    ] {
        for zone in [
            None,
            Some("UTC"),
            Some("Europe/Berlin"),
            Some("America/New_York"),
            Some("+01:00"),
        ] {
            shapes.push((
                format!("datetime_range, {word}, {}", zone.unwrap_or("no zone")),
                Shape {
                    of: Of::Datetime,
                    unit,
                    bounds: unit,
                    zone,
                    bounds_zone: zone,
                },
            ));
        }
    }
    // The bounds of a range made in a time unit are made in microseconds unless they say another:
    // the range casts them.
    for (unit, word) in [
        (TimeUnit::Nanoseconds, "ns"),
        (TimeUnit::Milliseconds, "ms"),
    ] {
        for zone in [None, Some("UTC"), Some("Europe/Berlin")] {
            shapes.push((
                format!(
                    "datetime_range, {word} of bounds in microseconds, {}",
                    zone.unwrap_or("no zone")
                ),
                Shape {
                    of: Of::Datetime,
                    unit: Some(unit),
                    bounds: None,
                    zone,
                    bounds_zone: zone,
                },
            ));
        }
    }
    // Naive bounds, or bounds in UTC, cast to the time zone of the range, whose `Datetime` value in
    // the time zone Polars computes through chrono.
    for zone in ["Europe/Berlin", "America/New_York", "Asia/Kolkata"] {
        for (bounds_zone, word) in [(None, "naive"), (Some("UTC"), "UTC")] {
            shapes.push((
                format!("datetime_range, {word} bounds cast to {zone}"),
                Shape {
                    of: Of::Datetime,
                    unit: None,
                    bounds: None,
                    zone: Some(zone),
                    bounds_zone,
                },
            ));
        }
    }
    Choices::of("shape", shapes)
}

fn spans() -> Choices<Span> {
    Choices::of("span", SPANS)
}

fn intervals() -> Choices<Interval> {
    Choices::of(
        "interval",
        INTERVALS.map(|(text, least)| {
            let too_large = TOO_LARGE_INTERVALS.contains(&text);
            let label = if too_large {
                format!("{text} [too large]")
            } else {
                text.to_owned()
            };
            (
                label,
                Interval {
                    text,
                    least,
                    too_large,
                    whole_days: WHOLE_DAYS.contains(&text) || TOO_LARGE_INTERVALS.contains(&text),
                },
            )
        }),
    )
}

fn closings() -> Choices<Option<RangeClosed>> {
    Choices::of(
        "closed",
        [
            ("omitted", None),
            ("both", Some(RangeClosed::Both)),
            ("left", Some(RangeClosed::Left)),
            ("right", Some(RangeClosed::Right)),
            ("none", Some(RangeClosed::None)),
        ],
    )
}

fn literal(value: i64) -> Box<TemporalConstant> {
    Box::new(TemporalConstant::Literal {
        value: LiteralValue::Integer(value),
        dtype: None,
        allow_object: false,
    })
}

fn date_parts((year, month, day, _): (i64, i64, i64, i64)) -> DateParts {
    DateParts {
        year: literal(year),
        month: literal(month),
        day: literal(day),
    }
}

/// The constant at one end of the span: a `Date`, a `Datetime` or a `Time`.
fn constant(shape: &Shape, span: &Span, at_end: bool) -> RangeBound<Box<TemporalConstant>> {
    let (day, microseconds) = if at_end {
        (span.end, span.microseconds)
    } else {
        (span.start, 0)
    };
    if let (Some(raw), Of::Datetime) = (span.raw, shape.of) {
        return RangeBound::Constant(Box::new(TemporalConstant::Literal {
            value: LiteralValue::Integer(raw[usize::from(at_end)]),
            dtype: Some(Dtype::Datetime(TimeUnit::Microseconds, None)),
            allow_object: false,
        }));
    }
    let clock = TimeParts {
        hour: Some(literal(day.3)),
        microsecond: (microseconds != 0).then(|| literal(microseconds)),
        ..TimeParts::default()
    };
    RangeBound::Constant(Box::new(match shape.of {
        Of::Date => TemporalConstant::Date(date_parts(day)),
        Of::Time => TemporalConstant::Time(clock),
        Of::Datetime => TemporalConstant::Datetime {
            date: date_parts(day),
            time: clock,
            time_unit: shape.bounds,
            time_zone: shape.bounds_zone.map(str::to_owned),
            ambiguous: None,
        },
    }))
}

fn request(
    shape: &Shape,
    span: &Span,
    interval: &str,
    closed: Option<RangeClosed>,
) -> RangeRequest {
    let range = TemporalRange {
        start: constant(shape, span, false),
        end: constant(shape, span, true),
        interval: Some(interval.to_owned()),
        closed,
        eager: false,
        for_each_row: false,
    };
    match shape.of {
        Of::Date => RangeRequest::Date(range),
        Of::Time => RangeRequest::Time(range),
        Of::Datetime => RangeRequest::Datetime {
            range,
            time_unit: shape.unit,
            time_zone: shape.zone.map(str::to_owned),
        },
    }
}

/// What Polars says when it makes the range.
enum Polars {
    Makes(usize),
    Refuses(String),
    Panics(String),
}

fn native_unit(unit: TimeUnit) -> NativeUnit {
    match unit {
        TimeUnit::Nanoseconds => NativeUnit::Nanoseconds,
        TimeUnit::Microseconds => NativeUnit::Microseconds,
        TimeUnit::Milliseconds => NativeUnit::Milliseconds,
    }
}

fn polars_makes(shape: &Shape, span: &Span, interval: &str, closed: Option<RangeClosed>) -> Polars {
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let first = |text: &str| text.split("\n\n").next().unwrap_or(text).to_owned();
        let closed = match closed {
            None | Some(RangeClosed::Both) => ClosedWindow::Both,
            Some(RangeClosed::Left) => ClosedWindow::Left,
            Some(RangeClosed::Right) => ClosedWindow::Right,
            Some(RangeClosed::None) => ClosedWindow::None,
        };
        let parsed = Duration::try_parse(interval).map_err(|error| first(&error.to_string()))?;
        let zone = match shape.zone {
            None => None,
            Some(name) => {
                TimeZone::opt_try_new(Some(name)).map_err(|error| first(&error.to_string()))?
            }
        };
        let raw = |at_end: bool| {
            span.raw.filter(|_| shape.of == Of::Datetime).map(|raw| {
                lit(Scalar::new(
                    DataType::Datetime(NativeUnit::Microseconds, None),
                    AnyValue::Datetime(raw[usize::from(at_end)], NativeUnit::Microseconds, None),
                ))
            })
        };
        let bounds_zone = match shape.bounds_zone {
            None => None,
            Some(name) => {
                TimeZone::opt_try_new(Some(name)).map_err(|error| first(&error.to_string()))?
            }
        };
        let datetime = |end: (i64, i64, i64, i64), microseconds: i64| {
            datetime(DatetimeArgs {
                year: lit(end.0),
                month: lit(end.1),
                day: lit(end.2),
                hour: lit(end.3),
                minute: lit(0_i64),
                second: lit(0_i64),
                microsecond: lit(microseconds),
                time_unit: shape.bounds.map_or(NativeUnit::Microseconds, native_unit),
                time_zone: bounds_zone.clone(),
                ambiguous: lit("raise"),
            })
        };
        let time_of_day = |hour: i64, microseconds: i64| {
            lit(Scalar::new(
                DataType::Time,
                AnyValue::Time((hour * 3_600_000_000 + microseconds) * 1_000),
            ))
        };
        let made = match shape.of {
            Of::Date => date_range(
                Some(datetime(span.start, 0).cast(DataType::Date)),
                Some(datetime(span.end, 0).cast(DataType::Date)),
                Some(parsed),
                None,
                closed,
            ),
            Of::Time => {
                if let Some(unit) = ["y", "mo", "w", "d"]
                    .into_iter()
                    .find(|unit| interval.contains(unit))
                {
                    return Err(format!(
                        "invalid interval unit for time_range: found '{unit}'"
                    ));
                }
                Ok(time_range(
                    time_of_day(span.start.3, 0),
                    time_of_day(span.end.3, span.microseconds),
                    parsed,
                    closed,
                ))
            }
            Of::Datetime => datetime_range(
                Some(raw(false).unwrap_or_else(|| datetime(span.start, 0))),
                Some(raw(true).unwrap_or_else(|| datetime(span.end, span.microseconds))),
                Some(parsed),
                None,
                closed,
                // Python counts in nanoseconds where the interval says them and no unit is given.
                shape
                    .unit
                    .map(native_unit)
                    .or_else(|| interval.contains("ns").then_some(NativeUnit::Nanoseconds)),
                zone.clone(),
            ),
        }
        .map_err(|error| first(&error.to_string()))?;
        DataFrame::new(1, vec![Series::new("row".into(), [0_i64]).into()])
            .map_err(|error| error.to_string())?
            .lazy()
            .select([made.alias("range")])
            .collect()
            .map(|frame| frame.height())
            .map_err(|error| first(&error.to_string()))
    }));
    match asked {
        Ok(Ok(count)) => Polars::Makes(count),
        Ok(Err(reason)) => Polars::Refuses(reason),
        Err(payload) => Polars::Panics(payload_words(payload.as_ref())),
    }
}

/// Whether Polars refuses to make the `Datetime` values that bound the range, asked of them alone.
fn polars_refuses_the_bounds(shape: &Shape, span: &Span) -> bool {
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let zone = match shape.bounds_zone {
            None => None,
            Some(name) => TimeZone::opt_try_new(Some(name)).ok()?,
        };
        let datetime = |end: (i64, i64, i64, i64)| {
            datetime(DatetimeArgs {
                year: lit(end.0),
                month: lit(end.1),
                day: lit(end.2),
                hour: lit(end.3),
                minute: lit(0_i64),
                second: lit(0_i64),
                microsecond: lit(0_i64),
                time_unit: shape.bounds.map_or(NativeUnit::Microseconds, native_unit),
                time_zone: zone.clone(),
                ambiguous: lit("raise"),
            })
        };
        Some(
            DataFrame::new(1, vec![Series::new("row".into(), [0_i64]).into()])
                .ok()?
                .lazy()
                .select([datetime(span.start), datetime(span.end)])
                .collect()
                .is_err(),
        )
    }));
    matches!(asked, Ok(Some(true)))
}

fn payload_words(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_else(|| "a panic with no message".to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// The engine counts the values Polars makes, or both refuse.
    Agreed,
    /// Polars panics, and the engine refuses before it is asked.
    Prevented,
    /// Of more values than the engine asks Polars to make, which it does not count.
    NotCounted,
    /// An interval whose amounts overflow, which Polars is not asked.
    NotAsked,
    /// The engine refuses a range within a day of the calendar's bounds, which Polars makes.
    Margin,
    /// A far range of intervals that need the calendar, which Polars panics on or refuses before it
    /// makes a value, of more values than the grid asks Polars to make.
    NotMade,
    /// A build with debug assertions panics, in the engine and in Polars, in the same words.
    DebugAssertion,
    /// The engine refuses an interval of a range that starts after it ends, which Polars makes no
    /// value of and does not read the interval of.
    Stricter,
    /// The engine does not know the count of a range that starts after it ends, which is zero.
    Uncounted,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::Prevented,
        Self::NotCounted,
        Self::NotAsked,
        Self::NotMade,
        Self::Margin,
        Self::DebugAssertion,
        Self::Stricter,
        Self::Uncounted,
        Self::Differs,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::Prevented => "Polars panics, the engine refuses first",
            Self::NotCounted => "not counted",
            Self::NotAsked => "Polars not asked",
            Self::NotMade => "refused before it is made",
            Self::Margin => "refused within a day of the calendar's edge",
            Self::DebugAssertion => "the engine panics as Polars does",
            Self::Stricter => "engine stricter",
            Self::Uncounted => "count not known",
            Self::Differs => "differs",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::Agreed | Self::Prevented)
    }

    fn is_judged(self) -> bool {
        !matches!(self, Self::NotCounted | Self::NotAsked | Self::NotMade)
    }
}

#[derive(Clone)]
struct Verdict(Kind, String);

impl Outcome for Verdict {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

/// The amounts of an interval: its months, weeks, days and nanoseconds.
fn amounts(text: &str) -> (i128, i128, i128, i128) {
    let (mut months, mut weeks, mut days, mut nanoseconds) = (0, 0, 0, 0);
    let mut rest = text.trim_start_matches(['+', '-']);
    while let Some(at) = rest.find(|character: char| !character.is_ascii_digit()) {
        let amount: i128 = rest[..at].parse().unwrap_or(0);
        let unit_length = rest[at..]
            .find(|character: char| character.is_ascii_digit())
            .unwrap_or(rest.len() - at);
        match &rest[at..at + unit_length] {
            "y" => months += 12 * amount,
            "q" => months += 3 * amount,
            "mo" => months += amount,
            "w" => weeks += amount,
            "d" => days += amount,
            "h" => nanoseconds += amount * 3_600_000_000_000,
            "m" => nanoseconds += amount * 60_000_000_000,
            "s" => nanoseconds += amount * 1_000_000_000,
            "ms" => nanoseconds += amount * 1_000_000,
            "us" => nanoseconds += amount * 1_000,
            "ns" => nanoseconds += amount,
            _ => {}
        }
        rest = &rest[at + unit_length..];
    }
    (months, weeks, days, nanoseconds)
}

/// Whether Polars, which steps a range from its start through chrono where its interval needs the
/// calendar, panics on it or refuses it before it makes a value, computed as its source does: a
/// start or an end out of the range of the calendar, and a width in the time unit that an `i64`
/// holds twice over, by which it sizes the range.
fn doomed(
    shape: &Shape,
    span: &Span,
    interval: &Interval,
    closed: Option<RangeClosed>,
    tick: i128,
) -> bool {
    // A `Datetime` in nanoseconds that an `i64` of nanoseconds does not hold, which Polars panics
    // on as it makes it.
    if shape.of == Of::Datetime && shape.bounds == Some(TimeUnit::Nanoseconds) && span.raw.is_none()
    {
        let (first, last) = span.ends(Of::Datetime);
        let held = i128::from(i64::MIN)..=i128::from(i64::MAX);
        if !held.contains(&first) || !held.contains(&last) {
            return true;
        }
    }
    let (months, weeks, days, nanoseconds) = amounts(interval.text);
    let plain_zone = matches!(shape.zone, None | Some("UTC"));
    // Bounds cast to a time zone other than UTC are computed through chrono, whatever the interval
    // is.
    if shape.of == Of::Datetime && !plain_zone {
        let (first, last) = span.ends(shape.of);
        let chrono_first = civil_nanoseconds((-262_143, 1, 1, 0));
        let chrono_last = civil_nanoseconds((262_142, 12, 31, 0)) + 86_400_000_000_000 - 1;
        if !(chrono_first..=chrono_last).contains(&first)
            || !(chrono_first..=chrono_last).contains(&last)
        {
            return true;
        }
    }
    let needs_the_calendar =
        shape.of != Of::Time && (months != 0 || (!plain_zone && (weeks != 0 || days != 0)));
    if !needs_the_calendar {
        return false;
    }
    // A date range is made in microseconds.
    let tick = if shape.of == Of::Date { 1_000 } else { tick };
    let (first, last) = span.ends(shape.of);
    let (start, end) = (first.div_euclid(tick), last.div_euclid(tick));
    if start > end {
        return false;
    }
    let held = i128::from(i64::MIN)..=i128::from(i64::MAX);
    if !held.contains(&start) || !held.contains(&end) {
        return false;
    }
    let chrono_first = civil_nanoseconds((-262_143, 1, 1, 0)).div_euclid(tick);
    let chrono_last =
        (civil_nanoseconds((262_142, 12, 31, 0)) + 86_400_000_000_000 - 1).div_euclid(tick);
    let steps_from_start = !(closed == Some(RangeClosed::Left) && start == end);
    let day = 86_400_000_000_000 / tick;
    let duration = months * 28 * day + weeks * 7 * day + days * day + nanoseconds / tick;
    let wide = end - start;
    let wraps = wide > i128::from(i64::MAX) && duration > 0 && (wide - (1 << 64)) / duration <= -2;
    (steps_from_start && !(chrono_first..=chrono_last).contains(&start))
        || end > chrono_last
        || wraps
}

/// Whether a range of intervals that need the calendar in a time zone other than UTC runs, in
/// Polars, so near the first or the last `Datetime` the calendar holds that a step, or the UTC
/// offset of the time zone, can take a value out of it: the start within a day of the first, or the
/// end and the longest step of the interval and a day after the last. Polars steps the range in the
/// time zone's local time, through the offset, which is at most a day, and computes the step after
/// the last value too.
fn near_the_calendar_edge(shape: &Shape, span: &Span, interval: &Interval) -> bool {
    const DAY: i128 = 86_400_000_000_000;
    let (months, weeks, days, nanoseconds) = amounts(interval.text);
    let plain_zone = matches!(shape.zone, None | Some("UTC"));
    if shape.of != Of::Datetime || plain_zone || (months == 0 && weeks == 0 && days == 0) {
        return false;
    }
    let (start, end) = span.ends(shape.of);
    if start > end {
        return false;
    }
    let chrono_first = civil_nanoseconds((-262_143, 1, 1, 0));
    let chrono_last = civil_nanoseconds((262_142, 12, 31, 0)) + DAY - 1;
    // The longest an interval may step: a month 31 days and an hour, a week 6 days and a day of 25
    // hours and a nanosecond, and a day 25 hours and a nanosecond.
    let longest = months * (31 * 24 + 1) * 3_600_000_000_000
        + weeks * (6 * DAY + 25 * 3_600_000_000_000 + 1)
        + days * (25 * 3_600_000_000_000 + 1)
        + nanoseconds;
    start < chrono_first + DAY || end + longest + DAY > chrono_last
}

fn judge(point: &Point) -> Judged<Verdict> {
    let shape = point.shape.as_ref().expect("a shape");
    let span = point.span.as_ref().expect("a span");
    let interval = point.interval.as_ref().expect("an interval");
    let closed = point.closed.expect("a closing");
    let asked = request(shape, span, interval.text, closed);
    let context = RequestContext::within(std::time::Duration::from_secs(3600));
    let engine = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture_engine().range_count(&context, &asked)
    }));
    // The time unit the range counts in: the one it says, or nanoseconds where its interval does,
    // and microseconds otherwise, as Python does.
    let tick = match shape.unit {
        Some(TimeUnit::Nanoseconds) => 1,
        Some(TimeUnit::Milliseconds) => 1_000_000,
        Some(TimeUnit::Microseconds) => 1_000,
        None if interval.text.contains("ns") => 1,
        None => 1_000,
    };
    // A range that Polars refuses at once needs no values made: a date range of less than a day, a
    // time range of calendar units, and an interval that is less than the unit counts.
    let refused_at_once = match shape.of {
        Of::Date => !interval.whole_days,
        Of::Time => ["y", "mo", "w", "d"]
            .into_iter()
            .any(|unit| interval.text.contains(unit)),
        Of::Datetime => interval.least > 0 && interval.least < tick,
    };
    if interval.too_large && !refused_at_once {
        return Judged::new(match &engine {
            Ok(Err(QueryError::Rejected(RangeError::Polars(reason)))) if reason == TOO_LARGE => {
                Verdict(Kind::NotAsked, TOO_LARGE.to_owned())
            }
            other => Verdict(
                Kind::Differs,
                format!("the interval is too large for Polars; the engine says {other:?}"),
            ),
        });
    }
    let reversed = span.nanoseconds(shape.of) < 0;
    // A range of intervals that need the calendar that Polars panics on, or refuses, before it
    // makes a value: asked only where it would make a million values or fewer.
    if !refused_at_once
        && !interval.too_large
        && interval.least > 0
        && doomed(shape, span, interval, closed, tick)
    {
        if span.nanoseconds(shape.of) / interval.least > MOST_ASKED {
            return Judged::new(match &engine {
                Ok(Err(_)) => Verdict(Kind::NotMade, "refused before it is made".to_owned()),
                other => Verdict(
                    Kind::Differs,
                    format!("Polars cannot make the range, and the engine says {other:?}"),
                ),
            });
        }
        let polars = polars_makes(shape, span, interval.text, closed);
        let verdict = match (&engine, &polars) {
            (Ok(Err(_)), Polars::Refuses(_)) => Verdict(Kind::Agreed, String::new()),
            (Ok(Err(error)), Polars::Panics(panic)) if error.to_string() != *panic => {
                Verdict(Kind::Prevented, panic.clone())
            }
            (engine, polars) => Verdict(
                Kind::Differs,
                format!(
                    "the engine says {}; Polars {}",
                    match engine {
                        Ok(answer) => format!("{answer:?}"),
                        Err(payload) => format!("panics ({})", payload_words(payload.as_ref())),
                    },
                    match polars {
                        Polars::Makes(count) => format!("makes {count} values"),
                        Polars::Refuses(reason) => format!("refuses ({reason})"),
                        Polars::Panics(panic) => format!("panics ({panic})"),
                    }
                ),
            ),
        };
        return Judged::new(verdict).decided_by("the range made");
    }
    // Near a bound of the calendar the engine keeps a day from it, as the UTC offset of the time
    // zone is not asked: where Polars panics or refuses it agrees, and where Polars makes the range
    // it is stricter.
    if !refused_at_once
        && !interval.too_large
        && interval.least > 0
        && near_the_calendar_edge(shape, span, interval)
    {
        let polars = polars_makes(shape, span, interval.text, closed);
        let verdict = match (&engine, &polars) {
            (Ok(Err(_)), Polars::Refuses(_)) => Verdict(Kind::Agreed, String::new()),
            (Ok(Err(error)), Polars::Panics(panic)) if error.to_string() != *panic => {
                Verdict(Kind::Prevented, panic.clone())
            }
            (Ok(Err(_)), Polars::Makes(_)) => Verdict(
                Kind::Margin,
                "within a day of the calendar's edge".to_owned(),
            ),
            (Ok(Ok(RangeCount::Exact(count))), Polars::Makes(made)) if *count == *made as u64 => {
                Verdict(Kind::Agreed, String::new())
            }
            (engine, polars) => Verdict(
                Kind::Differs,
                format!(
                    "near the calendar's edge the engine says {}; Polars {}",
                    match engine {
                        Ok(answer) => format!("{answer:?}"),
                        Err(payload) => format!("panics ({})", payload_words(payload.as_ref())),
                    },
                    match polars {
                        Polars::Makes(count) => format!("makes {count} values"),
                        Polars::Refuses(reason) => format!("refuses ({reason})"),
                        Polars::Panics(panic) => format!("panics ({panic})"),
                    }
                ),
            ),
        };
        return Judged::new(verdict).decided_by("the range made");
    }
    // More values than a million are not made by the engine, and are not asked of Polars here.
    if !refused_at_once
        && interval.least > 0
        && span.nanoseconds(shape.of) / interval.least > MOST_ASKED
    {
        let verdict = match &engine {
            Ok(Ok(RangeCount::Unknown)) => {
                Verdict(Kind::NotCounted, "more than a million".to_owned())
            }
            // The bounds are asked of Polars alone, which makes no range: where it refuses them,
            // the engine's refusal of them is its own.
            Ok(Err(QueryError::Rejected(RangeError::Polars(_))))
                if polars_refuses_the_bounds(shape, span) =>
            {
                Verdict(Kind::Agreed, String::new())
            }
            other => Verdict(
                Kind::Differs,
                format!("more than a million values are not counted; the engine says {other:?}"),
            ),
        };
        return Judged::new(verdict);
    }
    let polars = polars_makes(shape, span, interval.text, closed);
    let verdict = match (&engine, &polars) {
        (Ok(Ok(RangeCount::Exact(count))), Polars::Makes(made)) if *count == *made as u64 => {
            Verdict(Kind::Agreed, String::new())
        }
        (Ok(Err(_)), Polars::Refuses(_)) => Verdict(Kind::Agreed, String::new()),
        // An interval that is zero, or less than the time unit, which Polars does not read of a
        // range that makes no value. A range with any other interval makes no value, and the engine
        // says so.
        (Ok(Err(_)), Polars::Makes(0)) if reversed && (interval.least == 0 || refused_at_once) => {
            Verdict(Kind::Stricter, "an interval of an empty range".to_owned())
        }
        (Ok(Ok(RangeCount::Unknown)), Polars::Makes(0)) if reversed => {
            Verdict(Kind::Uncounted, "a reversed range".to_owned())
        }
        // Bounds that Polars cannot hold in the time unit its interval counts in, which it refuses
        // with a cast error and not a panic, where the engine does not count them.
        (Ok(Ok(RangeCount::Unknown)), Polars::Refuses(reason))
            if reversed && reason.contains("conversion from") =>
        {
            Verdict(Kind::Uncounted, "a reversed range".to_owned())
        }
        (Ok(Err(error)), Polars::Panics(panic)) if error.to_string() != *panic => {
            Verdict(Kind::Prevented, panic.clone())
        }
        (Err(payload), Polars::Panics(panic)) if payload_words(payload.as_ref()) == *panic => {
            Verdict(Kind::DebugAssertion, panic.clone())
        }
        (engine, polars) => Verdict(
            Kind::Differs,
            format!(
                "the engine says {}; Polars {}",
                match engine {
                    Ok(answer) => format!("{answer:?}"),
                    Err(payload) => format!("panics ({})", payload_words(payload.as_ref())),
                },
                match polars {
                    Polars::Makes(count) => format!("makes {count} values"),
                    Polars::Refuses(reason) => format!("refuses ({reason})"),
                    Polars::Panics(panic) => format!("panics ({panic})"),
                }
            ),
        ),
    };
    Judged::new(verdict).decided_by("the range made")
}

#[test]
fn a_range_of_literal_bounds_is_counted_as_polars_makes_it_and_never_asked_to_panic() {
    const TEST: &str = "range_counts::a_range_of_literal_bounds_is_counted_as_polars_makes_it_and_never_asked_to_panic";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let mut known = vec![Known::new(
            Kind::NotCounted,
            Pattern::new(),
            "the range is of more than a million values, which the engine does not ask Polars to \
             make, so that its count is not known: it holds of every cell whose range is that \
             long, whatever its shape, span, interval and closing",
        )
        .saying("more than a million")];
        known.push(
            Known::new(
                Kind::NotAsked,
                Pattern::new().contains_one_of("interval", ["[too large]"]),
                "the amounts of the interval add up to more than an i64 of nanoseconds, in the \
                 length of it or in the longest it may be. Polars adds them unchecked, so that a \
                 build with overflow checks panics and one without wraps around to another \
                 duration; the engine refuses it before it asks, in every build",
            )
            .saying(TOO_LARGE),
        );
        known.push(
            Known::new(
                Kind::Stricter,
                Pattern::new().one_of(
                    "span",
                    ["four days back", "back from the calendar's last day"],
                ),
                "Polars returns no value for a range that starts after it ends, before it reads \
                 its interval; the engine refuses an interval that is zero, or less than the time \
                 unit, or a time range given calendar units (years, months, weeks or days), or a \
                 date range given less than a day, in every context, as it does of a value that \
                 Polars skips and the engine does not",
            )
            .saying("an interval of an empty range"),
        );
        known.push(
            Known::new(
                Kind::Uncounted,
                Pattern::new().one_of(
                    "span",
                    ["four days back", "back from the calendar's last day"],
                ),
                "the engine bounds the number of values it asks Polars to make by the distance \
                 between the ends, whichever end is first, so that a reversed range of intervals \
                 less than a second is not counted, where Polars gives no value, or refuses the \
                 bounds it cannot cast to the time unit of the interval, as the years the calendar \
                 holds and an i64 of nanoseconds does not, with a cast error and not a panic",
            )
            .saying("a reversed range"),
        );
        known.push(
            Known::new(
                Kind::NotMade,
                Pattern::new().one_of("span", FAR_SPANS),
                "Polars steps a range of intervals that need the calendar from its start through \
                 chrono, which it `expect`s to read it, and sizes the range by an `i64` \
                 subtraction of its ends that wraps, and panics or refuses before it makes a \
                 value; of more values than a million it is not asked, as the engine does not ask \
                 for them, and the engine refuses it",
            )
            .saying("refused before it is made"),
        );
        known.push(
            Known::new(
                Kind::Margin,
                Pattern::new().one_of(
                    "span",
                    [
                        "ending within a day of the calendar's last day",
                        "in the last hour of the calendar's last day",
                        "starting at the calendar's first day",
                    ],
                ),
                "Polars steps a range of intervals that need the calendar in a time zone other \
                 than UTC in the local time of the time zone, which it computes through the UTC \
                 offset of the time zone at that instant, and computes the step after the last \
                 value; a `Datetime` of the calendar within the offset or the step of its bound is \
                 panicked on, or not, by the offset and the step the engine does not read, so that \
                 it keeps a day and the longest step from the bound, and refuses a range Polars \
                 makes there. Among them are the cells of the span in the last hour in \
                 milliseconds, closed on the left, whose start and end are the same instant in the \
                 time unit: Polars makes no value of them without taking a step, and the engine \
                 refuses them by the margin, stricter by design",
            )
            .saying("within a day of the calendar's edge"),
        );
        if cfg!(debug_assertions) {
            known.push(
                Known::new(
                    Kind::DebugAssertion,
                    Pattern::new()
                        .contains_one_of("shape", ["America/New_York", "Europe/Berlin"])
                        .one_of(
                            "span",
                            [
                                "across a DST transition forward in New York",
                                "across a DST transition forward in Berlin",
                            ],
                        )
                        .one_of("interval", ["1d", "1d1ns", "2d"])
                        .one_of("closed", ["omitted", "both", "left"]),
                    "Polars asserts in a debug build that every time-zone-aware day has 24 hours, \
                     in the estimate of the size of a range of days, weeks or months in a time \
                     zone; the assertion fails across a DST transition forward, and the release \
                     builds the range. The closing `left` is among those named, as `both` and the \
                     default are, because Polars' `debug_assert!(size >= ts.len())` is on its path \
                     too. Polars estimates `size = (end - start) / 24h + 1`; `right` and `none` \
                     start at `i = 1`, so they push one value fewer, and a single DST transition \
                     forward adds one local day. `left` passes the estimate only when its last \
                     value stays below the end, which it does only for bounds in UTC cast to a \
                     time zone. In Berlin, from 3/29 to 4/2 by `1d`, where the size is 4, bounds \
                     in the time zone or naive bounds give 5 values closed on both, 4 on the left, \
                     4 on the right and 3 on none, and bounds in UTC cast to the time zone give 5, \
                     5, 4 and 4",
                )
                .saying("assertion failed: size >= ts.len()"),
            );
        }
        let size = shapes().len() * spans().len() * intervals().len() * closings().len();
        let verdicts =
            super::panic_support::grid_in_a_process_of_its_own::<Point>("range-counts-literals")
                .axis(shapes(), |point, shape| point.shape = Some(shape.clone()))
                .axis(spans(), |point, span| point.span = Some(*span))
                .axis(intervals(), |point, interval| {
                    point.interval = Some(interval.clone());
                })
                .axis(closings(), |point, closed| point.closed = Some(*closed))
                .judge(|point| judge(point).second_judge(parity::unwired()));
        // What fails the run is said by the default hook.
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known, size / 2);
    });
}
