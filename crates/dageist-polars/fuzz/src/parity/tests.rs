//! What a comparison of the worker's answer with the in-process engine's lets pass, held to the
//! documents that say what order a value or a row has. None needs a worker: each is two answers
//! given by hand to the comparison the judge makes of them.

use dageist_engine_contract::{ColumnDescription, FirstValues, Preview};
use polars::prelude::DataFrame;
use serde_json::{Value, json};

use super::order::{Columns, Freedom, Rows, Same};
use super::{LIMIT, Leniency, compare_first_values, compare_previews, order};
use crate::doc::{call, column, column_then, flag, many, named, then, whole};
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
    compare_first_values(0, &["a"], &[expected], &[found], &mut Leniency::of(case))
}

fn previews(case: &Case, expected: &Preview, found: &Preview, kept: usize) -> Result<(), String> {
    compare_previews(0, expected, found, kept, &mut Leniency::of(case))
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
                0,
                &["a"],
                &[&values(&["x", "y"], 0)],
                &[&values(&["y", "x"], 0)],
                &mut leniency,
            )
            .unwrap_or_else(|why| panic!("{entry}: {why}"));
            assert!(leniency.values_reordered, "{entry}");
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
        0,
        &["a"],
        &[&values(&["x", "y"], 3)],
        &[&values(&["x", "z"], 3)],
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
            0,
            &["a"],
            &[&values(&["x", "y"], 0)],
            &[&values(&["y", "x"], 0)],
            &mut leniency,
        )
        .unwrap_or_else(|why| panic!("{maintain_order:?}: {why}"));
        assert!(leniency.rows_reordered, "{maintain_order:?}");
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

fn freedom_of(case: &Case) -> Freedom {
    Freedom::of_steps(&case.document.write()).remove(0)
}

/// The columns a free call feeds, each with whether a call follows the free call.
fn columns(names: &[(&str, bool)]) -> Columns {
    Columns::Named(
        names
            .iter()
            .map(|(name, followed)| ((*name).to_owned(), *followed))
            .collect(),
    )
}

fn select_all(items: Vec<Value>) -> Case {
    case_of("LazyFrame.select", json!({ "exprs": many(items) }))
}

#[test]
fn only_the_column_a_free_call_feeds_is_free() {
    let case = select_all(vec![
        column_then("a", vec![call("Expr.unique", json!({}))]),
        column("b"),
    ]);
    assert_eq!(freedom_of(&case).values, columns(&[("a", false)]));
    assert_eq!(freedom_of(&case).rows, Rows::Kept);
    // The other column is held to its order.
    let freedom = freedom_of(&case);
    let swapped = |names: &[&str], expected: &[&[&str]], found: &[&[&str]]| {
        let own = |columns: &[&[&str]]| -> Vec<Vec<Option<String>>> {
            columns
                .iter()
                .map(|column| column.iter().map(|text| Some((*text).to_owned())).collect())
                .collect()
        };
        let (expected, found) = (own(expected), own(found));
        order::compare(
            &freedom,
            names,
            &expected.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            &found.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            true,
        )
    };
    assert_eq!(
        swapped(
            &["a", "b"],
            &[&["x", "y"], &["1", "2"]],
            &[&["y", "x"], &["1", "2"]]
        ),
        Some(Same::ValuesReordered)
    );
    assert_eq!(
        swapped(
            &["a", "b"],
            &[&["x", "y"], &["1", "2"]],
            &[&["x", "y"], &["2", "1"]]
        ),
        None
    );
}

#[test]
fn a_column_that_a_name_says_is_the_one_a_free_call_feeds() {
    let named = case_of(
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![
            ("out", column_then("a", vec![call("Expr.mode", json!({}))])),
            ("kept", column("a")),
        ]) }),
    );
    assert_eq!(freedom_of(&named).values, columns(&[("out", false)]));
    // An expression that starts on no column makes a column that has no name to be known by.
    let literal = select_all(vec![then(whole(1), [call("Expr.mode", json!({}))])]);
    assert_eq!(freedom_of(&literal).values, Columns::All);
}

#[test]
fn a_free_call_in_a_place_that_names_no_column_frees_every_column() {
    let case = case_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![column_then("a", vec![call("Expr.mode", json!({}))])]) }),
    );
    assert_eq!(freedom_of(&case).values, Columns::All);
}

#[test]
fn a_call_asked_for_its_order_frees_no_column() {
    let case = select_all(vec![column_then(
        "a",
        vec![call("Expr.unique", json!({ "maintain_order": flag(true) }))],
    )]);
    assert_eq!(freedom_of(&case).values, columns(&[]));
}

#[test]
fn the_values_a_group_by_aggregates_with_a_free_call_are_the_free_columns_of_its_rows() {
    let case = Case::of_grouping(
        json!({ "by": many(vec![column("k")]) }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "named_aggs": named(vec![("out", column_then("v", vec![call("Expr.unique", json!({}))]))]) }),
        )],
        DataFrame::empty(),
        Connections::new(),
    )
    .expect("a document that reads");
    let freedom = freedom_of(&case);
    assert_eq!(freedom.rows, Rows::Free);
    assert_eq!(freedom.values, columns(&[("out", false)]));
}

#[test]
fn a_group_by_has_its_rows_whole_so_a_value_does_not_move_to_another_group() {
    let case = group_by_k(None);
    let freedom = freedom_of(&case);
    let rows = |columns: &[&[&str]]| -> Vec<Vec<Option<String>>> {
        columns
            .iter()
            .map(|column| column.iter().map(|text| Some((*text).to_owned())).collect())
            .collect()
    };
    let compare = |expected: &[&[&str]], found: &[&[&str]]| {
        let (expected, found) = (rows(expected), rows(found));
        order::compare(
            &freedom,
            &["k", "len"],
            &expected.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            &found.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            true,
        )
    };
    let expected: &[&[&str]] = &[&["x", "y", "z"], &["1", "2", "3"]];
    assert_eq!(
        compare(expected, &[&["z", "x", "y"], &["3", "1", "2"]]),
        Some(Same::RowsReordered)
    );
    // The same keys and counts, each count with another key.
    assert_eq!(
        compare(expected, &[&["x", "y", "z"], &["2", "1", "3"]]),
        None
    );
}

fn join_on_k(maintain_order: Option<&str>) -> Case {
    let mut arguments = json!({
        "other": { "table": "other" },
        "left_on": many(vec![column("k")]),
        "right_on": many(vec![column("rk")]),
    });
    if let Some(choice) = maintain_order {
        arguments["maintain_order"] = json!({ "choice": choice });
    }
    case_of("LazyFrame.join", arguments)
}

#[test]
fn the_rows_of_a_join_are_free_unless_a_choice_keeps_an_order() {
    for choice in [None, Some("none")] {
        assert_eq!(
            freedom_of(&join_on_k(choice)).rows,
            Rows::Free,
            "{choice:?}"
        );
    }
    for choice in ["left", "right", "left_right", "right_left"] {
        assert_eq!(
            freedom_of(&join_on_k(Some(choice))).rows,
            Rows::Kept,
            "{choice}"
        );
    }
}

#[test]
fn the_values_of_top_k_and_bottom_k_are_in_no_order_polars_keeps() {
    for entry in ["Expr.top_k", "Expr.bottom_k"] {
        let case = select_a(vec![call(entry, json!({ "k": whole(2) }))]);
        assert_eq!(
            freedom_of(&case).values,
            columns(&[("a", false)]),
            "{entry}"
        );
    }
}

#[test]
fn values_a_call_picks_of_those_a_free_call_gives_are_left_unchecked_and_values_it_does_not_are_held()
 {
    let picked = select_a(vec![
        call("Expr.unique", json!({})),
        call("Expr.first", json!({})),
    ]);
    assert_eq!(freedom_of(&picked).values, columns(&[("a", true)]));
    let mut leniency = Leniency::of(&picked);
    compare_first_values(
        0,
        &["a"],
        &[&values(&["x"], 0)],
        &[&values(&["y"], 0)],
        &mut leniency,
    )
    .expect("a value picked of values in no order");
    assert!(leniency.unchecked);
}

#[test]
fn the_elements_of_a_list_a_free_call_gives_may_come_in_another_order() {
    let case = select_a(vec![call("Expr.mode", json!({}))]);
    let mut leniency = Leniency::of(&case);
    compare_first_values(
        0,
        &["a"],
        &[&values(&["[{1,1}, {null,1}]", "[[1, 3], null]"], 0)],
        &[&values(&["[{null,1}, {1,1}]", "[null, [3, 1]]"], 0)],
        &mut leniency,
    )
    .expect("the same elements in lists");
    assert!(leniency.values_reordered && !leniency.unchecked);
    assert!(
        first_values(&case, &values(&["[1, 2]"], 0), &values(&["[1, 3]"], 0)).is_err(),
        "lists that hold other elements"
    );
}

fn sort_on(by: Value, maintain_order: Option<bool>) -> Case {
    let mut arguments = json!({ "by": many(vec![by]) });
    if let Some(keep) = maintain_order {
        arguments["maintain_order"] = flag(keep);
    }
    case_of("LazyFrame.sort", arguments)
}

#[test]
fn the_rows_of_a_sort_keep_the_order_of_its_keys_and_only_the_rows_that_tie_come_in_another() {
    let case = sort_on(column("k"), None);
    let freedom = freedom_of(&case);
    assert_eq!(freedom.rows, Rows::Tied(vec!["k".to_owned()]));
    let own = |columns: &[&[&str]]| -> Vec<Vec<Option<String>>> {
        columns
            .iter()
            .map(|column| column.iter().map(|text| Some((*text).to_owned())).collect())
            .collect()
    };
    let compare = |expected: &[&[&str]], found: &[&[&str]], complete: bool| {
        let (expected, found) = (own(expected), own(found));
        order::compare(
            &freedom,
            &["k", "v"],
            &expected.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            &found.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            complete,
        )
    };
    let expected: &[&[&str]] = &[&["1", "1", "2", "3"], &["a", "b", "c", "d"]];
    // The rows that tie on `k` swap places.
    assert_eq!(
        compare(
            expected,
            &[&["1", "1", "2", "3"], &["b", "a", "c", "d"]],
            true
        ),
        Some(Same::RowsReordered)
    );
    // A row that is in the run of another key is not a tie.
    assert_eq!(
        compare(
            expected,
            &[&["1", "1", "2", "3"], &["a", "c", "b", "d"]],
            true
        ),
        None
    );
    // The keys are not in the order they were sorted in.
    assert_eq!(
        compare(
            expected,
            &[&["1", "2", "1", "3"], &["a", "c", "b", "d"]],
            true
        ),
        None
    );
}

#[test]
fn a_sort_that_keeps_the_order_it_found_is_held_to_it_and_a_sort_on_an_expression_has_free_rows() {
    assert_eq!(
        freedom_of(&sort_on(column("k"), Some(true))).rows,
        Rows::Kept
    );
    let expression = then(column("k"), [call("Expr.abs", json!({}))]);
    assert_eq!(freedom_of(&sort_on(expression, None)).rows, Rows::Free);
}
