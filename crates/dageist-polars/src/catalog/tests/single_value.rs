//! `item` and `list.item`, built through the catalogue and run on small tables. The expected
//! values are written here by hand, each as Python Polars 2.2.0 gives it.

use polars::prelude::{DataFrame, Expr, IntoLazy, IntoSeries, ListChunked, NamedFrom, Series, col};

use crate::catalog::Arguments;

use super::build::{boolean, integers, method, no_arguments, run};

fn allowing_empty() -> Arguments {
    Arguments::new().with("allow_empty", boolean(true))
}

/// `item` with `arguments` after the column `x` of a table of the values `values`.
fn item_of(values: &[Option<i64>], arguments: &Arguments) -> Result<Vec<Option<i64>>, String> {
    let frame = DataFrame::new(values.len(), vec![Series::new("x".into(), values).into()])
        .expect("one column");
    let expression = method("Expr.item", col("x"), arguments).expect("the method builds");
    frame_of(&frame, expression).map(|out| integers(&out, "out"))
}

/// The table `frame` selected through `expression`, as the column `out`, or Polars' words.
fn frame_of(frame: &DataFrame, expression: Expr) -> Result<DataFrame, String> {
    crate::startup::ensure();
    frame
        .clone()
        .lazy()
        .select([expression.alias("out")])
        .collect()
        .map_err(|error| error.to_string())
}

fn refused(said: Result<impl std::fmt::Debug, String>, words: &str) {
    let error = said.expect_err("Polars refuses it");
    assert!(error.contains(words), "{error}");
}

/// One value is given as it is, a null among them. Another number of values is refused, and no
/// value too, unless `allow_empty` gives a null for it.
#[test]
fn item_gives_the_one_value_and_allow_empty_a_null_for_none() {
    assert_eq!(item_of(&[Some(5)], &no_arguments()), Ok(vec![Some(5)]));
    assert_eq!(item_of(&[Some(5)], &allowing_empty()), Ok(vec![Some(5)]));
    assert_eq!(item_of(&[None], &no_arguments()), Ok(vec![None]));
    assert_eq!(item_of(&[], &allowing_empty()), Ok(vec![None]));
    refused(
        item_of(&[], &no_arguments()),
        "expected a single value, got none",
    );
    refused(
        item_of(&[Some(5), Some(6)], &no_arguments()),
        "expected a single value, got 2 values",
    );
    refused(
        item_of(&[Some(5), Some(6)], &allowing_empty()),
        "expected no or a single value, got 2 values",
    );
}

/// A column `x` of one sub-list for each of `rows`.
fn lists(rows: &[Option<&[Option<i64>]>]) -> DataFrame {
    let column = ListChunked::from_iter(
        rows.iter()
            .map(|row| row.map(|row| Series::new("".into(), row))),
    )
    .into_series()
    .with_name("x".into());
    DataFrame::new(rows.len(), vec![column.into()]).expect("one column")
}

fn list_item_of(
    rows: &[Option<&[Option<i64>]>],
    arguments: &Arguments,
) -> Result<Vec<Option<i64>>, String> {
    let expression = method("Expr.list.item", col("x"), arguments).expect("the method builds");
    frame_of(&lists(rows), expression).map(|out| integers(&out, "out"))
}

/// Each sub-list gives its one value, and a null sub-list a null. An empty sub-list is refused,
/// unless `allow_empty` gives a null for it, and a sub-list of two values is refused.
#[test]
fn list_item_gives_the_one_value_of_each_sub_list() {
    let ones: &[Option<&[Option<i64>]>] =
        &[Some(&[Some(3)]), None, Some(&[None]), Some(&[Some(4)])];
    assert_eq!(
        list_item_of(ones, &no_arguments()),
        Ok(vec![Some(3), None, None, Some(4)])
    );
    let empty: &[Option<&[Option<i64>]>] = &[Some(&[Some(3)]), Some(&[])];
    refused(
        list_item_of(empty, &no_arguments()),
        "expected a single value, got none",
    );
    assert_eq!(
        list_item_of(empty, &allowing_empty()),
        Ok(vec![Some(3), None])
    );
    refused(
        list_item_of(&[Some(&[Some(3), Some(4)])], &allowing_empty()),
        "expected no or a single value, got 2 values",
    );
}

/// `item` in a group by gives the one value of each group.
#[test]
fn item_gives_the_one_value_of_each_group() {
    let frame = polars::df!("k" => [1_i64, 2], "x" => [5_i64, 6]).expect("a table");
    let expression = method("Expr.item", col("x"), &no_arguments()).expect("the method builds");
    let out = run(frame.lazy().group_by_stable([col("k")]).agg([expression]));
    assert_eq!(integers(&out, "x"), [Some(5), Some(6)]);
}
