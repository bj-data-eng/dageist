//! Native execution parity for equivalent authored and text documents.

use dageist_editor::document::Outcome;
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{EngineContext, Inputs, RequestContext, StepId, TimeZonePolicy};
use dageist_polars::InProcessEngine;
use dageist_text::read;
use polars::prelude::{DataFrame, NamedFrom, Series};

#[path = "../../../dageist-text/tests/support/editor_fixture.rs"]
mod editor_fixture;

dageist_polars::declare_polars_allocator!();

fn table() -> DataFrame {
    DataFrame::new(
        4,
        vec![
            Series::new("ordered_at".into(), [1_i64, 2, 3, 4]).into(),
            Series::new("customer_id".into(), ["a", "b", "a", "b"]).into(),
            Series::new("amount".into(), [10.0_f64, 20.0, 30.0, 40.0]).into(),
        ],
    )
    .expect("a table")
}

#[test]
fn a_step_read_from_text_runs_and_reports_as_the_same_step_made_in_the_editor() {
    let engine = InProcessEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let made = editor_fixture::previous_order(QuestionContext::new(&engine, &request));
    let text = "lf.with_columns(previous_order=pl.col(\"ordered_at\").shift(1).over(pl.col(\"customer_id\")))";
    let read = read(text, TimeZonePolicy::Validate).expect("read");
    let inputs = Inputs::new();
    let table = engine.working_rows_from_native(table());
    let context = EngineContext::new(&engine, &request);
    let from_text = read.run_on(&inputs, &table, context).expect("runs");
    let from_editor = made.run_on(&inputs, &table, context).expect("runs");
    assert!(
        matches!(from_text.steps()[0].outcome(), Outcome::Valid { .. }),
        "{from_text:?}"
    );
    assert_eq!(format!("{from_text:?}"), format!("{from_editor:?}"));
    let id = StepId::new("with_columns").expect("a name");
    let rows_from_text = read.rows(&inputs, &table, &id, 10, context).expect("rows");
    let rows_from_editor = made.rows(&inputs, &table, &id, 10, context).expect("rows");
    let rows_from_text = engine
        .working_rows_native(&rows_from_text)
        .expect("native rows from text");
    let rows_from_editor = engine
        .working_rows_native(&rows_from_editor)
        .expect("native rows from the editor");
    assert_eq!(rows_from_text, rows_from_editor);
    let previous_order = rows_from_text
        .column("previous_order")
        .expect("the column")
        .i64()
        .expect("whole numbers");
    let previous: Vec<Option<i64>> = (0..4).map(|row| previous_order.get(row)).collect();
    assert_eq!(previous, [None, None, Some(1), Some(2)]);
}
