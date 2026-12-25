//! Executing a `concat` step: the rows it counts, and where one is refused.

use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{
    Inputs, Location, RefusalSource, Rule, RunCause, Segment, StepId, StepRows, TimeZonePolicy,
};
use polars::prelude::*;
use serde_json::{Value, json};

use crate::support::{
    RequestContext, document, engine_context, fixture_engine, step, working_rows,
};

/// Three rows of a key `k` and an integer `v`.
fn table() -> DataFrame {
    df!("k" => [1_i64, 2, 5], "v" => [1_i64, 2, 3]).expect("a table")
}

/// The run of `steps` on [`table`], with `others` connected as `t0`, `t1` and on.
fn run(others: &[DataFrame], steps: Vec<Value>) -> Report {
    let mut inputs = Inputs::new();
    for (at, other) in others.iter().enumerate() {
        let name = format!("t{at}");
        inputs
            .add_frame(
                &name,
                &name,
                &fixture_engine().frame_from_lazy(other.clone().lazy()),
            )
            .expect("a name once");
    }
    Document::read(&document(steps), TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &inputs,
            &working_rows(&table()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema")
}

fn concat(id: &str, items: &[&str], how: &str) -> Value {
    let items: Vec<Value> = items.iter().map(|name| json!({ "table": name })).collect();
    step(
        id,
        "polars.concat",
        json!({ "items": { "list": items }, "how": { "choice": how } }),
    )
}

#[test]
fn a_concat_counts_the_rows_of_the_tables_it_puts_below_the_step_table() {
    // Three rows of the table of the step and two of the other one: five rows are kept of the
    // three the step is given, and the step after it is given those five.
    let other = df!("k" => [7_i64, 8], "v" => [4_i64, 5]).expect("a table");
    let report = run(
        &[other],
        vec![
            concat("c", &["t0", "t0"], "vertical"),
            step("h", "LazyFrame.head", json!({ "n": { "integer": 6 } })),
        ],
    );
    let [joined, head] = report.steps() else {
        panic!("two steps")
    };
    let StepRows::Counted(rows) = joined.rows() else {
        panic!("{:?}", joined.rows())
    };
    assert_eq!((rows.received(), rows.kept()), (3, 7));
    let StepRows::Counted(rows) = head.rows() else {
        panic!("{:?}", head.rows())
    };
    assert_eq!((rows.received(), rows.kept()), (7, 6));
}

#[test]
fn a_table_that_a_rule_refuses_is_refused_at_its_item() {
    let swapped = df!("v" => [1_i64], "k" => [2_i64]).expect("a table");
    let report = run(
        &[table(), swapped],
        vec![concat("c", &["t0", "t1"], "vertical")],
    );
    let [refused] = report.steps() else {
        panic!("one step")
    };
    let Outcome::Refused(refusal) = refused.outcome() else {
        panic!("{:?}", refused.outcome())
    };
    let location = Location::of_step(0, Some(StepId::new("c").expect("an id")))
        .then(Segment::Parameter("items".to_owned()))
        .then(Segment::Item(1));
    assert_eq!(refusal.location(), &location);
    let RunCause::NotAllowed(said) = refusal.cause() else {
        panic!("{:?}", refusal.cause())
    };
    assert_eq!(
        said.source(),
        RefusalSource::Rule(Rule::VerticalConcatColumnsMatch)
    );
}
