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
    AsOfOptions, AsofStrategy, ClosedWindow, DataType, Duration, DynamicGroupOptions, Engine,
    IntoLazy, JoinType, Label, LazyFrame, RollingGroupOptions, RollingOptionsDynamicWindow,
    StartBy, TimeUnit, TimeZone, col, df, lit,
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
    if matches!(
        using,
        DurationUse::RollingPeriod
            | DurationUse::RollingOffset
            | DurationUse::DynamicEvery { .. }
            | DurationUse::DynamicPeriod
            | DurationUse::DynamicOffset
    ) {
        return check_window(duration, using, on);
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
        DurationUse::RollingPeriod
        | DurationUse::RollingOffset
        | DurationUse::DynamicEvery { .. }
        | DurationUse::DynamicPeriod
        | DurationUse::DynamicOffset => {
            return Err("a duration of a window grouping is asked of its step".to_owned());
        }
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

/// What Polars says of `duration` as a duration of a window grouping over an index of the dtype
/// `on`, or the engine's own refusal where Polars gives none, or none on one row: a zero `every`
/// and a negative `period` of `group_by_dynamic`, on which Polars panics, does not end or gives no
/// window; a part below one time unit of the index, which Polars drops, so that a row can be in no
/// window with no error; and `i` beside another unit, which Polars reads as a count of
/// nanoseconds.
///
/// Polars is asked on a table of one row, never on an empty one, which it answers nothing of, and
/// with a window that holds the row once, so that the question makes one window whatever the
/// duration is.
fn check_window(duration: &str, using: DurationUse, on: &DataType) -> Result<(), DurationError> {
    let parsed =
        Duration::try_parse(duration).map_err(|error| DurationError::new(error.to_string()))?;
    let units = units_of(duration);
    if units.contains(&"i") && units.iter().any(|unit| *unit != "i") {
        return Err(DurationError::new(format!(
            "`i` counts the integers of the index and stands alone, in {duration}"
        )));
    }
    if matches!(using, DurationUse::DynamicEvery { .. }) && parsed.is_zero() {
        return Err(DurationError::new(format!(
            "`every` must be positive, and {duration} is zero"
        )));
    }
    if using == DurationUse::DynamicPeriod && parsed.negative() && !parsed.is_zero() {
        return Err(DurationError::new(format!(
            "`period` must not be negative, and {duration} is"
        )));
    }
    let time_unit = match on {
        DataType::Date => Some((span::MICROSECOND, "us")),
        DataType::Datetime(unit, _) => Some(nanoseconds_of(*unit)),
        _ => None,
    };
    if let Some((unit, word)) = time_unit
        && !parsed.parsed_int
        && parsed.nanoseconds() % unit != 0
    {
        return Err(DurationError::new(format!(
            "{duration} is not an integer count of the time unit {word} of the index, and Polars drops the rest"
        )));
    }
    ask_of_a_window(parsed, using, on).map_err(DurationError::new)
}

/// The units of the amounts of a duration string, in the order written.
fn units_of(duration: &str) -> Vec<&str> {
    duration
        .split(|character: char| !character.is_ascii_alphabetic())
        .filter(|unit| !unit.is_empty())
        .collect()
}

/// The nanoseconds of one time unit, and the word a duration string writes it as.
const fn nanoseconds_of(unit: TimeUnit) -> (i64, &'static str) {
    match unit {
        TimeUnit::Nanoseconds => (1, "ns"),
        TimeUnit::Microseconds => (span::MICROSECOND, "us"),
        TimeUnit::Milliseconds => (span::MILLISECOND, "ms"),
    }
}

/// The table of one row that a duration of a window grouping is asked on: a column `v` of one
/// integer and the index `t` of the dtype `on`, a hundred years before 1970 for a temporal index
/// and `-2^62` for an integer one, or as far after 1970 where the duration is negative, so that no
/// window of one duration leaves `Int64`.
fn one_row(on: &DataType, negative: bool) -> Result<LazyFrame, String> {
    let before: i64 = match on {
        DataType::Date => -36_524,
        DataType::Datetime(unit, _) => -36_524 * unit.from_nsecs(span::DAY),
        _ => -(1 << 62),
    };
    let at = if negative { -before } else { before };
    df!("v" => [1_i64], "t" => [at])
        .map(|frame| frame.lazy().with_column(col("t").cast(on.clone())))
        .map_err(|error| error.to_string())
}

/// What Polars says when the window grouping of one row that `using` names is collected with
/// `duration`, up to its first blank line, in the in-memory engine.
///
/// The other durations make one window: the `period` of a rolling grouping given its `offset` is
/// one unit of the index, the `period` of a dynamic grouping given its `every` is that `every`, and
/// the `every` of one given its `period` or its `offset` is a hundred years, or `2^62` integers. A
/// duration that adds past the end of `Int64` is Polars' to refuse on the rows.
fn ask_of_a_window(duration: Duration, using: DurationUse, on: &DataType) -> Result<(), String> {
    crate::startup::ensure();
    let counted = matches!(on, DataType::Int64);
    let one = Duration::parse(if counted { "1i" } else { "1d" });
    let zero = Duration::parse("0ns");
    let long = Duration::parse(if counted {
        "4611686018427387904i"
    } else {
        "100y"
    });
    let dynamic = |every, period, offset, start_by| DynamicGroupOptions {
        index_column: "".into(),
        every,
        period,
        offset,
        label: Label::Left,
        include_boundaries: false,
        closed_window: ClosedWindow::Left,
        start_by,
    };
    let rolling = |period, offset| RollingGroupOptions {
        index_column: "".into(),
        period,
        offset,
        closed_window: ClosedWindow::Right,
    };
    let rows = one_row(
        on,
        using == DurationUse::RollingOffset && duration.negative(),
    )?;
    let grouped = match using {
        DurationUse::RollingPeriod => rows.rolling(col("t"), [], rolling(duration, zero)),
        DurationUse::RollingOffset => rows.rolling(col("t"), [], rolling(one, duration)),
        DurationUse::DynamicEvery { aligned } => {
            let start_by = if aligned {
                StartBy::WindowBound
            } else {
                StartBy::DataPoint
            };
            rows.group_by_dynamic(col("t"), [], dynamic(duration, duration, zero, start_by))
        }
        DurationUse::DynamicPeriod => {
            let options = dynamic(long, duration, zero, StartBy::DataPoint);
            rows.group_by_dynamic(col("t"), [], options)
        }
        _ => {
            let options = dynamic(long, one, duration, StartBy::WindowBound);
            rows.group_by_dynamic(col("t"), [], options)
        }
    };
    let collected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        grouped
            .agg([col("v")])
            .collect_with_engine(Engine::InMemory)
            .map(drop)
            .map_err(|error| first_paragraph(&error.to_string()).to_owned())
    }));
    // A panic is one that the rows would give too, which Polars decides as the step runs.
    collected.unwrap_or(Ok(()))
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
