//! A range of dates, moments or times of day typed in, counted by the engine and made by Polars.
//!
//! The shapes are `date_range`, `time_range` and `datetime_range` in every unit and zone, the
//! spans are those across a clock going forward and back, and the intervals are the edges of
//! every unit. Polars, asked to make the range, is the oracle: the engine counts what Polars
//! makes, refuses what Polars refuses, and never asks Polars for what it panics on in a build
//! that runs: where a build with debug assertions asserts on a range of days in a zone across the
//! clocks going forward, which the release builds, the engine's answer is that panic, and the
//! cell is named by a line that only a build with debug assertions holds.

use dageist_engine_contract::TimeUnit;
use dageist_engine_contract::polars::{
    DateParts, LocalPolarsQuestions, QueryError, RangeBound, RangeClosed, RangeCount, RangeError,
    RangeRequest, TemporalConstant, TemporalRange, TimeParts,
};
use dageist_engine_contract::{LiteralValue, RequestContext};
use dageist_fuzz::grid::{Choices, Grid, Judged, Kind as GridKind, Known, Outcome, Pattern};
use dageist_polars_fuzz::fixture_engine;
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

/// A shape of range: what it is of, the unit it counts in where it says one, and its zone.
#[derive(Clone)]
struct Shape {
    of: Of,
    unit: Option<TimeUnit>,
    zone: Option<&'static str>,
}

/// A span in local civil time: a date and an hour at each end, and microseconds past the end.
#[derive(Clone, Copy)]
struct Span {
    start: (i64, i64, i64, i64),
    end: (i64, i64, i64, i64),
    microseconds: i64,
}

impl Span {
    /// The length in nanoseconds of what the range of `of` goes over between the ends, clocks left
    /// alone: the days and the hours of a date or a moment, the hours of a time of day.
    fn nanoseconds(&self, of: Of) -> i128 {
        const HOUR: i128 = 3_600_000_000_000;
        let days = |(year, month, day, hour): (i64, i64, i64, i64)| -> i128 {
            // Days from civil, for the dates the spans hold.
            let (year, month) = if month <= 2 {
                (year - 1, month + 12)
            } else {
                (year, month)
            };
            let era = year.div_euclid(400);
            let of_era = year.rem_euclid(400);
            let of_year = (153 * (month - 3) + 2) / 5 + day - 1;
            let of_day = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
            i128::from(era * 146_097 + of_day) * 24 * HOUR + i128::from(hour) * HOUR
        };
        let hours = (i128::from(self.end.3) - i128::from(self.start.3)) * HOUR;
        let micro = i128::from(self.microseconds) * 1_000;
        match of {
            Of::Time => hours + micro,
            Of::Date | Of::Datetime => days(self.end) - days(self.start) + micro,
        }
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
const TOO_LARGE: &str = "the duration is too large for Polars to hold";

#[derive(Default)]
struct Point {
    shape: Option<Shape>,
    span: Option<Span>,
    interval: Option<Interval>,
    closed: Option<Option<RangeClosed>>,
}

const SPANS: [(&str, Span); 9] = [
    (
        "across a clock going forward in New York",
        Span {
            start: (2024, 3, 9, 0),
            end: (2024, 3, 12, 0),
            microseconds: 0,
        },
    ),
    (
        "across a clock going back in New York",
        Span {
            start: (2024, 11, 2, 0),
            end: (2024, 11, 5, 0),
            microseconds: 0,
        },
    ),
    (
        "across a clock going forward in Berlin",
        Span {
            start: (2024, 3, 29, 0),
            end: (2024, 4, 2, 0),
            microseconds: 0,
        },
    ),
    (
        "across a clock going back in Berlin",
        Span {
            start: (2024, 10, 26, 0),
            end: (2024, 10, 29, 0),
            microseconds: 0,
        },
    ),
    (
        "four days of no change",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 5, 0),
            microseconds: 0,
        },
    ),
    (
        "four days back",
        Span {
            start: (2024, 1, 5, 0),
            end: (2024, 1, 1, 0),
            microseconds: 0,
        },
    ),
    (
        "no time",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 1, 0),
            microseconds: 0,
        },
    ),
    (
        "ten microseconds",
        Span {
            start: (2024, 1, 1, 0),
            end: (2024, 1, 1, 0),
            microseconds: 10,
        },
    ),
    (
        "a year",
        Span {
            start: (2024, 1, 1, 0),
            end: (2025, 1, 1, 0),
            microseconds: 0,
        },
    ),
];

/// The intervals at the edges of the units, and the forms Polars refuses or panics on.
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
                zone: None,
            },
        ),
        (
            "time_range".to_owned(),
            Shape {
                of: Of::Time,
                unit: None,
                zone: None,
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
                    zone,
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

/// The constant at one end of the span: a date, a moment or a time of day.
fn constant(
    shape: &Shape,
    end: (i64, i64, i64, i64),
    microseconds: i64,
) -> RangeBound<Box<TemporalConstant>> {
    let clock = TimeParts {
        hour: Some(literal(end.3)),
        microsecond: (microseconds != 0).then(|| literal(microseconds)),
        ..TimeParts::default()
    };
    RangeBound::Constant(Box::new(match shape.of {
        Of::Date => TemporalConstant::Date(date_parts(end)),
        Of::Time => TemporalConstant::Time(clock),
        Of::Datetime => TemporalConstant::Datetime {
            date: date_parts(end),
            time: clock,
            time_unit: shape.unit,
            time_zone: shape.zone.map(str::to_owned),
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
        start: constant(shape, span.start, 0),
        end: constant(shape, span.end, span.microseconds),
        interval: Some(interval.to_owned()),
        closed,
        eager: false,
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
        let moment = |end: (i64, i64, i64, i64), microseconds: i64| {
            datetime(DatetimeArgs {
                year: lit(end.0),
                month: lit(end.1),
                day: lit(end.2),
                hour: lit(end.3),
                minute: lit(0_i64),
                second: lit(0_i64),
                microsecond: lit(microseconds),
                time_unit: shape.unit.map_or(NativeUnit::Microseconds, native_unit),
                time_zone: zone.clone(),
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
                Some(moment(span.start, 0).cast(DataType::Date)),
                Some(moment(span.end, 0).cast(DataType::Date)),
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
                Some(moment(span.start, 0)),
                Some(moment(span.end, span.microseconds)),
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

fn payload_words(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_else(|| "a panic with no text".to_owned())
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
    /// A build with debug assertions panics, in the engine and in Polars, in the same words.
    DebugAssertion,
    /// The engine refuses an interval of a range that starts after it ends, which Polars makes no
    /// value of and does not read the interval of.
    Stricter,
    /// The engine does not know the count of a range that starts after it ends, which is none.
    Uncounted,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::Prevented,
        Self::NotCounted,
        Self::NotAsked,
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
            Self::DebugAssertion => "debug assertion",
            Self::Stricter => "engine stricter",
            Self::Uncounted => "count not known",
            Self::Differs => "differs",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::Agreed | Self::Prevented)
    }

    fn is_judged(self) -> bool {
        !matches!(self, Self::NotCounted | Self::NotAsked)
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

fn judge(point: &Point) -> Judged<Verdict> {
    let shape = point.shape.as_ref().expect("a shape");
    let span = point.span.as_ref().expect("a span");
    let interval = point.interval.as_ref().expect("an interval");
    let closed = point.closed.expect("a closing");
    let asked = request(shape, span, interval.text, closed);
    let context = RequestContext::local();
    let engine = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture_engine().range_count(&context, &asked)
    }));
    // The unit the range counts in: the one it says, or nanoseconds where its interval does, and
    // microseconds otherwise, as Python does.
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
    // More values than a million are not made by the engine, and are not asked of Polars here.
    if !refused_at_once
        && interval.least > 0
        && span.nanoseconds(shape.of) / interval.least > MOST_ASKED
    {
        let verdict = match &engine {
            Ok(Ok(RangeCount::Unknown)) => {
                Verdict(Kind::NotCounted, "more than a million".to_owned())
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
        (Ok(Err(_)), Polars::Makes(0)) if reversed => {
            Verdict(Kind::Stricter, "an interval of an empty range".to_owned())
        }
        (Ok(Ok(RangeCount::Unknown)), Polars::Makes(0)) if reversed => {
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
fn a_range_typed_in_is_counted_as_polars_makes_it_and_never_asked_to_panic() {
    const TEST: &str =
        "range_counts::a_range_typed_in_is_counted_as_polars_makes_it_and_never_asked_to_panic";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let mut known = vec![Known::new(
            Kind::NotCounted,
            Pattern::new(),
            "the range is of more than a million values, which the engine does not ask Polars to \
             make, so that its count is not known",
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
                Pattern::new().is("span", "four days back"),
                "Polars returns no value for a range that starts after it ends, before it reads \
                 its interval; the engine refuses an interval that is none, or below the unit, \
                 wherever the range stands, as it does of a value that Polars skips and the engine \
                 does not",
            )
            .saying("an interval of an empty range"),
        );
        known.push(
            Known::new(
                Kind::Uncounted,
                Pattern::new().is("span", "four days back"),
                "the engine bounds the number of values it asks Polars to make by the distance \
                 between the ends, whichever end is first, so that a reversed range of intervals \
                 below a second is not counted, where Polars gives none",
            )
            .saying("a reversed range"),
        );
        if cfg!(debug_assertions) {
            known.push(
                Known::new(
                    Kind::DebugAssertion,
                    Pattern::new(),
                    "Polars asserts in a debug build that every zoned day has 24 hours, in the \
                     estimate of the size of a range of days, weeks or months in a zone; the \
                     assertion fails across a clock going forward, and the release builds the range",
                )
                .saying("assertion failed: size >= ts.len()"),
            );
        }
        let size = shapes().len() * spans().len() * intervals().len() * closings().len();
        let verdicts = Grid::<Point>::new("range-counts-typed-in")
            .axis(shapes(), |point, shape| point.shape = Some(shape.clone()))
            .axis(spans(), |point, span| point.span = Some(*span))
            .axis(intervals(), |point, interval| {
                point.interval = Some(interval.clone());
            })
            .axis(closings(), |point, closed| point.closed = Some(*closed))
            .judge(judge);
        // What fails the run is said by the default hook.
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known, size / 2);
    });
}
