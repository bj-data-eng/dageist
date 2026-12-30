//! `list.eval`, `list.agg` and `list.filter`, built through the catalogue and executed on a table
//! of four rows. The expected
//! values are written here by hand from what Python Polars 2.2.0 documents of `list.eval`: the
//! body runs on the elements of each sub-list, reads the value of the row of a column, and gives
//! the list of what it gives.

use polars::prelude::{
    AnyValue, DataFrame, DataType, Expr, IntoLazy, NULL, NamedFrom, Series, SortOptions, col,
    element, lit,
};

use crate::catalog::Arguments;

use super::build::{boolean, expression_arg, method, run};

/// Four rows of `l`, a list of `Int64`, and `n`, an `Int64`: two elements, one element, an empty
/// list and a null list.
fn table() -> DataFrame {
    let lists: Vec<Option<Series>> = vec![
        Some(Series::new("".into(), [1_i64, 2])),
        Some(Series::new("".into(), [3_i64])),
        Some(Series::new_empty("".into(), &DataType::Int64)),
        None,
    ];
    let l = Series::new("l".into(), lists);
    let n = Series::new("n".into(), [10_i64, 20, 30, 40]);
    DataFrame::new(4, vec![l.into(), n.into()]).unwrap()
}

/// The values of each row of what `list.eval` gives of `body` after the column `l`, a null list as
/// none.
fn evaluated(body: Expr, parallel: bool) -> Vec<Option<Vec<Option<i64>>>> {
    let arguments = Arguments::new()
        .with("expr", expression_arg(body))
        .with("parallel", boolean(parallel));
    let built = method("Expr.list.eval", col("l"), &arguments).unwrap();
    let frame = run(table().lazy().select([built.alias("out")]));
    let lists = frame.column("out").unwrap().list().unwrap();
    (0..lists.len())
        .map(|row| {
            lists.get_as_series(row).map(|values| {
                values
                    .cast(&DataType::Int64)
                    .unwrap()
                    .i64()
                    .unwrap()
                    .iter()
                    .collect()
            })
        })
        .collect()
}

fn lists(rows: &[Option<&[i64]>]) -> Vec<Option<Vec<Option<i64>>>> {
    rows.iter()
        .map(|row| row.map(|values| values.iter().map(|value| Some(*value)).collect()))
        .collect()
}

#[test]
fn a_body_reads_the_elements_of_each_sub_list_and_the_value_of_the_row_of_a_column() {
    assert_eq!(
        evaluated(element() + col("n"), false),
        lists(&[Some(&[11, 12]), Some(&[23]), Some(&[]), None])
    );
}

#[test]
fn a_body_that_aggregates_gives_a_list_of_one_value() {
    // `list.eval` gives the list of what the body gives, where `list.agg` would give the value
    // alone. The sum of no element is 0.
    assert_eq!(
        evaluated(element().sum(), false),
        lists(&[Some(&[3]), Some(&[3]), Some(&[0]), None])
    );
}

#[test]
fn a_body_of_a_literal_gives_it_once_for_each_element_and_parallel_changes_nothing() {
    // Python Polars 2.2.0 gives [[7, 7], [7], [], None] of `list.eval(pl.lit(7))` on these
    // rows: the literal is broadcast to the elements of each sub-list.
    for parallel in [false, true] {
        assert_eq!(
            evaluated(lit(7_i64), parallel),
            lists(&[Some(&[7, 7]), Some(&[7]), Some(&[]), None])
        );
    }
}

/// What `method` gives of the argument `value` for `parameter` after the column `l`.
fn called(id: &str, parameter: &'static str, value: Expr) -> (DataType, Vec<String>) {
    let arguments = Arguments::new().with(parameter, expression_arg(value));
    let built = method(id, col("l"), &arguments).unwrap();
    let frame = run(table().lazy().select([built.alias("out")]));
    let given = frame
        .column("out")
        .unwrap()
        .as_materialized_series()
        .clone();
    let rows = (0..given.len())
        .map(|row| match given.get(row).unwrap() {
            AnyValue::List(values) => format!(
                "[{}]",
                values
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            value => value.to_string(),
        })
        .collect();
    (given.dtype().clone(), rows)
}

fn written(rows: [&str; 4]) -> Vec<String> {
    rows.map(str::to_owned).to_vec()
}

fn listed() -> DataType {
    DataType::List(Box::new(DataType::Int64))
}

#[test]
fn list_agg_gives_the_value_of_a_scalar_body_and_otherwise_a_list_of_it() {
    // Python Polars 2.2.0 gives these of `col("l").list.agg(..)` on these rows: the sum of each
    // sub-list, of none 0, an element and the value of the row of the column, and each sub-list
    // sorted. A scalar gives no list.
    let cases = [
        (element().sum(), DataType::Int64, ["3", "3", "0", "null"]),
        (
            element() + col("n"),
            listed(),
            ["[11, 12]", "[23]", "[]", "null"],
        ),
        (
            element().sum() + col("n"),
            DataType::Int64,
            ["13", "23", "30", "null"],
        ),
        (
            element().sort(SortOptions::default().with_order_descending(true)),
            listed(),
            ["[2, 1]", "[3]", "[]", "null"],
        ),
    ];
    for (body, dtype, rows) in cases {
        assert_eq!(
            called("Expr.list.agg", "expr", body.clone()),
            (dtype, written(rows)),
            "{body:?}"
        );
    }
}

#[test]
fn list_filter_keeps_the_elements_for_which_the_predicate_is_true() {
    // Python Polars 2.2.0 gives these of `col("l").list.filter(..)` on these rows. A scalar
    // predicate keeps all or none of a sub-list, and a null keeps nothing.
    let cases = [
        (element().gt(lit(1_i64)), ["[2]", "[3]", "[]", "null"]),
        (
            (element() + col("n")).gt(lit(11_i64)),
            ["[2]", "[3]", "[]", "null"],
        ),
        (
            element().sum().gt(lit(2_i64)),
            ["[1, 2]", "[3]", "[]", "null"],
        ),
        (element().gt(lit(NULL)), ["[]", "[]", "[]", "null"]),
    ];
    for (predicate, rows) in cases {
        assert_eq!(
            called("Expr.list.filter", "predicate", predicate.clone()),
            (listed(), written(rows)),
            "{predicate:?}"
        );
    }
}
