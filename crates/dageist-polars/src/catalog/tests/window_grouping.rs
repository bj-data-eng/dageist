//! The window grouping `rolling`, built through the catalogue's own functions and executed on a
//! table small enough to write the answer by hand, as Python's documentation of each call gives
//! it.

use polars::prelude::{DataFrame, DataType, IntoLazy, LazyFrame, SortMultipleOptions, col, df};

use crate::catalog::{Argument, Arguments, Build};
use dageist_catalog::entry;
use dageist_engine_contract::BuildError;

use super::build::{builder_for, choice, expression_arg, many, run};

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
