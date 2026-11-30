//! Parity between the supervised native worker and the in-process engine.

use std::fmt::{Debug, Display};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::polars::{
    DurationUse, MomentDtype, PolarsQuestions, QueryError, RangeBound, RangeCount, RangeError,
    RangeRequest,
};
use dageist_engine_contract::wire::{Capability, CompatibilityDigest, FrameKind, PROTOCOL_VERSION};
use dageist_engine_contract::{
    DocumentDtype, Dtype, Engine, FileFormat, LiteralValue, RequestContext, Scalar, ScalarValue,
    TimeUnit, TimeZonePolicy,
};
use dageist_polars::InProcessEngine;
use polars::prelude::{NamedFrom, ParquetReader, ParquetWriter, SerReader, Series};

dageist_polars::declare_polars_allocator!();

#[test]
fn memory_a_program_allocates_is_counted_by_polars() {
    dageist_polars::assert_polars_allocator_selected();
}

struct SpillRoot(PathBuf);

impl SpillRoot {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dageist-worker-{test}-{}", std::process::id()));
        fs::create_dir(&path).expect("a new private worker spill directory");
        Self(path)
    }
}

impl Drop for SpillRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn launch_worker(spill: &SpillRoot, compatibility: CompatibilityDigest) -> EngineClient {
    EngineClient::new(WorkerLaunch {
        executable: PathBuf::from(env!("CARGO_BIN_EXE_dageist-polars-engine")),
        arguments: Vec::new(),
        spill_root: spill.0.clone(),
        compatibility,
        time_zone_policy: TimeZonePolicy::Validate,
    })
    .expect("a client for the native worker")
}

#[test]
fn native_worker_negotiates_and_matches_all_seven_questions() {
    let spill = SpillRoot::new("questions");
    let compatibility = dageist_catalog::compatibility_digest();
    let worker = launch_worker(&spill, compatibility);

    let startup_end = Instant::now() + Duration::from_secs(5);
    let startup_context = RequestContext::new(Some(startup_end));
    let ready = worker
        .readiness(&startup_context)
        .expect("a verified Welcome within the five-second startup budget");
    assert_eq!(ready.welcome.version, PROTOCOL_VERSION);
    assert_eq!(ready.welcome.compatibility, compatibility);
    assert_eq!(ready.welcome.time_zone_policy, TimeZonePolicy::Validate);
    assert_eq!(
        ready.welcome.capabilities,
        [Capability::Questions, Capability::Frames]
    );
    assert_ne!(ready.welcome.build.as_bytes(), &[0; 32]);

    let in_process = InProcessEngine::new();
    let request = RequestContext::new(Some(Instant::now() + Duration::from_secs(30)));
    literals(&in_process, &worker, &request);
    dates_and_patterns(&in_process, &worker, &request);
    durations_and_ranges(&in_process, &worker, &request);

    check_interruption(&in_process);
    check_interruption(&worker);
    let still_ready = worker
        .readiness(&request)
        .expect("domain rejections and unsent interruptions leave the worker available");
    assert_eq!(still_ready.epoch, ready.epoch);
    assert_eq!(still_ready.welcome.build, ready.welcome.build);

    let stream_request = RequestContext::new(Some(Instant::now() + Duration::from_secs(30)));
    streamed_literal(&in_process, &worker, &stream_request);
    agrees(
        "small question after streaming",
        in_process.read_date(&stream_request, "29.02.2024"),
        worker.read_date(&stream_request, "29.02.2024"),
        "2024-02-29".to_owned(),
    );
    let after_stream = worker
        .readiness(&stream_request)
        .expect("the worker is still available after streaming");
    assert_eq!(after_stream.epoch, still_ready.epoch);

    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    assert!(
        worker.readiness(&request).is_err(),
        "the supervisor is closed"
    );
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
}

#[test]
fn native_worker_resolves_frames_and_preserves_schema_rejections() {
    let spill = SpillRoot::new("frames");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let startup = RequestContext::new(Some(Instant::now() + Duration::from_secs(5)));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    assert!(ready.welcome.capabilities.contains(&Capability::Frames));

    let local = InProcessEngine::new();
    let request = RequestContext::new(Some(Instant::now() + Duration::from_secs(30)));
    let source = document_source();
    let in_process = local
        .scan(&request, &source, FileFormat::Parquet)
        .expect("plan the corpus scan in process");
    let remote = worker
        .scan(&request, &source, FileFormat::Parquet)
        .expect("plan the corpus scan in the worker");
    let schema = local.schema(&request, &in_process).expect("corpus schema");
    assert_eq!(
        worker.schema(&request, &remote).expect("remote schema"),
        schema
    );
    let columns = worker.columns(&request, &remote).expect("remote columns");
    assert_eq!(
        columns,
        local
            .columns(&request, &in_process)
            .expect("corpus columns")
    );
    let words: Vec<_> = columns
        .iter()
        .map(|column| (column.name(), column.dtype()))
        .collect();
    assert_eq!(
        words,
        [
            ("document_id", "String"),
            ("timestamp", "Datetime(us)"),
            ("step_to", "String"),
            ("owner", "String"),
            ("row_days", "Int64"),
        ]
    );

    let truncated = spill.0.join("truncated.parquet");
    fs::write(&truncated, b"PAR1").expect("write a Parquet header without a footer");
    let bad_native = local
        .scan(&request, &truncated, FileFormat::Parquet)
        .expect("planning a lazy scan does not read its footer");
    let bad_remote = worker
        .scan(&request, &truncated, FileFormat::Parquet)
        .expect("the worker also plans the lazy scan");
    for (operation, native, worker) in [
        (
            "schema",
            local.schema(&request, &bad_native).map(drop),
            worker.schema(&request, &bad_remote).map(drop),
        ),
        (
            "columns",
            local.columns(&request, &bad_native).map(drop),
            worker.columns(&request, &bad_remote).map(drop),
        ),
    ] {
        let Err(QueryError::Rejected(native)) = native else {
            panic!("{operation} must reject the file in process: {native:?}");
        };
        let Err(QueryError::Rejected(worker)) = worker else {
            panic!("{operation} must reject the file over the pipe: {worker:?}");
        };
        let message = native.to_string();
        assert!(
            message.starts_with("working out the columns: "),
            "{message}"
        );
        assert_eq!(worker.to_string(), message, "{operation}");
        assert!(
            !worker.is_cancelled()
                && !worker.is_deadline_exceeded()
                && !worker.is_invalid_request()
        );
    }

    let expired = RequestContext::new(Some(Instant::now()));
    assert!(matches!(
        worker.schema(&expired, &remote),
        Err(QueryError::Engine(error)) if error.is_deadline_exceeded()
    ));
    assert_eq!(
        worker
            .schema(&request, &remote)
            .expect("same frame after rejections"),
        schema
    );
    assert_eq!(
        worker
            .readiness(&request)
            .expect("the worker is still available")
            .epoch,
        ready.epoch
    );
    drop((remote, bad_remote));
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

fn document_source() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("corpus")
        .join("timing")
        .join("documents.parquet")
}

fn write_documents_with_missing_owner(path: &Path) {
    let source = fs::File::open(document_source()).expect("the timing corpus");
    let mut documents = ParquetReader::new(source)
        .finish()
        .expect("the timing rows");
    // Keep the corpus order and dtypes, with one null amid the displayed owners.
    let owners = documents
        .column("owner")
        .expect("owners")
        .str()
        .expect("text owners")
        .iter()
        .enumerate()
        .map(|(index, value)| if index == 1 { None } else { value })
        .collect::<Vec<_>>();
    let owners = Series::new("owner".into(), owners);
    documents
        .replace("owner", owners.into())
        .expect("the same owner column with one null");
    ParquetWriter::new(fs::File::create(path).expect("a test-owned Parquet file"))
        .finish(&mut documents)
        .expect("write the working rows fixture");
}

#[test]
fn native_worker_materializes_rows_and_renders_the_same_preview() {
    const LIMIT: usize = 3;
    let spill = SpillRoot::new("working-rows");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let startup = RequestContext::new(Some(Instant::now() + Duration::from_secs(5)));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    assert!(ready.welcome.capabilities.contains(&Capability::Frames));

    let source = spill.0.join("documents-with-null.parquet");
    write_documents_with_missing_owner(&source);
    let local = InProcessEngine::new();
    let request = RequestContext::new(Some(Instant::now() + Duration::from_secs(30)));
    let in_process = local
        .scan(&request, &source, FileFormat::Parquet)
        .expect("a native scan");
    let remote = worker
        .scan(&request, &source, FileFormat::Parquet)
        .expect("a remote scan");

    assert!(
        local
            .working_rows(&request, &in_process, LIMIT, &|| true)
            .expect("cooperative native stop")
            .is_none()
    );
    assert!(
        worker
            .working_rows(&request, &remote, LIMIT, &|| true)
            .expect("cooperative worker stop")
            .is_none()
    );
    let cancelled = RequestContext::local();
    cancelled.cancel();
    for result in [
        local.working_rows(&cancelled, &in_process, LIMIT, &|| true),
        worker.working_rows(&cancelled, &remote, LIMIT, &|| true),
    ] {
        assert!(matches!(
            result,
            Err(QueryError::Engine(error)) if error.is_cancelled() && !error.is_deadline_exceeded()
        ));
    }

    let local_rows = local
        .working_rows(&request, &in_process, LIMIT, &|| false)
        .expect("native materialization")
        .expect("the native rows");
    let remote_rows = worker
        .working_rows(&request, &remote, LIMIT, &|| false)
        .expect("worker materialization")
        .expect("the remote rows");
    let estimated = local
        .working_rows_native(&local_rows)
        .expect("the native row buffers")
        .estimated_size(true);
    assert!(estimated > 0);
    assert_eq!(local_rows.estimated_bytes(), estimated);
    assert_eq!(remote_rows.estimated_bytes(), estimated);

    let local_preview = local
        .render_preview(&request, &local_rows)
        .expect("native preview");
    let remote_preview = worker
        .render_preview(&request, &remote_rows)
        .expect("worker preview");
    assert_eq!(remote_preview, local_preview);
    let columns: Vec<_> = remote_preview
        .columns()
        .iter()
        .map(|column| (column.name(), column.dtype()))
        .collect();
    assert_eq!(
        columns,
        [
            ("document_id", "String"),
            ("timestamp", "Datetime(us)"),
            ("step_to", "String"),
            ("owner", "String"),
            ("row_days", "Int64"),
        ]
    );
    let cells: Vec<Vec<_>> = remote_preview
        .rows()
        .iter()
        .map(|row| row.iter().map(Option::as_deref).collect())
        .collect();
    assert_eq!(
        cells,
        [
            vec![
                Some("A-1002"),
                Some("2026-03-02 13:30:00"),
                Some("Intake"),
                Some("Company A"),
                Some("0")
            ],
            vec![
                Some("A-1001"),
                Some("2026-03-05 07:50:00"),
                Some("Pending"),
                None,
                Some("2")
            ],
            vec![
                Some("A-1002"),
                Some("2026-03-06 10:00:00"),
                Some("Complete"),
                Some("Company B"),
                Some("2")
            ],
        ]
    );
    assert_eq!(
        worker
            .readiness(&request)
            .expect("the worker is still available")
            .epoch,
        ready.epoch
    );
    drop((remote_rows, remote));
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

fn agrees<T: Debug + Eq, E: Debug>(
    probe: &str,
    local: Result<T, QueryError<E>>,
    worker: Result<T, QueryError<E>>,
    expected: T,
) {
    let local = local.unwrap_or_else(|error| panic!("in-process {probe}: {error:?}"));
    let worker = worker.unwrap_or_else(|error| panic!("worker {probe}: {error:?}"));
    assert_eq!(local, expected, "{probe}");
    assert_eq!(worker, local, "{probe}");
}

fn agrees_on_refusal<T: Debug, E: Debug + Display + Eq>(
    probe: &str,
    local: Result<T, QueryError<E>>,
    worker: Result<T, QueryError<E>>,
) -> E {
    let Err(QueryError::Rejected(local)) = local else {
        panic!("{probe} must be a domain refusal in process: {local:?}");
    };
    let Err(QueryError::Rejected(worker)) = worker else {
        panic!("{probe} must be a domain refusal over the pipe: {worker:?}");
    };
    assert_eq!(worker, local, "{probe}");
    assert_eq!(worker.to_string(), local.to_string(), "{probe}");
    worker
}

fn literals(local: &dyn PolarsQuestions, worker: &dyn PolarsQuestions, request: &RequestContext) {
    for (literal, dtype) in [
        (LiteralValue::Integer(i64::from(i32::MAX)), Dtype::Int32),
        (LiteralValue::Integer(i64::from(i32::MAX) + 1), Dtype::Int64),
        (
            LiteralValue::float(-0.0).expect("a finite literal"),
            Dtype::Float64,
        ),
        (LiteralValue::String("42".into()), Dtype::String),
        (LiteralValue::Boolean(true), Dtype::Boolean),
        (LiteralValue::Null, Dtype::Null),
    ] {
        agrees(
            "literal dtype",
            local.literal_dtype(request, &literal),
            worker.literal_dtype(request, &literal),
            Some(dtype),
        );
    }

    for (literal, dtype, value) in [
        (
            LiteralValue::String(u128::MAX.to_string()),
            Dtype::UInt128,
            ScalarValue::Unsigned(u128::MAX),
        ),
        (
            LiteralValue::float(-0.0).expect("a finite literal"),
            Dtype::Float32,
            ScalarValue::Float32(0x8000_0000),
        ),
        (
            LiteralValue::Null,
            Dtype::List(Box::new(Dtype::Int8)),
            ScalarValue::Null,
        ),
    ] {
        let target = DocumentDtype::new(dtype.clone()).expect("an authored dtype");
        agrees(
            "typed literal",
            local.typed_literal(request, &literal, &target),
            worker.typed_literal(request, &literal, &target),
            Scalar::new(dtype, value).expect("the expected scalar"),
        );
    }
    let target = DocumentDtype::new(Dtype::Int8).expect("an authored dtype");
    let too_wide = LiteralValue::Integer(128);
    agrees_on_refusal(
        "narrow integer cast",
        local.typed_literal(request, &too_wide, &target),
        worker.typed_literal(request, &too_wide, &target),
    );
}

fn streamed_literal(
    local: &dyn PolarsQuestions,
    worker: &dyn PolarsQuestions,
    request: &RequestContext,
) {
    const MIB: usize = 1024 * 1024;
    let markers = b"abcdefghi";
    let mut bytes = vec![0; MIB * markers.len()];
    for (&marker, chunk) in markers.iter().zip(bytes.as_chunks_mut::<MIB>().0) {
        chunk.fill(marker);
    }
    let text = String::from_utf8(bytes).expect("the stream fixture is ASCII");
    // Both wire string values carry the full text in JSON. The ASCII contents alone exceed
    // the ordinary control-frame limit, even before adding the request or reply fields.
    let control_limit = FrameKind::Control.payload_limit();
    assert!(text.len() > control_limit);

    let literal = LiteralValue::String(text);
    let target = DocumentDtype::new(Dtype::String).expect("an authored string dtype");
    let expected = local
        .typed_literal(request, &literal, &target)
        .expect("Polars casts the large string in process");
    let streamed = worker
        .typed_literal(request, &literal, &target)
        .expect("Polars casts the large string over the worker connection");

    let LiteralValue::String(authored) = literal else {
        unreachable!("the authored fixture is a string");
    };
    let ScalarValue::String(answer) = expected.value() else {
        panic!("Polars must return a string");
    };
    assert_eq!(expected.dtype(), &Dtype::String);
    assert!(answer.len() > control_limit);
    assert!(answer == &authored, "the cast changed the authored string");
    assert!(
        streamed == expected,
        "the worker returned a different typed string"
    );
}

fn dates_and_patterns(
    local: &dyn PolarsQuestions,
    worker: &dyn PolarsQuestions,
    request: &RequestContext,
) {
    let leap_day = "29.02.2024";
    agrees(
        "canonical leap day",
        local.read_date(request, leap_day),
        worker.read_date(request, leap_day),
        "2024-02-29".to_owned(),
    );
    agrees_on_refusal(
        "invalid date",
        local.read_date(request, "not a date"),
        worker.read_date(request, "not a date"),
    );

    let pattern = r"(?<year>[0-9]{4})-([0-9]{2})-([0-9]{2})";
    agrees(
        "valid pattern",
        local.check_pattern(request, pattern),
        worker.check_pattern(request, pattern),
        (),
    );
    agrees(
        "ordered capture names",
        local.pattern_groups(request, pattern),
        worker.pattern_groups(request, pattern),
        vec!["year".to_owned(), "2".to_owned(), "3".to_owned()],
    );
    let check = agrees_on_refusal(
        "invalid pattern",
        local.check_pattern(request, "("),
        worker.check_pattern(request, "("),
    );
    let groups = agrees_on_refusal(
        "groups of an invalid pattern",
        local.pattern_groups(request, "("),
        worker.pattern_groups(request, "("),
    );
    for error in [check, groups] {
        assert!(error.reason().contains("unclosed group"), "{error}");
    }
}

fn durations_and_ranges(
    local: &dyn PolarsQuestions,
    worker: &dyn PolarsQuestions,
    request: &RequestContext,
) {
    let utc = MomentDtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned()));
    let interval = "2d12h";
    agrees(
        "cut UTC by days and hours",
        local.check_duration(request, interval, DurationUse::Cut, &utc),
        worker.check_duration(request, interval, DurationUse::Cut, &utc),
        (),
    );
    let day = MomentDtype::Date;
    let error = agrees_on_refusal(
        "cut a date by days and hours",
        local.check_duration(request, interval, DurationUse::Cut, &day),
        worker.check_duration(request, interval, DurationUse::Cut, &day),
    );
    assert_eq!(
        error.reason(),
        "cannot mix month, week, day, and sub-daily units for this operation"
    );

    let range = |step| RangeRequest::Integer {
        start: RangeBound::Constant(-3),
        end: RangeBound::Constant(8),
        step: Some(step),
        dtype: Some(Dtype::Int16),
    };
    let bounded = range(3);
    agrees(
        "stepped integer range",
        local.range_count(request, &bounded),
        worker.range_count(request, &bounded),
        RangeCount::Exact(4),
    );
    let dynamic = RangeRequest::Repeat {
        count: RangeBound::Dynamic,
    };
    agrees(
        "unknown repeat count",
        local.range_count(request, &dynamic),
        worker.range_count(request, &dynamic),
        RangeCount::Unknown,
    );
    let zero = range(0);
    assert_eq!(
        agrees_on_refusal(
            "zero range step",
            local.range_count(request, &zero),
            worker.range_count(request, &zero),
        ),
        RangeError::ZeroStep
    );
}

fn check_interruption(questions: &dyn PolarsQuestions) {
    let request = RequestContext::new(Some(Instant::now()));
    assert!(matches!(
        questions.read_date(&request, "not a date"),
        Err(QueryError::Engine(error)) if error.is_deadline_exceeded() && !error.is_cancelled()
    ));
    request.cancel();
    assert!(matches!(
        questions.read_date(&request, "not a date"),
        Err(QueryError::Engine(error)) if error.is_cancelled() && !error.is_deadline_exceeded()
    ));
}
