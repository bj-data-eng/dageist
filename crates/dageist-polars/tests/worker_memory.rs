//! A worker launched with a memory threshold stops when a request passes it, the client says it
//! ran out of memory, and the engine answers again once it is asked to start.
//!
//! Every size here is counted before it is asked of the worker. The source that passes the
//! threshold is `WIDE_COLUMNS` columns of `ROWS` eight-byte values: 32 MB, collected in memory by
//! one request. The worker counts its own allocations and ends when they pass the threshold, so
//! it never holds much more than the threshold, which is far under what the source would take
//! whole. The count is made exact to 64 KiB for each thread, where it is by default only to 4 MiB,
//! so that the stop comes where the threshold is.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::polars::worker_environment;
use dageist_engine_contract::wire::WireEngineError;
use dageist_engine_contract::{
    EngineError, EngineSettings, EnvironmentChange, FileFormat, Megabytes, RequestContext,
    ThreadCount, TimeZonePolicy,
};
use polars::prelude::{DataFrame, IntoColumn, NamedFrom, ParquetWriter, Series};

dageist_polars::declare_polars_allocator!();

/// The rows of the source that fits under the threshold.
const SMALL_ROWS: usize = 100;
/// The rows of the source that passes it.
const ROWS: usize = 100_000;
/// The columns of the source that passes the threshold: with `ROWS` rows of eight bytes, 32 MB.
const WIDE_COLUMNS: usize = 40;
/// The threshold of the worker, in megabytes of what it counted. A worker that has started and
/// answered one request counted under 8 MB when it was measured, by lowering the threshold until
/// it ended; the threshold leaves twice that.
const THRESHOLD_MB: u64 = 16;

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dageist-memory-{test}-{}", std::process::id()));
        fs::create_dir(&path).expect("a new private directory");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A source of `columns` columns of `rows` whole numbers, written to `path`.
fn write_source(path: &Path, rows: usize, columns: usize) {
    let values: Vec<i64> = (0..rows as i64).collect();
    let series = (0..columns).map(|index| {
        let multiplied: Vec<i64> = values
            .iter()
            .map(|value| value * (index as i64 + 1))
            .collect();
        Series::new(format!("c{index}").into(), multiplied).into_column()
    });
    let mut frame = DataFrame::new(rows, series.collect()).expect("a table");
    ParquetWriter::new(fs::File::create(path).expect("a file for the source"))
        .finish(&mut frame)
        .expect("the source is written");
}

fn launch(spill: &Folder) -> EngineClient {
    let settings = EngineSettings::new()
        .with_memory_stop(Megabytes::new(THRESHOLD_MB).expect("a threshold of some megabytes"))
        .with_threads(ThreadCount::new(2).expect("two threads"));
    let mut environment = worker_environment(&spill.0, TimeZonePolicy::Validate, &settings);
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

/// The rows of the source at `path`, collected by the worker.
fn collect_rows(
    worker: &EngineClient,
    request: &RequestContext,
    path: &Path,
    rows: usize,
) -> Result<(), EngineError> {
    use dageist_engine_contract::polars::QueryError;
    let engine = |error: QueryError<EngineError>| match error {
        QueryError::Engine(error) => error,
        QueryError::Rejected(error) => error,
    };
    let frame = worker
        .scan(request, path, FileFormat::Parquet)
        .map_err(engine)?;
    worker
        .working_rows(request, &frame, rows, &|| false)
        .map_err(engine)
        .map(drop)
}

/// The kind the portable form of `error` names.
fn wire_kind(error: &EngineError) -> String {
    let written =
        serde_json::to_value(WireEngineError::from_model(error)).expect("a written error");
    written["cause"]["kind"]
        .as_str()
        .expect("the cause names its kind")
        .to_owned()
}

#[test]
fn a_worker_that_passes_its_memory_threshold_ends_as_a_stop_for_memory_and_answers_again_after_a_retry()
 {
    let folder = Folder::new("stop");
    let small = folder.0.join("small.parquet");
    let wide = folder.0.join("wide.parquet");
    write_source(&small, SMALL_ROWS, 2);
    write_source(&wide, ROWS, WIDE_COLUMNS);
    let worker = launch(&folder);
    let request = request();

    let first = worker
        .readiness(&request)
        .expect("a worker that starts under its threshold");
    collect_rows(&worker, &request, &small, SMALL_ROWS)
        .expect("a request far under the threshold is answered");

    let error = collect_rows(&worker, &request, &wide, ROWS)
        .expect_err("a request that collects 32 MB passes a threshold of 16 MB");
    assert!(error.is_stopped() && error.is_engine_ended(), "{error}");
    assert!(error.is_out_of_memory(), "{error}");
    assert_eq!(wire_kind(&error), "out_of_memory", "{error}");

    let second = worker
        .retry(&request)
        .expect("the next request starts the worker again");
    assert_ne!(
        second.epoch, first.epoch,
        "the worker that stopped was replaced"
    );
    collect_rows(&worker, &request, &small, SMALL_ROWS)
        .expect("the replacement answers a request under its threshold");
    worker.shutdown().expect("the replacement is reaped");
}
