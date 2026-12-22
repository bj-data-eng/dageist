//! What a string entered in the editor is read into, against independent authorities: the grammar
//! of a JSON number (RFC 8259), the formats Polars lists for parsing a date and the units it lists
//! for a duration, and Polars run on the same string.

use super::local::read_literal;

use polars::prelude::{
    DataFrame, DataType, Duration, IntoLazy, NamedFrom, PlSmallStr, Series, StrptimeOptions,
    TimeUnit, col, lit,
};

use dageist_catalog::ValueType;
use dageist_catalog::allowed::Representative;
use dageist_editor::allowed::{Literal, LiteralTarget, Read, Unread};

/// The readings of `text` entered for `target`, each by its literal and the name of its dtype, or
/// by why it is not read.
fn readings(
    text: &str,
    target: LiteralTarget,
) -> Vec<Result<(Literal, Option<&'static str>), Unread>> {
    read_literal(text, target)
        .into_iter()
        .map(|reading| {
            reading.map(|read: Read| {
                (
                    read.literal().clone(),
                    read.dtype().map(Representative::name),
                )
            })
        })
        .collect()
}

#[test]
fn a_date_parses_as_polars_parses_one_given_no_format_and_is_written_as_the_day() {
    let date = LiteralTarget::Value(ValueType::Date);
    let day = |value: &str| Ok((Literal::String(value.to_owned()), Some("Date")));
    // Year, month, day with each separator Polars lists, and day, month, year.
    for entered in [
        "2026-03-10",
        "2026/03/10",
        "2026.03.10",
        "10-03-2026",
        "10/03/2026",
        "10.03.2026",
    ] {
        assert_eq!(readings(entered, date), [day("2026-03-10")], "{entered}");
    }
}

#[test]
fn a_string_that_is_no_date_to_polars_is_refused_with_its_reason() {
    let date = LiteralTarget::Value(ValueType::Date);
    // A month that does not exist, a day that does not exist, a word, and a `Datetime`, which is
    // not a `Date`.
    for entered in [
        "2026-13-01",
        "2026-02-30",
        "yesterday",
        "2026-03-10 12:30:00",
        "2026",
    ] {
        let read = readings(entered, date);
        let [Err(Unread::NotADate(reason))] = read.as_slice() else {
            panic!("{entered} is no date");
        };
        assert!(!reason.is_empty(), "{entered}");
    }
}

#[test]
fn a_date_is_parsed_as_polars_parses_it_from_a_string_column() {
    // The same strings given to `str.to_date` as a column executed by Polars: it parses exactly
    // those that the editor reads into a date.
    let options = || StrptimeOptions::default();
    for entered in [
        "2026-03-10",
        "2026/03/10",
        "10-03-2026",
        "2026-13-01",
        "2026-02-30",
        "yesterday",
        "2026-03-10 12:30:00",
        "2026",
        "10 March 2026",
        " 2026-03-10",
    ] {
        let frame = DataFrame::new(
            1,
            vec![Series::new(PlSmallStr::from("t"), [entered]).into()],
        )
        .expect("a frame");
        let run = frame
            .lazy()
            .select([col("t").str().to_date(options())])
            .collect();
        let read = read_literal(entered, LiteralTarget::Value(ValueType::Date));
        assert_eq!(read[0].is_ok(), run.is_ok(), "{entered}: {run:?}");
    }
}

#[test]
fn a_duration_parses_as_polars_parses_a_duration_string() {
    let duration = LiteralTarget::Duration;
    let kept = |value: &str| Ok((Literal::String(value.to_owned()), None));
    // Whole amounts of units one after another, each of the units Polars lists, a sign in front.
    for entered in [
        "1d", "2d12h", "1mo", "-1y", "1w", "3q", "15m", "30s", "500ms", "7us", "9ns", "1i",
        "1y2mo3d",
    ] {
        assert_eq!(readings(entered, duration), [kept(entered)], "{entered}");
    }
    // No unit, a unit that is not one, a fractional amount, a space, a second sign, and no amount.
    for entered in [
        "1", "1x", "1.5d", "1d 2h", "1d-2h", "--1d", "d", "abc", "1D",
    ] {
        let read = readings(entered, duration);
        let [Err(Unread::NotADuration(reason))] = read.as_slice() else {
            panic!("{entered} is no duration");
        };
        assert!(!reason.is_empty(), "{entered}");
    }
}

#[test]
fn an_amount_too_large_for_polars_to_hold_is_no_duration_and_does_not_stop_the_engine() {
    for entered in ["99999999999999999999d", "9999999999999999h"] {
        assert!(
            matches!(
                readings(entered, LiteralTarget::Duration).as_slice(),
                [Err(Unread::NotADuration(_))]
            ),
            "{entered}"
        );
    }
}

#[test]
fn a_duration_is_parsed_as_polars_parses_the_string_given_to_offset_by() {
    // The strings entered as a duration, given to `dt.offset_by` as a literal and executed
    // on a timestamp: Polars accepts those that the editor reads into a duration and refuses the
    // rest.
    for entered in [
        "1d", "2d12h", "1mo", "-1y", "1w", "15m", "1", "1x", "1.5d", "1d 2h", "abc",
    ] {
        let frame = DataFrame::new(1, vec![Series::new(PlSmallStr::from("t"), [0_i64]).into()])
            .expect("a frame");
        let datetime = col("t").cast(DataType::Datetime(TimeUnit::Microseconds, None));
        let run = frame
            .lazy()
            .select([datetime.dt().offset_by(lit(entered))])
            .collect();
        let read = read_literal(entered, LiteralTarget::Duration);
        assert_eq!(read[0].is_ok(), run.is_ok(), "{entered}: {run:?}");
    }
}

#[test]
fn an_amount_that_does_not_fit_in_nanoseconds_is_no_duration_whatever_the_build() {
    // The number of each unit in an i64 of nanoseconds, worked out from the lengths of the
    // units. A day is 24 hours and a week 7 days where Polars gives a duration its length, and
    // where it bounds how long one may be a day is 25 hours and a nanosecond and a week 6 days
    // and such a day; the longer bound is the one that binds.
    let ns: i64 = 1;
    let limit = |unit_ns: i64| i64::MAX / unit_ns;
    let hour = 3_600 * 1_000_000_000_i64;
    let day = 24 * hour;
    let week = 7 * day;
    let day_at_most = 25 * hour + 1;
    let week_at_most = 6 * day + day_at_most;
    assert!(day_at_most > day && week_at_most > week);
    let read = |text: &str| readings(text, LiteralTarget::Duration);
    let kept = |text: &str| Ok((Literal::String(text.to_owned()), None));
    for (unit, per) in [
        ("ns", ns),
        ("us", 1_000),
        ("ms", 1_000_000),
        ("s", 1_000_000_000),
    ] {
        let largest = format!("{}{unit}", limit(per));
        assert_eq!(read(&largest), [kept(&largest)], "{largest}");
        let beyond = format!("{}{unit}", limit(per) as i128 + 1);
        assert!(
            matches!(read(&beyond).as_slice(), [Err(Unread::NotADuration(_))]),
            "{beyond}"
        );
    }
    for (unit, per) in [
        ("m", 60 * 1_000_000_000_i64),
        ("h", hour),
        ("d", day_at_most),
        ("w", week_at_most),
    ] {
        let largest = format!("{}{unit}", limit(per));
        assert_eq!(read(&largest), [kept(&largest)], "{largest}");
        let beyond = format!("{}{unit}", limit(per) + 1);
        assert!(
            matches!(read(&beyond).as_slice(), [Err(Unread::NotADuration(_))]),
            "{beyond}"
        );
    }
    // The amounts add up: a week and a day past the limit of days, and a sign changes nothing.
    for text in [
        "106751d1d",
        "15250w106751d",
        "-106751d24h",
        "99999999999999w",
        "9999999d",
    ] {
        assert!(
            matches!(read(text).as_slice(), [Err(Unread::NotADuration(_))]),
            "{text}"
        );
    }
    // Months have no length of their own: Polars counts one as 28 days where it adds a duration
    // up, and as 31 days and an hour where it bounds one, and the whole of either must fit an
    // i64 of nanoseconds. The larger count binds, so the most months a duration holds is an i64
    // divided by 745 hours. A quarter is 3 months and a year 12.
    let months = i64::MAX / (745 * hour);
    assert_eq!(months, 3_438);
    for text in ["3438mo", "1146q", "286y", "1mo", "0mo"] {
        assert_eq!(read(text), [kept(text)], "{text}");
    }
    for text in [
        "3439mo",
        "1147q",
        "287y",
        "10000y",
        "9223372036854775807mo",
        "768614336404564650y",
    ] {
        assert!(
            matches!(read(text).as_slice(), [Err(Unread::NotADuration(_))]),
            "{text}"
        );
    }
    // The rest of the duration is added to the months in both counts. After 3438 months an i64
    // has 2_656_036_854_775_807 nanoseconds left, which 29 days bound as 25 hours and a
    // nanosecond each fit and 30 do not, though 30 days of 24 hours would.
    assert_eq!(read("3438mo29d"), [kept("3438mo29d")]);
    for text in ["3438mo30d", "3438mo5w", "3438mo740h"] {
        assert!(
            matches!(read(text).as_slice(), [Err(Unread::NotADuration(_))]),
            "{text}"
        );
    }
}

#[test]
fn a_duration_that_is_parsed_converts_to_nanoseconds_in_both_counts_without_overflowing() {
    // What Polars does with a duration it has parsed: its length, and the longest it may be. Both
    // are unchecked, so a build with overflow checks panics where a duration does not fit; each
    // duration that is read here, at the limits, casts.
    let hour = 3_600 * 1_000_000_000_i64;
    let months = i64::MAX / (745 * hour);
    let days = i64::MAX / (25 * hour + 1);
    let weeks = i64::MAX / (6 * 24 * hour + 25 * hour + 1);
    for text in [
        format!("{months}mo"),
        format!("{days}d"),
        format!("{weeks}w"),
        "3438mo29d".to_owned(),
        "286y".to_owned(),
        "1w1d1h1m1s1ms1us1ns".to_owned(),
    ] {
        assert!(
            matches!(readings(&text, LiteralTarget::Duration).as_slice(), [Ok(_)]),
            "{text}"
        );
        let parsed = Duration::try_parse(&text).expect("Polars parses it");
        parsed.duration_ns();
        parsed.nte_duration_ns();
    }
}
