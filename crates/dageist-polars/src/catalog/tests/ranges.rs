//! The ranges built through the catalogue and executed on small tables, against the values that
//! Python Polars documents for them, derived here by hand.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, TimeUnit, df, lit};

use crate::catalog::{Argument, Arguments};

use super::build::{expression_arg, function, run};

/// The values `expr` gives, as integers, and their dtype, where it is selected from one row.
fn integers_of(expr: Expr) -> (DataType, Vec<Option<i64>>) {
    let table: DataFrame = df!("row" => [0_i64]).expect("a table");
    let out = run(table.lazy().select([expr.alias("out")]));
    let column = out.column("out").expect("a column");
    let values = column
        .cast(&DataType::Int64)
        .expect("integers")
        .i64()
        .expect("integers")
        .iter()
        .collect();
    (column.dtype().clone(), values)
}

/// `id` from `start` to `end` by `interval`.
fn range(id: &str, start: Expr, end: Expr, interval: &str) -> (DataType, Vec<Option<i64>>) {
    let arguments = Arguments::new()
        .with("start", expression_arg(start))
        .with("end", expression_arg(end))
        .with("interval", Argument::Duration(interval.to_owned()));
    integers_of(function(id, &arguments).expect("the range builds"))
}

#[test]
fn the_interval_of_a_temporal_range_is_read_as_python_reads_it() {
    let naive = DataType::Datetime(TimeUnit::Microseconds, None);
    let at = |microseconds: i64| lit(microseconds).cast(naive.clone());
    // Python removes the spaces and lowercases `1 D` to `1d`: three days, a day apart.
    let (dtype, values) = range("polars.datetime_range", at(0), at(172_800_000_000), " 1 D");
    assert_eq!(dtype, naive);
    assert_eq!(
        values,
        [Some(0), Some(86_400_000_000), Some(172_800_000_000)]
    );
    // `1NS` is `1ns`, and Python gives a range whose interval says `ns` the time unit `ns`: a
    // microsecond holds 1,000 nanoseconds, and both ends.
    let (dtype, values) = range("polars.datetime_range", at(0), at(1), "1NS");
    assert_eq!(dtype, DataType::Datetime(TimeUnit::Nanoseconds, None));
    assert_eq!(values.len(), 1_001);
    assert_eq!(values[1], Some(1));
    // Two hours, an hour apart, in nanoseconds since midnight.
    let time = |nanoseconds: i64| lit(nanoseconds).cast(DataType::Time);
    let (dtype, values) = range("polars.time_range", time(0), time(7_200_000_000_000), "1 H");
    assert_eq!(dtype, DataType::Time);
    assert_eq!(
        values,
        [Some(0), Some(3_600_000_000_000), Some(7_200_000_000_000)]
    );
    let dates = |days: i32| lit(days).cast(DataType::Date);
    let (dtype, values) = range("polars.date_range", dates(0), dates(14), "1W");
    assert_eq!(dtype, DataType::Date);
    assert_eq!(values, [Some(0), Some(7), Some(14)]);
}

/// The count of `unit` boundaries from `start` to `end`, built through the catalogue.
fn date_diff(start: Expr, end: Expr, unit: &str) -> (DataType, Vec<Option<i64>>) {
    let arguments = Arguments::new()
        .with("start", expression_arg(start))
        .with("end", expression_arg(end))
        .with("unit", Argument::Choice(unit.to_owned()));
    integers_of(function("polars.date_diff", &arguments).expect("the count builds"))
}

#[test]
fn date_diff_counts_the_boundaries_of_each_unit_from_start_to_end() {
    let naive = DataType::Datetime(TimeUnit::Microseconds, None);
    // 2023-12-31 23:59:59.999999, a Sunday, and 2025-05-07 01:02:03.000004, a Wednesday 493 days
    // later, in microseconds since the Unix epoch.
    let day = 86_400_000_000_i64;
    let start = lit(19_722 * day + day - 1).cast(naive.clone());
    let end = lit((19_723 + 492) * day + 3_723_000_004).cast(naive);
    // Each boundary crossed: the years 2024 and 2025; the quarters from the last of 2023 to the
    // second of 2025; the months from December 2023 to May 2025; the Mondays from 1 January 2024
    // to 5 May 2025; the midnights; and, from the last hour, minute, second, millisecond and
    // microsecond of the first day, those that start up to 01:02:03.000004 on the last.
    let expected: [(&str, i64); 11] = [
        ("year", 2),
        ("quarter", 6),
        ("month", 17),
        ("week", 71),
        ("day", 493),
        ("hour", 493 * 24 + 1 - 23),
        ("minute", 493 * 1_440 + 62 - 1_439),
        ("second", 493 * 86_400 + 3_723 - 86_399),
        ("millisecond", (493 * 86_400 + 3_723) * 1_000 - 86_399_999),
        (
            "microsecond",
            (493 * 86_400 + 3_723) * 1_000_000 + 4 - 86_399_999_999,
        ),
        (
            "nanosecond",
            ((493 * 86_400 + 3_723) * 1_000_000 + 4 - 86_399_999_999) * 1_000,
        ),
    ];
    for (unit, count) in expected {
        let (dtype, values) = date_diff(start.clone(), end.clone(), unit);
        assert_eq!(dtype, DataType::Int64, "{unit}");
        assert_eq!(values, [Some(count)], "{unit}");
        // The count is negative where `end` is before `start`.
        let (_, back) = date_diff(end.clone(), start.clone(), unit);
        assert_eq!(back, [Some(-count)], "{unit} backwards");
    }
    // Two `Time` values: 10:59 to 11:01 crosses one hour.
    let time = |minutes: i64| lit(minutes * 60_000_000_000).cast(DataType::Time);
    let (_, hours) = date_diff(time(659), time(661), "hour");
    assert_eq!(hours, [Some(1)]);
}
