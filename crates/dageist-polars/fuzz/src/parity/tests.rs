//! What a comparison of the worker's answer with the in-process engine's lets pass, held to the
//! documents that say what order a value or a row has. None needs a worker: each is two answers
//! given by hand to the comparison the judge makes of them.

use dageist_engine_contract::{ColumnDescription, FirstValues, Preview};
use polars::prelude::DataFrame;
use serde_json::{Value, json};

use super::{LIMIT, Leniency, compare_first_values, compare_previews};
use crate::doc::{call, column, column_then, flag, many};
use crate::judge::{Case, Connections};

fn case_of(entry: &str, arguments: Value) -> Case {
    Case::of_step(entry, arguments, DataFrame::empty(), Connections::new())
        .expect("a document that reads")
}

/// The case of `select`ing `a` followed by `links`.
fn select_a(links: Vec<Value>) -> Case {
    case_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_then("a", links)]) }),
    )
}

/// The case of a group by `k` that finishes with `len`, with `maintain_order` as given.
fn group_by_k(maintain_order: Option<bool>) -> Case {
    let mut arguments = json!({ "by": many(vec![column("k")]) });
    if let Some(keep) = maintain_order {
        arguments["maintain_order"] = flag(keep);
    }
    Case::of_grouping(
        arguments,
        vec![call("LazyGroupBy.len", json!({}))],
        DataFrame::empty(),
        Connections::new(),
    )
    .expect("a document that reads")
}

/// The three calls that give their values in no fixed order unless the order is asked for, each
/// with the argument that asks for it.
fn unordered_calls() -> [(&'static str, Value); 3] {
    [
        ("Expr.mode", json!({ "maintain_order": flag(true) })),
        ("Expr.unique", json!({ "maintain_order": flag(true) })),
        ("Expr.value_counts", json!({ "sort": flag(true) })),
    ]
}

fn values(shown: &[&str], more: usize) -> FirstValues {
    FirstValues::new(
        shown.iter().map(|text| Some((*text).to_owned())).collect(),
        more,
    )
}

fn preview(rows: &[&[&str]]) -> Preview {
    Preview::new(
        vec![ColumnDescription::new("a".to_owned(), "str".to_owned())],
        rows.iter()
            .map(|row| row.iter().map(|text| Some((*text).to_owned())).collect())
            .collect(),
    )
}

/// What the comparison of the first values of a column says of the two answers.
fn first_values(case: &Case, expected: &FirstValues, found: &FirstValues) -> Result<(), String> {
    compare_first_values(expected, found, &mut Leniency::of(case))
}

fn previews(case: &Case, expected: &Preview, found: &Preview, kept: usize) -> Result<(), String> {
    compare_previews(expected, found, kept, &mut Leniency::of(case))
}

#[test]
fn values_in_an_order_the_document_pins_are_held_to_it() {
    for (entry, pinned) in unordered_calls() {
        let case = select_a(vec![call(entry, pinned)]);
        assert!(
            first_values(&case, &values(&["x", "y"], 0), &values(&["y", "x"], 0)).is_err(),
            "{entry} with its order asked for"
        );
        assert!(
            previews(
                &case,
                &preview(&[&["x"], &["y"]]),
                &preview(&[&["y"], &["x"]]),
                2
            )
            .is_err(),
            "the preview of {entry} with its order asked for"
        );
    }
}

#[test]
fn values_a_call_gives_in_no_fixed_order_may_come_in_another_order() {
    for entry in ["Expr.mode", "Expr.unique", "Expr.value_counts"] {
        for arguments in [json!({}), json!({ "maintain_order": flag(false) })] {
            // `maintain_order` is no parameter of `value_counts`, which has `sort`.
            let arguments = if entry == "Expr.value_counts" {
                json!({ "sort": flag(false) })
            } else {
                arguments
            };
            let case = select_a(vec![call(entry, arguments)]);
            let mut leniency = Leniency::of(&case);
            compare_first_values(
                &values(&["x", "y"], 0),
                &values(&["y", "x"], 0),
                &mut leniency,
            )
            .unwrap_or_else(|why| panic!("{entry}: {why}"));
            assert!(leniency.reordered, "{entry}");
        }
    }
}

#[test]
fn values_that_differ_beyond_their_order_are_a_difference() {
    let case = select_a(vec![call("Expr.unique", json!({}))]);
    assert!(first_values(&case, &values(&["x", "y"], 0), &values(&["x", "z"], 0)).is_err());
    assert!(
        previews(
            &case,
            &preview(&[&["x"], &["y"]]),
            &preview(&[&["x"], &["z"]]),
            2
        )
        .is_err()
    );
}

#[test]
fn values_a_call_gives_in_no_fixed_order_are_left_unchecked_where_only_some_are_shown() {
    let case = select_a(vec![call("Expr.unique", json!({}))]);
    let mut leniency = Leniency::of(&case);
    compare_first_values(
        &values(&["x", "y"], 3),
        &values(&["x", "z"], 3),
        &mut leniency,
    )
    .expect("a few of many values from a call that keeps no order");
    assert!(leniency.unchecked);
}

#[test]
fn rows_that_keep_their_order_are_held_to_it() {
    let case = select_a(vec![]);
    assert!(first_values(&case, &values(&["x", "y"], 0), &values(&["y", "x"], 0)).is_err());
    assert!(
        previews(
            &case,
            &preview(&[&["x"], &["y"]]),
            &preview(&[&["y"], &["x"]]),
            2
        )
        .is_err()
    );
    let beyond = LIMIT + 1;
    assert!(
        previews(
            &case,
            &preview(&[&["x"], &["y"]]),
            &preview(&[&["y"], &["x"]]),
            beyond
        )
        .is_err()
    );
}

#[test]
fn the_rows_of_a_group_by_that_keeps_no_order_may_come_in_another_order() {
    for maintain_order in [None, Some(false)] {
        let case = group_by_k(maintain_order);
        let mut leniency = Leniency::of(&case);
        compare_first_values(
            &values(&["x", "y"], 0),
            &values(&["y", "x"], 0),
            &mut leniency,
        )
        .unwrap_or_else(|why| panic!("{maintain_order:?}: {why}"));
        assert!(leniency.reordered, "{maintain_order:?}");
        previews(
            &case,
            &preview(&[&["x"], &["y"]]),
            &preview(&[&["y"], &["x"]]),
            2,
        )
        .unwrap_or_else(|why| panic!("{maintain_order:?}: {why}"));
    }
}

#[test]
fn the_rows_of_a_group_by_that_keeps_its_order_are_held_to_it() {
    let case = group_by_k(Some(true));
    assert!(first_values(&case, &values(&["x", "y"], 0), &values(&["y", "x"], 0)).is_err());
    assert!(
        previews(
            &case,
            &preview(&[&["x"], &["y"]]),
            &preview(&[&["y"], &["x"]]),
            2
        )
        .is_err()
    );
}
