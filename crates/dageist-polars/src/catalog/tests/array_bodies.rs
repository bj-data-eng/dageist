//! `arr.eval` and `arr.agg`, built through the catalogue and executed on a table of four rows of
//! `v`, an `Array` of `Int64` of width 2, with a null array, and of `n`, an `Int64`. The expected
//! values are those that Python Polars 2.2.0 gives of the same expressions on these rows, in the
//! in-memory and the streaming engine. They are also what its documentation of both methods says:
//! the body runs on the elements of each sub-array, and a column gives the value of the row.

use polars::prelude::{
    AnyValue, DataFrame, DataType, Expr, IntoLazy, NamedFrom, RankMethod, RankOptions, Series, col,
    element,
};

use crate::catalog::Arguments;

use super::build::{boolean, expression_arg, method, run};

/// The arrays `[1, 2]`, `[3, 3]`, null and `[5, 4]`, and `n` of 10, 20, 30 and 40.
fn table() -> DataFrame {
    let arrays: Vec<Option<Series>> = vec![
        Some(Series::new("".into(), [1_i64, 2])),
        Some(Series::new("".into(), [3_i64, 3])),
        None,
        Some(Series::new("".into(), [5_i64, 4])),
    ];
    let v = Series::new("v".into(), arrays)
        .cast(&DataType::Array(Box::new(DataType::Int64), 2))
        .unwrap();
    let n = Series::new("n".into(), [10_i64, 20, 30, 40]);
    DataFrame::new(4, vec![v.into(), n.into()]).unwrap()
}

/// The dtype and the value of each row, as Polars writes it, of what the method `id` given `body`,
/// and `as_list` where it is given one, gives after the column `v`.
fn called(id: &str, body: Expr, as_list: Option<bool>) -> (DataType, Vec<String>) {
    let mut arguments = Arguments::new().with("expr", expression_arg(body));
    if let Some(as_list) = as_list {
        arguments = arguments.with("as_list", boolean(as_list));
    }
    let built = method(id, col("v"), &arguments).unwrap();
    let frame = run(table().lazy().select([built.alias("out")]));
    let given = frame
        .column("out")
        .unwrap()
        .as_materialized_series()
        .clone();
    let written = |values: &Series| {
        let values: Vec<String> = values.iter().map(|value| value.to_string()).collect();
        format!("[{}]", values.join(", "))
    };
    let rows = (0..given.len())
        .map(|row| match given.get(row).unwrap() {
            AnyValue::List(values) => written(&values),
            AnyValue::Array(values, _) => written(&values),
            value => value.to_string(),
        })
        .collect();
    (given.dtype().clone(), rows)
}

fn written(rows: [&str; 4]) -> Vec<String> {
    rows.map(str::to_owned).to_vec()
}

fn array(inner: DataType) -> DataType {
    DataType::Array(Box::new(inner), 2)
}

fn list(inner: DataType) -> DataType {
    DataType::List(Box::new(inner))
}

#[test]
fn arr_eval_gives_an_array_of_what_its_body_gives_of_each_element() {
    let ranked = element().rank(
        RankOptions {
            method: RankMethod::Average,
            descending: false,
        },
        None,
    );
    let cases = [
        (
            element() + col("n"),
            array(DataType::Int64),
            ["[11, 12]", "[23, 23]", "null", "[45, 44]"],
        ),
        (
            ranked,
            array(DataType::Float64),
            ["[1.0, 2.0]", "[1.5, 1.5]", "null", "[2.0, 1.0]"],
        ),
    ];
    for (body, dtype, rows) in cases {
        let given = called("Expr.arr.eval", body, None);
        assert_eq!(given, (dtype, written(rows)));
    }
}

/// `as_list` changes the dtype of the same values, and takes a body that gives another number of
/// them.
#[test]
fn arr_eval_with_as_list_gives_a_list() {
    let summed = ["[1, 3]", "[3, 6]", "null", "[5, 9]"];
    let running = element().cum_sum(false);
    for (as_list, dtype) in [
        (false, array(DataType::Int64)),
        (true, list(DataType::Int64)),
    ] {
        let given = called("Expr.arr.eval", running.clone(), Some(as_list));
        assert_eq!(given, (dtype, written(summed)));
    }
    let cases = [
        (element().sum(), ["[3]", "[6]", "null", "[9]"]),
        (element().head(Some(1)), ["[1]", "[3]", "null", "[5]"]),
    ];
    for (body, rows) in cases {
        let given = called("Expr.arr.eval", body, Some(true));
        assert_eq!(given, (list(DataType::Int64), written(rows)));
    }
}

#[test]
fn arr_agg_gives_the_value_of_a_scalar_body_and_otherwise_a_list_of_it() {
    let cases = [
        (element().sum(), DataType::Int64, ["3", "6", "null", "9"]),
        (element().first(), DataType::Int64, ["1", "3", "null", "5"]),
        // A column is the value of the row, and a null array gives null.
        (col("n"), DataType::Int64, ["10", "20", "null", "40"]),
        (
            element().sort(Default::default()),
            list(DataType::Int64),
            ["[1, 2]", "[3, 3]", "null", "[4, 5]"],
        ),
    ];
    for (body, dtype, rows) in cases {
        let given = called("Expr.arr.agg", body, None);
        assert_eq!(given, (dtype, written(rows)));
    }
}
