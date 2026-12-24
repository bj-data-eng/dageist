//! The steps that take a second table but `join`: `join_where`, `merge_sorted` and `update`, built
//! through the catalogue. The expected values are what Python Polars 2.2.0 gives of the same
//! tables, derived by hand.

use polars::prelude::{
    DataFrame, DataType, DslPlan, IntoLazy, LazyFrame, MaintainOrderJoin, col, df, lit,
};

use crate::catalog::{Argument, Arguments};

use super::build::{
    boolean, choice, columns, expression_arg, integers, many, names, run, schema, step, string,
};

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

/// The update of `left` by `other` with the key arguments `keys`, the names of each parameter.
fn updated(
    left: LazyFrame,
    other: LazyFrame,
    keys: &[(&'static str, &[&str])],
    options: &[(&'static str, Argument)],
) -> LazyFrame {
    let mut arguments = Arguments::new().with("other", Argument::Table(other));
    for (parameter, names) in keys {
        arguments = arguments.with(
            parameter,
            many(names.iter().map(|name| columns(&[name])).collect()),
        );
    }
    for (parameter, argument) in options {
        arguments = arguments.with(parameter, argument.clone());
    }
    step("LazyFrame.update", left, &arguments).expect("an update")
}

/// The rows of `k` 1, 2, 3 that an update changes: `v` to take the values of `other` and `w`,
/// which `other` does not hold.
fn updatable() -> LazyFrame {
    df!(
        "k" => [1_i64, 2, 3],
        "v" => [10_i64, 20, 30],
        "w" => ["a", "b", "c"],
    )
    .expect("a table")
    .lazy()
}

/// The rows of `k` 3, 1 and 4, with a null for `v` where `k` is 3, and a column the table does
/// not have.
fn newer() -> LazyFrame {
    df!(
        "k" => [3_i64, 1, 4],
        "v" => [None, Some(100_i64), Some(400)],
        "x" => [1_i64, 2, 3],
    )
    .expect("a table")
    .lazy()
}

fn column_names(frame: &DataFrame) -> Vec<String> {
    frame
        .columns()
        .iter()
        .map(|column| column.name().to_string())
        .collect()
}

fn optional_strings(frame: &DataFrame, name: &str) -> Vec<Option<String>> {
    frame
        .column(name)
        .expect("a column")
        .str()
        .expect("strings")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

#[test]
fn update_takes_the_values_of_other_for_the_rows_its_keys_match() {
    // `lf.update(other, on="k")`: the columns of `lf` alone, its rows in its order. The row of
    // `k` 1 takes 100, the one of `k` 3 keeps 30, since `other` holds a null there, and the one
    // of `k` 2 matches no row. Then with `include_nulls=True` the null of `other` is taken.
    let result = run(updated(updatable(), newer(), &[("on", &["k"])], &[]));
    assert_eq!(column_names(&result), ["k", "v", "w"]);
    assert_eq!(integers(&result, "k"), [1, 2, 3].map(Some).to_vec());
    assert_eq!(integers(&result, "v"), [100, 20, 30].map(Some).to_vec());
    assert_eq!(
        optional_strings(&result, "w"),
        [Some("a"), Some("b"), Some("c")].map(|value| value.map(str::to_owned))
    );
    let nulls = run(updated(
        updatable(),
        newer(),
        &[("on", &["k"])],
        &[("include_nulls", boolean(true))],
    ));
    assert_eq!(integers(&nulls, "v"), [Some(100), Some(20), None]);
}

#[test]
fn update_keeps_the_rows_that_how_says() {
    // `lf.update(other, on="k", how=how)`: `inner` keeps the rows of `k` 1 and 3, in the order of
    // `lf`, and `full` adds the row of `k` 4 of `other`, whose `w` is null.
    let with = |how| {
        run(updated(
            updatable(),
            newer(),
            &[("on", &["k"])],
            &[("how", choice(how))],
        ))
    };
    let left = with("left");
    assert_eq!(integers(&left, "k"), [1, 2, 3].map(Some).to_vec());
    let inner = with("inner");
    assert_eq!(integers(&inner, "k"), [1, 3].map(Some).to_vec());
    assert_eq!(integers(&inner, "v"), [100, 30].map(Some).to_vec());
    let full = with("full");
    assert_eq!(integers(&full, "k"), [1, 2, 3, 4].map(Some).to_vec());
    assert_eq!(integers(&full, "v"), [100, 20, 30, 400].map(Some).to_vec());
    assert_eq!(
        optional_strings(&full, "w"),
        [Some("a"), Some("b"), Some("c"), None].map(|value| value.map(str::to_owned))
    );
}

#[test]
fn update_matches_the_rows_of_keys_of_two_names_and_a_null_key_matches_none() {
    // `lf.update(other, left_on="k", right_on="j")` of `k` 1, null, 3 and `j` 3, null: the row of
    // `k` 3 takes the value of `j` 3, and the row of the null key none.
    let left = df!("k" => [Some(1_i64), None, Some(3)], "v" => [10_i64, 20, 30])
        .expect("a table")
        .lazy();
    let other = df!("j" => [Some(3_i64), None], "v" => [300_i64, 200])
        .expect("a table")
        .lazy();
    let result = run(updated(
        left,
        other,
        &[("left_on", &["k"]), ("right_on", &["j"])],
        &[],
    ));
    assert_eq!(column_names(&result), ["k", "v"]);
    assert_eq!(integers(&result, "k"), [Some(1), None, Some(3)]);
    assert_eq!(integers(&result, "v"), [10, 20, 300].map(Some).to_vec());
}

#[test]
fn update_of_no_key_matches_the_rows_by_row_index() {
    // `lf.update(other)` of an `other` of two rows, the first of whose `v` is null: the rows of
    // the same index are matched, the third has none, and the column of the row index is dropped.
    // `how="inner"` keeps the two matched rows.
    let other = || df!("v" => [None, Some(200_i64)]).expect("a table").lazy();
    let result = run(updated(updatable(), other(), &[], &[]));
    assert_eq!(column_names(&result), ["k", "v", "w"]);
    assert_eq!(integers(&result, "v"), [10, 200, 30].map(Some).to_vec());
    let inner = run(updated(
        updatable(),
        other(),
        &[],
        &[("how", choice("inner"))],
    ));
    assert_eq!(integers(&inner, "v"), [10, 200].map(Some).to_vec());
}

#[test]
fn update_of_a_column_of_both_tables_takes_the_supertype_of_its_dtypes() {
    // `v` of `Int8` updated by a `v` of `Int64` gives `Int64`, and so does the reverse; `k`, the
    // key, keeps its dtype under `left`.
    let left = df!("k" => [1_i64], "v" => [1_i8]).expect("a table").lazy();
    let other = df!("k" => [1_i64], "v" => [1000_i64])
        .expect("a table")
        .lazy();
    let schema = schema(updated(left, other, &[("on", &["k"])], &[]));
    assert_eq!(schema.get("k"), Some(&DataType::Int64));
    assert_eq!(schema.get("v"), Some(&DataType::Int64));
}

#[test]
fn update_by_an_other_of_keys_alone_gives_the_table_back_also_for_inner() {
    // Python returns `lf` before it joins where `how` is not `full` and `other` has exactly as
    // many columns as right keys are written, so `how="inner"` keeps every row of `lf`, against
    // what it says of `inner`. With `how="full"` the two are joined, which adds the row of `k` 4.
    let keys = || df!("k" => [3_i64, 4]).expect("a table").lazy();
    for how in ["left", "inner"] {
        let result = run(updated(
            updatable(),
            keys(),
            &[("on", &["k"])],
            &[("how", choice(how))],
        ));
        assert_eq!(
            integers(&result, "k"),
            [1, 2, 3].map(Some).to_vec(),
            "{how}"
        );
        assert_eq!(
            integers(&result, "v"),
            [10, 20, 30].map(Some).to_vec(),
            "{how}"
        );
    }
    let full = run(updated(
        updatable(),
        keys(),
        &[("on", &["k"])],
        &[("how", choice("full"))],
    ));
    assert_eq!(integers(&full, "k"), [1, 2, 3, 4].map(Some).to_vec());
}

/// The `maintain_order` of the join of `plan`, which the selections and the new columns of an
/// update stand on.
fn maintain_order_of(plan: &DslPlan) -> Option<MaintainOrderJoin> {
    match plan {
        DslPlan::Join { options, .. } => Some(options.args.maintain_order),
        DslPlan::Select { input, .. } | DslPlan::HStack { input, .. } => maintain_order_of(input),
        _ => None,
    }
}

#[test]
fn update_asks_polars_for_the_order_of_rows_that_maintain_order_names() {
    // Python gives `maintain_order` to the join as it is, `left` where it is not given. Where each
    // row matches at most one, `left` and `left_right` give the same rows, as `right` and
    // `right_left` do, so the plan says which the step asked Polars for.
    for (word, order) in [
        (None, MaintainOrderJoin::Left),
        (Some("none"), MaintainOrderJoin::None),
        (Some("left"), MaintainOrderJoin::Left),
        (Some("right"), MaintainOrderJoin::Right),
        (Some("left_right"), MaintainOrderJoin::LeftRight),
        (Some("right_left"), MaintainOrderJoin::RightLeft),
    ] {
        let options: Vec<(&'static str, Argument)> = word
            .into_iter()
            .map(|word| ("maintain_order", choice(word)))
            .collect();
        let plan = updated(updatable(), newer(), &[("on", &["k"])], &options).logical_plan;
        assert_eq!(maintain_order_of(&plan), Some(order), "{word:?}");
    }
    // The rows of `other` in its order: `k` 3 and then 1 where `inner` keeps the matched rows.
    let right = run(updated(
        updatable(),
        newer(),
        &[("on", &["k"])],
        &[
            ("how", choice("inner")),
            ("maintain_order", choice("right")),
        ],
    ));
    assert_eq!(integers(&right, "k"), [3, 1].map(Some).to_vec());
}

#[test]
fn update_refuses_on_beside_a_key_of_one_table_and_a_key_its_table_lacks() {
    let refused = |keys: &[(&'static str, &[&str])]| {
        let mut arguments = Arguments::new().with("other", Argument::Table(newer()));
        for (parameter, names) in keys {
            arguments = arguments.with(
                parameter,
                many(names.iter().map(|name| columns(&[name])).collect()),
            );
        }
        step("LazyFrame.update", updatable(), &arguments)
            .map(drop)
            .expect_err("refused")
            .to_string()
    };
    assert!(refused(&[("on", &["k"]), ("left_on", &["k"])]).contains("cannot use 'on'"));
    assert!(refused(&[("left_on", &["k"])]).contains("missing join columns for right frame"));
    assert!(refused(&[("right_on", &["k"])]).contains("missing join columns for left frame"));
    assert!(refused(&[("on", &["zz"])]).contains("left join column 'zz' not found"));
    assert!(
        refused(&[("left_on", &["k"]), ("right_on", &["zz"])])
            .contains("right join column 'zz' not found")
    );
}

/// The row of a `join_where` of [`first_and_second`]: `k` and `v` of the first table, then `k` and
/// `w` of the second.
type JoinedRow = (Option<i64>, Option<String>, Option<i64>, Option<i64>);

/// The two tables of the `join_where` tests.
fn first_and_second() -> (LazyFrame, LazyFrame) {
    let first = df!("k" => [1_i64, 2, 5], "v" => ["a", "b", "c"])
        .expect("a table")
        .lazy();
    let second = df!("k" => [2_i64, 3, 0], "w" => [10_i64, 20, 30])
        .expect("a table")
        .lazy();
    (first, second)
}

/// The rows of a `join_where` of the two tables with `predicates` and `how` and `suffix` as given,
/// in order, as Polars keeps no order of its own.
fn joined_where(
    predicates: Vec<Argument>,
    how: Option<&str>,
    suffix: Option<&str>,
) -> (Vec<String>, Vec<JoinedRow>) {
    let (first, second) = first_and_second();
    let mut arguments = Arguments::new()
        .with("other", Argument::Table(second))
        .with("predicates", many(predicates));
    if let Some(how) = how {
        arguments = arguments.with("how", choice(how));
    }
    if let Some(suffix) = suffix {
        arguments = arguments.with("suffix", string(suffix));
    }
    let joined = step("LazyFrame.join_where", first, &arguments).expect("a join_where");
    let names = names(joined.clone());
    let frame = run(joined);
    let second_key = frame
        .column(&names[2])
        .expect("a column")
        .i64()
        .expect("integers")
        .iter()
        .collect::<Vec<_>>();
    let values = frame
        .column("v")
        .expect("a column")
        .str()
        .expect("strings")
        .iter()
        .map(|value| value.map(ToOwned::to_owned))
        .collect::<Vec<_>>();
    let firsts = integers(&frame, "k");
    let weights = integers(&frame, "w");
    let mut rows: Vec<JoinedRow> = (0..frame.height())
        .map(|at| (firsts[at], values[at].clone(), second_key[at], weights[at]))
        .collect();
    rows.sort();
    (names, rows)
}

/// `k` of the first table is less than the `k` of the second one, named `second`.
fn k_below(second: &str) -> Argument {
    expression_arg(col("k").lt(col(second)))
}

/// A row of values in both tables.
fn matched(k: i64, v: &str, second: i64, w: i64) -> JoinedRow {
    (Some(k), Some(v.to_owned()), Some(second), Some(w))
}

#[test]
fn join_where_keeps_the_pairs_of_rows_and_the_rows_without_a_match_that_how_says() {
    // `lf.join_where(other, pl.col("k") < pl.col("k_right"), how=how)` of
    // k: 1, 2, 5 with v: a, b, c and k: 2, 3, 0 with w: 10, 20, 30. The pairs in which k is below
    // k_right are (1, 2), (1, 3) and (2, 3); the row of 5 has no match in the first table, and the
    // row of 0 none in the second.
    let pairs = [
        matched(1, "a", 2, 10),
        matched(1, "a", 3, 20),
        matched(2, "b", 3, 20),
    ];
    let first_alone = (Some(5), Some("c".to_owned()), None, None);
    let second_alone = (None, None, Some(0), Some(30));
    let kept = |how| joined_where(vec![k_below("k_right")], how, None).1;
    let sorted = |mut rows: Vec<JoinedRow>| {
        rows.sort();
        rows
    };
    assert_eq!(kept(None), pairs);
    assert_eq!(kept(Some("inner")), pairs);
    assert_eq!(
        kept(Some("left")),
        sorted([pairs.to_vec(), vec![first_alone.clone()]].concat())
    );
    assert_eq!(
        kept(Some("right")),
        sorted([pairs.to_vec(), vec![second_alone.clone()]].concat())
    );
    assert_eq!(
        kept(Some("full")),
        sorted([pairs.to_vec(), vec![first_alone, second_alone]].concat())
    );
}

#[test]
fn join_where_keeps_the_pairs_that_every_predicate_is_true_of() {
    // Of the pairs with k below k_right, those with w above 10.
    let above = expression_arg(col("w").gt(lit(10_i64)));
    assert_eq!(
        joined_where(vec![k_below("k_right"), above], None, None).1,
        [matched(1, "a", 3, 20), matched(2, "b", 3, 20)]
    );
}

#[test]
fn join_where_names_a_column_of_the_second_table_with_the_suffix_it_is_given() {
    // The columns of `lf.join_where(other, pl.col("k") < pl.col("k_x"), suffix="_x")`, and with the
    // suffix `_right` where none is given: only `k` is in both tables.
    assert_eq!(
        joined_where(vec![k_below("k_right")], None, None).0,
        ["k", "v", "k_right", "w"]
    );
    let (columns, rows) = joined_where(vec![k_below("k_x")], None, Some("_x"));
    assert_eq!(columns, ["k", "v", "k_x", "w"]);
    assert_eq!(rows.len(), 3);
}
