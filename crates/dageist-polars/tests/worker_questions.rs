//! Parity between the supervised native worker and the in-process questions.

use std::fmt::{Debug, Display};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::polars::{
    DurationUse, MomentDtype, PolarsQuestions, QueryError, RangeBound, RangeCount, RangeError,
    RangeRequest,
};
use dageist_engine_contract::wire::{Capability, PROTOCOL_VERSION};
use dageist_engine_contract::{
    DocumentDtype, Dtype, LiteralValue, RequestContext, Scalar, ScalarValue, TimeUnit,
    TimeZonePolicy,
};
use dageist_polars::InProcessEngine;

dageist_polars::declare_polars_allocator!();

#[test]
fn memory_a_program_allocates_is_counted_by_polars() {
    dageist_polars::assert_polars_allocator_selected();
}

struct SpillRoot(PathBuf);

impl SpillRoot {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("dageist-worker-questions-{}", std::process::id()));
        fs::create_dir(&path).expect("a new private worker spill directory");
        Self(path)
    }
}

impl Drop for SpillRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_worker_negotiates_and_matches_all_seven_questions() {
    let spill = SpillRoot::new();
    let compatibility = dageist_catalog::compatibility_digest();
    let policy = TimeZonePolicy::Validate;
    let worker = EngineClient::new(WorkerLaunch {
        executable: PathBuf::from(env!("CARGO_BIN_EXE_dageist-polars-engine")),
        arguments: Vec::new(),
        spill_root: spill.0.clone(),
        compatibility,
        time_zone_policy: policy,
    })
    .expect("a client for the native worker");

    let startup_end = Instant::now() + Duration::from_secs(5);
    let startup_context = RequestContext::new(Some(startup_end));
    let ready = worker
        .readiness(&startup_context)
        .expect("a verified Welcome within the five-second startup budget");
    assert_eq!(ready.welcome.version, PROTOCOL_VERSION);
    assert_eq!(ready.welcome.compatibility, compatibility);
    assert_eq!(ready.welcome.time_zone_policy, policy);
    assert_eq!(ready.welcome.capabilities, [Capability::Questions]);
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
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    assert!(
        worker.readiness(&request).is_err(),
        "the supervisor is closed"
    );
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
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
