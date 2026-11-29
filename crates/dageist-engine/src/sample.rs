//! Generates a made-up documents table for development and measurement.
//!
//! Polars has no dataset generator, so the table is built from row numbers:
//! every value is a seeded hash of its row or key, which makes the output the
//! same on every run. Each key (`document_id`) owns between two and eight step rows
//! with rising timestamps.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use polars::prelude::*;

use dageist_engine_contract::EngineError;

/// The most step rows one key can have.
const SLOTS_PER_KEY: i64 = 8;
/// The fewest step rows one key can have.
const MIN_STEPS: u64 = 2;
/// Keys written to each Parquet file.
const KEYS_PER_FILE: i64 = 25_000;
/// 2025-01-01T00:00:00Z in microseconds since the Unix epoch.
const BASE_MICROS: i64 = 1_735_689_600_000_000;
const MICROS_PER_SECOND: i64 = 1_000_000;
const SECONDS_PER_DAY: u64 = 86_400;

const STEPS: [&str; 8] = [
    "Intake", "Triage", "Review", "Pending", "Approval", "Payment", "Audit", "Complete",
];
const WORKFLOWS: [&str; 4] = ["Standard", "Expedited", "Appeal", "Manual"];
const DOCTYPES: [&str; 6] = [
    "Contract", "Invoice", "Referral", "Appeal", "Letter", "Form",
];

/// The size of a generated documents table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleSpec {
    /// How many keys (`document_id` values) to generate.
    pub keys: u32,
    /// How many numeric columns to add after the document columns.
    pub filler_columns: u16,
}

impl SampleSpec {
    /// The document columns every generated table starts with.
    pub const DOCUMENT_COLUMNS: [&'static str; 8] = [
        "document_id",
        "timestamp",
        "step_from",
        "step_to",
        "workflow_from",
        "workflow_to",
        "doctype",
        "date_of_receipt",
    ];
}

fn seeded(value: Expr, seed: u64) -> Expr {
    value.hash(seed)
}

fn pick(value: Expr, seed: u64, choices: &[&str], name: &str) -> PolarsResult<(Expr, LazyFrame)> {
    let index_name = format!("{name}_index");
    let size = choices.len() as u64;
    let index = (seeded(value, seed) % lit(size))
        .cast(DataType::Int64)
        .alias(&index_name);
    let lookup = df![
        index_name.as_str() => (0..choices.len() as i64).collect::<Vec<_>>(),
        name => choices.to_vec(),
    ]?;
    Ok((index, lookup.lazy()))
}

fn documents_for_keys(
    first_key: i64,
    key_count: i64,
    filler_columns: u16,
) -> PolarsResult<LazyFrame> {
    let rows = key_count * SLOTS_PER_KEY;
    let row = col("row");
    let key = (lit(first_key) + row.clone().floor_div(lit(SLOTS_PER_KEY))).alias("key");
    let slot = (row.clone() % lit(SLOTS_PER_KEY)).alias("slot");

    let frame = LazyFrame::default()
        .select([int_range(lit(0i64), lit(rows), 1, DataType::Int64).alias("row")])
        .with_columns([key, slot])
        .with_columns([
            (seeded(col("key"), 1) % lit(SLOTS_PER_KEY as u64 - MIN_STEPS + 1) + lit(MIN_STEPS))
                .cast(DataType::Int64)
                .alias("steps"),
            (seeded(col("key"), 2) % lit(300 * SECONDS_PER_DAY))
                .cast(DataType::Int64)
                .alias("start_seconds"),
            (seeded(col("key") * lit(SLOTS_PER_KEY) + col("slot"), 3) % lit(20 * 3_600u64))
                .cast(DataType::Int64)
                .alias("jitter_seconds"),
        ])
        .filter(col("slot").lt(col("steps")));

    let (workflow_from, workflow_from_names) = pick(col("key"), 4, &WORKFLOWS, "workflow_from")?;
    let (workflow_to, workflow_to_names) = pick(
        col("key") * lit(SLOTS_PER_KEY) + col("slot"),
        5,
        &WORKFLOWS,
        "workflow_to",
    )?;
    let (doctype, doctype_names) = pick(col("key"), 6, &DOCTYPES, "doctype")?;

    let step_names = df![
        "slot" => (0..STEPS.len() as i64).collect::<Vec<_>>(),
        "step_to" => STEPS.to_vec(),
    ]?
    .lazy();
    let previous_step_names = df![
        "slot" => (0..STEPS.len() as i64).collect::<Vec<_>>(),
        "step_from" => std::iter::once("Received")
            .chain(STEPS.iter().copied().take(STEPS.len() - 1))
            .collect::<Vec<_>>(),
    ]?
    .lazy();

    let seconds =
        col("start_seconds") + col("slot") * lit(SECONDS_PER_DAY as i64) + col("jitter_seconds");
    let timestamp_type = DataType::Datetime(TimeUnit::Microseconds, None);

    let mut columns: Vec<Expr> = vec![
        concat_str(
            [
                lit("DOC-"),
                (col("key") + lit(10_000_000i64)).cast(DataType::String),
            ],
            "",
            false,
        )
        .alias("document_id"),
        (lit(BASE_MICROS) + seconds * lit(MICROS_PER_SECOND))
            .cast(timestamp_type.clone())
            .alias("timestamp"),
        col("step_from"),
        col("step_to"),
        col("workflow_from"),
        col("workflow_to"),
        col("doctype"),
        (lit(BASE_MICROS) + col("start_seconds") * lit(MICROS_PER_SECOND))
            .cast(timestamp_type)
            .cast(DataType::Date)
            .alias("date_of_receipt"),
    ];
    for index in 0..filler_columns {
        let value = seeded(
            col("row") + lit(first_key * SLOTS_PER_KEY),
            100 + u64::from(index),
        ) % lit(100_000u64);
        let name = format!("measure_{:03}", index + 1);
        columns.push(if index % 3 == 0 {
            (value.cast(DataType::Float64) / lit(100.0)).alias(&name)
        } else {
            value.cast(DataType::Int32).alias(&name)
        });
    }

    Ok(frame
        .with_columns([workflow_from, workflow_to, doctype])
        .join(
            step_names,
            [col("slot")],
            [col("slot")],
            JoinArgs::new(JoinType::Left),
        )?
        .join(
            previous_step_names,
            [col("slot")],
            [col("slot")],
            JoinArgs::new(JoinType::Left),
        )?
        .join(
            workflow_from_names,
            [col("workflow_from_index")],
            [col("workflow_from_index")],
            JoinArgs::new(JoinType::Left),
        )?
        .join(
            workflow_to_names,
            [col("workflow_to_index")],
            [col("workflow_to_index")],
            JoinArgs::new(JoinType::Left),
        )?
        .join(
            doctype_names,
            [col("doctype_index")],
            [col("doctype_index")],
            JoinArgs::new(JoinType::Left),
        )?
        .sort(["key", "slot"], SortMultipleOptions::default())
        .select(columns))
}

fn file_name(index: usize) -> String {
    format!("documents-{index:04}.parquet")
}

/// Returns the folder beside `directory` that a table is written into
/// before it is moved into place.
fn staging_directory(directory: &Path) -> Result<PathBuf, EngineError> {
    let name = directory.file_name().ok_or_else(|| {
        EngineError::request(
            "generating sample documents",
            "the sample directory has no name",
        )
    })?;
    let mut staging = name.to_os_string();
    staging.push(".partial");
    Ok(directory.with_file_name(staging))
}

fn remove_directory(directory: &Path) -> Result<(), EngineError> {
    match fs::remove_dir_all(directory) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(EngineError::io("clearing a sample directory", source)),
    }
}

/// Reports whether `directory` holds a generated documents table.
///
/// A new table appears in `directory` only once it is complete, so this is
/// not true for a table that is still being written into an empty place or
/// whose writing was interrupted.
#[must_use]
pub fn documents_generated(directory: &Path) -> bool {
    directory.join(file_name(0)).is_file()
}

/// Writes a generated documents table as Parquet files in `directory` and
/// returns their paths, in key order.
///
/// The table is written beside `directory` and moved into place when it is
/// complete, replacing whatever `directory` held. Removing what was there and
/// moving the new table in are two steps, so replacing a table is not safe
/// against a crash between them. Keys are never split across files. Two
/// calls for the same directory must not run at the same time, in this
/// process or another.
///
/// # Errors
///
/// Returns an error when `directory` has no name, when a directory or file
/// cannot be written, or when Polars cannot build or run the generating plan.
pub fn generate_documents(directory: &Path, spec: SampleSpec) -> Result<Vec<PathBuf>, EngineError> {
    crate::startup::ensure();
    let staging = staging_directory(directory)?;
    remove_directory(&staging)?;
    fs::create_dir_all(&staging)
        .map_err(|source| EngineError::io("creating the sample directory", source))?;
    let mut names = Vec::new();
    let mut first_key = 0i64;
    let total_keys = i64::from(spec.keys);
    while first_key < total_keys {
        let key_count = KEYS_PER_FILE.min(total_keys - first_key);
        let mut frame = documents_for_keys(first_key, key_count, spec.filler_columns)
            .and_then(LazyFrame::collect)
            .map_err(|source| EngineError::with_backend("generating sample documents", source))?;
        let name = file_name(names.len());
        let file = File::create(staging.join(&name))
            .map_err(|source| EngineError::io("creating a sample file", source))?;
        ParquetWriter::new(file)
            .finish(&mut frame)
            .map_err(|source| EngineError::with_backend("writing a sample file", source))?;
        names.push(name);
        first_key += key_count;
    }
    remove_directory(directory)?;
    fs::rename(&staging, directory)
        .map_err(|source| EngineError::io("moving the sample into place", source))?;
    Ok(names.iter().map(|name| directory.join(name)).collect())
}
