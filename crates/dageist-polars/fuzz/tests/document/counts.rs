//! What a run on the working window counts: the rows each step kept of those
//! it received, the first values of the columns it added, and which columns it
//! added or replaced. Every expected value is worked out by hand from the
//! seven document rows, whose `row_days` are 0, 2, 2, 0, 2, 2, 1 in the order
//! they are held.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    fixture_engine, integer_literal, many, named, native_rows, step, working_rows,
};
use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{Change, ColumnChange, Counted, StepRows, TimeZonePolicy};
use polars::prelude::IntoLazy;
use serde_json::json;

use crate::documents::{documents, inputs, storyboard_text};

fn run_on(text: &str) -> Report {
    Document::read(text, TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &inputs(),
            &working_rows(&documents()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the documents have a schema")
}

fn counted<'a>(report: &'a Report, id: &str) -> &'a Counted {
    let reported = report
        .steps()
        .iter()
        .find(|step| step.id().as_str() == id)
        .unwrap_or_else(|| panic!("no step {id}"));
    match reported.rows() {
        StepRows::Counted(count) => count,
        other => panic!("step {id} is not counted: {other:?}"),
    }
}

fn changes<'a>(report: &'a Report, id: &str) -> &'a [ColumnChange] {
    let reported = report
        .steps()
        .iter()
        .find(|step| step.id().as_str() == id)
        .unwrap_or_else(|| panic!("no step {id}"));
    match reported.outcome() {
        Outcome::Valid { changes, .. } => changes,
        other => panic!("step {id} is not valid: {other:?}"),
    }
}

fn named_changes(changes: &[ColumnChange]) -> Vec<(&str, Change)> {
    changes
        .iter()
        .map(|change| (change.name(), change.change()))
        .collect()
}

/// The first values of the column `name` that `count` holds.
fn first_of<'a>(count: &'a Counted, name: &str) -> (Vec<Option<&'a str>>, usize) {
    let found = count
        .first()
        .iter()
        .find(|column| column.name() == name)
        .unwrap_or_else(|| panic!("no first values of {name}"));
    (
        found
            .values()
            .shown()
            .iter()
            .map(Option::as_deref)
            .collect(),
        found.values().more(),
    )
}

fn with_columns(id: &str, entries: Vec<(&str, serde_json::Value)>) -> serde_json::Value {
    step(
        id,
        "LazyFrame.with_columns",
        json!({ "named_exprs": named(entries) }),
    )
}

/// `row_days > 1`, which is true for the rows that waited more than a day.
fn slow() -> serde_json::Value {
    col_then(
        "row_days",
        vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
    )
}

#[test]
fn a_filter_keeps_the_rows_that_pass_of_the_rows_it_received() {
    let report = run_on(&document(vec![step(
        "slow",
        "LazyFrame.filter",
        json!({ "predicates": many(vec![slow()]) }),
    )]));
    // Four of the seven rows have more than one day.
    let count = counted(&report, "slow");
    assert_eq!((count.received(), count.kept()), (7, 4));
    assert!(count.first().is_empty());
    assert!(changes(&report, "slow").is_empty());
}

#[test]
fn a_step_is_given_the_rows_the_step_before_kept() {
    let report = run_on(&document(vec![
        step(
            "slow",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![slow()]) }),
        ),
        step(
            "late",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![expression_from(
                call("polars.col", json!({ "name": { "columns": ["document_id"] } })),
                vec![call("Expr.eq", json!({ "other": expression_from(
                    call("polars.lit", json!({ "value": { "string": "A-1001" } })),
                    vec![],
                ) }))],
            )]) }),
        ),
        step(
            "sorted",
            "LazyFrame.sort",
            json!({ "by": many(vec![column_argument("timestamp")]) }),
        ),
    ]));
    // Of the four rows with more than one day, two are A-1001's: the rows at
    // 03-05 and 03-09.
    let counts: Vec<(usize, usize)> = ["slow", "late", "sorted"]
        .iter()
        .map(|id| {
            let count = counted(&report, id);
            (count.received(), count.kept())
        })
        .collect();
    assert_eq!(counts, [(7, 4), (4, 2), (2, 2)]);
}

#[test]
fn the_first_values_of_an_added_column_are_written_as_strings_with_how_many_follow() {
    let report = run_on(&document(vec![with_columns("add", vec![("slow", slow())])]));
    assert_eq!(
        named_changes(changes(&report, "add")),
        [("slow", Change::Added)]
    );
    // The first four of seven, in the order the rows are held.
    assert_eq!(
        first_of(counted(&report, "add"), "slow"),
        (
            vec![Some("false"), Some("true"), Some("true"), Some("false")],
            3
        )
    );
}

#[test]
fn a_null_among_the_first_values_has_no_string() {
    let report = run_on(&document(vec![with_columns(
        "earlier",
        vec![(
            "earlier_days",
            col_then(
                "row_days",
                vec![call("Expr.shift", json!({ "n": integer_literal(1) }))],
            ),
        )],
    )]));
    assert_eq!(
        first_of(counted(&report, "earlier"), "earlier_days"),
        (vec![None, Some("0"), Some("2"), Some("2")], 3)
    );
}

#[test]
fn a_column_with_fewer_values_than_are_shown_has_none_following() {
    let report = run_on(&document(vec![
        step(
            "slow",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![slow()]) }),
        ),
        with_columns("add", vec![("slow", slow())]),
    ]));
    assert_eq!(
        first_of(counted(&report, "add"), "slow"),
        (vec![Some("true"); 4], 0)
    );
}

#[test]
fn a_column_a_step_writes_is_replaced_even_when_its_dtype_is_the_same() {
    let report = run_on(&document(vec![with_columns(
        "again",
        vec![("owner", column_argument("owner")), ("slow", slow())],
    )]));
    // `owner` stays the string it was, and is the step's own; `slow` is new.
    assert_eq!(
        named_changes(changes(&report, "again")),
        [("owner", Change::Replaced), ("slow", Change::Added)]
    );
}

#[test]
fn a_column_that_takes_another_dtype_is_replaced() {
    let report = run_on(&document(vec![with_columns(
        "flag",
        vec![("row_days", slow())],
    )]));
    assert_eq!(
        named_changes(changes(&report, "flag")),
        [("row_days", Change::Replaced)]
    );
}

#[test]
fn a_select_of_columns_it_was_given_changes_none() {
    let report = run_on(&document(vec![step(
        "pick",
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_argument("owner"), column_argument("document_id")]) }),
    )]));
    assert!(changes(&report, "pick").is_empty());
    let count = counted(&report, "pick");
    assert_eq!((count.received(), count.kept()), (7, 7));
}

#[test]
fn a_rename_adds_the_new_name() {
    let report = run_on(&document(vec![step(
        "rename",
        "LazyFrame.rename",
        json!({ "mapping": { "pairs": [[{ "columns": ["document_id"] }, { "string": "document" }]] } }),
    )]));
    assert_eq!(
        named_changes(changes(&report, "rename")),
        [("document", Change::Added)]
    );
    assert_eq!(
        first_of(counted(&report, "rename"), "document").0[0],
        Some("A-1002")
    );
}

#[test]
fn a_join_adds_the_columns_of_the_other_table() {
    let report = run_on(&document(vec![step(
        "sla",
        "LazyFrame.join",
        json!({
            "other": { "table": "step_sla" },
            "left_on": many(vec![column_argument("step_to")]),
            "right_on": many(vec![column_argument("step")]),
            "how": { "choice": "left" },
            // Polars may reorder the rows of a join unless it is told not to.
            "maintain_order": { "choice": "left" },
        }),
    )]));
    // The key `step` is joined to `step_to`, so it is not another column.
    assert_eq!(
        named_changes(changes(&report, "sla")),
        [("sla_days", Change::Added)]
    );
    let count = counted(&report, "sla");
    assert_eq!((count.received(), count.kept()), (7, 7));
    // The days each row's step may take: Intake 1, Pending 2, Complete 3, Intake 1, then
    // Review 1, Complete 3 and Review 1.
    assert_eq!(
        first_of(count, "sla_days"),
        (vec![Some("1"), Some("2"), Some("3"), Some("1")], 3)
    );
}

#[test]
fn a_pivot_adds_a_column_for_each_value_and_keeps_a_row_for_each_key() {
    let report = run_on(&storyboard_text());
    assert_eq!(
        named_changes(changes(&report, "pivot")),
        [
            ("Intake", Change::Added),
            ("Review", Change::Added),
            ("Pending", Change::Added),
            ("Complete", Change::Added),
        ]
    );
    let count = counted(&report, "pivot");
    // Two documents, from seven rows.
    assert_eq!((count.received(), count.kept()), (7, 2));
    // The sort puts A-1001 first, and A-1002 never reached Pending, so it has
    // no days there.
    assert_eq!(first_of(count, "Intake"), (vec![Some("0"), Some("0")], 0));
    assert_eq!(first_of(count, "Review"), (vec![Some("1"), Some("2")], 0));
    assert_eq!(first_of(count, "Pending"), (vec![Some("2"), None], 0));
}

#[test]
fn every_step_of_a_run_is_counted_as_the_rows_after_it_are() {
    let text = storyboard_text();
    let report = run_on(&text);
    let steps = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let mut before = documents().height();
    for reported in report.steps() {
        let count = counted(&report, reported.id().as_str());
        let rows = steps
            .rows(
                &inputs(),
                &working_rows(&documents()),
                reported.id(),
                1_000,
                engine_context(&RequestContext::within(std::time::Duration::from_secs(
                    3600,
                ))),
            )
            .expect("the rows after the step");
        assert_eq!(count.received(), before, "{}", reported.id());
        assert_eq!(
            count.kept(),
            native_rows(&rows).height(),
            "{}",
            reported.id()
        );
        before = count.kept();
    }
}

#[test]
fn a_run_that_reads_no_rows_counts_none() {
    let report = Document::read(&storyboard_text(), TimeZonePolicy::Validate)
        .expect("a document")
        .run_frame(
            &inputs(),
            &fixture_engine().frame_from_lazy(documents().lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the documents have a schema");
    assert!(
        report
            .steps()
            .iter()
            .all(|step| matches!(step.rows(), StepRows::NotCounted))
    );
}

#[test]
fn a_step_polars_refuses_is_not_counted_and_nor_are_the_steps_after_it() {
    let report = run_on(&document(vec![
        step(
            "sort",
            "LazyFrame.sort",
            json!({ "by": many(vec![column_argument("document_id")]) }),
        ),
        with_columns(
            "total",
            vec![(
                "total",
                col_then("document_id", vec![call("Expr.sum", json!({}))]),
            )],
        ),
        with_columns("after", vec![("days", column_argument("row_days"))]),
    ]));
    assert_eq!(counted(&report, "sort").kept(), 7);
    for id in ["total", "after"] {
        let reported = report
            .steps()
            .iter()
            .find(|step| step.id().as_str() == id)
            .expect("a step");
        assert!(matches!(reported.rows(), StepRows::NotCounted), "{id}");
    }
}

#[test]
fn a_step_polars_resolves_but_cannot_execute_fails_and_the_steps_after_it_name_it() {
    // A `Datetime` offset by a string column is a `Datetime` by its schema, whatever the string is,
    // and fails at execution where a string is no duration. The tables measured durations, so the
    // walk allows it.
    let report = run_on(&document(vec![
        with_columns(
            "date",
            vec![(
                "day",
                col_then(
                    "timestamp",
                    vec![call(
                        "Expr.dt.offset_by",
                        json!({ "by": column_argument("document_id") }),
                    )],
                ),
            )],
        ),
        with_columns("after", vec![("again", column_argument("row_days"))]),
        with_columns("later", vec![("once_more", column_argument("row_days"))]),
    ]));
    let rows: Vec<&StepRows> = report.steps().iter().map(|step| step.rows()).collect();
    assert!(matches!(rows[0], StepRows::Failed(_)), "{:?}", rows[0]);
    // Each step after it was not run on the rows, and says which step failed there: the first one,
    // not the step before it.
    for (at, reported) in rows.iter().enumerate().skip(1) {
        assert!(
            matches!(reported, StepRows::NotReached { failed } if failed.as_str() == "date"),
            "{at}: {reported:?}"
        );
    }
    // The schema still holds: the report says it is valid.
    assert!(matches!(report.steps()[0].outcome(), Outcome::Valid { .. }));
}

#[test]
fn a_step_after_a_failure_that_is_refused_says_why_it_is_refused_and_is_not_counted() {
    let report = run_on(&document(vec![
        with_columns(
            "date",
            vec![(
                "day",
                col_then(
                    "timestamp",
                    vec![call(
                        "Expr.dt.offset_by",
                        json!({ "by": column_argument("document_id") }),
                    )],
                ),
            )],
        ),
        with_columns(
            "total",
            vec![(
                "total",
                col_then("document_id", vec![call("Expr.sum", json!({}))]),
            )],
        ),
    ]));
    assert!(matches!(report.steps()[0].rows(), StepRows::Failed(_)));
    assert!(matches!(report.steps()[1].outcome(), Outcome::Refused(_)));
    assert!(matches!(report.steps()[1].rows(), StepRows::NotCounted));
}

/// A step of `entry` that writes the columns `named` and gives the unnamed expressions `bare`.
fn writing(
    entry: &str,
    entries: Vec<(&str, serde_json::Value)>,
    bare: Vec<serde_json::Value>,
) -> String {
    document(vec![step(
        "write",
        entry,
        json!({ "exprs": many(bare), "named_exprs": named(entries) }),
    )])
}

#[test]
fn a_column_a_step_computes_is_replaced_by_with_columns_and_by_select_alike() {
    // `row_days` shifted is an integer again, so only what the step writes says it changed.
    let shifted = || {
        col_then(
            "row_days",
            vec![call("Expr.shift", json!({ "n": integer_literal(1) }))],
        )
    };
    for entry in ["LazyFrame.with_columns", "LazyFrame.select"] {
        let report = run_on(&writing(entry, vec![("row_days", shifted())], vec![]));
        assert_eq!(
            named_changes(changes(&report, "write")),
            [("row_days", Change::Replaced)],
            "{entry}"
        );
    }
}

#[test]
fn a_column_a_step_gives_back_as_it_is_called_is_changed_by_neither() {
    // `col("owner")` alone passes the column on as it is; no step writes it.
    for entry in ["LazyFrame.with_columns", "LazyFrame.select"] {
        let report = run_on(&writing(entry, vec![], vec![column_argument("owner")]));
        assert!(changes(&report, "write").is_empty(), "{entry}");
    }
}

#[test]
fn a_column_a_step_gives_under_its_own_name_is_replaced_by_with_columns_and_by_select_alike() {
    for entry in ["LazyFrame.with_columns", "LazyFrame.select"] {
        let report = run_on(&writing(
            entry,
            vec![("owner", column_argument("owner"))],
            vec![],
        ));
        assert_eq!(
            named_changes(changes(&report, "write")),
            [("owner", Change::Replaced)],
            "{entry}"
        );
    }
}

#[test]
fn several_columns_chosen_by_name_are_passed_on_by_neither() {
    let report = run_on(&document(vec![step(
        "pick",
        "LazyFrame.with_columns",
        json!({ "exprs": many(vec![expression_from(
            call("polars.col", json!({ "name": { "columns": ["owner", "document_id"] } })),
            vec![],
        )]) }),
    )]));
    assert!(changes(&report, "pick").is_empty());
}

#[test]
fn a_name_written_twice_is_refused_by_polars_for_both_steps_before_any_name_is_resolved() {
    let shifted = || {
        col_then(
            "row_days",
            vec![call("Expr.shift", json!({ "n": integer_literal(1) }))],
        )
    };
    for entry in ["LazyFrame.with_columns", "LazyFrame.select"] {
        let report = run_on(&writing(entry, vec![("row_days", slow())], vec![shifted()]));
        let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
            panic!("{entry}: not refused");
        };
        assert!(
            refusal.cause().to_string().contains("duplicate"),
            "{entry}: {refusal}"
        );
        assert!(matches!(report.steps()[0].rows(), StepRows::NotCounted));
    }
}

#[test]
fn the_first_values_of_every_step_are_the_first_rows_the_preview_gives_for_it() {
    // The preview collects one plan up to the step; the run collects each step from the one
    // before. They agree, including after the join, which is told to keep the order of the
    // documents: Polars does not promise any order for a join that is not.
    let text = storyboard_text();
    let report = run_on(&text);
    let steps = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    for reported in report.steps() {
        let count = counted(&report, reported.id().as_str());
        let preview = steps
            .preview(
                &inputs(),
                &working_rows(&documents()),
                reported.id(),
                1_000,
                engine_context(&RequestContext::within(std::time::Duration::from_secs(
                    3600,
                ))),
            )
            .expect("the preview");
        for column in count.first() {
            let at = preview
                .columns()
                .iter()
                .position(|candidate| candidate.name() == column.name())
                .unwrap_or_else(|| panic!("{}: no column {}", reported.id(), column.name()));
            let rows: Vec<Option<&str>> = preview
                .rows()
                .iter()
                .map(|row| row[at].as_deref())
                .collect();
            let shown: Vec<Option<&str>> = column
                .values()
                .shown()
                .iter()
                .map(Option::as_deref)
                .collect();
            assert_eq!(
                shown,
                rows[..shown.len()],
                "{} {}",
                reported.id(),
                column.name()
            );
            assert_eq!(
                column.values().more(),
                rows.len() - shown.len(),
                "{} {}",
                reported.id(),
                column.name()
            );
        }
    }
}
