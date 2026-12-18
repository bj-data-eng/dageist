//! Generates a documents table shaped like a real workload, unless the directory
//! already holds one, and times the steps a live preview and a stored result
//! depend on, with blocks of the size the grid asks for. Run it optimised:
//!
//! ```sh
//! cargo run --release -p dageist-polars --example measure -- tmp/sample-documents
//! ```

dageist_polars::declare_polars_allocator!();

use std::env;
use std::path::PathBuf;
use std::time::Instant;

use dageist_engine_contract::sample::documents_generated;
use dageist_engine_contract::{EngineError, SampleSpec};
use dageist_polars::{ParquetTable, Table, generate_documents};

const KEYS: u32 = 200_000;
const FILLER_COLUMNS: u16 = 292;
const WORKING_WINDOW_KEYS: u32 = 500;
/// The rows and columns of a block the grid asks for: the visible area and its overscan.
const VISIBLE_ROWS: usize = 140;
const VISIBLE_COLUMNS: usize = 17;

fn main() -> Result<(), EngineError> {
    let directory = env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("tmp/sample-documents"), PathBuf::from);

    if documents_generated(&directory) {
        println!("using the table in {}", directory.display());
    } else {
        let started = Instant::now();
        let files = generate_documents(
            &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(600)),
            &directory,
            SampleSpec {
                keys: KEYS,
                filler_columns: FILLER_COLUMNS,
            },
        )?;
        println!(
            "generated {} files in {:.1?}",
            files.len(),
            started.elapsed()
        );
    }

    let started = Instant::now();
    let table = Table::load_keys(&directory, "document_id", WORKING_WINDOW_KEYS)?;
    let columns = table.columns();
    println!(
        "loaded a window of {WORKING_WINDOW_KEYS} keys: {} rows x {} columns in {:.1?}",
        table.height(),
        columns.len(),
        started.elapsed()
    );

    let visible: Vec<String> = columns
        .iter()
        .take(VISIBLE_COLUMNS)
        .map(|column| column.name.clone())
        .collect();
    let middle = table.height() / 2;
    let started = Instant::now();
    let rounds = 200;
    let mut bytes = 0;
    for round in 0..rounds {
        bytes = table
            .block(middle + round, VISIBLE_ROWS, &visible)?
            .ipc()
            .len();
    }
    println!(
        "served {VISIBLE_ROWS} rows x {VISIBLE_COLUMNS} columns as Arrow: {bytes} bytes, {:.1?} each",
        started.elapsed() / rounds as u32
    );

    let started = Instant::now();
    let everything = table.block(0, table.height(), &[])?;
    println!(
        "served the whole window as Arrow: {:.1} MB in {:.1?}",
        everything.ipc().len() as f64 / 1_048_576.0,
        started.elapsed()
    );

    let started = Instant::now();
    let stored = ParquetTable::open(&directory)?;
    println!(
        "opened the stored table: {} rows in {:.1?}",
        stored.height(),
        started.elapsed()
    );
    for (position, offset) in [
        ("start", 0),
        ("middle", stored.height() / 2),
        ("end", stored.height().saturating_sub(VISIBLE_ROWS)),
    ] {
        let started = Instant::now();
        let rounds = 20;
        for round in 0..rounds {
            bytes = stored
                .block(offset.saturating_sub(round), VISIBLE_ROWS, &visible)?
                .ipc()
                .len();
        }
        println!(
            "read {VISIBLE_ROWS} rows x {VISIBLE_COLUMNS} columns from Parquet at the {position}: {bytes} bytes, {:.1?} each",
            started.elapsed() / rounds as u32
        );
    }
    Ok(())
}
