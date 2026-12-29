//! The grid of this file asks the engine and Polars about a duration string. It asks this on each
//! `Date` and `Datetime` receiver of a method that reads the string.
//!
//! The methods are those the catalogue says read a duration string, the receivers are a `Date` and
//! a `Datetime` of each time unit, naive and time-zone-aware, and the durations are the edges of
//! every unit Polars reads, with the forms that are no duration. Polars, executed on the rows of
//! the receiver, is the oracle: the engine accepts what Polars executes, refuses what Polars
//! refuses in Polars' words, and refuses what Polars panics on in words of its own, before Polars
//! is asked: a duration string is a value and no expression, which the worker would answer as
//! "Polars panicked" and be replaced after, its handles gone stale, so the refusal is kept for the
//! words that name the duration.
//!
//! The grid runs in a process of its own, with no panic hook, for Polars panics on some cells and
//! a panic is only a finding where the engine's answer is the words it panics with.

use dageist_catalog::Entry;
use dageist_engine_contract::polars::DurationUse;
use dageist_fuzz::grid::{Choices, Judged, Kind as GridKind, Known, Outcome, Pattern};
use dageist_polars::catalog::check_duration;
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::world::World;
use polars::prelude::{
    DataFrame, DataType, IntoLazy, NamedFrom, Series, TimeUnit, TimeZone, col, lit,
};

use super::support;

/// The words the engine refuses a duration that Polars cannot hold with.
const TOO_LARGE: &str =
    "Polars holds a `Duration` of at most `2^63 - 1` nanoseconds; write a shorter duration string";

/// A `Date` or `Datetime` receiver Polars reads a duration of.
#[derive(Clone)]
struct Receiver {
    dtype: DataType,
}

/// A string, and what its units add up to where it is a duration of integer amounts of units.
#[derive(Clone)]
struct DurationString {
    string: String,
    /// The amounts and the units they are of, where the string is made of them.
    parts: Vec<(u64, &'static str)>,
}

#[derive(Default)]
struct Point {
    method: Option<(&'static Entry, DurationUse)>,
    receiver: Option<Receiver>,
    duration: Option<DurationString>,
}

/// How a unit of a duration counts, in nanoseconds, as Polars casts it: its length, and the
/// longest it may be, where a month is 31 days and an hour, a week 6 days and a day, and a day 25
/// hours and a nanosecond.
fn counts_of(unit: &str) -> (i128, i128) {
    const MICRO: i128 = 1_000;
    const MILLI: i128 = 1_000 * MICRO;
    const SECOND: i128 = 1_000 * MILLI;
    const MINUTE: i128 = 60 * SECOND;
    const HOUR: i128 = 60 * MINUTE;
    const DAY: i128 = 24 * HOUR;
    const DAY_AT_MOST: i128 = 25 * HOUR + 1;
    match unit {
        "ns" => (1, 1),
        "us" => (MICRO, MICRO),
        "ms" => (MILLI, MILLI),
        "s" => (SECOND, SECOND),
        "m" => (MINUTE, MINUTE),
        "h" => (HOUR, HOUR),
        "d" => (DAY, DAY_AT_MOST),
        "w" => (7 * DAY, 6 * DAY + DAY_AT_MOST),
        "mo" => (28 * DAY, (31 * 24 + 1) * HOUR),
        "q" => (3 * 28 * DAY, 3 * (31 * 24 + 1) * HOUR),
        "y" => (12 * 28 * DAY, 12 * (31 * 24 + 1) * HOUR),
        other => panic!("{other} is no unit of a duration"),
    }
}

impl DurationString {
    /// Whether Polars cannot hold the length in the nanoseconds it adds its parts up in, either as
    /// long as it is or as long as it may be.
    fn overflows(&self) -> bool {
        let (mut duration, mut longest) = (0_i128, 0_i128);
        for (amount, unit) in &self.parts {
            let (short, long) = counts_of(unit);
            duration += i128::from(*amount) * short;
            longest += i128::from(*amount) * long;
        }
        let most = i128::from(i64::MAX);
        duration > most || longest > most
    }
}

const UNITS: [&str; 11] = ["ns", "us", "ms", "s", "m", "h", "d", "w", "mo", "q", "y"];

/// The amounts at the edges of the units: zero, one, a unit's worth of the finer one below it
/// and the one past it, and a million of it.
const AMOUNTS: [u64; 9] = [0, 1, 2, 999, 1000, 1001, 999_999, 1_000_000, 1_000_001];

/// Durations of more than one amount, and of one that is only the part of a unit.
const COMPOUNDS: [&[(u64, &str)]; 14] = [
    &[(0, "d"), (1, "ns")],
    &[(0, "d"), (999, "ns")],
    &[(0, "d"), (1, "us")],
    &[(0, "w"), (1, "ns")],
    &[(0, "mo"), (1, "ns")],
    &[(0, "ns"), (0, "us"), (0, "ms")],
    &[(1, "d"), (1, "ns")],
    &[(1, "mo"), (1, "ns")],
    &[(1, "ns"), (1, "us")],
    &[(2, "d"), (12, "h")],
    &[(1, "d"), (1, "h"), (1, "ns")],
    &[(1, "mo"), (1, "w"), (1, "d")],
    &[
        (106_751, "d"),
        (23, "h"),
        (47, "m"),
        (16, "s"),
        (854_775_807, "ns"),
    ],
    &[
        (106_751, "d"),
        (23, "h"),
        (47, "m"),
        (16, "s"),
        (854_775_808, "ns"),
    ],
];

/// Strings that are no duration, or a duration written with a sign.
const OTHER_STRINGS: [&str; 15] = [
    "", "-", "+", "d", "1", "1x", "1d-1h", "1.5d", "1 d", "1D", "+1ns", "-1ns", "-0d", "+0d", "-1d",
];

fn duration_strings() -> Choices<DurationString> {
    let mut made: Vec<DurationString> = Vec::new();
    for unit in UNITS {
        for amount in AMOUNTS {
            made.push(DurationString {
                string: format!("{amount}{unit}"),
                parts: vec![(amount, unit)],
            });
        }
    }
    for parts in COMPOUNDS {
        made.push(DurationString {
            string: parts
                .iter()
                .map(|(amount, unit)| format!("{amount}{unit}"))
                .collect(),
            parts: parts.to_vec(),
        });
    }
    for string in OTHER_STRINGS {
        made.push(DurationString {
            string: string.to_owned(),
            parts: Vec::new(),
        });
    }
    Choices::of(
        "duration",
        made.into_iter().map(|duration| {
            let label = if duration.overflows() {
                format!("{} [too large]", duration.string)
            } else {
                duration.string.clone()
            };
            (label, duration)
        }),
    )
}

/// The receivers: a `Date`, and a `Datetime` of every time unit, naive and with UTC, which the
/// world holds, and with the time zones named here, which no column of the world has.
fn receivers() -> Choices<Receiver> {
    let columns = World::get().columns("receiver");
    let world = Choices::of(
        "receiver",
        columns
            .iter()
            .filter(|(_, column)| matches!(column.dtype, DataType::Date | DataType::Datetime(..)))
            .map(|(label, column)| {
                (
                    label.to_owned(),
                    Receiver {
                        dtype: column.dtype.clone(),
                    },
                )
            }),
    )
    .leave_out(
        "every other dtype of the world",
        "a duration is read of a date or a datetime",
    );
    let mut zoned = Choices::new("receiver");
    for (unit, word) in [
        (TimeUnit::Nanoseconds, "ns"),
        (TimeUnit::Microseconds, "us"),
        (TimeUnit::Milliseconds, "ms"),
    ] {
        for zone in ["Europe/Berlin", "America/New_York", "+01:00"] {
            let named = TimeZone::opt_try_new(Some(zone))
                .expect("a zone Polars reads")
                .expect("a zone");
            zoned = zoned.with(
                format!("Datetime({word}, {zone})"),
                Receiver {
                    dtype: DataType::Datetime(unit, Some(named)),
                },
            );
        }
    }
    world.and(zoned)
}

fn methods() -> Choices<(&'static Entry, DurationUse)> {
    Choices::of(
        "method",
        dageist_catalog::entries()
            .iter()
            .filter_map(|entry| {
            entry
                .parameters()
                .iter()
                .find_map(|parameter| parameter.duration_string())
                .filter(|using| !using.follows_a_key() && !using.follows_an_index())
                .map(|using| (entry.id().as_str(), (entry, using)))
        }),
    )
    .leave_out(
        "the window groupings, `rolling` and `group_by_dynamic`, and `Expr.rolling`",
        "their durations follow the index column, which the grids of the window groupings and \
         those of `Expr.rolling` hold them on",
    )
    .leave_out(
        "the rolling methods with a duration string",
        "a window's length follows the key beside it, an integer as much as a datetime, and is \
         held with its key by the rolling grids",
    )
    .leave_out(
        "the exponentially weighted methods of a key",
        "a half-life follows the key beside it, which reads it as a window's length is read, and is \
         held with its key by the exponentially weighted grids",
    )
}

/// What Polars says of the method executed on the rows of the receiver with the string.
enum Polars {
    Runs,
    Refuses(String),
    Panics(String),
}

fn polars_says(using: DurationUse, dtype: &DataType, string: &str) -> Polars {
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let receivers = Series::new("t".into(), [Some(1_i64), None, Some(3)])
            .cast(dtype)
            .map_err(|error| error.to_string())?;
        let frame = DataFrame::new(3, vec![receivers.into()]).map_err(|error| error.to_string())?;
        let receiver = col("t");
        let asked = match using {
            DurationUse::Offset => receiver.dt().offset_by(lit(string)),
            DurationUse::Truncate => receiver.dt().truncate(lit(string)),
            DurationUse::Round => receiver.dt().round(lit(string)),
            DurationUse::Window | DurationUse::HalfLife => {
                unreachable!("the methods of a key are left out of this grid")
            }
            DurationUse::Tolerance => {
                unreachable!("the `tolerance` of `join_asof` is a value, not a method's duration")
            }
            DurationUse::RollingPeriod
            | DurationUse::RollingOffset
            | DurationUse::DynamicEvery { .. }
            | DurationUse::DynamicPeriod
            | DurationUse::DynamicOffset => {
                unreachable!("the window groupings are left out of this grid")
            }
        };
        frame
            .lazy()
            .select([asked.alias("asked")])
            .collect()
            .map(drop)
            .map_err(|error| {
                let said = error.to_string();
                said.split("\n\n").next().unwrap_or(&said).to_owned()
            })
    }));
    match asked {
        Ok(Ok(())) => Polars::Runs,
        Ok(Err(reason)) => Polars::Refuses(reason),
        Err(payload) => Polars::Panics(
            payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    payload
                        .downcast_ref::<&str>()
                        .map(|text| (*text).to_owned())
                })
                .unwrap_or_else(|| "a panic with no message".to_owned()),
        ),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// Both run the method, or both refuse it in Polars' words.
    Agreed,
    /// Polars panics, and the engine refuses before it is asked, in words of its own.
    Prevented,
    /// The duration overflows, which Polars is not asked.
    NotAsked,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[Self::Agreed, Self::Prevented, Self::NotAsked, Self::Differs];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::Prevented => "Polars panics, the engine refuses first",
            Self::NotAsked => "Polars not asked",
            Self::Differs => "differs",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::Agreed | Self::Prevented)
    }

    fn is_judged(self) -> bool {
        self != Self::NotAsked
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

/// The time unit of a receiver, as the engine says it in a refusal.
fn unit_word(dtype: &DataType) -> &'static str {
    match dtype {
        DataType::Datetime(TimeUnit::Nanoseconds, _) => "ns",
        DataType::Datetime(TimeUnit::Microseconds, _) => "us",
        DataType::Datetime(TimeUnit::Milliseconds, _) => "ms",
        _ => "",
    }
}

fn judge(point: &Point) -> Judged<Verdict> {
    let (_, using) = point.method.expect("a method");
    let receiver = point.receiver.as_ref().expect("a receiver");
    let duration = point.duration.as_ref().expect("a duration");
    let engine = check_duration(&duration.string, using, &receiver.dtype);
    let said = |kind, words: String| Judged::new(Verdict(kind, words));
    if duration.overflows() {
        return match engine {
            Err(error) if error.reason() == TOO_LARGE => said(Kind::NotAsked, TOO_LARGE.to_owned()),
            other => said(
                Kind::Differs,
                format!("the duration overflows; the engine says {other:?}"),
            ),
        };
    }
    let polars = polars_says(using, &receiver.dtype, &duration.string);
    let verdict = match (&engine, &polars) {
        (Ok(()), Polars::Runs) => Verdict(Kind::Agreed, String::new()),
        (Err(error), Polars::Refuses(reason)) if error.reason() == reason => {
            Verdict(Kind::Agreed, String::new())
        }
        (Err(error), Polars::Panics(panic)) if error.reason() == panic => Verdict(
            Kind::Differs,
            format!(
                "the engine refuses in the words Polars panics with, which means it asked: {panic}"
            ),
        ),
        (Err(error), Polars::Panics(panic)) => {
            // What Polars panics on as it divides by a duration of zero in the time unit of the
            // receiver is the one thing that does, so that the words are the ones of that refusal.
            let expected = format!(
                "interval {} is too small for time unit {} and was rounded down to zero",
                duration.string,
                unit_word(&receiver.dtype)
            );
            if error.reason() == expected {
                Verdict(Kind::Prevented, panic.clone())
            } else {
                Verdict(
                    Kind::Differs,
                    format!(
                        "Polars panics ({panic}); the engine refuses in other words: {}",
                        error.reason()
                    ),
                )
            }
        }
        (Ok(()), Polars::Panics(panic)) => Verdict(
            Kind::Differs,
            format!("Polars panics ({panic}); the engine accepts it"),
        ),
        (Ok(()), Polars::Refuses(reason)) => Verdict(
            Kind::Differs,
            format!("Polars refuses ({reason}); the engine accepts it"),
        ),
        (Err(error), Polars::Runs) => Verdict(
            Kind::Differs,
            format!("Polars runs it; the engine refuses: {}", error.reason()),
        ),
        (Err(error), Polars::Refuses(reason)) => Verdict(
            Kind::Differs,
            format!(
                "Polars refuses ({reason}); the engine in other words: {}",
                error.reason()
            ),
        ),
    };
    Judged::new(verdict).decided_by("the rows")
}

#[test]
fn a_duration_string_is_held_to_polars_on_every_receiver_and_never_asked_to_panic() {
    const TEST: &str =
        "durations::a_duration_string_is_held_to_polars_on_every_receiver_and_never_asked_to_panic";
    support::in_fresh_process(TEST, Vec::new, || {
        // Polars panics on some cells, and the default hook would print each of them.
        std::panic::set_hook(Box::new(|_| {}));
        let duration_strings = duration_strings();
        let (duration_count, receiver_count, method_count) =
            (duration_strings.len(), receivers().len(), methods().len());
        assert_eq!(method_count, 3, "offset_by, round and truncate");
        let known = [Known::new(
            Kind::NotAsked,
            Pattern::new().contains_one_of("duration", ["[too large]"]),
            "the amounts of the duration add up to more than an i64 of nanoseconds, in the length of \
             it or in the longest it may be. Polars adds them unchecked, so that a build with overflow \
             checks panics and one without wraps around to another duration; the engine refuses it \
             before it asks, in every build",
        )
        .saying(TOO_LARGE)];
        let verdicts =
            super::panic_support::grid_in_a_process_of_its_own::<Point>("durations-strings")
                .axis(methods(), |point, method| point.method = Some(*method))
                .axis(receivers(), |point, receiver| {
                    point.receiver = Some(receiver.clone())
                })
                .axis(duration_strings, |point, duration| {
                    point.duration = Some(duration.clone())
                })
                .judge(|point| judge(point).second_judge(parity::unwired()));
        // What fails the run is said by the default hook.
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known, method_count * receiver_count * duration_count / 2);
    });
}
