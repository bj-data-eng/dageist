//! `polars.row_index`, `ones`, `zeros`, `first`, `last`, `nth`, `all` and `exclude`,
//! `Expr.exclude` and `Expr.struct.__getitem__` built through the catalogue and run on small
//! tables, against the names, dtypes and values that Python Polars 2.2.0 gives the same calls,
//! which are written here by hand from running them there.
//!
//! The table of the tests, as Python writes it, is
//! `pl.DataFrame({"a": [1, 2, 3], "b": ["x", "y", "z"], "c": [1.5, None, 2.5]})`.

use polars::prelude::{
    AnyValue, DataFrame, DataType, IntoColumn, IntoLazy, IntoSeries, NamedFrom, Series,
    StructChunked, TimeUnit, col, cols, df,
};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, columns, expression_arg, function, many, method, run, string};

fn table() -> DataFrame {
    df!(
        "a" => [Some(1_i64), Some(2), Some(3)],
        "b" => [Some("x"), Some("y"), Some("z")],
        "c" => [Some(1.5_f64), None, Some(2.5)],
    )
    .unwrap()
}

/// What `id` makes, given `arguments`, selected from `frame`, as Polars plans and runs it.
fn selected(id: &str, arguments: &Arguments, frame: DataFrame) -> DataFrame {
    let expr = function(id, arguments).expect("the function builds");
    run(frame.lazy().select([expr]))
}

fn names(frame: &DataFrame) -> Vec<String> {
    frame
        .get_column_names()
        .iter()
        .map(|name| name.to_string())
        .collect()
}

fn given(name: &'static str, argument: Argument) -> Arguments {
    Arguments::new().with(name, argument)
}

fn dtype_argument(dtype: DataType) -> Argument {
    Argument::Dtype(dtype)
}

fn count(number: i64) -> Argument {
    expression_arg(polars::prelude::lit(number))
}

/// The `number` ones or zeros of `dtype`, which no table decides the length of: a frame of no
/// column.
fn made(id: &str, number: i64, dtype: Option<DataType>) -> Result<DataFrame, BuildError> {
    let mut arguments = given("n", count(number));
    if let Some(dtype) = dtype {
        arguments = arguments.with("dtype", dtype_argument(dtype));
    }
    let expr = function(id, &arguments)?;
    Ok(run(DataFrame::empty().lazy().select([expr])))
}

fn column(frame: &DataFrame, name: &str) -> Series {
    frame
        .column(name)
        .expect("a column")
        .as_materialized_series()
        .clone()
}

fn floats(series: &Series) -> Vec<Option<f64>> {
    series
        .cast(&DataType::Float64)
        .expect("a float")
        .f64()
        .unwrap()
        .iter()
        .collect()
}

fn strings(series: &Series) -> Vec<Option<String>> {
    series
        .str()
        .unwrap()
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

// ---- row_index ---------------------------------------------------------------------------------

/// Python gives `index` as `[0, 1, 2]` of `u32` for `pl.row_index()` of three rows, and `i` for
/// `pl.row_index("i")`.
#[test]
fn row_index_counts_the_rows_from_zero_as_the_index_dtype_under_the_name() {
    let none = Arguments::new();
    let out = selected("polars.row_index", &none, table());
    assert_eq!(names(&out), ["index"]);
    assert_eq!(column(&out, "index").dtype(), &DataType::UInt32);
    assert_eq!(
        column(&out, "index")
            .u32()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some(0), Some(1), Some(2)]
    );
    let out = selected("polars.row_index", &given("name", string("i")), table());
    assert_eq!(names(&out), ["i"]);
    let out = selected("polars.row_index", &given("name", string("")), table());
    assert_eq!(names(&out), [""]);
}

/// Python gives no row, of `u32`, for the index of a table of no row, and of a table of no column.
#[test]
fn row_index_of_no_rows_is_no_value_of_the_index_dtype() {
    let none = Arguments::new();
    for frame in [table().clear(), DataFrame::empty()] {
        let out = selected("polars.row_index", &none, frame);
        assert_eq!(out.shape(), (0, 1));
        assert_eq!(column(&out, "index").dtype(), &DataType::UInt32);
    }
}

// ---- ones and zeros ---------------------------------------------------------------------------

/// Python gives `ones` as three `1.0` of `f64` and `zeros` as `0.0`, whatever the table.
#[test]
fn ones_and_zeros_are_floats_named_for_what_they_are_where_no_dtype_is_given() {
    for (id, name, one) in [("polars.ones", "ones", 1.0), ("polars.zeros", "zeros", 0.0)] {
        let out = made(id, 3, None).unwrap();
        assert_eq!(names(&out), [name]);
        assert_eq!(column(&out, name).dtype(), &DataType::Float64);
        assert_eq!(floats(&column(&out, name)), [Some(one); 3]);
        assert_eq!(made(id, 0, None).unwrap().shape(), (0, 1));
    }
}

/// Python's integers, floats and decimals are the numeric value, a `Boolean` is whether it is not
/// zero, and a `String` is its digit.
#[test]
fn the_one_and_the_zero_of_a_dtype_are_the_numeric_value_the_boolean_and_the_digit() {
    for (dtype, expected) in [
        (DataType::Int8, 1.0),
        (DataType::UInt64, 1.0),
        (DataType::Int128, 1.0),
        (DataType::Float32, 1.0),
        (DataType::Decimal(10, 2), 1.0),
    ] {
        let ones = made("polars.ones", 2, Some(dtype.clone())).unwrap();
        assert_eq!(column(&ones, "ones").dtype(), &dtype);
        assert_eq!(floats(&column(&ones, "ones")), [Some(expected); 2]);
        let zeros = made("polars.zeros", 2, Some(dtype.clone())).unwrap();
        assert_eq!(column(&zeros, "zeros").dtype(), &dtype);
        assert_eq!(floats(&column(&zeros, "zeros")), [Some(0.0); 2]);
    }
    let ones = made("polars.ones", 2, Some(DataType::Boolean)).unwrap();
    assert_eq!(
        column(&ones, "ones")
            .bool()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some(true), Some(true)]
    );
    let zeros = made("polars.zeros", 2, Some(DataType::Boolean)).unwrap();
    assert_eq!(
        column(&zeros, "zeros")
            .bool()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some(false), Some(false)]
    );
    let ones = made("polars.ones", 2, Some(DataType::String)).unwrap();
    assert_eq!(
        strings(&column(&ones, "ones")),
        [Some("1".to_owned()), Some("1".to_owned())]
    );
    let zeros = made("polars.zeros", 1, Some(DataType::String)).unwrap();
    assert_eq!(strings(&column(&zeros, "zeros")), [Some("0".to_owned())]);
}

/// The decimal of a scale keeps its scale: Python gives `Decimal('1.00')` of `Decimal(10, 2)`.
#[test]
fn the_one_of_a_decimal_is_one_at_its_scale() {
    let ones = made("polars.ones", 1, Some(DataType::Decimal(10, 2))).unwrap();
    let held = column(&ones, "ones");
    assert_eq!(held.dtype(), &DataType::Decimal(10, 2));
    assert_eq!(held.get(0).unwrap().to_string(), "1.00");
    let zeros = made("polars.zeros", 1, Some(DataType::Decimal(3, 2))).unwrap();
    assert_eq!(column(&zeros, "zeros").get(0).unwrap().to_string(), "0.00");
}

fn inner_floats(series: &Series, row: usize) -> Vec<Option<f64>> {
    let held = match series.dtype() {
        DataType::Array(..) => series.array().unwrap().get_as_series(row).unwrap(),
        _ => series.list().unwrap().get_as_series(row).unwrap(),
    };
    floats(&held)
}

/// Python gives `[[1], [1]]` of `List(Int64)`, `[[0.0, 0.0, 0.0], ...]` of `Array(Float64, 3)` and
/// `[[], []]` of an array of no value, as wide as the array is.
#[test]
fn the_one_of_a_list_is_a_list_of_one_and_of_an_array_as_wide_as_it_is() {
    let list = DataType::List(Box::new(DataType::Int64));
    let ones = made("polars.ones", 2, Some(list.clone())).unwrap();
    let held = column(&ones, "ones");
    assert_eq!(held.dtype(), &list);
    assert_eq!(inner_floats(&held, 0), [Some(1.0)]);
    assert_eq!(inner_floats(&held, 1), [Some(1.0)]);
    let array = DataType::Array(Box::new(DataType::Float64), 3);
    let zeros = made("polars.zeros", 2, Some(array.clone())).unwrap();
    let held = column(&zeros, "zeros");
    assert_eq!(held.dtype(), &array);
    assert_eq!(inner_floats(&held, 1), [Some(0.0); 3]);
    let none = DataType::Array(Box::new(DataType::Int8), 0);
    let ones = made("polars.ones", 2, Some(none.clone())).unwrap();
    assert_eq!(column(&ones, "ones").dtype(), &none);
    assert!(inner_floats(&column(&ones, "ones"), 0).is_empty());
}

/// Python gives `[[['1']]]` of `List(List(String))`, and a list of a dtype it has no one for, a
/// date, holds a null: `[[None], [None]]`.
#[test]
fn a_list_of_lists_holds_the_value_of_its_elements_and_a_list_of_no_value_holds_a_null() {
    let nested = DataType::List(Box::new(DataType::List(Box::new(DataType::String))));
    let ones = made("polars.ones", 1, Some(nested.clone())).unwrap();
    let held = column(&ones, "ones");
    assert_eq!(held.dtype(), &nested);
    let inner = held.list().unwrap().get_as_series(0).unwrap();
    let inner = inner.list().unwrap().get_as_series(0).unwrap();
    assert_eq!(strings(&inner), [Some("1".to_owned())]);
    let dates = DataType::List(Box::new(DataType::Date));
    let ones = made("polars.ones", 2, Some(dates.clone())).unwrap();
    let held = column(&ones, "ones");
    assert_eq!(held.dtype(), &dates);
    for row in 0..2 {
        let inner = held.list().unwrap().get_as_series(row).unwrap();
        assert_eq!((inner.len(), inner.null_count()), (1, 1));
    }
}

/// The values at the leaves of row `row` of a column of lists or arrays, nulls written `null`.
fn leaves(series: &Series, row: usize) -> Vec<String> {
    fn of(value: AnyValue) -> Vec<String> {
        match value {
            AnyValue::List(inner) | AnyValue::Array(inner, _) => (0..inner.len())
                .flat_map(|at| of(inner.get(at).expect("a value")))
                .collect(),
            AnyValue::Null => vec!["null".to_owned()],
            AnyValue::String(string) => vec![string.to_owned()],
            AnyValue::StringOwned(string) => vec![string.to_string()],
            other => vec![other.to_string()],
        }
    }
    of(series.get(row).expect("a row"))
}

/// Python Polars 2.2.0, for `ones(2, dtype)` and `zeros(2, dtype)`:
/// `Array(Date, 2)` is `[[None, None], [None, None]]`; `Array(Array(Int64, 2), 3)` is the numeric
/// value six times in each row; `Array(String, 2)` is `['1', '1']` and `['0', '0']`; `Array(Int64,
/// 1)` is `[1]` and `[0]`; `Array(Boolean, 3)` is three of `True` and of `False`. The dtype is the
/// one given.
#[test]
fn an_array_holds_the_value_of_its_elements_as_many_times_as_it_is_wide_and_nulls_where_they_have_none()
 {
    let array = |inner: DataType, width: usize| DataType::Array(Box::new(inner), width);
    let cases: [(DataType, [&str; 2]); 5] = [
        (array(DataType::Date, 2), ["null"; 2]),
        (array(DataType::String, 2), ["1", "0"]),
        (array(DataType::Int64, 1), ["1", "0"]),
        (array(DataType::Boolean, 3), ["true", "false"]),
        (array(array(DataType::Int64, 2), 3), ["1", "0"]),
    ];
    for (dtype, [one, zero]) in cases {
        let expected = |value: &str| {
            let width = match &dtype {
                DataType::Array(inner, width) => match inner.as_ref() {
                    DataType::Array(_, inside) => width * inside,
                    _ => *width,
                },
                _ => unreachable!("an array"),
            };
            vec![value.to_owned(); width]
        };
        for (id, name, value) in [
            ("polars.ones", "ones", one),
            ("polars.zeros", "zeros", zero),
        ] {
            let out = made(id, 2, Some(dtype.clone())).unwrap();
            let held = column(&out, name);
            assert_eq!(held.dtype(), &dtype, "{id} of {dtype}");
            for row in 0..2 {
                assert_eq!(leaves(&held, row), expected(value), "{id} of {dtype}");
            }
        }
    }
}

/// Python refuses a date, a time, a `Datetime`, a `Duration`, a null, and a struct with a
/// `TypeError`, `invalid dtype for ones`, before it asks Polars, and the cast of the one to a
/// decimal of a scale that is its precision, which holds no integer but 0, fails, while the zero
/// fits.
#[test]
fn a_dtype_with_no_one_or_zero_is_refused_as_python_refuses_it() {
    for dtype in [
        DataType::Date,
        DataType::Time,
        DataType::Datetime(TimeUnit::Microseconds, None),
        DataType::Duration(TimeUnit::Milliseconds),
        DataType::Null,
        DataType::Struct(Vec::new()),
    ] {
        for id in ["polars.ones", "polars.zeros"] {
            let arguments = given("n", count(2)).with("dtype", dtype_argument(dtype.clone()));
            let refusal = function(id, &arguments).expect_err("no one or zero of the dtype");
            assert!(
                refusal.to_string().contains("invalid dtype"),
                "{id} of {dtype}: {refusal}"
            );
        }
    }
    let tight = DataType::Decimal(1, 1);
    let ones = given("n", count(2)).with("dtype", dtype_argument(tight.clone()));
    assert!(function("polars.ones", &ones).is_err());
    assert!(made("polars.zeros", 2, Some(tight)).is_ok());
}

/// A step is lazy: a series made at once is no part of a plan, as for `repeat`.
#[test]
fn eager_is_refused() {
    let arguments = given("n", count(2)).with("eager", boolean(true));
    for id in ["polars.ones", "polars.zeros"] {
        assert!(function(id, &arguments).is_err(), "{id}");
    }
}

/// A scalar from the table can be the count: the number of rows or the first value of a column, as
/// for `repeat`. The count reads a value of the table's own, `len()`, and a negative count is
/// refused at execution.
#[test]
fn the_count_is_the_expression_it_is_given() {
    let rows = given("n", expression_arg(polars::prelude::len()));
    let out = selected("polars.ones", &rows, table());
    assert_eq!(out.shape(), (3, 1));
    let below = given("n", count(-1));
    let expr = function("polars.ones", &below).unwrap();
    assert!(table().lazy().select([expr]).collect().is_err());
}

// ---- first, last and nth -----------------------------------------------------------------------

fn resolved_schema(id: &str, arguments: &Arguments) -> Result<Vec<(String, DataType)>, String> {
    let expr = function(id, arguments).expect("the function builds");
    crate::startup::ensure();
    let mut frame = table().lazy().select([expr]);
    frame
        .collect_schema()
        .map(|schema| {
            schema
                .iter()
                .map(|(name, dtype)| (name.to_string(), dtype.clone()))
                .collect()
        })
        .map_err(|error| error.to_string())
}

fn indices(indices: &[i64]) -> Argument {
    many(indices.iter().copied().map(Argument::Integer).collect())
}

fn column_names(names: &[&str]) -> Argument {
    many(
        names
            .iter()
            .map(|name| super::build::columns(&[name]))
            .collect(),
    )
}

/// Python gives `a` for `pl.first()` and `c` for `pl.last()`, with the dtype and the values of the
/// column.
#[test]
fn first_and_last_are_the_first_and_the_last_column_of_the_table() {
    let none = Arguments::new();
    let first = selected("polars.first", &none, table());
    assert_eq!(names(&first), ["a"]);
    assert_eq!(column(&first, "a").dtype(), &DataType::Int64);
    assert_eq!(first.height(), 3);
    let last = selected("polars.last", &none, table());
    assert_eq!(names(&last), ["c"]);
    assert_eq!(
        floats(&column(&last, "c")),
        [Some(1.5), None, Some(2.5)],
        "the values of the last column"
    );
    assert!(resolved_schema("polars.first", &none).is_ok());
}

/// Python gives one value of each column named, `a` as `1` and `c` as `1.5`, for `pl.first("a",
/// "c")`, and `3` and `2.5` for `pl.last("a", "c")`: `col("a", "c").first()`.
#[test]
fn given_names_first_and_last_are_the_first_and_the_last_value_of_the_columns() {
    let arguments = given("columns", column_names(&["a", "c"]));
    let first = selected("polars.first", &arguments, table());
    assert_eq!(names(&first), ["a", "c"]);
    assert_eq!(first.height(), 1);
    assert_eq!(floats(&column(&first, "a")), [Some(1.0)]);
    assert_eq!(floats(&column(&first, "c")), [Some(1.5)]);
    let last = selected("polars.last", &arguments, table());
    assert_eq!(floats(&column(&last, "a")), [Some(3.0)]);
    assert_eq!(floats(&column(&last, "c")), [Some(2.5)]);
    let one = given("columns", column_names(&["b"]));
    let last = selected("polars.last", &one, table());
    assert_eq!(strings(&column(&last, "b")), [Some("z".to_owned())]);
}

/// Python gives `b` for `nth(1)`, `c` and `a` for `nth(-1, 0)` in that order, `a` and `c` for
/// `nth(-3, 2)`, and no column for `nth()`.
#[test]
fn nth_gives_the_columns_at_the_indices_in_the_order_written_counted_from_the_end() {
    let one = given("indices", indices(&[1]));
    assert_eq!(names(&selected("polars.nth", &one, table())), ["b"]);
    let back = given("indices", indices(&[-1, 0]));
    let out = selected("polars.nth", &back, table());
    assert_eq!(names(&out), ["c", "a"]);
    assert_eq!(column(&out, "c").dtype(), &DataType::Float64);
    assert_eq!(column(&out, "a").dtype(), &DataType::Int64);
    let ends = given("indices", indices(&[-3, 2]));
    assert_eq!(names(&selected("polars.nth", &ends, table())), ["a", "c"]);
    let none = given("indices", indices(&[]));
    assert_eq!(names(&selected("polars.nth", &none, table())).len(), 0);
    assert_eq!(
        names(&selected("polars.nth", &Arguments::new(), table())).len(),
        0
    );
}

/// Python refuses an index out of bounds, `cannot get the 5-th column when schema has 3
/// columns`, where `strict` is set, which it is unless it is said not to be, and leaves it out
/// where it is not, down to no column: `nth(5, 0, strict=False)` is `a`.
#[test]
fn an_index_out_of_bounds_is_refused_where_strict_and_left_out_where_it_is_not() {
    for strict in [Argument::Boolean(None), boolean(true)] {
        for outside in [3, 5, -4, i64::MAX, i64::MIN] {
            let arguments = given("indices", indices(&[0, outside])).with("strict", strict.clone());
            let error =
                resolved_schema("polars.nth", &arguments).expect_err("an index the table lacks");
            assert!(
                error.contains(&format!("cannot get the {outside}-th column")),
                "{outside}: {error}"
            );
        }
    }
    let literal_without_dtype = |list: &[i64]| {
        resolved_schema(
            "polars.nth",
            &given("indices", indices(list)).with("strict", boolean(false)),
        )
        .expect("an index the table lacks is left out")
    };
    assert_eq!(
        literal_without_dtype(&[5, 0]),
        [("a".to_owned(), DataType::Int64)]
    );
    assert_eq!(literal_without_dtype(&[0, -4, 2]).len(), 2);
    assert!(literal_without_dtype(&[3, -4]).is_empty());
}

/// Python refuses two indices of one column, `duplicate column name b`, wherever the columns are
/// read, `-1` and `2` of three among them.
#[test]
fn two_indices_that_are_one_column_are_refused() {
    for list in [[1, 1], [-1, 2], [0, -3]] {
        let error = resolved_schema("polars.nth", &given("indices", indices(&list)))
            .expect_err("one column twice");
        assert!(error.contains("duplicate column name"), "{list:?}: {error}");
    }
}

/// A table of no column holds no column for `first` to give, which Python refuses, and `nth` of no
/// index gives no column.
#[test]
fn the_first_column_of_a_table_of_no_columns_is_refused() {
    let mut frame = DataFrame::empty()
        .lazy()
        .select([function("polars.first", &Arguments::new()).unwrap()]);
    crate::startup::ensure();
    assert!(frame.collect_schema().is_err());
}

/// The table of the selections' tests, as Python writes it:
/// `pl.DataFrame({"b": [True, None, False], "a": [True, True, None], "k": ["x", "y", "x"]})`.
fn flags() -> DataFrame {
    df!(
        "b" => [Some(true), None, Some(false)],
        "a" => [Some(true), Some(true), None],
        "k" => ["x", "y", "x"],
    )
    .unwrap()
}

fn booleans(frame: &DataFrame, name: &str) -> Vec<Option<bool>> {
    column(frame, name)
        .bool()
        .expect("a Boolean")
        .iter()
        .collect()
}

#[test]
fn all_without_names_is_every_column_and_reads_no_ignore_nulls() {
    // `df.select(pl.all(ignore_nulls=False))` gives the columns `b`, `a` and `k` as they are.
    let given = Arguments::new().with("ignore_nulls", boolean(false));
    let found = selected("polars.all", &given, flags());
    assert_eq!(names(&found), ["b", "a", "k"]);
    assert_eq!(found, flags());
}

#[test]
fn all_of_names_is_all_of_each_column_and_ignore_nulls_decides_what_a_null_gives() {
    // `df.select(pl.all("a", "b"))` gives `a` True and `b` False, and with
    // `ignore_nulls=False` `a` null, by Kleene logic, and `b` False.
    let named = Arguments::new().with("names", many(vec![columns(&["a"]), columns(&["b"])]));
    let ignoring = selected("polars.all", &named, flags());
    assert_eq!(names(&ignoring), ["a", "b"]);
    assert_eq!(booleans(&ignoring, "a"), [Some(true)]);
    assert_eq!(booleans(&ignoring, "b"), [Some(false)]);
    let kleene = selected(
        "polars.all",
        &named.with("ignore_nulls", boolean(false)),
        flags(),
    );
    assert_eq!(booleans(&kleene, "a"), [None]);
    assert_eq!(booleans(&kleene, "b"), [Some(false)]);
}

#[test]
fn exclude_gives_every_column_but_the_named_ones_in_the_order_of_the_table() {
    // `df.select(pl.exclude("k"))` gives `b`, `a`; `pl.exclude("^(a|k)$")` gives `b`;
    // `pl.exclude("zz", "a")` gives `b`, `k`; `pl.exclude([])` gives all three; `pl.exclude("*")`
    // gives no column.
    let excluded = |first: &[&str], more: &[&str]| {
        let mut given = Arguments::new().with("columns", columns(first));
        if !more.is_empty() {
            given = given.with(
                "more_columns",
                many(more.iter().map(|name| columns(&[name])).collect()),
            );
        }
        names(&selected("polars.exclude", &given, flags()))
    };
    assert_eq!(excluded(&["k"], &[]), ["b", "a"]);
    assert_eq!(excluded(&["^(a|k)$"], &[]), ["b"]);
    assert_eq!(excluded(&["zz"], &["a"]), ["b", "k"]);
    assert_eq!(excluded(&["b", "k"], &[]), ["a"]);
    assert_eq!(excluded(&[], &[]), ["b", "a", "k"]);
    assert!(excluded(&["*"], &[]).is_empty());
}

#[test]
fn exclude_of_a_selection_leaves_out_names_in_the_order_of_the_table() {
    // `df.select(pl.col("k", "b").exclude("zz"))` gives `b`, `k`, in the order of the table, and
    // `pl.col("*").exclude("b")` `a`, `k`.
    let after = |receiver: polars::prelude::Expr, name: &str| {
        let given = Arguments::new().with("columns", columns(&[name]));
        let expr = method("Expr.exclude", receiver, &given).expect("a selection");
        names(&run(flags().lazy().select([expr])))
    };
    assert_eq!(after(cols(["k", "b"]).as_expr(), "zz"), ["b", "k"]);
    assert_eq!(after(col("*"), "b"), ["a", "k"]);
    assert_eq!(after(col("b"), "b"), Vec::<String>::new());
}

#[test]
fn exclude_refuses_an_expression_that_is_no_selection() {
    // Python: `pl.col("a").sum().exclude("a")` raises `InvalidOperationError: expr
    // `col("a").sum()` is not a selector`.
    let given = Arguments::new().with("columns", columns(&["a"]));
    let refused = method("Expr.exclude", col("a").sum(), &given).expect_err("no selection");
    assert!(
        refused.to_string().contains("is not a selector"),
        "{refused}"
    );
}

#[test]
fn a_struct_gives_the_field_at_an_index_counted_from_either_end() {
    // `df.select(pl.col("s").struct[i])` gives `x` at 0 and -2 and `y` at 1 and -1, and
    // `pl.col("t", "s").struct[0]` the columns `z` and `x`, the first field of each.
    let frame = || {
        let structs = |name: &str, fields: Vec<Series>| {
            StructChunked::from_series(name.into(), 3, fields.iter())
                .expect("fields of one length")
                .into_series()
        };
        DataFrame::new(
            3,
            vec![
                structs(
                    "s",
                    vec![
                        Series::new("x".into(), [Some(1_i64), Some(2), None]),
                        Series::new("y".into(), [Some("a"), None, None]),
                    ],
                )
                .into_column(),
                structs("t", vec![Series::new("z".into(), [true, false, true])]).into_column(),
            ],
        )
        .expect("columns of one height")
    };
    let at = |receiver: polars::prelude::Expr, index: i64| {
        let given = Arguments::new().with("item", Argument::Integer(index));
        let expr = method("Expr.struct.__getitem__", receiver, &given).expect("an index");
        run(frame().lazy().select([expr]))
    };
    for (index, field) in [(0, "x"), (-2, "x"), (1, "y"), (-1, "y")] {
        assert_eq!(names(&at(col("s"), index)), [field], "{index}");
    }
    let first = at(cols(["t", "s"]).as_expr(), 0);
    assert_eq!(names(&first), ["z", "x"]);
    assert_eq!(
        column(&first, "x"),
        Series::new("x".into(), [Some(1_i64), Some(2), None])
    );
}

#[test]
fn a_struct_has_no_field_at_an_index_past_either_end() {
    // Python: `ColumnNotFoundError: cannot get the 2-th column when schema has 2 columns`.
    let frame = df!("x" => [1_i64]).expect("a table");
    for index in [1, -2] {
        let given = Arguments::new().with("item", Argument::Integer(index));
        let expr = method(
            "Expr.struct.__getitem__",
            polars::prelude::as_struct(vec![col("x")]),
            &given,
        )
        .expect("an index");
        let refused = frame.clone().lazy().select([expr]).collect();
        let refused = refused.expect_err("past the end").to_string();
        assert!(
            refused.contains("-th column when schema has 1"),
            "{refused}"
        );
    }
}
