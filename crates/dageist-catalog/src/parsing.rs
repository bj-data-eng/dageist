//! What parsing a string as a temporal value, a `Decimal` and an integer makes, and what refuses it
//! whatever the string is.
//!
//! Python's `strptime` is no method of its own: it reads its dtype and calls `to_date`,
//! `to_datetime` or `to_time`. The catalogue holds that dispatch once, as a [`TemporalParse`],
//! which the build of each of the four methods and the walk read alike, so that the dtype a call
//! makes, the time unit and the time zone of a `Datetime` among them, and the dtypes `strptime`
//! refuses are the same for both.
//!
//! The refusals here hold whatever the values are, on a table with rows and on one with none, in
//! the in-memory and the streaming engine, or are Python's own, made before Polars is asked. What
//! the strings of the rows decide, as a string that no format parses, is not here.

use dageist_engine_contract::{Dtype, TimeUnit, TimeZonePolicy, resolve_time_zone};

/// What Python says of a dtype that `strptime` does not make.
pub(crate) const STRPTIME_DTYPE: &str = "`dtype` must be of type {Date, Datetime, Time}";

/// What parsing a string as a temporal value makes: a `Date`, a `Datetime` or a `Time`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalParse {
    /// A `Date`.
    Date,
    /// A `Datetime`, in the time unit given or, where none is, the one its format sets, and in the
    /// time zone given or, where none is, UTC for a format that holds an offset and naive
    /// otherwise.
    Datetime {
        /// The time unit given, where one is.
        unit: Option<TimeUnit>,
        /// The time zone given as Polars spells it, where one is.
        zone: Option<String>,
    },
    /// A `Time`.
    Time,
}

impl TemporalParse {
    /// What `strptime` makes of the dtype it is given, as Python dispatches on it.
    ///
    /// # Errors
    ///
    /// Python's words, where the dtype is none of `Date`, `Datetime` and `Time`.
    pub fn of_dtype(dtype: &Dtype) -> Result<Self, String> {
        match dtype {
            Dtype::Date => Ok(Self::Date),
            Dtype::Time => Ok(Self::Time),
            Dtype::Datetime(unit, zone) => Ok(Self::Datetime {
                unit: Some(*unit),
                zone: zone.clone(),
            }),
            _ => Err(STRPTIME_DTYPE.to_owned()),
        }
    }

    /// The `Datetime` in the time unit and the time zone a call is given: the time zone as a string
    /// literal, which is `None` where it is the empty string or no time zone Polars reads.
    #[must_use]
    pub fn datetime(unit: Option<TimeUnit>, zone: Option<&str>) -> Self {
        let zone = zone
            .and_then(|text| resolve_time_zone(text, TimeZonePolicy::Validate).ok())
            .flatten()
            .map(|zone| zone.as_str().to_owned());
        Self::Datetime { unit, zone }
    }

    /// The dtype the call makes where it is given `format`, or `None`.
    #[must_use]
    pub fn dtype(&self, format: Option<&str>) -> Dtype {
        match self {
            Self::Date => Dtype::Date,
            Self::Time => Dtype::Time,
            Self::Datetime { unit, zone } => Dtype::Datetime(
                unit.unwrap_or_else(|| unit_of_format(format)),
                zone.clone()
                    .or_else(|| format.is_some_and(has_an_offset).then(|| "UTC".to_owned())),
            ),
        }
    }

    /// The words of why the format is refused whatever the string is, where it is, for a call that
    /// is `exact`: Polars compiles the format of a `Date` or a `Datetime` before it reads a row,
    /// and refuses one with the hours or the minutes without the other, with the seconds but no
    /// hours, or with a 12-hour clock or a meridiem without the other. A `Time` and a format that
    /// is not exact are not compiled so.
    #[must_use]
    pub fn forbids_format(&self, format: &str, exact: bool) -> Option<&'static str> {
        if matches!(self, Self::Time) || !exact {
            return None;
        }
        let has = |letters: &str| has_a_directive(format, letters);
        if has("HkIl") != has("M") {
            Some("Invalid format string: Please either specify both hour and minute, or neither.")
        } else if has("S") && !has("HkIl") {
            Some("Invalid format string: Found seconds directive, but no hours directive.")
        } else if has("Il") != has("pP") {
            Some(
                "Invalid format string: Please either specify both 12-hour directive and meridiem \
                 directive, or neither.",
            )
        } else {
            None
        }
    }
}

/// The words of why a `Datetime` that a call parses as `parse_target` with `format` is refused
/// whatever the string is, where it is, for a call that is `exact`: Polars parses a format of
/// directives of the year, the month, the day, the clock and a fraction of a second of 3, 6 or 9
/// digits with a parser of its own, which begins every `Datetime` at the first of January of the
/// year 1 and sets another year only where the format holds `%Y` or `%y`. A `Datetime` of the year
/// 1 is none that an `i64` of nanoseconds holds: a build of Polars that checks overflow panics at
/// execution, and the release wraps the value into another. A format that parser does not read, and
/// a call that is not exact, are parsed by chrono, which needs a year.
#[must_use]
pub(crate) fn forbids_nanoseconds_without_a_year(
    parse_target: &Dtype,
    format: &str,
    exact: bool,
) -> Option<&'static str> {
    (exact
        && matches!(parse_target, Dtype::Datetime(TimeUnit::Nanoseconds, _))
        && reads_with_no_year(format))
    .then_some("`format` holds no `%Y` or `%y`, so the year is 1, out of bounds for time unit `ns`")
}

/// Whether Polars reads `format` with its own parser, after it expands `%D`, `%R`, `%T`, `%X` and
/// `%F`, and the format sets no year: it holds only the directives that parser reads, and neither
/// `%Y` nor `%y`.
fn reads_with_no_year(format: &str) -> bool {
    let expanded = format
        .replace("%D", "%m/%d/%y")
        .replace("%R", "%H:%M")
        .replace("%T", "%H:%M:%S")
        .replace("%X", "%H:%M:%S")
        .replace("%F", "%Y-%m-%d");
    let bytes = expanded.as_bytes();
    let mut at = 0;
    let mut has_a_year = false;
    while at < bytes.len() {
        if bytes[at] != b'%' {
            at += 1;
            continue;
        }
        match bytes.get(at + 1) {
            Some(b'Y' | b'y') => has_a_year = true,
            Some(b'd' | b'm' | b'b' | b'B' | b'H' | b'M' | b'S') => {}
            Some(b'3' | b'6' | b'9') if bytes.get(at + 2) == Some(&b'f') => at += 1,
            _ => return false,
        }
        at += 2;
    }
    !has_a_year
}

/// Whether the format holds a directive of one of `letters`, with a flag of `_` or `-` between it
/// and the percent sign or none, as Polars looks for one.
fn has_a_directive(format: &str, letters: &str) -> bool {
    let bytes = format.as_bytes();
    let is = |at: usize| {
        bytes
            .get(at)
            .is_some_and(|byte| letters.as_bytes().contains(byte))
    };
    bytes.iter().enumerate().any(|(at, byte)| {
        *byte == b'%'
            && (is(at + 1) || (matches!(bytes.get(at + 1), Some(b'_' | b'-')) && is(at + 2)))
    })
}

/// Whether the format reads an offset from UTC, which gives a `Datetime` in UTC where no time zone
/// is given: `%z` with the colons or the hash that Polars reads, or `%+`, which is the whole
/// format.
#[must_use]
pub(crate) fn has_an_offset(format: &str) -> bool {
    ["%z", "%:z", "%::z", "%:::z", "%#z"]
        .iter()
        .any(|directive| format.contains(directive))
        || format == "%+"
}

/// The time unit a `Datetime` is parsed in where none is given: nanoseconds for a format of a
/// fraction of nine digits, milliseconds for one of three, and microseconds for the rest and for
/// none.
fn unit_of_format(format: Option<&str>) -> TimeUnit {
    match format {
        Some(format) if format.contains("%.9f") || format.contains("%9f") => TimeUnit::Nanoseconds,
        Some(format) if format.contains("%.3f") || format.contains("%3f") => TimeUnit::Milliseconds,
        _ => TimeUnit::Microseconds,
    }
}

/// The most digits a decimal holds: `to_decimal` makes a decimal of this precision, whose scale is
/// the number of them after the point.
pub(crate) const DECIMAL_PRECISION: usize = 38;

/// The words of why a scale is refused whatever the string is: Python cannot make an unsigned
/// integer of a negative one before it asks Polars, and Polars refuses one above the precision of
/// the `Decimal` it makes.
#[must_use]
pub(crate) fn forbids_scale(scale: i64) -> Option<String> {
    if scale < 0 {
        Some(format!("`scale={scale}` is negative"))
    } else if usize::try_from(scale).is_ok_and(|scale| scale > DECIMAL_PRECISION) {
        Some(format!(
            "scale must be less than or equal to precision, got scale {scale} and precision \
             {DECIMAL_PRECISION}"
        ))
    } else {
        None
    }
}

/// The words of why a literal base is refused whatever the string is: Polars casts it to `UInt32`,
/// and no negative value or one above its range is one. A base of 0, of 1 or above 36 is not a base
/// of an integer, which Polars refuses at execution where it parses a string and not before.
#[must_use]
pub(crate) fn forbids_base(base: i64) -> Option<String> {
    (!(0..=i64::from(u32::MAX)).contains(&base)).then(|| {
        format!(
            "`base={base}` is out of bounds for `UInt32`, `0` to `{}`",
            u32::MAX
        )
    })
}

/// Whether `entry` parses a string as a temporal value, by the dtype it makes or by its own: the
/// four methods whose result is a `Date`, a `Datetime` or a `Time` that [`TemporalParse`] holds.
#[must_use]
pub fn parses_strings_to_temporal(entry: &str) -> bool {
    matches!(
        entry,
        "Expr.str.strptime" | "Expr.str.to_date" | "Expr.str.to_datetime" | "Expr.str.to_time"
    )
}

#[cfg(test)]
mod tests {
    use super::{TemporalParse, forbids_base, forbids_nanoseconds_without_a_year, forbids_scale};
    use dageist_engine_contract::{Dtype, TimeUnit};

    #[test]
    fn strptime_makes_a_date_a_datetime_and_a_time_and_no_other_dtype() {
        assert_eq!(
            TemporalParse::of_dtype(&Dtype::Date),
            Ok(TemporalParse::Date)
        );
        assert_eq!(
            TemporalParse::of_dtype(&Dtype::Time),
            Ok(TemporalParse::Time)
        );
        assert_eq!(
            TemporalParse::of_dtype(&Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".into()))),
            Ok(TemporalParse::Datetime {
                unit: Some(TimeUnit::Milliseconds),
                zone: Some("UTC".into()),
            })
        );
        for dtype in [
            Dtype::Int64,
            Dtype::String,
            Dtype::Duration(TimeUnit::Microseconds),
        ] {
            assert_eq!(
                TemporalParse::of_dtype(&dtype),
                Err("`dtype` must be of type {Date, Datetime, Time}".to_owned())
            );
        }
    }

    #[test]
    fn the_time_unit_and_the_time_zone_of_a_datetime_follow_the_format_where_none_is_given() {
        let datetime = TemporalParse::datetime(None, None);
        let of = |format: Option<&str>| datetime.dtype(format);
        assert_eq!(of(None), Dtype::Datetime(TimeUnit::Microseconds, None));
        assert_eq!(
            of(Some("%Y-%m-%d %H:%M:%S%.3f")),
            Dtype::Datetime(TimeUnit::Milliseconds, None)
        );
        assert_eq!(
            of(Some("%H:%M:%S%9f")),
            Dtype::Datetime(TimeUnit::Nanoseconds, None)
        );
        assert_eq!(
            of(Some("%Y-%m-%d %H:%M:%S%#z")),
            Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".into()))
        );
        // A time unit and a time zone that are given win over the format.
        let given = TemporalParse::datetime(Some(TimeUnit::Nanoseconds), Some("+01:00"));
        assert_eq!(
            given.dtype(Some("%H:%M%z")),
            Dtype::Datetime(TimeUnit::Nanoseconds, Some("Etc/GMT-1".into()))
        );
    }

    #[test]
    fn a_format_is_refused_for_hours_without_minutes_seconds_without_hours_and_a_clock_without_its_meridiem()
     {
        let date = TemporalParse::Date;
        for format in ["%H", "%M", "%I", "%H:%S", "%-H:%S", "%_M", "%%H", "%k"] {
            assert!(date.forbids_format(format, true).is_some(), "{format}");
        }
        for format in ["%S", "%Y %S", "%l:%M"] {
            assert!(date.forbids_format(format, true).is_some(), "{format}");
        }
        for format in ["%p", "%P", "%I:%M"] {
            assert!(date.forbids_format(format, true).is_some(), "{format}");
        }
        for format in [
            "%H:%M", "%H:%M:%S", "%I:%M %p", "%Y-%m-%d", "", "abc", "%Q", "%",
        ] {
            assert!(date.forbids_format(format, true).is_none(), "{format}");
        }
        // The format of a `Time` and one that is not exact are not compiled so.
        assert!(TemporalParse::Time.forbids_format("%H", true).is_none());
        assert!(date.forbids_format("%H", false).is_none());
    }

    #[test]
    fn a_negative_scale_one_above_the_precision_and_a_base_outside_32_bits_are_refused() {
        assert!(forbids_scale(-1).is_some());
        assert!(forbids_scale(0).is_none());
        assert!(forbids_scale(38).is_none());
        assert!(forbids_scale(39).is_some());
        assert!(forbids_base(-1).is_some());
        assert!(forbids_base(0).is_none());
        assert!(forbids_base(1).is_none());
        assert!(forbids_base(4_294_967_295).is_none());
        assert!(forbids_base(4_294_967_296).is_some());
    }

    #[test]
    fn a_format_with_no_year_that_polars_reads_itself_is_refused_in_nanoseconds_alone() {
        let ns = Dtype::Datetime(TimeUnit::Nanoseconds, None);
        // Formats the probes of Polars 2.2.0 parse as the year 1: nanoseconds wrap them.
        for format in [
            "%H:%M:%S",
            "%H:%M",
            "%T",
            "%R",
            "%X",
            "%m-%d",
            "%d",
            "%m",
            "%b %d",
            "%B %d",
            "%H%M%S",
            "%H:%M:%S%9f",
            "%H:%M:%S%6f",
            "%H:%M:%S%3f",
            "Y %H:%M",
            "a",
            "abc",
            "-",
        ] {
            assert!(
                forbids_nanoseconds_without_a_year(&ns, format, true).is_some(),
                "{format}"
            );
        }
        // Formats with a year, and formats Polars hands to chrono, which needs one.
        for format in [
            "%Y-%m-%d",
            "%Y %H:%M",
            "%y",
            "%F",
            "%D",
            "%F %T",
            "%Y%j",
            "%j",
            "%H:%M:%S%.9f",
            "%H:%M:%S%.f",
            "%I:%M %p",
            "%%H",
            "%a %H:%M",
            "%H:%M:%S%z",
            "%+",
        ] {
            assert!(
                forbids_nanoseconds_without_a_year(&ns, format, true).is_none(),
                "{format}"
            );
        }
        // The other time units hold the year 1, and a call that is not exact parses with chrono.
        for unit in [TimeUnit::Microseconds, TimeUnit::Milliseconds] {
            assert!(
                forbids_nanoseconds_without_a_year(&Dtype::Datetime(unit, None), "%H:%M:%S", true)
                    .is_none()
            );
        }
        assert!(forbids_nanoseconds_without_a_year(&ns, "%H:%M:%S", false).is_none());
        assert!(forbids_nanoseconds_without_a_year(&Dtype::Date, "%H:%M:%S", true).is_none());
    }
}
