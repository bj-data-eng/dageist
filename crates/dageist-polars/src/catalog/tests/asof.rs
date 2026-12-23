//! `join_asof`, built through the catalogue. The expected values are what Python Polars 2.2.0
//! gives of the same tables, derived by hand.

use polars::prelude::{
    DataFrame, DataType, DslPlan, Engine, IntoLazy, LazyFrame, TimeUnit, col, df, lit,
};

use crate::catalog::{Argument, Arguments};

use super::build::{
    boolean, choice, columns, expression_arg, integers, many, names, run, step, string,
};

fn table(frame: polars::prelude::PolarsResult<DataFrame>) -> LazyFrame {
    frame.expect("a table").lazy()
}

/// The arguments of an asof join with `other`, on the key `k` of both tables, with `given`.
fn on_k(other: LazyFrame, given: &[(&'static str, Argument)]) -> Arguments {
    let mut arguments = Arguments::new()
        .with("other", Argument::Table(other))
        .with("on", expression_arg(col("k")));
    for (parameter, argument) in given {
        arguments = arguments.with(parameter, argument.clone());
    }
    arguments
}

fn joined(left: LazyFrame, other: LazyFrame, given: &[(&'static str, Argument)]) -> LazyFrame {
    step("LazyFrame.join_asof", left, &on_k(other, given)).expect("an asof join")
}

fn refused(left: LazyFrame, arguments: Arguments) -> String {
    step("LazyFrame.join_asof", left, &arguments)
        .map(drop)
        .expect_err("refused")
        .to_string()
}

fn values(frame: LazyFrame, name: &str) -> Vec<Option<i64>> {
    integers(&run(frame), name)
}

fn several(values: &[&str]) -> Argument {
    many(values.iter().map(|name| columns(&[name])).collect())
}

/// The keys 1, 4 and 7, and the keys 2, 3 and 6 of a second table with the values 20, 30 and 60.
fn keys() -> (LazyFrame, LazyFrame) {
    (
        table(df!("k" => [1_i64, 4, 7])),
        table(df!("k" => [2_i64, 3, 6], "v" => [20_i64, 30, 60])),
    )
}

#[test]
fn join_asof_matches_the_key_of_other_that_its_strategy_says() {
    // `backward`: the last key of `other` not above the key, none for 1, 3 for 4 and 6 for 7.
    // `forward`: the first one not below, 2 for 1, 6 for 4 and none for 7.
    // `nearest`: 2 for 1, 3 for 4, which is 1 from it where 6 is 2 from it, and 6 for 7.
    let (left, right) = keys();
    for (strategy, expected) in [
        (None, [None, Some(30), Some(60)]),
        (Some("backward"), [None, Some(30), Some(60)]),
        (Some("forward"), [Some(20), Some(60), None]),
        (Some("nearest"), [Some(20), Some(30), Some(60)]),
    ] {
        let given: Vec<(&str, Argument)> = strategy
            .map(|word| ("strategy", choice(word)))
            .into_iter()
            .collect();
        let result = joined(left.clone(), right.clone(), &given);
        assert_eq!(values(result, "v"), expected, "{strategy:?}");
    }
}

#[test]
fn join_asof_matches_equal_keys_only_where_allow_exact_matches_is_true() {
    // Of the keys 2 and 4 beside 2 and 3: with equal keys 2 and 3, and without them none for the
    // key 2, which no key of `other` is below, and 3 for 4.
    let left = table(df!("k" => [2_i64, 4]));
    let right = table(df!("k" => [2_i64, 3], "v" => [20_i64, 30]));
    let exact = joined(left.clone(), right.clone(), &[]);
    assert_eq!(values(exact, "v"), [Some(20), Some(30)]);
    let strict = joined(left, right, &[("allow_exact_matches", boolean(false))]);
    assert_eq!(values(strict, "v"), [None, Some(30)]);
}

#[test]
fn join_asof_keeps_the_key_of_other_where_coalesce_is_false_or_a_key_is_an_expression() {
    // The key of `other` is dropped where both keys are columns of one name, and kept under the
    // suffix where `coalesce` is false or a key is an expression.
    let left = || table(df!("k" => [2_i64, 4]));
    let right = || table(df!("k" => [2_i64, 3], "v" => [20_i64, 30]));
    assert_eq!(names(joined(left(), right(), &[])), ["k", "v"]);
    let kept = joined(left(), right(), &[("coalesce", boolean(false))]);
    assert_eq!(names(kept.clone()), ["k", "k_right", "v"]);
    assert_eq!(values(kept, "k_right"), [Some(2), Some(3)]);
    let expression = Arguments::new()
        .with("other", Argument::Table(right()))
        .with("on", expression_arg(col("k") * lit(1_i64)));
    let joined = step("LazyFrame.join_asof", left(), &expression).expect("an asof join");
    assert_eq!(names(joined), ["k", "k_right", "v"]);
}

#[test]
fn join_asof_takes_a_key_of_each_table_in_left_on_and_right_on() {
    // `lf.join_asof(other, left_on="a", right_on="b")` keeps both keys, which have two names.
    let left = table(df!("a" => [4_i64]));
    let right = table(df!("b" => [3_i64], "v" => [30_i64]));
    let arguments = Arguments::new()
        .with("other", Argument::Table(right))
        .with("left_on", expression_arg(col("a")))
        .with("right_on", expression_arg(col("b")));
    let result = run(step("LazyFrame.join_asof", left, &arguments).expect("an asof join"));
    assert_eq!(integers(&result, "b"), [Some(3)]);
    assert_eq!(integers(&result, "v"), [Some(30)]);
}

#[test]
fn join_asof_names_a_column_both_tables_hold_with_the_suffix() {
    let table_of = || table(df!("k" => [1_i64], "w" => [1_i64]));
    assert_eq!(
        names(joined(table_of(), table_of(), &[])),
        ["k", "w", "w_right"]
    );
    let suffixed = joined(table_of(), table_of(), &[("suffix", string("_x"))]);
    assert_eq!(names(suffixed), ["k", "w", "w_x"]);
}

#[test]
fn join_asof_matches_within_the_rows_of_the_same_by_values() {
    // Of the left rows (a, 1), (b, 2), (a, 3) and the rows of `other` (b, 1, 10), (a, 2, 20),
    // (a, 3, 30): by `g`, none for (a, 1), 10 for (b, 2) and 30 for (a, 3); without `by` the last
    // key not above each, 10, 20 and 30, and `g` of `other` under the suffix.
    let left = || table(df!("g" => ["a", "b", "a"], "k" => [1_i64, 2, 3]));
    let right = || {
        table(df!(
            "g" => ["b", "a", "a"],
            "k" => [1_i64, 2, 3],
            "v" => [10_i64, 20, 30],
        ))
    };
    let by = joined(left(), right(), &[("by", several(&["g"]))]);
    assert_eq!(names(by.clone()), ["g", "k", "v"]);
    assert_eq!(values(by, "v"), [None, Some(10), Some(30)]);
    let none = joined(left(), right(), &[]);
    assert_eq!(names(none.clone()), ["g", "k", "g_right", "v"]);
    assert_eq!(values(none, "v"), [Some(10), Some(20), Some(30)]);
    // The names of the two sides differ, and the `by` column of `other` is dropped.
    let renamed = right().rename(["g"], ["h"], true);
    let paired = joined(
        left(),
        renamed,
        &[("by_left", several(&["g"])), ("by_right", several(&["h"]))],
    );
    assert_eq!(names(paired.clone()), ["g", "k", "v"]);
    assert_eq!(values(paired, "v"), [None, Some(10), Some(30)]);
}

#[test]
fn join_asof_matches_keys_no_further_apart_than_its_tolerance() {
    // Of the keys 5 and 10 beside 1 and 9: a tolerance of 1 matches 10 to 9 alone, and one of 4
    // matches 5 to 1 too.
    let left = table(df!("k" => [5_i64, 10]));
    let right = table(df!("k" => [1_i64, 9], "v" => [1_i64, 9]));
    for (tolerance, expected) in [(1, [None, Some(9)]), (4, [Some(1), Some(9)])] {
        let result = joined(
            left.clone(),
            right.clone(),
            &[("tolerance", Argument::Integer(tolerance))],
        );
        assert_eq!(values(result, "v"), expected, "{tolerance}");
    }
    let unset = joined(left, right, &[("tolerance", Argument::Boolean(None))]);
    assert_eq!(values(unset, "v"), [Some(1), Some(9)]);
    // Float keys 1.5 apart and 2 apart.
    let left = table(df!("k" => [5.0_f64, 10.0]));
    let right = table(df!("k" => [3.5_f64, 8.0], "v" => [1_i64, 9]));
    for (tolerance, expected) in [(1.5, [Some(1), None]), (2.0, [Some(1), Some(9)])] {
        let result = joined(
            left.clone(),
            right.clone(),
            &[("tolerance", Argument::Float(tolerance))],
        );
        assert_eq!(values(result, "v"), expected, "{tolerance}");
    }
}

#[test]
fn join_asof_reads_a_tolerance_of_a_temporal_key_in_units_of_the_key_or_as_a_duration() {
    // Keys of 1 s and 5 s in milliseconds beside 0 s and 2 s: `1s` and 1000 units match 1 s to
    // 0 s alone, 3000 units 5 s to 2 s too.
    let time = DataType::Datetime(TimeUnit::Milliseconds, None);
    let of = |frame: LazyFrame| frame.with_columns([col("k").cast(time.clone())]);
    let left = of(table(df!("k" => [1000_i64, 5000])));
    let right = of(table(df!("k" => [0_i64, 2000], "v" => [0_i64, 2])));
    for (tolerance, expected) in [
        (string("1s"), [Some(0), None]),
        (Argument::Integer(1000), [Some(0), None]),
        (Argument::Integer(3000), [Some(0), Some(2)]),
    ] {
        let result = joined(left.clone(), right.clone(), &[("tolerance", tolerance)]);
        assert_eq!(values(result, "v"), expected);
    }
    // A duration finer than the unit of a `Date` counts as zero: `23h` is 0 days and `25h` 1.
    let date = |frame: LazyFrame| frame.with_columns([col("k").cast(DataType::Date)]);
    let left = date(table(df!("k" => [2_i32])));
    let right = date(table(df!("k" => [1_i32], "v" => [1_i64])));
    for (tolerance, expected) in [("23h", None), ("25h", Some(1))] {
        let result = joined(
            left.clone(),
            right.clone(),
            &[("tolerance", string(tolerance))],
        );
        assert_eq!(values(result, "v"), [expected], "{tolerance}");
    }
}

#[test]
fn join_asof_checks_the_order_of_the_keys_where_check_sortedness_is_true() {
    // A descending left key is refused by both engines, and matched as it is where
    // `check_sortedness` is false.
    let left = table(df!("k" => [3_i64, 1]));
    let right = table(df!("k" => [1_i64, 2], "v" => [1_i64, 2]));
    for engine in [Engine::InMemory, Engine::Streaming] {
        crate::startup::ensure();
        let checked = joined(left.clone(), right.clone(), &[]).collect_with_engine(engine);
        assert!(checked.is_err(), "{engine:?}");
        let unchecked = joined(
            left.clone(),
            right.clone(),
            &[("check_sortedness", boolean(false))],
        )
        .collect_with_engine(engine);
        assert!(unchecked.is_ok(), "{engine:?}");
    }
}

/// Whether the plan of the join allows its inputs to be computed in parallel and forces it.
fn parallel_of(plan: &DslPlan) -> Option<(bool, bool)> {
    match plan {
        DslPlan::Join { options, .. } => Some((options.allow_parallel, options.force_parallel)),
        _ => None,
    }
}

#[test]
fn join_asof_asks_polars_for_the_parallel_computation_its_booleans_say() {
    // Python's `allow_parallel` and `force_parallel` change no row: the plan says what the step
    // asked.
    let table_of = || table(df!("k" => [1_i64]));
    let asked = |given: &[(&'static str, Argument)]| {
        parallel_of(&joined(table_of(), table_of(), given).logical_plan).expect("a join")
    };
    assert_eq!(asked(&[]), (true, false));
    assert_eq!(asked(&[("allow_parallel", boolean(false))]), (false, false));
    assert_eq!(asked(&[("force_parallel", boolean(true))]), (true, true));
}

#[test]
fn join_asof_refuses_a_form_of_its_keys_or_by_columns_that_python_ignores_or_needs() {
    let left = || table(df!("k" => [1_i64], "g" => [1_i64]));
    let right = || table(df!("k" => [1_i64], "g" => [1_i64]));
    let other = || Arguments::new().with("other", Argument::Table(right()));
    let key = || expression_arg(col("k"));
    assert!(
        refused(left(), other().with("on", key()).with("left_on", key()))
            .contains("cannot use 'on'")
    );
    assert!(
        refused(left(), other().with("left_on", key()))
            .contains("you should pass the column to join on")
    );
    assert!(refused(left(), other()).contains("you should pass the column to join on"));
    let by_beside = on_k(
        right(),
        &[("by", several(&["g"])), ("by_left", several(&["g"]))],
    );
    assert!(refused(left(), by_beside).contains("cannot use 'by'"));
}

#[test]
fn join_asof_refuses_by_columns_of_two_dtypes_that_polars_would_match_by_their_numbers() {
    // An `Int32` `by` column beside a `Date` one of the same days, and two `Enum`s of other
    // categories, which Polars matches without an error.
    let left = table(df!("k" => [1_i64], "g" => [1_i32]));
    let right =
        table(df!("k" => [1_i64], "g" => [1_i32])).with_columns([col("g").cast(DataType::Date)]);
    let message = refused(left, on_k(right, &[("by", several(&["g"]))]));
    assert!(message.contains("\"g\" and \"g\""), "{message}");
    let enumeration = |categories: [&str; 2]| {
        let frozen = polars::prelude::FrozenCategories::new(categories).expect("categories");
        table(df!("k" => [1_i64], "g" => ["x"]))
            .with_columns([col("g").cast(DataType::from_frozen_categories(frozen))])
    };
    let message = refused(
        enumeration(["x", "y"]),
        on_k(enumeration(["y", "x"]), &[("by", several(&["g"]))]),
    );
    assert!(message.contains("enum and enum"), "{message}");
    let same = joined(
        enumeration(["x", "y"]),
        enumeration(["x", "y"]),
        &[("by", several(&["g"]))],
    );
    assert_eq!(names(same), ["k", "g"]);
}
