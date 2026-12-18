//! Opens generated Parquet files as a stored table and compares the blocks it
//! reads from disk with the same rows read whole by Polars.

dageist_polars::declare_polars_allocator!();

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use dageist_engine_contract::sample::DOCUMENT_COLUMNS;
use dageist_engine_contract::{Block, SampleSpec};
use dageist_polars::{ParquetTable, generate_documents};
use polars::prelude::*;

/// Enough keys to need a second file, so blocks can cross a file boundary.
const SPEC: SampleSpec = SampleSpec {
    keys: 25_040,
    filler_columns: 0,
};

struct StoredSample {
    _root: SampleRoot,
    path: PathBuf,
    /// The first file's rows followed by the second's, read whole.
    whole: DataFrame,
    first_file_rows: usize,
}

impl StoredSample {
    fn generate(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("dageist-stored-{}-{name}", std::process::id()));
        fs::create_dir(&root).expect("an owned temporary root");
        let root = SampleRoot(root);
        let path = root.0.join("published");
        let files = generate_documents(
            &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(600)),
            &path,
            SPEC,
        )
        .expect("the sample is generated");
        assert_eq!(files.len(), 2, "the sample spans two files");
        let mut frames = files.iter().map(|file| {
            LazyFrame::scan_parquet(
                PlRefPath::try_from_path(file).expect("a file path"),
                ScanArgsParquet::default(),
            )
            .and_then(LazyFrame::collect)
            .expect("the file is read whole")
        });
        let first = frames.next().expect("a first file");
        let second = frames.next().expect("a second file");
        let first_file_rows = first.height();
        let whole = first.vstack(&second).expect("the files share a schema");
        Self {
            _root: root,
            path,
            whole,
            first_file_rows,
        }
    }
}

struct SampleRoot(PathBuf);

impl Drop for SampleRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_ipc(block: Block) -> DataFrame {
    IpcStreamReader::new(Cursor::new(block.into_ipc()))
        .finish()
        .expect("the bytes are an Arrow IPC stream")
}

/// `frame` as the blocks carry it: every cell written by Polars as a
/// string, a null as a missing cell.
fn as_string(frame: &DataFrame) -> DataFrame {
    let columns = frame
        .columns()
        .iter()
        .map(|column| {
            let cells: Vec<Option<String>> = (0..frame.height())
                .map(|row| {
                    let value = column.get(row).expect("a value");
                    (!value.is_null()).then(|| value.str_value().into_owned())
                })
                .collect();
            Column::new(column.name().clone(), cells)
        })
        .collect();
    DataFrame::new_infer_height(columns).expect("a frame of strings")
}

#[test]
fn stored_table_reports_the_rows_and_columns_of_every_file() {
    let sample = StoredSample::generate("shape");

    let table = ParquetTable::open(&sample.path).expect("the table opens");

    assert_eq!(table.height(), sample.whole.height());
    let names: Vec<&str> = table
        .columns()
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    assert_eq!(names, DOCUMENT_COLUMNS);
}

#[test]
fn block_across_a_file_boundary_matches_the_rows_read_whole() {
    let sample = StoredSample::generate("boundary");
    let table = ParquetTable::open(&sample.path).expect("the table opens");
    let columns = ["document_id", "timestamp", "step_to"];
    let offset = sample.first_file_rows - 6;

    let block = read_ipc(
        table
            .block(offset, 15, &columns.map(str::to_owned))
            .expect("the block is read"),
    );

    let expected = sample
        .whole
        .select(columns)
        .expect("the columns exist")
        .slice((offset as i64, 15));
    assert_eq!(block.height(), 15);
    assert!(block.equals_missing(&as_string(&expected)));
}

#[test]
fn block_with_no_columns_named_holds_every_column() {
    let sample = StoredSample::generate("all");
    let table = ParquetTable::open(&sample.path).expect("the table opens");

    let block = read_ipc(table.block(40, 25, &[]).expect("the block is read"));

    assert!(block.equals_missing(&as_string(&sample.whole.slice((40_usize, 25)))));
}

#[test]
fn block_out_of_bounds_holds_only_the_rows_that_exist() {
    let sample = StoredSample::generate("end");
    let table = ParquetTable::open(&sample.path).expect("the table opens");
    let columns = ["document_id".to_owned()];

    let last = read_ipc(
        table
            .block(table.height() - 3, 50, &columns)
            .expect("the last rows are read"),
    );
    let beyond = read_ipc(
        table
            .block(table.height() + 10, 50, &columns)
            .expect("an empty block is still written"),
    );

    assert_eq!(last.height(), 3);
    assert_eq!(beyond.height(), 0);
    assert_eq!(beyond.width(), 1);
}

#[test]
fn unknown_column_is_an_invalid_request() {
    let sample = StoredSample::generate("unknown");
    let table = ParquetTable::open(&sample.path).expect("the table opens");

    let error = table
        .block(0, 10, &["no_such_column".to_owned()])
        .expect_err("an unknown column is refused");

    assert!(error.is_invalid_request());
}

#[test]
fn column_named_twice_is_an_invalid_request() {
    let sample = StoredSample::generate("twice");
    let table = ParquetTable::open(&sample.path).expect("the table opens");

    let error = table
        .block(0, 10, &["document_id".to_owned(), "document_id".to_owned()])
        .expect_err("a repeated column is refused");

    assert!(error.is_invalid_request());
}

#[test]
fn directory_without_parquet_files_does_not_open() {
    let path = std::env::temp_dir().join(format!("dageist-stored-{}-empty", std::process::id()));
    fs::create_dir_all(&path).expect("an empty directory");

    let opened = ParquetTable::open(&path);

    let _ = fs::remove_dir_all(&path);
    assert!(opened.is_err());
}
