//! `list.eval`, built through the catalogue and executed on a table of four rows. The expected
//! values are written here by hand from what Python Polars 2.2.0 documents of `list.eval`: the
//! body runs on the elements of each sub-list, reads the value of the row of a column, and gives
//! the list of what it gives.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, NamedFrom, Series, col, element, lit};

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
