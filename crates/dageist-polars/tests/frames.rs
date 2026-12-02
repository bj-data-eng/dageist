//! Scans the timing corpus through the adapter, checking its columns and working rows.

use dageist_engine_contract::{FrameColumns, FrameRows, FrameScans};
dageist_polars::declare_polars_allocator!();

use dageist_engine_contract::{ColumnDescription, FileFormat, RequestContext};
use dageist_polars::InProcessEngine;
use dageist_test_support::corpus::timing_table;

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
        .scan(
            &request,
            &timing_table("documents.parquet"),
            FileFormat::Parquet,
        )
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
        .scan(
            &request,
            &timing_table("holidays.parquet"),
            FileFormat::Parquet,
        )
        .unwrap();
    assert_eq!(
        names(engine.columns(&request, &holidays).unwrap()),
        ["date: Date"]
    );
}
