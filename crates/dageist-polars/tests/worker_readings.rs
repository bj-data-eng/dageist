//! The readings of memory describe the worker process they are taken of: a worker that holds more
//! reports a larger count and a larger size, the count rises past what it was and its limit is the
//! one it was launched with.
//!
//! The size of what the worker holds is counted before it is asked of it: the source is `ROWS`
//! rows of `COLUMNS` columns of eight-byte whole numbers, one million values and 8 MB, which one
//! request collects and the test keeps held while it reads. The count is made exact to 64 KiB for
//! each thread, where it is by default only to 4 MiB, so that a reading shows what was added. The
//! count is held to half of what was added; the size, which is the system's account of resident
//! pages and not the allocator's, to a quarter.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, MemoryReading, WorkerLaunch, WorkerMemory};
use dageist_engine_contract::polars::worker_environment;
use dageist_engine_contract::{
    EngineSettings, EnvironmentChange, FileFormat, Megabytes, RequestContext, ThreadCount,
    TimeZonePolicy,
};
use polars::prelude::{DataFrame, IntoColumn, NamedFrom, ParquetWriter, Series};

dageist_polars::declare_polars_allocator!();

/// The rows of the source that the worker holds.
const ROWS: usize = 100_000;
/// Its columns: with `ROWS` rows of eight bytes, 8 MB.
const COLUMNS: usize = 10;
/// What the source takes in the worker, in bytes.
const HELD: u64 = (ROWS * COLUMNS * 8) as u64;
/// The limit the worker is launched with, in megabytes.
const STOP_MB: u64 = 1_000;

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dageist-readings-{test}-{}", std::process::id()));
        fs::create_dir(&path).expect("a new private directory");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_source(path: &Path) {
    let series = (0..COLUMNS).map(|index| {
        let values: Vec<i64> = (0..ROWS as i64)
            .map(|row| row * (index as i64 + 1))
            .collect();
        Series::new(format!("c{index}").into(), values).into_column()
    });
    let mut frame = DataFrame::new(ROWS, series.collect()).expect("a table");
    ParquetWriter::new(fs::File::create(path).expect("a file for the source"))
        .finish(&mut frame)
        .expect("the source is written");
}

fn launch(spill: &Folder, settings: &EngineSettings) -> EngineClient {
    let mut environment = worker_environment(&spill.0, TimeZonePolicy::Validate, settings);
    environment.push(EnvironmentChange::set(
        "POLARS_OOC_DRIFT_THRESHOLD",
        "65536",
    ));
    EngineClient::new(WorkerLaunch {
        executable: PathBuf::from(env!("CARGO_BIN_EXE_dageist-polars-engine")),
        arguments: Vec::new(),
        spill_root: spill.0.clone(),
        environment,
        compatibility: dageist_catalog::compatibility_digest(),
        time_zone_policy: TimeZonePolicy::Validate,
    })
    .expect("a client for the native worker")
}

fn request() -> RequestContext {
    RequestContext::new(Instant::now() + Duration::from_secs(60))
}

fn worker_of(reading: &MemoryReading) -> WorkerMemory {
    reading.worker.expect("a running worker")
}

#[test]
fn a_worker_that_holds_more_reports_a_larger_count_and_a_larger_size() {
    let folder = Folder::new("larger");
    let source = folder.0.join("source.parquet");
    write_source(&source);
    let settings = EngineSettings::new().with_threads(ThreadCount::new(2).expect("two threads"));
    let worker = launch(&folder, &settings);
    let request = request();
    worker.readiness(&request).expect("a worker that starts");
    // Something small first, so that what is read before is the worker as it works and not as it
    // starts.
    let frame = worker
        .scan(&request, &source, FileFormat::Parquet)
        .expect("the source is planned");
    let before = worker.memory(&request);
    let before = worker_of(&before);

    let held = worker
        .working_rows(&request, &frame, ROWS, &|| false)
        .expect("the source is collected")
        .expect("the collection was not stopped");
    let after = worker.memory(&request);
    let after = worker_of(&after);

    let counted_before = before
        .engine
        .expect("the worker answered")
        .value
        .allocated();
    let counted_after = after.engine.expect("the worker answered").value.allocated();
    assert!(
        counted_after.get() >= counted_before.get() + HELD / 2,
        "the worker counted {} bytes with {HELD} held, against {} before",
        counted_after.get(),
        counted_before.get(),
    );
    // The system's size of the process is its own account of resident pages, which it may page out
    // or compress while the allocator still counts the memory, so it is held to a quarter of what
    // was added and not to the count. The engine's count is the one that is exact.
    let size_before = before.resident.expect("the system knows the worker").value;
    let size_after = after.resident.expect("the system knows the worker").value;
    assert!(
        size_after.get() >= size_before.get() + HELD / 4,
        "the process was {} bytes with {HELD} held, against {} before",
        size_after.get(),
        size_before.get(),
    );
    drop(held);
    worker.shutdown().expect("the worker is reaped");
}

#[test]
fn a_worker_reports_the_memory_it_was_launched_to_stop_at_and_none_when_it_has_none() {
    for (stop, expected) in [(Some(STOP_MB), Some(STOP_MB * 1_000_000)), (None, None)] {
        let folder = Folder::new("limit");
        let settings = stop.map_or_else(EngineSettings::new, |megabytes| {
            EngineSettings::new().with_memory_stop(Megabytes::new(megabytes).expect("some memory"))
        });
        let worker = launch(&folder, &settings);
        let request = request();
        worker.readiness(&request).expect("a worker that starts");

        let reading = worker.memory(&request);
        let engine = worker_of(&reading).engine.expect("the worker answered");

        assert_eq!(
            engine.value.stop_at().map(|stop| stop.get()),
            expected,
            "launched to stop at {stop:?} megabytes"
        );
        worker.shutdown().expect("the worker is reaped");
    }
}
