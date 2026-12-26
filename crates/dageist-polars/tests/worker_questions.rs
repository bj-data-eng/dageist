//! Parity between the supervised native worker and the in-process engine.

use dageist_engine_contract::polars::worker_environment;
use dageist_engine_contract::{
    DocumentRuns, EngineSettings, FrameColumns, FrameRows, FrameScans, FrameSchemas, InputReads,
    Previews, SampleTables, StoredTables,
};
use std::fmt::{Debug, Display};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::limits::Limit;
use dageist_engine_contract::polars::{
    DateParts, DurationUse, LocalPolarsQuestions, PolarsEngine, PolarsQuestions, QueryError,
    RangeBound, RangeCount, RangeError, RangeRequest, TemporalConstant, TemporalDtype,
    TemporalRange, TimeParts,
};
use dageist_engine_contract::sample::{DOCUMENT_COLUMNS, documents_generated};
use dageist_engine_contract::wire::{Capability, CompatibilityDigest, FrameKind, PROTOCOL_VERSION};
use dageist_engine_contract::{
    Block, Call, ColumnDescription, ColumnInfo, ConnectedColumn, DocumentDtype, Dtype, EngineError,
    FileFormat, FirstValues, Frame, InputDescription, InputError, InputKind, Inputs, ListOrigin,
    LiteralValue, NamedArgument, Origin, RequestContext, SampleSpec, Scalar, ScalarValue, Schema,
    TableMetadata, TableRef, TimeUnit, TimeZonePolicy, Value,
};
use dageist_polars::InProcessEngine;
use dageist_test_support::corpus::timing_table;
use polars::prelude::{
    IpcStreamReader, IpcWriter, NamedFrom, ParquetReader, ParquetWriter, SerReader, SerWriter,
    Series, df,
};

dageist_polars::declare_polars_allocator!();

#[test]
fn memory_a_program_allocates_is_counted_by_polars() {
    dageist_polars::assert_polars_allocator_selected();
}

struct SpillRoot(PathBuf);

impl SpillRoot {
    fn new(test: &str) -> Self {
        Self::under(&std::env::temp_dir(), test)
    }

    fn under(root: &Path, test: &str) -> Self {
        let path = root.join(format!("dageist-worker-{test}-{}", std::process::id()));
        fs::create_dir(&path).expect("a new private worker test directory");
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
        environment: worker_environment(
            &spill.0,
            TimeZonePolicy::Validate,
            &EngineSettings::default(),
        ),
        compatibility,
        time_zone_policy: TimeZonePolicy::Validate,
    })
    .expect("a client for the native worker")
}

#[test]
fn native_worker_negotiates_and_matches_all_eight_questions() {
    let spill = SpillRoot::new("questions");
    let compatibility = dageist_catalog::compatibility_digest();
    let worker = launch_worker(&spill, compatibility);

    let startup_end = Instant::now() + Duration::from_secs(5);
    let startup_context = RequestContext::new(startup_end);
    let ready = worker
        .readiness(&startup_context)
        .expect("a verified Welcome within the five-second startup budget");
    assert_eq!(ready.welcome.version, PROTOCOL_VERSION);
    assert_eq!(ready.welcome.compatibility, compatibility);
    assert_eq!(ready.welcome.time_zone_policy, TimeZonePolicy::Validate);
    assert_eq!(
        ready.welcome.capabilities,
        [
            Capability::Questions,
            Capability::Frames,
            Capability::Tables,
            Capability::Documents
        ]
    );
    assert_ne!(ready.welcome.build.as_bytes(), &[0; 32]);

    let in_process = InProcessEngine::new();
    let request = RequestContext::new(Instant::now() + Duration::from_secs(30));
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

    let stream_request = RequestContext::new(Instant::now() + Duration::from_secs(30));
    streamed_literal(&in_process, &worker, &stream_request);
    agrees(
        "small question after streaming",
        in_process.parse_date(&stream_request, "29.02.2024"),
        worker.parse_date(&stream_request, "29.02.2024"),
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

/// The durations Polars panics on when a method rounds by them, which a worker that ends on any
/// panic must refuse before it asks, and keep answering after.
#[test]
fn native_worker_refuses_a_duration_polars_panics_on_and_keeps_answering() {
    let spill = SpillRoot::new("panicking-durations");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
    let ready = worker
        .readiness(&request)
        .expect("a verified Welcome from the native worker");
    let in_process = InProcessEngine::new();

    let datetime =
        |unit, zone: Option<&str>| TemporalDtype::Datetime(unit, zone.map(str::to_owned));
    let refused = [
        (
            "round microseconds by a nanosecond",
            "1ns",
            datetime(TimeUnit::Microseconds, None),
            "us",
        ),
        (
            "round UTC microseconds by 999 nanoseconds",
            "999ns",
            datetime(TimeUnit::Microseconds, Some("UTC")),
            "us",
        ),
        (
            "round milliseconds by 999 microseconds",
            "999us",
            datetime(TimeUnit::Milliseconds, None),
            "ms",
        ),
        (
            "round UTC milliseconds by a microsecond and a nanosecond",
            "1us1ns",
            datetime(TimeUnit::Milliseconds, Some("UTC")),
            "ms",
        ),
        (
            "round nanoseconds by a zero duration",
            "0d",
            datetime(TimeUnit::Nanoseconds, None),
            "ns",
        ),
        (
            "round an unknown `Datetime` by a zero duration",
            "0ns",
            TemporalDtype::Unknown,
            "ns",
        ),
    ];
    for (probe, duration, on, unit) in refused {
        let error = agrees_on_refusal(
            probe,
            in_process.check_duration(&request, duration, DurationUse::Round, &on),
            worker.check_duration(&request, duration, DurationUse::Round, &on),
        );
        assert_eq!(
            error.reason(),
            format!(
                "interval {duration} is too small for time unit {unit} and was rounded down to zero"
            ),
            "{probe}"
        );
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{probe}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, ready.epoch, "{probe}: the worker was replaced");
    }

    // A `tolerance` of an asof join answers the same in the worker: Polars' words for a month,
    // and dageist's for a negative amount, of which Polars takes the absolute value.
    for (duration, reason) in [
        (
            "1mo",
            "cannot use month offset in timedelta of an asof join; consider using 4 weeks",
        ),
        (
            "-1d",
            "a `tolerance` is not negative, and Polars takes the absolute value of it",
        ),
    ] {
        let unknown = TemporalDtype::Unknown;
        let error = agrees_on_refusal(
            duration,
            in_process.check_duration(&request, duration, DurationUse::Tolerance, &unknown),
            worker.check_duration(&request, duration, DurationUse::Tolerance, &unknown),
        );
        assert_eq!(error.reason(), reason, "{duration}");
    }

    // What Polars executes is still executed: a truncation by a nanosecond leaves a `Datetime` as
    // it is, and a round by a duration the time unit holds works.
    let microseconds = datetime(TimeUnit::Microseconds, None);
    agrees(
        "truncate microseconds by a nanosecond",
        in_process.check_duration(&request, "1ns", DurationUse::Truncate, &microseconds),
        worker.check_duration(&request, "1ns", DurationUse::Truncate, &microseconds),
        (),
    );
    agrees(
        "round microseconds by a microsecond",
        in_process.check_duration(&request, "1us", DurationUse::Round, &microseconds),
        worker.check_duration(&request, "1us", DurationUse::Round, &microseconds),
        (),
    );
    let after = worker
        .readiness(&request)
        .expect("the worker answers after every refusal");
    assert_eq!(after.epoch, ready.epoch);
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
}

/// A `datetime_range` of literal bounds whose interval is the one given, from 1 January to 5
/// January 2024.
fn january_datetime_range(interval: &str) -> RangeRequest {
    let literal = |value: i64| {
        Box::new(TemporalConstant::Literal {
            value: LiteralValue::Integer(value),
            dtype: None,
            allow_object: false,
        })
    };
    let datetime = |day: i64| {
        RangeBound::Constant(Box::new(TemporalConstant::Datetime {
            date: DateParts {
                year: literal(2024),
                month: literal(1),
                day: literal(day),
            },
            time: TimeParts::default(),
            time_unit: None,
            time_zone: None,
            ambiguous: None,
        }))
    };
    RangeRequest::Datetime {
        range: TemporalRange {
            start: datetime(1),
            end: datetime(5),
            interval: Some(interval.to_owned()),
            closed: None,
            eager: false,
            for_each_row: false,
        },
        time_unit: None,
        time_zone: None,
    }
}

/// The intervals whose amounts a debug build of Polars panics on as it adds them up, and a build
/// without overflow checks wraps around on, which the worker refuses before it asks.
#[test]
fn native_worker_refuses_a_range_interval_polars_panics_on_and_keeps_answering() {
    let spill = SpillRoot::new("panicking-ranges");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
    let ready = worker
        .readiness(&request)
        .expect("a verified Welcome from the native worker");
    let in_process = InProcessEngine::new();

    for interval in ["99999999999y", "9223372036854775808ns", "106752d", "15250w"] {
        let asked = january_datetime_range(interval);
        let over_the_pipe = worker.range_count(&request, &asked);
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{interval}: the worker no longer answers: {error}"));
        assert_eq!(
            again.epoch, ready.epoch,
            "{interval}: the worker was replaced"
        );
        let error = agrees_on_refusal(
            interval,
            in_process.range_count(&request, &asked),
            over_the_pipe,
        );
        assert_eq!(
            error,
            RangeError::Polars("Polars holds a `Duration` of at most `2^63 - 1` nanoseconds; write a shorter duration string".to_owned()),
            "{interval}"
        );
    }

    // What Polars counts is still counted.
    let week = january_datetime_range("1d");
    agrees(
        "a range of days after the refusals",
        in_process.range_count(&request, &week),
        worker.range_count(&request, &week),
        RangeCount::Exact(5),
    );
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
}

/// A range of days whose bounds are both the literal `Datetime`, in nanoseconds.
fn nanosecond_datetime_range(parts: [LiteralValue; 7]) -> RangeRequest {
    let literal = |value: LiteralValue| {
        Box::new(TemporalConstant::Literal {
            value,
            dtype: None,
            allow_object: false,
        })
    };
    let datetime = || {
        RangeBound::Constant(Box::new(TemporalConstant::Datetime {
            date: DateParts {
                year: literal(parts[0].clone()),
                month: literal(parts[1].clone()),
                day: literal(parts[2].clone()),
            },
            time: TimeParts {
                hour: Some(literal(parts[3].clone())),
                minute: Some(literal(parts[4].clone())),
                second: Some(literal(parts[5].clone())),
                microsecond: Some(literal(parts[6].clone())),
            },
            time_unit: Some(TimeUnit::Nanoseconds),
            time_zone: None,
            ambiguous: None,
        }))
    };
    RangeRequest::Datetime {
        range: TemporalRange {
            start: datetime(),
            end: datetime(),
            interval: Some("1d".to_owned()),
            closed: None,
            eager: false,
            for_each_row: false,
        },
        time_unit: Some(TimeUnit::Nanoseconds),
        time_zone: None,
    }
}

/// A `Datetime` out of range for nanoseconds makes Polars unwrap a failed conversion and
/// panic, in every build, which the worker refuses before it asks.
#[test]
fn native_worker_refuses_a_datetime_out_of_range_for_nanoseconds_and_keeps_answering() {
    let spill = SpillRoot::new("panicking-datetimes");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
    let ready = worker
        .readiness(&request)
        .expect("a verified Welcome from the native worker");
    let in_process = InProcessEngine::new();

    let beyond = [
        ("2263-01-01", [2263, 1, 1, 0, 0, 0, 0]),
        ("9999-12-31", [9999, 12, 31, 23, 59, 59, 999_999]),
        (
            "1677-09-21 00:12:43.145224",
            [1677, 9, 21, 0, 12, 43, 145_224],
        ),
        (
            "2262-04-11 23:47:16.854776",
            [2262, 4, 11, 23, 47, 16, 854_776],
        ),
        ("-262143-01-01", [-262_143, 1, 1, 0, 0, 0, 0]),
        (
            "2262-04-11 23:47:59 and a leap second of a second",
            [2262, 4, 11, 23, 47, 59, 1_000_000],
        ),
        (
            "2300-01-01 00:00:59 and a leap second of a second and a half",
            [2300, 1, 1, 0, 0, 59, 1_500_000],
        ),
        (
            "2300-01-01 and microseconds that wrap in an i32",
            [2300, 1, 1, 0, 0, 0, 4_294_968],
        ),
    ];
    for (probe, parts) in beyond {
        let asked = nanosecond_datetime_range(parts.map(LiteralValue::Integer));
        let over_the_pipe = worker.range_count(&request, &asked);
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{probe}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, ready.epoch, "{probe}: the worker was replaced");
        let error = agrees_on_refusal(
            probe,
            in_process.range_count(&request, &asked),
            over_the_pipe,
        );
        let RangeError::NanosecondDatetime(words) = error else {
            panic!("{probe}: a refusal of the rule of nanosecond moments, not {error:?}");
        };
        assert!(
            words.contains("is out of bounds for time unit `ns`"),
            "{probe}: {words}"
        );
    }

    // The `Datetime` values nanoseconds hold, at both bounds, are counted as Polars counts them.
    for (probe, parts) in [
        (
            "1677-09-21 00:12:43.145225",
            [1677, 9, 21, 0, 12, 43, 145_225],
        ),
        (
            "2262-04-11 23:47:16.854775",
            [2262, 4, 11, 23, 47, 16, 854_775],
        ),
        ("2024-01-01", [2024, 1, 1, 0, 0, 0, 0]),
        (
            "1970-01-01 00:00:59 and a leap second of a second",
            [1970, 1, 1, 0, 0, 59, 1_000_000],
        ),
    ] {
        let held = nanosecond_datetime_range(parts.map(LiteralValue::Integer));
        agrees(
            probe,
            in_process.range_count(&request, &held),
            worker.range_count(&request, &held),
            RangeCount::Exact(1),
        );
    }
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
}

/// A `Datetime` whose year is a float, which Polars truncates to an integer, or a component that
/// is a string, which it casts, panics in nanoseconds as an integer does.
#[test]
fn native_worker_refuses_a_nanosecond_datetime_of_a_float_or_a_string_and_keeps_answering() {
    let spill = SpillRoot::new("panicking-floats");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
    let ready = worker
        .readiness(&request)
        .expect("a verified Welcome from the native worker");
    let in_process = InProcessEngine::new();
    let parts = |year: LiteralValue| {
        [
            year,
            LiteralValue::Integer(1),
            LiteralValue::Integer(1),
            LiteralValue::Integer(0),
            LiteralValue::Integer(0),
            LiteralValue::Integer(0),
            LiteralValue::Integer(0),
        ]
    };
    for (probe, year) in [
        (
            "the year 2300.0",
            LiteralValue::float(2300.0).expect("finite"),
        ),
        (
            "the year 1676.5",
            LiteralValue::float(1676.5).expect("finite"),
        ),
        ("the year \"1500\"", LiteralValue::String("1500".to_owned())),
    ] {
        let asked = nanosecond_datetime_range(parts(year));
        let over_the_pipe = worker.range_count(&request, &asked);
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{probe}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, ready.epoch, "{probe}: the worker was replaced");
        let error = agrees_on_refusal(
            probe,
            in_process.range_count(&request, &asked),
            over_the_pipe,
        );
        assert!(
            matches!(error, RangeError::NanosecondDatetime(_)),
            "{probe}: {error:?}"
        );
    }
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
}

/// A range of intervals that need the calendar, stepped from its start through chrono and sized by
/// a subtraction of its ends, which Polars panics on before it makes a value where the ends are
/// wider than an `i64` of the unit or no calendar reads the start.
#[test]
fn native_worker_refuses_a_calendar_range_polars_panics_on_and_keeps_answering() {
    let spill = SpillRoot::new("panicking-calendars");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
    let ready = worker
        .readiness(&request)
        .expect("a verified Welcome from the native worker");
    let in_process = InProcessEngine::new();
    let literal = |value: i64| {
        Box::new(TemporalConstant::Literal {
            value: LiteralValue::Integer(value),
            dtype: None,
            allow_object: false,
        })
    };
    let datetime = |year: i64| {
        RangeBound::Constant(Box::new(TemporalConstant::Datetime {
            date: DateParts {
                year: literal(year),
                month: literal(1),
                day: literal(1),
            },
            time: TimeParts::default(),
            time_unit: None,
            time_zone: None,
            ambiguous: None,
        }))
    };
    let counted_in = |start: RangeBound<_>, end, interval: &str, unit| RangeRequest::Datetime {
        range: TemporalRange {
            start,
            end,
            interval: Some(interval.to_owned()),
            closed: None,
            eager: false,
            for_each_row: false,
        },
        time_unit: unit,
        time_zone: None,
    };
    let raw = |count: i64| {
        RangeBound::Constant(Box::new(TemporalConstant::Literal {
            value: LiteralValue::Integer(count),
            dtype: Some(Dtype::Datetime(TimeUnit::Microseconds, None)),
            allow_object: false,
        }))
    };
    let refused = [
        (
            "five centuries by the month, in nanoseconds",
            counted_in(
                datetime(1700),
                datetime(2200),
                "1mo",
                Some(TimeUnit::Nanoseconds),
            ),
            "wider than an i64",
        ),
        (
            "half a million years by the year, in microseconds",
            counted_in(datetime(-262_000), datetime(262_000), "1y", None),
            "wider than an i64",
        ),
        (
            "moments no calendar reads by the month",
            counted_in(
                raw(9_000_000_000_000_000_000),
                raw(9_100_000_000_000_000_000),
                "1mo",
                None,
            ),
            "out of range for the calendar",
        ),
    ];
    for (probe, asked, words) in refused {
        let over_the_pipe = worker.range_count(&request, &asked);
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{probe}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, ready.epoch, "{probe}: the worker was replaced");
        let error = agrees_on_refusal(
            probe,
            in_process.range_count(&request, &asked),
            over_the_pipe,
        );
        let RangeError::Polars(said) = error else {
            panic!("{probe}: a refusal of Polars' kind, not {error:?}");
        };
        assert!(said.contains(words), "{probe}: {said}");
    }
    // A range a century wide by the month is counted, in nanoseconds too.
    let century = counted_in(
        datetime(1700),
        datetime(1800),
        "1mo",
        Some(TimeUnit::Nanoseconds),
    );
    agrees(
        "a century by the month",
        in_process.range_count(&request, &century),
        worker.range_count(&request, &century),
        RangeCount::Exact(1201),
    );
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
}

/// A `datetime_range` of literal bounds, built from the components of each bound, whose bounds
/// are built in a time zone, or in no time zone, and which is cast to the time zone of the
/// range.
fn zoned_range(
    bounds: ([i64; 5], [i64; 5]),
    bounds_zone: Option<&str>,
    interval: &str,
    zone: &str,
) -> RangeRequest {
    let literal = |value: i64| {
        Box::new(TemporalConstant::Literal {
            value: LiteralValue::Integer(value),
            dtype: None,
            allow_object: false,
        })
    };
    let datetime = |parts: [i64; 5]| {
        RangeBound::Constant(Box::new(TemporalConstant::Datetime {
            date: DateParts {
                year: literal(parts[0]),
                month: literal(parts[1]),
                day: literal(parts[2]),
            },
            time: TimeParts {
                hour: Some(literal(parts[3])),
                minute: Some(literal(parts[4])),
                ..TimeParts::default()
            },
            time_unit: None,
            time_zone: bounds_zone.map(str::to_owned),
            ambiguous: None,
        }))
    };
    RangeRequest::Datetime {
        range: TemporalRange {
            start: datetime(bounds.0),
            end: datetime(bounds.1),
            interval: Some(interval.to_owned()),
            closed: None,
            eager: false,
            for_each_row: false,
        },
        time_unit: None,
        time_zone: Some(zone.to_owned()),
    }
}

/// A range of intervals that need the calendar in a zone other than UTC, near the first or the last
/// datetime the calendar represents: Polars steps it in the zone's local time, through the offset,
/// and computes the step after its last value, which `expect`s a datetime the calendar represents.
#[test]
fn native_worker_refuses_a_zoned_calendar_range_at_the_edge_of_the_calendar_and_keeps_answering() {
    let spill = SpillRoot::new("panicking-zoned-ranges");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
    let ready = worker
        .readiness(&request)
        .expect("a verified Welcome from the native worker");
    let in_process = InProcessEngine::new();
    let refused = [
        (
            "the step after the end passes the last `Datetime`",
            zoned_range(
                ([262_142, 12, 28, 0, 0], [262_142, 12, 31, 1, 0]),
                None,
                "1d",
                "Europe/Berlin",
            ),
        ),
        (
            "a week of it, from a start a few days before",
            zoned_range(
                ([262_142, 12, 10, 0, 0], [262_142, 12, 31, 0, 0]),
                None,
                "1w",
                "Europe/Berlin",
            ),
        ),
        (
            "UTC bounds at the last `Datetime`, cast to a zone ahead of it",
            zoned_range(
                ([262_142, 12, 31, 23, 30], [262_142, 12, 31, 23, 45]),
                Some("UTC"),
                "1d",
                "Europe/Berlin",
            ),
        ),
        (
            "a UTC bound at the first `Datetime`, cast to a zone behind it",
            zoned_range(
                ([-262_143, 1, 1, 0, 30], [-262_143, 1, 4, 0, 0]),
                Some("UTC"),
                "1d",
                "America/New_York",
            ),
        ),
    ];
    for (probe, asked) in refused {
        let over_the_pipe = worker.range_count(&request, &asked);
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{probe}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, ready.epoch, "{probe}: the worker was replaced");
        let error = agrees_on_refusal(
            probe,
            in_process.range_count(&request, &asked),
            over_the_pipe,
        );
        let RangeError::Polars(said) = error else {
            panic!("{probe}: a refusal of Polars' kind, not {error:?}");
        };
        assert!(said.contains("calendar"), "{probe}: {said}");
    }
    // Ten days from the last datetime, a few days from the first, and a range that has no value at
    // the last day, are counted as Polars counts them.
    for (probe, asked, count) in [
        (
            "a week before the last day",
            zoned_range(
                ([262_142, 12, 10, 0, 0], [262_142, 12, 20, 0, 0]),
                None,
                "1d",
                "Europe/Berlin",
            ),
            11,
        ),
        (
            "four days after the first day",
            zoned_range(
                ([-262_143, 1, 5, 0, 0], [-262_143, 1, 9, 0, 0]),
                None,
                "1d",
                "America/New_York",
            ),
            5,
        ),
        (
            "a range that starts after it ends, at the last day",
            zoned_range(
                ([262_142, 12, 31, 1, 0], [262_142, 12, 30, 0, 0]),
                None,
                "1mo",
                "Europe/Berlin",
            ),
            0,
        ),
    ] {
        agrees(
            probe,
            in_process.range_count(&request, &asked),
            worker.range_count(&request, &asked),
            RangeCount::Exact(count),
        );
    }
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
    fs::remove_dir_all(&spill.0).expect("remove the disposable spill directory after shutdown");
}

#[test]
fn native_worker_resolves_frames_and_preserves_schema_rejections() {
    let spill = SpillRoot::new("frames");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let portable: &dyn PolarsEngine = &worker;
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    assert!(ready.welcome.capabilities.contains(&Capability::Frames));

    let local = InProcessEngine::new();
    let request = RequestContext::new(Instant::now() + Duration::from_secs(30));
    let source = timing_table("documents.parquet");
    let in_process = local
        .scan(&request, &source, FileFormat::Parquet)
        .expect("plan the corpus scan in process");
    let remote = portable
        .scan(&request, &source, FileFormat::Parquet)
        .expect("plan the corpus scan in the worker");
    let schema = local.schema(&request, &in_process).expect("corpus schema");
    assert_eq!(
        portable.schema(&request, &remote).expect("remote schema"),
        schema
    );
    let columns = portable.columns(&request, &remote).expect("remote columns");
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

    // A reader's scan of a file, and its refusals, are the same in the worker as in process.
    let reader = Call::from_parts(
        "polars.scan_parquet",
        vec![NamedArgument::new(
            "source",
            Value::Path("documents.parquet".to_owned()),
        )],
    );
    let held = Call::from_parts(
        "polars.scan_parquet",
        vec![NamedArgument::new("low_memory", Value::Boolean(Some(true)))],
    );
    let missing = spill.0.join("missing.parquet");
    let read: Vec<_> = [&local as &dyn PolarsEngine, portable]
        .into_iter()
        .map(|engine| {
            let frame = engine
                .read_file(&request, &reader, &source)
                .expect("read the corpus by its reader");
            let rows = engine
                .working_rows(&request, &frame, 10, &|| false)
                .expect("the rows of the reader")
                .expect("its rows");
            let refusals = [(&reader, &missing), (&held, &source)].map(|(call, path)| match engine
                .read_file(&request, call, path)
            {
                Err(QueryError::Rejected(error)) => error.to_string(),
                other => panic!("the reader is refused: {other:?}"),
            });
            (
                engine.schema(&request, &frame).expect("its schema"),
                engine.render_preview(&request, &rows).expect("its preview"),
                refusals,
            )
        })
        .collect();
    assert_eq!(read[0], read[1]);
    let (read_schema, _, [missing_words, held_words]) = &read[0];
    assert_eq!(*read_schema, schema);
    assert!(
        missing_words.starts_with(&format!("`{}`: ", missing.display())),
        "{missing_words}"
    );
    assert_eq!(
        held_words,
        "the start, low_memory: `low_memory` stays at its default: the engine chooses how it \
         reads the file. Remove the argument"
    );

    // Each argument that a reader entry offers reaches the builder in the worker as in process.
    let dtype = |word| {
        Value::Dtype(
            DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype of a document"),
        )
    };
    let column = |name: &str| Value::Columns(vec![name.to_owned()]);
    let word = |word: &str| Value::Choice(word.to_owned());
    let options = Call::from_parts(
        "polars.scan_parquet",
        [
            ("source", Value::Path("documents.parquet".to_owned())),
            ("n_rows", Value::Integer(2)),
            ("row_index_name", Value::String("i".to_owned())),
            ("row_index_offset", Value::Integer(5)),
            (
                "schema",
                Value::Pairs(vec![
                    (column("row_days"), dtype("Int64")),
                    (column("y"), dtype("String")),
                ]),
            ),
            ("missing_columns", word("insert")),
            ("extra_columns", word("ignore")),
        ]
        .into_iter()
        .map(|(name, value)| NamedArgument::new(name, value))
        .collect(),
    );
    let [first, second] = [&local as &dyn PolarsEngine, portable].map(|engine| {
        let frame = engine
            .read_file(&request, &options, &source)
            .expect("read the corpus with each option");
        let rows = engine
            .working_rows(&request, &frame, 10, &|| false)
            .expect("the rows of the reader")
            .expect("its rows");
        (
            engine.schema(&request, &frame).expect("its schema"),
            engine.render_preview(&request, &rows).expect("its preview"),
        )
    });
    assert_eq!(first, second);
    let names: Vec<_> = first.0.iter().map(|column| column.name()).collect();
    assert_eq!(names, ["i", "row_days", "y"]);
    let dtypes: Vec<_> = first.0.iter().map(|column| column.dtype()).collect();
    assert_eq!(dtypes, [&Dtype::UInt32, &Dtype::Int64, &Dtype::String]);
    // The first two rows of the file, whose index counts from 5, with a column of nulls for the
    // column that the file lacks.
    let preview = first.1.rows();
    assert_eq!(preview.len(), 2);
    for (row, index) in preview.iter().zip(["5", "6"]) {
        assert_eq!(row[0].as_deref(), Some(index));
        assert_eq!(row[2], None);
    }

    // Each argument that `scan_csv` offers reaches the builder in the worker as in process.
    let csv = spill.0.join("rows.csv");
    std::fs::write(
        &csv,
        "skipped;line\n#c\nn;s\nskipped;row\n1;'a;b'\n2;x;extra\n3;c\n",
    )
    .expect("a file of the run");
    let text = |value: &str| Value::String(value.to_owned());
    let flag = |value: bool| Value::Boolean(Some(value));
    let csv_call = Call::from_parts(
        "polars.scan_csv",
        [
            ("source", Value::Path("rows.csv".to_owned())),
            ("has_header", flag(true)),
            ("separator", text(";")),
            ("comment_prefix", text("#")),
            ("quote_char", text("'")),
            ("skip_rows", Value::Integer(0)),
            ("skip_lines", Value::Integer(1)),
            ("ignore_errors", flag(false)),
            ("n_rows", Value::Integer(2)),
            ("encoding", word("utf8-lossy")),
            ("skip_rows_after_header", Value::Integer(1)),
            ("row_index_name", text("i")),
            ("row_index_offset", Value::Integer(5)),
            ("eol_char", text("\n")),
            ("truncate_ragged_lines", flag(true)),
            ("raise_if_empty", Value::Boolean(None)),
        ]
        .into_iter()
        .map(|(name, value)| NamedArgument::new(name, value))
        .collect(),
    );
    let [first, second] = [&local as &dyn PolarsEngine, portable].map(|engine| {
        let frame = engine
            .read_file(&request, &csv_call, &csv)
            .expect("read the file with each option");
        let rows = engine
            .working_rows(&request, &frame, 10, &|| false)
            .expect("the rows of the reader")
            .expect("its rows");
        (
            engine.schema(&request, &frame).expect("its schema"),
            engine.render_preview(&request, &rows).expect("its preview"),
        )
    });
    assert_eq!(first, second);
    let names: Vec<_> = first.0.iter().map(|column| column.name()).collect();
    assert_eq!(names, ["i", "n", "s"]);
    // The line before the comment is skipped, and the first row after the names. Of the two rows
    // that `n_rows` takes, the second is cut at its third field.
    let preview = first.1.rows();
    let cells: Vec<Vec<Option<&str>>> = preview
        .iter()
        .map(|row| row.iter().map(Option::as_deref).collect())
        .collect();
    assert_eq!(
        cells,
        [
            [Some("5"), Some("1"), Some("a;b")],
            [Some("6"), Some("2"), Some("x")],
        ]
    );

    // A list of strings, a dict of dtypes and `None` cross the wire and reach the builder, and the
    // worker gives the table that the adapter gives in process.
    let named = spill.0.join("named.csv");
    std::fs::write(&named, "a;b\n\"1;NA\n2;-\n").expect("a file of the run");
    let strings = |values: &[&str]| Value::List(values.iter().map(|value| text(value)).collect());
    let dtype = |word: &str| {
        Value::Dtype(
            DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype of a document"),
        )
    };
    let csv_call = Call::from_parts(
        "polars.scan_csv",
        [
            ("source", Value::Path("named.csv".to_owned())),
            ("separator", text(";")),
            ("quote_char", Value::None),
            (
                "schema_overrides",
                Value::Pairs(vec![(Value::Columns(vec!["y".to_owned()]), dtype("Int64"))]),
            ),
            ("null_values", strings(&["NA", "-"])),
            ("empty_string_is_null", flag(true)),
            ("infer_schema", flag(true)),
            ("infer_schema_length", Value::None),
            ("try_parse_dates", flag(false)),
            ("new_columns", strings(&["x", "y"])),
            ("decimal_comma", flag(false)),
            ("extra_columns", word("raise")),
            ("missing_columns", word("raise")),
        ]
        .into_iter()
        .map(|(name, value)| NamedArgument::new(name, value))
        .collect(),
    );
    let [first, second] = [&local as &dyn PolarsEngine, portable].map(|engine| {
        let frame = engine
            .read_file(&request, &csv_call, &named)
            .expect("read the file with each option");
        let rows = engine
            .working_rows(&request, &frame, 10, &|| false)
            .expect("the rows of the reader")
            .expect("its rows");
        (
            engine.schema(&request, &frame).expect("its schema"),
            engine.render_preview(&request, &rows).expect("its preview"),
        )
    });
    assert_eq!(first, second);
    let names: Vec<_> = first.0.iter().map(|column| column.name()).collect();
    assert_eq!(names, ["x", "y"]);
    let dtypes: Vec<_> = first.0.iter().map(|column| column.dtype()).collect();
    assert_eq!(dtypes, [&Dtype::String, &Dtype::Int64]);
    // With quoting off, the quote is a character of the first value, and `NA` and `-` are null.
    let cells: Vec<Vec<Option<&str>>> = first
        .1
        .rows()
        .iter()
        .map(|row| row.iter().map(Option::as_deref).collect())
        .collect();
    assert_eq!(cells, [[Some("\"1"), None], [Some("2"), None]]);

    // Each argument that `scan_ipc` and `scan_lines` offer reaches the builder in the worker as
    // in process.
    let arrow = spill.0.join("rows.arrow");
    IpcWriter::new(std::fs::File::create(&arrow).expect("a file of the run"))
        .finish(&mut df!("n" => [1_i64, 2, 3]).expect("three rows"))
        .expect("an IPC file");
    let lines = spill.0.join("rows.txt");
    std::fs::write(&lines, "a\n\nb\n").expect("a file of the run");
    let options = |name: &str| {
        vec![
            ("n_rows", Value::Integer(2)),
            ("row_index_name", text(name)),
            ("row_index_offset", Value::Integer(5)),
        ]
    };
    for (entry, path, mut given, expected) in [
        (
            "polars.scan_ipc",
            &arrow,
            options("i"),
            [[Some("5"), Some("1")], [Some("6"), Some("2")]],
        ),
        (
            "polars.scan_lines",
            &lines,
            options("i"),
            [[Some("5"), Some("a")], [Some("6"), Some("")]],
        ),
    ] {
        given.insert(0, ("source", Value::Path("rows".to_owned())));
        let column = if entry == "polars.scan_lines" {
            given.push(("name", text("t")));
            "t"
        } else {
            "n"
        };
        let call = Call::from_parts(
            entry,
            given
                .into_iter()
                .map(|(name, value)| NamedArgument::new(name, value))
                .collect(),
        );
        let [first, second] = [&local as &dyn PolarsEngine, portable].map(|engine| {
            let frame = engine
                .read_file(&request, &call, path)
                .expect("read the file with each option");
            let rows = engine
                .working_rows(&request, &frame, 10, &|| false)
                .expect("the rows of the reader")
                .expect("its rows");
            (
                engine.schema(&request, &frame).expect("its schema"),
                engine.render_preview(&request, &rows).expect("its preview"),
            )
        });
        assert_eq!(first, second, "{entry}");
        let names: Vec<_> = first.0.iter().map(|column| column.name()).collect();
        assert_eq!(names, ["i", column], "{entry}");
        let cells: Vec<Vec<Option<&str>>> = first
            .1
            .rows()
            .iter()
            .map(|row| row.iter().map(Option::as_deref).collect())
            .collect();
        assert_eq!(cells, expected, "{entry}");
    }

    // Each argument that `scan_ndjson` offers reaches the builder in the worker as in process.
    let json = spill.0.join("rows.ndjson");
    std::fs::write(&json, "{\"n\":1}\n{\"n\":true}\n{\"n\":3}\n").expect("a file of the run");
    let pairs = |dtype| {
        Value::Pairs(vec![(
            Value::Columns(vec!["n".to_owned()]),
            Value::Dtype(DocumentDtype::parse(dtype, TimeZonePolicy::Validate).expect("a dtype")),
        )])
    };
    for (given, column, expected) in [
        (
            vec![
                ("schema", pairs("Float64")),
                ("n_rows", Value::Integer(2)),
                ("row_index_name", text("i")),
                ("row_index_offset", Value::Integer(5)),
                ("ignore_errors", Value::Boolean(Some(true))),
            ],
            "i",
            [[Some("5"), Some("1.0")], [Some("6"), None]],
        ),
        (
            vec![
                ("schema_overrides", pairs("String")),
                ("infer_schema_length", Value::None),
                ("n_rows", Value::Integer(2)),
                ("row_index_name", text("i")),
            ],
            "i",
            [[Some("0"), Some("1")], [Some("1"), Some("true")]],
        ),
    ] {
        let mut given = given;
        given.insert(0, ("source", Value::Path("rows".to_owned())));
        let call = Call::from_parts(
            "polars.scan_ndjson",
            given
                .into_iter()
                .map(|(name, value)| NamedArgument::new(name, value))
                .collect(),
        );
        let [first, second] = [&local as &dyn PolarsEngine, portable].map(|engine| {
            let frame = engine
                .read_file(&request, &call, &json)
                .expect("read the file with each option");
            let rows = engine
                .working_rows(&request, &frame, 10, &|| false)
                .expect("the rows of the reader")
                .expect("its rows");
            (
                engine.schema(&request, &frame).expect("its schema"),
                engine.render_preview(&request, &rows).expect("its preview"),
            )
        });
        assert_eq!(first, second);
        let names: Vec<_> = first.0.iter().map(|column| column.name()).collect();
        assert_eq!(names, [column, "n"]);
        let cells: Vec<Vec<Option<&str>>> = first
            .1
            .rows()
            .iter()
            .map(|row| row.iter().map(Option::as_deref).collect())
            .collect();
        assert_eq!(cells, expected);
    }
    // The default length reads both lines of this file, which has the columns `n` and `x`, so
    // that a length of 1 reaches the builder where `x` is no column.
    let later = spill.0.join("later.ndjson");
    std::fs::write(&later, "{\"n\":1}\n{\"n\":2,\"x\":3}\n").expect("a file of the run");
    let call = Call::from_parts(
        "polars.scan_ndjson",
        vec![
            NamedArgument::new("source", Value::Path("later".to_owned())),
            NamedArgument::new("infer_schema_length", Value::Integer(1)),
        ],
    );
    for engine in [&local as &dyn PolarsEngine, portable] {
        let frame = engine
            .read_file(&request, &call, &later)
            .expect("the columns of the first line");
        let schema = engine.schema(&request, &frame).expect("its schema");
        let names: Vec<_> = schema.iter().map(|column| column.name()).collect();
        assert_eq!(names, ["n"]);
    }

    // A `schema` of no column gives no column, and each line a row, which the preview holds.
    let call = Call::from_parts(
        "polars.scan_ndjson",
        vec![
            NamedArgument::new("source", Value::Path("rows".to_owned())),
            NamedArgument::new("schema", Value::Pairs(Vec::new())),
        ],
    );
    for engine in [&local as &dyn PolarsEngine, portable] {
        let frame = engine
            .read_file(&request, &call, &json)
            .expect("read no column");
        assert_eq!(
            engine.schema(&request, &frame).expect("its schema"),
            Schema::default()
        );
        let rows = engine
            .working_rows(&request, &frame, 10, &|| false)
            .expect("the rows of no column")
            .expect("its rows");
        let preview = engine.render_preview(&request, &rows).expect("its preview");
        assert!(preview.columns().is_empty());
        assert_eq!(preview.rows().len(), 3);
    }

    // The empty table has no column and no row, in the worker as in process.
    for engine in [&local as &dyn PolarsEngine, portable] {
        let empty = engine.empty_frame(&request).expect("plan the empty table");
        assert_eq!(
            engine.schema(&request, &empty).expect("its schema"),
            Schema::default()
        );
        let rows = engine
            .working_rows(&request, &empty, 10, &|| false)
            .expect("read the empty table")
            .expect("its rows");
        let preview = engine.render_preview(&request, &rows).expect("its preview");
        assert!(preview.columns().is_empty());
        assert!(preview.rows().is_empty());
    }

    let literal = LiteralValue::Integer(7);
    for engine in [&local as &dyn PolarsEngine, portable] {
        assert_eq!(
            engine
                .literal_dtype(&request, &literal)
                .expect("resolve the ordinary cast literal question"),
            Some(Dtype::Int32),
        );
    }

    let truncated = spill.0.join("truncated.parquet");
    fs::write(&truncated, b"PAR1").expect("write a Parquet header without a footer");
    let bad_native = local
        .scan(&request, &truncated, FileFormat::Parquet)
        .expect("planning a lazy scan does not read its footer");
    let bad_remote = portable
        .scan(&request, &truncated, FileFormat::Parquet)
        .expect("the worker also plans the lazy scan");
    for (operation, native, worker) in [
        (
            "schema",
            local.schema(&request, &bad_native).map(drop),
            portable.schema(&request, &bad_remote).map(drop),
        ),
        (
            "columns",
            local.columns(&request, &bad_native).map(drop),
            portable.columns(&request, &bad_remote).map(drop),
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

    let expired = RequestContext::new(Instant::now());
    assert!(matches!(
        portable.schema(&expired, &remote),
        Err(QueryError::Engine(error)) if error.is_deadline_exceeded()
    ));
    assert_eq!(
        portable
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

fn write_documents_with_missing_owner(path: &Path) {
    let source = fs::File::open(timing_table("documents.parquet")).expect("the timing corpus");
    let mut documents = ParquetReader::new(source)
        .finish()
        .expect("the timing rows");
    // Keep the corpus order and dtypes, with one null amid the displayed owners.
    let owners = documents
        .column("owner")
        .expect("owners")
        .str()
        .expect("string owners")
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
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    assert!(ready.welcome.capabilities.contains(&Capability::Frames));

    let source = spill.0.join("documents-with-null.parquet");
    write_documents_with_missing_owner(&source);
    let local = InProcessEngine::new();
    let request = RequestContext::new(Instant::now() + Duration::from_secs(30));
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
    let cancelled = RequestContext::within(std::time::Duration::from_secs(60));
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

#[test]
fn native_worker_reads_connected_inputs_and_preserves_their_descriptions() {
    let spill = SpillRoot::new("connected-inputs");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let local = InProcessEngine::new();
    let empty = Inputs::new();
    let native_empty = local.describe_inputs(
        &RequestContext::within(std::time::Duration::from_secs(60)),
        &empty,
    );
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    agrees(
        "empty input descriptions before readiness",
        native_empty,
        worker.describe_inputs(&startup, &empty),
        Vec::new(),
    );
    let ready = worker.readiness(&startup).expect("the verified Welcome");

    let request = RequestContext::new(Instant::now() + Duration::from_secs(30));
    input_parameters(&local, &worker, &request);
    let local_cutoff = local
        .parse_parameter(&request, "Date", "2024-02-29")
        .expect("native date");
    let remote_cutoff = worker
        .parse_parameter(&request, "Date", "2024-02-29")
        .expect("remote date");
    let leap_day = Scalar::new(Dtype::Date, ScalarValue::Date(19_782)).expect("the expected date");
    assert_eq!(local_cutoff, leap_day);
    assert_eq!(remote_cutoff, leap_day);
    let mut value_only = Inputs::new();
    value_only
        .add_parameter("cutoff", remote_cutoff.clone())
        .expect("one parameter");
    let expected_cutoff = InputDescription::new(
        "cutoff",
        Origin::Parameter,
        InputKind::Value {
            dtype: "Date".into(),
            value: Some("2024-02-29".into()),
        },
    );
    agrees(
        "value-only input descriptions",
        local.describe_inputs(&request, &value_only),
        worker.describe_inputs(&request, &value_only),
        vec![expected_cutoff.clone()],
    );

    let source = spill.0.join("documents-with-null.parquet");
    write_documents_with_missing_owner(&source);
    let native_frame = local
        .scan(&request, &source, FileFormat::Parquet)
        .expect("native scan");
    let remote_frame = worker
        .scan(&request, &source, FileFormat::Parquet)
        .expect("remote scan");
    let local_owners = local
        .read_column(&request, &native_frame, "owner")
        .expect("native owners");
    let remote_owners = worker
        .read_column(&request, &remote_frame, "owner")
        .expect("remote owners");
    let local_times = local
        .read_column(&request, &native_frame, "timestamp")
        .expect("native times");
    let remote_times = worker
        .read_column(&request, &remote_frame, "timestamp")
        .expect("remote times");
    assert_eq!(local_owners.dtype(), &Dtype::String);
    assert_eq!(remote_owners.dtype(), local_owners.dtype());
    assert_eq!(
        local_times.dtype(),
        &Dtype::Datetime(TimeUnit::Microseconds, None)
    );
    assert_eq!(remote_times.dtype(), local_times.dtype());

    let expected = connected_descriptions(expected_cutoff);
    let native_inputs = connected_inputs(&native_frame, local_cutoff, local_owners, local_times);
    let remote_inputs = connected_inputs(&remote_frame, remote_cutoff, remote_owners, remote_times);
    agrees(
        "mixed inputs in name order",
        local.describe_inputs(&request, &native_inputs),
        worker.describe_inputs(&request, &remote_inputs),
        expected.clone(),
    );

    let missing = input_refusal(
        "missing column",
        local.read_column(&request, &native_frame, "absent_owner"),
        worker.read_column(&request, &remote_frame, "absent_owner"),
    );
    let message = missing.to_string();
    assert!(
        message.starts_with("reading the column: ") && message.contains("absent_owner"),
        "{message}"
    );
    assert!(!missing.is_invalid_request());

    let unreadable = spill.0.join("truncated.parquet");
    fs::write(&unreadable, b"PAR1").expect("write a Parquet header without a footer");
    let bad_local = local
        .scan(&request, &unreadable, FileFormat::Parquet)
        .expect("local lazy scan");
    let bad_remote = worker
        .scan(&request, &unreadable, FileFormat::Parquet)
        .expect("remote lazy scan");
    let invalid = input_refusal(
        "unreadable column source",
        local.read_column(&request, &bad_local, "owner"),
        worker.read_column(&request, &bad_remote, "owner"),
    );
    assert!(
        invalid.to_string().starts_with("reading the column: "),
        "{invalid}"
    );
    assert!(!invalid.is_invalid_request());

    agrees(
        "read back the same list and table references after refusals",
        local.describe_inputs(&request, &native_inputs),
        worker.describe_inputs(&request, &remote_inputs),
        expected,
    );
    assert_eq!(
        worker
            .readiness(&request)
            .expect("worker remains available")
            .epoch,
        ready.epoch
    );
    drop((remote_inputs, remote_frame, bad_remote));
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

fn input_parameters(local: &InProcessEngine, worker: &EngineClient, request: &RequestContext) {
    for (spelling, text, dtype, value) in [
        ("Int64", " -42 ", Dtype::Int64, ScalarValue::Integer(-42)),
        (
            "Float64",
            "-0.0",
            Dtype::Float64,
            ScalarValue::Float64((-0.0_f64).to_bits()),
        ),
        (
            "Boolean",
            "true",
            Dtype::Boolean,
            ScalarValue::Boolean(true),
        ),
        (
            "String",
            "  pending  ",
            Dtype::String,
            ScalarValue::String("  pending  ".into()),
        ),
    ] {
        agrees(
            spelling,
            local.parse_parameter(request, spelling, text),
            worker.parse_parameter(request, spelling, text),
            Scalar::new(dtype, value).expect("the expected scalar"),
        );
    }
    for (dtype, text, expected) in [
        ("Int64", "1.5", r#""1.5" is not an integer"#),
        ("Float64", "NaN", r#""NaN" is not a float"#),
        ("Boolean", "yes", r#""yes" is neither true nor false"#),
        ("Date", "not a date", r#""not a date" is not a date"#),
        (
            "UInt64",
            "1",
            r#""UInt64" is not a dtype a parameter may have: Int64, Float64, Boolean, String, Date"#,
        ),
    ] {
        let error = input_refusal(
            dtype,
            local.parse_parameter(request, dtype, text),
            worker.parse_parameter(request, dtype, text),
        );
        assert_eq!(error.to_string(), expected, "{dtype}");
        assert!(error.is_invalid_request(), "{dtype}");
    }
}

fn input_refusal<T: Debug>(
    probe: &str,
    local: Result<T, QueryError<InputError>>,
    worker: Result<T, QueryError<InputError>>,
) -> EngineError {
    let Err(QueryError::Rejected(InputError::Unreadable(local))) = local else {
        panic!("{probe} must be an unreadable input in process: {local:?}");
    };
    let Err(QueryError::Rejected(InputError::Unreadable(worker))) = worker else {
        panic!("{probe} must be an unreadable input over the pipe: {worker:?}");
    };
    assert_eq!(worker.to_string(), local.to_string(), "{probe}");
    assert_eq!(
        worker.is_invalid_request(),
        local.is_invalid_request(),
        "{probe}"
    );
    assert!(
        !worker.is_cancelled() && !worker.is_deadline_exceeded(),
        "{probe}"
    );
    worker
}

fn connected_inputs(
    frame: &Frame,
    cutoff: Scalar,
    owners: ConnectedColumn,
    timestamps: ConnectedColumn,
) -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame("z_table", "Documents alias", frame)
        .expect("a table alias");
    inputs
        .add_list("owners_parameter", ListOrigin::Parameter, owners.clone())
        .expect("a list alias");
    inputs.add_parameter("cutoff", cutoff).expect("a date");
    inputs
        .add_column("timestamps", "Documents", "timestamp", timestamps)
        .expect("a datetime list");
    inputs
        .add_column("owners_column", "Documents", "owner", owners)
        .expect("a string list");
    inputs
        .add_frame("a_table", "Documents", frame)
        .expect("a table");
    inputs
}

fn connected_descriptions(cutoff: InputDescription) -> Vec<InputDescription> {
    let columns = [
        ("document_id", "String"),
        ("timestamp", "Datetime(us)"),
        ("step_to", "String"),
        ("owner", "String"),
        ("row_days", "Int64"),
    ]
    .map(|(name, dtype)| ColumnDescription::new(name.into(), dtype.into()))
    .to_vec();
    let list = |dtype: &str, top: [Option<&str>; 4]| InputKind::List {
        dtype: dtype.into(),
        values: FirstValues::new(
            top.into_iter()
                .map(|value| value.map(str::to_owned))
                .collect(),
            3,
        ),
    };
    let owners = list(
        "String",
        [
            Some("Company A"),
            None,
            Some("Company B"),
            Some("Company A"),
        ],
    );
    let column = |name: &str| Origin::Column {
        node: "Documents".into(),
        column: name.into(),
    };
    vec![
        InputDescription::new(
            "a_table",
            Origin::Node("Documents".into()),
            InputKind::Table(columns.clone()),
        ),
        cutoff,
        InputDescription::new("owners_column", column("owner"), owners.clone()),
        InputDescription::new("owners_parameter", Origin::Parameter, owners),
        InputDescription::new(
            "timestamps",
            column("timestamp"),
            list(
                "Datetime(us)",
                [
                    Some("2026-03-02 13:30:00"),
                    Some("2026-03-05 07:50:00"),
                    Some("2026-03-06 10:00:00"),
                    Some("2026-03-02 09:15:00"),
                ],
            ),
        ),
        InputDescription::new(
            "z_table",
            Origin::Node("Documents alias".into()),
            InputKind::Table(columns),
        ),
    ]
}

#[test]
fn native_worker_loads_working_windows_and_stored_tables_with_exact_metadata() {
    let spill = SpillRoot::new("table-metadata");
    assert_working_window_and_stored_metadata(&spill, &spill.0);
}

#[cfg(windows)]
#[test]
#[ignore = "requires DAGEIST_TEST_UNC_ROOT to name an existing writable UNC directory"]
fn native_worker_loads_working_windows_and_stored_tables_from_unc_paths() {
    use std::path::{Component, Prefix};

    let root = PathBuf::from(
        std::env::var_os("DAGEIST_TEST_UNC_ROOT").expect("an existing writable UNC directory"),
    );
    assert!(
        root.is_absolute()
            && matches!(root.components().next(), Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))),
        "DAGEIST_TEST_UNC_ROOT must be an absolute UNC path"
    );
    let data = SpillRoot::under(&root, "unc-tables");
    let spill = SpillRoot::new("unc-spill");
    assert_working_window_and_stored_metadata(&spill, &data.0);
}

fn assert_working_window_and_stored_metadata(spill: &SpillRoot, data: &Path) {
    let worker = launch_worker(spill, dageist_catalog::compatibility_digest());
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    assert!(ready.welcome.capabilities.contains(&Capability::Tables));
    let local = InProcessEngine::new();
    let request = RequestContext::new(Instant::now() + Duration::from_secs(60));

    let parts = data.join("parts");
    fs::create_dir(&parts).expect("the table directory");
    write_key_part(
        &parts.join("part-00000.parquet"),
        &[Some(100), Some(5), Some(100)],
    );
    write_key_part(
        &parts.join("part-00001.parquet"),
        &[Some(45), Some(100), Some(5), Some(200), None],
    );
    let nulls = data.join("null-keys");
    fs::create_dir(&nulls).expect("the null-key directory");
    write_key_part(&nulls.join("part-00000.parquet"), &[None, None]);

    let native_stored = local
        .open_parquet(&request, &parts)
        .expect("native stored table");
    let remote_stored = worker
        .open_parquet(&request, &parts)
        .expect("remote stored table");
    agrees(
        "both stored parts in display order",
        local.table_metadata(&request, TableRef::Stored(&native_stored)),
        worker.table_metadata(&request, TableRef::Stored(&remote_stored)),
        key_metadata(8),
    );

    // Key 100 is first and spans both files. All matching keys exclude the null-key row.
    for (directory, keys, height) in [
        (&parts, 0, 0),
        (&parts, 1, 3),
        (&parts, 2, 5),
        (&parts, 3, 6),
        (&parts, 99, 7),
        (&nulls, 1, 0),
    ] {
        let native = local
            .load_keys(&request, directory, "document_id", keys)
            .expect("native window");
        let remote = worker
            .load_keys(&request, directory, "document_id", keys)
            .expect("remote window");
        agrees(
            &format!("window for {keys} keys in {}", directory.display()),
            local.table_metadata(&request, TableRef::WorkingWindow(&native)),
            worker.table_metadata(&request, TableRef::WorkingWindow(&remote)),
            key_metadata(height),
        );
    }

    let missing = data.join("absent-directory");
    let invalid = data.join("invalid-parquet");
    fs::create_dir(&invalid).expect("the malformed table directory");
    fs::write(invalid.join("part-00000.parquet"), b"PAR1")
        .expect("write a header without a footer");
    for directory in [&missing, &invalid] {
        let error = table_refusal(
            "unreadable stored table",
            local.open_parquet(&request, directory),
            worker.open_parquet(&request, directory),
        );
        assert!(
            error.to_string().starts_with("opening the stored table: "),
            "{error}"
        );
    }
    let error = table_refusal(
        "missing window key column",
        local.load_keys(&request, &parts, "absent_key", 1),
        worker.load_keys(&request, &parts, "absent_key", 1),
    );
    assert!(error.to_string().contains("absent_key"), "{error}");

    #[cfg(any(unix, windows))]
    non_utf8_table_path(data, &local, &worker, &request);

    assert_eq!(
        worker
            .table_metadata(&request, TableRef::Stored(&remote_stored))
            .expect("same stored table after refusals"),
        key_metadata(8)
    );
    assert_eq!(
        worker
            .readiness(&request)
            .expect("the worker is still available")
            .epoch,
        ready.epoch
    );
    drop(remote_stored);
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// The limits the engine holds a request to, one request past each.
#[test]
fn native_worker_refuses_a_request_just_past_each_limit_and_keeps_running() {
    const WORKING_WINDOW_KEYS: u32 = 50_000;
    const BLOCK_ROWS: usize = 10_000;
    const WORKING_ROWS: usize = 100_000;
    const COLUMN_VALUES: i64 = 1_000_000;
    const SAMPLE_KEYS: u32 = 1_000_000;
    const SAMPLE_FILLER_COLUMNS: u16 = 512;

    let spill = SpillRoot::new("limits");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    let local = InProcessEngine::new();
    let request = RequestContext::new(Instant::now() + Duration::from_secs(60));

    let parts = spill.0.join("parts");
    fs::create_dir(&parts).expect("the table directory");
    write_key_part(
        &parts.join("part-00000.parquet"),
        &[Some(100), Some(5), Some(100)],
    );
    let still_running = || {
        assert_eq!(
            worker
                .readiness(&request)
                .expect("the worker is still available after a refusal")
                .epoch,
            ready.epoch
        );
    };

    // A window of more keys than a window may hold is refused, though the table has few keys.
    worker_refusal(
        "a window one key past the limit",
        Limit::WorkingWindowKeys,
        worker.load_keys(&request, &parts, "document_id", WORKING_WINDOW_KEYS + 1),
    );
    still_running();
    let remote_window = worker
        .load_keys(&request, &parts, "document_id", WORKING_WINDOW_KEYS)
        .expect("a window at the limit");

    // A block of more rows than a block may hold is refused, though the table has few rows.
    let remote_stored = worker
        .open_parquet(&request, &parts)
        .expect("a stored table");
    for (role, remote) in [
        ("window", TableRef::WorkingWindow(&remote_window)),
        ("stored", TableRef::Stored(&remote_stored)),
    ] {
        worker_refusal(
            &format!("a {role} block one row past the limit"),
            Limit::BlockRows,
            worker.block(&request, remote, 0, BLOCK_ROWS + 1, &[]),
        );
        still_running();
        let at_limit = worker
            .block(&request, remote, 0, BLOCK_ROWS, &[])
            .expect("a block at the limit");
        assert_eq!(at_limit.rows(), 3, "{role}");
    }

    // More working rows than a lease may hold are refused, though the plan has few rows.
    let values = spill.0.join("values.parquet");
    let mut column = df!("value" => (1..=COLUMN_VALUES + 1).collect::<Vec<_>>())
        .expect("a column one value past the limit");
    ParquetWriter::new(fs::File::create(&values).expect("a test-owned Parquet file"))
        .finish(&mut column)
        .expect("write the column");
    let local_frame = local
        .scan(&request, &values, FileFormat::Parquet)
        .expect("a native scan");
    let remote_frame = worker
        .scan(&request, &values, FileFormat::Parquet)
        .expect("a remote scan");
    worker_refusal(
        "working rows one row past the limit",
        Limit::WorkingRows,
        worker.working_rows(&request, &remote_frame, WORKING_ROWS + 1, &|| false),
    );
    still_running();
    worker
        .working_rows(&request, &remote_frame, WORKING_ROWS, &|| false)
        .expect("working rows at the limit");

    // A column of more values than a list may hold is refused, and one at the limit is read.
    let at_limit = spill.0.join("at-limit.parquet");
    let mut column =
        df!("value" => (1..=COLUMN_VALUES).collect::<Vec<_>>()).expect("a column at the limit");
    ParquetWriter::new(fs::File::create(&at_limit).expect("a test-owned Parquet file"))
        .finish(&mut column)
        .expect("write the column");
    let remote_at_limit = worker
        .scan(&request, &at_limit, FileFormat::Parquet)
        .expect("a remote scan");
    worker
        .read_column(&request, &remote_at_limit, "value")
        .expect("a column at the limit");
    for (engine, frame) in [
        (&local as &dyn PolarsEngine, &local_frame),
        (&worker as &dyn PolarsEngine, &remote_frame),
    ] {
        let Err(QueryError::Rejected(InputError::Unreadable(error))) =
            engine.read_column(&request, frame, "value")
        else {
            panic!("a column one value past the limit must be refused");
        };
        let exceeded = error.limit().expect("a typed refusal");
        assert_eq!(exceeded.limit(), Limit::ColumnValues);
        assert!(error.to_string().contains("1000000"), "{error}");
    }
    still_running();

    // A sample of more keys or filler columns than a sample may have is refused before anything
    // is generated, so nothing is written.
    let sample = spill.0.join("sample");
    for (keys, filler_columns, limit) in [
        (SAMPLE_KEYS + 1, 0, Limit::SampleKeys),
        (1, SAMPLE_FILLER_COLUMNS + 1, Limit::SampleFillerColumns),
    ] {
        worker_refusal(
            &format!("a sample of {keys} keys and {filler_columns} filler columns"),
            limit,
            worker.generate_sample(
                &request,
                &sample,
                SampleSpec {
                    keys,
                    filler_columns,
                },
            ),
        );
        assert!(!sample.exists() && !spill.0.join("sample.partial").exists());
        still_running();
    }

    drop((remote_window, remote_stored, remote_frame, remote_at_limit));
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// The refusal a worker gives a request past `limit`: typed, and neither a failure of the
/// request nor the end of the worker.
fn worker_refusal<T: Debug>(
    probe: &str,
    limit: Limit,
    worker: Result<T, QueryError<EngineError>>,
) -> EngineError {
    let Err(QueryError::Rejected(error)) = worker else {
        panic!("{probe} must be refused as a request the worker cannot take: {worker:?}");
    };
    assert!(
        !error.is_cancelled() && !error.is_deadline_exceeded() && !error.is_engine_ended(),
        "{probe}: {error}"
    );
    let exceeded = error.limit().unwrap_or_else(|| panic!("{probe}: {error}"));
    assert_eq!(exceeded.limit(), limit, "{probe}");
    assert_eq!(exceeded.requested(), limit.maximum() + 1, "{probe}");
    error
}

fn write_key_part(path: &Path, keys: &[Option<i64>]) {
    let mut part = df!(
        "document_id" => keys,
        "label" => vec!["entry"; keys.len()],
        "amount" => vec![1.5_f64; keys.len()],
        "confirmed" => vec![true; keys.len()],
    )
    .expect("mixed-type key rows");
    ParquetWriter::new(fs::File::create(path).expect("a test-owned Parquet part"))
        .finish(&mut part)
        .expect("write the Parquet part");
}

fn key_metadata(height: usize) -> TableMetadata {
    let columns = [
        ("document_id", "i64", true),
        ("label", "str", false),
        ("amount", "f64", true),
        ("confirmed", "bool", false),
    ]
    .map(|(name, dtype, numeric)| ColumnInfo {
        name: name.into(),
        dtype: dtype.into(),
        numeric,
    })
    .to_vec();
    TableMetadata { height, columns }
}

fn table_refusal<T: Debug>(
    probe: &str,
    local: Result<T, QueryError<EngineError>>,
    worker: Result<T, QueryError<EngineError>>,
) -> EngineError {
    let Err(QueryError::Rejected(local)) = local else {
        panic!("{probe} must reject in process: {local:?}");
    };
    let Err(QueryError::Rejected(worker)) = worker else {
        panic!("{probe} must reject over the pipe: {worker:?}");
    };
    assert_eq!(worker.to_string(), local.to_string(), "{probe}");
    assert_eq!(
        worker.is_invalid_request(),
        local.is_invalid_request(),
        "{probe}"
    );
    assert!(
        !worker.is_cancelled() && !worker.is_deadline_exceeded(),
        "{probe}"
    );
    worker
}

#[cfg(any(unix, windows))]
fn non_utf8_table_path(
    root: &Path,
    local: &InProcessEngine,
    worker: &EngineClient,
    request: &RequestContext,
) {
    use dageist_engine_contract::wire::{NativePath, WireOperation};

    // Polars validates the path string before filesystem lookup. The local filesystem need not
    // permit the native units, but on Windows try the path with actual Parquet data too.
    #[cfg(unix)]
    let (directory, native_path) = {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let directory = root.join(OsStr::from_bytes(b"keys-\xff"));
        let native_path = NativePath::Unix(directory.as_os_str().as_bytes().to_vec());
        (directory, native_path)
    };
    #[cfg(windows)]
    let (directory, native_path) = {
        use std::ffi::OsString;
        use std::io::ErrorKind;
        use std::os::windows::ffi::{OsStrExt, OsStringExt};

        const ERROR_INVALID_NAME: i32 = 123;
        const ERROR_NO_UNICODE_TRANSLATION: i32 = 1113;
        let name: Vec<u16> = "keys-".encode_utf16().chain([0xd800]).collect();
        let directory = root.join(OsString::from_wide(&name));
        match fs::create_dir(&directory) {
            Ok(()) => write_key_part(&directory.join("part-00000.parquet"), &[Some(1)]),
            // Different filesystems can refuse names with unpaired UTF-16 units.
            Err(error)
                if error.kind() == ErrorKind::InvalidInput
                    || matches!(
                        error.raw_os_error(),
                        Some(ERROR_INVALID_NAME | ERROR_NO_UNICODE_TRANSLATION)
                    ) => {}
            Err(error) => panic!("create the table path with an unpaired UTF-16 unit: {error}"),
        }
        let native_path = NativePath::Windows(directory.as_os_str().encode_wide().collect());
        (directory, native_path)
    };
    let operation = WireOperation::OpenParquet {
        directory: NativePath::from_path(&directory).expect("capture the original path units"),
    };
    let encoded = serde_json::to_vec(&operation).expect("encode the table request");
    let WireOperation::OpenParquet { directory: decoded } =
        serde_json::from_slice(&encoded).expect("decode the table request")
    else {
        panic!("expected an OpenParquet request");
    };
    assert_eq!(decoded, native_path);
    assert_eq!(
        decoded.into_path().expect("construct the native path"),
        directory
    );

    let open = table_refusal(
        "non-UTF-8 stored table path",
        local.open_parquet(request, &directory),
        worker.open_parquet(request, &directory),
    );
    let window = table_refusal(
        "non-UTF-8 key window path",
        local.load_keys(request, &directory, "document_id", 1),
        worker.load_keys(request, &directory, "document_id", 1),
    );
    for (error, context) in [
        (open, "opening the stored table"),
        (window, "scanning the table"),
    ] {
        assert_eq!(
            error.to_string(),
            format!("{context}: encountered non UTF-8 path characters")
        );
        assert!(!error.is_invalid_request());
    }
}

#[test]
fn native_worker_streams_exact_working_window_and_stored_arrow_blocks() {
    let spill = SpillRoot::new("arrow-blocks");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    assert!(ready.welcome.capabilities.contains(&Capability::Tables));

    let directory = spill.0.join("small");
    fs::create_dir(&directory).expect("the multipart table directory");
    write_key_part(
        &directory.join("part-00000.parquet"),
        &[Some(100), Some(5), Some(100)],
    );
    write_key_part(
        &directory.join("part-00001.parquet"),
        &[Some(45), Some(100), Some(5), Some(200), None],
    );

    let local = InProcessEngine::new();
    let request = RequestContext::new(Instant::now() + Duration::from_secs(60));
    let local_window = local
        .load_keys(&request, &directory, "document_id", 2)
        .expect("native window");
    let remote_window = worker
        .load_keys(&request, &directory, "document_id", 2)
        .expect("remote window");
    let local_stored = local
        .open_parquet(&request, &directory)
        .expect("native stored table");
    let remote_stored = worker
        .open_parquet(&request, &directory)
        .expect("remote stored table");

    let all = ["document_id", "label", "amount", "confirmed"];
    let reordered = ["confirmed", "document_id"];
    let projection = reordered.map(str::to_owned);
    for (role, native, remote, height) in [
        (
            "window",
            TableRef::WorkingWindow(&local_window),
            TableRef::WorkingWindow(&remote_window),
            5,
        ),
        (
            "stored",
            TableRef::Stored(&local_stored),
            TableRef::Stored(&remote_stored),
            8,
        ),
    ] {
        for (offset, length, columns, rows, names) in [
            (0, 2, &[][..], 2, &all[..]),
            (1, 2, &projection[..], 2, &reordered[..]),
            (height - 1, 4, &projection[..], 1, &reordered[..]),
            (height, 2, &[][..], 0, &all[..]),
            (height + 1, 2, &[][..], 0, &all[..]),
            (0, 0, &projection[..], 0, &reordered[..]),
        ] {
            let in_process = local
                .block(&request, native, offset, length, columns)
                .expect("native block");
            let from_worker = worker
                .block(&request, remote, offset, length, columns)
                .expect("worker block");
            assert_arrow_block(
                &format!("{role} at {offset}, length {length}"),
                &in_process,
                &from_worker,
                rows,
                names,
            );
        }

        for (columns, reason) in [
            (
                vec!["absent".into()],
                "selecting block columns: there is no column named absent",
            ),
            (
                vec!["label".into(), "label".into()],
                "selecting block columns: the column label is asked for more than once",
            ),
        ] {
            let error = table_refusal(
                role,
                local.block(&request, native, 0, 1, &columns),
                worker.block(&request, remote, 0, 1, &columns),
            );
            assert!(error.is_invalid_request());
            assert_eq!(error.to_string(), reason);
        }
        let in_process = local
            .block(&request, native, 0, 1, &projection)
            .expect("native block after refusals");
        let from_worker = worker
            .block(&request, remote, 0, 1, &projection)
            .expect("same worker table after refusals");
        assert_arrow_block(role, &in_process, &from_worker, 1, &reordered);
    }

    let large = spill.0.join("large");
    fs::create_dir(&large).expect("the multi-chunk table directory");
    assert_multichunk_arrow_block(&large, &local, &worker, &request);
    assert_eq!(
        worker
            .readiness(&request)
            .expect("the worker is still available")
            .epoch,
        ready.epoch
    );
    drop((remote_window, remote_stored));
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_preserves_stored_wildcard_projection() {
    let spill = SpillRoot::new("stored-wildcard");
    let mut part = df!("*" => [1_i64, 2], "label" => ["first", "second"])
        .expect("a table with a literal star column");
    let file = fs::File::create(spill.0.join("part-00000.parquet")).expect("a test-owned part");
    ParquetWriter::new(file)
        .finish(&mut part)
        .expect("write the Parquet part");

    let local = InProcessEngine::new();
    let request = RequestContext::new(Instant::now() + Duration::from_secs(30));
    let stored = local
        .open_parquet(&request, &spill.0)
        .expect("a native stored table");
    let projection = ["*".to_owned()];
    let native = local
        .block(&request, TableRef::Stored(&stored), 0, 2, &projection)
        .expect("the literal star name passes validation and Polars expands the projection");
    assert_eq!((native.rows(), native.columns()), (2, 2));

    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    let remote = worker
        .open_parquet(&request, &spill.0)
        .expect("a remote stored table");
    let streamed = worker
        .block(&request, TableRef::Stored(&remote), 0, 2, &projection)
        .expect("the worker returns the expanded wildcard projection");
    assert_arrow_block("stored wildcard", &native, &streamed, 2, &["*", "label"]);
    assert_eq!(
        worker
            .readiness(&request)
            .expect("the worker is still available")
            .epoch,
        ready.epoch
    );
    drop(remote);
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

fn assert_arrow_block(label: &str, native: &Block, worker: &Block, rows: usize, columns: &[&str]) {
    assert_eq!(
        (native.rows(), native.columns()),
        (rows, columns.len()),
        "{label}"
    );
    assert_eq!(
        (worker.rows(), worker.columns()),
        (rows, columns.len()),
        "{label}"
    );
    assert!(
        worker.ipc() == native.ipc(),
        "{label}: Arrow IPC bytes differ"
    );
    let decoded = IpcStreamReader::new(Cursor::new(worker.ipc()))
        .finish()
        .expect("a complete Arrow stream");
    assert_eq!(decoded.height(), rows, "{label}");
    let names: Vec<_> = decoded
        .get_column_names()
        .into_iter()
        .map(|name| name.as_str())
        .collect();
    assert_eq!(names, columns, "{label}");
}

fn assert_multichunk_arrow_block(
    directory: &Path,
    local: &InProcessEngine,
    worker: &EngineClient,
    request: &RequestContext,
) {
    const ROWS: usize = 10_000;
    let suffix = "arrow-block-".repeat(15);
    let values: Vec<_> = (0..ROWS)
        .map(|index| format!("{index:05}:{suffix}"))
        .collect();
    let mut part = df!("document_id" => vec![1_i64; ROWS], "payload" => values)
        .expect("rows with a distinct string value per row");
    let path = directory.join("part-00000.parquet");
    ParquetWriter::new(fs::File::create(path).expect("a test-owned Parquet file"))
        .finish(&mut part)
        .expect("write the multi-chunk fixture");

    let stored = local
        .open_parquet(request, directory)
        .expect("the native table");
    let remote = worker
        .open_parquet(request, directory)
        .expect("the remote table");
    let projection = ["payload".to_owned()];
    let native = local
        .block(request, TableRef::Stored(&stored), 0, ROWS, &projection)
        .expect("the full native projection");
    assert!(
        native.ipc().len() > FrameKind::BinaryChunk.payload_limit(),
        "the native Arrow block needs more than one binary chunk"
    );
    let from_worker = worker
        .block(request, TableRef::Stored(&remote), 0, ROWS, &projection)
        .expect("the full remote Arrow stream");
    assert_arrow_block(
        "multi-chunk stored block",
        &native,
        &from_worker,
        ROWS,
        &["payload"],
    );
}

#[test]
fn native_worker_sample_generation_matches_replacement_and_empty_native_output() {
    let spill = SpillRoot::new("sample-generation");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let local = InProcessEngine::new();
    let native = spill.0.join("native");
    let remote = spill.0.join("remote");
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker.readiness(&startup).expect("a verified Welcome");
    assert!(ready.welcome.capabilities.contains(&Capability::Tables));

    let request = RequestContext::new(Instant::now() + Duration::from_secs(60));
    let full = SampleSpec {
        keys: 12,
        filler_columns: 3,
    };
    let full = assert_generated_sample(&local, &worker, &request, &native, &remote, full);
    let smaller = SampleSpec {
        keys: 3,
        filler_columns: 1,
    };
    let smaller = assert_generated_sample(&local, &worker, &request, &native, &remote, smaller);
    assert!(smaller.height < full.height);
    assert!(smaller.columns.len() < full.columns.len());

    let empty = SampleSpec {
        keys: 0,
        filler_columns: 0,
    };
    agrees(
        "zero-key generation",
        local.generate_sample(&request, &native, empty),
        worker.generate_sample(&request, &remote, empty),
        Vec::new(),
    );
    for directory in [&native, &remote] {
        assert!(!documents_generated(directory));
        assert!(
            generated_names(directory).is_empty(),
            "zero keys leave an empty directory"
        );
    }
    assert_eq!(
        worker
            .readiness(&request)
            .expect("worker remains available")
            .epoch,
        ready.epoch
    );
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

fn assert_generated_sample(
    local: &InProcessEngine,
    worker: &EngineClient,
    request: &RequestContext,
    native: &Path,
    remote: &Path,
    spec: SampleSpec,
) -> TableMetadata {
    let native_paths = local
        .generate_sample(request, native, spec)
        .expect("generate in process");
    let remote_paths = worker
        .generate_sample(request, remote, spec)
        .expect("generate in the worker");
    let expected_files = [PathBuf::from("documents-0000.parquet")];
    for (root, paths) in [(native, &native_paths), (remote, &remote_paths)] {
        let relative: Vec<_> = paths
            .iter()
            .map(|path| {
                path.strip_prefix(root)
                    .expect("a path under this destination")
                    .to_path_buf()
            })
            .collect();
        assert_eq!(relative, expected_files);
        assert_eq!(generated_names(root), expected_files);
        assert!(documents_generated(root));
    }

    let native_data =
        ParquetReader::new(fs::File::open(&native_paths[0]).expect("native sample data"))
            .finish()
            .expect("read native Parquet");
    let worker_data =
        ParquetReader::new(fs::File::open(&remote_paths[0]).expect("worker sample data"))
            .finish()
            .expect("read worker Parquet");
    assert!(
        worker_data.equals_missing(&native_data),
        "generated rows differ"
    );

    let native_table = local
        .open_parquet(request, native)
        .expect("open the native sample");
    let remote_table = worker
        .open_parquet(request, remote)
        .expect("open the worker sample");
    let metadata = local
        .table_metadata(request, TableRef::Stored(&native_table))
        .expect("native sample metadata");
    assert_eq!(
        worker
            .table_metadata(request, TableRef::Stored(&remote_table))
            .expect("remote sample metadata"),
        metadata
    );
    assert_eq!(metadata.height, native_data.height());
    assert_eq!(
        metadata.columns.len(),
        DOCUMENT_COLUMNS.len() + usize::from(spec.filler_columns)
    );
    let mut names = metadata.columns.iter().map(|column| column.name.as_str());
    assert!(
        names
            .by_ref()
            .take(DOCUMENT_COLUMNS.len())
            .eq(DOCUMENT_COLUMNS)
    );
    let filler_names: Vec<_> = (1..=spec.filler_columns)
        .map(|index| format!("measure_{index:03}"))
        .collect();
    assert!(names.eq(filler_names.iter().map(String::as_str)));
    metadata
}

fn generated_names(directory: &Path) -> Vec<PathBuf> {
    let mut names: Vec<_> = fs::read_dir(directory)
        .expect("the generated directory")
        .map(|entry| PathBuf::from(entry.expect("a generated entry").file_name()))
        .collect();
    names.sort();
    names
}

#[test]
fn native_worker_generation_respects_a_held_destination_lock() {
    use std::error::Error;
    use std::sync::Arc;

    use dageist_engine_client::WorkerFailure;

    let spill = SpillRoot::new("sample-lock");
    let destination = spill.0.join("shared");
    let stage = spill.0.join("shared.partial");
    let neighbor = spill.0.join("neighbor.partial");
    let local = InProcessEngine::new();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let original = SampleSpec {
        keys: 8,
        filler_columns: 2,
    };
    let paths = local
        .generate_sample(&request, &destination, original)
        .expect("a published native sample");
    let published = &paths[0];
    let prior = fs::read(published).expect("the published bytes");
    let prior_names = generated_names(&destination);
    assert!(documents_generated(&destination));
    fs::create_dir(&stage).expect("an interrupted generation's staging directory");
    let staged = stage.join("unready");
    fs::write(&staged, b"unready sample").expect("the abandoned staged bytes");
    fs::create_dir(&neighbor).expect("an unrelated staging directory");
    let unrelated = neighbor.join("keep");
    fs::write(&unrelated, b"another destination").expect("the unrelated bytes");
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(spill.0.join("shared.lock"))
        .expect("the same lockfile used by the native generator");
    lock.try_lock()
        .expect("hold the generation lock independently of the worker");

    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let startup = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let ready = worker
        .readiness(&startup)
        .expect("a ready worker before contention");
    let replacement = SampleSpec {
        keys: 2,
        filler_columns: 1,
    };
    let cancelled = RequestContext::within(std::time::Duration::from_secs(60));
    cancelled.cancel();
    assert!(matches!(
        worker.generate_sample(&cancelled, &destination, replacement),
        Err(QueryError::Engine(error)) if error.is_cancelled() && !error.is_deadline_exceeded()
    ));
    assert_eq!(
        worker
            .readiness(&request)
            .expect("an unsent cancellation preserves readiness")
            .epoch,
        ready.epoch
    );
    let expiry = RequestContext::new(Instant::now() + Duration::from_secs(2));
    assert!(matches!(
        worker.generate_sample(&expiry, &destination, replacement),
        Err(QueryError::Engine(error)) if error.is_deadline_exceeded() && !error.is_cancelled()
    ));

    let restart = RequestContext::new(Instant::now() + Duration::from_secs(10));
    // The deadline may return to the caller before the supervisor settles the retired epoch.
    let recovered = loop {
        match worker.readiness(&restart) {
            Ok(ready) => break ready,
            Err(error) => {
                let retired = error
                    .source()
                    .and_then(|cause| {
                        cause
                            .downcast_ref::<WorkerFailure>()
                            .or_else(|| cause.downcast_ref::<Arc<WorkerFailure>>().map(Arc::as_ref))
                    })
                    .is_some_and(|cause| {
                        matches!(cause.underlying(), WorkerFailure::GenerationRetired)
                    });
                assert!(retired, "restarting the native worker: {error}");
            }
        }
    };
    assert_ne!(
        recovered.epoch, ready.epoch,
        "the blocked request was dispatched"
    );
    assert_eq!(generated_names(&destination), prior_names);
    assert_eq!(
        fs::read(published).expect("the old ready file is present"),
        prior
    );
    assert_eq!(generated_names(&stage), [PathBuf::from("unready")]);
    assert_eq!(
        fs::read(&staged).expect("the old stage was untouched"),
        b"unready sample"
    );
    assert_eq!(
        fs::read(&unrelated).expect("the neighbor was untouched"),
        b"another destination"
    );

    drop(lock);
    let written = worker
        .generate_sample(&request, &destination, replacement)
        .expect("generation now acquires the lock");
    assert_eq!(&written, &paths);
    assert!(documents_generated(&destination));
    assert!(
        !stage.exists(),
        "the next writer recovered its own abandoned stage"
    );
    assert_ne!(
        fs::read(published).expect("the replacement was published"),
        prior
    );
    assert_eq!(
        fs::read(&unrelated).expect("the neighbor stays untouched"),
        b"another destination"
    );
    assert_eq!(
        worker
            .readiness(&request)
            .expect("the replacement remains available")
            .epoch,
        recovered.epoch
    );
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
        let target =
            DocumentDtype::new(dtype.clone(), TimeZonePolicy::Validate).expect("an authored dtype");
        agrees(
            "cast literal",
            local.cast_literal(request, &literal, &target),
            worker.cast_literal(request, &literal, &target),
            Scalar::new(dtype, value).expect("the expected scalar"),
        );
    }
    let target =
        DocumentDtype::new(Dtype::Int8, TimeZonePolicy::Validate).expect("an authored dtype");
    let too_wide = LiteralValue::Integer(128);
    agrees_on_refusal(
        "narrow integer cast",
        local.cast_literal(request, &too_wide, &target),
        worker.cast_literal(request, &too_wide, &target),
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
    let string = String::from_utf8(bytes).expect("the stream fixture is ASCII");
    // Both wire string values carry the full string in JSON. The ASCII contents alone exceed
    // the ordinary control-frame limit, even before adding the request or reply fields.
    let control_limit = FrameKind::Control.payload_limit();
    assert!(string.len() > control_limit);

    let literal = LiteralValue::String(string);
    let target = DocumentDtype::new(Dtype::String, TimeZonePolicy::Validate)
        .expect("an authored string dtype");
    let expected = local
        .cast_literal(request, &literal, &target)
        .expect("Polars casts the large string in process");
    let streamed = worker
        .cast_literal(request, &literal, &target)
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
        local.parse_date(request, leap_day),
        worker.parse_date(request, leap_day),
        "2024-02-29".to_owned(),
    );
    agrees_on_refusal(
        "invalid date",
        local.parse_date(request, "not a date"),
        worker.parse_date(request, "not a date"),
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
    agrees(
        "valid json path",
        local.check_json_path(request, "$.a[0]"),
        worker.check_json_path(request, "$.a[0]"),
        (),
    );
    let path = agrees_on_refusal(
        "invalid json path",
        local.check_json_path(request, "$."),
        worker.check_json_path(request, "$."),
    );
    assert!(!path.reason().is_empty(), "{path}");
}

fn durations_and_ranges(
    local: &dyn PolarsQuestions,
    worker: &dyn PolarsQuestions,
    request: &RequestContext,
) {
    let utc = TemporalDtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned()));
    let interval = "2d12h";
    agrees(
        "truncate UTC by days and hours",
        local.check_duration(request, interval, DurationUse::Truncate, &utc),
        worker.check_duration(request, interval, DurationUse::Truncate, &utc),
        (),
    );
    let day = TemporalDtype::Date;
    let error = agrees_on_refusal(
        "truncate a date by days and hours",
        local.check_duration(request, interval, DurationUse::Truncate, &day),
        worker.check_duration(request, interval, DurationUse::Truncate, &day),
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
    let request = RequestContext::new(Instant::now());
    assert!(matches!(
        questions.parse_date(&request, "not a date"),
        Err(QueryError::Engine(error)) if error.is_deadline_exceeded() && !error.is_cancelled()
    ));
    request.cancel();
    assert!(matches!(
        questions.parse_date(&request, "not a date"),
        Err(QueryError::Engine(error)) if error.is_cancelled() && !error.is_deadline_exceeded()
    ));
}

#[test]
fn native_worker_collects_while_public_sample_generation_is_held() {
    use std::sync::mpsc::{self, TryRecvError};
    use std::thread;

    let root = SpillRoot::new("sample-rows-overlap");
    let spill = SpillRoot(root.0.join("worker-spill"));
    let destination = root.0.join("generated");
    let partial = root.0.join("generated.partial");
    let source = timing_table("documents.parquet");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    assert!(!spill.0.try_exists().expect("inspect the worker spill path"));

    thread::scope(|scope| {
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(root.0.join("generated.lock"))
            .expect("create the sample generator's lock file");
        lock.try_lock().expect("hold the destination lock");

        let (generation, generated) = mpsc::sync_channel(1);
        let worker = &worker;
        let destination = &destination;
        scope.spawn(move || {
            let request = RequestContext::new(Instant::now() + Duration::from_secs(30));
            let result = worker.generate_sample(
                &request,
                destination,
                SampleSpec {
                    keys: 2,
                    filler_columns: 0,
                },
            );
            let _ = generation.send(result);
        });
        let assert_sample_pending = || {
            let observed = generated.try_recv();
            assert!(
                matches!(observed, Err(TryRecvError::Empty)),
                "sample generation returned while its destination was locked: {observed:?}"
            );
        };

        // Only the sample call can send the supervisor into worker startup here.
        let startup = Instant::now() + Duration::from_secs(6);
        while !spill.0.try_exists().expect("inspect the worker spill path") {
            assert_sample_pending();
            assert!(Instant::now() < startup, "sample did not start the worker");
            thread::sleep(Duration::from_millis(5));
        }
        assert_sample_pending();

        let collect = RequestContext::new(Instant::now() + Duration::from_secs(8));
        let frame = worker
            .scan(&collect, &source, FileFormat::Parquet)
            .expect("a later native scan while generation stays held");
        let ready = worker
            .readiness(&collect)
            .expect("a verified worker while generation stays held");
        let rows = worker
            .working_rows(&collect, &frame, 2, &|| false)
            .expect("a later native collection while generation stays held")
            .expect("a completed native Parquet window");
        assert!(
            rows.estimated_bytes() > 0,
            "the collected window has buffers"
        );
        let preview = worker
            .render_preview(&collect, &rows)
            .expect("render the collected window on its owning worker");
        assert_eq!(preview.rows().len(), 2);
        assert_eq!(
            worker
                .readiness(&collect)
                .expect("the collecting worker")
                .epoch,
            ready.epoch
        );
        assert_sample_pending();
        assert!(!destination.try_exists().expect("inspect the sample output"));
        assert!(!partial.try_exists().expect("inspect the sample stage"));

        drop(lock);
        let paths = generated
            .recv_timeout(Duration::from_secs(10))
            .expect("sample generation finishes after lock release")
            .expect("the native sample was published");
        assert_eq!(paths, [destination.join("documents-0000.parquet")]);
        assert!(documents_generated(destination));
        assert!(!partial.try_exists().expect("inspect the sample stage"));
        let check = RequestContext::new(Instant::now() + Duration::from_secs(5));
        assert_eq!(
            worker
                .readiness(&check)
                .expect("the generating worker")
                .epoch,
            ready.epoch
        );
    });
    worker.shutdown().expect("reap the native worker");
}

// Append to crates/dageist-polars/tests/worker_questions.rs at stock Documents
// activation. Both endpoints use the same Engine::execute_document signature.

#[test]
fn native_worker_matches_document_modes_and_zero_row_observations() {
    use std::cell::Cell;
    use std::thread::{self, ThreadId};

    use dageist_engine_contract::wire::WireNativeStep;
    use dageist_engine_contract::{
        AllowedStep, Call, Change, ColumnChange, DocumentExecution, DocumentGate, DocumentMode,
        Expression, Field, NamedArgument, NativeOutcome, Preview, Resolution, Root, Schema,
        Segment, StepDecision, StepId, StepRows, Value, WalkTurn,
    };

    struct Gate<'doc> {
        ids: &'doc [StepId],
        calls: &'doc [Call],
        schemas: &'doc [Schema; 3],
        lookup: &'doc Schema,
        request: &'doc RequestContext,
        caller: ThreadId,
        stop_after_turn: Option<&'doc Cell<bool>>,
        visited: Vec<StepId>,
    }

    impl<'doc> DocumentGate<'doc> for Gate<'doc> {
        fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
            let index = self.visited.len();
            assert_eq!((turn.index, turn.ordinal), (index, index));
            assert_eq!(turn.id, &self.ids[index]);
            assert_eq!(turn.schema, &self.schemas[index]);
            let questions = turn.questions;
            assert_eq!(thread::current().id(), self.caller);
            assert!(std::ptr::eq(questions.request, self.request));
            if index == 0 {
                let zero = LiteralValue::Integer(0);
                assert_eq!(
                    questions
                        .engine
                        .literal_dtype(questions.request, &zero)
                        .unwrap(),
                    Some(Dtype::Int32)
                );
                assert_eq!(
                    questions
                        .engine
                        .cast_literal(
                            questions.request,
                            &zero,
                            &DocumentDtype::new(Dtype::Int64, TimeZonePolicy::Validate).unwrap(),
                        )
                        .unwrap(),
                    Scalar::new(Dtype::Int64, ScalarValue::Integer(0)).unwrap()
                );
            } else {
                assert_eq!(
                    turn.input_facts.table_schema("lookup")?.as_ref(),
                    Some(self.lookup)
                );
            }
            self.visited.push(turn.id.clone());
            if let Some(stop) = self.stop_after_turn {
                stop.set(true);
            }
            Ok(StepDecision::Allow(AllowedStep {
                index,
                id: &self.ids[index],
                ordinal: index,
                call: &self.calls[index],
                methods: &[],
                unjudged: false,
            }))
        }
    }

    fn schema<const N: usize>(fields: [(&str, Dtype); N]) -> Schema {
        Schema::try_from_columns(
            fields
                .into_iter()
                .map(|(name, dtype)| Field::new(name, dtype))
                .collect(),
        )
        .unwrap()
    }

    fn col(name: &str, methods: Vec<Call>) -> Value {
        Value::Expression(Expression::from_parts(
            Root::Call(Call::from_parts(
                "polars.col",
                vec![NamedArgument::new(
                    "name",
                    Value::Columns(vec![name.to_owned()]),
                )],
            )),
            methods,
        ))
    }

    fn report(
        execution: DocumentExecution,
        ids: &[StepId],
        schemas: &[Schema; 3],
        count: Option<usize>,
    ) -> (Frame, Vec<WireNativeStep>) {
        let DocumentExecution::Report {
            source,
            steps,
            output: Some(output),
        } = execution
        else {
            panic!("the accepted document must return a report with a frame");
        };
        assert_eq!(source, schemas[0]);
        assert_eq!(steps.len(), 2);
        for (index, step) in steps.iter().enumerate() {
            assert_eq!((step.index, &step.id), (index, &ids[index]));
            let NativeOutcome::Valid { schema, changes } = &step.outcome else {
                panic!("{} must plan successfully", step.id.as_str());
            };
            assert_eq!(schema, &schemas[index + 1]);
            let (name, nonempty) = if index == 0 {
                ("filled", [Some("10"), Some("0"), Some("300")])
            } else {
                ("label", [Some("go"), None, Some("stop")])
            };
            assert_eq!(
                changes,
                &[ColumnChange::new(name.to_owned(), Change::Added)]
            );
            match (count, &step.rows) {
                (None, StepRows::NotCounted) => {}
                (Some(count), StepRows::Counted(rows)) => {
                    assert_eq!((rows.received(), rows.kept()), (count, count));
                    let [first] = rows.first() else {
                        panic!("one changed-column observation");
                    };
                    assert_eq!(first.name(), name);
                    let shown: Vec<_> = first
                        .values()
                        .shown()
                        .iter()
                        .map(Option::as_deref)
                        .collect();
                    assert_eq!(shown.as_slice(), &nonempty[..count]);
                    assert_eq!(first.values().more(), 0);
                }
                other => panic!("unexpected row observation: {other:?}"),
            }
        }
        let trace = steps[0]
            .expressions
            .iter()
            .find(|expression| {
                expression.location().path()
                    == [
                        Segment::Parameter("named_exprs".to_owned()),
                        Segment::Value(0),
                    ]
            })
            .expect("the filled expression's exact location");
        assert!(matches!(trace.root(), Resolution::Dtype(Dtype::Int64)));
        assert!(matches!(trace.methods(), [Resolution::Dtype(Dtype::Int64)]));
        let observations = steps
            .iter()
            .map(|step| WireNativeStep::from_model(step).unwrap())
            .collect();
        (output, observations)
    }

    fn cells(preview: &Preview) -> Vec<Vec<Option<&str>>> {
        preview
            .rows()
            .iter()
            .map(|row| row.iter().map(Option::as_deref).collect())
            .collect()
    }

    let root = SpillRoot::new("real-document-modes");
    let source_path = root.0.join("document-source.parquet");
    let empty_path = root.0.join("document-empty.parquet");
    let lookup_path = root.0.join("document-lookup.parquet");
    let unused_path = root.0.join("unused-absent.parquet");
    let source = df!("key" => [1_i64, 2, 3], "value" => [Some(10_i64), None, Some(300)]).unwrap();
    let empty = source.clear();
    let lookup = df!("key" => [1_i64, 3], "label" => ["go", "stop"]).unwrap();
    for (path, mut rows) in [
        (&source_path, source),
        (&empty_path, empty),
        (&lookup_path, lookup),
    ] {
        ParquetWriter::new(fs::File::create(path).unwrap())
            .finish(&mut rows)
            .unwrap();
    }

    let ids = [StepId::new("fill").unwrap(), StepId::new("lookup").unwrap()];
    let calls = [
        Call::from_parts(
            "LazyFrame.with_columns",
            vec![NamedArgument::new(
                "named_exprs",
                Value::Pairs(vec![(
                    Value::Columns(vec!["filled".to_owned()]),
                    col(
                        "value",
                        vec![Call::from_parts(
                            "Expr.fill_null",
                            vec![NamedArgument::new(
                                "value",
                                Value::Expression(Expression::from_parts(
                                    Root::Call(Call::from_parts(
                                        "polars.lit",
                                        vec![NamedArgument::new("value", Value::Integer(0))],
                                    )),
                                    vec![],
                                )),
                            )],
                        )],
                    ),
                )]),
            )],
        ),
        Call::from_parts(
            "LazyFrame.join",
            vec![
                NamedArgument::new("other", Value::Table("lookup".to_owned())),
                NamedArgument::new("on", Value::List(vec![col("key", Vec::new())])),
                NamedArgument::new("how", Value::Choice("left".to_owned())),
                NamedArgument::new("maintain_order", Value::Choice("left".to_owned())),
                NamedArgument::new("coalesce", Value::Boolean(Some(true))),
            ],
        ),
    ];
    let schemas = [
        schema([("key", Dtype::Int64), ("value", Dtype::Int64)]),
        schema([
            ("key", Dtype::Int64),
            ("value", Dtype::Int64),
            ("filled", Dtype::Int64),
        ]),
        schema([
            ("key", Dtype::Int64),
            ("value", Dtype::Int64),
            ("filled", Dtype::Int64),
            ("label", Dtype::String),
        ]),
    ];
    let lookup_schema = schema([("key", Dtype::Int64), ("label", Dtype::String)]);
    let full_cells = [
        vec![Some("1"), Some("10"), Some("10"), Some("go")],
        vec![Some("2"), None, Some("0"), None],
        vec![Some("3"), Some("300"), Some("300"), Some("stop")],
    ];
    let prefix_cells = [
        vec![Some("1"), Some("10"), Some("10")],
        vec![Some("2"), None, Some("0")],
    ];

    // InProcessEngine uses Engine; EngineClient exposes the same operations directly.
    macro_rules! observe {
        ($engine:ident) => {{
            let request = RequestContext::new(Instant::now() + Duration::from_secs(30));
            let scan = |path: &Path| $engine.scan(&request, path, FileFormat::Parquet).unwrap();
            let materialize = |frame: &Frame| {
                $engine
                    .working_rows(&request, frame, 8, &|| false)
                    .unwrap()
                    .unwrap()
            };
            let source = scan(&source_path);
            let empty = scan(&empty_path);
            let unused = scan(&unused_path);
            assert_eq!($engine.schema(&request, &empty).unwrap(), schemas[0]);
            assert!(matches!(
                $engine.schema(&request, &unused),
                Err(QueryError::Rejected(_))
            ));
            let mut inputs = Inputs::new();
            inputs
                .add_frame("lookup", "Lookup", &scan(&lookup_path))
                .unwrap();
            inputs.add_frame("unused", "Unused", &unused).unwrap();
            let stop = Cell::new(false);
            let make_gate = || Gate {
                ids: &ids,
                calls: &calls,
                schemas: &schemas,
                lookup: &lookup_schema,
                request: &request,
                caller: thread::current().id(),
                stop_after_turn: None,
                visited: Vec::new(),
            };
            let execute = |mode: DocumentMode<'_>, steps: usize| {
                let mut gate = make_gate();
                let result = $engine
                    .execute_document(&request, &inputs, mode, &ids[..steps], &mut gate)
                    .unwrap()
                    .unwrap();
                assert_eq!(gate.visited.as_slice(), &ids[..steps]);
                result
            };
            let mut observations = Vec::new();
            let mut previews = Vec::new();
            let working = materialize(&source);
            let empty = materialize(&empty);
            assert!(
                $engine
                    .render_preview(&request, &empty)
                    .unwrap()
                    .rows()
                    .is_empty()
            );
            for (mode, count) in [
                (
                    DocumentMode::SchemaResolution {
                        source: &source,
                        stop: &|| false,
                    },
                    None,
                ),
                (DocumentMode::Counted(&working), Some(3)),
                (DocumentMode::Counted(&empty), Some(0)),
            ] {
                let (output, steps) = report(execute(mode, 2), &ids, &schemas, count);
                assert_eq!($engine.schema(&request, &output).unwrap(), schemas[2]);
                let rendered = $engine
                    .render_preview(&request, &materialize(&output))
                    .unwrap();
                let expected = if count == Some(0) {
                    &[][..]
                } else {
                    &full_cells[..]
                };
                assert_eq!(cells(&rendered).as_slice(), expected);
                observations.push(steps);
                previews.push(rendered);
            }
            let DocumentExecution::Preview {
                rows: Some(rows),
                refusal: None,
            } = execute(
                DocumentMode::Preview {
                    source: &working,
                    limit: 2,
                },
                1,
            )
            else {
                panic!("the selected prefix must return preview rows");
            };
            let preview = $engine.render_preview(&request, &rows).unwrap();
            assert_eq!(cells(&preview).as_slice(), &prefix_cells);
            assert_eq!(
                preview
                    .columns()
                    .iter()
                    .map(ColumnDescription::name)
                    .collect::<Vec<_>>(),
                ["key", "value", "filled"]
            );
            previews.push(preview);

            let mut stopping_gate = make_gate();
            stopping_gate.stop_after_turn = Some(&stop);
            assert!(
                $engine
                    .execute_document(
                        &request,
                        &inputs,
                        DocumentMode::SchemaResolution {
                            source: &source,
                            stop: &|| stop.get()
                        },
                        &ids,
                        &mut stopping_gate,
                    )
                    .unwrap()
                    .is_none()
            );
            assert_eq!(stopping_gate.visited.as_slice(), &ids[..1]);
            assert_eq!($engine.schema(&request, &source).unwrap(), schemas[0]);
            (observations, previews)
        }};
    }

    let local = InProcessEngine::new();
    let worker = launch_worker(&root, dageist_catalog::compatibility_digest());
    let ready = RequestContext::new(Instant::now() + Duration::from_secs(5));
    let initial = worker.readiness(&ready).unwrap();
    assert!(
        initial
            .welcome
            .capabilities
            .contains(&Capability::Documents)
    );
    assert_eq!(observe!(local), observe!(worker));
    let ready = RequestContext::new(Instant::now() + Duration::from_secs(5));
    assert_eq!(worker.readiness(&ready).unwrap().epoch, initial.epoch);
    worker.shutdown().unwrap();
}

#[test]
fn native_worker_reaps_a_cancelled_admitted_document_and_replaces_its_leases() {
    use std::error::Error;
    use std::sync::Arc;

    use dageist_engine_client::WorkerFailure;
    use dageist_engine_contract::{
        AllowedStep, Call, DocumentGate, DocumentMode, Field, Preview, Schema, StepDecision,
        StepId, WalkTurn,
    };

    struct CancelAtWalk<'a> {
        request: &'a RequestContext,
        step: &'a StepId,
        call: &'a Call,
        schema: &'a Schema,
        admitted: bool,
    }

    impl<'doc> DocumentGate<'doc> for CancelAtWalk<'doc> {
        fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
            assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
            assert_eq!(turn.schema, self.schema);
            assert!(std::ptr::eq(turn.questions.request, self.request));
            assert!(!std::mem::replace(&mut self.admitted, true));
            self.request.cancel();
            // The gate would accept. The caller cancellation owns the terminal.
            Ok(StepDecision::Allow(AllowedStep {
                index: 0,
                ordinal: 0,
                id: self.step,
                call: self.call,
                methods: &[],
                unjudged: false,
            }))
        }
    }

    fn failure(error: &EngineError) -> Option<&WorkerFailure> {
        let source = error.source()?;
        source
            .downcast_ref::<WorkerFailure>()
            .or_else(|| source.downcast_ref::<Arc<WorkerFailure>>().map(Arc::as_ref))
    }

    let with_deadline =
        |seconds| RequestContext::new(Instant::now() + Duration::from_secs(seconds));
    let spill = SpillRoot::new("cancel-admitted-document");
    let source = spill.0.join("values.csv");
    fs::write(&source, b"value\n1\n2\n3\n").unwrap();
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let original = worker.readiness(&with_deadline(5)).unwrap();
    let schema = Schema::try_from_columns(vec![Field::new("value", Dtype::Int64)]).unwrap();
    let expected = Preview::new(
        vec![ColumnDescription::new(
            "value".to_owned(),
            "Int64".to_owned(),
        )],
        [1, 2].map(|value| vec![Some(value.to_string())]).to_vec(),
    );

    let collect = |request: &RequestContext| {
        let frame = worker.scan(request, &source, FileFormat::Csv).unwrap();
        assert_eq!(worker.schema(request, &frame).unwrap(), schema);
        let rows = worker
            .working_rows(request, &frame, 2, &|| false)
            .unwrap()
            .expect("two native rows were collected");
        assert_eq!(worker.render_preview(request, &rows).unwrap(), expected);
        (frame, rows)
    };
    let (old_frame, old_rows) = collect(&with_deadline(10));
    assert_eq!(
        worker.readiness(&with_deadline(5)).unwrap().epoch,
        original.epoch
    );
    let steps = [StepId::new("reverse").unwrap()];
    let call = Call::from_parts("LazyFrame.reverse", vec![]);
    let request = with_deadline(10);
    let mut gate = CancelAtWalk {
        request: &request,
        step: &steps[0],
        call: &call,
        schema: &schema,
        admitted: false,
    };
    let result = worker.execute_document(
        &request,
        &Inputs::new(),
        DocumentMode::SchemaResolution {
            source: &old_frame,
            stop: &|| false,
        },
        &steps,
        &mut gate,
    );
    assert!(
        gate.admitted,
        "the stock worker reached its exact native schema resolution turn"
    );
    assert!(matches!(
        result,
        Err(QueryError::Engine(error)) if error.is_cancelled() && !error.is_deadline_exceeded()
    ));

    // Readiness for a different epoch is reachable only after the original process is reaped.
    let restart = with_deadline(10);
    let replacement = loop {
        restart.check().expect("bounded retirement and replacement");
        match worker.readiness(&restart) {
            Ok(ready) if ready.epoch != original.epoch => break ready,
            Ok(_) => {}
            Err(error) => assert!(
                failure(&error).is_some_and(|cause| {
                    cause.retired_epoch() == Some(original.epoch)
                        && matches!(cause.underlying(), WorkerFailure::GenerationRetired)
                }),
                "replacement interrupted: {error}"
            ),
        }
        std::thread::park_timeout(Duration::from_millis(5));
    };
    assert_eq!(replacement.welcome.build, original.welcome.build);

    let check = with_deadline(10);
    for stale in [
        worker.schema(&check, &old_frame).map(drop),
        worker.render_preview(&check, &old_rows).map(drop),
    ] {
        let Err(QueryError::Engine(error)) = stale else {
            panic!("retained original handles are refused");
        };
        let cause = failure(&error).expect("typed retired lease failure");
        assert_eq!(cause.retired_epoch(), Some(original.epoch));
        assert_eq!(cause.correlation(), Some((original.epoch, None)));
        assert!(matches!(
            cause.underlying(),
            WorkerFailure::GenerationRetired
        ));
    }
    drop((old_frame, old_rows));
    assert_eq!(
        worker.parse_date(&check, "29.02.2024").unwrap(),
        "2024-02-29"
    );
    drop(collect(&check));
    assert_eq!(worker.readiness(&check).unwrap().epoch, replacement.epoch);
    worker
        .shutdown()
        .expect("close the replacement's pipes and reap it");
    assert!(worker.readiness(&with_deadline(5)).is_err());
}

#[cfg(unix)]
#[test]
fn native_worker_exits_when_its_stdin_owner_is_terminated_during_a_schema_resolution() {
    use std::io::{Read, Write};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::mpsc;
    use std::thread;

    use dageist_engine_contract::wire::{
        ControlBody, Epoch, FRAME_HEADER_LEN, FrameHeader, Hello, NativePath, RequestId,
        WireControl, WireDocumentMode, WireDocumentRequest, WireFileFormat, WireInputs,
        WireOperation, WireReply, WireRequest, WireResult, WireStepId,
    };
    use dageist_engine_contract::{Field, Schema, StepId};

    const WAIT: Duration = Duration::from_secs(5);
    const SCHEMA_RESOLUTION_BUDGET: Duration = Duration::from_secs(30);

    struct OwnedChild(Child);

    impl OwnedChild {
        fn wait_until(&mut self, deadline: Instant) -> ExitStatus {
            loop {
                if let Some(status) = self.0.try_wait().expect("wait for the owned child") {
                    return status;
                }
                assert!(Instant::now() < deadline, "the owned child did not exit");
                thread::park_timeout(Duration::from_millis(5));
            }
        }
    }

    impl Drop for OwnedChild {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let spill = SpillRoot::new("stdin-owner-loss");
    let source = spill.0.join("values.csv");
    fs::write(&source, b"value\n1\n2\n3\n").unwrap();
    let stderr = fs::File::create(spill.0.join("worker-stderr")).unwrap();
    let mut worker = OwnedChild(
        Command::new(env!("CARGO_BIN_EXE_dageist-polars-engine"))
            .env_clear()
            .env("POLARS_TEMP_DIR", &spill.0)
            .env("POLARS_OOC_SPILL_DIR", &spill.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(stderr))
            .spawn()
            .expect("launch the real stock worker"),
    );
    // The relay alone owns the worker's stdin writer. The driver keeps its
    // separate pipe to the relay open until the relay process is terminated.
    let mut owner = OwnedChild(
        Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::from(worker.0.stdin.take().unwrap()))
            .stderr(Stdio::null())
            .spawn()
            .expect("launch the worker's stdin owner"),
    );
    let mut output = worker.0.stdout.take().unwrap();
    let (messages, received) = mpsc::sync_channel(3);
    let reader = thread::spawn(move || {
        for _ in 0..3 {
            let mut header = [0; FRAME_HEADER_LEN];
            output.read_exact(&mut header).expect("worker reply header");
            let header = FrameHeader::decode(header).expect("valid worker header");
            let mut payload = vec![0; header.payload_len()];
            output
                .read_exact(&mut payload)
                .expect("complete worker reply");
            let frame = header.finish(payload).expect("authenticated worker frame");
            messages
                .send(WireControl::decode(&frame).expect("valid worker control"))
                .expect("deliver the worker reply");
        }
        output
    });

    let epoch = Epoch::new(1).unwrap();
    let compatibility = dageist_catalog::compatibility_digest();
    let mut send = |id, body| {
        let control = WireControl::new(epoch, id, body).unwrap();
        let frame = control.encode().unwrap();
        let input = owner.0.stdin.as_mut().expect("the owner's input is open");
        input.write_all(&frame.header().encode()).unwrap();
        input.write_all(frame.payload()).unwrap();
        input.flush().unwrap();
    };
    let receive = |id| {
        let control = received.recv_timeout(WAIT).expect("a bounded worker reply");
        assert_eq!((control.epoch(), control.request_id()), (epoch, id));
        control.into_body()
    };
    send(
        None,
        ControlBody::Hello(Hello {
            version: PROTOCOL_VERSION,
            compatibility,
            time_zone_policy: TimeZonePolicy::Validate,
        }),
    );
    let ControlBody::Welcome(welcome) = receive(None) else {
        panic!("the stock worker accepts Hello");
    };
    assert_eq!(welcome.version, PROTOCOL_VERSION);
    assert_eq!(welcome.compatibility, compatibility);
    assert_eq!(welcome.time_zone_policy, TimeZonePolicy::Validate);
    assert!(welcome.capabilities.contains(&Capability::Documents));

    let request = |operation| {
        ControlBody::Request(WireRequest {
            remaining_ms: u64::try_from(SCHEMA_RESOLUTION_BUDGET.as_millis()).unwrap(),
            parent_document: None,
            operation,
        })
    };
    send(
        RequestId::new(1),
        request(WireOperation::Scan {
            path: NativePath::from_path(&source).unwrap(),
            format: WireFileFormat::Csv,
        }),
    );
    let ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))) = receive(RequestId::new(1))
    else {
        panic!("the worker opens the fixture scan");
    };
    let step = WireStepId::from_model(&StepId::new("first").unwrap());
    let schema_resolution_started = Instant::now();
    send(
        RequestId::new(2),
        request(WireOperation::Document(WireDocumentRequest {
            mode: WireDocumentMode::SchemaResolution { source: frame },
            steps: vec![step.clone()],
            inputs: WireInputs(vec![]),
        })),
    );
    let ControlBody::Walk(turn) = receive(RequestId::new(2)) else {
        panic!("the native schema resolution is admitted and awaiting its first decision");
    };
    assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, step));
    assert_eq!(
        turn.schema.into_model().unwrap(),
        Schema::try_from_columns(vec![Field::new("value", Dtype::Int64)]).unwrap()
    );
    // Keep the worker's stdout open, so only EOF on its stdin explains exit.
    let _worker_output = reader.join().expect("the three worker replies were read");
    assert!(owner.0.try_wait().unwrap().is_none());
    assert!(worker.0.try_wait().unwrap().is_none());

    let exit_deadline = Instant::now() + WAIT;
    owner.0.kill().expect("terminate only the owned relay");
    assert!(!owner.wait_until(exit_deadline).success());
    assert!(worker.wait_until(exit_deadline).success());
    assert!(
        schema_resolution_started.elapsed() < SCHEMA_RESOLUTION_BUDGET,
        "the worker exits before the unanswered schema resolution can expire"
    );
}
