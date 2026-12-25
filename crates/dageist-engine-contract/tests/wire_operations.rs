//! Independent wire grammar and role controls for ordinary and pure operations.

use std::num::NonZeroU64;

use dageist_engine_contract::polars::{
    DateParts, DurationUse, RangeAmbiguity, RangeBound, RangeClosed, RangeCount, RangeRequest,
    TemporalConstant, TemporalDtype, TemporalRange, TimeParts,
};
use dageist_engine_contract::wire::{
    Capability, Epoch, HandleKind, ModelError, NativePath, OperationKind, WireEngineError,
    WireHandle, WireInputs, WireOperation, WirePreview, WireQuery, WireQueryAnswer, WireRangeCount,
    WireRangeRequest, WireReply, WireResult, WireTemporalDtype,
};
use dageist_engine_contract::{
    ColumnDescription, Dtype, EngineError, LiteralValue, PolarsPanic, Preview, TimeUnit,
    TimeZonePolicy,
};
use serde_json::{Value, json};

fn handle(kind: HandleKind) -> WireHandle {
    WireHandle::new(Epoch::new(8).unwrap(), NonZeroU64::new(9).unwrap(), kind)
}

fn wire_handle(kind: &str) -> Value {
    json!({"epoch":8,"token":9,"kind":kind})
}

#[test]
fn every_operation_uses_a_closed_tag_and_preserves_its_fields() {
    let frame = wire_handle("frame");
    let rows = wire_handle("working_rows");
    let window = json!({"working_window":wire_handle("table")});
    let stored = json!({"stored":wire_handle("parquet_table")});
    let path = json!({"unix":[47, 97, 255, 0]});
    let reader = json!({"nodes":[
        {"path":{"value":"data/a.parquet"}},
        {"named_argument":{"parameter":"source"}},
        {"call":{"entry_id":"polars.scan_parquet","arguments":1}}
    ]});
    let cases = [
        json!({"scan":{"path":path,"format":"csv"}}),
        json!({"read_file":{"reader":reader,"path":path}}),
        json!("empty_frame"),
        json!({"schema":{"frame":frame}}),
        json!({"columns":{"frame":frame}}),
        json!({"working_rows":{"frame":frame,"rows":10_000}}),
        json!({"render_preview":{"rows":rows}}),
        json!({"read_column":{"frame":frame,"column":"dates"}}),
        json!({"parse_parameter":{"dtype":"Date","text":"2026-03-12"}}),
        json!({"describe_inputs":[{"table":{"name":"right","node":"other","frame":frame}}]}),
        json!({"generate_sample":{"directory":path,"spec":{"keys":123,"filler_columns":5}}}),
        json!({"load_keys":{"directory":path,"key_column":"id","keys":50_000}}),
        json!({"open_parquet":{"directory":path}}),
        json!({"table_metadata":{"table":window}}),
        json!({"block":{"table":stored,"offset":42,"length":100,"columns":["y","x"]}}),
        json!({"ask":{"parse_date":{"date":"2026-03-12"}}}),
        json!("memory"),
    ];
    for expected in cases {
        let operation: WireOperation = serde_json::from_value(expected.clone()).unwrap();
        operation.validate().unwrap();
        assert_eq!(serde_json::to_value(operation).unwrap(), expected);
    }
}

#[test]
fn closed_records_reject_unknown_duplicate_missing_and_incompatible_roles() {
    let bad = [
        r#"{"schema":{"frame":{"epoch":8,"token":9,"kind":"frame"},"extra":1}}"#,
        r#"{"working_rows":{"frame":{"epoch":8,"token":9,"kind":"frame"},"rows":1,"rows":2}}"#,
        r#"{"read_column":{"frame":{"epoch":8,"token":9,"kind":"frame"}}}"#,
        r#"{"scan":{"path":{"unix":[256]},"format":"csv"}}"#,
        r#"{"load_keys":{"directory":{"windows":[65536]},"key_column":"id","keys":1}}"#,
        r#"{"working_rows":{"frame":{"epoch":8,"token":9,"kind":"frame"},"rows":-1}}"#,
        r#"{"unknown":{}}"#,
    ];
    for payload in bad {
        assert!(
            serde_json::from_str::<WireOperation>(payload).is_err(),
            "{payload}"
        );
    }

    let wrong_frame = WireOperation::Schema {
        frame: handle(HandleKind::Table),
    };
    assert!(matches!(
        wrong_frame.validate(),
        Err(ModelError::Invalid {
            field: "handle kind",
            ..
        })
    ));
    let wrong_column: WireInputs = serde_json::from_value(json!([
        {"list":{"name":"right","origin":"parameter","column":wire_handle("frame")}}
    ]))
    .unwrap();
    assert!(wrong_column.validate().is_err());

    let wrong_table: WireOperation = serde_json::from_value(json!({
        "table_metadata":{"table":{"stored":wire_handle("table")}}
    }))
    .unwrap();
    assert!(wrong_table.validate().is_err());
}

#[test]
fn input_bindings_keep_order_and_distinguish_list_origins_and_duplicate_names() {
    let bindings = json!([
        {"table":{"name":"z","node":"Totals","frame":wire_handle("frame")}},
        {"list":{"name":"a","origin":{"column":{"node":"Dates","column":"day"}},"column":wire_handle("connected_column")}},
        {"list":{"name":"b","origin":"parameter","column":wire_handle("connected_column")}}
    ]);
    let inputs: WireInputs = serde_json::from_value(bindings.clone()).unwrap();
    inputs.validate().unwrap();
    assert_eq!(serde_json::to_value(&inputs).unwrap(), bindings);
    let mut repeated = inputs;
    repeated.0.swap(0, 1);
    let duplicate: WireInputs = serde_json::from_value(json!([
        {"table":{"name":"z","node":"One","frame":wire_handle("frame")}},
        {"list":{"name":"z","origin":"parameter","column":wire_handle("connected_column")}}
    ]))
    .unwrap();
    assert!(duplicate.validate().is_err());
    assert_eq!(serde_json::to_value(&repeated).unwrap()[0], bindings[1]);
}

#[test]
fn working_row_estimates_and_reply_operation_are_verified_without_registry_access() {
    let requested = WireOperation::WorkingRows {
        frame: handle(HandleKind::Frame),
        rows: 12,
    };
    let reply: WireReply = serde_json::from_value(json!({
        "working_rows":{"value":{"handle":wire_handle("working_rows"),"estimated_bytes":12_345}}
    }))
    .unwrap();
    reply.validate_for(&requested).unwrap();
    let WireReply::WorkingRows(WireResult::Value(Some(rows))) = reply else {
        panic!("a held working window");
    };
    assert_eq!(rows.bytes_usize().unwrap(), 12_345);

    let wrong: WireReply = serde_json::from_value(json!({
        "working_rows":{"value":{"handle":wire_handle("frame"),"estimated_bytes":0}}
    }))
    .unwrap();
    assert!(wrong.validate().is_err());

    let stopped = WireReply::WorkingRows(WireResult::Value(None));
    stopped.validate_for(&requested).unwrap();
    assert!(
        stopped
            .validate_for(&WireOperation::Schema {
                frame: handle(HandleKind::Frame)
            })
            .is_err()
    );
}

#[test]
fn preview_rows_keep_column_order_nulls_and_empty_strings() {
    let preview = Preview::new(
        vec![
            ColumnDescription::new("z".into(), "String".into()),
            ColumnDescription::new("a".into(), "Int64".into()),
        ],
        vec![
            vec![None, Some("".to_owned())],
            vec![Some("raw\ntext".to_owned()), Some("2".to_owned())],
        ],
    );
    let wire = WirePreview::from_model(&preview);
    assert_eq!(
        serde_json::to_value(&wire).unwrap(),
        json!({
            "columns":[{"name":"z","dtype":"String"},{"name":"a","dtype":"Int64"}],
            "rows":[[null,""],["raw\ntext","2"]]
        })
    );
    assert_eq!(wire.into_model().unwrap(), preview);
    let malformed: WirePreview = serde_json::from_value(json!({
        "columns":[{"name":"only","dtype":"String"}], "rows":[[null,"stray"]]
    }))
    .unwrap();
    assert!(malformed.into_model().is_err());
}

#[cfg(unix)]
#[test]
fn unix_paths_preserve_raw_bytes_and_reject_windows_units() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    let path = Path::new(OsStr::from_bytes(b"/tmp/path-\xff\0"));
    let wire = NativePath::from_path(path).unwrap();
    assert_eq!(wire.clone().into_path().unwrap(), path);
    assert_eq!(
        serde_json::to_value(&wire).unwrap(),
        json!({
            "unix":[47,116,109,112,47,112,97,116,104,45,255,0]
        })
    );
    assert!(NativePath::Windows(vec![0xd800, 0]).into_path().is_err());
}

#[cfg(windows)]
#[test]
fn windows_paths_preserve_isolated_surrogates_and_reject_unix_units() {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;

    let path = PathBuf::from(OsString::from_wide(&[67, 58, 92, 0xd800, 0]));
    let wire = NativePath::from_path(&path).unwrap();
    assert_eq!(
        serde_json::to_value(&wire).unwrap(),
        json!({"windows":[67,58,92,55296,0]})
    );
    let found: Vec<_> = wire
        .into_path()
        .unwrap()
        .as_os_str()
        .encode_wide()
        .collect();
    assert_eq!(found, [67, 58, 92, 0xd800, 0]);
    assert!(NativePath::Unix(vec![255, 0]).into_path().is_err());
}

#[test]
fn a_question_accepts_only_an_answer_of_its_own_type() {
    let questions = || {
        vec![
            WireQuery::ParseDate {
                date: "2026-03-12".into(),
            },
            WireQuery::CheckPattern {
                pattern: "(x)".into(),
            },
            WireQuery::CheckJsonPath { path: "$.a".into() },
            WireQuery::PatternGroups {
                pattern: "(x)".into(),
            },
            WireQuery::MatchingNames {
                pattern: "^x$".into(),
                names: vec!["x".into()],
            },
            WireQuery::CheckDuration {
                duration: "3h".into(),
                using: DurationUse::Truncate.into(),
                on: WireTemporalDtype::from(&TemporalDtype::Datetime(
                    TimeUnit::Milliseconds,
                    Some("UTC".into()),
                )),
            },
            WireQuery::RangeCount(
                WireRangeRequest::from_model(&RangeRequest::Repeat {
                    count: RangeBound::Constant(3),
                })
                .unwrap(),
            ),
        ]
    };
    let answers = || {
        vec![
            WireQueryAnswer::ParseDate(WireResult::Value("2026-03-12".into())),
            // These return unit, so only the tag tells one from the other.
            WireQueryAnswer::CheckPattern(WireResult::Value(())),
            WireQueryAnswer::CheckJsonPath(WireResult::Value(())),
            WireQueryAnswer::PatternGroups(WireResult::Value(vec!["1".into()])),
            WireQueryAnswer::MatchingNames(WireResult::Value(vec!["x".into()])),
            WireQueryAnswer::CheckDuration(WireResult::Value(())),
            WireQueryAnswer::RangeCount(WireResult::Value(WireRangeCount::Exact(3))),
        ]
    };
    for (position, question) in questions().into_iter().enumerate() {
        let request = WireOperation::Ask(question);
        for (candidate, answer) in answers().into_iter().enumerate() {
            let reply = WireReply::Ask(answer);
            assert_eq!(
                reply.validate_for(&request).is_ok(),
                candidate == position,
                "question {position} with the answer of question {candidate}"
            );
        }
    }
}

#[test]
fn a_tolerance_question_names_its_use_and_round_trips() {
    let question = WireQuery::CheckDuration {
        duration: "-1d".into(),
        using: DurationUse::Tolerance.into(),
        on: WireTemporalDtype::from(&TemporalDtype::Unknown),
    };
    let encoded = serde_json::to_value(&question).unwrap();
    assert_eq!(encoded["check_duration"]["using"], json!("tolerance"));
    let decoded: WireQuery = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), encoded);
    let WireQuery::CheckDuration { using, .. } = decoded else {
        panic!("a duration question");
    };
    assert_eq!(DurationUse::from(using), DurationUse::Tolerance);
}

#[test]
fn a_question_of_a_window_names_its_use_and_round_trips() {
    for (using, word) in [
        (DurationUse::RollingPeriod, json!("rolling_period")),
        (DurationUse::RollingOffset, json!("rolling_offset")),
        (
            DurationUse::DynamicEvery { aligned: false },
            json!({ "dynamic_every": { "aligned": false } }),
        ),
        (DurationUse::DynamicPeriod, json!("dynamic_period")),
        (DurationUse::DynamicOffset, json!("dynamic_offset")),
    ] {
        let question = WireQuery::CheckDuration {
            duration: "2i".into(),
            using: using.into(),
            on: WireTemporalDtype::from(&TemporalDtype::Counted),
        };
        let encoded = serde_json::to_value(&question).unwrap();
        assert_eq!(encoded["check_duration"]["using"], word);
        let decoded: WireQuery = serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), encoded);
        let WireQuery::CheckDuration { using: read, .. } = decoded else {
            panic!("a duration question");
        };
        assert_eq!(DurationUse::from(read), using);
    }
}

fn constant(integer: i64) -> Box<TemporalConstant> {
    Box::new(TemporalConstant::Literal {
        value: LiteralValue::Integer(integer),
        dtype: None,
        allow_object: false,
    })
}

#[test]
fn every_range_request_round_trips_with_precise_bounds_and_temporal_parts() {
    let date = || DateParts {
        year: constant(2026),
        month: constant(3),
        day: constant(12),
    };
    let time = || TimeParts {
        hour: Some(constant(5)),
        minute: None,
        second: Some(constant(20)),
        microsecond: Some(constant(7)),
    };
    let temporal = |start, end| TemporalRange {
        start,
        end,
        interval: Some("2h".into()),
        closed: Some(RangeClosed::Right),
        eager: true,
        for_each_row: true,
    };
    let cases = [
        RangeRequest::Integer {
            start: RangeBound::Constant(i64::MIN),
            end: RangeBound::Constant(i64::MAX),
            step: Some(-1),
            dtype: Some(Dtype::Int128),
        },
        RangeRequest::LinearSpace {
            samples: RangeBound::Dynamic,
        },
        RangeRequest::Repeat {
            count: RangeBound::Omitted,
        },
        RangeRequest::Date(temporal(
            RangeBound::Constant(Box::new(TemporalConstant::Date(date()))),
            RangeBound::Omitted,
        )),
        RangeRequest::Time(temporal(
            RangeBound::Dynamic,
            RangeBound::Constant(Box::new(TemporalConstant::Time(time()))),
        )),
        RangeRequest::Datetime {
            range: temporal(
                RangeBound::Constant(Box::new(TemporalConstant::Datetime {
                    date: date(),
                    time: time(),
                    time_unit: Some(TimeUnit::Nanoseconds),
                    time_zone: Some("raw unvalidated zone".into()),
                    ambiguous: Some(RangeAmbiguity::Latest),
                })),
                RangeBound::Constant(constant(0)),
            ),
            time_unit: None,
            time_zone: Some("Europe/Amsterdam".into()),
        },
    ];
    for original in cases {
        let wire = WireRangeRequest::from_model(&original).unwrap();
        let encoded = serde_json::to_string(&wire).unwrap();
        let decoded: WireRangeRequest = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.into_model().unwrap(), original);
    }
    assert_eq!(
        RangeCount::from(WireRangeCount::Unknown),
        RangeCount::Unknown
    );
    assert_eq!(
        RangeCount::from(WireRangeCount::Exact(u64::MAX)),
        RangeCount::Exact(u64::MAX)
    );
}

#[test]
fn a_range_rejects_a_noncanonical_integer_or_a_truncated_temporal_constant() {
    let imprecise: WireRangeRequest = serde_json::from_value(json!({
        "repeat":{"count":{"constant":"01"}}
    }))
    .unwrap();
    assert!(imprecise.into_model().is_err());
    let malformed: WireRangeRequest = serde_json::from_value(json!({
        "date":{
            "start":{"constant":{"nodes":[{"date":{}}]}},
            "end":"omitted","interval":null,"closed":null,"eager":false,"for_each_row":false
        }
    }))
    .unwrap();
    assert!(malformed.into_model().is_err());
}

#[test]
fn every_operation_pairs_with_its_typed_success_and_preserves_the_tags() {
    use std::time::Duration;

    use dageist_engine_contract::wire::{StreamId, WireBlockStream, WireDtype, WireScalar};
    use dageist_engine_contract::{Scalar, ScalarValue};

    let frame = wire_handle("frame");
    let rows = wire_handle("working_rows");
    let window = wire_handle("table");
    let stored = wire_handle("parquet_table");
    let path = json!({"unix":[47,97]});
    let column = json!({"name":"i","dtype":"Int64"});
    let schema = json!({"columns":[]});
    let working = json!({"handle":rows,"estimated_bytes":128});
    let column_meta = json!({"handle":wire_handle("connected_column"), "dtype":WireDtype::from_model(&Dtype::Int64).unwrap()});
    let scalar = Scalar::new(Dtype::Int64, ScalarValue::Integer(42)).unwrap();
    let scalar = serde_json::to_value(WireScalar::from_model(&scalar).unwrap()).unwrap();
    let block = WireBlockStream::new(StreamId::new(5).unwrap(), 512, 3, 1, Duration::new(2, 7));
    let cases = [
        (
            json!({"scan":{"path":path,"format":"parquet"}}),
            json!({"scan":{"value":frame}}),
        ),
        (json!("empty_frame"), json!({"empty_frame":{"value":frame}})),
        (
            json!({"schema":{"frame":frame}}),
            json!({"schema":{"value":schema}}),
        ),
        (
            json!({"columns":{"frame":frame}}),
            json!({"columns":{"value":[column]}}),
        ),
        (
            json!({"working_rows":{"frame":frame,"rows":2}}),
            json!({"working_rows":{"value":working}}),
        ),
        (
            json!({"document":{"mode":{"kind":"schema_resolution","source":frame},"steps":[],"inputs":[]}}),
            json!({"document":{"value":{"kind":"report","source":schema,"steps":[],"output":frame}}}),
        ),
        (
            json!({"render_preview":{"rows":rows}}),
            json!({"render_preview":{"value":{"columns":[column],"rows":[[null],["1"]]}}}),
        ),
        (
            json!({"read_column":{"frame":frame,"column":"i"}}),
            json!({"read_column":{"value":column_meta}}),
        ),
        (
            json!({"parse_parameter":{"dtype":"Int64","text":"42"}}),
            json!({"parse_parameter":{"value":scalar}}),
        ),
        (
            json!({"describe_inputs": [{"list":{"name":"n","origin":"parameter","column":wire_handle("connected_column")}}]}),
            json!({"describe_inputs":{"value":[{"name":"n","origin":"parameter","kind":{"list":{"dtype":"Int64","values":{"shown":["1",null],"more":7}}}}]}}),
        ),
        (
            json!({"generate_sample":{"directory":path,"spec":{"keys":3,"filler_columns":1}}}),
            json!({"generate_sample":{"value":[path]}}),
        ),
        (
            json!({"load_keys":{"directory":path,"key_column":"id","keys":3}}),
            json!({"load_keys":{"value":window}}),
        ),
        (
            json!({"open_parquet":{"directory":path}}),
            json!({"open_parquet":{"value":stored}}),
        ),
        (
            json!({"table_metadata":{"table":{"working_window":window}}}),
            json!({"table_metadata":{"value":{"height":3,"columns":[{"name":"i","dtype":"i64","numeric":true}]}}}),
        ),
        (
            json!({"block":{"table":{"stored":stored},"offset":0,"length":3,"columns":["i"]}}),
            json!({"block":{"value":block}}),
        ),
        (
            json!("memory"),
            json!({"memory":{"allocated":12_582_912,"stop_at":null}}),
        ),
        (
            json!("memory"),
            json!({"memory":{"allocated":0,"stop_at":8_000_000_000_u64}}),
        ),
    ];
    for (sent, received) in cases {
        let operation: WireOperation = serde_json::from_value(sent).unwrap();
        operation.validate().unwrap();
        let reply: WireReply = serde_json::from_value(received.clone()).unwrap();
        reply.validate_for(&operation).unwrap();
        assert_eq!(serde_json::to_value(reply).unwrap(), received);
    }
}

#[test]
fn pure_reply_rejections_and_engine_faults_survive_their_operation_tags() {
    use dageist_engine_contract::polars::{LiteralError, PatternError};
    use dageist_engine_contract::wire::{
        WireDocumentDtype, WireDtype, WireEngineError, WireLiteralError, WireLiteralValue,
        WirePatternError,
    };
    use dageist_engine_contract::{DocumentDtype, EngineError};

    let literal = || WireLiteralValue::from_model(&LiteralValue::float(-0.0).unwrap());
    let dtype = WireDocumentDtype::from_model(
        &DocumentDtype::new(Dtype::Float64, TimeZonePolicy::Validate).unwrap(),
    )
    .unwrap();
    let exchanges = [
        (
            WireQuery::LiteralDtype { value: literal() },
            WireQueryAnswer::LiteralDtype(WireResult::Value(Some(
                WireDtype::from_model(&Dtype::Float64).unwrap(),
            ))),
        ),
        (
            WireQuery::CastLiteral {
                value: literal(),
                dtype,
            },
            WireQueryAnswer::CastLiteral(WireResult::Rejected(WireLiteralError::from_model(
                &LiteralError::new("strict cast refused".into()),
            ))),
        ),
        (
            WireQuery::CheckPattern {
                pattern: "[".into(),
            },
            WireQueryAnswer::CheckPattern(WireResult::Engine(WireEngineError::from_model(
                &EngineError::cancelled("question"),
            ))),
        ),
    ];
    for (index, (question, answer)) in exchanges.into_iter().enumerate() {
        let request = WireOperation::Ask(question);
        let reply = WireReply::Ask(answer);
        let received: WireReply =
            serde_json::from_value(serde_json::to_value(reply).unwrap()).unwrap();
        received.validate_for(&request).unwrap();
        let WireReply::Ask(found) = received else {
            panic!("an answer");
        };
        match (index, found) {
            (0, WireQueryAnswer::LiteralDtype(WireResult::Value(Some(dtype)))) => {
                assert_eq!(dtype.into_model().unwrap(), Dtype::Float64);
            }
            (1, WireQueryAnswer::CastLiteral(WireResult::Rejected(error))) => {
                assert_eq!(error.into_model().reason(), "strict cast refused");
            }
            (2, WireQueryAnswer::CheckPattern(WireResult::Engine(error))) => {
                assert!(error.into_model().is_cancelled());
            }
            (_, actual) => panic!("unexpected answer {actual:?}"),
        }
    }
    let rejected = WireQueryAnswer::CheckPattern(WireResult::Rejected(
        WirePatternError::from_model(&PatternError::new("expected ]".into())),
    ));
    assert_eq!(
        serde_json::to_value(rejected).unwrap(),
        json!({"check_pattern":{"rejected":{"message":"expected ]"}}})
    );
}

#[test]
fn temporal_arguments_keep_the_model_depth_boundary_without_deep_json() {
    let clock = |hour| {
        TemporalConstant::Time(TimeParts {
            hour: Some(hour),
            ..TimeParts::default()
        })
    };
    let mut value = constant(1);
    for _ in 1..128 {
        value = Box::new(clock(value));
    }
    let range = |start| {
        RangeRequest::Time(TemporalRange {
            start: RangeBound::Constant(start),
            end: RangeBound::Dynamic,
            interval: None,
            closed: None,
            eager: false,
            for_each_row: false,
        })
    };
    let supported = range(value);
    let wire = WireRangeRequest::from_model(&supported).unwrap();
    let data = serde_json::to_vec(&wire).unwrap();
    let decoded: WireRangeRequest = serde_json::from_slice(&data).unwrap();
    assert_eq!(decoded.into_model().unwrap(), supported);

    let mut added = serde_json::to_value(wire).unwrap();
    added["time"]["start"]["constant"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "time":{"time":{"hour":true,"minute":false,"second":false,"microsecond":false}}
        }));
    let decoded: WireRangeRequest = serde_json::from_value(added).unwrap();
    assert!(matches!(
        decoded.into_model(),
        Err(ModelError::TooDeep { limit: 128 })
    ));
    let RangeRequest::Time(TemporalRange {
        start: RangeBound::Constant(start),
        ..
    }) = supported
    else {
        panic!("time range");
    };
    assert!(matches!(
        WireRangeRequest::from_model(&range(Box::new(clock(start)))),
        Err(ModelError::TooDeep { limit: 128 })
    ));
}

#[test]
fn input_description_success_must_match_the_bindings_in_native_name_order() {
    use dageist_engine_contract::wire::{
        WireFirstValues, WireInput, WireInputDescription, WireInputKind, WireListOrigin,
        WireOrigin, WireScalar,
    };
    use dageist_engine_contract::{Dtype, Scalar, ScalarValue};

    let column = handle(HandleKind::ConnectedColumn);
    let scalar = Scalar::new(Dtype::String, ScalarValue::String("north".into())).unwrap();
    let operation = WireOperation::DescribeInputs(WireInputs(vec![
        WireInput::Table {
            name: "table".into(),
            node: "orders".into(),
            frame: handle(HandleKind::Frame),
        },
        WireInput::Value {
            name: "value".into(),
            value: WireScalar::from_model(&scalar).unwrap(),
        },
        WireInput::List {
            name: "parameter".into(),
            origin: WireListOrigin::Parameter,
            column,
        },
        WireInput::List {
            name: "column".into(),
            origin: WireListOrigin::Column {
                node: "orders".into(),
                column: "region".into(),
            },
            column,
        },
    ]));
    operation.validate().unwrap();

    let list_kind = WireInputKind::List {
        dtype: "String".into(),
        values: WireFirstValues {
            shown: vec![Some("north".into()), None],
            more: 0,
        },
    };
    let expected = vec![
        WireInputDescription {
            name: "column".into(),
            origin: WireOrigin::Column {
                node: "orders".into(),
                column: "region".into(),
            },
            kind: list_kind.clone(),
        },
        WireInputDescription {
            name: "parameter".into(),
            origin: WireOrigin::Parameter,
            kind: list_kind,
        },
        WireInputDescription {
            name: "table".into(),
            origin: WireOrigin::Node("orders".into()),
            kind: WireInputKind::Table(Vec::new()),
        },
        WireInputDescription {
            name: "value".into(),
            origin: WireOrigin::Parameter,
            kind: WireInputKind::Value {
                dtype: "String".into(),
                value: Some("north".into()),
            },
        },
    ];
    let validate =
        |items| WireReply::DescribeInputs(WireResult::Value(items)).validate_for(&operation);
    validate(expected.clone()).unwrap();

    let mut out_of_order = expected.clone();
    out_of_order.swap(0, 1);
    assert!(validate(out_of_order).is_err(), "out-of-order reply");
    let mut missing = expected.clone();
    missing.pop();
    assert!(validate(missing).is_err(), "missing binding");
    let mut wrong_name = expected.clone();
    wrong_name[1].name = "replacement".into();
    assert!(validate(wrong_name).is_err(), "wrong binding name");
    let mut wrong_origin = expected.clone();
    wrong_origin[0].origin = WireOrigin::Column {
        node: "orders".into(),
        column: "different".into(),
    };
    assert!(validate(wrong_origin).is_err(), "wrong column origin");
    let mut wrong_node = expected.clone();
    wrong_node[2].origin = WireOrigin::Node("different".into());
    assert!(validate(wrong_node).is_err(), "wrong table origin");
    let mut wrong_role = expected;
    wrong_role[1].kind = wrong_role[3].kind.clone();
    assert!(
        validate(wrong_role).is_err(),
        "parameter list replaced by a value"
    );
}

#[test]
fn a_memory_reply_keeps_the_count_and_the_limit_and_refuses_an_unfinished_record() {
    use dageist_engine_contract::{Bytes, EngineMemory};

    let held: WireReply =
        serde_json::from_value(json!({"memory":{"allocated":5,"stop_at":9}})).unwrap();
    let WireReply::Memory(held) = held else {
        panic!("the worker's memory");
    };
    let model = EngineMemory::from(held);
    assert_eq!(model.allocated(), Bytes::new(5));
    assert_eq!(model.stop_at(), Some(Bytes::new(9)));
    assert_eq!(dageist_engine_contract::wire::WireMemory::from(model), held);

    for payload in [
        r#"{"memory":{"allocated":5}}"#,
        r#"{"memory":{"stop_at":null}}"#,
        r#"{"memory":{"allocated":-1,"stop_at":null}}"#,
        r#"{"memory":{"allocated":1,"stop_at":null,"extra":1}}"#,
        r#"{"memory":{"allocated":1,"allocated":2,"stop_at":null}}"#,
    ] {
        assert!(
            serde_json::from_str::<WireReply>(payload).is_err(),
            "{payload}"
        );
    }
    let wrong: WireReply =
        serde_json::from_value(json!({"ask":{"check_pattern":{"value":null}}})).unwrap();
    assert!(wrong.validate_for(&WireOperation::Memory).is_err());
}

/// One operation of every kind, written as the wire spells it.
fn one_of_each_operation() -> Vec<WireOperation> {
    let frame = wire_handle("frame");
    let rows = wire_handle("working_rows");
    let path = json!({"unix":[47, 97]});
    let reader = json!({"nodes":[{"call":{"entry_id":"polars.scan_parquet","arguments":0}}]});
    [
        json!({"scan":{"path":path,"format":"csv"}}),
        json!({"read_file":{"reader":reader,"path":path}}),
        json!("empty_frame"),
        json!({"schema":{"frame":frame}}),
        json!({"columns":{"frame":frame}}),
        json!({"working_rows":{"frame":frame,"rows":10}}),
        json!({"document":{"mode":{"kind":"schema_resolution","source":frame},"steps":[],"inputs":[]}}),
        json!({"render_preview":{"rows":rows}}),
        json!({"read_column":{"frame":frame,"column":"dates"}}),
        json!({"parse_parameter":{"dtype":"Date","text":"2026-03-12"}}),
        json!({"describe_inputs":[]}),
        json!({"generate_sample":{"directory":path,"spec":{"keys":1,"filler_columns":1}}}),
        json!({"load_keys":{"directory":path,"key_column":"id","keys":5}}),
        json!({"open_parquet":{"directory":path}}),
        json!({"table_metadata":{"table":{"working_window":wire_handle("table")}}}),
        json!({"block":{"table":{"stored":wire_handle("parquet_table")},"offset":0,"length":1,"columns":[]}}),
        json!({"ask":{"parse_date":{"date":"2026-03-12"}}}),
        json!("memory"),
    ]
    .into_iter()
    .map(|value| serde_json::from_value(value).unwrap())
    .collect()
}

#[test]
fn each_kind_of_operation_is_named_once_in_the_definition() {
    let operations = one_of_each_operation();
    let kinds: Vec<OperationKind> = operations.iter().map(WireOperation::kind).collect();
    assert_eq!(
        kinds,
        OperationKind::ALL,
        "one sample for each kind, in order"
    );
}

#[test]
fn an_operation_names_the_capability_its_worker_must_advertise() {
    let needed: Vec<_> = one_of_each_operation()
        .iter()
        .map(|operation| (operation.kind(), operation.capability()))
        .collect();
    for (kind, capability) in needed {
        let expected = match kind {
            OperationKind::Document => Some(Capability::Documents),
            OperationKind::Ask => Some(Capability::Questions),
            OperationKind::Memory => None,
            OperationKind::Scan
            | OperationKind::ReadFile
            | OperationKind::EmptyFrame
            | OperationKind::Schema
            | OperationKind::Columns
            | OperationKind::WorkingRows
            | OperationKind::RenderPreview
            | OperationKind::ReadColumn
            | OperationKind::ParseParameter
            | OperationKind::DescribeInputs => Some(Capability::Frames),
            OperationKind::GenerateSample
            | OperationKind::LoadKeys
            | OperationKind::OpenParquet
            | OperationKind::TableMetadata
            | OperationKind::Block => Some(Capability::Tables),
        };
        assert_eq!(capability, expected, "{kind:?}");
        assert_eq!(kind.capability(), expected, "{kind:?}");
    }
}

#[test]
fn a_deadline_answers_in_the_reply_of_its_own_operation() {
    for operation in one_of_each_operation() {
        let kind = operation.kind();
        let reply = operation.deadline_reply();
        match kind {
            OperationKind::Memory => {
                assert!(reply.is_none(), "memory has no deadline to miss");
                assert!(kind.deadline_reply().is_none());
            }
            OperationKind::Ask => {
                let reply = reply.expect("a question answers its deadline");
                reply.validate_for(&operation).unwrap();
                let WireReply::Ask(WireQueryAnswer::ParseDate(WireResult::Engine(error))) = reply
                else {
                    panic!("the answer keeps the question's role");
                };
                assert!(error.into_model().is_deadline_exceeded());
                assert!(kind.deadline_reply().is_none(), "the payload settles it");
            }
            _ => {
                let reply = reply.expect("an operation answers its deadline");
                reply.validate_for(&operation).unwrap();
                let from_kind = kind.deadline_reply().expect("the kind settles it");
                assert_eq!(
                    serde_json::to_value(&reply).unwrap(),
                    serde_json::to_value(&from_kind).unwrap(),
                    "{kind:?}"
                );
                let value = serde_json::to_value(&reply).unwrap();
                let (_, result) = value.as_object().unwrap().iter().next().unwrap();
                assert_eq!(
                    result["engine"]["cause"]["kind"], "deadline_exceeded",
                    "{kind:?}"
                );
            }
        }
    }
}

#[test]
fn a_panic_of_polars_answers_in_the_reply_of_its_own_operation() {
    let panic = || {
        WireEngineError::from_model(&EngineError::panicked(PolarsPanic::new(
            "a panic",
            Some("vendor/polars/x.rs:1:1"),
        )))
    };
    for operation in one_of_each_operation() {
        let kind = operation.kind();
        let reply = operation.failure_reply(panic());
        if kind == OperationKind::Memory {
            assert!(reply.is_none(), "the memory cannot fail");
            continue;
        }
        let reply = reply.expect("an operation answers a panic");
        reply.validate_for(&operation).unwrap();
        let value = serde_json::to_value(&reply).unwrap();
        let (_, result) = value.as_object().unwrap().iter().next().unwrap();
        let cause = if kind == OperationKind::Ask {
            let (_, answer) = result.as_object().unwrap().iter().next().unwrap();
            answer["engine"]["cause"].clone()
        } else {
            result["engine"]["cause"].clone()
        };
        assert_eq!(cause["kind"], "panicked", "{kind:?}");
        assert_eq!(cause["message"], "a panic", "{kind:?}");
        if kind != OperationKind::Ask {
            let from_kind = kind.failure_reply(panic()).expect("the kind settles it");
            assert_eq!(value, serde_json::to_value(&from_kind).unwrap(), "{kind:?}");
        }
    }
}
