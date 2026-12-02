//! Compare native blocks with text returned by an editor preview of the same Parquet data.

#[path = "../../../tests/support/block_text_fixture.rs"]
mod fixture;

use dageist_editor::document::Document;
use dageist_engine_contract::{EngineContext, Inputs, RequestContext, StepId, TimeZonePolicy};
use dageist_polars::InProcessEngine;
use polars::prelude::*;

use fixture::{Folder, blocks, cells_of, write_table};

/// The preview of every row of `frame` as the step document writes it, found
/// through a step that selects every column.
fn preview_of(frame: &DataFrame) -> Vec<(String, Vec<Option<String>>)> {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let engine = InProcessEngine::new();
    let context = EngineContext::new(&engine, &request);
    let fields: Vec<String> = frame
        .get_column_names()
        .iter()
        .map(|name| {
            format!(
                r#"{{"expression":{{"start":{{"entry":"polars.col","arguments":{{"name":{{"columns":["{name}"]}}}}}},"then":[]}}}}"#
            )
        })
        .collect();
    let text = format!(
        r#"{{"version":1,"steps":[{{"id":"all","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"many":[{}]}}}}}}}}]}}"#,
        fields.join(",")
    );
    let preview = Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .preview(
            &Inputs::new(),
            &engine.working_rows_from_native(frame.clone()),
            &StepId::new("all").expect("an id"),
            frame.height(),
            context,
        )
        .expect("the preview");
    preview
        .columns()
        .iter()
        .enumerate()
        .map(|(at, column)| {
            (
                column.name().to_owned(),
                preview.rows().iter().map(|row| row[at].clone()).collect(),
            )
        })
        .collect()
}

#[test]
fn a_cell_of_every_dtype_class_reads_as_the_preview_writes_it() {
    let folder = Folder::new("preview");
    write_table(&folder);
    // What the preview works on is what Parquet gives back, so a dtype that
    // Parquet turns into another one is previewed as the other.
    let stored = LazyFrame::scan_parquet(
        PlRefPath::try_from_path(&folder.path.join("table.parquet")).expect("a path"),
        ScanArgsParquet::default(),
    )
    .and_then(LazyFrame::collect)
    .expect("the file is read");
    let preview = preview_of(&stored);

    for (served, block) in blocks(&folder) {
        assert_eq!(block.width(), preview.len(), "{served}");
        for (name, expected) in &preview {
            assert_eq!(&cells_of(&block, name), expected, "{name} in {served}");
        }
    }
}
