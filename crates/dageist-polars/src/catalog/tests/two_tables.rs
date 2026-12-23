//! The steps that take a second table, `merge_sorted` among them, built through the catalogue.
//! The expected values are what Python Polars 2.2.0 gives of the same tables, derived by hand.

use polars::prelude::{DataFrame, IntoLazy, LazyFrame, df};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, columns, integers, many, run, step};

/// The merge of `left` and `right` by the columns `key`, with `maintain_order` as given.
fn merged(
    left: LazyFrame,
    right: LazyFrame,
    key: &[&str],
    maintain_order: Option<bool>,
) -> LazyFrame {
    let mut arguments = Arguments::new().with("other", Argument::Table(right)).with(
        "key",
        many(key.iter().map(|name| columns(&[name])).collect()),
    );
    if let Some(maintain_order) = maintain_order {
        arguments = arguments.with("maintain_order", boolean(maintain_order));
    }
    step("LazyFrame.merge_sorted", left, &arguments).expect("a merge")
}

fn strings(frame: &DataFrame, name: &str) -> Vec<String> {
    frame
        .column(name)
        .expect("a column")
        .str()
        .expect("strings")
        .iter()
        .map(|value| value.expect("no nulls").to_owned())
        .collect()
}

#[test]
fn merge_sorted_takes_the_rows_of_both_tables_in_the_order_of_the_key() {
    // `lf.merge_sorted(other, "k", maintain_order=True)` of
    // k: 1, 3, 5 with v: a, c, e and k: 3, 4 with v: x, y.
    // The rows in ascending order of k, and the row of this table before the row of `other` where
    // k is 3.
    let left = df!("k" => [1_i64, 3, 5], "v" => ["a", "c", "e"])
        .expect("a table")
        .lazy();
    let right = df!("k" => [3_i64, 4], "v" => ["x", "y"])
        .expect("a table")
        .lazy();
    let result = run(merged(left, right, &["k"], Some(true)));
    assert_eq!(
        integers(&result, "k"),
        [Some(1), Some(3), Some(3), Some(4), Some(5)]
    );
    assert_eq!(strings(&result, "v"), ["a", "c", "x", "y", "e"]);
}

#[test]
fn merge_sorted_by_two_keys_orders_by_the_first_and_then_by_the_second() {
    // `lf.merge_sorted(other, ["a", "b"])` of
    // (1, 1), (1, 4), (3, 2) and (1, 2), (2, 1), (3, 1): the pairs in ascending order of a and
    // then of b are (1, 1), (1, 2), (1, 4), (2, 1), (3, 1), (3, 2).
    let left = df!("a" => [1_i64, 1, 3], "b" => [1_i64, 4, 2])
        .expect("a table")
        .lazy();
    let right = df!("a" => [1_i64, 2, 3], "b" => [2_i64, 1, 1])
        .expect("a table")
        .lazy();
    let result = run(merged(left, right, &["a", "b"], None));
    assert_eq!(
        integers(&result, "a"),
        [1, 1, 1, 2, 3, 3].map(Some).to_vec()
    );
    assert_eq!(
        integers(&result, "b"),
        [1, 2, 4, 1, 1, 2].map(Some).to_vec()
    );
}

#[test]
fn merge_sorted_asks_polars_for_the_order_of_equal_keys_only_where_maintain_order_is_true() {
    // Which table's row comes first where the keys are equal is not fixed without
    // `maintain_order=True`, so the plan says what the step asked of Polars: Python's default is
    // `False`.
    let plan = |maintain_order| {
        let table = || df!("k" => [1_i64]).expect("a table").lazy();
        merged(table(), table(), &["k"], maintain_order)
            .describe_plan()
            .expect("a plan")
    };
    assert!(plan(None).contains("MERGE SORTED[maintain_order: false] ON ['k']"));
    assert!(plan(Some(false)).contains("MERGE SORTED[maintain_order: false] ON ['k']"));
    assert!(plan(Some(true)).contains("MERGE SORTED[maintain_order: true] ON ['k']"));
}
