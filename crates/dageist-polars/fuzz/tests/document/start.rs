//! A query that starts from an empty table: what its steps give, count and preview, on the
//! engine's empty table.
//!
//! Every expected cell is worked out by hand: the table of the start has zero columns and zero
//! rows, and each step after a `select` works on the rows that the `select` makes.

use dageist_editor::document::{Document, Outcome, Report, Start};
use dageist_engine_contract::{
    FrameRows, FrameScans, Inputs, Preview, StepId, StepRows, TimeZonePolicy, WorkingRows,
};
use polars::prelude::*;
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_call, col_then, column_argument, document, engine_context,
    expression_from, fixture_engine, integer_literal, many, named, step,
};

fn request() -> RequestContext {
    RequestContext::within(std::time::Duration::from_secs(3600))
}

/// The document of `steps` that starts from an empty table.
fn from_empty(steps: Vec<Value>) -> Document {
    Document::read(&document(steps), TimeZonePolicy::Validate)
        .expect("a document")
        .with_start(Start::Empty)
        .expect("an empty table has no identifier")
}

/// The engine's empty table, as the rows that a run counts and previews.
fn empty_rows() -> WorkingRows {
    let engine = fixture_engine();
    let frame = engine.empty_frame(&request()).expect("the empty table");
    engine
        .working_rows(&request(), &frame, 10_000, &|| false)
        .expect("the empty table is read")
        .expect("its rows")
}

/// A table of the keys `k` 0 and 2 with the word `w` of each, which a join brings in.
fn inputs() -> Inputs {
    let other = df!("k" => [0_i64, 2], "w" => ["even", "two"]).expect("a table");
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame_from_lazy(other.lazy()),
        )
        .expect("a name once");
    inputs
}

fn run(steps: Vec<Value>) -> Report {
    from_empty(steps)
        .run_on(&inputs(), &empty_rows(), engine_context(&request()))
        .expect("the empty table has a schema")
}

fn preview(steps: Vec<Value>, through: &str) -> Preview {
    from_empty(steps)
        .preview(
            &inputs(),
            &empty_rows(),
            &StepId::new(through).expect("an id"),
            10,
            engine_context(&request()),
        )
        .expect("the rows")
}

fn cells(preview: &Preview) -> Vec<Vec<Option<&str>>> {
    preview
        .rows()
        .iter()
        .map(|row| row.iter().map(Option::as_deref).collect())
        .collect()
}

fn columns(preview: &Preview) -> Vec<(&str, &str)> {
    preview
        .columns()
        .iter()
        .map(|column| (column.name(), column.dtype()))
        .collect()
}

/// The rows each step was given and gave.
fn counted(report: &Report) -> Vec<(usize, usize)> {
    report
        .steps()
        .iter()
        .map(|step| match step.rows() {
            StepRows::Counted(rows) => (rows.received(), rows.kept()),
            other => panic!("{}: {other:?}, {:?}", step.id(), step.outcome()),
        })
        .collect()
}

/// `k`, the integers 0 to 3.
fn four_keys() -> Value {
    step(
        "keys",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![(
            "k",
            expression_from(
                call("polars.int_range", json!({
                    "start": integer_literal(0),
                    "end": integer_literal(4),
                })),
                vec![],
            ),
        )]) }),
    )
}

#[test]
fn a_select_on_the_empty_table_makes_the_rows_that_the_steps_after_it_work_on() {
    let steps = vec![
        four_keys(),
        step(
            "double",
            "LazyFrame.with_columns",
            json!({ "named_exprs": named(vec![(
                "d",
                col_then("k", vec![call("Expr.add", json!({ "other": column_argument("k") }))]),
            )]) }),
        ),
        step(
            "some",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![col_then(
                "k",
                vec![call("Expr.gt", json!({ "other": integer_literal(0) }))],
            )]) }),
        ),
        step(
            "join",
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "on": many(vec![column_argument("k")]),
                "how": { "choice": "left" },
                "maintain_order": { "choice": "left" },
            }),
        ),
        step(
            "last_first",
            "LazyFrame.sort",
            json!({ "by": many(vec![column_argument("k")]), "descending": { "boolean": true } }),
        ),
    ];
    let report = run(steps.clone());
    assert!(report.source().columns().is_empty());
    assert_eq!(counted(&report), [(0, 4), (4, 4), (4, 3), (3, 3), (3, 3)]);
    let rows = preview(steps, "last_first");
    assert_eq!(
        columns(&rows),
        [("k", "Int64"), ("d", "Int64"), ("w", "String")]
    );
    assert_eq!(
        cells(&rows),
        [
            [Some("3"), Some("6"), None],
            [Some("2"), Some("4"), Some("two")],
            [Some("1"), Some("2"), None],
        ]
    );
}

#[test]
fn a_date_range_on_the_empty_table_is_a_table_of_dates_that_a_group_by_counts() {
    let day = |day: i64| {
        expression_from(
            call(
                "polars.date",
                json!({
                    "year": integer_literal(2026),
                    "month": integer_literal(1),
                    "day": integer_literal(day),
                }),
            ),
            vec![],
        )
    };
    let dates = step(
        "dates",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![(
            "day",
            expression_from(
                call("polars.date_range", json!({ "start": day(30), "end": day(31) })),
                vec![],
            ),
        )]) }),
    );
    let rows = preview(vec![dates.clone()], "dates");
    assert_eq!(columns(&rows), [("day", "Date")]);
    assert_eq!(cells(&rows), [[Some("2026-01-30")], [Some("2026-01-31")]]);

    let count = json!({
        "id": "count",
        "call": call("LazyFrame.group_by", json!({})),
        "methods": [call("LazyGroupBy.len", json!({}))],
    });
    let report = run(vec![dates.clone(), count.clone()]);
    assert_eq!(counted(&report), [(0, 2), (2, 1)]);
    assert_eq!(cells(&preview(vec![dates, count], "count")), [[Some("2")]]);
}

#[test]
fn with_columns_on_the_empty_table_gives_no_row_and_len_gives_zero() {
    let constant = step(
        "add",
        "LazyFrame.with_columns",
        json!({ "named_exprs": named(vec![("one", integer_literal(1))]) }),
    );
    let report = run(vec![constant.clone()]);
    assert_eq!(counted(&report), [(0, 0)]);
    let rows = preview(vec![constant], "add");
    assert_eq!(columns(&rows), [("one", "Int32")]);
    assert!(cells(&rows).is_empty());

    let length = step(
        "length",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(call("polars.len", json!({})), vec![])]) }),
    );
    assert_eq!(cells(&preview(vec![length], "length")), [[Some("0")]]);
}

#[test]
fn a_select_of_no_column_gives_a_table_that_the_step_after_it_selects_from() {
    let nothing = step(
        "nothing",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(call("polars.all", json!({})), vec![])]) }),
    );
    let one = step(
        "one",
        "LazyFrame.select",
        json!({ "exprs": many(vec![integer_literal(7)]) }),
    );
    let report = run(vec![nothing.clone(), one.clone()]);
    assert_eq!(counted(&report), [(0, 0), (0, 1)]);
    assert_eq!(cells(&preview(vec![nothing, one], "one")), [[Some("7")]]);
}

#[test]
fn a_step_that_reads_a_column_of_the_empty_table_is_refused_where_the_run_reaches_it() {
    let report = run(vec![step(
        "read",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(col_call("k"), vec![])]) }),
    )]);
    let [read] = report.steps() else {
        panic!("one step")
    };
    assert!(
        matches!(read.outcome(), Outcome::Refused(_)),
        "{:?}",
        read.outcome()
    );
}
