//! The frame steps `cast`, `explode`, `unnest` and `unpivot`, built through the catalogue and run
//! on small tables. The expected dtypes and values are what Python Polars 2.2.0 gives of the same
//! table, recorded here by hand: `LazyFrame.cast()` and its kin, each called as the test says.
//!
//! | table    | columns                                                                    |
//! | -------- | -------------------------------------------------------------------------- |
//! | scalars  | `i` 1, null, 3; `s` "1", "x", null; `f` 0.5, null, 2.5                      |
//! | lists    | `k` 1 to 4; `l` [1, 2], null, [], [3]; `m` ["a", "b"], null, [], ["c"]     |
//! | structs  | `k` 1, 2; `s` {x: 1, y: "a"}, {x: 2, y: null}; `t` {z: 1.5}, {z: 0.0}         |
//! | wide     | `k` 1, 2; `a` 1, null; `b` 0.5, 1.5; `c` "u", "v"                           |

use polars::prelude::{
    DataFrame, DataType, IntoLazy, IntoSeries, LazyFrame, ListChunked, NamedFrom, Series,
    StructChunked, df,
};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{
    boolean, columns, floats, integers, many, no_arguments, pairs, run, schema, step, string,
};

fn scalars() -> LazyFrame {
    df!(
        "i" => [Some(1_i64), None, Some(3)],
        "s" => [Some("1"), Some("x"), None],
        "f" => [Some(0.5_f64), None, Some(2.5)],
    )
    .unwrap()
    .lazy()
}

fn list_of(values: &[i64]) -> Series {
    Series::new("".into(), values)
}

fn lists() -> LazyFrame {
    let integers = ListChunked::from_iter([
        Some(list_of(&[1, 2])),
        None,
        Some(list_of(&[])),
        Some(list_of(&[3])),
    ])
    .into_series()
    .with_name("l".into());
    let words = ListChunked::from_iter([
        Some(Series::new("".into(), ["a", "b"])),
        None,
        Some(Series::new("".into(), Vec::<&str>::new())),
        Some(Series::new("".into(), ["c"])),
    ])
    .into_series()
    .with_name("m".into());
    DataFrame::new(
        4,
        vec![
            Series::new("k".into(), [1_i64, 2, 3, 4]).into(),
            integers.into(),
            words.into(),
        ],
    )
    .unwrap()
    .lazy()
}

fn structs() -> LazyFrame {
    let fields = StructChunked::from_series(
        "s".into(),
        2,
        [
            Series::new("x".into(), [1_i64, 2]),
            Series::new("y".into(), [Some("a"), None]),
        ]
        .iter(),
    )
    .unwrap()
    .into_series();
    let other = StructChunked::from_series(
        "t".into(),
        2,
        [Series::new("z".into(), [1.5_f64, 0.0])].iter(),
    )
    .unwrap()
    .into_series();
    DataFrame::new(
        2,
        vec![
            Series::new("k".into(), [1_i64, 2]).into(),
            fields.into(),
            other.into(),
        ],
    )
    .unwrap()
    .lazy()
}

fn wide() -> LazyFrame {
    df!(
        "k" => [1_i64, 2],
        "a" => [Some(1_i64), None],
        "b" => [0.5_f64, 1.5],
        "c" => ["u", "v"],
    )
    .unwrap()
    .lazy()
}

fn dtypes(frame: &DataFrame) -> Vec<(String, DataType)> {
    frame
        .columns()
        .iter()
        .map(|column| (column.name().to_string(), column.dtype().clone()))
        .collect()
}

fn named(names: &[&str], dtypes: &[DataType]) -> Vec<(String, DataType)> {
    names
        .iter()
        .map(|name| (*name).to_owned())
        .zip(dtypes.iter().cloned())
        .collect()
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

fn int8_values(frame: &DataFrame, name: &str) -> Vec<Option<i8>> {
    frame.column(name).unwrap().i8().unwrap().iter().collect()
}

fn some(values: &[&str]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| Some((*value).to_owned()))
        .collect()
}

/// What Polars refuses of the step when it runs.
fn refusal(frame: LazyFrame) -> String {
    crate::startup::ensure();
    frame.collect().unwrap_err().to_string()
}

fn cast_pairs(entries: &[(&str, DataType)]) -> Argument {
    pairs(
        entries
            .iter()
            .map(|(name, dtype)| (columns(&[name]), Argument::Dtype(dtype.clone())))
            .collect(),
    )
}

fn cast(frame: LazyFrame, dtypes: Argument) -> LazyFrame {
    step(
        "LazyFrame.cast",
        frame,
        &Arguments::new().with("dtypes", dtypes),
    )
    .unwrap()
}

// ---- cast ------------------------------------------------------------------

/// Python's `cast({"i": pl.Float64, "f": pl.Int8})`: each pair casts its column as the method of an
/// expression does, and the columns it names no pair of are as they were.
#[test]
fn cast_gives_each_pair_its_column_the_dtype_and_leaves_the_other_columns() {
    let frame = run(cast(
        scalars(),
        cast_pairs(&[("i", DataType::Float64), ("f", DataType::Int8)]),
    ));
    assert_eq!(
        dtypes(&frame),
        named(
            &["i", "s", "f"],
            &[DataType::Float64, DataType::String, DataType::Int8]
        )
    );
    assert_eq!(floats(&frame, "i"), [Some(1.0), None, Some(3.0)]);
    assert_eq!(
        strings(&frame, "s"),
        [Some("1".into()), Some("x".into()), None]
    );
    // 0.5 and 2.5 cast to an integer by truncating, as Python's does.
    assert_eq!(int8_values(&frame, "f"), [Some(0), None, Some(2)]);
}

/// Python's `cast(pl.String)`: one dtype casts every column.
#[test]
fn cast_of_one_dtype_gives_every_column_that_dtype() {
    let frame = run(cast(
        scalars().select([polars::prelude::col("i"), polars::prelude::col("f")]),
        Argument::Dtype(DataType::String),
    ));
    assert_eq!(
        dtypes(&frame),
        named(&["i", "f"], &[DataType::String, DataType::String])
    );
    assert_eq!(
        strings(&frame, "i"),
        [Some("1".into()), None, Some("3".into())]
    );
    assert_eq!(
        strings(&frame, "f"),
        [Some("0.5".into()), None, Some("2.5".into())]
    );
}

/// Python's `cast({}, strict=...)` and its kin: no pair casts no column.
#[test]
fn cast_of_no_pair_leaves_every_column_as_it_was() {
    let frame = run(cast(scalars(), pairs(Vec::new())));
    assert_eq!(
        dtypes(&frame),
        named(
            &["i", "s", "f"],
            &[DataType::Int64, DataType::String, DataType::Float64]
        )
    );
    assert_eq!(integers(&frame, "i"), [Some(1), None, Some(3)]);
}

/// Python's `cast({"s": pl.Int64})` and the same with `strict=False`: a string that is not an
/// integer refuses the cast where it is strict, which it is where `strict` is not given, and gives
/// a null where it is not.
#[test]
fn cast_is_strict_unless_told_otherwise() {
    let given = |strict: Option<bool>| {
        let mut arguments = Arguments::new().with("dtypes", cast_pairs(&[("s", DataType::Int64)]));
        if let Some(strict) = strict {
            arguments = arguments.with("strict", boolean(strict));
        }
        step("LazyFrame.cast", scalars(), &arguments).unwrap()
    };
    assert!(refusal(given(None)).contains("conversion from `str` to `i64` failed"));
    assert!(refusal(given(Some(true))).contains("conversion from `str` to `i64` failed"));
    let lenient = run(given(Some(false)));
    assert_eq!(integers(&lenient, "s"), [Some(1), None, None]);
}

/// Python's `cast(pl.Int64)` and the same with `strict=True` and `strict=False`, of a column of the
/// strings "1" and "x" and a null: the cast of every column is as strict as the pairs' is, so a
/// string that is not an integer refuses it unless `strict` is false, which gives it a null.
#[test]
fn cast_of_one_dtype_is_strict_unless_told_otherwise() {
    let given = |strict: Option<bool>| {
        let mut arguments = Arguments::new().with("dtypes", Argument::Dtype(DataType::Int64));
        if let Some(strict) = strict {
            arguments = arguments.with("strict", boolean(strict));
        }
        step(
            "LazyFrame.cast",
            scalars().select([polars::prelude::col("s")]),
            &arguments,
        )
        .unwrap()
    };
    assert!(refusal(given(None)).contains("conversion from `str` to `i64` failed"));
    assert!(refusal(given(Some(true))).contains("conversion from `str` to `i64` failed"));
    let lenient = run(given(Some(false)));
    assert_eq!(integers(&lenient, "s"), [Some(1), None, None]);
}

/// Python's `cast({"f": pl.Int8})` of 300.5: a float past the edges of the dtype is refused
/// where the cast is strict and is a null where it is not.
#[test]
fn cast_of_a_float_past_the_edges_of_the_dtype_is_refused_where_strict_and_null_where_not() {
    let table = || {
        df!("f" => [Some(0.5_f64), Some(300.5), None])
            .unwrap()
            .lazy()
    };
    let strict = cast(table(), cast_pairs(&[("f", DataType::Int8)]));
    assert!(refusal(strict).contains("conversion from `f64` to `i8` failed"));
    let lenient = step(
        "LazyFrame.cast",
        table(),
        &Arguments::new()
            .with("dtypes", cast_pairs(&[("f", DataType::Int8)]))
            .with("strict", boolean(false)),
    )
    .unwrap();
    assert_eq!(int8_values(&run(lenient), "f"), [Some(0), None, None]);
}

/// The values of a column as the integers a `Datetime` or a `Duration` counts.
fn counted(frame: &DataFrame, name: &str) -> Vec<Option<i64>> {
    frame
        .column(name)
        .unwrap()
        .as_materialized_series()
        .to_physical_repr()
        .i64()
        .unwrap()
        .iter()
        .collect()
}

/// Python's `cast({"d": pl.Datetime("ms")})` and its kin of a date that is the first, none and the
/// third day, and of integers 5, none and 7: a `Datetime` or a `Duration` is cast to the unit it is
/// given, and a date counts its days in it, at 86400000 of a millisecond, a thousand million times
/// as many nanoseconds and a time zone it is given as well.
#[test]
fn cast_gives_a_datetime_and_a_duration_the_unit_and_the_zone_it_is_given() {
    use polars::prelude::{TimeUnit, TimeZone};
    let table = || {
        DataFrame::new(
            3,
            vec![
                Series::new("d".into(), [Some(1_i32), None, Some(3)])
                    .cast(&DataType::Date)
                    .unwrap()
                    .into(),
                Series::new("i".into(), [Some(5_i64), None, Some(7)]).into(),
            ],
        )
        .unwrap()
        .lazy()
    };
    let zone = |name: &str| TimeZone::opt_try_new(Some(name)).unwrap();
    for (target, days) in [
        (
            DataType::Datetime(TimeUnit::Milliseconds, None),
            [Some(86_400_000), None, Some(259_200_000)],
        ),
        (
            DataType::Datetime(TimeUnit::Nanoseconds, None),
            [Some(86_400_000_000_000), None, Some(259_200_000_000_000)],
        ),
        (
            DataType::Datetime(TimeUnit::Nanoseconds, zone("UTC")),
            [Some(86_400_000_000_000), None, Some(259_200_000_000_000)],
        ),
        (
            DataType::Datetime(TimeUnit::Milliseconds, zone("Asia/Tokyo")),
            [Some(86_400_000), None, Some(259_200_000)],
        ),
    ] {
        let frame = run(cast(table(), cast_pairs(&[("d", target.clone())])));
        assert_eq!(
            dtypes(&frame),
            named(&["d", "i"], &[target.clone(), DataType::Int64]),
            "{target}"
        );
        assert_eq!(counted(&frame, "d"), days, "{target}");
    }
    for unit in [TimeUnit::Milliseconds, TimeUnit::Nanoseconds] {
        let target = DataType::Duration(unit);
        let frame = run(cast(table(), cast_pairs(&[("i", target.clone())])));
        assert_eq!(
            dtypes(&frame),
            named(&["d", "i"], &[DataType::Date, target.clone()]),
            "{target}"
        );
        assert_eq!(counted(&frame, "i"), [Some(5), None, Some(7)], "{target}");
    }
}

/// Python's `cast({"l": pl.List(pl.String)})` of the lists of integers `[1, 2]`, none, `[]` and
/// `[3]` gives the lists of strings `["1", "2"]`, none, `[]` and `["3"]`, and `cast({"m":
/// pl.List(pl.Int64)})` of the lists of strings `["a", "b"]`, none, `[]` and `["c"]` is refused
/// where it is strict and gives lists of as many nulls where it is not.
#[test]
fn cast_gives_a_list_the_inner_dtype_it_is_given_and_refuses_the_string_that_is_no_integer() {
    let list_of = |element: DataType| DataType::List(Box::new(element));
    let string_series = |values: &[&str]| Series::new("".into(), values.to_vec());
    let frame = run(cast(
        lists(),
        cast_pairs(&[("l", list_of(DataType::String))]),
    ));
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "l", "m"],
            &[
                DataType::Int64,
                list_of(DataType::String),
                list_of(DataType::String)
            ]
        )
    );
    let expected = ListChunked::from_iter([
        Some(string_series(&["1", "2"])),
        None,
        Some(string_series(&[])),
        Some(string_series(&["3"])),
    ])
    .into_series()
    .with_name("l".into());
    assert!(
        frame
            .column("l")
            .unwrap()
            .as_materialized_series()
            .equals_missing(&expected)
    );
    let pair = cast_pairs(&[("m", list_of(DataType::Int64))]);
    let strict = step(
        "LazyFrame.cast",
        lists(),
        &Arguments::new().with("dtypes", pair.clone()),
    )
    .unwrap();
    assert!(refusal(strict).contains("conversion from `str` to `i64` failed"));
    let lenient = step(
        "LazyFrame.cast",
        lists(),
        &Arguments::new()
            .with("dtypes", pair)
            .with("strict", boolean(false)),
    )
    .unwrap();
    let frame = run(lenient);
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "l", "m"],
            &[
                DataType::Int64,
                list_of(DataType::Int64),
                list_of(DataType::Int64)
            ]
        )
    );
}

#[test]
fn cast_of_a_column_that_is_not_there_is_refused_by_polars() {
    let frame = cast(scalars(), cast_pairs(&[("nope", DataType::Int64)]));
    assert!(refusal(frame).contains("unable to find column \"nope\""));
}

#[test]
fn cast_without_dtypes_or_with_another_kind_is_refused() {
    assert!(matches!(
        step("LazyFrame.cast", scalars(), &no_arguments()),
        Err(BuildError::Missing { parameter }) if parameter == "dtypes"
    ));
    assert!(matches!(
        step(
            "LazyFrame.cast",
            scalars(),
            &Arguments::new().with("dtypes", Argument::Integer(1))
        ),
        Err(BuildError::WrongKind { parameter, .. }) if parameter == "dtypes"
    ));
    assert!(matches!(
        step(
            "LazyFrame.cast",
            scalars(),
            &Arguments::new().with("dtypes", pairs(vec![(columns(&["i"]), Argument::Integer(1))]))
        ),
        Err(BuildError::WrongKind { parameter, .. }) if parameter == "dtypes"
    ));
}

// ---- explode -----------------------------------------------------------------

fn exploded(arguments: &Arguments) -> LazyFrame {
    step("LazyFrame.explode", lists(), arguments).unwrap()
}

/// Python's `explode("l")`: each element is a row of its own, a null list is one null row and an
/// empty list is no row, and the other columns repeat on each row of the list they belong to.
#[test]
fn explode_gives_each_element_a_row_keeps_a_null_list_as_a_null_and_drops_an_empty_list() {
    let frame = run(exploded(&Arguments::new().with("columns", columns(&["l"]))));
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "l", "m"],
            &[
                DataType::Int64,
                DataType::Int64,
                DataType::List(Box::new(DataType::String))
            ]
        )
    );
    assert_eq!(integers(&frame, "k"), [Some(1), Some(1), Some(2), Some(4)]);
    assert_eq!(integers(&frame, "l"), [Some(1), Some(2), None, Some(3)]);
}

/// Python's `explode("l", empty_as_null=True)`: an empty list is a null row too.
#[test]
fn explode_gives_an_empty_list_a_null_row_where_empty_as_null_is_true() {
    let frame = run(exploded(
        &Arguments::new()
            .with("columns", columns(&["l"]))
            .with("empty_as_null", boolean(true)),
    ));
    assert_eq!(
        integers(&frame, "k"),
        [Some(1), Some(1), Some(2), Some(3), Some(4)]
    );
    assert_eq!(
        integers(&frame, "l"),
        [Some(1), Some(2), None, None, Some(3)]
    );
}

/// Python's `explode("l", keep_nulls=False)`: a null list is no row.
#[test]
fn explode_gives_a_null_list_no_row_where_keep_nulls_is_false() {
    let frame = run(exploded(
        &Arguments::new()
            .with("columns", columns(&["l"]))
            .with("keep_nulls", boolean(false)),
    ));
    assert_eq!(integers(&frame, "k"), [Some(1), Some(1), Some(4)]);
    assert_eq!(integers(&frame, "l"), [Some(1), Some(2), Some(3)]);
}

/// Python's `explode("l", empty_as_null=True, keep_nulls=False)`: the empty list keeps its row as a
/// null, and the null list has none.
#[test]
fn explode_reads_the_two_booleans_together() {
    let frame = run(exploded(
        &Arguments::new()
            .with("columns", columns(&["l"]))
            .with("empty_as_null", boolean(true))
            .with("keep_nulls", boolean(false)),
    ));
    assert_eq!(integers(&frame, "k"), [Some(1), Some(1), Some(3), Some(4)]);
    assert_eq!(integers(&frame, "l"), [Some(1), Some(2), None, Some(3)]);
}

/// Python's `explode("l", "m")` and `explode(["l", "m"])`: the columns are exploded together, and
/// the lists of a row are as long as one another.
#[test]
fn explode_takes_more_columns_exploded_together() {
    let given = Arguments::new()
        .with("columns", columns(&["l"]))
        .with("more_columns", many(vec![columns(&["m"])]));
    let frame = run(exploded(&given));
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "l", "m"],
            &[DataType::Int64, DataType::Int64, DataType::String]
        )
    );
    assert_eq!(integers(&frame, "k"), [Some(1), Some(1), Some(2), Some(4)]);
    assert_eq!(integers(&frame, "l"), [Some(1), Some(2), None, Some(3)]);
    assert_eq!(
        strings(&frame, "m"),
        [Some("a".into()), Some("b".into()), None, Some("c".into())]
    );
    let listed = Arguments::new().with("columns", columns(&["l", "m"]));
    assert_eq!(dtypes(&run(exploded(&listed))), dtypes(&frame));
}

/// Python's `explode("x", "y")` of lists of lengths two and one beside one and one.
#[test]
fn explode_refuses_columns_whose_lists_are_not_as_long_on_a_row() {
    let uneven = DataFrame::new(
        2,
        vec![
            ListChunked::from_iter([Some(list_of(&[1, 2])), Some(list_of(&[3]))])
                .into_series()
                .with_name("x".into())
                .into(),
            ListChunked::from_iter([Some(list_of(&[1])), Some(list_of(&[3]))])
                .into_series()
                .with_name("y".into())
                .into(),
        ],
    )
    .unwrap()
    .lazy();
    let frame = step(
        "LazyFrame.explode",
        uneven,
        &Arguments::new().with("columns", columns(&["x", "y"])),
    )
    .unwrap();
    assert!(refusal(frame).contains("exploded columns must have matching element counts"));
}

/// Python's `explode("a")` of an array of two: the array is a list of its width.
#[test]
fn explode_takes_an_array_as_a_list_of_its_width() {
    let arrays = ListChunked::from_iter([Some(list_of(&[1, 2])), Some(list_of(&[3, 4]))])
        .into_series()
        .with_name("a".into())
        .cast(&DataType::Array(Box::new(DataType::Int64), 2))
        .unwrap();
    let table = DataFrame::new(
        2,
        vec![Series::new("k".into(), [1_i64, 2]).into(), arrays.into()],
    )
    .unwrap()
    .lazy();
    let frame = run(step(
        "LazyFrame.explode",
        table,
        &Arguments::new().with("columns", columns(&["a"])),
    )
    .unwrap());
    assert_eq!(
        dtypes(&frame),
        named(&["k", "a"], &[DataType::Int64, DataType::Int64])
    );
    assert_eq!(integers(&frame, "k"), [Some(1), Some(1), Some(2), Some(2)]);
    assert_eq!(integers(&frame, "a"), [Some(1), Some(2), Some(3), Some(4)]);
}

/// Python's `explode("k")` of integers: Polars refuses a column that is no list or array at
/// execution, and takes it where the table is empty.
#[test]
fn explode_refuses_a_column_that_is_no_list_at_execution_and_takes_it_where_the_table_is_empty() {
    let given = Arguments::new().with("columns", columns(&["k"]));
    let refused = refusal(exploded(&given));
    assert!(refused.contains("`explode` operation not supported for dtype `i64`"));
    let none_run = step("LazyFrame.explode", lists().clear(), &given).unwrap();
    assert_eq!(schema(none_run.clone()).len(), 3);
    assert_eq!(run(none_run).height(), 0);
}

#[test]
fn explode_without_columns_is_missing() {
    assert!(matches!(
        step("LazyFrame.explode", lists(), &no_arguments()),
        Err(BuildError::Missing { parameter }) if parameter == "columns"
    ));
}

// ---- unnest ------------------------------------------------------------------

fn unnested(arguments: &Arguments) -> LazyFrame {
    step("LazyFrame.unnest", structs(), arguments).unwrap()
}

fn names_of(frame: &DataFrame) -> Vec<String> {
    frame
        .get_column_names()
        .iter()
        .map(|name| name.to_string())
        .collect()
}

/// Python's `unnest("s")`: the fields of the struct are columns where it stood, named as they are.
#[test]
fn unnest_gives_the_fields_of_a_struct_as_columns_in_its_position() {
    let frame = run(unnested(&Arguments::new().with("columns", columns(&["s"]))));
    assert_eq!(names_of(&frame), ["k", "x", "y", "t"]);
    assert_eq!(
        dtypes(&frame)[1..3],
        named(&["x", "y"], &[DataType::Int64, DataType::String])
    );
    assert_eq!(integers(&frame, "x"), [Some(1), Some(2)]);
    assert_eq!(strings(&frame, "y"), [Some("a".into()), None]);
    assert!(matches!(dtypes(&frame)[3].1, DataType::Struct(_)));
}

/// Python's `unnest("s", separator=".")`: each column is named by the struct, the separator and the
/// field.
#[test]
fn unnest_names_each_column_by_the_struct_the_separator_and_the_field() {
    let frame = run(unnested(
        &Arguments::new()
            .with("columns", columns(&["s"]))
            .with("separator", string(".")),
    ));
    assert_eq!(names_of(&frame), ["k", "s.x", "s.y", "t"]);
    assert_eq!(integers(&frame, "s.x"), [Some(1), Some(2)]);
}

/// Python's `unnest()`: every struct column, and `unnest("s", "t")`: the two it names.
#[test]
fn unnest_of_no_column_takes_every_struct_and_of_two_takes_both() {
    let all = run(unnested(&no_arguments()));
    assert_eq!(names_of(&all), ["k", "x", "y", "z"]);
    assert_eq!(floats(&all, "z"), [Some(1.5), Some(0.0)]);
    let two = run(unnested(
        &Arguments::new()
            .with("columns", columns(&["s"]))
            .with("more_columns", many(vec![columns(&["t"])])),
    ));
    assert_eq!(names_of(&two), ["k", "x", "y", "z"]);
}

/// Python's `unnest()` of a table with no struct: the table as it was.
#[test]
fn unnest_of_no_column_of_a_table_with_no_struct_changes_nothing() {
    let frame = run(step("LazyFrame.unnest", wide(), &no_arguments()).unwrap());
    assert_eq!(names_of(&frame), ["k", "a", "b", "c"]);
}

/// Python's `unnest("k")`: Polars refuses a column that is no struct at schema resolution.
#[test]
fn unnest_refuses_a_column_that_is_no_struct() {
    let frame = unnested(&Arguments::new().with("columns", columns(&["k"])));
    assert!(refusal(frame).contains("invalid dtype: expected 'Struct', got 'Int64'"));
}

/// Python's `unnest("s")` of a table with a column `x`: a name twice is refused when the step runs,
/// and a separator that tells the names apart takes it away.
#[test]
fn unnest_refuses_a_field_that_meets_the_name_of_a_column_and_the_separator_removes_it() {
    let beside = || structs().with_columns([polars::prelude::col("k").alias("x")]);
    let given = Arguments::new().with("columns", columns(&["s"]));
    let refused = refusal(step("LazyFrame.unnest", beside(), &given).unwrap());
    assert!(refused.contains("column with name 'x' has more than one occurrence"));
    let told_apart = given.with("separator", string("_"));
    let frame = run(step("LazyFrame.unnest", beside(), &told_apart).unwrap());
    assert_eq!(names_of(&frame), ["k", "s_x", "s_y", "t", "x"]);
}

// ---- unpivot -----------------------------------------------------------------

fn unpivoted(frame: LazyFrame, arguments: &Arguments) -> DataFrame {
    run(step("LazyFrame.unpivot", frame, arguments).unwrap())
}

/// Python's `unpivot()` of two columns: a row for each column and each row, named `variable`, with
/// the values in `value` of the dtype Polars gives the two together.
#[test]
fn unpivot_gives_a_row_for_each_column_and_row_with_the_dtype_of_the_columns_together() {
    let numeric = wide().select([polars::prelude::col("a"), polars::prelude::col("b")]);
    let frame = unpivoted(numeric, &no_arguments());
    assert_eq!(
        dtypes(&frame),
        named(
            &["variable", "value"],
            &[DataType::String, DataType::Float64]
        )
    );
    assert_eq!(strings(&frame, "variable"), some(&["a", "b", "a", "b"]));
    assert_eq!(
        floats(&frame, "value"),
        [Some(1.0), Some(0.5), None, Some(1.5)]
    );
}

/// Python's `unpivot(on=["a", "b"], index=["k"], variable_name="which", value_name="what")`: the
/// index is kept on each row, and the two columns are named as given.
#[test]
fn unpivot_keeps_the_index_and_names_the_two_columns_it_adds_as_given() {
    let given = Arguments::new()
        .with("on", columns(&["a", "b"]))
        .with("index", columns(&["k"]))
        .with("variable_name", string("which"))
        .with("value_name", string("what"));
    let frame = unpivoted(wide(), &given);
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "which", "what"],
            &[DataType::Int64, DataType::String, DataType::Float64]
        )
    );
    assert_eq!(integers(&frame, "k"), [Some(1), Some(1), Some(2), Some(2)]);
    assert_eq!(strings(&frame, "which"), some(&["a", "b", "a", "b"]));
}

/// Python's `unpivot(index="k")`: every column that is not an index is on, and a string among
/// them makes the values strings.
#[test]
fn unpivot_with_no_on_takes_every_column_that_is_no_index_and_a_string_makes_the_values_strings() {
    let frame = unpivoted(wide(), &Arguments::new().with("index", columns(&["k"])));
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "variable", "value"],
            &[DataType::Int64, DataType::String, DataType::String]
        )
    );
    assert_eq!(
        strings(&frame, "variable"),
        some(&["a", "b", "c", "a", "b", "c"])
    );
    assert_eq!(
        strings(&frame, "value"),
        [
            Some("1".into()),
            Some("0.5".into()),
            Some("u".into()),
            None,
            Some("1.5".into()),
            Some("v".into()),
        ]
    );
}

/// Python's `unpivot(on=["a"], index="k")`: one column keeps its own dtype.
#[test]
fn unpivot_of_one_column_keeps_its_dtype() {
    let given = Arguments::new()
        .with("on", columns(&["a"]))
        .with("index", columns(&["k"]));
    let frame = unpivoted(wide(), &given);
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "variable", "value"],
            &[DataType::Int64, DataType::String, DataType::Int64]
        )
    );
    assert_eq!(integers(&frame, "value"), [Some(1), None]);
}

/// Python's `unpivot(on=[], index="k")`: no column is no row, and the values are of the dtype Null.
#[test]
fn unpivot_of_no_column_gives_no_row_and_the_dtype_null() {
    let given = Arguments::new()
        .with("on", columns(&[]))
        .with("index", columns(&["k"]));
    let frame = unpivoted(wide(), &given);
    assert_eq!(frame.height(), 0);
    assert_eq!(
        dtypes(&frame),
        named(
            &["k", "variable", "value"],
            &[DataType::Int64, DataType::String, DataType::Null]
        )
    );
}

/// Python's `unpivot(on=["a"], index="k", variable_name="k")` and its kin: a name that is a column,
/// or the name of the other, is refused.
#[test]
fn unpivot_refuses_a_name_that_is_a_column_or_the_name_of_the_other() {
    let on_a = || {
        Arguments::new()
            .with("on", columns(&["a"]))
            .with("index", columns(&["k"]))
    };
    let clashing = on_a().with("variable_name", string("k"));
    assert!(
        refusal(step("LazyFrame.unpivot", wide(), &clashing).unwrap())
            .contains("duplicate column name 'k'")
    );
    let twice = on_a()
        .with("variable_name", string("v"))
        .with("value_name", string("v"));
    assert!(
        refusal(step("LazyFrame.unpivot", wide(), &twice).unwrap())
            .contains("duplicate column name 'v'")
    );
    // The default `value` and `variable` are names too, and a column named so is refused.
    let named_value = wide().with_columns([polars::prelude::col("k").alias("value")]);
    assert!(
        refusal(step("LazyFrame.unpivot", named_value, &on_a()).unwrap())
            .contains("duplicate column name 'value'")
    );
}
