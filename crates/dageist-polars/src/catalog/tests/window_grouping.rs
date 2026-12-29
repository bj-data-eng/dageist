//! The window groupings `rolling` and `group_by_dynamic`, and the windows of `Expr.rolling`,
//! built through the catalogue's own functions and executed on a table small enough to write the
//! answer by hand, as Python's documentation of each call gives it. The released Python Polars
//! gives the same values.

use std::collections::HashSet;
use std::path::Path;

use polars::prelude::{
    Categories, ClosedWindow, Column, DataFrame, DataType, Duration, DynamicGroupOptions, Engine,
    Expr, IntoLazy, JoinArgs, JoinType, LazyFrame, NULL, NamedFrom, RollingGroupOptions, Series,
    SortMultipleOptions, TimeUnit, as_struct, col, cols, concat_arr, concat_list, concat_str, df,
    lit, when,
};

use crate::catalog::{Argument, Arguments, Build};
use dageist_catalog::{Counting, entries, entry};
use dageist_engine_contract::BuildError;

use super::build::{boolean, builder_for, choice, expression_arg, function, many, method, run};
use crate::catalog::engine_error;
use crate::frame::rows_error;

/// Three rows: the index `t` of 0, 1 and 3, the values `v` of 10, 20 and 30, and the key `g`,
/// whose first two rows share a group.
fn table() -> LazyFrame {
    df!("t" => [0_i64, 1, 3], "v" => [10_i64, 20, 30], "g" => ["a", "a", "b"])
        .expect("a table")
        .lazy()
}

fn arguments(id: &str, given: Vec<(&str, Argument)>) -> Arguments {
    Arguments::for_entry(entry(id).expect("an entry"), given).expect("arguments that fit")
}

/// The grouping of `frame` by the call `id` given `given` over the index `t`, finished by the sum
/// of `v`.
fn summed(
    frame: LazyFrame,
    id: &str,
    mut given: Vec<(&str, Argument)>,
) -> Result<LazyFrame, BuildError> {
    crate::startup::ensure();
    let Build::Grouping(start) = builder_for(entry(id).expect("an entry")) else {
        panic!("{id} groups");
    };
    given.push(("index_column", Argument::Columns(vec!["t".to_owned()])));
    let group = start(frame, &arguments(id, given))?;
    let Build::GroupedEnd(finish) = builder_for(entry("LazyGroupBy.agg").expect("an entry")) else {
        panic!("agg finishes a grouping");
    };
    let aggs = vec![("aggs", many(vec![expression_arg(col("v").sum())]))];
    finish(group, &arguments("LazyGroupBy.agg", aggs))
}

fn duration(text: &str) -> Argument {
    Argument::Duration(text.to_owned())
}

fn integers(frame: &DataFrame, name: &str) -> Vec<i64> {
    frame
        .column(name)
        .expect("a column")
        .cast(&DataType::Int64)
        .expect("integers")
        .i64()
        .expect("integers")
        .iter()
        .map(|value| value.expect("no null"))
        .collect()
}

fn names(frame: &DataFrame) -> Vec<String> {
    frame
        .get_column_names()
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// The sums of `v` over the windows of `rolling` of `period`, with the other arguments `given`.
fn rolled(period: &str, given: Vec<(&str, Argument)>) -> Vec<i64> {
    let mut given = given;
    given.push(("period", duration(period)));
    let frame = run(summed(table(), "LazyFrame.rolling", given).expect("a grouping"));
    assert_eq!(names(&frame), ["t", "v"]);
    assert_eq!(integers(&frame, "t"), [0, 1, 3]);
    integers(&frame, "v")
}

#[test]
fn rolling_gives_the_window_before_each_row_and_each_side_of_closed_its_bound() {
    // The window of a row at `t` is `(t - 2, t]`: the rows 0, then 0 and 1, then 3.
    assert_eq!(rolled("2i", Vec::new()), [10, 30, 30]);
    assert_eq!(
        rolled("2i", vec![("closed", choice("right"))]),
        [10, 30, 30]
    );
    // `[t - 2, t)`: none, then 0, then 1.
    assert_eq!(rolled("2i", vec![("closed", choice("left"))]), [0, 10, 20]);
    // `[t - 2, t]`: 0, then 0 and 1, then 1 and 3.
    assert_eq!(rolled("2i", vec![("closed", choice("both"))]), [10, 30, 50]);
    // `(t - 2, t)`: none, then 0, then none.
    assert_eq!(rolled("2i", vec![("closed", choice("none"))]), [0, 10, 0]);
}

#[test]
fn rolling_places_each_window_at_its_offset_from_the_row() {
    // `(t, t + 2]`: the row 1, then 3, then none.
    assert_eq!(rolled("2i", vec![("offset", duration("0i"))]), [20, 30, 0]);
    // `(t - 1, t + 1]`: 0 and 1, then 1, then 3.
    assert_eq!(
        rolled("2i", vec![("offset", duration("-1i"))]),
        [30, 20, 30]
    );
    // Without an offset Python gives the negated period, so a period written with a `+` gives
    // `-+2i`, which Polars refuses as it parses it.
    let refused = summed(
        table(),
        "LazyFrame.rolling",
        vec![("period", duration("+2i"))],
    )
    .map(drop)
    .expect_err("an offset Polars does not parse");
    assert!(
        refused.to_string().contains("only a single plus sign"),
        "{refused}"
    );
}

#[test]
fn rolling_counts_a_date_index_in_days_and_keeps_its_dtype() {
    let dates = table().with_column(col("t").cast(DataType::Date));
    let frame = run(
        summed(dates, "LazyFrame.rolling", vec![("period", duration("2d"))]).expect("a grouping"),
    );
    assert_eq!(
        frame.column("t").expect("the index").dtype(),
        &DataType::Date
    );
    assert_eq!(integers(&frame, "v"), [10, 30, 30]);
}

#[test]
fn rolling_windows_the_rows_of_each_key_of_group_by_alone() {
    let frame = run(summed(
        table(),
        "LazyFrame.rolling",
        vec![
            ("period", duration("2i")),
            ("group_by", many(vec![expression_arg(col("g"))])),
        ],
    )
    .expect("a grouping"));
    assert_eq!(names(&frame), ["g", "t", "v"]);
    let frame = frame
        .sort(["g", "t"], SortMultipleOptions::default())
        .expect("sorted by the key and the index");
    // The group of `a` holds the rows 0 and 1, and that of `b` the row 3 alone.
    assert_eq!(integers(&frame, "t"), [0, 1, 3]);
    assert_eq!(integers(&frame, "v"), [10, 30, 30]);
}

#[test]
fn a_duration_polars_cannot_hold_is_refused_as_the_step_is_built() {
    let refused = summed(
        table(),
        "LazyFrame.rolling",
        vec![("period", duration("99999999999999999999d"))],
    )
    .map(drop)
    .expect_err("amounts past an i64");
    assert!(refused.to_string().contains("2^63 - 1"), "{refused}");
}

/// The index values and the sums of `v` of the windows of `group_by_dynamic` of `frame`, at each
/// `every`, with the other arguments `given`.
fn spaced_of(frame: LazyFrame, every: &str, given: Vec<(&str, Argument)>) -> DataFrame {
    let mut given = given;
    given.push(("every", duration(every)));
    run(summed(frame, "LazyFrame.group_by_dynamic", given).expect("a grouping"))
}

fn spaced(given: Vec<(&str, Argument)>) -> (Vec<i64>, Vec<i64>) {
    let index = df!("t" => [0_i64, 2, 3], "v" => [10_i64, 20, 30])
        .expect("a table")
        .lazy();
    let frame = spaced_of(index, "2i", given);
    assert_eq!(names(&frame), ["t", "v"]);
    (integers(&frame, "t"), integers(&frame, "v"))
}

#[test]
fn group_by_dynamic_gives_the_rows_of_each_window_and_each_side_of_closed_its_bound() {
    // The windows of `[0, 2)`, `[2, 4)`: the row 0, then 2 and 3.
    assert_eq!(spaced(Vec::new()), (vec![0, 2], vec![10, 50]));
    assert_eq!(
        spaced(vec![("closed", choice("left"))]),
        (vec![0, 2], vec![10, 50])
    );
    // `(-2, 0]`, `(0, 2]`, `(2, 4]`: one row each.
    assert_eq!(
        spaced(vec![("closed", choice("right"))]),
        (vec![-2, 0, 2], vec![10, 20, 30])
    );
    // `[0, 2]`, `[2, 4]`: 0 and 2, then 2 and 3.
    assert_eq!(
        spaced(vec![("closed", choice("both"))]),
        (vec![0, 2], vec![30, 50])
    );
    // `(0, 2)` is empty and left out, `(2, 4)` holds 3.
    assert_eq!(
        spaced(vec![("closed", choice("none"))]),
        (vec![2], vec![30])
    );
}

#[test]
fn group_by_dynamic_labels_places_and_lengthens_each_window() {
    // The first row of the window of `[0, 2)` is at 1, so each label gives its own index.
    let labelled = |word: &str| {
        let index = df!("t" => [1_i64, 2, 3], "v" => [10_i64, 20, 30])
            .expect("a table")
            .lazy();
        integers(&spaced_of(index, "2i", vec![("label", choice(word))]), "t")
    };
    assert_eq!(labelled("left"), [0, 2]);
    assert_eq!(labelled("right"), [2, 4]);
    assert_eq!(labelled("datapoint"), [1, 2]);
    // Windows of `[-1, 1)`, `[1, 3)`, `[3, 5)`.
    assert_eq!(
        spaced(vec![("offset", duration("1i"))]),
        (vec![-1, 1, 3], vec![10, 20, 30])
    );
    // Windows of three units at each two: `[0, 3)` holds 0 and 2, `[2, 5)` holds 2 and 3.
    assert_eq!(
        spaced(vec![("period", duration("3i"))]),
        (vec![0, 2], vec![30, 50])
    );
}

#[test]
fn group_by_dynamic_adds_the_bounds_of_each_window_before_the_index() {
    let index = df!("t" => [0_i64, 2, 3], "v" => [10_i64, 20, 30])
        .expect("a table")
        .lazy();
    let frame = spaced_of(index, "2i", vec![("include_boundaries", boolean(true))]);
    assert_eq!(
        names(&frame),
        ["_lower_boundary", "_upper_boundary", "t", "v"]
    );
    assert_eq!(integers(&frame, "_lower_boundary"), [0, 2]);
    assert_eq!(integers(&frame, "_upper_boundary"), [2, 4]);
}

#[test]
fn group_by_dynamic_starts_its_windows_where_start_by_says() {
    let index = || {
        df!("t" => [1_i64, 2, 4], "v" => [10_i64, 20, 30])
            .expect("a table")
            .lazy()
    };
    let windows = |given: Vec<(&str, Argument)>| {
        let frame = spaced_of(index(), "2i", given);
        (integers(&frame, "t"), integers(&frame, "v"))
    };
    // `window` truncates the first value by `every`: windows from 0.
    assert_eq!(windows(Vec::new()), (vec![0, 2, 4], vec![10, 20, 30]));
    // `datapoint` starts at the first value, and Polars ignores `offset` there.
    assert_eq!(
        windows(vec![
            ("start_by", choice("datapoint")),
            ("offset", duration("1i"))
        ]),
        (vec![1, 3], vec![30, 30])
    );
    // 2024-01-03, day 19,725, is a Wednesday, and 2024-01-10 the next: a week starts on the
    // weekday named that is no later than the first value.
    let weeks = |every: &str, start: &str| {
        let days = df!("t" => [19_725_i32, 19_732], "v" => [10_i64, 20])
            .expect("a table")
            .lazy()
            .with_column(col("t").cast(DataType::Date));
        let frame = spaced_of(days, every, vec![("start_by", choice(start))]);
        integers(&frame, "t")
    };
    for (word, starts) in [
        ("monday", [19_723, 19_730]),
        ("tuesday", [19_724, 19_731]),
        ("wednesday", [19_725, 19_732]),
        ("thursday", [19_719, 19_726]),
        ("friday", [19_720, 19_727]),
        ("saturday", [19_721, 19_728]),
        ("sunday", [19_722, 19_729]),
    ] {
        assert_eq!(weeks("1w", word), starts, "{word}");
    }
    // Windows of two weeks starting on a Monday hold both values. Aligned by `every`, as where
    // `start_by` is `window`, they start a week earlier and hold one each.
    assert_eq!(weeks("2w", "window"), [19_716, 19_730]);
    assert_eq!(weeks("2w", "monday"), [19_723]);
}

#[test]
fn group_by_dynamic_windows_the_rows_of_each_key_of_group_by_alone() {
    let frame = spaced_of(
        table(),
        "2i",
        vec![("group_by", many(vec![expression_arg(col("g"))]))],
    );
    assert_eq!(names(&frame), ["g", "t", "v"]);
    let frame = frame
        .sort(["g", "t"], SortMultipleOptions::default())
        .expect("sorted by the key and the index");
    // The group of `a` holds the rows 0 and 1, in the window from 0, and that of `b` the row 3.
    assert_eq!(integers(&frame, "t"), [0, 2]);
    assert_eq!(integers(&frame, "v"), [30, 30]);
}

/// The statement of `window-key-gives-each-row-a-value`, written by hand.
const EACH_ROW: &str = "Each `group_by` key beside `index_column` must give one value per row. Use \
                        a column, or an elementwise expression of columns.";

/// The grouping of `frame` by `keys` of `rolling` and of `group_by_dynamic`, each finished by the
/// sum of `v`.
fn grouped_by(frame: &LazyFrame, keys: &[Expr]) -> [(&'static str, LazyFrame); 2] {
    [
        ("LazyFrame.rolling", "period"),
        ("LazyFrame.group_by_dynamic", "every"),
    ]
    .map(|(id, window)| {
        let keys = many(keys.iter().cloned().map(expression_arg).collect());
        let given = vec![("group_by", keys), (window, duration("2i"))];
        (id, summed(frame.clone(), id, given).expect("a grouping"))
    })
}

#[test]
fn a_key_of_another_number_of_values_than_the_rows_is_refused_as_it_is_executed() {
    // Polars takes the rows of the table in the order of the keys and compares no numbers: it reads
    // outside the table by the first key, whose values are in no order, drops rows by the others or
    // refuses them in other words.
    let keys = [
        (
            lit(Series::new("k".into(), [1_i64, 2, 1, 2])),
            "The key `k` gives 4 values where the table has 3 rows.",
        ),
        (
            col("g").head(Some(2)),
            "The key `g` gives 2 values where the table has 3 rows.",
        ),
        (
            lit(1),
            "The key `literal` gives 1 value where the table has 3 rows.",
        ),
    ];
    // A key named as a column that a grouping writes.
    let named = col("g").head(Some(2)).alias("len");
    let keys = keys.into_iter().chain([(
        named,
        "The key `len` gives 2 values where the table has 3 rows.",
    )]);
    for (key, case) in keys {
        // Alone, and after a key of each row.
        for keys in [vec![key.clone()], vec![col("g").alias("each"), key.clone()]] {
            for (id, grouped) in grouped_by(&table(), &keys) {
                for engine in [Engine::InMemory, Engine::Streaming] {
                    let error = grouped
                        .clone()
                        .collect_with_engine(engine)
                        .map(drop)
                        .expect_err(id)
                        .to_string();
                    assert!(
                        error.starts_with(&format!("{EACH_ROW} {case}")),
                        "{id}: {error}"
                    );
                }
            }
        }
    }
}

/// What builds the two window groupings of a table by some keys, such as [`grouped_by`].
type Groupings = fn(&LazyFrame, &[Expr]) -> [(&'static str, LazyFrame); 2];

/// The groupings of [`grouped_by`], built by Polars with the options the builders give them, with
/// no check of their keys.
fn bare(frame: &LazyFrame, keys: &[Expr]) -> [(&'static str, LazyFrame); 2] {
    let rolling = RollingGroupOptions {
        index_column: "".into(),
        period: Duration::parse("2i"),
        offset: Duration::parse("-2i"),
        closed_window: ClosedWindow::Right,
    };
    let dynamic = DynamicGroupOptions {
        index_column: "".into(),
        every: Duration::parse("2i"),
        period: Duration::parse("2i"),
        offset: Duration::parse("0ns"),
        ..Default::default()
    };
    [
        (
            "LazyFrame.rolling",
            frame.clone().rolling(col("t"), keys, rolling),
        ),
        (
            "LazyFrame.group_by_dynamic",
            frame.clone().group_by_dynamic(col("t"), keys, dynamic),
        ),
    ]
    .map(|(id, grouped)| (id, grouped.agg([col("v").sum()])))
}

/// What the engine says of `error` where it executes or plans a step.
fn said(error: polars::prelude::PolarsError) -> String {
    engine_error("", error).to_string()
}

/// The table of [`table`] with the columns `day` and `later` of `Date`s.
fn dated() -> LazyFrame {
    table().with_columns([
        col("t").cast(DataType::Date).alias("day"),
        col("v").cast(DataType::Date).alias("later"),
    ])
}

/// Keys that Polars plans with a dtype that holds an unknown one, such as `List(Unknown)`: the
/// lists that `concat_list` and `list.concat` make of temporal columns.
fn keys_of_an_unknown_dtype() -> Vec<Expr> {
    let concatenated = method(
        "Expr.list.concat",
        col("day"),
        &arguments(
            "Expr.list.concat",
            vec![("other", many(vec![expression_arg(lit(1))]))],
        ),
    )
    .expect("a key");
    let listed = concat_list([col("day"), col("later")]).expect("a list");
    vec![
        concatenated,
        listed.clone(),
        as_struct(vec![listed.clone()]),
        // A key of several columns, each a key of its own.
        concat_list([cols(["day", "later"]).as_expr(), lit(1)]).expect("a list"),
        listed.clone().over([col("g")]).expect("a window"),
        listed.sample_frac(lit(1.0), false, Some(true), Some(7)),
    ]
}

#[test]
fn a_key_of_each_row_groups_as_it_does_without_the_check() {
    let mut keys = keys_of_an_unknown_dtype();
    // Literals without an explicit dtype, whose dtype Polars chooses, a condition that Polars
    // plans with no known dtype at all, and several columns.
    keys.extend([
        when(col("v").gt(lit(10)))
            .then(col("day"))
            .otherwise(lit(1)),
        lit(1) + col("v"),
        lit(1.5) + col("v"),
        col("g"),
        cols(["g", "v"]).as_expr().name().suffix("_key"),
    ]);
    for key in keys {
        for frame in [dated(), dated().limit(0)] {
            let held = grouped_by(&frame, std::slice::from_ref(&key));
            for ((id, held), (_, bare)) in held
                .into_iter()
                .zip(bare(&frame, std::slice::from_ref(&key)))
            {
                assert_eq!(
                    held.clone().collect_schema().map_err(said),
                    bare.clone().collect_schema().map_err(said),
                    "{id}: {key:?}"
                );
                for engine in [Engine::InMemory, Engine::Streaming] {
                    let sorted = |grouped: LazyFrame| {
                        let frame = grouped.collect_with_engine(engine).map_err(said)?;
                        frame
                            .unwrap_single()
                            .sort(
                                ["t"],
                                SortMultipleOptions::default().with_maintain_order(true),
                            )
                            .map_err(said)
                    };
                    let (held, bare) = (sorted(held.clone()), sorted(bare.clone()));
                    let (held, bare) = (held.expect("rows"), bare.expect("rows"));
                    assert!(held.equals_missing(&bare), "{id}: {key:?}\n{held}\n{bare}");
                    let flags = |frame: &DataFrame| -> Vec<_> {
                        frame.columns().iter().map(Column::get_flags).collect()
                    };
                    // A column of no rows may be held as one value, which reports flags of its
                    // own.
                    if held.height() > 0 {
                        assert_eq!(flags(&held), flags(&bare), "{id}: {key:?}");
                    }
                }
            }
        }
    }
    // A literal of one value on a table of one row.
    for (key, dtype) in [
        (lit(1), DataType::Int32),
        (lit(1.5), DataType::Float64),
        (lit("a"), DataType::String),
    ] {
        for (id, grouped) in grouped_by(&table().limit(1), std::slice::from_ref(&key)) {
            let frame = run(grouped);
            assert_eq!(names(&frame), ["literal", "t", "v"], "{id}");
            assert_eq!(
                frame.column("literal").expect("the key").dtype(),
                &dtype,
                "{id}"
            );
        }
    }
}

#[test]
fn a_key_of_an_unknown_dtype_of_another_number_of_values_is_refused() {
    // Five values of three rows: the first two days and all three, listed.
    let appended = col("day").head(Some(2)).append(col("day"), false);
    let key = concat_list([appended, lit(1)]).expect("a list");
    let case = "The key `day` gives 5 values where the table has 3 rows.";
    for (id, grouped) in grouped_by(&dated(), &[key]) {
        // A step that keeps fewer rows or columns of the result executes the check too.
        for grouped in [
            grouped.clone(),
            grouped.clone().limit(1),
            grouped.clone().select([col("v")]),
            grouped.filter(col("v").gt(lit(0))),
        ] {
            for engine in [Engine::InMemory, Engine::Streaming] {
                let error = grouped
                    .clone()
                    .collect_with_engine(engine)
                    .map(drop)
                    .expect_err(id);
                assert_eq!(said(error), format!("{EACH_ROW} {case}"), "{id}");
            }
        }
    }
}

#[test]
fn an_error_of_a_key_reads_as_it_does_without_the_check() {
    let frame = table();
    let keys = [
        // At execution.
        col("g").strict_cast(DataType::Int64),
        // At schema resolution.
        col("g").struct_().field_by_name("a"),
        col("absent"),
        concat_list([col("absent"), col("v")]).expect("a list"),
        // Polars refuses it only as the whole expression of a key.
        col("t").cast(DataType::Date).append(lit(1), true),
    ];
    for key in keys {
        let held = grouped_by(&frame, std::slice::from_ref(&key));
        for ((id, held), (_, bare)) in held
            .into_iter()
            .zip(bare(&frame, std::slice::from_ref(&key)))
        {
            for engine in [Engine::InMemory, Engine::Streaming] {
                let error = |grouped: &LazyFrame| {
                    let planned = grouped.clone().collect_schema().map(drop).map_err(said);
                    let collected = grouped.clone().collect_with_engine(engine).map(drop);
                    (planned, collected.map_err(said))
                };
                let (planned, collected) = error(&bare);
                assert!(collected.is_err(), "{id}: {key:?}");
                assert_eq!(error(&held), (planned, collected), "{id}: {key:?}");
                // The working rows of a reader's table name its file.
                let of_a_file = |grouped: &LazyFrame| {
                    grouped
                        .clone()
                        .collect_with_engine(engine)
                        .map(drop)
                        .map_err(|error| {
                            rows_error("", Some(Path::new("table.csv")), error).to_string()
                        })
                };
                assert_eq!(of_a_file(&held), of_a_file(&bare), "{id}: {key:?}");
            }
        }
    }
}

/// What a `select` of an absent column after `grouped` is refused with, which holds the plan of
/// the grouping as far as Polars resolved it.
fn refused_after(grouped: LazyFrame) -> String {
    let mut after = grouped.select([col("absent")]);
    said(after.collect_schema().expect_err("an absent column"))
}

#[test]
fn a_later_error_after_a_key_that_is_not_binary_reads_as_it_does_without_the_check() {
    let mut keys: Vec<Vec<Expr>> = keys_of_an_unknown_dtype()
        .into_iter()
        .map(|key| vec![key])
        .collect();
    // No key writes `v`, which the sum of the grouping writes.
    keys.extend([
        vec![col("g")],
        vec![col("g").alias("name"), col("t").alias("index")],
        vec![cols(["day", "later"]).as_expr()],
    ]);
    for keys in keys {
        let frame = dated();
        let held = grouped_by(&frame, &keys);
        for ((id, held), (_, bare)) in held.into_iter().zip(bare(&frame, &keys)) {
            let bare = refused_after(bare);
            assert!(bare.contains("BY ["), "{id}: {bare}");
            assert_eq!(refused_after(held), bare, "{id}: {keys:?}");
        }
    }
}

#[test]
fn a_later_error_after_a_binary_key_writes_the_key_in_one_more_pair_of_brackets() {
    // The check is a call on the key, and Polars writes a binary expression that a call is made
    // on in brackets.
    let equal = col("g").eq(lit("a"));
    let keys = [
        (equal.clone(), r#"(col("g") == "a")"#),
        (equal.alias("k"), r#"(col("g") == "a").alias("k")"#),
    ];
    for (key, written) in keys {
        let frame = table();
        let held = grouped_by(&frame, std::slice::from_ref(&key));
        for ((id, held), (_, bare)) in held
            .into_iter()
            .zip(bare(&frame, std::slice::from_ref(&key)))
        {
            let bare = refused_after(bare);
            let by = format!("BY [{written}]");
            assert!(bare.contains(&by), "{id}: {bare}");
            let expected = bare.replace(&by, &format!("BY [({written})]"));
            assert_eq!(refused_after(held), expected, "{id}: {key:?}");
        }
    }
}

#[test]
fn an_expression_that_holds_the_words_of_the_check_keeps_its_frame_in_an_error() {
    // Polars names the expression of an error, here one of a document whose text holds the words
    // that a plan writes a check of a key under.
    for name in ["held_to_the_rows", "__dageist_held_to_the_rows__"] {
        let words = lit(format!(".{name}([len()])"));
        let text = concat_str([col("g"), words], "", false).strict_cast(DataType::Int64);
        let error = table()
            .select([text])
            .collect()
            .expect_err("a text that is no integer");
        let said = said(error);
        assert!(
            said.contains("This error occurred in the following expression"),
            "{said}"
        );
        assert!(said.contains("strict_cast(Int64)"), "{said}");
    }
}

#[test]
fn a_grouping_read_twice_is_planned_once_as_it_is_without_the_check() {
    let planned_nodes = |left: LazyFrame, right: LazyFrame| {
        let joined = left
            .join(
                right,
                [col("t")],
                [col("t")],
                JoinArgs::new(JoinType::Inner),
            )
            .expect("a join");
        let plan = joined.explain(true).expect("an optimized plan");
        (
            plan.matches("CACHE").count(),
            plan.matches("AGGREGATE").count(),
        )
    };
    // A key of a known dtype and one that Polars plans with an unknown part.
    let listed = concat_list([col("day"), col("later")]).expect("a list");
    for key in [col("g"), listed] {
        let frame = dated();
        let keys = std::slice::from_ref(&key);
        let pairs = |groupings: Groupings| {
            let once = groupings(&frame, keys);
            // Read twice, and built twice, as two steps of the same words are.
            let again = groupings(&frame, keys);
            once.into_iter()
                .zip(again)
                .flat_map(|((_, once), (_, again))| [(once.clone(), once.clone()), (once, again)])
                .map(|(left, right)| planned_nodes(left, right))
                .collect::<Vec<_>>()
        };
        let bare = pairs(bare);
        assert!(
            bare.iter()
                .all(|&(cache, grouped)| cache > 0 && grouped == 1),
            "{bare:?}"
        );
        assert_eq!(pairs(grouped_by), bare, "{key:?}");
    }
}

/// The table of [`table`] with a fourth row, the column `c` of a `Categorical` whose values are
/// `a`, `a`, `b` and null, the list `l` of them, of two elements in the first row and one in each
/// other, and the array `a` of two of each.
fn unclassed() -> LazyFrame {
    let c = df!(
        "t" => [0_i64, 1, 2, 3],
        "v" => [10_i64, 20, 30, 40],
        "c" => [Some("a"), Some("a"), Some("b"), None],
    )
    .expect("a table")
    .lazy()
    .with_column(col("c").cast(DataType::from_categories(Categories::global())));
    let one = concat_list([col("c")]).expect("a list");
    let two = concat_list([col("c"), col("c")]).expect("a list");
    c.with_columns([
        when(col("t").eq(lit(0)))
            .then(two)
            .otherwise(one)
            .alias("l"),
        concat_arr(vec![col("c"), col("c")])
            .expect("an array")
            .alias("a"),
    ])
}

/// Each call of the catalogue that decides how many values it gives, built as dageist builds it
/// over a column of no known dtype, so that it gives another number of values than the four rows
/// of [`unclassed`].
fn counted_keys() -> Vec<(&'static str, Expr)> {
    let c = || col("c");
    let integer = |value: i64| expression_arg(lit(value));
    let of = |id: &'static str, receiver: Expr, given: Vec<(&str, Argument)>| {
        (
            id,
            method(id, receiver, &arguments(id, given)).expect("a key"),
        )
    };
    let root = |id: &'static str, given: Vec<(&str, Argument)>| {
        (id, function(id, &arguments(id, given)).expect("a key"))
    };
    // Three different values, the null among them.
    let different = || c().n_unique();
    let range = |id: &'static str, dtype: DataType, interval: &str| {
        let bound = |bound: Expr| expression_arg(bound.cast(dtype.clone()));
        let given = vec![
            ("start", bound(c().to_physical().min())),
            ("end", bound(c().to_physical().max())),
            ("interval", Argument::Duration(interval.to_owned())),
        ];
        root(id, given)
    };
    vec![
        of("Expr.head", c(), vec![("n", integer(2))]),
        of("Expr.limit", c(), vec![("n", integer(2))]),
        of("Expr.tail", c(), vec![("n", integer(2))]),
        of("Expr.top_k", c(), vec![("k", integer(2))]),
        of("Expr.bottom_k", c(), vec![("k", integer(2))]),
        of(
            "Expr.top_k_by",
            c(),
            vec![
                ("by", many(vec![expression_arg(col("v"))])),
                ("k", integer(2)),
            ],
        ),
        of(
            "Expr.bottom_k_by",
            c(),
            vec![
                ("by", many(vec![expression_arg(col("v"))])),
                ("k", integer(2)),
            ],
        ),
        of(
            "Expr.slice",
            c(),
            vec![("offset", integer(1)), ("length", integer(2))],
        ),
        of("Expr.gather_every", c(), vec![("n", Argument::Integer(2))]),
        of("Expr.unique", c(), vec![]),
        of("Expr.mode", c(), vec![]),
        of("Expr.arg_unique", c(), vec![]),
        of("Expr.unique_counts", c(), vec![]),
        of("Expr.value_counts", c(), vec![]),
        of("Expr.rle", c(), vec![]),
        of("Expr.explode", col("l"), vec![]),
        of("Expr.list.explode", col("l"), vec![]),
        of("Expr.arr.explode", col("a"), vec![]),
        of(
            "Expr.filter",
            c(),
            vec![("predicates", many(vec![expression_arg(c().is_not_null())]))],
        ),
        of("Expr.arg_true", c().is_not_null(), vec![]),
        root(
            "polars.arg_where",
            vec![("condition", expression_arg(c().is_not_null()))],
        ),
        of("Expr.append", c(), vec![("other", expression_arg(c()))]),
        of(
            "Expr.extend_constant",
            c(),
            vec![("value", expression_arg(lit(NULL))), ("n", integer(1))],
        ),
        of("Expr.sample", c(), vec![("n", integer(2))]),
        of(
            "Expr.reshape",
            col("l"),
            vec![("dimensions", many(vec![Argument::Integer(-1)]))],
        ),
        of(
            "Expr.hist",
            c().to_physical(),
            vec![("bin_count", Argument::Integer(2))],
        ),
        of(
            "Expr.gather",
            c(),
            vec![(
                "indices",
                expression_arg(lit(Series::new("i".into(), [0_i64, 1]))),
            )],
        ),
        of(
            "Expr.search_sorted",
            c(),
            vec![("element", expression_arg(c().first()))],
        ),
        of(
            "Expr.diff",
            c().to_physical(),
            vec![("null_behavior", choice("drop"))],
        ),
        root(
            "polars.int_range",
            vec![("start", integer(0)), ("end", expression_arg(different()))],
        ),
        root(
            "polars.repeat",
            vec![("value", expression_arg(c().first())), ("n", integer(2))],
        ),
        root("polars.ones", vec![("n", expression_arg(different()))]),
        root("polars.zeros", vec![("n", expression_arg(different()))]),
        root(
            "polars.linear_space",
            vec![
                ("start", integer(0)),
                ("end", integer(1)),
                ("num_samples", expression_arg(different())),
            ],
        ),
        range("polars.date_range", DataType::Date, "1d"),
        range(
            "polars.datetime_range",
            DataType::Datetime(TimeUnit::Microseconds, None),
            "1d",
        ),
        range("polars.time_range", DataType::Time, "1ns"),
    ]
}

#[test]
fn each_call_that_decides_a_number_of_values_is_refused_where_it_gives_another_than_the_rows() {
    let keys = counted_keys();
    // Each call of the catalogue that decides a number of values has a key here.
    let listed: HashSet<&str> = keys.iter().map(|(id, _)| *id).collect();
    let counting: HashSet<&str> = entries()
        .iter()
        .filter(|entry| {
            [&[][..], &[("null_behavior", "drop")][..]]
                .iter()
                .any(|options| Counting::of(entry, options).is_some())
        })
        .map(|entry| entry.id().as_str())
        .collect();
    assert_eq!(listed, counting);
    for (id, key) in keys {
        let selected = run(unclassed().select([key.clone()]));
        assert_ne!(selected.height(), 4, "{id}");
        let values = if selected.height() == 1 {
            "value"
        } else {
            "values"
        };
        let case = format!(
            "The key `{}` gives {} {values} where the table has 4 rows.",
            selected.get_column_names()[0],
            selected.height()
        );
        for (step, grouped) in grouped_by(&unclassed(), &[key]) {
            for engine in [Engine::InMemory, Engine::Streaming] {
                let error = grouped
                    .clone()
                    .collect_with_engine(engine)
                    .map(drop)
                    .expect_err(id);
                assert_eq!(said(error), format!("{EACH_ROW} {case}"), "{step}: {id}");
            }
        }
    }
}

/// Four rows of two groups that alternate: the index `t` of 0 to 3, the values `v` of 1, 2, 4
/// and 8, and the key `g` of `a`, `b`, `a`, `b`.
fn grouped_table() -> LazyFrame {
    df!("t" => [0_i64, 1, 2, 3], "v" => [1_i64, 2, 4, 8], "g" => ["a", "b", "a", "b"])
        .expect("a table")
        .lazy()
}

/// `Expr.rolling` of `receiver` over the index `t`, given `given`.
fn rolling_of(receiver: Expr, given: Vec<(&str, Argument)>) -> Result<Expr, BuildError> {
    crate::startup::ensure();
    let mut given = given;
    given.push(("index_column", Argument::Columns(vec!["t".to_owned()])));
    method("Expr.rolling", receiver, &arguments("Expr.rolling", given))
}

/// The sums of `v` over the windows of `Expr.rolling` given `given`, in a `select`, in an `over`
/// of `g` and in the `agg` of a group by of `g`, the rows of each group in the order of the groups.
fn summed_by_rows(given: impl Fn() -> Vec<(&'static str, Argument)>) -> [Vec<i64>; 3] {
    let windowed = || rolling_of(col("v").sum(), given()).expect("an expression");
    let selected = run(grouped_table().select([windowed()]));
    let over = run(grouped_table().select([windowed().over([col("g")]).expect("a window")]));
    let grouped = run(grouped_table()
        .group_by_stable([col("g")])
        .agg([windowed()])
        .explode(
            cols(["v"]),
            polars::prelude::ExplodeOptions {
                empty_as_null: false,
                keep_nulls: false,
            },
        ));
    [&selected, &over, &grouped].map(|frame| integers(frame, "v"))
}

#[test]
fn a_rolling_expression_sums_each_side_of_closed_in_a_select_an_over_and_an_agg() {
    // The window of a row at `t` is `(t - 3, t]`. In a select it holds the rows from `t - 2` to
    // `t`: 0; 0, 1; 0, 1, 2; 1, 2, 3. In `over` and `agg`, only those of the row's group:
    // `a` holds the rows 0 and 2, `b` the rows 1 and 3. `agg` gives the values of `a`, then of
    // `b`.
    let right = || vec![("period", duration("3i"))];
    assert_eq!(
        summed_by_rows(right),
        [vec![1, 3, 7, 14], vec![1, 2, 5, 10], vec![1, 5, 2, 10]]
    );
    // `[t - 3, t)`: the row itself is out, and the row three before it is in.
    let left = || vec![("period", duration("3i")), ("closed", choice("left"))];
    assert_eq!(
        summed_by_rows(left),
        [vec![0, 1, 3, 7], vec![0, 0, 1, 2], vec![0, 1, 0, 2]]
    );
    // `[t - 3, t]`: both.
    let both = || vec![("period", duration("3i")), ("closed", choice("both"))];
    assert_eq!(
        summed_by_rows(both),
        [vec![1, 3, 7, 15], vec![1, 2, 5, 10], vec![1, 5, 2, 10]]
    );
    // `(t - 3, t)`: neither.
    let neither = || vec![("period", duration("3i")), ("closed", choice("none"))];
    assert_eq!(
        summed_by_rows(neither),
        [vec![0, 1, 3, 6], vec![0, 0, 1, 2], vec![0, 1, 0, 2]]
    );
}

#[test]
fn a_rolling_expression_places_each_window_at_its_offset_from_the_row() {
    // `(t, t + 2]`: the two rows after the row.
    let after = || vec![("period", duration("2i")), ("offset", duration("0i"))];
    assert_eq!(
        summed_by_rows(after),
        [vec![6, 12, 8, 0], vec![4, 8, 0, 0], vec![4, 0, 8, 0]]
    );
    // `(t - 1, t + 1]`: the row and the one after it.
    let around = || vec![("period", duration("2i")), ("offset", duration("-1i"))];
    assert_eq!(
        summed_by_rows(around),
        [vec![3, 6, 12, 8], vec![1, 2, 4, 8], vec![1, 4, 2, 8]]
    );
}

#[test]
fn a_rolling_expression_of_a_column_gives_the_values_of_each_window() {
    let listed = rolling_of(col("v"), vec![("period", duration("2i"))]).expect("an expression");
    let frame = run(grouped_table().select([listed]));
    let column = frame.column("v").expect("a column").list().expect("a list");
    let windows: Vec<Series> = (0..column.len())
        .map(|row| {
            column
                .get_as_series(row)
                .expect("a window")
                .with_name("".into())
        })
        .collect();
    let expected = [vec![1_i64], vec![1, 2], vec![2, 4], vec![4, 8]]
        .map(|values| Series::new("".into(), values));
    assert_eq!(windows.len(), expected.len());
    for (window, values) in windows.iter().zip(&expected) {
        assert!(window.equals(values), "{window:?} {values:?}");
    }
}

#[test]
fn a_rolling_expression_with_no_offset_takes_the_negated_period_as_python_does() {
    // Python gives `-+2i`, which Polars refuses as it parses it.
    let refused = rolling_of(col("v"), vec![("period", duration("+2i"))])
        .map(drop)
        .expect_err("an offset Polars does not parse");
    assert!(
        refused.to_string().contains("only a single plus sign"),
        "{refused}"
    );
    let too_long = rolling_of(
        col("v"),
        vec![("period", duration("99999999999999999999d"))],
    )
    .map(drop)
    .expect_err("amounts past an i64");
    assert!(too_long.to_string().contains("2^63 - 1"), "{too_long}");
}
