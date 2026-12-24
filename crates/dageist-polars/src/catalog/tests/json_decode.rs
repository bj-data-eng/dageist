//! `str.json_decode`, built through the catalogue and run on small columns of strings. The
//! expected values are what Python Polars 2.2.0 gives of the same strings, derived by hand: each
//! string is one JSON value, which is read as the dtype given.

use polars::prelude::{AnyValue, DataType, IntoLazy, Series, TimeUnit, col, df};

use crate::catalog::{Argument, Arguments, BuildError};

use super::build::{method, run, schema};

const ENTRY: &str = "Expr.str.json_decode";

/// The column `t` of the values of `strings` decoded as `dtype`, as the column `out`.
fn decoded(strings: [Option<&str>; 3], dtype: DataType) -> (DataType, Series) {
    let arguments = Arguments::new().with("dtype", Argument::Dtype(dtype));
    let expr = method(ENTRY, col("t"), &arguments).expect("a method");
    let frame = df!("t" => strings)
        .expect("a table")
        .lazy()
        .select([expr.alias("out")]);
    let planned = schema(frame.clone());
    let planned = planned.get("out").expect("one column").clone();
    let out = run(frame)
        .column("out")
        .expect("the column")
        .as_materialized_series()
        .clone();
    (planned, out)
}

fn values(series: &Series) -> Vec<AnyValue<'_>> {
    series.iter().collect()
}

#[test]
fn json_decode_reads_each_string_as_one_value_of_the_dtype_and_keeps_a_null() {
    let (dtype, out) = decoded([Some("1"), None, Some("-3")], DataType::Int64);
    assert_eq!(dtype, DataType::Int64);
    assert_eq!(out.dtype(), &DataType::Int64);
    assert_eq!(
        values(&out),
        [AnyValue::Int64(1), AnyValue::Null, AnyValue::Int64(-3)]
    );
}

#[test]
fn json_decode_reads_the_value_as_the_dtype_given() {
    // A float to an integer dtype is truncated, as `1.5` gives 1, and a string of a date is one.
    let (_, truncated) = decoded([Some("1.5"), Some("2"), Some("null")], DataType::Int32);
    assert_eq!(
        values(&truncated),
        [AnyValue::Int32(1), AnyValue::Int32(2), AnyValue::Null]
    );
    let (_, floats) = decoded([Some("1.5"), Some("2"), None], DataType::Float64);
    assert_eq!(
        values(&floats),
        [
            AnyValue::Float64(1.5),
            AnyValue::Float64(2.0),
            AnyValue::Null
        ]
    );
    let (dtype, strings) = decoded([Some(r#""a""#), Some(r#""""#), None], DataType::String);
    assert_eq!(dtype, DataType::String);
    assert_eq!(
        values(&strings),
        [AnyValue::String("a"), AnyValue::String(""), AnyValue::Null]
    );
    let (dtype, dates) = decoded(
        [Some(r#""1970-01-02""#), None, Some(r#""1970-01-01""#)],
        DataType::Date,
    );
    assert_eq!(dtype, DataType::Date);
    assert_eq!(
        values(&dates),
        [AnyValue::Date(1), AnyValue::Null, AnyValue::Date(0)]
    );
    let unit = TimeUnit::Milliseconds;
    let (dtype, moments) = decoded(
        [Some(r#""1970-01-01T00:00:01""#), None, None],
        DataType::Datetime(unit, None),
    );
    assert_eq!(dtype, DataType::Datetime(unit, None));
    assert_eq!(
        moments.get(0).expect("a row"),
        AnyValue::Datetime(1000, unit, None)
    );
}

#[test]
fn json_decode_reads_an_array_as_a_list_of_the_inner_dtype() {
    let list = DataType::List(Box::new(DataType::Int64));
    let (dtype, out) = decoded([Some("[1, 2]"), Some("[]"), None], list.clone());
    assert_eq!(dtype, list);
    let lists: Vec<Option<Series>> = (0..out.len())
        .map(|row| match out.get(row).expect("a row") {
            AnyValue::List(list) => Some(list),
            _ => None,
        })
        .collect();
    let held = |list: &Option<Series>| list.as_ref().map(|list| values(list).len());
    assert_eq!(
        lists.iter().map(held).collect::<Vec<_>>(),
        [Some(2), Some(0), None]
    );
    let first = lists[0].as_ref().expect("a list");
    assert_eq!(values(first), [AnyValue::Int64(1), AnyValue::Int64(2)]);
}

#[test]
fn json_decode_without_a_dtype_names_the_parameter_that_is_missing() {
    let refused = method(ENTRY, col("t"), &Arguments::new()).map(drop);
    assert!(
        matches!(&refused, Err(BuildError::Missing { parameter }) if parameter == "dtype"),
        "{refused:?}"
    );
}
