//! Run a document over the timing corpus.

use dageist_editor::document::Document;
use dageist_engine_contract::{EngineContext, FileFormat, Inputs, RequestContext, TimeZonePolicy};
use dageist_engine_contract::{FrameColumns, FrameScans};
use dageist_polars::InProcessEngine;
use dageist_test_support::corpus::{timing_steps, timing_table};

#[test]
fn a_document_run_on_a_frame_gives_its_last_steps_table_or_no_table_when_a_step_stops() {
    let engine = InProcessEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let documents = engine
        .scan(
            &request,
            &timing_table("documents.parquet"),
            FileFormat::Parquet,
        )
        .unwrap();
    let none = Document::new(Vec::new()).unwrap();
    let report = none
        .run_frame(
            &Inputs::new(),
            &documents,
            EngineContext::new(&engine, &request),
        )
        .unwrap();
    let output = report.output().unwrap();
    assert_eq!(
        engine.columns(&request, &output).unwrap().len(),
        engine.columns(&request, &documents).unwrap().len()
    );
    // The corpus's steps join tables these inputs lack, so a step is refused.
    let steps = Document::read(timing_steps(), TimeZonePolicy::Validate).unwrap();
    let report = steps
        .run_frame(
            &Inputs::new(),
            &documents,
            EngineContext::new(&engine, &request),
        )
        .unwrap();
    assert!(report.output().is_none());
}
