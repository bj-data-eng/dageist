//! Generates a made-up documents table for development and measurement.
//!
//! Polars has no dataset generator, so the table is built from row numbers:
//! every value is a seeded hash of its row or key, which makes the output the
//! same on every run. Each key (`document_id`) owns between two and eight step rows
//! with rising timestamps.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use polars::prelude::*;

use dageist_engine_contract::limits;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::sample::partition_file_name;
use dageist_engine_contract::{EngineError, OperationResult, RequestContext, SampleSpec};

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

fn sample_siblings(directory: &Path) -> Result<(PathBuf, PathBuf), EngineError> {
    let name = directory.file_name().ok_or_else(|| {
        EngineError::request(
            "generating sample documents",
            "the sample directory has no name",
        )
    })?;
    let sibling = |suffix: &str| {
        let mut sibling = name.to_os_string();
        sibling.push(suffix);
        directory.with_file_name(sibling)
    };
    Ok((sibling(".partial"), sibling(".lock")))
}

fn acquire_generation_lock(request: &RequestContext, path: &Path) -> OperationResult<File> {
    const POLL_INTERVAL: Duration = Duration::from_millis(20);

    let open_error =
        |source| QueryError::Rejected(EngineError::io("opening the sample lock", source));
    let non_file = || {
        open_error(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the sample lock must be a regular file",
        ))
    };
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => return Err(non_file()),
        Ok(_) => {}
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(open_error(source)),
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(open_error)?;
    if !file.metadata().map_err(open_error)?.is_file() {
        return Err(non_file());
    }
    loop {
        request.check()?;
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => {
                #[cfg(test)]
                tests::at(tests::Phase::LockContended, request);
                let wait =
                    POLL_INTERVAL.min(request.deadline().saturating_duration_since(Instant::now()));
                thread::sleep(wait);
            }
            Err(TryLockError::Error(source)) => {
                return Err(QueryError::Rejected(EngineError::io(
                    "acquiring the sample lock",
                    source,
                )));
            }
        }
    }
}

fn remove_directory(directory: &Path) -> Result<(), EngineError> {
    match fs::remove_dir_all(directory) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(EngineError::io("clearing a sample directory", source)),
    }
}

/// Writes a generated documents table as Parquet files in `directory` and
/// returns their paths, in key order.
///
/// The table is written beside `directory` and moved into place when it is
/// complete, replacing whatever `directory` held. Removing what was there and
/// moving the new table in are two steps, so replacing a table is not safe
/// against a crash between them. Keys are never split across files. Generators
/// for the same directory serialize their writes using a persistent sibling lock file.
///
/// # Errors
///
/// Returns an error when `directory` has no name, when a directory or file
/// cannot be written, when Polars cannot build or run the generating plan, when `spec` is past
/// the engine's limits, or when `request` is cancelled or reaches its deadline.
pub fn generate_documents(
    request: &RequestContext,
    directory: &Path,
    spec: SampleSpec,
) -> Result<Vec<PathBuf>, EngineError> {
    generate_documents_for_request(request, directory, spec).map_err(|error| match error {
        QueryError::Rejected(error) | QueryError::Engine(error) => error,
    })
}

pub(crate) fn generate_documents_for_request(
    request: &RequestContext,
    directory: &Path,
    spec: SampleSpec,
) -> OperationResult<Vec<PathBuf>> {
    request.check()?;
    limits::check_sample(spec).map_err(QueryError::Rejected)?;
    let result = generate_locked(request, directory, spec);
    request.check()?;
    result
}

fn generate_locked(
    request: &RequestContext,
    directory: &Path,
    spec: SampleSpec,
) -> OperationResult<Vec<PathBuf>> {
    let (staging, lock) = sample_siblings(directory).map_err(QueryError::Rejected)?;
    if let Some(parent) = directory
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        create_directory(parent).map_err(QueryError::Rejected)?;
    }
    let _lock = acquire_generation_lock(request, &lock)?;
    request.check()?;
    remove_directory(&staging).map_err(QueryError::Rejected)?;
    create_directory(&staging).map_err(QueryError::Rejected)?;
    #[cfg(test)]
    tests::at(tests::Phase::StagingCreated, request);

    crate::startup::ensure();
    let names = write_staged_documents(request, &staging, spec)?;
    request.check()?;
    remove_directory(directory).map_err(QueryError::Rejected)?;
    fs::rename(staging, directory).map_err(|source| {
        QueryError::Rejected(EngineError::io("moving the sample into place", source))
    })?;
    Ok(names.iter().map(|name| directory.join(name)).collect())
}

fn create_directory(directory: &Path) -> Result<(), EngineError> {
    fs::create_dir_all(directory)
        .map_err(|source| EngineError::io("creating the sample directory", source))
}

fn write_staged_documents(
    request: &RequestContext,
    staging: &Path,
    spec: SampleSpec,
) -> OperationResult<Vec<String>> {
    let rejected = QueryError::Rejected;
    let mut names = Vec::new();
    let mut first_key = 0i64;
    let total_keys = i64::from(spec.keys);
    while first_key < total_keys {
        // A partition is collected whole, so the request is asked before each one.
        request.check()?;
        let key_count = KEYS_PER_FILE.min(total_keys - first_key);
        let mut frame = documents_for_keys(first_key, key_count, spec.filler_columns)
            .and_then(LazyFrame::collect)
            .map_err(|source| {
                rejected(EngineError::with_backend(
                    "generating sample documents",
                    source,
                ))
            })?;
        let name = partition_file_name(names.len());
        let file = File::create(staging.join(&name))
            .map_err(|source| rejected(EngineError::io("creating a sample file", source)))?;
        ParquetWriter::new(file)
            .finish(&mut frame)
            .map_err(|source| {
                rejected(EngineError::with_backend("writing a sample file", source))
            })?;
        names.push(name);
        first_key += key_count;
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::sample::documents_generated;
    use std::cell::Cell;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) enum Phase {
        LockContended,
        StagingCreated,
    }

    type Hook = (Phase, fn(&RequestContext));

    thread_local! {
        static HOOK: Cell<Option<Hook>> = const { Cell::new(None) };
    }

    pub(super) fn at(phase: Phase, request: &RequestContext) {
        if let Some((_, run)) = HOOK.get().filter(|(wanted, _)| *wanted == phase) {
            HOOK.set(None);
            run(request);
        }
    }

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "dageist-sample-lock-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&root).expect("an owned temporary root");
            Self(root)
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn spec(keys: u32) -> SampleSpec {
        SampleSpec {
            keys,
            filler_columns: 0,
        }
    }

    #[test]
    fn sibling_names_preserve_a_relative_final_component() {
        assert_eq!(
            sample_siblings(Path::new("cache.parquet")).unwrap(),
            (
                PathBuf::from("cache.parquet.partial"),
                PathBuf::from("cache.parquet.lock")
            ),
        );
        assert!(sample_siblings(Path::new(".")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn sibling_names_preserve_native_bytes() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let directory = Path::new(OsStr::from_bytes(b"cache-\xff"));
        let (staging, lock) = sample_siblings(directory).unwrap();
        assert_eq!(staging.as_os_str().as_bytes(), b"cache-\xff.partial");
        assert_eq!(lock.as_os_str().as_bytes(), b"cache-\xff.lock");
    }

    #[test]
    fn busy_sample_writer_observes_stop_without_touching_either_tree() {
        let root = TestRoot::new();
        let directory = root.0.join("cache");
        let ready = generate_documents(
            &RequestContext::within(Duration::from_secs(60)),
            &directory,
            spec(1),
        )
        .unwrap();
        let published = fs::read(&ready[0]).unwrap();
        let stage = root.0.join("cache.partial");
        fs::create_dir(&stage).unwrap();
        let staged = stage.join("in-progress");
        fs::write(&staged, b"untouched staging").unwrap();
        let lock_path = root.0.join("cache.lock");
        fs::write(&lock_path, b"persistent lock contents").unwrap();
        let lease = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        lease.lock().unwrap();

        let cancelled = RequestContext::within(Duration::from_secs(60));
        HOOK.set(Some((Phase::LockContended, RequestContext::cancel)));
        assert!(matches!(
            generate_documents_for_request(&cancelled, &directory, spec(0)),
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
        assert!(HOOK.get().is_none(), "the attempt reached the held lock");

        let deadline = RequestContext::new(Instant::now() + Duration::from_millis(100));
        assert!(matches!(
            generate_documents_for_request(&deadline, &directory, spec(0)),
            Err(QueryError::Engine(error)) if error.is_deadline_exceeded()
        ));
        assert_eq!(fs::read(ready[0].as_path()).unwrap(), published);
        assert_eq!(fs::read(staged).unwrap(), b"untouched staging");
        // Windows enforces the exclusive lock for reads through other handles as well.
        drop(lease);
        assert_eq!(fs::read(lock_path).unwrap(), b"persistent lock contents");
    }

    #[test]
    fn a_stopped_request_writes_no_partition_of_the_sample() {
        let root = TestRoot::new();
        let directory = root.0.join("cache");
        let request = RequestContext::within(Duration::from_secs(60));
        HOOK.set(Some((Phase::StagingCreated, RequestContext::cancel)));
        // Three partitions of keys, none of which is written once the request has stopped.
        assert!(matches!(
            generate_documents_for_request(&request, &directory, spec(2 * 25_000 + 1)),
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
        let written = fs::read_dir(root.0.join("cache.partial")).unwrap().count();
        assert_eq!(written, 0, "{written} partitions were written");
    }

    #[test]
    fn cancellation_before_publication_preserves_the_previous_sample() {
        let root = TestRoot::new();
        let directory = root.0.join("cache");
        let ready = generate_documents(
            &RequestContext::within(Duration::from_secs(60)),
            &directory,
            spec(1),
        )
        .unwrap();
        let published = fs::read(&ready[0]).unwrap();
        let request = RequestContext::within(Duration::from_secs(60));
        HOOK.set(Some((Phase::StagingCreated, RequestContext::cancel)));
        assert!(matches!(
            generate_documents_for_request(&request, &directory, spec(0)),
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
        assert!(root.0.join("cache.partial").is_dir());
        assert_eq!(fs::read(ready[0].as_path()).unwrap(), published);

        assert!(
            generate_documents(
                &RequestContext::within(Duration::from_secs(60)),
                &directory,
                spec(0)
            )
            .unwrap()
            .is_empty()
        );
        assert!(directory.is_dir());
        assert!(!documents_generated(&directory));
        assert!(!root.0.join("cache.partial").exists());
    }

    struct StagedWriter(Child);

    impl Drop for StagedWriter {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn exited_writer_releases_its_lock_and_the_next_writer_recovers_its_stage() {
        const TEST: &str =
            "sample::tests::exited_writer_releases_its_lock_and_the_next_writer_recovers_its_stage";
        const CHILD_DESTINATION: &str = "DAGEIST_TEST_SAMPLE_CHILD_DESTINATION";
        const STAGED: &str = "sample writer owns its unready stage";
        if let Some(directory) = std::env::var_os(CHILD_DESTINATION) {
            HOOK.set(Some((Phase::StagingCreated, |_| {
                #[expect(clippy::print_stdout, reason = "the parent test waits for this marker")]
                {
                    println!("\n{STAGED}");
                }
                loop {
                    thread::park();
                }
            })));
            generate_documents(
                &RequestContext::within(Duration::from_secs(60)),
                Path::new(&directory),
                spec(1),
            )
            .unwrap();
            panic!("test writer returned from its staging barrier");
        }

        let root = TestRoot::new();
        let directory = root.0.join("cache");
        let stage = root.0.join("cache.partial");
        let lock = root.0.join("cache.lock");
        let neighboring_stage = root.0.join("unrelated.partial");
        fs::create_dir(&neighboring_stage).unwrap();
        let neighbor = neighboring_stage.join("in-progress");
        fs::write(&neighbor, b"different writer").unwrap();
        let mut child = StagedWriter(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", TEST, "--nocapture"])
                .env(CHILD_DESTINATION, &directory)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()
                .expect("a test-owned staging writer"),
        );
        let stdout = child.0.stdout.take().unwrap();
        let (started, reached_stage) = mpsc::sync_channel(1);
        let reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line == STAGED {
                    let _ = started.send(());
                    return;
                }
            }
        });
        reached_stage
            .recv_timeout(Duration::from_secs(10))
            .expect("the real staging creation was reached");
        reader.join().unwrap();
        assert!(stage.is_dir());
        assert!(!documents_generated(&stage));
        assert!(!directory.exists());
        let leftover = stage.join("interrupted");
        fs::write(&leftover, b"stale staging").unwrap();
        let lease = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock)
            .unwrap();
        assert!(matches!(lease.try_lock(), Err(TryLockError::WouldBlock)));

        child.0.kill().expect("stop the owned staged writer");
        assert!(!child.0.wait().expect("the staged writer exited").success());
        lease.try_lock().expect("the same file is now unlocked");
        lease.unlock().unwrap();
        let ready = generate_documents(
            &RequestContext::within(Duration::from_secs(60)),
            &directory,
            spec(1),
        )
        .expect("recover the real stale stage");
        assert_eq!(ready, [directory.join(partition_file_name(0))]);
        assert!(documents_generated(&directory));
        assert!(!stage.exists());
        assert!(!directory.join("interrupted").exists());
        assert_eq!(fs::read(neighbor).unwrap(), b"different writer");
        assert!(lock.is_file());
    }
}
