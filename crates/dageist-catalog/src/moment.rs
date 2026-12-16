//! Whether a `Datetime` made of literal components is one that Polars casts to a count of
//! nanoseconds.
//!
//! Polars makes a `Datetime` of its components by casting them, building it with chrono and, in
//! nanoseconds, unwrapping the result for a `Datetime` that an `i64` of nanoseconds does not hold,
//! the years before 1677 and after 2262: it panics, in every build, at execution. That is a matter
//! of the values and not of the expression, which the worker answers as the failure "Polars
//! panicked" and is replaced after, its handles gone stale. Such a `Datetime` is refused before
//! Polars is asked, with the arithmetic Polars does, so that the refusal names the component and no
//! worker is replaced for it, and a component that the data decide is refused with it, for the data
//! may hold such a `Datetime`.

/// A component of a `Datetime`, as the document gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    /// An integer literal.
    Integer(i64),
    /// A float literal, which Polars truncates where it casts it to an integer.
    Fraction(f64),
    /// What the data decide: a column, or a literal that is not numeric.
    Rows,
}

/// The components of a `Datetime`, in the order the constructor takes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parts {
    pub year: Part,
    pub month: Part,
    pub day: Part,
    pub hour: Part,
    pub minute: Part,
    pub second: Part,
    pub microsecond: Part,
}

/// The earliest and the latest `Datetime` an `i64` of nanoseconds holds, as they are written in the
/// words of a refusal.
const HELD: &str = "from 1677-09-21 00:12:43.145224192 to 2262-04-11 23:47:16.854775807";

/// The earliest and the latest year of the dates chrono holds.
const FIRST_YEAR: i64 = -262_143;
const LAST_YEAR: i64 = 262_142;

/// Polars' cast of a component to an integer of a width, which gives a null where the component
/// does not fit it and truncates a float towards zero.
fn cast(part: Part, least: i64, most: i64) -> Option<Option<i64>> {
    match part {
        Part::Rows => None,
        Part::Integer(number) => Some((least..=most).contains(&number).then_some(number)),
        Part::Fraction(number) => {
            let held = number.is_finite() && number.abs() < 9.0e18;
            #[allow(clippy::cast_possible_truncation)]
            let whole = held.then(|| number.trunc() as i64);
            Some(whole.filter(|whole| (least..=most).contains(whole)))
        }
    }
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The days from 1970-01-01 to a day of the proleptic Gregorian calendar.
fn days_from_epoch(year: i64, month: i64, day: i64) -> i128 {
    let year = i128::from(if month <= 2 { year - 1 } else { year });
    let (month, day) = (i128::from(month), i128::from(day));
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let of_day = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_day - 719_468
}

/// The words that refuse a `Datetime` made in nanoseconds where Polars would panic on it: one that
/// an `i64` of nanoseconds does not hold, of components chrono accepts, or one with a component
/// that the data decide.
///
/// A component that is null, that no date or time is made of, or that chrono does not accept, is
/// by Polars in its words, or gives a null, and is not refused here.
#[must_use]
pub fn nanosecond_refusal(parts: &Parts) -> Option<String> {
    let [year, month, day, hour, minute, second, microsecond] = [
        cast(parts.year, i64::from(i32::MIN), i64::from(i32::MAX)),
        cast(parts.month, i64::from(i8::MIN), i64::from(i8::MAX)),
        cast(parts.day, i64::from(i8::MIN), i64::from(i8::MAX)),
        cast(parts.hour, i64::from(i8::MIN), i64::from(i8::MAX)),
        cast(parts.minute, i64::from(i8::MIN), i64::from(i8::MAX)),
        cast(parts.second, i64::from(i8::MIN), i64::from(i8::MAX)),
        cast(parts.microsecond, i64::from(i32::MIN), i64::from(i32::MAX)),
    ];
    let known = [year, month, day, hour, minute, second, microsecond];
    if known.iter().any(Option::is_none) {
        return Some(
            "a part is not an integer or float literal without an explicit dtype".to_owned(),
        );
    }
    // A component that is null makes a null, and no panic.
    let [
        Some(year),
        Some(month),
        Some(day),
        Some(hour),
        Some(minute),
        Some(second),
        Some(microsecond),
    ] = known.map(Option::flatten)
    else {
        return None;
    };
    // Polars multiplies the microseconds by 1000 in an `i32`, which wraps, and chrono reads the
    // result as an unsigned number of nanoseconds, a leap second where it is a second or more.
    #[allow(clippy::cast_possible_truncation)]
    let nanoseconds = (microsecond as i32).wrapping_mul(1_000);
    let nanoseconds = u32::from_ne_bytes(nanoseconds.to_ne_bytes());
    let date_is_read = (FIRST_YEAR..=LAST_YEAR).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in(year, month)).contains(&day);
    let time_is_read = (0..24).contains(&hour)
        && (0..60).contains(&minute)
        && (0..60).contains(&second)
        && (nanoseconds < 1_000_000_000 || (second == 59 && nanoseconds < 2_000_000_000));
    if !date_is_read || !time_is_read {
        return None;
    }
    let seconds = days_from_epoch(year, month, day) * 86_400
        + i128::from(hour * 3_600 + minute * 60 + second);
    let count = seconds * 1_000_000_000 + i128::from(nanoseconds);
    if (i128::from(i64::MIN)..=i128::from(i64::MAX)).contains(&count) {
        return None;
    }
    Some(format!(
        "{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{nanoseconds:09} is out of \
         bounds for time unit `ns`, which holds values {HELD}"
    ))
}

/// The least and the greatest count of a unit, of `per_second` to a second, that is a `Datetime`
/// chrono accepts, from -262143-01-01 00:00:00 to 262142-12-31 23:59:59.999999999.
#[must_use]
pub fn calendar_bounds(per_second: i128) -> (i128, i128) {
    let first = days_from_epoch(FIRST_YEAR, 1, 1) * 86_400 * per_second;
    let last =
        (days_from_epoch(LAST_YEAR, 12, 31) * 86_400 + 86_399) * per_second + (per_second - 1);
    (first, last)
}

#[cfg(test)]
mod tests {
    use super::{Part, Parts, nanosecond_refusal};

    fn at(year: i64, month: i64, day: i64, clock: [i64; 4]) -> Parts {
        Parts {
            year: Part::Integer(year),
            month: Part::Integer(month),
            day: Part::Integer(day),
            hour: Part::Integer(clock[0]),
            minute: Part::Integer(clock[1]),
            second: Part::Integer(clock[2]),
            microsecond: Part::Integer(clock[3]),
        }
    }

    #[test]
    fn the_edges_of_the_nanoseconds_are_those_chrono_converts_to_an_i64() {
        // 1677-09-21 00:12:43.145224192 and 2262-04-11 23:47:16.854775807 are the least and the
        // greatest `i64` of nanoseconds, so that a microsecond reads as one less and one more.
        assert!(nanosecond_refusal(&at(1677, 9, 21, [0, 12, 43, 145_224])).is_some());
        assert!(nanosecond_refusal(&at(1677, 9, 21, [0, 12, 43, 145_225])).is_none());
        assert!(nanosecond_refusal(&at(2262, 4, 11, [23, 47, 16, 854_775])).is_none());
        assert!(nanosecond_refusal(&at(2262, 4, 11, [23, 47, 16, 854_776])).is_some());
        assert!(nanosecond_refusal(&at(1970, 1, 1, [0, 0, 0, 0])).is_none());
    }

    #[test]
    fn only_the_datetimes_chrono_accepts_are_refused_for_a_panic_and_the_rest_are_polars() {
        for parts in [
            at(262_143, 1, 1, [0, 0, 0, 0]),
            at(-262_144, 1, 1, [0, 0, 0, 0]),
            at(2024, 2, 30, [0, 0, 0, 0]),
            at(2023, 2, 29, [0, 0, 0, 0]),
            at(9999, 13, 1, [0, 0, 0, 0]),
            at(9999, 1, 1, [24, 0, 0, 0]),
            // A component of another width than the constructor's is a null, and so is a negative
            // one.
            at(9999, 1, 1, [0, 0, 60, 0]),
            at(9999, 1, 1, [0, 0, 0, -1]),
            at(9999, 1, 1, [0, 0, 0, 2_000_000]),
            at(9999, 1, 300, [0, 0, 0, 0]),
        ] {
            assert_eq!(nanosecond_refusal(&parts), None, "{parts:?}");
        }
        for parts in [
            at(262_142, 12, 31, [23, 59, 59, 999_999]),
            at(-262_143, 1, 1, [0, 0, 0, 0]),
            at(2024 + 400, 2, 29, [0, 0, 0, 0]),
        ] {
            assert!(nanosecond_refusal(&parts).is_some(), "{parts:?}");
        }
    }

    #[test]
    fn the_leap_second_the_wrap_of_the_microseconds_and_the_truncated_fraction_are_polars() {
        // A second of 59 holds nanoseconds of a second or more, as a leap second does.
        assert!(nanosecond_refusal(&at(2262, 4, 11, [23, 47, 59, 1_000_000])).is_some());
        assert!(nanosecond_refusal(&at(2300, 1, 1, [0, 0, 59, 1_500_000])).is_some());
        assert!(nanosecond_refusal(&at(1970, 1, 1, [0, 0, 59, 1_500_000])).is_none());
        // Of any other second they are no time, which Polars refuses itself.
        assert!(nanosecond_refusal(&at(2300, 1, 1, [0, 0, 58, 1_500_000])).is_none());
        // The microseconds times 1000 are counted in an `i32`: 4,294,968 wraps to 704 nanoseconds.
        assert!(nanosecond_refusal(&at(2300, 1, 1, [0, 0, 0, 4_294_968])).is_some());
        assert!(nanosecond_refusal(&at(1970, 1, 1, [0, 0, 0, 4_294_968])).is_none());
        // A float is truncated to an integer, towards zero.
        let mut fractions = at(2024, 1, 1, [0, 0, 0, 0]);
        fractions.year = Part::Fraction(2300.9);
        assert!(nanosecond_refusal(&fractions).is_some());
        fractions.year = Part::Fraction(2262.9);
        assert!(nanosecond_refusal(&fractions).is_none());
        fractions.year = Part::Fraction(f64::NAN);
        assert!(nanosecond_refusal(&fractions).is_none());
    }

    #[test]
    fn a_component_the_data_decide_is_refused_for_the_data_may_hold_a_datetime_out_of_the_range() {
        let mut rows = at(2024, 1, 1, [0, 0, 0, 0]);
        rows.year = Part::Rows;
        let words = nanosecond_refusal(&rows).expect("a refusal");
        assert_eq!(
            words,
            "a part is not an integer or float literal without an explicit dtype"
        );
    }

    #[test]
    fn the_words_name_the_datetime_and_the_nanosecond_range() {
        assert_eq!(
            nanosecond_refusal(&at(2263, 1, 1, [0, 0, 0, 0])).as_deref(),
            Some(
                "2263-01-01 00:00:00.000000000 is out of bounds for time unit `ns`, which holds \
                 values from 1677-09-21 00:12:43.145224192 to 2262-04-11 23:47:16.854775807"
            )
        );
    }
}
