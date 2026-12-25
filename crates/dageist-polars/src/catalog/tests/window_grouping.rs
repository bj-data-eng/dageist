//! The window groupings `rolling` and `group_by_dynamic`, built through the catalogue's own
//! functions and executed on a table small enough to write the answer by hand, as Python's
//! documentation of each call gives it. The released Python Polars gives the same values.

use polars::prelude::{DataFrame, DataType, IntoLazy, LazyFrame, SortMultipleOptions, col, df};

use crate::catalog::{Argument, Arguments, Build};
use dageist_catalog::entry;
use dageist_engine_contract::BuildError;

use super::build::{boolean, builder_for, choice, expression_arg, many, run};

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
