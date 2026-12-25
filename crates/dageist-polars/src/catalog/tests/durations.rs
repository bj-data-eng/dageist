//! What the catalogue says of the parameters that hold a duration string, and what Polars says of
//! the string written into one.

use polars::prelude::DataType;

use dageist_engine_contract::polars::DurationUse;

use crate::catalog::{any_datetime, check_duration};

#[test]
fn a_duration_string_is_integer_amounts_of_units_and_is_refused_in_the_words_polars_gives() {
    for using in [
        DurationUse::Offset,
        DurationUse::Truncate,
        DurationUse::Round,
    ] {
        for duration in ["1d", "1h", "30m", "1mo", "1w", "1y", "500ms", "+1d", "1q"] {
            assert_eq!(
                check_duration(duration, using, &any_datetime()),
                Ok(()),
                "{duration} {using:?}"
            );
        }
        let refused = [
            (
                "d",
                "expected leading integer in the duration string, found 'd'",
            ),
            (
                "1",
                "expected a valid unit to follow integer in the duration string '1'",
            ),
            (
                "1x",
                "unit: 'x' not supported; available units are: 'y', 'mo', 'q', 'w', 'd', 'h', 'm', 's', 'ms', 'us', 'ns'",
            ),
            (
                "1d-1h",
                "only a single minus sign is allowed, at the front of the string",
            ),
            (
                "1.5d",
                "expected a valid unit to follow integer in the duration string '1.5d'",
            ),
            // Polars reads it and adds its amounts up unchecked, which a build cannot hold.
            (
                "99999999999y",
                "Polars holds a `Duration` of at most `2^63 - 1` nanoseconds; write a shorter duration string",
            ),
        ];
        for (duration, reason) in refused {
            let error = check_duration(duration, using, &any_datetime()).expect_err(duration);
            assert_eq!(error.reason(), reason, "{duration} {using:?}");
            assert_eq!(error.to_string(), reason, "{duration} {using:?}");
        }
    }
}

#[test]
fn a_duration_that_is_parsed_is_still_refused_where_the_method_cannot_truncate_or_round_by_it() {
    // A period is no negative length, which Polars says of the method it is given to; a move is
    // by a length that may be negative.
    assert_eq!(
        check_duration("-1d", DurationUse::Offset, &any_datetime()),
        Ok(())
    );
    for (using, said) in [
        (
            DurationUse::Truncate,
            "cannot truncate a Datetime to a negative duration",
        ),
        (
            DurationUse::Round,
            "cannot round a Datetime to a negative duration",
        ),
    ] {
        let error = check_duration("-1d", using, &any_datetime()).expect_err("a negative period");
        assert_eq!(error.reason(), said, "{using:?}");
    }
}

#[test]
fn what_a_method_refuses_of_a_duration_depends_on_the_dtype_of_what_it_is_given_to() {
    // A `Datetime` is truncated by a duration of days and hours together; a date has no hours to
    // truncate by.
    assert_eq!(
        check_duration("2d12h", DurationUse::Truncate, &any_datetime()),
        Ok(())
    );
    let error =
        check_duration("2d12h", DurationUse::Truncate, &DataType::Date).expect_err("a date");
    assert_eq!(
        error.reason(),
        "cannot mix month, week, day, and sub-daily units for this operation"
    );
    // A duration of zero is a period of no length to a date, and a `Time` is truncated by it.
    let error = check_duration("0d", DurationUse::Truncate, &DataType::Date).expect_err("a date");
    assert_eq!(error.reason(), "duration cannot be zero");
    assert_eq!(
        check_duration("0d", DurationUse::Truncate, &any_datetime()),
        Ok(())
    );
}

#[test]
fn a_duration_of_nanoseconds_is_parsed_for_a_datetime_counted_in_them_and_refused_in_polars_words_of_others()
 {
    use polars::prelude::TimeUnit;
    let counted = |unit| DataType::Datetime(unit, None);
    assert_eq!(
        check_duration("1ns", DurationUse::Round, &counted(TimeUnit::Nanoseconds)),
        Ok(())
    );
    // Counted in microseconds the duration is zero, which Polars' rounding divides by and panics,
    // so that the duration is refused before Polars is asked, in the words Polars gives of an
    // interval that a range rounds down to zero.
    let error = check_duration("1ns", DurationUse::Round, &counted(TimeUnit::Microseconds))
        .expect_err("a zero duration");
    assert_eq!(
        error.reason(),
        "interval 1ns is too small for time unit us and was rounded down to zero"
    );
    // The offsets and the truncation by such a duration are executed, which Polars says nothing of.
    for using in [DurationUse::Offset, DurationUse::Truncate] {
        assert_eq!(
            check_duration("1ns", using, &counted(TimeUnit::Microseconds)),
            Ok(()),
            "{using:?}"
        );
    }
}

#[test]
fn a_round_by_a_duration_of_zero_is_refused_where_polars_divides_by_it_and_nowhere_else() {
    use polars::prelude::{TimeUnit, TimeZone};
    let utc = DataType::Datetime(TimeUnit::Milliseconds, Some(TimeZone::UTC));
    let berlin = DataType::Datetime(
        TimeUnit::Milliseconds,
        Some(
            TimeZone::opt_try_new(Some("Europe/Berlin"))
                .expect("a database zone")
                .expect("a zone"),
        ),
    );
    // A duration that the time unit holds, a whole day, and a month, which Polars does not
    // round as an integer, are no duration of zero.
    for duration in ["1ms", "999us1ms", "1d", "1w", "1mo"] {
        assert_eq!(
            check_duration(duration, DurationUse::Round, &utc),
            Ok(()),
            "{duration}"
        );
    }
    for duration in ["0d", "0ns", "999us", "1us1ns"] {
        let error = check_duration(duration, DurationUse::Round, &utc).expect_err(duration);
        assert_eq!(
            error.reason(),
            format!(
                "interval {duration} is too small for time unit ms and was rounded down to zero"
            ),
            "{duration}"
        );
    }
    // A `Datetime` with a zone goes the way of its calendar, which refuses a duration of zero in
    // its own words, and does not divide by it.
    assert_eq!(check_duration("999us", DurationUse::Round, &berlin), Ok(()));
    let error = check_duration("0d", DurationUse::Round, &berlin).expect_err("a zero duration");
    assert_eq!(error.reason(), "duration cannot be zero");
    // The truncation by a duration of zero leaves the `Datetime` as it is.
    assert_eq!(check_duration("0d", DurationUse::Truncate, &utc), Ok(()));
}

#[test]
fn a_datetime_of_constants_that_nanoseconds_cannot_hold_is_refused_at_the_build_and_the_rest_is_built()
 {
    use polars::prelude::lit;

    use super::build::{choice, expression_arg, function};
    use crate::catalog::Arguments;
    use dageist_catalog::entry;
    let parts = |year: i64, unit: &str| {
        Arguments::for_entry(
            entry("polars.datetime").expect("an entry"),
            vec![
                ("year", expression_arg(lit(year))),
                ("month", expression_arg(lit(1))),
                ("day", expression_arg(lit(1))),
                ("time_unit", choice(unit)),
            ],
        )
        .expect("arguments")
    };
    for year in [1677, 2263, 9999, 262_142, -262_143] {
        let error =
            function("polars.datetime", &parts(year, "ns")).expect_err("beyond nanoseconds");
        assert!(
            error.to_string().contains(&format!(
                "{year}-01-01 00:00:00.000000000 is out of bounds for time unit `ns`"
            )),
            "{year}: {error}"
        );
        // Microseconds and milliseconds hold every date chrono reads.
        for unit in ["us", "ms"] {
            assert!(
                function("polars.datetime", &parts(year, unit)).is_ok(),
                "{year} in {unit}"
            );
        }
    }
    for year in [1678, 1970, 2024, 2261] {
        assert!(
            function("polars.datetime", &parts(year, "ns")).is_ok(),
            "{year}"
        );
    }
    // A year that is no date is Polars' to refuse in its own words, as it is in every unit, and a
    // year read from a column is not known.
    assert!(function("polars.datetime", &parts(262_143, "ns")).is_ok());
}

#[test]
fn a_tolerance_is_a_duration_string_without_a_month_and_not_negative() {
    // Polars' own words from schema resolution of `join_asof(..., tolerance=...)` in Python
    // Polars 2.2.0, the same for a `Date`, a `Datetime`, a `Duration` and a `Time` key.
    let month = "cannot use month offset in timedelta of an asof join; consider using 4 weeks";
    let negative = "a `tolerance` is not negative, and Polars takes the absolute value of it";
    let too_large = "Polars holds a `Duration` of at most `2^63 - 1` nanoseconds; write a shorter duration string";
    for duration in ["1d", "2h30m", "999us", "1i", "", "0mo", "-0d", "3w"] {
        assert_eq!(
            check_duration(duration, DurationUse::Tolerance, &any_datetime()),
            Ok(()),
            "{duration:?}"
        );
    }
    for (duration, reason) in [
        ("1mo", month),
        ("1q", month),
        ("1y", month),
        ("-1mo", month),
        ("-1d", negative),
        ("-1ns", negative),
        (
            "abc",
            "expected leading integer in the duration string, found 'a'",
        ),
        ("99999999999999999999d", too_large),
        ("200000000d", too_large),
    ] {
        for on in [any_datetime(), DataType::Date] {
            let error = check_duration(duration, DurationUse::Tolerance, &on).expect_err(duration);
            assert_eq!(error.reason(), reason, "{duration} {on:?}");
        }
    }
}

/// Every use of a duration of a window grouping.
const WINDOW_USES: [DurationUse; 6] = [
    DurationUse::RollingPeriod,
    DurationUse::RollingOffset,
    DurationUse::DynamicEvery { aligned: true },
    DurationUse::DynamicEvery { aligned: false },
    DurationUse::DynamicPeriod,
    DurationUse::DynamicOffset,
];

#[test]
fn a_window_is_refused_what_polars_drops_misreads_panics_on_or_does_not_end_on() {
    use polars::prelude::TimeUnit;
    let ms = DataType::Datetime(TimeUnit::Milliseconds, None);
    let refused = |duration: &str, using, on: &DataType| {
        check_duration(duration, using, on)
            .expect_err(duration)
            .reason()
            .to_owned()
    };
    // The engine refuses a zero `every` before it asks Polars, which panics or does not end.
    for aligned in [true, false] {
        let every = DurationUse::DynamicEvery { aligned };
        for (duration, on) in [
            ("0i", &DataType::Int64),
            ("0i", &ms),
            ("0d", &DataType::Date),
            ("0ns", &ms),
        ] {
            let said = refused(duration, every, on);
            assert!(
                said.contains("`every` must be positive"),
                "{duration}: {said}"
            );
        }
    }
    for (duration, on) in [("-1i", &DataType::Int64), ("-1d", &DataType::Date)] {
        let said = refused(duration, DurationUse::DynamicPeriod, on);
        assert!(
            said.contains("`period` must not be negative"),
            "{duration}: {said}"
        );
    }
    for using in WINDOW_USES {
        let said = refused("1i1d", using, &DataType::Int64);
        assert!(said.contains("stands alone"), "{using:?}: {said}");
        for (duration, on) in [("1500us", &ms), ("1ns", &DataType::Date)] {
            let said = refused(duration, using, on);
            assert!(
                said.contains("is not an integer count"),
                "{using:?}: {said}"
            );
        }
        assert_eq!(
            check_duration("2i", using, &DataType::Int64),
            Ok(()),
            "{using:?}"
        );
        assert_eq!(
            check_duration("2d", using, &DataType::Date),
            Ok(()),
            "{using:?}"
        );
    }
    // What Polars refuses on one row is refused in its words.
    let said = refused("0i", DurationUse::RollingPeriod, &DataType::Int64);
    assert!(said.contains("strictly positive"), "{said}");
    assert_eq!(
        check_duration("0i", DurationUse::DynamicPeriod, &DataType::Int64),
        Ok(())
    );
}
