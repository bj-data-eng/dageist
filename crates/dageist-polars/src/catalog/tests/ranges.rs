//! The ranges built through the catalogue and executed on small tables, against the values that
//! Python Polars documents for them, derived here by hand.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, TimeUnit, TimeZone, col, df, lit};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, expression_arg, function, run};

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

/// The dtype and the rows of `id` given `arguments` on `table`, the values of a row read as floats.
fn lists_of(
    table: &DataFrame,
    id: &str,
    arguments: &Arguments,
) -> (DataType, Vec<Option<Vec<Option<f64>>>>) {
    let expr = function(id, arguments).expect("the range builds");
    let out = run(table.clone().lazy().select([expr.alias("out")]));
    let column = out.column("out").expect("a column");
    let dtype = column.dtype().clone();
    let floats = column
        .cast(&DataType::List(Box::new(DataType::Float64)))
        .expect("lists of floats");
    let lists = floats.list().expect("lists");
    let rows = (0..lists.len())
        .map(|at| {
            lists
                .get_as_series(at)
                .map(|values| values.f64().expect("floats").iter().collect())
        })
        .collect();
    (dtype, rows)
}

/// A row of a list of `values`.
fn row(values: &[f64]) -> Option<Vec<Option<f64>>> {
    Some(values.iter().copied().map(Some).collect())
}

/// The arguments of `given`, each by its name.
fn arguments(given: &[(&'static str, Argument)]) -> Arguments {
    given
        .iter()
        .fold(Arguments::new(), |held, (name, argument)| {
            held.with(name, argument.clone())
        })
}

fn column(name: &str) -> Argument {
    expression_arg(col(name))
}

fn integer(value: i64) -> Argument {
    expression_arg(lit(value))
}

#[test]
fn int_ranges_gives_the_integers_of_each_row_from_its_start_to_its_end() {
    let table = df!("s" => [Some(0_i64), Some(5), None], "e" => [5_i64, 0, 3]).expect("a table");
    let int_ranges = |given: &[(&'static str, Argument)]| {
        lists_of(&table, "polars.int_ranges", &arguments(given))
    };
    let int64 = DataType::List(Box::new(DataType::Int64));
    // The end is left out, a range that goes the other way from its step is empty, and a null
    // start gives a null row.
    let (dtype, rows) = int_ranges(&[("start", column("s")), ("end", column("e"))]);
    assert_eq!(dtype, int64);
    assert_eq!(rows, [row(&[0.0, 1.0, 2.0, 3.0, 4.0]), row(&[]), None]);
    // One bound is the end, from 0.
    let (_, rows) = int_ranges(&[("start", column("e"))]);
    assert_eq!(
        rows,
        [
            row(&[0.0, 1.0, 2.0, 3.0, 4.0]),
            row(&[]),
            row(&[0.0, 1.0, 2.0])
        ]
    );
    // A step of -2 counts down.
    let (_, rows) = int_ranges(&[
        ("start", column("s")),
        ("end", column("e")),
        ("step", integer(-2)),
    ]);
    assert_eq!(rows, [row(&[]), row(&[5.0, 3.0, 1.0]), None]);
    // A value the dtype does not hold is a null: 128 and 129 are past `Int8`.
    let (dtype, rows) = int_ranges(&[
        ("start", integer(127)),
        ("end", integer(130)),
        ("dtype", Argument::Dtype(DataType::Int8)),
    ]);
    assert_eq!(dtype, DataType::List(Box::new(DataType::Int8)));
    assert_eq!(rows, [Some(vec![Some(127.0), None, None])]);
}

/// The nanoseconds or the days of each value of `id`, as its dtype counts them.
fn temporal_rows(
    table: &DataFrame,
    id: &str,
    given: &[(&'static str, Argument)],
) -> (DataType, Vec<Option<Vec<Option<f64>>>>) {
    lists_of(table, id, &arguments(given))
}

#[test]
fn date_ranges_gives_the_dates_of_each_row_closed_as_it_is_told() {
    // 2024-01-01 and 2024-01-03 are 19,723 and 19,725 days after the Unix epoch.
    let table = df!("a" => [Some(19_723_i32), None], "b" => [19_725_i32, 19_725])
        .expect("a table")
        .lazy()
        .with_columns([col("a").cast(DataType::Date), col("b").cast(DataType::Date)])
        .collect()
        .expect("dates");
    let dates = |given: &[(&'static str, Argument)]| {
        let mut all = vec![("start", column("a")), ("end", column("b"))];
        all.extend_from_slice(given);
        temporal_rows(&table, "polars.date_ranges", &all)
    };
    let dtype = DataType::List(Box::new(DataType::Date));
    for (closed, expected) in [
        ("both", vec![19_723.0, 19_724.0, 19_725.0]),
        ("left", vec![19_723.0, 19_724.0]),
        ("right", vec![19_724.0, 19_725.0]),
        ("none", vec![19_724.0]),
    ] {
        let (found, rows) = dates(&[("closed", Argument::Choice(closed.to_owned()))]);
        assert_eq!(found, dtype, "{closed}");
        assert_eq!(rows, [row(&expected), None], "{closed}");
    }
    // Two days from 1 January reach 3 January.
    let (_, rows) = dates(&[("interval", Argument::Duration("2D".to_owned()))]);
    assert_eq!(rows, [row(&[19_723.0, 19_725.0]), None]);
}

#[test]
fn datetime_ranges_gives_the_datetimes_of_each_row_in_the_unit_and_the_zone_it_is_told() {
    // 2024-07-01 00:00 and 02:00, 19,905 days after the Unix epoch, in microseconds.
    let start = 19_905 * 86_400_000_000_i64;
    let hour = 3_600_000_000_i64;
    let naive = DataType::Datetime(TimeUnit::Microseconds, None);
    let table = df!("a" => [start], "b" => [start + 2 * hour])
        .expect("a table")
        .lazy()
        .with_columns([col("a").cast(naive.clone()), col("b").cast(naive.clone())])
        .collect()
        .expect("datetimes");
    let ranges = |given: &[(&'static str, Argument)]| {
        let mut all = vec![
            ("start", column("a")),
            ("end", column("b")),
            ("interval", Argument::Duration("1h".to_owned())),
        ];
        all.extend_from_slice(given);
        temporal_rows(&table, "polars.datetime_ranges", &all)
    };
    let micros = |hours: &[i64]| {
        #[expect(clippy::cast_precision_loss, reason = "these are exact in a float")]
        let values: Vec<f64> = hours.iter().map(|h| (start + h * hour) as f64).collect();
        row(&values)
    };
    let (dtype, rows) = ranges(&[]);
    assert_eq!(dtype, DataType::List(Box::new(naive)));
    assert_eq!(rows, [micros(&[0, 1, 2])]);
    let (_, rows) = ranges(&[("closed", Argument::Choice("none".to_owned()))]);
    assert_eq!(rows, [micros(&[1])]);
    // Milliseconds count a thousandth as many ticks.
    let (dtype, rows) = ranges(&[("time_unit", Argument::Choice("ms".to_owned()))]);
    assert_eq!(
        dtype,
        DataType::List(Box::new(DataType::Datetime(TimeUnit::Milliseconds, None)))
    );
    #[expect(clippy::cast_precision_loss, reason = "these are exact in a float")]
    let milliseconds = (start / 1_000) as f64;
    assert_eq!(rows[0].as_ref().map(|row| row[0]), Some(Some(milliseconds)));
    // A naive bound is a local time of the zone: London is an hour ahead of UTC in July, so
    // midnight there is 23:00 of the day before.
    let (dtype, rows) = ranges(&[(
        "time_zone",
        Argument::TimeZone(Some("Europe/London".to_owned())),
    )]);
    let london = TimeZone::opt_try_new(Some("Europe/London")).expect("a zone");
    assert_eq!(
        dtype,
        DataType::List(Box::new(DataType::Datetime(TimeUnit::Microseconds, london)))
    );
    assert_eq!(rows, [micros(&[-1, 0, 1])]);
}

#[test]
fn time_ranges_gives_the_times_of_each_row_from_midnight_to_the_last_microsecond_by_default() {
    let hour = 3_600_000_000_000_i64;
    let table = df!("a" => [Some(hour), None], "b" => [3 * hour, 3 * hour])
        .expect("a table")
        .lazy()
        .with_columns([col("a").cast(DataType::Time), col("b").cast(DataType::Time)])
        .collect()
        .expect("times");
    let times =
        |given: &[(&'static str, Argument)]| temporal_rows(&table, "polars.time_ranges", given);
    #[expect(clippy::cast_precision_loss, reason = "these are exact in a float")]
    let hours = |values: &[f64]| row(&values.iter().map(|v| v * hour as f64).collect::<Vec<_>>());
    let (dtype, rows) = times(&[("start", column("a")), ("end", column("b"))]);
    assert_eq!(dtype, DataType::List(Box::new(DataType::Time)));
    assert_eq!(rows, [hours(&[1.0, 2.0, 3.0]), None]);
    // The hours from 01:00 to 03:00, with each end that `closed` keeps.
    for (closed, expected) in [
        ("both", &[1.0, 2.0, 3.0][..]),
        ("left", &[1.0, 2.0]),
        ("right", &[2.0, 3.0]),
        ("none", &[2.0]),
    ] {
        let (_, rows) = times(&[
            ("start", column("a")),
            ("end", column("b")),
            ("closed", Argument::Choice(closed.to_owned())),
        ]);
        assert_eq!(rows, [hours(expected), None], "{closed}");
    }
    // 90 minutes from 01:00, without the end.
    let (_, rows) = times(&[
        ("start", column("a")),
        ("end", column("b")),
        ("interval", Argument::Duration("90M".to_owned())),
        ("closed", Argument::Choice("left".to_owned())),
    ]);
    assert_eq!(rows, [hours(&[1.0, 2.5]), None]);
    // A start left out is midnight, and an end left out the last microsecond of the day.
    let (_, rows) = times(&[("end", column("a"))]);
    assert_eq!(rows, [hours(&[0.0, 1.0]), None]);
    let (_, rows) = times(&[("start", expression_arg(lit(21 * hour).cast(DataType::Time)))]);
    assert_eq!(rows, [hours(&[21.0, 22.0, 23.0])]);
    // An integer outside one day is a null row.
    let (_, rows) = times(&[("start", integer(-1)), ("end", column("a"))]);
    assert_eq!(rows, [None, None]);
}

#[test]
fn linear_spaces_gives_the_samples_of_each_row_closed_and_shaped_as_it_is_told() {
    let table = df!("a" => [0_i64, 1], "b" => [1_i64, 3], "n" => [3_i64, 2]).expect("a table");
    let spaces = |samples: Argument, given: &[(&'static str, Argument)]| {
        let mut all = vec![
            ("start", column("a")),
            ("end", column("b")),
            ("num_samples", samples),
        ];
        all.extend_from_slice(given);
        lists_of(&table, "polars.linear_spaces", &arguments(&all))
    };
    let floats = DataType::List(Box::new(DataType::Float64));
    let (dtype, rows) = spaces(column("n"), &[]);
    assert_eq!(dtype, floats);
    assert_eq!(rows, [row(&[0.0, 0.5, 1.0]), row(&[1.0, 3.0])]);
    // Each side left open moves the samples in by one step of the closed ones.
    for (closed, expected) in [
        ("left", [row(&[0.0, 0.5]), row(&[1.0, 2.0])]),
        ("right", [row(&[0.5, 1.0]), row(&[2.0, 3.0])]),
        (
            "none",
            // A third and two thirds of the way, as Python Polars 2.2.0 gives them.
            [
                row(&[0.333_333_333_333_333_3, 0.666_666_666_666_666_7]),
                row(&[1.666_666_666_666_666_5, 2.333_333_333_333_333_5]),
            ],
        ),
    ] {
        let (_, rows) = spaces(
            integer(2),
            &[("closed", Argument::Choice(closed.to_owned()))],
        );
        assert_eq!(rows, expected, "{closed}");
    }
    // An array of the width that `num_samples` gives.
    let (dtype, rows) = spaces(integer(3), &[("as_array", boolean(true))]);
    assert_eq!(dtype, DataType::Array(Box::new(DataType::Float64), 3));
    assert_eq!(rows, [row(&[0.0, 0.5, 1.0]), row(&[1.0, 2.0, 3.0])]);
}
