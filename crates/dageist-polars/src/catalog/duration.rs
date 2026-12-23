//! Whether a string is a duration string, which Polars says.
//!
//! A duration string is integer amounts of units one after another, such as `1mo` or `2d12h`, which
//! the methods that offset, truncate and round a `Datetime` parse, and which `join_asof` takes as
//! its `tolerance`. The catalogue does not parse one itself: it asks Polars, by executing the
//! method the duration is given to on one `Datetime`,
//! which refuses a string that is not a duration string, one it parses and the method cannot use,
//! as a negative one to truncate by, and says why. A string whose amounts cannot be held is refused
//! before Polars is asked, for Polars adds them up unchecked and a build with overflow checks
//! panics where one without wraps around. So is a round by a duration of zero in the time unit of
//! the `Datetime`, which Polars divides by and panics on in every build. Both are values the string
//! decides and not the expression: the worker answers a panic of Polars as the failure "Polars
//! panicked" and is replaced, with every handle it held gone stale, and the refusal is kept so that
//! it names the duration and no worker is replaced for it.
//!
//! A `tolerance` is asked by resolving the schema of an asof join on a `Datetime` key, where Polars
//! parses it and refuses a month, a quarter and a year. It takes the absolute value of a negative
//! one, without an error, so that the engine refuses it after Polars has parsed it.

use dageist_engine_contract::polars::{DurationError, DurationUse};
use polars::prelude::{
    AsOfOptions, AsofStrategy, ClosedWindow, DataType, Duration, IntoLazy, JoinType,
    RollingOptionsDynamicWindow, TimeUnit, TimeZone, col, df, lit,
};

/// The dtype of a key that a window counts rows of, which Polars parses a window written in `i`
/// of: the integers of 32 and 64 bits, all of which it reads as an `i64`.
#[must_use]
pub const fn counted_key() -> DataType {
    DataType::Int64
}

/// The `Datetime` a duration is asked of when it is not known what it is given to: a `Datetime` in
/// the finest time unit, which refuses of a duration no more than one in a coarser time unit does,
/// for a duration of nanoseconds is zero to a `Datetime` in microseconds.
#[must_use]
pub const fn any_datetime() -> DataType {
    DataType::Datetime(TimeUnit::Nanoseconds, None)
}

/// Whether Polars parses `duration` as a duration for the method `using` on a temporal value of the
/// dtype `on`, in a duration it can hold: what it refuses depends on the dtype, as a `Date`
/// cannot be truncated by a duration of days and hours together.
///
/// # Errors
///
/// Polars' own reason, where the method refuses the string, or that it is too large to hold.
pub fn check_duration(
    duration: &str,
    using: DurationUse,
    on: &DataType,
) -> Result<(), DurationError> {
    // A window follows a key that is an integer, a `Date` or a `Datetime`, and no other dtype: the
    // tables refuse every other key, and what is asked of one of them has no bearing on its
    // length.
    if using.follows_a_key()
        && !matches!(
            on,
            DataType::Int64 | DataType::Date | DataType::Datetime(..)
        )
    {
        return Ok(());
    }
    if !fits_polars(duration) {
        return Err(DurationError::new(TOO_LARGE.to_owned()));
    }
    if let Some(unit) = rounding_by_zero(duration, using, on) {
        return Err(DurationError::new(format!(
            "interval {duration} is too small for time unit {unit} and was rounded down to zero"
        )));
    }
    if using == DurationUse::Tolerance {
        return check_tolerance(duration);
    }
    ask_polars(duration, using, on).map_err(DurationError::new)
}

/// The words the engine refuses a negative `tolerance` with.
const NEGATIVE_TOLERANCE: &str =
    "a `tolerance` is not negative, and Polars takes the absolute value of it";

/// What Polars says of `duration` as the `tolerance` of an asof join, and whether it is negative.
/// Polars reads a `tolerance` the same for every temporal key, at schema resolution, so it is asked
/// with a key of the finest time unit.
fn check_tolerance(duration: &str) -> Result<(), DurationError> {
    resolve_asof_join(duration).map_err(DurationError::new)?;
    let length =
        Duration::try_parse(duration).map_err(|error| DurationError::new(error.to_string()))?;
    let is_zero = length.months() == 0
        && length.weeks() == 0
        && length.days() == 0
        && length.nanoseconds() == 0;
    if length.negative() && !is_zero {
        return Err(DurationError::new(NEGATIVE_TOLERANCE.to_owned()));
    }
    Ok(())
}

/// Resolves the schema of an asof join of two `Datetime` keys with `tolerance` as the duration
/// string, and gives Polars' words where it refuses.
fn resolve_asof_join(tolerance: &str) -> Result<(), String> {
    crate::startup::ensure();
    let keys = || {
        df!("t" => [0_i64])
            .map_err(|error| error.to_string())
            .map(|frame| frame.lazy().select([col("t").cast(any_datetime())]))
    };
    let options = AsOfOptions {
        strategy: AsofStrategy::Backward,
        tolerance_str: Some(tolerance.into()),
        ..AsOfOptions::default()
    };
    keys()?
        .join_builder()
        .with(keys()?)
        .left_on([col("t")])
        .right_on([col("t")])
        .how(JoinType::AsOf(Box::new(options)))
        .finish()
        .and_then(|mut joined| joined.collect_schema())
        .map(drop)
        .map_err(|error| first_paragraph(&error.to_string()).to_owned())
}

/// What Polars said, up to its first blank line, which is where it starts to say which expression
/// it was.
fn first_paragraph(said: &str) -> &str {
    said.split("\n\n").next().unwrap_or(said)
}

/// The words the engine refuses a duration that Polars cannot hold with.
pub(crate) const TOO_LARGE: &str =
    "Polars holds a `Duration` of at most `2^63 - 1` nanoseconds; write a shorter duration string";

/// The time unit of the `Datetime`, where Polars' round of it by `duration` divides by the duration
/// in that time unit and the duration is zero. A `Datetime` with no time zone, or in UTC, is
/// rounded by integer arithmetic where the duration has no months and no weeks, and a duration of
/// less than one of its units, or of zero, is zero to it, whatever the amounts: `round` is the only
/// method that divides by it.
fn rounding_by_zero(duration: &str, using: DurationUse, on: &DataType) -> Option<&'static str> {
    let DataType::Datetime(unit, zone) = on else {
        return None;
    };
    if using != DurationUse::Round || zone.as_ref().is_some_and(|zone| *zone != TimeZone::UTC) {
        return None;
    }
    // What Polars cannot parse, or refuses of a negative duration, it says itself.
    let length = Duration::try_parse(duration).ok()?;
    let by_integers = !length.negative() && length.months() == 0 && length.weeks() == 0;
    let word = match unit {
        TimeUnit::Nanoseconds => "ns",
        TimeUnit::Microseconds => "us",
        TimeUnit::Milliseconds => "ms",
    };
    (by_integers && length.days() == 0 && unit.from_nsecs(length.nanoseconds()) == 0)
        .then_some(word)
}

/// What Polars says when `using` is executed on one value of the dtype `on` with the duration
/// `duration`, up to its first blank line, which is where it starts to say which expression it was.
/// The `tolerance` of an asof join is no method of an expression: [`check_tolerance`] asks it.
fn ask_polars(duration: &str, using: DurationUse, on: &DataType) -> Result<(), String> {
    crate::startup::ensure();
    let temporal = col("t");
    let asked = match using {
        DurationUse::Offset => temporal.dt().offset_by(lit(duration)),
        DurationUse::Truncate => temporal.dt().truncate(lit(duration)),
        DurationUse::Round => temporal.dt().round(lit(duration)),
        // The key is the temporal value, and the value the window follows is one integer beside it.
        DurationUse::Window => {
            let options = RollingOptionsDynamicWindow {
                window_size: Duration::try_parse(duration).map_err(|error| error.to_string())?,
                min_samples: 1,
                closed_window: ClosedWindow::Right,
                fn_params: None,
            };
            col("v").rolling_sum_by(temporal, options)
        }
        // The key is the temporal value, and the value is one integer beside it.
        DurationUse::HalfLife => col("v").ewm_mean_by(
            temporal,
            Duration::try_parse(duration).map_err(|error| error.to_string())?,
        ),
        DurationUse::Tolerance => return resolve_asof_join(duration),
    };
    df!("v" => [1_i64], "t" => [0_i64])
        .map_err(|error| error.to_string())?
        .lazy()
        .select([col("v"), col("t").cast(on.clone())])
        .select([asked.alias("asked")])
        .collect()
        .map(drop)
        .map_err(|error| first_paragraph(&error.to_string()).to_owned())
}

/// The durations Polars converts the components of a duration with, in nanoseconds.
mod span {
    pub(super) const MICROSECOND: i64 = 1_000;
    pub(super) const MILLISECOND: i64 = 1_000 * MICROSECOND;
    pub(super) const SECOND: i64 = 1_000 * MILLISECOND;
    pub(super) const MINUTE: i64 = 60 * SECOND;
    pub(super) const HOUR: i64 = 60 * MINUTE;
    pub(super) const DAY: i64 = 24 * HOUR;
    pub(super) const WEEK: i64 = 7 * DAY;
    /// A month as Polars counts it in the length of a duration: 28 days.
    pub(super) const MONTH: i64 = 28 * DAY;
    /// The longest a month, a week and a day may be where Polars bounds a duration: 31 days and
    /// an hour, a week of six days and a day, and a day of 25 hours and a nanosecond.
    pub(super) const MONTH_AT_MOST: i64 = (31 * 24 + 1) * HOUR;
    pub(super) const DAY_AT_MOST: i64 = 25 * HOUR + 1;
    pub(super) const WEEK_AT_MOST: i64 = 6 * DAY + DAY_AT_MOST;
}

/// What each unit of a duration string counts, which is one of the components Polars
/// holds a duration as: months, weeks, days and nanoseconds.
enum Count {
    Nanoseconds(i64),
    Days,
    Weeks,
    Months(i64),
}

/// How a unit of a duration string counts. `None` for a word that is no unit, which Polars refuses
/// with its own reason.
fn count_of(unit: &[u8]) -> Option<Count> {
    Some(match unit {
        b"ns" | b"i" => Count::Nanoseconds(1),
        b"us" => Count::Nanoseconds(span::MICROSECOND),
        b"ms" => Count::Nanoseconds(span::MILLISECOND),
        b"s" => Count::Nanoseconds(span::SECOND),
        b"m" => Count::Nanoseconds(span::MINUTE),
        b"h" => Count::Nanoseconds(span::HOUR),
        b"d" => Count::Days,
        b"w" => Count::Weeks,
        b"mo" => Count::Months(1),
        b"q" => Count::Months(3),
        b"y" => Count::Months(12),
        _ => return None,
    })
}

/// The components of a duration, each an `i64` that holds what the string adds up to.
#[derive(Default)]
struct Parts {
    months: i64,
    weeks: i64,
    days: i64,
    nanoseconds: i64,
}

impl Parts {
    /// Adds `amount` of `count`, or `None` where a component overflows.
    fn add(&mut self, amount: i64, count: &Count) -> Option<()> {
        match count {
            Count::Nanoseconds(per) => {
                self.nanoseconds = self.nanoseconds.checked_add(amount.checked_mul(*per)?)?;
            }
            Count::Days => self.days = self.days.checked_add(amount)?,
            Count::Weeks => self.weeks = self.weeks.checked_add(amount)?,
            Count::Months(per) => {
                self.months = self.months.checked_add(amount.checked_mul(*per)?)?;
            }
        }
        Some(())
    }

    /// The nanoseconds the components come to where a month, a week and a day are as long as
    /// given, or `None` where they do not fit an `i64`.
    fn nanoseconds_with(&self, month: i64, week: i64, day: i64) -> Option<i64> {
        self.months
            .checked_mul(month)?
            .checked_add(self.weeks.checked_mul(week)?)?
            .checked_add(self.days.checked_mul(day)?)?
            .checked_add(self.nanoseconds)
    }

    /// Whether the duration is one Polars holds: its length, where it adds the components up
    /// with a month of 28 days, and the longest it may be, where a month is 31 days and an hour,
    /// a week 6 days and a day, and a day 25 hours and a nanosecond, each fit an `i64` of
    /// nanoseconds.
    fn fit(&self) -> bool {
        self.nanoseconds_with(span::MONTH, span::WEEK, span::DAY)
            .is_some()
            && self
                .nanoseconds_with(span::MONTH_AT_MOST, span::WEEK_AT_MOST, span::DAY_AT_MOST)
                .is_some()
    }
}

/// Whether the duration string `duration` is one Polars holds. Polars adds the amounts up with
/// arithmetic that is not checked, so that a build with overflow checks panics and one without
/// wraps around, and it does not convert months, weeks and days into nanoseconds until the
/// duration is used, in its length (`duration_ns`) and in the longest it may be
/// (`nte_duration_ns`), as a window, a half-life, a literal and a join's tolerance do. This is
/// checked here, the same in every build, and only to find an amount that is too large: what is
/// not a duration string for another reason is Polars' to refuse.
pub(crate) fn fits_polars(duration: &str) -> bool {
    let bytes = duration.as_bytes();
    let mut at = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
    let mut parts = Parts::default();
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        let mut amount = 0_i64;
        while let Some(digit) = bytes.get(at).filter(|byte| byte.is_ascii_digit()) {
            let Some(next) = amount
                .checked_mul(10)
                .and_then(|tens| tens.checked_add(i64::from(digit - b'0')))
            else {
                return false;
            };
            amount = next;
            at += 1;
        }
        let unit_start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
            at += 1;
        }
        let Some(count) = count_of(&bytes[unit_start..at]) else {
            return true;
        };
        if parts.add(amount, &count).is_none() {
            return false;
        }
    }
    parts.fit()
}
