//! The functions that read two expressions together, `append`, `extend_constant`, `arg_true` and
//! `repeat_by`, built through the catalogue and run on a table of six rows. The expected values are
//! what Python Polars 2.2.0 gives of the same table, recorded here by hand: each test says which
//! call.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, col, df, lit};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, choice, expression_arg, function, method, run};

/// Six rows, with a null in the rows a column lacks a value and a NaN in `n`:
///
/// | row | a    | b    | n    | p     | i |
/// | --- | ---- | ---- | ---- | ----- | - |
/// | 0   | 1.0  | 2.0  | 1.0  | true  | 1 |
/// | 1   | 2.0  | 1.0  | NaN  | false | 2 |
/// | 2   | null | 5.0  | 3.0  | null  | 3 |
/// | 3   | 4.0  | 3.0  | 4.0  | true  | 4 |
/// | 4   | 7.0  | null | 5.0  | true  | 5 |
/// | 5   | 3.0  | 9.0  | 6.0  | false | 6 |
fn table() -> DataFrame {
    df!(
        "a" => [Some(1.0_f64), Some(2.0), None, Some(4.0), Some(7.0), Some(3.0)],
        "b" => [Some(2.0_f64), Some(1.0), Some(5.0), Some(3.0), None, Some(9.0)],
        "n" => [1.0_f64, f64::NAN, 3.0, 4.0, 5.0, 6.0],
        "p" => [Some(true), Some(false), None, Some(true), Some(true), Some(false)],
        "i" => [1_i64, 2, 3, 4, 5, 6],
    )
    .unwrap()
}

/// Six rows without a null, for the windows that need every value of theirs.
fn clean() -> DataFrame {
    df!(
        "x" => [1.0_f64, 2.0, 4.0, 7.0, 11.0, 16.0],
        "y" => [2.0_f64, 1.0, 5.0, 3.0, 8.0, 13.0],
    )
    .unwrap()
}

fn selected(frame: DataFrame, built: Expr) -> DataFrame {
    run(frame.lazy().select([built.alias("out")]))
}

fn floats(frame: DataFrame, built: Expr) -> Vec<Option<f64>> {
    selected(frame, built)
        .column("out")
        .unwrap()
        .f64()
        .unwrap()
        .iter()
        .collect()
}

/// The floats `found` against `expected` to a part in a billion, a NaN against a NaN.
fn assert_close(found: &[Option<f64>], expected: &[Option<f64>]) {
    assert_eq!(
        found.len(),
        expected.len(),
        "{found:?} against {expected:?}"
    );
    for (found, expected) in found.iter().zip(expected) {
        match (found, expected) {
            (None, None) => {}
            (Some(found), Some(expected)) if found.is_nan() && expected.is_nan() => {}
            (Some(found), Some(expected)) => assert!(
                (found - expected).abs() <= 1e-9 * expected.abs().max(1.0),
                "{found} against {expected}"
            ),
            other => panic!("{other:?} in {found:?} against {expected:?}"),
        }
    }
}

fn pair(first: &str, second: &str) -> Arguments {
    pair_of("a", "b", first, second)
}

fn corr(arguments: &Arguments, frame: DataFrame) -> Vec<Option<f64>> {
    floats(frame, function("polars.corr", arguments).unwrap())
}

/// `pl.corr("a", "b")` is 0.3951316644589048 of the rows that hold both values, as Pearson's is,
/// and with `method="spearman"` it is 0.6 of the ranks of those rows.
#[test]
fn corr_of_two_columns_is_pearsons_unless_told_spearmans() {
    let arguments = pair("a", "b");
    assert_close(&corr(&arguments, table()), &[Some(0.3951316644589048)]);
    let ranked = pair("a", "b").with("method", choice("spearman"));
    assert_close(&corr(&ranked, table()), &[Some(0.6)]);
}

/// A NaN gives a NaN to Pearson's, and to Spearman's where `propagate_nans` is set; where it is
/// not, Spearman's ranks the NaN as the largest value, and `pl.corr("n", "b", method="spearman")`
/// is -0.1.
#[test]
fn corr_reads_a_nan_as_the_largest_unless_it_is_propagated() {
    assert_close(&corr(&pair("n", "b"), table()), &[Some(f64::NAN)]);
    let ranked = pair("n", "b").with("method", choice("spearman"));
    assert_close(&corr(&ranked, table()), &[Some(-0.1)]);
    let propagated = pair("n", "b")
        .with("method", choice("spearman"))
        .with("propagate_nans", boolean(true));
    assert_close(&corr(&propagated, table()), &[Some(f64::NAN)]);
}

/// The Boolean `propagate_nans` only reaches Spearman's: Pearson's is the same with it set.
#[test]
fn propagate_nans_does_not_change_pearsons() {
    let arguments = pair("a", "b").with("propagate_nans", boolean(true));
    assert_close(&corr(&arguments, table()), &[Some(0.3951316644589048)]);
}

/// `pl.cov("a", "b")` is 1.8333333333333333 with one degree of freedom, as Python defaults it,
/// 1.375 with none and 2.75 with two.
#[test]
fn cov_divides_by_the_count_less_the_degrees_of_freedom() {
    let cov = |arguments: &Arguments| floats(table(), function("polars.cov", arguments).unwrap());
    assert_close(&cov(&pair("a", "b")), &[Some(1.8333333333333333)]);
    for (ddof, expected) in [(0, 1.375), (1, 1.8333333333333333), (2, 2.75)] {
        let arguments = pair("a", "b").with("ddof", Argument::Integer(ddof));
        assert_close(&cov(&arguments), &[Some(expected)]);
    }
}

/// Python hands `ddof` to Polars as an unsigned byte and refuses an integer it cannot hold.
#[test]
fn cov_refuses_the_degrees_of_freedom_a_byte_does_not_hold() {
    for ddof in [-1, 256] {
        let arguments = pair("a", "b").with("ddof", Argument::Integer(ddof));
        assert!(
            matches!(
                function("polars.cov", &arguments),
                Err(BuildError::OutOfRange { .. })
            ),
            "{ddof}"
        );
    }
    let widest = pair("a", "b").with("ddof", Argument::Integer(255));
    assert!(function("polars.cov", &widest).is_ok());
}

/// `eager` makes a series where a step makes a plan, so it is refused whatever it is given.
#[test]
fn corr_and_cov_refuse_eager() {
    for id in ["polars.corr", "polars.cov"] {
        let arguments = pair("a", "b").with("eager", boolean(true));
        assert!(function(id, &arguments).is_err(), "{id}");
    }
}

/// A method that is no word of the choice is refused before Polars is asked.
#[test]
fn corr_refuses_a_method_that_is_no_word() {
    let arguments = pair("a", "b").with("method", choice("kendall"));
    assert!(function("polars.corr", &arguments).is_err());
}

fn rolling(id: &str, window: i64, samples: Option<i64>, ddof: Option<i64>) -> Arguments {
    let mut arguments = pair("x", "y").with("window_size", Argument::Integer(window));
    if let Some(samples) = samples {
        arguments = arguments.with("min_samples", Argument::Integer(samples));
    }
    if let Some(ddof) = ddof.filter(|_| id == "polars.rolling_cov") {
        arguments = arguments.with("ddof", Argument::Integer(ddof));
    }
    arguments
}

fn rolled(id: &str, arguments: &Arguments) -> Vec<Option<f64>> {
    floats(clean(), function(id, arguments).unwrap())
}

/// A window of three values of `x` and `y`: the first values give null until the window is
/// full, which is where `min_samples` is not set, and the sixth is 0.9979487157886734.
#[test]
fn rolling_corr_waits_for_a_full_window_unless_min_samples_says_less() {
    let full = [
        None,
        None,
        Some(0.8386278693775345),
        Some(0.3973597071195131),
        Some(0.660025000604125),
        Some(0.9979487157886734),
    ];
    assert_close(
        &rolled(
            "polars.rolling_corr",
            &rolling("polars.rolling_corr", 3, None, None),
        ),
        &full,
    );
    // Two values of a window correlate to -1 or 1 and the second row is -1.
    let two = [
        None,
        Some(-1.0),
        Some(0.8386278693775345),
        Some(0.3973597071195131),
        Some(0.660025000604125),
        Some(0.9979487157886734),
    ];
    assert_close(
        &rolled(
            "polars.rolling_corr",
            &rolling("polars.rolling_corr", 3, Some(2), None),
        ),
        &two,
    );
}

/// The covariance of a window of three, with one degree of freedom, none and two.
#[test]
fn rolling_cov_divides_by_the_count_less_the_degrees_of_freedom() {
    let id = "polars.rolling_cov";
    assert_close(
        &rolled(id, &rolling(id, 3, None, None)),
        &[
            None,
            None,
            Some(2.666666666666667),
            Some(2.0),
            Some(5.833333333333334),
            Some(22.500000000000004),
        ],
    );
    assert_close(
        &rolled(id, &rolling(id, 3, None, Some(0))),
        &[
            None,
            None,
            Some(1.777777777777778),
            Some(1.3333333333333333),
            Some(3.8888888888888893),
            Some(15.000000000000002),
        ],
    );
    assert_close(
        &rolled(id, &rolling(id, 3, None, Some(2))),
        &[
            None,
            None,
            Some(5.333333333333334),
            Some(4.0),
            Some(11.666666666666668),
            Some(45.00000000000001),
        ],
    );
}

/// A window of one value has a variance of no degrees of freedom, which is a NaN, and a window of
/// size zero gives null: `pl.rolling_cov("x", "y", window_size=1)` is all NaN and
/// `pl.rolling_corr("x", "y", window_size=0)` is all null.
#[test]
fn a_window_of_one_row_is_a_nan_and_one_of_none_is_null() {
    let id = "polars.rolling_cov";
    assert_close(
        &rolled(id, &rolling(id, 1, None, None)),
        &[Some(f64::NAN); 6],
    );
    let id = "polars.rolling_corr";
    assert_close(&rolled(id, &rolling(id, 0, None, None)), &[None; 6]);
}

/// Python hands the window and the values it needs to Polars as `UInt32` values: a negative
/// value or one past them is refused, and the window is not given at all is missing.
#[test]
fn rolling_statistics_refuse_a_window_a_count_does_not_hold() {
    for id in ["polars.rolling_corr", "polars.rolling_cov"] {
        for (window, samples) in [
            (-1, None),
            (4_294_967_296, None),
            (3, Some(-1)),
            (3, Some(4_294_967_296)),
        ] {
            assert!(
                matches!(
                    function(id, &rolling(id, window, samples, None)),
                    Err(BuildError::OutOfRange { .. })
                ),
                "{id} {window} {samples:?}"
            );
        }
        let without = Arguments::new()
            .with("a", expression_arg(col("x")))
            .with("b", expression_arg(col("y")));
        assert!(
            matches!(function(id, &without), Err(BuildError::Missing { .. })),
            "{id}"
        );
        let widest = rolling(id, 4_294_967_295, None, None);
        assert!(function(id, &widest).is_ok(), "{id}");
    }
}

/// `pl.cov` of the covariance with `ddof` is refused for a byte it does not hold in a rolling
/// window too, which is `ddof` of `rolling_cov` and not of `rolling_corr`.
#[test]
fn rolling_cov_refuses_the_degrees_of_freedom_a_byte_does_not_hold() {
    let id = "polars.rolling_cov";
    for ddof in [-1, 256] {
        assert!(
            matches!(
                function(id, &rolling(id, 3, None, Some(ddof))),
                Err(BuildError::OutOfRange { .. })
            ),
            "{ddof}"
        );
    }
}

/// `pl.arctan2("a", "b")` is the angle whose tangent is `a` over `b`, with `a` the `y` Python
/// gives first: atan2(1, 2) is 0.4636476090008061, and swapped it is 1.1071487177940904. A null
/// of either gives a null.
#[test]
fn arctan2_is_the_angle_of_y_over_x() {
    let angle = |first: &str, second: &str| {
        floats(
            table(),
            function("polars.arctan2", &pair_of("y", "x", first, second)).unwrap(),
        )
    };
    assert_close(
        &angle("a", "b"),
        &[
            Some(0.4636476090008061),
            Some(1.1071487177940904),
            None,
            Some(0.9272952180016122),
            None,
            Some(0.3217505543966422),
        ],
    );
    assert_close(
        &angle("b", "a"),
        &[
            Some(1.1071487177940904),
            Some(0.4636476090008061),
            None,
            Some(0.6435011087932844),
            None,
            Some(1.2490457723982544),
        ],
    );
}

fn pair_of(one: &'static str, other: &'static str, first: &str, second: &str) -> Arguments {
    Arguments::new()
        .with(one, expression_arg(col(first)))
        .with(other, expression_arg(col(second)))
}

/// What `pl.col("i").append(pl.col("a"))` gives: the six integers and then the six floats, as
/// floats, the null of `a` kept. Two columns of one dtype append as they are with `upcast` off, and
/// integers and floats are refused without it.
#[test]
fn append_follows_the_values_with_the_values_of_another() {
    let other = Arguments::new().with("other", expression_arg(col("a")));
    let appended = floats(table(), method("Expr.append", col("i"), &other).unwrap());
    assert_close(
        &appended,
        &[
            Some(1.0),
            Some(2.0),
            Some(3.0),
            Some(4.0),
            Some(5.0),
            Some(6.0),
            Some(1.0),
            Some(2.0),
            None,
            Some(4.0),
            Some(7.0),
            Some(3.0),
        ],
    );
    let same = Arguments::new()
        .with("other", expression_arg(col("b")))
        .with("upcast", boolean(false));
    let appended = floats(table(), method("Expr.append", col("a"), &same).unwrap());
    assert_close(
        &appended,
        &[
            Some(1.0),
            Some(2.0),
            None,
            Some(4.0),
            Some(7.0),
            Some(3.0),
            Some(2.0),
            Some(1.0),
            Some(5.0),
            Some(3.0),
            None,
            Some(9.0),
        ],
    );
    // Without `upcast` an integer and a float have no supertype: Polars refuses it as it collects.
    let strict = Arguments::new()
        .with("other", expression_arg(col("a")))
        .with("upcast", boolean(false));
    let built = method("Expr.append", col("i"), &strict).unwrap();
    assert!(table().lazy().select([built]).collect().is_err());
}

/// `pl.col("a").extend_constant(9.5, 2)` is the six values and two of 9.5; an integer given to
/// floats is cast to them, a null stays one, and a count of zero adds no value.
#[test]
fn extend_constant_adds_a_value_as_many_times_as_it_is_told() {
    let extended = |receiver: &str, value: Expr, n: i64| {
        let arguments = Arguments::new()
            .with("value", expression_arg(value))
            .with("n", expression_arg(lit(n)));
        method("Expr.extend_constant", col(receiver), &arguments).unwrap()
    };
    assert_close(
        &floats(table(), extended("a", lit(9.5_f64), 2)),
        &[
            Some(1.0),
            Some(2.0),
            None,
            Some(4.0),
            Some(7.0),
            Some(3.0),
            Some(9.5),
            Some(9.5),
        ],
    );
    assert_close(
        &floats(table(), extended("a", lit(7_i64), 2)),
        &[
            Some(1.0),
            Some(2.0),
            None,
            Some(4.0),
            Some(7.0),
            Some(3.0),
            Some(7.0),
            Some(7.0),
        ],
    );
    assert_close(
        &floats(table(), extended("a", lit(polars::prelude::NULL), 2)),
        &[
            Some(1.0),
            Some(2.0),
            None,
            Some(4.0),
            Some(7.0),
            Some(3.0),
            None,
            None,
        ],
    );
    let integer = selected(table(), extended("i", lit(7_i64), 3));
    assert_eq!(integer.column("out").unwrap().dtype(), &DataType::Int64);
    let found: Vec<Option<i64>> = integer
        .column("out")
        .unwrap()
        .i64()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(found, [1, 2, 3, 4, 5, 6, 7, 7, 7].map(Some).to_vec());
    let none = selected(table(), extended("i", lit(7_i64), 0));
    assert_eq!(none.height(), 6);
}

/// `pl.col("p").arg_true()` is the indices of the true values, as `UInt32`: 0, 3 and 4. A null is
/// no true value, and the column keeps the name of what it reads.
#[test]
fn arg_true_gives_the_indices_of_the_true_values() {
    let built = method("Expr.arg_true", col("p"), &Arguments::new()).unwrap();
    let found = selected(table(), built);
    assert_eq!(found.column("out").unwrap().dtype(), &DataType::UInt32);
    let indices: Vec<Option<u32>> = found.column("out").unwrap().u32().unwrap().iter().collect();
    assert_eq!(indices, [Some(0), Some(3), Some(4)]);
}

/// The refusal of the query `built` runs as, which the engine gives where Polars would panic.
fn refused(frame: DataFrame, built: Expr) -> String {
    crate::startup::ensure();
    frame
        .lazy()
        .select([built.alias("out")])
        .collect()
        .expect_err("a refusal")
        .to_string()
}

/// `pl.col("a").extend_constant(0.0, n)` for the count `n` of a column's first value, which is read
/// as an unsigned integer: a null, a value below minus one and a string that is not an integer are
/// refused in words rather than panicked on by the streaming engine, and a float is truncated
/// toward zero.
#[test]
fn extend_constant_reads_the_first_value_of_a_count_of_a_column_as_polars_does() {
    let extended = |n: Expr| {
        let arguments = Arguments::new()
            .with("value", expression_arg(lit(0.0_f64)))
            .with("n", expression_arg(n));
        method("Expr.extend_constant", col("a"), &arguments).unwrap()
    };
    let first_null = col("i").shift(lit(1)).first();
    let said = refused(table(), extended(first_null));
    assert!(said.contains("n can not be None"), "{said}");
    let negative_first = (col("i") * lit(-1_i64)).first();
    assert!(refused(table(), extended(negative_first)).contains("failed"));
    let not_an_integer = (col("i").cast(DataType::String) + lit("x")).first();
    assert!(refused(table(), extended(not_an_integer)).contains("failed"));
    // The column's first value counts: the rest are not asked.
    let first_fine = (col("i") - lit(1_i64)).first();
    assert_eq!(
        selected(table(), extended(first_fine)).height(),
        6,
        "a count of null adds no row"
    );
    let a_float = (col("i").cast(DataType::Float64) * lit(1.5_f64)).first();
    assert_eq!(selected(table(), extended(a_float)).height(), 7);
    let a_string = col("i").cast(DataType::String).first();
    assert_eq!(selected(table(), extended(a_string)).height(), 7);
    let negative_float_first = (col("i").cast(DataType::Float64) * lit(-0.5_f64)).first();
    assert_eq!(
        selected(table(), extended(negative_float_first)).height(),
        6
    );
}

/// `pl.col("i").repeat_by("b")` gives each integer as many times as its count, which Polars
/// casts to a `UInt32`: a float is truncated, and a null count gives a null list.
/// `pl.col("a").repeat_by(2)` gives a null value twice.
#[test]
fn repeat_by_gives_each_value_as_many_times_as_the_count_of_its_row() {
    let repeated = |receiver: &str, by: Expr| {
        let arguments = Arguments::new().with("by", expression_arg(by));
        method("Expr.repeat_by", col(receiver), &arguments).unwrap()
    };
    let rows = |built: Expr| -> Vec<Option<Vec<Option<i64>>>> {
        selected(table(), built)
            .column("out")
            .unwrap()
            .as_materialized_series()
            .list()
            .unwrap()
            .amortized_iter()
            .map(|row| row.map(|row| row.as_ref().i64().unwrap().iter().collect()))
            .collect()
    };
    let sixes = vec![Some(6); 9];
    assert_eq!(
        rows(repeated("i", col("b"))),
        [
            Some(vec![Some(1), Some(1)]),
            Some(vec![Some(2)]),
            Some(vec![Some(3); 5]),
            Some(vec![Some(4); 3]),
            None,
            Some(sixes),
        ]
    );
    let twice: Vec<Option<Vec<Option<f64>>>> = selected(table(), repeated("a", lit(2)))
        .column("out")
        .unwrap()
        .as_materialized_series()
        .list()
        .unwrap()
        .amortized_iter()
        .map(|row| row.map(|row| row.as_ref().f64().unwrap().iter().collect()))
        .collect();
    assert_eq!(
        twice[1..3],
        [Some(vec![Some(2.0), Some(2.0)]), Some(vec![None, None])]
    );
}
