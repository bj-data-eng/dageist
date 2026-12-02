//! Scans the timing corpus through the adapter, checking its columns and working rows.

dageist_polars::declare_polars_allocator!();

use std::path::PathBuf;

use dageist_engine_contract::{ColumnDescription, Engine, FileFormat, RequestContext};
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
    let request = RequestContext::within(std::time::Duration::from_secs(60));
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
