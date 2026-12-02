// Included in the integration test root to keep the subprocess names exact.

use dageist_editor::allowed::Literal;
use dageist_editor::document::Document;
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{TimeZonePolicy, EngineContext, Inputs, RequestContext, StepId};
use dageist_polars::InProcessEngine;
use dageist_polars::polars_types::from_polars_schema;
use polars::prelude::IntoLazy;
use serde_json::json;

use startup_fixture::{plan_variables, small_table, sql_resolves};
use support::in_fresh_process;

fn document(steps: serde_json::Value) -> Document {
    Document::read(&json!({ "version": 1, "steps": steps }).to_string(), TimeZonePolicy::Validate).expect("a document")
}

fn sorted_by_a() -> Document {
    let by = json!({ "many": [{ "expression": { "start": {
        "entry": "polars.col",
        "arguments": { "name": { "columns": ["a"] } },
    }, "then": [] } }] });
    document(
        json!([{ "id": "sort", "call": { "entry": "LazyFrame.sort", "arguments": { "by": by } } }]),
    )
}

#[test]
fn running_a_document_starts_polars() {
    in_fresh_process("running_a_document_starts_polars", plan_variables, || {
        let engine = InProcessEngine::new();
        let request = RequestContext::within(std::time::Duration::from_secs(3600));
        sorted_by_a()
            .run_frame(
                &Inputs::new(),
                &engine.frame_from_lazy(small_table().lazy()),
                EngineContext::new(&engine, &request),
            )
            .expect("the document runs");
        sql_resolves();
    });
}

#[test]
fn collecting_the_rows_of_a_step_starts_polars() {
    in_fresh_process(
        "collecting_the_rows_of_a_step_starts_polars",
        plan_variables,
        || {
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(3600));
            let through = StepId::new("sort").expect("an id");
            let rows = sorted_by_a()
                .rows(
                    &Inputs::new(),
                    &engine.working_rows_from_native(small_table()),
                    &through,
                    10,
                    EngineContext::new(&engine, &request),
                )
                .expect("the rows");
            assert_eq!(
                engine
                    .working_rows_native(&rows)
                    .expect("native rows")
                    .height(),
                3
            );
            sql_resolves();
        },
    );
}

#[test]
fn walking_a_step_that_names_another_table_starts_polars() {
    in_fresh_process(
        "walking_a_step_that_names_another_table_starts_polars",
        plan_variables,
        || {
            let key = |name: &str| {
                json!({ "many": [{ "expression": { "start": {
                    "entry": "polars.col",
                    "arguments": { "name": { "columns": [name] } },
                }, "then": [] } }] })
            };
            let join = document(json!([{ "id": "join", "call": {
                "entry": "LazyFrame.join",
                "arguments": {
                    "other": { "table": "other" },
                    "left_on": key("a"),
                    "right_on": key("a"),
                },
            } }]));
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(3600));
            let mut inputs = Inputs::new();
            inputs
                .add_frame(
                    "other",
                    "Other",
                    &engine.frame_from_lazy(small_table().lazy()),
                )
                .expect("an input");
            let step = &join.steps()[0];
            let walk = step
                .walk(
                    0,
                    &from_polars_schema(small_table().schema()),
                    &inputs.facts(&engine, &request),
                    QuestionContext::new(&engine, &request),
                )
                .expect("the in-process engine answers");
            assert_eq!(walk.refusal(), None);
            sql_resolves();
        },
    );
}

#[test]
fn working_out_the_class_of_a_literal_starts_polars() {
    in_fresh_process(
        "working_out_the_class_of_a_literal_starts_polars",
        plan_variables,
        || {
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(3600));
            assert!(
                Literal::Integer(1)
                    .class(QuestionContext::new(&engine, &request))
                    .expect("the in-process engine answers")
                    .is_some()
            );
            sql_resolves();
        },
    );
}
