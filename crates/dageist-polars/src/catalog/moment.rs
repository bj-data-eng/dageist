//! Whether a moment of constants is one that a count of nanoseconds holds.
//!
//! Polars makes a `Datetime` of its parts by converting them with chrono, and in nanoseconds it
//! unwraps the conversion of a moment that an `i64` of nanoseconds does not hold, which fail for
//! the years before 1677 and after 2262: it panics, in every build, when it runs the rows. The
//! engine worker ends on a panic, so a moment of constants is refused before Polars is asked, where
//! Polars would panic and not where it refuses the parts in its own words.

/// The earliest and the latest moment an `i64` of nanoseconds holds, as they are written in the
/// words of a refusal.
const HELD: &str = "from 1677-09-21 00:12:43.145224192 to 2262-04-11 23:47:16.854775807";

/// The parts of a moment, as the constructor takes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Parts {
    pub(crate) year: i64,
    pub(crate) month: i64,
    pub(crate) day: i64,
    pub(crate) hour: i64,
    pub(crate) minute: i64,
    pub(crate) second: i64,
    pub(crate) microsecond: i64,
}

/// The earliest and the latest year of the dates chrono holds.
const FIRST_YEAR: i64 = -262_143;
const LAST_YEAR: i64 = 262_142;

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

impl Parts {
    /// Whether the parts are a date and a time that chrono reads, which Polars refuses in its own
    /// words where they are not.
    fn is_read(self) -> bool {
        (FIRST_YEAR..=LAST_YEAR).contains(&self.year)
            && (1..=12).contains(&self.month)
            && (1..=days_in(self.year, self.month)).contains(&self.day)
            && (0..24).contains(&self.hour)
            && (0..60).contains(&self.minute)
            && (0..60).contains(&self.second)
            && (0..1_000_000).contains(&self.microsecond)
    }

    /// The nanoseconds from 1970-01-01 to the moment, whatever the width of the count.
    fn nanoseconds(self) -> i128 {
        let seconds = days_from_epoch(self.year, self.month, self.day) * 86_400
            + i128::from(self.hour * 3_600 + self.minute * 60 + self.second);
        seconds * 1_000_000_000 + i128::from(self.microsecond) * 1_000
    }
}

/// The words that refuse a moment of constants that nanoseconds cannot hold, where Polars would
/// panic converting it: a date and a time chrono reads, and not an `i64` of nanoseconds.
pub(crate) fn beyond_nanoseconds(parts: Parts) -> Option<String> {
    if !parts.is_read() {
        return None;
    }
    let held = i128::from(i64::MIN)..=i128::from(i64::MAX);
    if held.contains(&parts.nanoseconds()) {
        return None;
    }
    Some(format!(
        "the moment {}-{:02}-{:02} {:02}:{:02}:{:02}.{:06} is outside the moments nanoseconds hold, {HELD}",
        parts.year,
        parts.month,
        parts.day,
        parts.hour,
        parts.minute,
        parts.second,
        parts.microsecond
    ))
}

#[cfg(test)]
mod tests {
    use super::{Parts, beyond_nanoseconds};

    fn at(year: i64, month: i64, day: i64, clock: [i64; 4]) -> Parts {
        Parts {
            year,
            month,
            day,
            hour: clock[0],
            minute: clock[1],
            second: clock[2],
            microsecond: clock[3],
        }
    }

    #[test]
    fn the_edges_of_the_nanoseconds_are_those_chrono_converts_to_an_i64() {
        // 1677-09-21 00:12:43.145224192 and 2262-04-11 23:47:16.854775807 are the least and the
        // greatest `i64` of nanoseconds, so that a microsecond reads as one less and one more.
        assert!(beyond_nanoseconds(at(1677, 9, 21, [0, 12, 43, 145_224])).is_some());
        assert!(beyond_nanoseconds(at(1677, 9, 21, [0, 12, 43, 145_225])).is_none());
        assert!(beyond_nanoseconds(at(2262, 4, 11, [23, 47, 16, 854_775])).is_none());
        assert!(beyond_nanoseconds(at(2262, 4, 11, [23, 47, 16, 854_776])).is_some());
        assert!(beyond_nanoseconds(at(1970, 1, 1, [0, 0, 0, 0])).is_none());
    }

    #[test]
    fn only_the_moments_chrono_reads_are_refused_for_a_panic_and_the_rest_are_polars() {
        for parts in [
            at(262_143, 1, 1, [0, 0, 0, 0]),
            at(-262_144, 1, 1, [0, 0, 0, 0]),
            at(2024, 2, 30, [0, 0, 0, 0]),
            at(2023, 2, 29, [0, 0, 0, 0]),
            at(9999, 13, 1, [0, 0, 0, 0]),
            at(9999, 1, 1, [24, 0, 0, 0]),
            at(9999, 1, 1, [0, 0, 0, 1_000_000]),
        ] {
            assert_eq!(beyond_nanoseconds(parts), None, "{parts:?}");
        }
        for parts in [
            at(262_142, 12, 31, [23, 59, 59, 999_999]),
            at(-262_143, 1, 1, [0, 0, 0, 0]),
            at(2024 + 400, 2, 29, [0, 0, 0, 0]),
        ] {
            assert!(beyond_nanoseconds(parts).is_some(), "{parts:?}");
        }
    }

    #[test]
    fn the_words_name_the_moment_and_what_nanoseconds_hold() {
        assert_eq!(
            beyond_nanoseconds(at(2263, 1, 1, [0, 0, 0, 0])).as_deref(),
            Some(
                "the moment 2263-01-01 00:00:00.000000 is outside the moments nanoseconds hold, \
                 from 1677-09-21 00:12:43.145224192 to 2262-04-11 23:47:16.854775807"
            )
        );
    }
}
