use std::borrow::Cow;
use std::error::Error;
use std::io;
use std::sync::Arc;

use dageist_engine_contract::limits::{Limit, LimitExceeded};
use dageist_engine_contract::polars::{
    DateParseError, DurationError, LiteralError, PatternError, RangeEndpoint, RangeError,
};
use dageist_engine_contract::wire::{
    ModelError, WireBuildError, WireDateParseError, WireDurationError, WireEngineError,
    WireInputError, WireLiteralError, WirePatternError, WireRangeError, WireRefusal, WireRunCause,
    WireTimeZoneError,
};
use dageist_engine_contract::{
    BuildError, Dtype, DuplicateInput, EngineError, InputError, PolarsPanic, Refusal,
    RefusalSource, Rule, RunCause, Stage, StaleHandle, TimeUnit, TimeZoneError,
};
use serde::{Serialize, de::DeserializeOwned};

fn json_roundtrip<T: Serialize + DeserializeOwned>(value: &T) -> T {
    serde_json::from_slice(&serde_json::to_vec(value).unwrap()).unwrap()
}

#[test]
fn engine_diagnostics_preserve_context_message_and_control_classification() {
    let cases = [
        (
            EngineError::backend(io::Error::other("backend")),
            "backend",
            [false, false, false],
        ),
        (
            EngineError::with_backend("reading", io::Error::other("first\nsecond")),
            "reading: first\nsecond",
            [false, false, false],
        ),
        (
            EngineError::request("", "column absent"),
            "column absent",
            [false, false, true],
        ),
        (
            EngineError::request("planning", "bad input"),
            "planning: bad input",
            [false, false, true],
        ),
        (
            EngineError::cancelled("running"),
            "running: cancelled",
            [true, false, false],
        ),
        (
            EngineError::deadline_exceeded("running"),
            "running: deadline exceeded",
            [false, true, false],
        ),
    ];
    for (original, string, classification) in cases {
        let wire = WireEngineError::from_model(&original);
        let restored = json_roundtrip(&wire).into_model();
        assert_eq!(original.to_string(), string);
        assert_eq!(restored.to_string(), string);
        assert_eq!(
            restored.source().map(ToString::to_string),
            original.source().map(ToString::to_string)
        );
        assert_eq!(
            [
                restored.is_cancelled(),
                restored.is_deadline_exceeded(),
                restored.is_invalid_request()
            ],
            classification,
        );
        assert_eq!(WireEngineError::from_model(&restored), wire);
    }
}

#[test]
fn io_diagnostics_keep_the_originating_category_code_and_native_message() {
    let native = EngineError::io(
        "opening",
        io::Error::new(io::ErrorKind::PermissionDenied, "host said no"),
    );
    let wire = WireEngineError::from_model(&native);
    let exact = r#"{"context":"opening","cause":{"kind":"io","category":"permission_denied","raw_os_error":null,"message":"host said no"}}"#;
    assert_eq!(serde_json::to_string(&wire).unwrap(), exact);
    let restored = serde_json::from_str::<WireEngineError>(exact)
        .unwrap()
        .into_model();
    assert_eq!(restored.to_string(), "opening: host said no");
    assert_eq!(restored.source().unwrap().to_string(), "host said no");
    assert!(
        native
            .source()
            .unwrap()
            .downcast_ref::<io::Error>()
            .is_some()
    );
    assert_eq!(WireEngineError::from_model(&restored), wire);

    // Decode a foreign error number and arbitrary wording without using this
    // platform's error-code table or substituting its localized message.
    let foreign = r#"{"context":"reading","cause":{"kind":"io","category":"not_found","raw_os_error":12345,"message":"foreign diagnostic"}}"#;
    let restored = serde_json::from_str::<WireEngineError>(foreign)
        .unwrap()
        .into_model();
    assert_eq!(restored.to_string(), "reading: foreign diagnostic");
    assert_eq!(
        serde_json::to_string(&WireEngineError::from_model(&restored)).unwrap(),
        foreign
    );
}

#[test]
fn a_panic_of_polars_keeps_its_message_and_location_and_is_one_a_worker_may_send() {
    let original = EngineError::panicked(PolarsPanic::new(
        "called `Option::unwrap()` on a `None` value",
        Some("vendor/polars/crates/polars-core/src/series/mod.rs:10:5"),
    ));
    let wire = WireEngineError::from_model(&original);
    let exact = r#"{"context":"","cause":{"kind":"panicked","message":"called `Option::unwrap()` on a `None` value","location":"vendor/polars/crates/polars-core/src/series/mod.rs:10:5"}}"#;
    assert_eq!(serde_json::to_string(&wire).unwrap(), exact);
    // A worker answers the question that set a panic off, so reading its answer is not refused.
    let restored = serde_json::from_str::<WireEngineError>(exact)
        .expect("a worker may send a panic of Polars")
        .into_model();
    assert_eq!(
        restored.to_string(),
        "Polars panicked: called `Option::unwrap()` on a `None` value \
         (at vendor/polars/crates/polars-core/src/series/mod.rs:10:5)"
    );
    let panic = restored.panic().expect("the panic is kept");
    assert_eq!(
        panic.message(),
        "called `Option::unwrap()` on a `None` value"
    );
    assert_eq!(
        panic.location(),
        Some("vendor/polars/crates/polars-core/src/series/mod.rs:10:5")
    );
    assert!(restored.is_panicked() && restored.is_engine_ended());
    // The same work panics Polars again, so it is not asked again by itself.
    assert!(!restored.is_worth_asking_again() && !restored.is_stopped());
    assert!(!restored.is_cancelled() && !restored.is_deadline_exceeded());
    assert_eq!(WireEngineError::from_model(&restored), wire);
    assert_eq!(WireEngineError::from_model(&restored.duplicate()), wire);

    // A panic whose location is not known says so by the absence of one, and is kept long as is.
    let unlocated = EngineError::panicked(PolarsPanic::new("overflow", None));
    assert_eq!(unlocated.to_string(), "Polars panicked: overflow");
    let wire = WireEngineError::from_model(&unlocated);
    assert_eq!(
        serde_json::to_string(&wire).unwrap(),
        r#"{"context":"","cause":{"kind":"panicked","message":"overflow","location":null}}"#
    );
    assert_eq!(json_roundtrip(&wire), wire);
    let long = PolarsPanic::new("x".repeat(10_000), Some(&"y".repeat(10_000)));
    assert_eq!(long.message().chars().count(), 2_000);
    assert_eq!(long.location().unwrap().chars().count(), 500);
}

#[test]
fn a_refusal_past_a_limit_keeps_its_limit_and_amount_and_is_one_a_worker_may_send() {
    let original = EngineError::limit_exceeded(LimitExceeded::new(Limit::BlockRows, 10_001));
    let wire = WireEngineError::from_model(&original);
    let exact = r#"{"context":"","cause":{"kind":"limit_exceeded","limit":"block_rows","requested":10001}}"#;
    assert_eq!(serde_json::to_string(&wire).unwrap(), exact);
    // A worker answers a request past a limit, so reading its answer is not refused.
    let restored = serde_json::from_str::<WireEngineError>(exact)
        .expect("a worker may send a refusal past a limit")
        .into_model();
    assert_eq!(restored.to_string(), "a block holds at most 10000 rows");
    assert_eq!(
        restored.limit(),
        Some(LimitExceeded::new(Limit::BlockRows, 10_001))
    );
    assert!(
        !restored.is_invalid_request()
            && !restored.is_cancelled()
            && !restored.is_deadline_exceeded()
            && !restored.is_engine_ended()
    );
    assert_eq!(WireEngineError::from_model(&restored), wire);
}

#[test]
fn all_build_variants_keep_fields_and_display_and_remote_strings_are_owned() {
    let cases = [
        (
            BuildError::Missing {
                parameter: "value".into(),
            },
            "Required parameter `value` is not set",
        ),
        (
            BuildError::WrongKind {
                parameter: "by".into(),
                expected: "a column".into(),
                found: "a string".into(),
            },
            "`by` takes a column, not a string",
        ),
        (
            BuildError::UnknownChoice {
                parameter: "how".into(),
                word: "sideways".to_owned(),
            },
            r#"`how` has no option "sideways""#,
        ),
        (
            BuildError::UnknownParameter {
                parameter: "date".to_owned(),
            },
            "Unknown parameter `date`",
        ),
        (
            BuildError::Repeated {
                parameter: "by".into(),
            },
            "`by` is given more than once",
        ),
        (
            BuildError::Held {
                parameter: "parallel".into(),
                reason: "the engine chooses how it reads the file".into(),
            },
            "`parallel` stays at its default: the engine chooses how it reads the file. Remove the argument",
        ),
        (
            BuildError::OutOfRange {
                parameter: "n".into(),
                expected: "a positive integer".into(),
            },
            "`n` takes a positive integer",
        ),
        (
            BuildError::OutOfOrder {
                expected: "then".into(),
                found: "otherwise".into(),
            },
            "expected then, found otherwise",
        ),
        (
            BuildError::NotAPattern {
                parameter: "match".into(),
                error: PatternError::new("bad pattern".to_owned()),
            },
            "`match` is not a valid regular expression: bad pattern",
        ),
        (
            BuildError::NotATimeZone {
                parameter: "zone".into(),
                error: TimeZoneError::from_diagnostic("bad zone\n\nfull hint"),
            },
            "`zone` is not a valid time zone: bad zone",
        ),
        (
            BuildError::NotADuration {
                parameter: "span".into(),
                error: DurationError::new("bad span".to_owned()),
            },
            "`span` is not a valid duration string: bad span",
        ),
        (
            BuildError::OverLimit {
                parameter: "length".into(),
                exceeded: LimitExceeded::new(Limit::ZfillCharacters, 70_000),
            },
            "`str.zfill` takes a `length` of at most 65535, not 70000",
        ),
        (
            BuildError::Rejected(EngineError::backend(io::Error::other("failed to build"))),
            "failed to build",
        ),
    ];
    for (original, string) in cases {
        let wire = WireBuildError::from_model(&original);
        let restored = json_roundtrip(&wire).into_model();
        assert_eq!(original.to_string(), string);
        assert_eq!(restored.to_string(), string);
        assert_eq!(
            restored.source().map(ToString::to_string),
            original.source().map(ToString::to_string)
        );
        assert_eq!(WireBuildError::from_model(&restored), wire);
    }
    let portable = r#"{"kind":"missing","parameter":"new remotely named field"}"#;
    assert!(matches!(
        serde_json::from_str::<WireBuildError>(portable).unwrap().into_model(),
        BuildError::Missing { parameter: Cow::Owned(parameter) } if parameter == "new remotely named field"
    ));
    assert!(matches!(
        (BuildError::Missing {
            parameter: "value".into()
        }),
        BuildError::Missing {
            parameter: Cow::Borrowed("value")
        }
    ));
}

#[test]
fn refusals_keep_stable_rule_names_stage_and_reason() {
    for rule in Rule::ALL {
        let refusal = Refusal::new(RefusalSource::Rule(rule), "refused by a rule".to_owned());
        let wire = WireRefusal::from_model(&refusal);
        let json = serde_json::to_value(&wire).unwrap();
        assert_eq!(json["source"]["rule"], rule.name());
        assert_eq!(json_roundtrip(&wire).into_model(), refusal);
    }
    let wire_stages = ["schema_resolution", "execution", "empty_execution"];
    for (stage, word) in Stage::ALL.into_iter().zip(wire_stages) {
        let refusal = Refusal::backend(stage, "the backend said no".to_owned());
        let wire = WireRefusal::from_model(&refusal);
        let json = serde_json::to_value(&wire).unwrap();
        assert_eq!(json["source"]["stage"], word);
        assert_eq!(json_roundtrip(&wire).into_model(), refusal);
    }
}

#[test]
fn run_and_input_causes_preserve_classification_and_original_words() {
    let run = [
        RunCause::UnknownTable("details".to_owned()),
        RunCause::UnknownInput("details".to_owned()),
        RunCause::Build(BuildError::Missing {
            parameter: "value".into(),
        }),
        RunCause::NotAllowed(Refusal::structure("a method needs a root")),
        RunCause::SchemaResolution(Arc::new(EngineError::request("", "backend details"))),
    ];
    for cause in run {
        let wire = WireRunCause::from_model(&cause);
        let restored = json_roundtrip(&wire).into_model();
        assert_eq!(restored.to_string(), cause.to_string());
        assert_eq!(WireRunCause::from_model(&restored), wire);
    }
    let inputs = [
        InputError::Duplicate(DuplicateInput("details".to_owned())),
        InputError::Unreadable(EngineError::backend(io::Error::other("backend details"))),
    ];
    for error in inputs {
        let wire = WireInputError::from_model(&error);
        let restored = json_roundtrip(&wire).into_model();
        assert_eq!(restored.to_string(), error.to_string());
        assert_eq!(WireInputError::from_model(&restored), wire);
    }
}

#[test]
fn literal_date_pattern_duration_and_timezone_reasons_keep_their_words() {
    let literal = LiteralError::new("literal backend\ndetail".to_owned());
    let date = DateParseError::new("bad date".to_owned());
    let pattern = PatternError::new("bad pattern".to_owned());
    let duration = DurationError::new("bad duration".to_owned());
    let zone = TimeZoneError::from_diagnostic("short reason\n\nfull hint");
    assert_eq!(
        json_roundtrip(&WireLiteralError::from_model(&literal))
            .into_model()
            .reason(),
        literal.reason()
    );
    assert_eq!(
        json_roundtrip(&WireDateParseError::from_model(&date))
            .into_model()
            .reason(),
        date.reason()
    );
    assert_eq!(
        json_roundtrip(&WirePatternError::from_model(&pattern))
            .into_model()
            .reason(),
        pattern.reason()
    );
    assert_eq!(
        json_roundtrip(&WireDurationError::from_model(&duration))
            .into_model()
            .reason(),
        duration.reason()
    );
    assert_eq!(
        json_roundtrip(&WireTimeZoneError::from_model(&zone))
            .into_model()
            .diagnostic(),
        "short reason\n\nfull hint"
    );
}

#[test]
fn range_failures_keep_their_numeric_dtype_and_calendar_details() {
    let cases = [
        RangeError::ZeroStep,
        RangeError::IntegerDtype(Dtype::String),
        RangeError::BoundOutsideDtype {
            endpoint: RangeEndpoint::End,
            value: -7,
            dtype: Dtype::UInt64,
            least: i128::MIN,
            most: i128::MAX,
        },
        RangeError::TooManyValues(u64::MAX),
        RangeError::NegativeSamples(i64::MIN),
        RangeError::NegativeRepeats(-1),
        RangeError::NonPositiveInterval,
        RangeError::DateInterval("2h".to_owned()),
        RangeError::TimeIntervalUnit("y"),
        RangeError::TimeIntervalUnit("mo"),
        RangeError::TimeIntervalUnit("w"),
        RangeError::TimeIntervalUnit("d"),
        RangeError::IntervalBelowUnit {
            interval: "2ns".to_owned(),
            unit: TimeUnit::Milliseconds,
        },
        RangeError::NanosecondDatetime("a `Datetime` that nanoseconds do not hold".to_owned()),
        RangeError::Polars("native diagnostic".to_owned()),
    ];
    for case in cases {
        let wire = WireRangeError::from_model(&case).unwrap();
        let restored = json_roundtrip(&wire).into_model().unwrap();
        assert_eq!(restored, case);
        assert_eq!(restored.to_string(), case.to_string());
    }

    let range = RangeError::BoundOutsideDtype {
        endpoint: RangeEndpoint::Start,
        value: -1,
        dtype: Dtype::UInt8,
        least: 0,
        most: 255,
    };
    let mut json = serde_json::to_value(WireRangeError::from_model(&range).unwrap()).unwrap();
    json["least"] = "00".into();
    let malformed: WireRangeError = serde_json::from_value(json).unwrap();
    assert!(matches!(
        malformed.into_model(),
        Err(ModelError::Invalid { field: "least", .. })
    ));
}

#[test]
fn diagnostic_records_reject_unknown_duplicate_and_missing_fields() {
    for payload in [
        r#"{"context":"running","cause":{"kind":"cancelled","message":"extra"}}"#,
        r#"{"context":"running","cause":{"kind":"panic"}}"#,
        r#"{"context":"running","cause":{"kind":"backend"}}"#,
        r#"{"context":"running","cause":{"kind":"backend","message":"one","message":"two"}}"#,
        r#"{"context":"running","cause":{"kind":"io","category":"not_found","message":"no"}}"#,
        r#"{"context":"running","cause":{"kind":"io","category":"not_a_kind","raw_os_error":null,"message":"no"}}"#,
    ] {
        assert!(
            serde_json::from_str::<WireEngineError>(payload).is_err(),
            "{payload}"
        );
    }
    assert!(
        serde_json::from_str::<WireRefusal>(
            r#"{"source":{"kind":"rule","rule":"made-up"},"reason":"no"}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<WireRangeError>(r#"{"kind":"time_interval_unit","unit":"ns"}"#)
            .is_err()
    );
}

/// The errors that only a client concludes, each with the kind the strict conversion names.
fn client_conclusions() -> [(EngineError, &'static str); 4] {
    [
        (
            EngineError::stopped("engine subprocess", io::Error::other("worker closed")),
            "stopped",
        ),
        (
            EngineError::out_of_memory("engine subprocess", io::Error::other("passed 16 MB")),
            "out_of_memory",
        ),
        (
            EngineError::unavailable("engine subprocess", io::Error::other("incompatible")),
            "unavailable",
        ),
        (
            EngineError::stale_handle("engine handle", StaleHandle::WorkingRows),
            "stale_handle",
        ),
    ]
}

#[test]
fn a_worker_cannot_hold_a_stopped_engine_one_out_of_memory_an_unavailable_one_or_a_stale_handle() {
    for (original, kind) in client_conclusions() {
        let ModelError::Invalid { field, detail } = WireEngineError::try_from_model(&original)
            .expect_err("a client's conclusion is not a worker's to write")
        else {
            panic!("the refusal is an invalid value");
        };
        assert_eq!(field, "engine error");
        assert!(detail.contains(kind), "{detail}");
        assert!(detail.contains("the client's own conclusion"), "{detail}");
    }
    let sendable = EngineError::request("reading", "no such column");
    assert!(WireEngineError::try_from_model(&sendable).is_ok());
}

/// A worker that did hold such an error has a fault of its own: a build with debug assertions
/// stops there.
#[cfg(debug_assertions)]
#[test]
fn a_client_conclusion_held_by_a_worker_stops_a_build_with_debug_assertions() {
    for (original, kind) in client_conclusions() {
        let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            WireEngineError::from_model(&original)
        }));
        let panic = stopped.expect_err("the conversion refuses the conclusion");
        let message = panic
            .downcast_ref::<String>()
            .expect("the panic carries its message");
        assert!(message.contains(kind), "{message}");
    }
}

/// Any other build reports the fault as the backend failure it is, with the error's message.
#[cfg(not(debug_assertions))]
#[test]
fn a_client_conclusion_held_by_a_worker_is_reported_as_a_backend_failure() {
    let expected = [
        r#"{"context":"engine subprocess","cause":{"kind":"backend","message":"worker closed"}}"#,
        r#"{"context":"engine subprocess","cause":{"kind":"backend","message":"passed 16 MB"}}"#,
        r#"{"context":"engine subprocess","cause":{"kind":"backend","message":"incompatible"}}"#,
        r#"{"context":"engine handle","cause":{"kind":"backend","message":"engine handle: the working rows belong to an inactive worker generation"}}"#,
    ];
    for ((original, _), exact) in client_conclusions().into_iter().zip(expected) {
        let wire = WireEngineError::from_model(&original);
        assert_eq!(serde_json::to_string(&wire).unwrap(), exact);
        let restored = wire.into_model();
        assert!(
            !restored.is_stopped()
                && !restored.is_out_of_memory()
                && !restored.is_unavailable()
                && restored.stale().is_none()
        );
    }
}

#[test]
fn an_error_copied_in_memory_keeps_the_conclusion_of_the_client() {
    let cases = [
        EngineError::stopped("engine subprocess", io::Error::other("worker closed")),
        EngineError::out_of_memory("engine subprocess", io::Error::other("passed 16 MB")),
        EngineError::unavailable("engine subprocess", io::Error::other("incompatible")),
        EngineError::stale_handle("engine handle", StaleHandle::WorkingRows),
        EngineError::io("opening", io::Error::from(io::ErrorKind::PermissionDenied)),
        EngineError::request("planning", "bad input"),
        EngineError::cancelled("running"),
        EngineError::deadline_exceeded("running"),
        EngineError::limit_exceeded(LimitExceeded::new(Limit::BlockRows, 10_001)),
    ];
    for original in cases {
        let copy = original.duplicate();
        assert_eq!(copy.to_string(), original.to_string());
        assert_eq!(
            (
                copy.is_stopped(),
                copy.is_out_of_memory(),
                copy.is_unavailable(),
                copy.stale(),
                copy.is_invalid_request(),
                copy.is_cancelled(),
                copy.is_deadline_exceeded(),
                copy.limit(),
            ),
            (
                original.is_stopped(),
                original.is_out_of_memory(),
                original.is_unavailable(),
                original.stale(),
                original.is_invalid_request(),
                original.is_cancelled(),
                original.is_deadline_exceeded(),
                original.limit(),
            ),
        );
    }
}

#[test]
fn a_worker_cannot_send_the_clients_own_conclusions() {
    // A stopped engine, one out of memory, an unavailable one and a stale handle are what the
    // client concludes of its worker. An error that says so on the wire is not an answer of the
    // worker's.
    let own = [
        r#"{"context":"engine subprocess","cause":{"kind":"stopped","message":"worker closed"}}"#,
        r#"{"context":"engine subprocess","cause":{"kind":"out_of_memory","message":"passed 16 MB"}}"#,
        r#"{"context":"engine subprocess","cause":{"kind":"unavailable","message":"incompatible"}}"#,
        r#"{"context":"engine handle","cause":{"kind":"stale_handle","handle":"frame"}}"#,
    ];
    for string in own {
        let refused = serde_json::from_str::<WireEngineError>(string).expect_err(string);
        assert!(
            refused.to_string().contains("the client's own conclusion"),
            "{refused}"
        );
    }
    // The kinds a worker does answer with are read as they were.
    let answered = r#"{"context":"reading","cause":{"kind":"request","message":"no such column"}}"#;
    assert!(serde_json::from_str::<WireEngineError>(answered).is_ok());
}
