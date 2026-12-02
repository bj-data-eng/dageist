//! Run a document over the adapter's original timing corpus.

use std::path::{Path, PathBuf};

use dageist_editor::document::Document;
use dageist_engine_contract::{
    Engine, EngineContext, FileFormat, Inputs, RequestContext, TimeZonePolicy,
};
use dageist_polars::InProcessEngine;

/// The file `name` of the timing corpus.
fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the adapter package")
        .join("tests")
        .join("corpus")
        .join("timing")
        .join(name)
}

#[test]
fn a_document_run_on_a_frame_gives_its_last_steps_table_or_nothing_when_a_step_stops() {
    let engine = InProcessEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let documents = engine
        .scan(&request, &corpus("documents.parquet"), FileFormat::Parquet)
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
    let steps = Document::read(
        &std::fs::read_to_string(corpus("steps.json")).unwrap(),
        TimeZonePolicy::Validate,
    )
    .unwrap();
    let report = steps
        .run_frame(
            &Inputs::new(),
            &documents,
            EngineContext::new(&engine, &request),
        )
        .unwrap();
    assert!(report.output().is_none());
}
