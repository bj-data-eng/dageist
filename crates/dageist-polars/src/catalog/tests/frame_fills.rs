//! The frame steps `shift`, `fill_null`, `clear` and `unique`, built through the catalogue and run
//! on a table of four rows. The expected dtypes and values are what Python Polars 2.2.0 gives of
//! the same table, recorded here by hand: `LazyFrame.shift()` and its kin, each called as the test
//! says.
//!
//! | row | i    | f    | s    | b     | u    |
//! | --- | ---- | ---- | ---- | ----- | ---- |
//! | 0   | 1    | 0.5  | "a"  | true  | 1    |
//! | 1   | null | null | null | null  | null |
//! | 2   | 3    | null | "c"  | false | 3    |
//! | 3   | null | 2.5  | null | null  | null |

use polars::prelude::{DataFrame, DataType, IntoLazy, LazyFrame, col, df, lit};

use dageist_catalog::fill::Scalar;

use crate::catalog::{Argument, Arguments};

use super::build::{
    boolean, choice, expression_arg, floats, function, integers, many, no_arguments, run, schema,
    step,
};

fn table() -> LazyFrame {
    df!(
        "i" => [Some(1_i64), None, Some(3), None],
        "f" => [Some(0.5_f64), None, None, Some(2.5)],
        "s" => [Some("a"), None, Some("c"), None],
        "b" => [Some(true), None, Some(false), None],
        "u" => [Some(1_u8), None, Some(3), None],
    )
    .unwrap()
    .lazy()
}

fn strings(frame: &DataFrame, name: &str) -> Vec<Option<String>> {
    frame
        .column(name)
        .unwrap()
        .str()
        .unwrap()
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn booleans(frame: &DataFrame, name: &str) -> Vec<Option<bool>> {
    frame.column(name).unwrap().bool().unwrap().iter().collect()
}

fn uint8_values(frame: &DataFrame, name: &str) -> Vec<Option<u8>> {
    frame.column(name).unwrap().u8().unwrap().iter().collect()
}

fn dtypes(frame: &DataFrame) -> Vec<DataType> {
    frame
        .columns()
        .iter()
        .map(|column| column.dtype().clone())
        .collect()
}

fn stepped(id: &str, arguments: &Arguments) -> DataFrame {
    run(step(id, table(), arguments).unwrap())
}

fn integer(value: i64) -> Argument {
    Argument::Integer(value)
}

fn integer_expression(value: i64) -> Argument {
    expression_arg(lit(value))
}

/// A table whose columns are the dtype of each, in the order the test gives them.
fn every_dtype() -> Vec<DataType> {
    vec![
        DataType::Int64,
        DataType::Float64,
        DataType::String,
        DataType::Boolean,
        DataType::UInt8,
    ]
}

#[test]
fn shift_moves_every_column_one_row_down_and_leaves_the_rows_it_left_null() {
    let frame = stepped("LazyFrame.shift", &no_arguments());
    assert_eq!(dtypes(&frame), every_dtype());
    assert_eq!(integers(&frame, "i"), [None, Some(1), None, Some(3)]);
    assert_eq!(floats(&frame, "f"), [None, Some(0.5), None, None]);
    assert_eq!(
        strings(&frame, "s"),
        [None, Some("a".into()), None, Some("c".into())]
    );
    assert_eq!(booleans(&frame, "b"), [None, Some(true), None, Some(false)]);
    assert_eq!(uint8_values(&frame, "u"), [None, Some(1), None, Some(3)]);
}

#[test]
fn shift_by_a_negative_count_moves_up_and_by_more_than_the_rows_leaves_only_nulls() {
    let up = stepped(
        "LazyFrame.shift",
        &Arguments::new().with("n", integer_expression(-1)),
    );
    assert_eq!(integers(&up, "i"), [None, Some(3), None, None]);
    assert_eq!(floats(&up, "f"), [None, None, Some(2.5), None]);
    assert_eq!(strings(&up, "s"), [None, Some("c".into()), None, None]);
    let past = stepped(
        "LazyFrame.shift",
        &Arguments::new().with("n", integer_expression(5)),
    );
    assert_eq!(dtypes(&past), every_dtype());
    assert_eq!(integers(&past, "i"), [None; 4]);
    assert_eq!(strings(&past, "s"), [None, None, None, None]);
}

/// Python's `shift(2, fill_value=0)` of the numeric columns: the vacated rows are filled with a
/// zero of the column's own dtype.
#[test]
fn shift_fills_the_vacated_rows_with_the_value_in_the_dtype_of_each_column() {
    let numeric = table().select([col("i"), col("f"), col("u")]);
    let given = Arguments::new()
        .with("n", integer_expression(2))
        .with("fill_value", integer_expression(0));
    let frame = run(step("LazyFrame.shift", numeric, &given).unwrap());
    assert_eq!(
        dtypes(&frame),
        [DataType::Int64, DataType::Float64, DataType::UInt8]
    );
    assert_eq!(integers(&frame, "i"), [Some(0), Some(0), Some(1), None]);
    assert_eq!(floats(&frame, "f"), [Some(0.0), Some(0.0), Some(0.5), None]);
    assert_eq!(uint8_values(&frame, "u"), [Some(0), Some(0), Some(1), None]);
}

#[test]
fn a_shift_of_a_table_of_no_columns_keeps_its_rows() {
    let frame = DataFrame::empty_with_height(3).lazy();
    let frame = run(step("LazyFrame.shift", frame, &no_arguments()).unwrap());
    assert_eq!(frame.width(), 0);
    assert_eq!(frame.height(), 3);
}

/// Python's `fill_null(0)`: an integer fills the columns of every numeric dtype and keeps each
/// column's own dtype, and leaves the strings and the Booleans as they are.
#[test]
fn an_integer_fills_the_numeric_columns_and_leaves_the_others() {
    let frame = stepped(
        "LazyFrame.fill_null",
        &Arguments::new()
            .with("value", integer_expression(0))
            .with_scalars_without_dtype("value", [Some(Scalar::Integer)]),
    );
    assert_eq!(dtypes(&frame), every_dtype());
    assert_eq!(integers(&frame, "i"), [Some(1), Some(0), Some(3), Some(0)]);
    assert_eq!(
        floats(&frame, "f"),
        [Some(0.5), Some(0.0), Some(0.0), Some(2.5)]
    );
    assert_eq!(
        uint8_values(&frame, "u"),
        [Some(1), Some(0), Some(3), Some(0)]
    );
    assert_eq!(
        strings(&frame, "s"),
        [Some("a".into()), None, Some("c".into()), None]
    );
    assert_eq!(booleans(&frame, "b"), [Some(true), None, Some(false), None]);
}

/// With `matches_supertype` unset Python fills only the columns of the dtype of the value it was
/// given, an integer the `Int64` ones.
#[test]
fn a_numeric_literal_fills_only_the_columns_of_its_own_dtype_where_the_supertype_is_unset() {
    let given = Arguments::new()
        .with("value", integer_expression(0))
        .with_scalars_without_dtype("value", [Some(Scalar::Integer)])
        .with("matches_supertype", boolean(false));
    let frame = stepped("LazyFrame.fill_null", &given);
    assert_eq!(dtypes(&frame), every_dtype());
    assert_eq!(integers(&frame, "i"), [Some(1), Some(0), Some(3), Some(0)]);
    assert_eq!(floats(&frame, "f"), [Some(0.5), None, None, Some(2.5)]);
    assert_eq!(uint8_values(&frame, "u"), [Some(1), None, Some(3), None]);
    let given = Arguments::new()
        .with("value", expression_arg(lit(0.5_f64)))
        .with_scalars_without_dtype("value", [Some(Scalar::Float)])
        .with("matches_supertype", boolean(false));
    let frame = stepped("LazyFrame.fill_null", &given);
    assert_eq!(dtypes(&frame), every_dtype());
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3), None]);
    assert_eq!(
        floats(&frame, "f"),
        [Some(0.5), Some(0.5), Some(0.5), Some(2.5)]
    );
}

/// A float fills a column of integers by making it a column of floats, as Python's does.
#[test]
fn a_float_makes_a_column_of_integers_one_of_floats() {
    let given = Arguments::new()
        .with("value", expression_arg(lit(0.5_f64)))
        .with_scalars_without_dtype("value", [Some(Scalar::Float)]);
    let frame = stepped("LazyFrame.fill_null", &given);
    assert_eq!(
        dtypes(&frame),
        [
            DataType::Float64,
            DataType::Float64,
            DataType::String,
            DataType::Boolean,
            DataType::Float64
        ]
    );
    assert_eq!(
        floats(&frame, "i"),
        [Some(1.0), Some(0.5), Some(3.0), Some(0.5)]
    );
    assert_eq!(
        floats(&frame, "u"),
        [Some(1.0), Some(0.5), Some(3.0), Some(0.5)]
    );
}

#[test]
fn a_boolean_fills_only_the_columns_of_booleans() {
    let given = Arguments::new()
        .with("value", expression_arg(lit(true)))
        .with_scalars_without_dtype("value", [Some(Scalar::Boolean)]);
    let frame = stepped("LazyFrame.fill_null", &given);
    assert_eq!(dtypes(&frame), every_dtype());
    assert_eq!(
        booleans(&frame, "b"),
        [Some(true), Some(true), Some(false), Some(true)]
    );
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3), None]);
    assert_eq!(strings(&frame, "s")[1], None);
}

/// A value that is not numeric or a Boolean written alone, as the literal with a dtype, is an
/// expression to Python, which fills every column with it, and Polars gives each column the
/// supertype of the two.
#[test]
fn an_expression_fills_every_column_and_gives_each_the_supertype_of_the_two() {
    let literal_with_dtype = function(
        "polars.lit",
        &Arguments::new()
            .with("value", integer(0))
            .with("dtype", Argument::Dtype(DataType::Int64)),
    )
    .unwrap();
    let frame = stepped(
        "LazyFrame.fill_null",
        &Arguments::new().with("value", expression_arg(literal_with_dtype)),
    );
    assert_eq!(
        dtypes(&frame),
        [
            DataType::Int64,
            DataType::Float64,
            DataType::String,
            DataType::Int64,
            DataType::Int64
        ]
    );
    assert_eq!(
        strings(&frame, "s"),
        [
            Some("a".into()),
            Some("0".into()),
            Some("c".into()),
            Some("0".into())
        ]
    );
    assert_eq!(
        frame
            .column("b")
            .unwrap()
            .i64()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some(1), Some(0), Some(0), Some(0)]
    );
}

#[test]
fn a_strategy_fills_every_column_by_the_value_before_or_a_fixed_one() {
    let forward = stepped(
        "LazyFrame.fill_null",
        &Arguments::new().with("strategy", choice("forward")),
    );
    assert_eq!(dtypes(&forward), every_dtype());
    assert_eq!(
        integers(&forward, "i"),
        [Some(1), Some(1), Some(3), Some(3)]
    );
    assert_eq!(
        floats(&forward, "f"),
        [Some(0.5), Some(0.5), Some(0.5), Some(2.5)]
    );
    assert_eq!(
        strings(&forward, "s"),
        [
            Some("a".into()),
            Some("a".into()),
            Some("c".into()),
            Some("c".into())
        ]
    );
    assert_eq!(
        booleans(&forward, "b"),
        [Some(true), Some(true), Some(false), Some(false)]
    );
    let zero = stepped(
        "LazyFrame.fill_null",
        &Arguments::new().with("strategy", choice("zero")),
    );
    assert_eq!(integers(&zero, "i"), [Some(1), Some(0), Some(3), Some(0)]);
    assert_eq!(
        strings(&zero, "s"),
        [
            Some("a".into()),
            Some(String::new()),
            Some("c".into()),
            Some(String::new())
        ]
    );
    assert_eq!(
        booleans(&zero, "b"),
        [Some(true), Some(false), Some(false), Some(false)]
    );
}

#[test]
fn a_limit_stops_a_strategy_after_that_many_in_a_row() {
    let given = Arguments::new()
        .with("strategy", choice("forward"))
        .with("limit", integer(1));
    let frame = stepped("LazyFrame.fill_null", &given);
    assert_eq!(floats(&frame, "f"), [Some(0.5), Some(0.5), None, Some(2.5)]);
    assert_eq!(integers(&frame, "i"), [Some(1), Some(1), Some(3), Some(3)]);
}

#[test]
fn a_fill_of_a_table_of_no_columns_keeps_its_rows() {
    let frame = DataFrame::empty_with_height(3).lazy();
    let given = Arguments::new().with("strategy", choice("forward"));
    let frame = run(step("LazyFrame.fill_null", frame, &given).unwrap());
    assert_eq!(frame.width(), 0);
    assert_eq!(frame.height(), 3);
}

/// Python's `clear()` is `limit(0)`, and `clear(n)` is a table of the same schema whose `n` rows
/// are all null.
#[test]
fn clear_keeps_the_schema_and_holds_no_rows_or_n_rows_of_nulls() {
    let empty = stepped("LazyFrame.clear", &no_arguments());
    assert_eq!(dtypes(&empty), every_dtype());
    assert_eq!(empty.height(), 0);
    let nulls = stepped("LazyFrame.clear", &Arguments::new().with("n", integer(2)));
    assert_eq!(dtypes(&nulls), every_dtype());
    assert_eq!(nulls.height(), 2);
    assert_eq!(integers(&nulls, "i"), [None, None]);
    assert_eq!(strings(&nulls, "s"), [None, None]);
    assert_eq!(booleans(&nulls, "b"), [None, None]);
    assert_eq!(uint8_values(&nulls, "u"), [None, None]);
    assert_eq!(floats(&nulls, "f"), [None, None]);
}

#[test]
fn clear_refuses_a_count_below_zero_before_it_builds_a_table() {
    let refused = step(
        "LazyFrame.clear",
        table(),
        &Arguments::new().with("n", integer(-1)),
    );
    assert!(
        matches!(
            refused.err(),
            Some(dageist_engine_contract::BuildError::OutOfRange { .. })
        ),
        "a count below zero is out of range"
    );
}

/// Python reads `pl.lit(True, dtype=pl.Boolean)` as an expression, not as the `True` it is written
/// bare, so it fills every column, each in the supertype of its dtype and a Boolean, where the bare
/// `True` fills the columns of Booleans alone.
#[test]
fn a_boolean_given_a_dtype_fills_every_column_as_an_expression_does() {
    let literal_with_dtype = function(
        "polars.lit",
        &Arguments::new()
            .with("value", boolean(true))
            .with("dtype", Argument::Dtype(DataType::Boolean)),
    )
    .unwrap();
    let frame = stepped(
        "LazyFrame.fill_null",
        &Arguments::new().with("value", expression_arg(literal_with_dtype)),
    );
    assert_eq!(dtypes(&frame), every_dtype());
    assert_eq!(integers(&frame, "i"), [Some(1), Some(1), Some(3), Some(1)]);
    assert_eq!(
        floats(&frame, "f"),
        [Some(0.5), Some(1.0), Some(1.0), Some(2.5)]
    );
    assert_eq!(
        strings(&frame, "s"),
        [
            Some("a".into()),
            Some("true".into()),
            Some("c".into()),
            Some("true".into())
        ]
    );
    assert_eq!(
        booleans(&frame, "b"),
        [Some(true), Some(true), Some(false), Some(true)]
    );
    assert_eq!(
        uint8_values(&frame, "u"),
        [Some(1), Some(1), Some(3), Some(1)]
    );
}

/// A numeric literal given a dtype fills every column too, where one written without a dtype fills
/// those of numeric dtypes: Python's `pl.lit(0.5, dtype=pl.Float64)` makes the numeric columns
/// floats and the string column a string.
#[test]
fn a_numeric_literal_given_a_dtype_fills_every_column_as_an_expression_does() {
    let literal_with_dtype = function(
        "polars.lit",
        &Arguments::new()
            .with("value", Argument::Float(0.5))
            .with("dtype", Argument::Dtype(DataType::Float64)),
    )
    .unwrap();
    let numeric = table().select([col("i"), col("f"), col("u")]);
    let frame = run(step(
        "LazyFrame.fill_null",
        numeric,
        &Arguments::new().with("value", expression_arg(literal_with_dtype)),
    )
    .unwrap());
    assert_eq!(
        dtypes(&frame),
        [DataType::Float64, DataType::Float64, DataType::Float64]
    );
    assert_eq!(
        floats(&frame, "i"),
        [Some(1.0), Some(0.5), Some(3.0), Some(0.5)]
    );
}

/// Python's `fill_null(strategy=...)` of the numeric columns, each strategy at the rows it
/// fills: the least, the greatest and the mean of the column, a zero, a one, and the value before
/// or after.
#[test]
fn every_strategy_fills_the_nulls_with_what_its_word_says() {
    let numeric = || table().select([col("i"), col("f"), col("u")]);
    let by = |word: &str| {
        run(step(
            "LazyFrame.fill_null",
            numeric(),
            &Arguments::new().with("strategy", choice(word)),
        )
        .unwrap())
    };
    let min = by("min");
    assert_eq!(integers(&min, "i"), [Some(1), Some(1), Some(3), Some(1)]);
    assert_eq!(
        floats(&min, "f"),
        [Some(0.5), Some(0.5), Some(0.5), Some(2.5)]
    );
    assert_eq!(
        uint8_values(&min, "u"),
        [Some(1), Some(1), Some(3), Some(1)]
    );
    let max = by("max");
    assert_eq!(integers(&max, "i"), [Some(1), Some(3), Some(3), Some(3)]);
    assert_eq!(
        floats(&max, "f"),
        [Some(0.5), Some(2.5), Some(2.5), Some(2.5)]
    );
    assert_eq!(
        uint8_values(&max, "u"),
        [Some(1), Some(3), Some(3), Some(3)]
    );
    let mean = by("mean");
    assert_eq!(
        dtypes(&mean),
        [DataType::Int64, DataType::Float64, DataType::UInt8]
    );
    assert_eq!(integers(&mean, "i"), [Some(1), Some(2), Some(3), Some(2)]);
    assert_eq!(
        floats(&mean, "f"),
        [Some(0.5), Some(1.5), Some(1.5), Some(2.5)]
    );
    assert_eq!(
        uint8_values(&mean, "u"),
        [Some(1), Some(2), Some(3), Some(2)]
    );
    let zero = by("zero");
    assert_eq!(integers(&zero, "i"), [Some(1), Some(0), Some(3), Some(0)]);
    assert_eq!(
        floats(&zero, "f"),
        [Some(0.5), Some(0.0), Some(0.0), Some(2.5)]
    );
    let one = by("one");
    assert_eq!(integers(&one, "i"), [Some(1), Some(1), Some(3), Some(1)]);
    assert_eq!(
        floats(&one, "f"),
        [Some(0.5), Some(1.0), Some(1.0), Some(2.5)]
    );
    assert_eq!(
        uint8_values(&one, "u"),
        [Some(1), Some(1), Some(3), Some(1)]
    );
    let forward = by("forward");
    assert_eq!(
        integers(&forward, "i"),
        [Some(1), Some(1), Some(3), Some(3)]
    );
    let backward = by("backward");
    assert_eq!(integers(&backward, "i"), [Some(1), Some(3), Some(3), None]);
    assert_eq!(
        floats(&backward, "f"),
        [Some(0.5), Some(2.5), Some(2.5), Some(2.5)]
    );
    assert_eq!(
        uint8_values(&backward, "u"),
        [Some(1), Some(3), Some(3), None]
    );
}

/// A `limit` fills at most that many nulls in a row, after a value going forward and before one
/// going backward.
#[test]
fn a_limit_bounds_the_run_of_nulls_a_direction_fills_each_way() {
    let nulls = || df!("i" => [Some(1_i64), None, None, None]).unwrap().lazy();
    let forward = Arguments::new()
        .with("strategy", choice("forward"))
        .with("limit", integer(2));
    let frame = run(step("LazyFrame.fill_null", nulls(), &forward).unwrap());
    assert_eq!(integers(&frame, "i"), [Some(1), Some(1), Some(1), None]);
    let tail = || df!("i" => [None, None, None, Some(4_i64)]).unwrap().lazy();
    let backward = Arguments::new()
        .with("strategy", choice("backward"))
        .with("limit", integer(2));
    let frame = run(step("LazyFrame.fill_null", tail(), &backward).unwrap());
    assert_eq!(integers(&frame, "i"), [None, Some(4), Some(4), Some(4)]);
    let backward_once = Arguments::new()
        .with("strategy", choice("backward"))
        .with("limit", integer(1));
    let frame = run(step("LazyFrame.fill_null", table(), &backward_once).unwrap());
    assert_eq!(floats(&frame, "f"), [Some(0.5), None, Some(2.5), Some(2.5)]);
}

/// Python's `clear(n)` builds its table from the schema alone, so a table of no column has no rows
/// whatever `n` is, where it keeps the rows it had for `shift` and `fill_null`.
#[test]
fn clear_of_a_table_of_no_columns_has_no_rows_whatever_the_count_is() {
    for n in [0, 1, 2] {
        let frame = DataFrame::empty_with_height(1).lazy();
        let given = Arguments::new().with("n", integer(n));
        let frame = run(step("LazyFrame.clear", frame, &given).unwrap());
        assert_eq!((frame.height(), frame.width()), (0, 0), "{n}");
    }
}

fn repeated() -> LazyFrame {
    df!("a" => [1_i64, 1, 2, 2, 3], "b" => [1_i64, 1, 5, 6, 7])
        .unwrap()
        .lazy()
}

fn uniqued(arguments: &Arguments) -> DataFrame {
    run(step("LazyFrame.unique", repeated(), arguments).unwrap())
}

fn on_a() -> Argument {
    many(vec![expression_arg(col("a"))])
}

#[test]
fn unique_keeps_each_different_row_once_in_the_order_it_is_asked() {
    let frame = uniqued(&Arguments::new().with("maintain_order", boolean(true)));
    assert_eq!(integers(&frame, "a"), [Some(1), Some(2), Some(2), Some(3)]);
    assert_eq!(integers(&frame, "b"), [Some(1), Some(5), Some(6), Some(7)]);
}

#[test]
fn unique_by_a_subset_keeps_the_first_the_last_or_none_of_the_rows_that_repeat_it() {
    for (keep, a, b) in [
        ("first", [1, 2, 3].as_slice(), [1, 5, 7].as_slice()),
        ("last", [1, 2, 3].as_slice(), [1, 6, 7].as_slice()),
        ("none", [3].as_slice(), [7].as_slice()),
    ] {
        let given = Arguments::new()
            .with("subset", on_a())
            .with("keep", choice(keep))
            .with("maintain_order", boolean(true));
        let frame = uniqued(&given);
        let found: Vec<i64> = integers(&frame, "a").into_iter().flatten().collect();
        assert_eq!(found, a, "{keep}");
        let found: Vec<i64> = integers(&frame, "b").into_iter().flatten().collect();
        assert_eq!(found, b, "{keep}");
    }
}

#[test]
fn unique_by_an_expression_compares_the_rows_by_its_value() {
    let by_parity = many(vec![expression_arg(col("a") % lit(2))]);
    let given = Arguments::new()
        .with("subset", by_parity)
        .with("keep", choice("first"))
        .with("maintain_order", boolean(true));
    let frame = uniqued(&given);
    assert_eq!(integers(&frame, "a"), [Some(1), Some(2)]);
    assert_eq!(integers(&frame, "b"), [Some(1), Some(5)]);
}

#[test]
fn unique_gives_its_table_the_schema_it_was_given() {
    let frame = step("LazyFrame.unique", repeated(), &no_arguments()).unwrap();
    let schema = schema(frame);
    assert_eq!(
        schema.iter_values().cloned().collect::<Vec<_>>(),
        [DataType::Int64, DataType::Int64]
    );
}

/// Python reads each key of `unique` as a column name, a selector or an expression, and refuses a
/// numeric or Boolean literal written bare with `cannot turn 'int' into selector`, where a literal
/// given a dtype is an expression it takes.
#[test]
fn unique_refuses_a_key_that_is_a_numeric_or_boolean_literal_written_without_dtype() {
    for (key, scalar, python) in [
        (lit(1), Scalar::Integer, "int"),
        (lit(1.5_f64), Scalar::Float, "float"),
        (lit(true), Scalar::Boolean, "bool"),
    ] {
        let given = Arguments::new()
            .with("subset", many(vec![expression_arg(key)]))
            .with_scalars_without_dtype("subset", [Some(scalar)]);
        let refused = step("LazyFrame.unique", repeated(), &given)
            .err()
            .expect("a refusal")
            .to_string();
        assert!(
            refused.contains(&format!("cannot turn '{python}' into selector")),
            "{refused}"
        );
    }
    let literal_with_dtype = function(
        "polars.lit",
        &Arguments::new()
            .with("value", integer(1))
            .with("dtype", Argument::Dtype(DataType::Int64)),
    )
    .unwrap();
    let frame =
        uniqued(&Arguments::new().with("subset", many(vec![expression_arg(literal_with_dtype)])));
    assert_eq!(frame.height(), 1);
}
