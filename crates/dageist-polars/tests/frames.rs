//! Tables a graph's nodes give: the timing corpus's tables scanned from their
//! files, and a document run on a scanned table giving the table its last step
//! gives.

dageist_polars::declare_polars_allocator!();

use std::path::PathBuf;

use dageist_editor::document::Document;
use dageist_engine_contract::{
    ColumnDescription, Engine, EngineContext, FileFormat, Inputs, RequestContext,
};
use dageist_polars::InProcessEngine;

/// The file `name` of the timing corpus.
fn corpus(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("corpus")
        .join("timing")
        .join(name)
}

fn names(columns: Vec<ColumnDescription>) -> Vec<String> {
    columns
        .iter()
        .map(|column| format!("{}: {}", column.name(), column.dtype()))
        .collect()
}

#[test]
fn the_corpus_tables_scan_from_their_files_with_their_columns_and_rows() {
    let engine = InProcessEngine::new();
    let request = RequestContext::local();
    let documents = engine
        .scan(&request, &corpus("documents.parquet"), FileFormat::Parquet)
        .unwrap();
    assert_eq!(
        names(engine.columns(&request, &documents).unwrap()),
        [
            "document_id: String",
            "timestamp: Datetime(us)",
            "step_to: String",
            "owner: String",
            "row_days: Int64",
        ]
    );
    let rows = engine
        .working_rows(&request, &documents, 100, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(engine.working_rows_native(&rows).unwrap().height(), 7);
    let holidays = engine
        .scan(&request, &corpus("holidays.parquet"), FileFormat::Parquet)
        .unwrap();
    assert_eq!(
        names(engine.columns(&request, &holidays).unwrap()),
        ["date: Date"]
    );
}

#[test]
fn a_document_run_on_a_frame_gives_its_last_steps_table_or_nothing_when_a_step_stops() {
    let engine = InProcessEngine::new();
    let request = RequestContext::local();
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
    let steps = Document::read(&std::fs::read_to_string(corpus("steps.json")).unwrap()).unwrap();
    let report = steps
        .run_frame(
            &Inputs::new(),
            &documents,
            EngineContext::new(&engine, &request),
        )
        .unwrap();
    assert!(report.output().is_none());
}
