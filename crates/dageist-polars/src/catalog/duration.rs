//! Whether a text is a duration string, which Polars says.
//!
//! A duration string is whole amounts of units one after another, such as `1mo` or `2d12h`, which
//! the methods that move, cut and round a moment read. The catalogue does not parse one itself: it
//! asks Polars, by running the method the duration is given to on one moment, which refuses a text
//! that is no duration, one it reads and the method cannot use, as a negative one to cut by, and
//! says why. A text whose amounts cannot be held is refused before Polars is asked, for Polars adds
//! them up unchecked and a build with overflow checks panics where one without wraps around. So is
//! a round by a length of nothing in the unit of the moment, which Polars divides by and panics on
//! in every build. Both are values the text decides and no chain: the worker answers a panic of
//! Polars as the failure "Polars panicked" and is replaced, with every handle it held gone stale,
//! and the refusal is kept so that it names the length and no worker is replaced for it.

use dageist_engine_contract::polars::{DurationError, DurationUse};
use polars::prelude::{
    ClosedWindow, DataType, Duration, IntoLazy, RollingOptionsDynamicWindow, TimeUnit, TimeZone,
    col, df, lit,
};

/// The dtype of a key that a window counts rows of, which Polars reads a window written in `i` of:
/// the whole numbers of 32 and 64 bits, all of which it reads as a number of 64 bits.
#[must_use]
pub const fn counted_key() -> DataType {
    DataType::Int64
}

/// The moment a duration is asked of when it is not known what it is given to: a `Datetime` held in
/// the finest unit, which refuses of a duration no more than one held in a coarser unit does, for a
/// length of nanoseconds is none to a moment held in microseconds.
#[must_use]
pub const fn any_moment() -> DataType {
    DataType::Datetime(TimeUnit::Nanoseconds, None)
}

/// Whether Polars reads `text` as a duration for the method `using` on a moment of the dtype
/// `on`, in a length it can hold: what it refuses depends on the dtype, as a `Date` cannot be cut
/// by a length of days and hours together.
///
/// # Errors
///
/// Polars' own reason, where the method refuses the text, or that it is too large to hold.
pub fn check_duration(text: &str, using: DurationUse, on: &DataType) -> Result<(), DurationError> {
    // A window follows a key that is a whole number or a date or a moment, and no other dtype: the
    // tables refuse every other key, and what is asked of one of them is no matter of its length.
    if using.follows_a_key()
        && !matches!(
            on,
            DataType::Int64 | DataType::Date | DataType::Datetime(..)
        )
    {
        return Ok(());
    }
    if !fits_polars(text) {
        return Err(DurationError::new(TOO_LARGE.to_owned()));
    }
    if let Some(unit) = rounding_by_nothing(text, using, on) {
        return Err(DurationError::new(format!(
            "interval {text} is too small for time unit {unit} and was rounded down to zero"
        )));
    }
    ask_polars(text, using, on).map_err(DurationError::new)
}

/// The words the engine refuses a duration that Polars cannot hold with.
pub(crate) const TOO_LARGE: &str =
    "Polars holds a `Duration` of at most `2^63 - 1` nanoseconds; write a shorter duration string";

/// The unit of the moment, where Polars' round of it by `text` divides by the length in that unit
/// and the length is none. A moment with no time zone, or in UTC, is rounded by integer arithmetic
/// where the length has no months and no weeks, and a length of less than one of its units, or of
/// nothing, is zero to it, whatever the amounts: `round` is the only method that divides by it.
fn rounding_by_nothing(text: &str, using: DurationUse, on: &DataType) -> Option<&'static str> {
    let DataType::Datetime(unit, zone) = on else {
        return None;
    };
    if using != DurationUse::Round || zone.as_ref().is_some_and(|zone| *zone != TimeZone::UTC) {
        return None;
    }
    // What Polars cannot read, or refuses of a negative length, it says itself.
    let length = Duration::try_parse(text).ok()?;
    let by_integers = !length.negative() && length.months() == 0 && length.weeks() == 0;
    let word = match unit {
        TimeUnit::Nanoseconds => "ns",
        TimeUnit::Microseconds => "us",
        TimeUnit::Milliseconds => "ms",
    };
    (by_integers && length.days() == 0 && unit.from_nsecs(length.nanoseconds()) == 0)
        .then_some(word)
}

/// What Polars says when `using` is run on one moment with the duration `text`, up to its first
/// blank line, which is where it starts to say which expression it was.
fn ask_polars(text: &str, using: DurationUse, on: &DataType) -> Result<(), String> {
    crate::startup::ensure();
    let moment = col("t");
    let asked = match using {
        DurationUse::Offset => moment.dt().offset_by(lit(text)),
        DurationUse::Cut => moment.dt().truncate(lit(text)),
        DurationUse::Round => moment.dt().round(lit(text)),
        // The key is the moment, and the value the window follows is one number beside it.
        DurationUse::Window => {
            let options = RollingOptionsDynamicWindow {
                window_size: Duration::try_parse(text).map_err(|error| error.to_string())?,
                min_samples: 1,
                closed_window: ClosedWindow::Right,
                fn_params: None,
            };
            col("v").rolling_sum_by(moment, options)
        }
        // The key is the moment, and the value is one number beside it.
        DurationUse::HalfLife => col("v").ewm_mean_by(
            moment,
            Duration::try_parse(text).map_err(|error| error.to_string())?,
        ),
    };
    df!("v" => [1_i64], "t" => [0_i64])
        .map_err(|error| error.to_string())?
        .lazy()
        .select([col("v"), col("t").cast(on.clone())])
        .select([asked.alias("asked")])
        .collect()
        .map(drop)
        .map_err(|error| {
            let said = error.to_string();
            said.split("\n\n").next().unwrap_or(&said).to_owned()
        })
}

/// The lengths of time Polars converts the parts of a duration with, in nanoseconds.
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

/// What each unit of a duration string counts, which is one of the parts Polars holds a
/// duration as: months, weeks, days and nanoseconds.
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

/// The parts of a duration, each an `i64` that holds what the string adds up to.
#[derive(Default)]
struct Parts {
    months: i64,
    weeks: i64,
    days: i64,
    nanoseconds: i64,
}

impl Parts {
    /// Adds `amount` of `count`, or `None` where a part overflows.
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

    /// The nanoseconds the parts come to where a month, a week and a day are as long as given,
    /// or `None` where they do not fit an `i64`.
    fn nanoseconds_with(&self, month: i64, week: i64, day: i64) -> Option<i64> {
        self.months
            .checked_mul(month)?
            .checked_add(self.weeks.checked_mul(week)?)?
            .checked_add(self.days.checked_mul(day)?)?
            .checked_add(self.nanoseconds)
    }

    /// Whether the duration is one Polars holds: its length, where it adds the parts up with a
    /// month of 28 days, and the longest it may be, where a month is 31 days and an hour, a week
    /// 6 days and a day, and a day 25 hours and a nanosecond, each fit an `i64` of nanoseconds.
    fn fit(&self) -> bool {
        self.nanoseconds_with(span::MONTH, span::WEEK, span::DAY)
            .is_some()
            && self
                .nanoseconds_with(span::MONTH_AT_MOST, span::WEEK_AT_MOST, span::DAY_AT_MOST)
                .is_some()
    }
}

/// Whether the duration string `text` is one Polars holds. Polars adds the amounts up with
/// arithmetic that is not checked, so that a build with overflow checks panics and one without
/// wraps around, and it does not convert months, weeks and days into nanoseconds until the
/// duration is used, in its length (`duration_ns`) and in the longest it may be
/// (`nte_duration_ns`), as a window, a half-life, a literal and a join's tolerance do. This is
/// checked here, the same in every build, and only to find an amount that is too large: what is
/// no duration for another reason is Polars' to refuse.
pub(crate) fn fits_polars(text: &str) -> bool {
    let bytes = text.as_bytes();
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
