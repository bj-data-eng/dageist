//! The ten frame aggregates, built through the catalogue and run on a table of five rows. The
//! expected dtypes and values are what Python Polars 2.2.0 gives of the same table, recorded here
//! by hand: `LazyFrame.max()` and its nine kin, each called as the test says.
//!
//! The table has a column of each dtype whose answer the steps tell apart, with a null among its
//! rows:
//!
//! | row | i    | f    | b     | s    | d          | dur |
//! | --- | ---- | ---- | ----- | ---- | ---------- | --- |
//! | 0   | 1    | 0.5  | true  | "a"  | 2020-01-01 | 1s  |
//! | 1   | 2    | 1.5  | false | "b"  | 2020-01-03 | 2s  |
//! | 2   | 4    | null | true  | null | null       | null|
//! | 3   | 7    | 2.5  | null  | "c"  | 2020-01-05 | 4s  |
//! | 4   | null | 4.0  | true  | "a"  | 2020-01-09 | 8s  |

use polars::prelude::{
    DataFrame, DataType, IntoLazy, LazyFrame, Series, TimeUnit, by_name, col, df, lit,
};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{choice, expression_arg, no_arguments, run, step};

const DAYS: [Option<i32>; 5] = [Some(18_262), Some(18_264), None, Some(18_266), Some(18_270)];

fn table() -> LazyFrame {
    df!(
        "i" => [Some(1_i64), Some(2), Some(4), Some(7), None],
        "f" => [Some(0.5_f64), Some(1.5), None, Some(2.5), Some(4.0)],
        "b" => [Some(true), Some(false), Some(true), None, Some(true)],
        "s" => [Some("a"), Some("b"), None, Some("c"), Some("a")],
        "d" => DAYS,
        "dur" => [Some(1_000_000_i64), Some(2_000_000), None, Some(4_000_000), Some(8_000_000)],
    )
    .unwrap()
    .lazy()
    .with_columns([
        col("d").cast(DataType::Date),
        col("dur").cast(DataType::Duration(TimeUnit::Microseconds)),
    ])
}

fn datetime() -> DataType {
    DataType::Datetime(TimeUnit::Microseconds, None)
}

fn duration() -> DataType {
    DataType::Duration(TimeUnit::Microseconds)
}

/// The column's one value as a float: a `Datetime`, a `Duration` and a date by their count, a
/// Boolean as 0 or 1. `None` for a null.
fn physical_float(frame: &DataFrame, name: &str) -> Option<f64> {
    let series: Series = frame
        .column(name)
        .unwrap()
        .as_materialized_series()
        .to_physical_repr()
        .into_owned();
    assert_eq!(series.len(), 1, "{name} is one value");
    series
        .cast(&DataType::Float64)
        .unwrap()
        .f64()
        .unwrap()
        .get(0)
}

/// What a step gives a column: the dtype and the value, to a part in a trillion.
fn assert_column(frame: &DataFrame, name: &str, dtype: &DataType, expected: Option<f64>) {
    assert_eq!(
        frame.column(name).unwrap().dtype(),
        dtype,
        "dtype of {name}"
    );
    let found = physical_float(frame, name);
    match (found, expected) {
        (Some(found), Some(expected)) => assert!(
            (found - expected).abs() <= expected.abs() * 1e-12,
            "{name}: {found} is not {expected}"
        ),
        (found, expected) => assert_eq!(found, expected, "{name}"),
    }
}

/// The string the step gives the column `s`, or `None`.
fn string_value(frame: &DataFrame) -> Option<String> {
    frame
        .column("s")
        .unwrap()
        .str()
        .unwrap()
        .get(0)
        .map(str::to_owned)
}

fn stepped(id: &str, arguments: &Arguments) -> DataFrame {
    run(step(id, table(), arguments).unwrap())
}

/// A step of Python's defaults, and the answers for `i`, `f`, `b`, `d` and `dur` that it gives, in
/// the order of the dtype it gives each.
fn assert_answers(
    id: &str,
    arguments: &Arguments,
    answers: [(DataType, Option<f64>); 5],
    s: (DataType, Option<&str>),
) {
    let frame = stepped(id, arguments);
    assert_eq!(frame.height(), 1, "{id} gives one row");
    assert_eq!(frame.get_column_names().len(), 6, "{id} keeps every column");
    for (name, (dtype, expected)) in ["i", "f", "b", "d", "dur"].into_iter().zip(answers) {
        assert_column(&frame, name, &dtype, expected);
    }
    assert_eq!(frame.column("s").unwrap().dtype(), &s.0, "{id}: s");
    if s.0 == DataType::String {
        assert_eq!(string_value(&frame).as_deref(), s.1, "{id}: s");
    }
}

#[test]
fn max_and_min_are_the_largest_and_smallest_of_every_column_in_its_dtype() {
    assert_answers(
        "LazyFrame.max",
        &no_arguments(),
        [
            (DataType::Int64, Some(7.0)),
            (DataType::Float64, Some(4.0)),
            (DataType::Boolean, Some(1.0)),
            (DataType::Date, Some(18_270.0)),
            (duration(), Some(8_000_000.0)),
        ],
        (DataType::String, Some("c")),
    );
    assert_answers(
        "LazyFrame.min",
        &no_arguments(),
        [
            (DataType::Int64, Some(1.0)),
            (DataType::Float64, Some(0.5)),
            (DataType::Boolean, Some(0.0)),
            (DataType::Date, Some(18_262.0)),
            (duration(), Some(1_000_000.0)),
        ],
        (DataType::String, Some("a")),
    );
}

/// The mean of an integer, a Boolean and a date is a float, a Boolean's share of true and a date's
/// `Datetime`, and the mean of a string is a null `String`.
#[test]
fn mean_and_median_are_floats_and_datetimes_and_a_null_string() {
    assert_answers(
        "LazyFrame.mean",
        &no_arguments(),
        [
            (DataType::Float64, Some(3.5)),
            (DataType::Float64, Some(2.125)),
            (DataType::Float64, Some(0.75)),
            (datetime(), Some(1_578_139_200_000_000.0)),
            (duration(), Some(3_750_000.0)),
        ],
        (DataType::String, None),
    );
    assert_answers(
        "LazyFrame.median",
        &no_arguments(),
        [
            (DataType::Float64, Some(3.0)),
            (DataType::Float64, Some(2.0)),
            (DataType::Float64, Some(1.0)),
            (datetime(), Some(1_578_096_000_000_000.0)),
            (duration(), Some(3_000_000.0)),
        ],
        (DataType::String, None),
    );
}

/// The sum of a Boolean counts the true ones into a `UInt32`, that of a date is a null of the date,
/// and that of a `Duration` is a `Duration`.
#[test]
fn sum_counts_the_true_booleans_and_leaves_a_date_and_a_string_null() {
    assert_answers(
        "LazyFrame.sum",
        &no_arguments(),
        [
            (DataType::Int64, Some(14.0)),
            (DataType::Float64, Some(8.5)),
            (DataType::UInt32, Some(3.0)),
            (DataType::Date, None),
            (duration(), Some(15_000_000.0)),
        ],
        (DataType::String, None),
    );
}

#[test]
fn count_and_null_count_give_a_u32_of_the_values_and_of_the_nulls_for_every_dtype() {
    for (id, expected) in [("LazyFrame.count", 4.0), ("LazyFrame.null_count", 1.0)] {
        assert_answers(
            id,
            &no_arguments(),
            std::array::from_fn(|_| (DataType::UInt32, Some(expected))),
            (DataType::UInt32, None),
        );
        let frame = stepped(id, &no_arguments());
        assert_column(&frame, "s", &DataType::UInt32, Some(expected));
    }
}

fn ddof(ddof_value: i64) -> Arguments {
    no_arguments().with("ddof", Argument::Integer(ddof_value))
}

/// `ddof` is the count the divisor is less than: the variance of `i` is 7 where it is 1, 5.25 where
/// it is 0 and 21 where it is 3, and `std` is its square root. A date and a `Duration` have none.
#[test]
fn std_and_var_divide_by_the_count_less_ddof_and_leave_a_date_and_a_string_null() {
    let answers = |i: f64, f: f64, b: f64| {
        [
            (DataType::Float64, Some(i)),
            (DataType::Float64, Some(f)),
            (DataType::Float64, Some(b)),
            (DataType::Date, None),
            (duration(), None),
        ]
    };
    assert_answers(
        "LazyFrame.var",
        &no_arguments(),
        answers(7.0, 2.229_166_666_666_666_5, 0.25),
        (DataType::String, None),
    );
    assert_answers(
        "LazyFrame.var",
        &ddof(0),
        answers(5.25, 1.671_875, 0.1875),
        (DataType::String, None),
    );
    assert_answers(
        "LazyFrame.var",
        &ddof(3),
        answers(21.0, 6.6875, 0.75),
        (DataType::String, None),
    );
    assert_answers(
        "LazyFrame.std",
        &no_arguments(),
        answers(2.645_751_311_064_590_7, 1.493_039_405_597_409_7, 0.5),
        (DataType::String, None),
    );
    assert_answers(
        "LazyFrame.std",
        &ddof(0),
        answers(
            2.291_287_847_477_92,
            1.293_010_054_098_575,
            0.433_012_701_892_219_3,
        ),
        (DataType::String, None),
    );
}

/// Python hands `ddof` to Polars as an unsigned byte and refuses an integer it cannot hold; 255 is
/// held.
#[test]
fn std_and_var_refuse_the_degrees_of_freedom_a_byte_does_not_hold() {
    for id in ["LazyFrame.std", "LazyFrame.var"] {
        for ddof_value in [-1, 256] {
            assert!(
                matches!(
                    step(id, table(), &ddof(ddof_value)),
                    Err(BuildError::OutOfRange { .. })
                ),
                "{id} {ddof_value}"
            );
        }
        assert!(step(id, table(), &ddof(255)).is_ok(), "{id} 255");
        assert!(
            matches!(
                step(
                    id,
                    table(),
                    &no_arguments().with("ddof", Argument::Float(1.5))
                ),
                Err(BuildError::WrongKind { .. })
            ),
            "{id} 1.5"
        );
    }
}

fn quantile(share: Argument, method: Option<&str>) -> Arguments {
    let arguments = no_arguments().with("quantile", share);
    match method {
        Some(word) => arguments.with("interpolation", choice(word)),
        None => arguments,
    }
}

/// The quantile of three shares between two values by each of the six interpolations, as Python
/// 2.2.0 gives them for the table's `i` (1, 2, 4 and 7), `f` (0.5, 1.5, 2.5 and 4.0), `d` (the days
/// 18262, 18264, 18266 and 18270) and `dur` (1, 2, 4 and 8 seconds): a `Boolean` gives a null
/// `Boolean`, a date a `Datetime` and a string a null `String`. The shares tell the interpolations
/// apart in pairs: at 0.3 `lower`, `midpoint` and `linear` differ from the three that agree, at 0.5
/// `equiprobable` and `lower` give the second value where `nearest` and `higher` give the third,
/// and at 0.75 `higher` gives the fourth value where `nearest`, `lower` and `equiprobable` give the
/// third. The word that is not given is `nearest`.
#[test]
fn quantile_finds_the_share_between_two_values_as_the_interpolation_says() {
    const DAY: f64 = 86_400_000_000.0;
    const SECOND: f64 = 1_000_000.0;
    // (share, interpolation, i, f, d in days, dur in seconds)
    let expected: [(f64, &str, f64, f64, f64, f64); 18] = [
        (0.3, "nearest", 2.0, 1.5, 18_264.0, 2.0),
        (0.3, "higher", 2.0, 1.5, 18_264.0, 2.0),
        (0.3, "lower", 1.0, 0.5, 18_262.0, 1.0),
        (0.3, "midpoint", 1.5, 1.0, 18_263.0, 1.5),
        (0.3, "linear", 1.9, 1.4, 18_263.8, 1.9),
        (0.3, "equiprobable", 2.0, 1.5, 18_264.0, 2.0),
        (0.5, "nearest", 4.0, 2.5, 18_266.0, 4.0),
        (0.5, "higher", 4.0, 2.5, 18_266.0, 4.0),
        (0.5, "lower", 2.0, 1.5, 18_264.0, 2.0),
        (0.5, "midpoint", 3.0, 2.0, 18_265.0, 3.0),
        (0.5, "linear", 3.0, 2.0, 18_265.0, 3.0),
        (0.5, "equiprobable", 2.0, 1.5, 18_264.0, 2.0),
        (0.75, "nearest", 4.0, 2.5, 18_266.0, 4.0),
        (0.75, "higher", 7.0, 4.0, 18_270.0, 8.0),
        (0.75, "lower", 4.0, 2.5, 18_266.0, 4.0),
        (0.75, "midpoint", 5.5, 3.25, 18_268.0, 6.0),
        (0.75, "linear", 4.75, 2.875, 18_267.0, 5.0),
        (0.75, "equiprobable", 4.0, 2.5, 18_266.0, 4.0),
    ];
    let at = |share: f64, method: Option<&str>, i: f64, f: f64, d: f64, dur: f64| {
        assert_answers(
            "LazyFrame.quantile",
            &quantile(Argument::Expression(lit(share)), method),
            [
                (DataType::Float64, Some(i)),
                (DataType::Float64, Some(f)),
                (DataType::Boolean, None),
                (datetime(), Some(d * DAY)),
                (duration(), Some(dur * SECOND)),
            ],
            (DataType::String, None),
        );
    };
    for (share, method, i, f, d, dur) in expected {
        at(share, Some(method), i, f, d, dur);
        if method == "nearest" {
            at(share, None, i, f, d, dur);
        }
    }
}

/// The ends of the share, 0 and 1, are the smallest and the largest value, and an expression that
/// is a scalar, as a literal or a column's largest value over 8, is the share it is.
#[test]
fn quantile_takes_its_share_as_a_numeric_literal_or_an_expression_of_a_scalar() {
    let answers = |i: f64, f: f64, d: f64, dur: f64| {
        [
            (DataType::Float64, Some(i)),
            (DataType::Float64, Some(f)),
            (DataType::Boolean, None),
            (datetime(), Some(d)),
            (duration(), Some(dur)),
        ]
    };
    assert_answers(
        "LazyFrame.quantile",
        &quantile(Argument::Expression(lit(0.0)), None),
        answers(1.0, 0.5, 1_577_836_800_000_000.0, 1_000_000.0),
        (DataType::String, None),
    );
    assert_answers(
        "LazyFrame.quantile",
        &quantile(Argument::Expression(lit(1.0)), None),
        answers(7.0, 4.0, 1_578_528_000_000_000.0, 8_000_000.0),
        (DataType::String, None),
    );
    for share in [lit(0.5), col("f").max() / lit(8.0)] {
        assert_answers(
            "LazyFrame.quantile",
            &quantile(expression_arg(share), Some("linear")),
            answers(3.0, 2.0, 1_578_096_000_000_000.0, 3_000_000.0),
            (DataType::String, None),
        );
    }
}

#[test]
fn quantile_needs_a_share_and_one_of_the_words_python_takes() {
    assert!(matches!(
        step("LazyFrame.quantile", table(), &no_arguments()),
        Err(BuildError::Missing { .. })
    ));
    let word = quantile(Argument::Expression(lit(0.5)), Some("nearly"));
    assert!(step("LazyFrame.quantile", table(), &word).is_err());
}

/// An empty table gives one row: the sum of no values is zero, a count of no values is zero, and
/// the rest are null, in the dtype of the column.
#[test]
fn every_step_over_no_rows_gives_one_row_with_the_sum_and_the_counts_zero() {
    let empty = || table().limit(0);
    let frame = run(step("LazyFrame.sum", empty(), &no_arguments()).unwrap());
    assert_eq!(frame.height(), 1);
    assert_column(&frame, "i", &DataType::Int64, Some(0.0));
    assert_column(&frame, "f", &DataType::Float64, Some(0.0));
    assert_column(&frame, "b", &DataType::UInt32, Some(0.0));
    assert_column(&frame, "dur", &duration(), Some(0.0));
    assert_eq!(string_value(&frame), None);
    for id in ["LazyFrame.count", "LazyFrame.null_count"] {
        let frame = run(step(id, empty(), &no_arguments()).unwrap());
        assert_eq!(frame.height(), 1, "{id}");
        assert_column(&frame, "i", &DataType::UInt32, Some(0.0));
    }
    for id in [
        "LazyFrame.max",
        "LazyFrame.min",
        "LazyFrame.mean",
        "LazyFrame.median",
        "LazyFrame.std",
        "LazyFrame.var",
    ] {
        let frame = run(step(id, empty(), &no_arguments()).unwrap());
        assert_eq!(frame.height(), 1, "{id}");
        assert_eq!(physical_float(&frame, "i"), None, "{id}");
        assert_eq!(physical_float(&frame, "dur"), None, "{id}");
    }
    let share = quantile(Argument::Expression(lit(0.5)), None);
    let frame = run(step("LazyFrame.quantile", empty(), &share).unwrap());
    assert_eq!(frame.height(), 1);
    assert_eq!(physical_float(&frame, "i"), None);
}

/// A table whose every value is null: the sum is zero, the number of values is zero and the number
/// of nulls is the number of rows, and the rest are null.
#[test]
fn every_step_over_all_nulls_counts_the_nulls_and_gives_no_value() {
    let nulls = || {
        df!(
            "i" => [None::<i64>, None, None],
            "s" => [None::<&str>, None, None],
        )
        .unwrap()
        .lazy()
    };
    let frame = run(step("LazyFrame.null_count", nulls(), &no_arguments()).unwrap());
    assert_column(&frame, "i", &DataType::UInt32, Some(3.0));
    assert_column(&frame, "s", &DataType::UInt32, Some(3.0));
    let frame = run(step("LazyFrame.count", nulls(), &no_arguments()).unwrap());
    assert_column(&frame, "i", &DataType::UInt32, Some(0.0));
    let frame = run(step("LazyFrame.sum", nulls(), &no_arguments()).unwrap());
    assert_column(&frame, "i", &DataType::Int64, Some(0.0));
    let frame = run(step("LazyFrame.mean", nulls(), &no_arguments()).unwrap());
    assert_column(&frame, "i", &DataType::Float64, None);
    let frame = run(step("LazyFrame.max", nulls(), &no_arguments()).unwrap());
    assert_column(&frame, "i", &DataType::Int64, None);
}

/// A table of no column but five rows, as a table is that has every column dropped: Python builds
/// each of the ten as `_height_preserving`, so each gives the table of one row and no column, the
/// shape `(1, 0)` that Python 2.2.0 gives them in both of its engines, where the native method
/// gives it as many rows as it had, or none.
#[test]
fn every_step_over_a_table_of_no_column_gives_the_one_row_python_gives() {
    let without_columns = || table().drop(by_name(["i", "f", "b", "s", "d", "dur"], true, true));
    let share = quantile(Argument::Expression(lit(0.5)), None);
    let shapes: Vec<(&str, (usize, usize))> = [
        ("LazyFrame.max", no_arguments()),
        ("LazyFrame.min", no_arguments()),
        ("LazyFrame.mean", no_arguments()),
        ("LazyFrame.median", no_arguments()),
        ("LazyFrame.sum", no_arguments()),
        ("LazyFrame.std", no_arguments()),
        ("LazyFrame.var", no_arguments()),
        ("LazyFrame.quantile", share),
        ("LazyFrame.null_count", no_arguments()),
        ("LazyFrame.count", no_arguments()),
    ]
    .into_iter()
    .map(|(id, arguments)| {
        let frame = run(step(id, without_columns(), &arguments).unwrap());
        (id, (frame.height(), frame.width()))
    })
    .collect();
    let expected: Vec<(&str, (usize, usize))> =
        shapes.iter().map(|(id, _)| (*id, (1, 0))).collect();
    assert_eq!(shapes, expected);
}

/// The sum of an integer is an `Int64` for the widths below 32 bits, signed or not, and the dtype
/// itself from 32 bits up, as Python 2.2.0 gives for a column of `1, 0, 1` of each width: `Int8`,
/// `Int16`, `UInt8` and `UInt16` give `Int64`, and `Int32`, `Int64`, `UInt32` and `UInt64` stay.
#[test]
fn sum_widens_the_integers_below_32_bits_and_keeps_the_wider_ones() {
    let widths = [
        ("i8", DataType::Int8, DataType::Int64),
        ("i16", DataType::Int16, DataType::Int64),
        ("i32", DataType::Int32, DataType::Int32),
        ("i64", DataType::Int64, DataType::Int64),
        ("u8", DataType::UInt8, DataType::Int64),
        ("u16", DataType::UInt16, DataType::Int64),
        ("u32", DataType::UInt32, DataType::UInt32),
        ("u64", DataType::UInt64, DataType::UInt64),
    ];
    let table = df!("n" => [1_i64, 0, 1]).unwrap().lazy().with_columns(
        widths
            .iter()
            .map(|(name, given, _)| col("n").cast(given.clone()).alias(*name))
            .collect::<Vec<_>>(),
    );
    let frame = run(step("LazyFrame.sum", table, &no_arguments()).unwrap());
    for (name, _, expected) in widths {
        assert_column(&frame, name, &expected, Some(2.0));
    }
}
