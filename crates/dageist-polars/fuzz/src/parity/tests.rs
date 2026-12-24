//! What a comparison of the worker's answer with the in-process engine's lets pass, held to the
//! documents that say what order a value or a row has. The comparisons use answers given by
//! hand. The tests of worker termination also use a script that exits without speaking the
//! worker protocol.

use dageist_engine_contract::{ColumnDescription, EngineError, FirstValues, Preview};
use polars::prelude::DataFrame;
use serde_json::{Value, json};

use super::ending::Ending;
use super::order::{Columns, Freedom, Rows, Same};
use super::{
    Compared, Difference, Failure, LIMIT, Leniency, compare_first_values, compare_previews, order,
    second_judge, settle, settle_crashed,
};
use crate::doc::{
    boolean, call, column, column_then, columns as columns_named, integer, integer_literal, many,
    named, then,
};
use crate::judge::{Case, Connections, Depth};

fn case_of(entry: &str, arguments: Value) -> Case {
    Case::of_step(entry, arguments, DataFrame::empty(), Connections::new())
        .expect("a document that reads")
}

/// The case of `select`ing `a` followed by the methods `methods`.
fn select_a(methods: Vec<Value>) -> Case {
    case_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_then("a", methods)]) }),
    )
}

/// The case of a group by `k` that finishes with `len`, with `maintain_order` as given.
fn group_by_k(maintain_order: Option<bool>) -> Case {
    let mut arguments = json!({ "by": many(vec![column("k")]) });
    if let Some(keep) = maintain_order {
        arguments["maintain_order"] = boolean(keep);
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
        ("Expr.mode", json!({ "maintain_order": boolean(true) })),
        ("Expr.unique", json!({ "maintain_order": boolean(true) })),
        ("Expr.value_counts", json!({ "sort": boolean(true) })),
    ]
}

fn values(shown: &[&str], more: usize) -> FirstValues {
    FirstValues::new(
        shown
            .iter()
            .map(|string| Some((*string).to_owned()))
            .collect(),
        more,
    )
}

fn preview(rows: &[&[&str]]) -> Preview {
    Preview::new(
        vec![ColumnDescription::new("a".to_owned(), "str".to_owned())],
        rows.iter()
            .map(|row| {
                row.iter()
                    .map(|string| Some((*string).to_owned()))
                    .collect()
            })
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
        for arguments in [json!({}), json!({ "maintain_order": boolean(false) })] {
            // `maintain_order` is no parameter of `value_counts`, which has `sort`.
            let arguments = if entry == "Expr.value_counts" {
                json!({ "sort": boolean(false) })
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

#[test]
fn some_of_the_rows_of_a_table_that_keeps_no_order_are_rows_of_no_ones_choosing() {
    // Four of five rows are shown, and which four is the engine's: of rows in no order, the
    // ones the other shows may be others, which cannot be held, and are left unchecked.
    let case = group_by_k(None);
    let mut leniency = Leniency::of(&case);
    compare_first_values(
        0,
        &["a"],
        &[&values(&["x", "y"], 1)],
        &[&values(&["y", "z"], 1)],
        &mut leniency,
    )
    .unwrap_or_else(|why| panic!("{why}"));
    assert!(leniency.unchecked);
    // Where the order is kept the rows shown are the first, and others are a difference.
    let kept = group_by_k(Some(true));
    assert!(first_values(&kept, &values(&["x", "y"], 1), &values(&["y", "z"], 1)).is_err());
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
                .map(|column| {
                    column
                        .iter()
                        .map(|string| Some((*string).to_owned()))
                        .collect()
                })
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
    // An expression with no column at its root makes a column that has no name to be known by.
    let literal = select_all(vec![then(
        integer_literal(1),
        [call("Expr.mode", json!({}))],
    )]);
    assert_eq!(freedom_of(&literal).values, Columns::All);
}

#[test]
fn a_free_call_in_a_context_that_names_no_column_frees_every_column() {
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
        vec![call(
            "Expr.unique",
            json!({ "maintain_order": boolean(true) }),
        )],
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
            .map(|column| {
                column
                    .iter()
                    .map(|string| Some((*string).to_owned()))
                    .collect()
            })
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

fn update_on_k(maintain_order: Option<&str>) -> Case {
    let mut arguments =
        json!({ "other": { "table": "other" }, "on": many(vec![columns_named(&["k"])]) });
    if let Some(choice) = maintain_order {
        arguments["maintain_order"] = json!({ "choice": choice });
    }
    case_of("LazyFrame.update", arguments)
}

#[test]
fn the_rows_of_an_update_keep_their_order_unless_the_choice_is_none() {
    for choice in [
        None,
        Some("left"),
        Some("right"),
        Some("left_right"),
        Some("right_left"),
    ] {
        assert_eq!(
            freedom_of(&update_on_k(choice)).rows,
            Rows::Kept,
            "{choice:?}"
        );
    }
    assert_eq!(freedom_of(&update_on_k(Some("none"))).rows, Rows::Free);
}

fn merge_by(key: &[&str], maintain_order: Option<bool>) -> Case {
    let key = many(key.iter().map(|name| columns_named(&[name])).collect());
    let mut arguments = json!({ "other": { "table": "other" }, "key": key });
    if let Some(keep) = maintain_order {
        arguments["maintain_order"] = boolean(keep);
    }
    case_of("LazyFrame.merge_sorted", arguments)
}

#[test]
fn the_rows_of_a_merge_that_tie_on_its_keys_come_in_another_order_unless_the_order_is_kept() {
    for keys in [&["k"][..], &["k", "g"]] {
        let tied = Rows::Tied(keys.iter().map(|key| (*key).to_owned()).collect());
        for maintain_order in [None, Some(false)] {
            assert_eq!(
                freedom_of(&merge_by(keys, maintain_order)).rows,
                tied,
                "{keys:?} {maintain_order:?}"
            );
        }
        assert_eq!(
            freedom_of(&merge_by(keys, Some(true))).rows,
            Rows::Kept,
            "{keys:?}"
        );
    }
}

#[test]
fn the_values_of_top_k_and_bottom_k_are_in_no_order_polars_keeps() {
    for entry in ["Expr.top_k", "Expr.bottom_k"] {
        let case = select_a(vec![call(entry, json!({ "k": integer_literal(2) }))]);
        assert_eq!(
            freedom_of(&case).values,
            columns(&[("a", false)]),
            "{entry}"
        );
    }
}

/// What the document of a select of `a` and a call of `entry` leaves free, with the call written as
/// a `shuffle`: a document that the catalogue is not asked about, for the freedom a document leaves
/// is read of its JSON, so that what is held is the harness's reading of a seed and not an entry.
fn freedom_of_a_shuffle(entry: &str, arguments: Value) -> Freedom {
    let case = select_a(vec![call(entry, arguments)]);
    let text = case.document.write().replace(entry, "Expr.shuffle");
    Freedom::of_steps(&text).remove(0)
}

#[test]
fn the_values_of_a_shuffle_that_is_given_no_seed_are_in_no_order_polars_keeps() {
    assert_eq!(
        freedom_of_a_shuffle("Expr.reverse", json!({})).values,
        columns(&[("a", false)])
    );
}

#[test]
fn the_values_of_a_shuffle_that_is_given_a_seed_are_held_to_their_order() {
    // `rank` takes a seed, as `shuffle` does, so its document holds the argument as a seeded
    // `shuffle` writes it.
    assert_eq!(
        freedom_of_a_shuffle("Expr.rank", json!({ "seed": integer(1) })).values,
        columns(&[])
    );
}

/// What the document of a select of `a` and a call of `entry` leaves free, with the call written as
/// a sample: a document that the catalogue is not asked about, for the freedom a document leaves is
/// read of its JSON, so that what is held is the harness's reading of a seed and not an entry.
fn freedom_of_a_sample(entry: &str, arguments: Value) -> Freedom {
    let case = select_a(vec![call(entry, arguments)]);
    let text = case.document.write().replace(entry, "Expr.sample");
    Freedom::of_steps(&text).remove(0)
}

#[test]
fn the_values_of_a_sample_given_no_seed_are_left_unchecked_where_they_differ() {
    let freedom = freedom_of_a_sample("Expr.reverse", json!({}));
    assert_eq!(freedom.values, columns(&[("a", true)]));
    let own = |values: &[&str]| -> Vec<Option<String>> {
        values
            .iter()
            .map(|string| Some((*string).to_owned()))
            .collect()
    };
    let (expected, found) = (own(&["x", "y"]), own(&["x", "z"]));
    assert_eq!(
        order::compare(&freedom, &["a"], &[&expected], &[&found], true),
        Some(Same::Unchecked)
    );
    // The lengths of what is drawn still have to match.
    let shorter = own(&["x"]);
    assert_eq!(
        order::compare(&freedom, &["a"], &[&expected], &[&shorter], true),
        None
    );
}

#[test]
fn the_values_of_a_sample_given_a_seed_are_held_to_their_order() {
    let freedom = freedom_of_a_sample("Expr.rank", json!({ "seed": integer(1) }));
    assert_eq!(freedom.values, columns(&[]));
    let own = |values: &[&str]| -> Vec<Option<String>> {
        values
            .iter()
            .map(|string| Some((*string).to_owned()))
            .collect()
    };
    let (expected, found) = (own(&["x", "y"]), own(&["x", "z"]));
    assert_eq!(
        order::compare(&freedom, &["a"], &[&expected], &[&found], true),
        None
    );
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

// ---------------------------------------------------------------------------
// How a worker that ended did

const POLARS_PANIC: &[u8] = b"UserWarning: performance\n\
    dageist-polars-engine: panic: panicked at vendor/polars/crates/polars-arrow/src/temporal_conversions.rs:46:30:\n\
    out-of-range date\n";

#[test]
fn a_worker_that_exits_on_a_panic_in_the_source_of_polars_ended_on_a_panic_of_polars() {
    assert_eq!(
        Ending::of(Some(70), POLARS_PANIC),
        Ending::PolarsPanic {
            location: "vendor/polars/crates/polars-arrow/src/temporal_conversions.rs:46:30"
                .to_owned(),
            message: "out-of-range date".to_owned(),
        }
    );
    // The location is the same where the path is absolute.
    let absolute = b"dageist-polars-engine: panic: panicked at /home/someone/dageist/vendor/polars/crates/polars-expr/src/hash_keys.rs:255:9:\nassertion failed: df\n";
    assert!(Ending::of(Some(70), absolute).is_polars());
}

#[test]
fn windows_panic_paths_require_the_vendor_and_polars_components() {
    let polars = "panic: panicked at C:\\workspace\\vendor\\polars\\crates\\polars-core\\src\\lib.rs:1:2:\r\nmessage\r\n";
    assert!(Ending::of(Some(70), polars.as_bytes()).is_polars());
    let sibling =
        "panic: panicked at C:\\workspace\\other-vendor/polars/crates/a.rs:1:2:\nmessage\n";
    assert!(Ending::of(Some(70), sibling.as_bytes()).is_dageist_panic());
}

#[test]
fn a_worker_that_exits_on_a_panic_outside_the_source_of_polars_did_not_end_on_one_of_polars() {
    let dageist = b"dageist-polars-engine: panic: panicked at crates/dageist-polars/src/execution.rs:10:5:\nindex out of bounds\n";
    assert!(matches!(
        Ending::of(Some(70), dageist),
        Ending::OtherPanic { .. }
    ));
    // Only the location says whose panic it is: the words of the message may name Polars' source.
    let named = b"dageist-polars-engine: panic: panicked at crates/dageist-polars/src/execution.rs:10:5:\nno file vendor/polars/crates/a.rs\n";
    assert!(matches!(
        Ending::of(Some(70), named),
        Ending::OtherPanic { .. }
    ));
}

#[test]
fn a_worker_that_exits_in_another_way_than_on_a_panic_did_not_end_on_one() {
    // Another status, with the words of a panic of Polars printed.
    assert!(matches!(
        Ending::of(Some(1), POLARS_PANIC),
        Ending::Other {
            status: Some(1),
            ..
        }
    ));
    let access_violation = 0xC000_0005_u32.cast_signed();
    assert!(matches!(
        Ending::of(Some(access_violation), POLARS_PANIC),
        Ending::Other { status: Some(code), .. } if code == access_violation
    ));
    // The status of a panic, with none printed.
    assert!(matches!(
        Ending::of(Some(70), b"something else\n"),
        Ending::Other {
            status: Some(70),
            ..
        }
    ));
    // No status: the process was signalled or closed its output.
    assert!(matches!(
        Ending::of(None, b""),
        Ending::Other { status: None, .. }
    ));
}

/// The error of an engine whose worker is a script that prints `printed` and exits with `status`:
/// the error a client gives of a worker that ended, with no protocol spoken.
#[cfg(any(unix, windows))]
fn error_of_a_worker_that_ended(printed: &str, status: i32) -> EngineError {
    use dageist_engine_client::{EngineClient, WorkerLaunch};
    use dageist_engine_contract::{RequestContext, time_zone_policy};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    static SCRIPTS: AtomicUsize = AtomicUsize::new(0);
    let spill = std::env::temp_dir().join(format!(
        "dageist-parity-script-{}-{}",
        std::process::id(),
        SCRIPTS.fetch_add(1, Ordering::Relaxed)
    ));
    #[cfg(unix)]
    let (executable, arguments, environment) = (
        "/bin/sh".into(),
        vec![
            "-c".into(),
            format!("printf '%s' \"$1\" >&2; exit {status}").into(),
            "script".into(),
            printed.into(),
        ],
        Vec::new(),
    );
    #[cfg(windows)]
    let (executable, arguments, environment) = {
        use dageist_engine_contract::EnvironmentChange;
        use std::path::PathBuf;

        let powershell =
            PathBuf::from(std::env::var_os("SystemRoot").expect("Windows system root"))
                .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        // Keep the diagnostic out of the script and write its UTF-8 bytes without a newline.
        let script = format!(
            "$bytes = [Text.Encoding]::UTF8.GetBytes([string]$env:DAGEIST_PARITY_SCRIPT_STDERR); \
             [Console]::OpenStandardError().Write($bytes, 0, $bytes.Length); exit {status}"
        );
        (
            powershell,
            vec![
                "-NoLogo".into(),
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                script.into(),
            ],
            vec![EnvironmentChange::set(
                "DAGEIST_PARITY_SCRIPT_STDERR",
                printed,
            )],
        )
    };
    let client = EngineClient::new(WorkerLaunch {
        executable,
        arguments,
        environment,
        spill_root: spill.clone(),
        compatibility: dageist_catalog::compatibility_digest(),
        time_zone_policy: time_zone_policy(),
    })
    .expect("a client for a script");
    let error = client
        .readiness(&RequestContext::within(Duration::from_secs(30)))
        .expect_err("a script is no worker, and ends");
    drop(client);
    let _ = std::fs::remove_dir_all(&spill);
    error
}

#[cfg(any(unix, windows))]
#[test]
fn the_error_of_a_worker_that_ended_says_how_it_ended() {
    let polars = error_of_a_worker_that_ended(&String::from_utf8_lossy(POLARS_PANIC), 70);
    assert!(polars.is_engine_ended());
    assert!(Ending::of_error(&polars).is_some_and(|ending| ending.is_polars()));
    let diagnostic = "boom & 'quoted'\n\u{03b2}";
    let other = error_of_a_worker_that_ended(diagnostic, 3);
    assert_eq!(
        Ending::of_error(&other),
        Some(Ending::Other {
            status: Some(3),
            said: diagnostic.to_owned(),
        }),
        "{other:?}"
    );
}

#[cfg(any(unix, windows))]
#[test]
fn a_cell_the_worker_ended_on_alone_is_an_end_unless_dageists_own_code_panicked() {
    let ended =
        |printed: &str, status| Failure::Stopped(error_of_a_worker_that_ended(printed, status));
    let polars = String::from_utf8_lossy(POLARS_PANIC).into_owned();
    match settle(Err(ended(&polars, 70))) {
        Err(Difference::Ended(words)) => {
            assert!(words.contains("temporal_conversions.rs:46:30"), "{words}");
            assert!(words.contains("out-of-range date"), "{words}");
        }
        other => panic!("{:?}", other.map(|_| ())),
    }
    // A status other than a panic's, and a worker that printed none, are ends that say how the
    // worker ended: an abort, a fault or the end of the memory it is allowed leaves no panic.
    for (printed, status, said) in [(polars.as_str(), 1, "status 1"), ("", 70, "status 70")] {
        match settle(Err(ended(printed, status))) {
            Err(Difference::Ended(words)) => assert!(words.contains(said), "{words}"),
            other => panic!("{said}: {:?}", other.map(|_| ())),
        }
    }
    // A panic that is not in Polars' source is dageist's own fault, a plain difference.
    let dageist =
        "dageist-polars-engine: panic: panicked at crates/dageist-polars/src/a.rs:1:2:\nbroke\n";
    match settle(Err(ended(dageist, 70))) {
        Err(Difference::Differs(words)) => assert!(
            words.contains("a panic outside Polars at crates/dageist-polars/src/a.rs:1:2"),
            "{words}"
        ),
        other => panic!("{:?}", other.map(|_| ())),
    }
    // A worker that answered that Polars panicked, or was given up on, is an outcome of its own.
    match settle(Err(Failure::WorkerPanicked(
        "out-of-range date (at vendor/polars/a.rs:1:2)".to_owned(),
    ))) {
        Err(Difference::Panicked(words)) => assert!(words.contains("out-of-range date"), "{words}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    match settle(Err(Failure::NotAnswered)) {
        Err(Difference::NotAnswered(words)) => {
            assert_eq!(words, "Polars did not answer in 30 seconds");
        }
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert!(matches!(
        settle(Err(Failure::Differs("x".to_owned()))),
        Err(Difference::Differs(_))
    ));
    assert!(matches!(
        settle(Err(Failure::Panicked)),
        Ok(Compared::Panicked)
    ));
}

#[cfg(any(unix, windows))]
#[test]
fn a_cell_that_panicked_in_process_and_met_the_worker_is_counted_or_an_end_or_a_plain_difference() {
    let ended =
        |printed: &str, status| Failure::Stopped(error_of_a_worker_that_ended(printed, status));
    let polars = String::from_utf8_lossy(POLARS_PANIC).into_owned();
    // A panic of Polars is what the tally counts as the end the cell has, and no difference.
    match settle_crashed(Err(ended(&polars, 70))) {
        Ok(Compared::EndedOnPolars) => {}
        other => panic!("{:?}", other.map(|_| ())),
    }
    // Any other end keeps how the worker ended: its status and what it printed.
    for (printed, status, said) in [
        (polars.as_str(), 1, "status 1"),
        ("went wrong", 70, "\"went wrong\" printed"),
    ] {
        match settle_crashed(Err(ended(printed, status))) {
            Err(Difference::Ended(words)) => assert!(words.contains(said), "{said}: {words}"),
            other => panic!("{said}: {:?}", other.map(|_| ())),
        }
    }
    // A panic of dageist's own code is a difference that keeps the location of the panic and what
    // the worker printed.
    let dageist =
        "dageist-polars-engine: panic: panicked at crates/dageist-polars/src/a.rs:1:2:\nbroke\n";
    match settle_crashed(Err(ended(dageist, 70))) {
        Err(Difference::Differs(words)) => {
            assert!(words.contains("a cell that panicked in process"), "{words}");
            assert!(
                words.contains(
                    "a panic outside Polars at crates/dageist-polars/src/a.rs:1:2: broke"
                ),
                "{words}"
            );
        }
        other => panic!("{:?}", other.map(|_| ())),
    }
    // A worker that answers that Polars panicked on it is what the tally counts, and one that is
    // given up on is an outcome.
    assert!(matches!(
        settle_crashed(Err(Failure::WorkerPanicked("x".to_owned()))),
        Ok(Compared::PanickedToo)
    ));
    assert!(matches!(
        settle_crashed(Err(Failure::NotAnswered)),
        Err(Difference::NotAnswered(_))
    ));
    assert!(matches!(
        settle_crashed(Ok(Compared::Same)),
        Ok(Compared::Answered)
    ));
    assert!(matches!(
        settle_crashed(Err(Failure::Differs("x".to_owned()))),
        Err(Difference::Differs(_))
    ));
}

fn sort_on(by: Value, maintain_order: Option<bool>) -> Case {
    let mut arguments = json!({ "by": many(vec![by]) });
    if let Some(keep) = maintain_order {
        arguments["maintain_order"] = boolean(keep);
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
            .map(|column| {
                column
                    .iter()
                    .map(|string| Some((*string).to_owned()))
                    .collect()
            })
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
    // The rows that tie on `k` swap positions.
    assert_eq!(
        compare(
            expected,
            &[&["1", "1", "2", "3"], &["b", "a", "c", "d"]],
            true
        ),
        Some(Same::SortReordered)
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
fn a_sort_that_keeps_the_order_it_found_is_held_to_it_and_a_sort_on_an_expression_has_rows_it_does_not_read()
 {
    assert_eq!(
        freedom_of(&sort_on(column("k"), Some(true))).rows,
        Rows::Kept
    );
    let expression = then(column("k"), [call("Expr.abs", json!({}))]);
    assert_eq!(freedom_of(&sort_on(expression, None)).rows, Rows::Unread);
}

#[test]
fn rows_a_sort_on_an_expression_gives_in_another_order_are_not_counted_as_a_group_bys() {
    let expression = then(column("k"), [call("Expr.abs", json!({}))]);
    let sorted = freedom_of(&sort_on(expression, None));
    let own = |strings: &[&str]| -> Vec<Option<String>> {
        strings
            .iter()
            .map(|string| Some((*string).to_owned()))
            .collect()
    };
    let (expected, found) = (own(&["1", "2", "3"]), own(&["3", "1", "2"]));
    assert_eq!(
        order::compare(&sorted, &["k"], &[&expected], &[&found], true),
        Some(Same::SortReordered)
    );
    // The rows of a group by are the ones that are counted as a group by's.
    let grouped = freedom_of(&group_by_k(None));
    assert_eq!(
        order::compare(&grouped, &["k"], &[&expected], &[&found], true),
        Some(Same::RowsReordered)
    );
}

#[test]
fn the_worker_is_not_asked_of_a_sample_with_replacement_past_what_is_asked() {
    use dageist_editor::document::Document;
    use polars::prelude::{NamedFrom, Series};

    // The worker is a second way to ask Polars of a case, and no run asks for it; the guard stands
    // here as a net. 1,001 values, which is past 16 times what the sample follows, and a fraction
    // of 3.5, which is past 3, on three rows are held by it and are few enough to ask if it were
    // not wired.
    let working =
        DataFrame::new(3, vec![Series::new("a".into(), [1_i64, 2, 3]).into()]).expect("a table");
    for entry in ["Expr.sample", "Expr.list.sample"] {
        for size in [
            ("n", integer_literal(1_001)),
            ("fraction", crate::doc::float_literal(3.5)),
        ] {
            let arguments = json!({ size.0: size.1, "with_replacement": boolean(true) });
            let text = crate::doc::document(vec![crate::doc::step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![column_then("a", vec![call(entry, arguments)])]) }),
            )]);
            let case = Case {
                document: Document::read(&text, crate::asked_policy()).expect("a document"),
                working: working.clone(),
                connections: Connections::new(),
            };
            let second = second_judge(&case, Depth::Execution, false);
            assert_eq!(
                second.words,
                crate::doc::SAMPLE_NOT_ASKED,
                "{entry} {}",
                size.0
            );
            assert!(second.differs.is_none());
        }
    }
}

#[test]
fn the_worker_is_not_asked_of_a_range_past_what_is_asked() {
    use dageist_editor::document::Document;
    use polars::prelude::{NamedFrom, Series};

    // As for a sample: the guard stands here as a net. 40,000 values a row on three rows are just
    // past what the guard holds, and few enough to make if it were not wired.
    let working =
        DataFrame::new(3, vec![Series::new("a".into(), [1_i64, 2, 3]).into()]).expect("a table");
    let arguments = json!({ "start": integer_literal(0), "end": integer_literal(40_000) });
    let text = crate::doc::document(vec![crate::doc::step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![crate::doc::expression_from(
            call("polars.int_ranges", arguments),
            Vec::new(),
        )]) }),
    )]);
    let case = Case {
        document: Document::read(&text, crate::asked_policy()).expect("a document"),
        working,
        connections: Connections::new(),
    };
    let second = second_judge(&case, Depth::Execution, false);
    assert_eq!(second.words, crate::doc::RANGE_NOT_ASKED);
    assert!(second.differs.is_none());
}

#[test]
fn the_worker_is_not_asked_of_a_repeat_by_past_what_is_asked() {
    use dageist_editor::document::Document;
    use polars::prelude::{NamedFrom, Series};

    // As for a range: the guard stands here as a net. 400,000 values a row on three rows are just
    // past what the guard holds, and few enough to make if it were not wired.
    let working =
        DataFrame::new(3, vec![Series::new("a".into(), [1_i64, 2, 3]).into()]).expect("a table");
    let text = crate::doc::document(vec![crate::doc::step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![crate::doc::expression_from(
            crate::doc::column_call("a"),
            vec![call("Expr.repeat_by", json!({ "by": integer_literal(400_000) }))],
        )]) }),
    )]);
    let case = Case {
        document: Document::read(&text, crate::asked_policy()).expect("a document"),
        working,
        connections: Connections::new(),
    };
    let second = second_judge(&case, Depth::Execution, false);
    assert_eq!(second.words, crate::doc::REPEAT_NOT_ASKED);
    assert!(second.differs.is_none());
}

#[test]
fn the_worker_is_not_asked_of_a_shape_past_what_is_asked() {
    use dageist_editor::document::Document;
    use polars::prelude::{NamedFrom, Series};

    // As for a range: the guard stands here as a net. 3,334 rows of a zero dimension, which three
    // rows make 10,002 values, are just past what the guard holds, and few enough to make if it
    // were not wired.
    let working =
        DataFrame::new(3, vec![Series::new("a".into(), [1_i64, 2, 3]).into()]).expect("a table");
    let dimensions = json!({ "list": [{ "integer": 3_334 }, { "integer": 0 }] });
    for method in [
        call("Expr.reshape", json!({ "dimensions": dimensions })),
        call("Expr.hist", json!({ "bin_count": { "integer": 3_334 } })),
    ] {
        let text = crate::doc::document(vec![crate::doc::step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![crate::doc::expression_from(
                crate::doc::column_call("a"),
                vec![method],
            )]) }),
        )]);
        let case = Case {
            document: Document::read(&text, crate::asked_policy()).expect("a document"),
            working: working.clone(),
            connections: Connections::new(),
        };
        let second = second_judge(&case, Depth::Execution, false);
        assert_eq!(second.words, crate::doc::SHAPE_NOT_ASKED);
        assert!(second.differs.is_none());
    }
}
