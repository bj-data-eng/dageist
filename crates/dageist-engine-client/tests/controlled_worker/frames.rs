//! Frames, connected inputs and streamed transfers.

use dageist_engine_contract::FrameCaching;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, ProtocolViolation, WorkerFailure};
use dageist_engine_contract::polars::LocalPolarsQuestions;
use dageist_engine_contract::wire::{
    Capability, ChunkError, FrameError, HandleKind, ModelError, RequestId, TransferError,
    TransferRole,
};
use dageist_engine_contract::{
    ColumnDescription, ConnectedColumn, Dtype, FileFormat, FirstValues, Frame, HandleError,
    HandleOwner, InputDescription, InputError, InputKind, Inputs, ListOrigin, Origin, ScalarValue,
    TimeZonePolicy,
};

use crate::scenarios::*;
use crate::support::*;

#[test]
#[ignore = "waits a minute for the worker to close on idle"]
fn parked_frame_allows_real_idle_and_rejects_a_new_generation() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-cache-idle", TimeZonePolicy::Validate);
    let cache = client.frame_cache().unwrap();
    assert!(cache.current_generation().is_none());
    assert!(!fixture.0.join("launches").exists());

    let first = ready(&client);
    let frame = scan_fixture(&client);
    let generation = cache.current_generation().unwrap();
    let parked = cache.park_frame(&generation, &frame).unwrap();
    let held_since = Instant::now();
    drop(frame);

    let idle_budget = Duration::from_secs(60);
    wait_for_path_until(
        &epoch_marker(&fixture.0, "stdin-eof", first.epoch),
        held_since + idle_budget + MARKER_BUDGET,
    );
    assert!(held_since.elapsed() >= idle_budget);
    wait_for_worker_exit(&fixture, first.epoch);
    assert_eq!(
        fs::read_to_string(epoch_marker(&fixture.0, "stdin-eof", first.epoch)).unwrap(),
        "1",
        "the real worker saw stdin EOF with the passive token still live"
    );
    assert!(cache.current_generation().is_none());
    assert!(cache.restore_frame(&generation, &parked).is_none());
    let mut publish = || panic!("cleanly retired generation cannot publish");
    assert!(
        !cache
            .with_current_generation(&generation, &mut publish)
            .unwrap()
    );
    assert_eq!(fixture.launches().len(), 1);

    let current = scan_fixture(&client);
    let next = ready(&client);
    let replacement = cache.current_generation().unwrap();
    assert!(next.epoch.get() > first.epoch.get());
    assert_ne!(replacement, generation);
    assert!(cache.restore_frame(&replacement, &parked).is_none());
    assert!(cache.restore_frame(&generation, &parked).is_none());
    drop(parked);
    assert!(client.schema(&context(CALL_BUDGET), &current).is_ok());
    assert!(!fixture.0.join("frame-releases").exists());
    drop(current);
    wait_for_path(&epoch_marker(&fixture.0, "release-observed", next.epoch));
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "1\n"
    );
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 2);
    assert_exited(&fixture, &launches[0]);
    assert_exited(&fixture, &launches[1]);
}

#[test]
fn streamed_requests_and_replies() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-echo", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let string = large_string();
    let answer = parse_date(&client, &string);
    assert!(
        answer.strip_prefix("1:") == Some(string.as_str()),
        "large echo differs"
    );
    assert!(epoch_marker(&fixture.0, "received-transfer", initial.epoch).exists());
    assert!(epoch_marker(&fixture.0, "sent-transfer", initial.epoch).exists());
    assert_eq!(
        parse_date(&client, "ordinary request again"),
        "2:ordinary request again"
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn oversized_control_is_rejected_before_writing() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-ceiling", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = {
        // The literal alone fills 64 MiB, before the JSON envelope and final budget.
        let string = "x".repeat(64 * 1024 * 1024);
        question_failure(client.parse_date(&context(Duration::from_secs(15)), &string))
    };
    let failure = worker_failure(&error);
    assert!(matches!(failure.underlying(), WorkerFailure::Encode(_)));
    assert_eq!(failure.retired_epoch(), None);
    let answer = parse_date(&client, "ordinary query after oversized control");
    assert!(matches!(
        answer.as_str(),
        "1:ordinary query after oversized control" | "2:ordinary query after oversized control"
    ));
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn streamed_reply_faults() {
    for scenario in [
        "stream-scope",
        "stream-role",
        "stream-chunk-kind",
        "stream-ordinal",
        "stream-crc",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let request = context(CALL_BUDGET);
        let error = question_failure(client.parse_date(&request, "request a streamed fault"));
        let failure = worker_failure(&error);
        let request_id = if scenario == "stream-scope" {
            None
        } else {
            RequestId::new(1)
        };
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, request_id)),
            "{scenario}"
        );
        assert!(
            matches!(
                (scenario, failure.underlying()),
                ("stream-scope", WorkerFailure::Protocol(_))
                    | (
                        "stream-role",
                        WorkerFailure::Transfer(TransferError::BudgetRole(TransferRole::Reply))
                    )
                    | (
                        "stream-ordinal",
                        WorkerFailure::Transfer(TransferError::ChunkAddress { .. })
                    )
                    | (
                        "stream-chunk-kind",
                        WorkerFailure::Transfer(TransferError::Chunk(ChunkError::WrongKind))
                    )
                    | (
                        "stream-crc",
                        WorkerFailure::Frame(FrameError::ChecksumMismatch { .. })
                    )
            ),
            "{scenario}: {failure:?}"
        );
        if scenario == "stream-chunk-kind" {
            assert!(
                Instant::now() < request.deadline(),
                "the caller deadline is still live"
            );
        }
        check_replacement(&fixture, &client, initial.epoch);
    }
}

#[test]
fn interrupted_streamed_reply() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-reply-stall", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let request = context(CALL_BUDGET);
    thread::scope(|scope| {
        let active =
            scope.spawn(|| client.parse_date(&request, "request a partial streamed reply"));
        wait_for_path(&epoch_marker(
            &fixture.0,
            "first-reply-chunk",
            initial.epoch,
        ));
        request.cancel();
        assert!(question_failure(active.join().unwrap()).is_cancelled());
    });
    check_replacement(&fixture, &client, initial.epoch);
}

#[test]
fn blocked_request_checks_early_response_scope() {
    for scenario in [
        "stream-early-expiry",
        "stream-wrong-expiry",
        "stream-early-wrong-role",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let string = large_string();
        let request = context(CALL_BUDGET);
        let error = question_failure(client.parse_date(&request, &string));
        if scenario == "stream-early-expiry" {
            assert!(error.is_deadline_exceeded());
        } else {
            let failure = worker_failure(&error);
            assert!(matches!(failure.underlying(), WorkerFailure::Protocol(_)));
            assert_eq!(
                failure.correlation(),
                Some((initial.epoch, RequestId::new(1)))
            );
        }
        assert!(!request.is_cancelled());
        assert!(
            Instant::now() < request.deadline(),
            "the caller deadline is still live"
        );
        assert!(epoch_marker(&fixture.0, "response-before-drain", initial.epoch).exists());
        assert!(!epoch_marker(&fixture.0, "received-transfer", initial.epoch).exists());
        check_replacement(&fixture, &client, initial.epoch);
    }
}

#[test]
fn blocked_request_validates_exact_early_answer() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-early-wrong-answer", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let request = context(CALL_BUDGET);
    let error = question_failure(client.parse_date(&request, &large_string()));

    assert!(
        !error.is_deadline_exceeded(),
        "a malformed reply must fail while the request writer is blocked"
    );
    let failure = worker_failure(&error);
    assert_eq!(
        failure.correlation(),
        Some((initial.epoch, RequestId::new(1)))
    );
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::Model(ModelError::Shape {
            model: "question answer",
            expected: "the requested question",
        })
    ));
    assert!(Instant::now() < request.deadline());
    assert!(epoch_marker(&fixture.0, "response-before-drain", initial.epoch).exists());
    assert!(!epoch_marker(&fixture.0, "received-transfer", initial.epoch).exists());
    check_replacement(&fixture, &client, initial.epoch);
}

#[test]
fn blocked_request_checks_handle_grant_order_before_write_receipt() {
    let fixture = Fixture::new();
    let client = fixture.client(
        "frame-early-duplicate-column-grant",
        TimeZonePolicy::Validate,
    );
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let column = large_string();
    let request = context(Duration::from_secs(5));

    let error = question_failure(client.read_column(&request, &frame, &column));
    let expired = error.is_deadline_exceeded();
    if expired {
        assert!(
            epoch_marker(&fixture.0, "duplicate-column-grant-flushed", initial.epoch).exists(),
            "the worker must flush its reply while the request body is held"
        );
    }
    assert!(
        !expired,
        "the duplicate grant must be rejected while the request writer is blocked"
    );
    let failure = worker_failure(&error);
    assert_eq!(
        failure.correlation(),
        Some((initial.epoch, RequestId::new(2)))
    );
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::Protocol(ProtocolViolation::HandleTokenNotNew(
            HandleKind::ConnectedColumn
        ))
    ));
    wait_for_worker_exit(&fixture, initial.epoch);
}

#[test]
fn frame_release_during_overlap() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-overlap-release", TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    let marker = |name| epoch_marker(&fixture.0, name, epoch);
    let frame = scan_fixture(&client);

    thread::scope(|scope| {
        let anchor = scope.spawn(|| parse_date(&client, "held release anchor"));
        wait_for_path(&marker("release-anchor-open"));
        let progress = scope.spawn(|| parse_date(&client, "release progress"));
        wait_for_path(&marker("release-progress-open"));
        assert!(!anchor.is_finished());
        assert!(!progress.is_finished());

        drop(frame);
        wait_for_path(&marker("overlap-release-observed"));
        assert_eq!(progress.join().unwrap(), "3:release progress");
        assert_eq!(parse_date(&client, "later overlap"), "4:later overlap");
        assert!(!anchor.is_finished());
        fs::write(marker("release-answer-anchor"), []).unwrap();
        assert_eq!(anchor.join().unwrap(), "2:held release anchor");
    });

    assert_eq!(ready(&client).epoch, epoch);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
}

#[test]
fn frame_operations_and_last_clone_release() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    assert_eq!(
        initial.welcome.capabilities,
        [Capability::Questions, Capability::Frames]
    );
    let rejected = question_rejection(client.scan(
        &context(CALL_BUDGET),
        Path::new(REJECTED_FRAME_PATH),
        FileFormat::Parquet,
    ));
    assert!(rejected.is_invalid_request() && rejected.source().is_none());

    let original = scan_fixture(&client);
    let retained = original.clone();
    drop(original);
    let schema = client.schema(&context(CALL_BUDGET), &retained).unwrap();
    let fields: Vec<_> = schema
        .columns()
        .iter()
        .map(|field| (field.name(), field.dtype()))
        .collect();
    let list = Dtype::List(Box::new(Dtype::Date));
    assert_eq!(fields, [("z", &Dtype::UInt16), ("a", &list)]);
    let columns = client.columns(&context(CALL_BUDGET), &retained).unwrap();
    let words: Vec<_> = columns
        .iter()
        .map(|column| (column.name(), column.dtype()))
        .collect();
    assert_eq!(words, [("z", "u16"), ("a", "list[date]")]);
    assert!(!fixture.0.join("frame-releases").exists());
    assert_eq!(fixture.launches().len(), 1);

    let cache = client.frame_cache().unwrap();
    let generation = cache.current_generation().unwrap();
    let parked = cache.park_frame(&generation, &retained).unwrap();
    drop(retained);
    let restored = cache.restore_frame(&generation, &parked).unwrap();
    drop(parked);
    assert_eq!(
        client.schema(&context(CALL_BUDGET), &restored).unwrap(),
        schema
    );
    assert!(!fixture.0.join("frame-releases").exists());

    let mut published = 0;
    assert!(
        cache
            .with_current_generation(&generation, &mut || published += 1)
            .unwrap()
    );
    assert_eq!(published, 1);
    drop(restored);
    wait_for_path(&epoch_marker(&fixture.0, "release-observed", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "1\n"
    );
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].epoch, initial.epoch);
    assert_exited(&fixture, &launches[0]);
}

#[test]
fn frame_capability_is_required() {
    let fixture = Fixture::new();
    let client = fixture.client("healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    assert_eq!(initial.welcome.capabilities, [Capability::Questions]);
    let error = question_failure(client.scan(
        &context(CALL_BUDGET),
        Path::new(FRAME_PATH),
        FileFormat::Parquet,
    ));
    let failure = worker_failure(&error);
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::FramesUnavailable
    ));
    assert_eq!(failure.retired_epoch(), None);
    assert_eq!(
        parse_date(&client, "healthy questions"),
        "1:healthy questions"
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn foreign_frame_never_starts_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-healthy", TimeZonePolicy::Validate);
    let foreign = Frame::with_payload(&HandleOwner::new(), ());
    let errors = [
        question_rejection(client.schema(&context(CALL_BUDGET), &foreign)),
        question_rejection(client.columns(&context(CALL_BUDGET), &foreign)),
    ];
    for error in errors {
        assert!(matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<HandleError>()),
            Some(HandleError::ForeignOwner)
        ));
    }
    drop(foreign);
    client.shutdown().unwrap();
    assert!(!fixture.0.join("launches").exists());
}

#[test]
fn invalid_frame_replies_retire_generation() {
    for scenario in [
        "frame-wrong-kind",
        "frame-wrong-epoch",
        "frame-duplicate-token",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let prior = (scenario == "frame-duplicate-token").then(|| scan_fixture(&client));
        let error = question_failure(client.scan(
            &context(CALL_BUDGET),
            Path::new(FRAME_PATH),
            FileFormat::Parquet,
        ));
        let failure = worker_failure(&error);
        let sent_id = if prior.is_some() { 2 } else { 1 };
        assert!(
            matches!(
                (scenario, failure.underlying()),
                ("frame-wrong-kind", WorkerFailure::Model(_))
                    | (
                        "frame-wrong-epoch",
                        WorkerFailure::Protocol(ProtocolViolation::HandleFromOtherEpoch(
                            HandleKind::Frame
                        ))
                    )
                    | (
                        "frame-duplicate-token",
                        WorkerFailure::Protocol(ProtocolViolation::HandleTokenNotNew(
                            HandleKind::Frame
                        ))
                    )
            ),
            "{scenario}: {failure:?}"
        );
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(sent_id)))
        );
        drop(prior);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

#[test]
fn stale_frame_use_and_drop_never_restart_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-stale", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let cache = client.frame_cache().unwrap();
    let generation = cache.current_generation().unwrap();
    let parked = cache.park_frame(&generation, &frame).unwrap();
    let bad_reply = question_failure(client.schema(&context(CALL_BUDGET), &frame));
    let failed = worker_failure(&bad_reply);
    assert!(matches!(failed.underlying(), WorkerFailure::Protocol(_)));
    assert_eq!(failed.correlation(), Some((initial.epoch, None)));
    wait_for_worker_exit(&fixture, initial.epoch);

    let stale_schema = question_failure(client.schema(&context(CALL_BUDGET), &frame));
    let stale_columns = question_failure(client.columns(&context(CALL_BUDGET), &frame));
    assert_stale_handle(&stale_schema, initial.epoch, "frame");
    assert_stale_handle(&stale_columns, initial.epoch, "frame");
    assert!(cache.current_generation().is_none());
    assert!(cache.restore_frame(&generation, &parked).is_none());
    let error = cache
        .with_current_generation(&generation, &mut || panic!("retired generation published"))
        .unwrap_err();
    assert_stale_handle(&error, initial.epoch, "frame cache");
    drop((frame, parked));
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
    assert!(!fixture.0.join("frame-releases").exists());
}

#[test]
fn connected_inputs_preserve_order_and_lease() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-inputs-ordered", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let (frame, column, inputs) = mixed_inputs(&client);
    let retained = column.clone();
    drop(column);

    let described = client
        .describe_inputs(&context(CALL_BUDGET), &inputs)
        .unwrap();
    let values = FirstValues::new(vec![Some("7".to_owned()), None], 2);
    assert_eq!(
        described,
        [
            InputDescription::new(
                "a_value",
                Origin::Parameter,
                InputKind::Value {
                    dtype: "i128".to_owned(),
                    value: Some(FIXTURE_PARAMETER.to_owned()),
                }
            ),
            InputDescription::new(
                "m_column",
                Origin::Column {
                    node: "source-node".to_owned(),
                    column: "z".to_owned(),
                },
                InputKind::List {
                    dtype: "u16".to_owned(),
                    values: values.clone()
                }
            ),
            InputDescription::new(
                "n_alias",
                Origin::Parameter,
                InputKind::List {
                    dtype: "u16".to_owned(),
                    values,
                }
            ),
            InputDescription::new(
                "z_table",
                Origin::Node("source-node".to_owned()),
                InputKind::Table(vec![
                    ColumnDescription::new("z".to_owned(), "u16".to_owned()),
                    ColumnDescription::new("a".to_owned(), "list[date]".to_owned()),
                ])
            ),
        ]
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(inputs);
    assert!(!epoch_marker(&fixture.0, "released-2", initial.epoch).exists());
    drop(retained);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "2\n1\n"
    );
}

#[test]
fn malformed_input_descriptions_retire_generation() {
    for scenario in [
        "frame-inputs-disordered",
        "frame-inputs-wrong-origin",
        "frame-inputs-wrong-role",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let (frame, column, inputs) = mixed_inputs(&client);
        let error = question_failure(client.describe_inputs(&context(CALL_BUDGET), &inputs));
        let failure = worker_failure(&error);
        assert!(
            matches!(failure.underlying(), WorkerFailure::Model(_)),
            "{scenario}: {failure:?}"
        );
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(4)))
        );
        drop((inputs, column, frame));
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

#[test]
fn foreign_connected_inputs_never_start_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-inputs-ordered", TimeZonePolicy::Validate);
    let foreign_owner = HandleOwner::new();
    let frame = Frame::with_payload(&foreign_owner, ());
    let column = ConnectedColumn::with_payload(&foreign_owner, (), Dtype::UInt16);
    let (table, list) = named_handles(&frame, column);
    for error in [
        question_rejection(client.read_column(&context(CALL_BUDGET), &frame, "z")),
        question_rejection(client.describe_inputs(&context(CALL_BUDGET), &table)),
        question_rejection(client.describe_inputs(&context(CALL_BUDGET), &list)),
    ] {
        let InputError::Unreadable(error) = error else {
            panic!("expected foreign ownership rejection: {error:?}");
        };
        assert!(matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<HandleError>()),
            Some(HandleError::ForeignOwner)
        ));
    }
    drop((table, list, frame));
    client.shutdown().unwrap();
    assert!(!fixture.0.join("launches").exists());
}

#[test]
fn stale_connected_inputs_never_restart_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-inputs-stale", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let column = client
        .read_column(&context(CALL_BUDGET), &frame, "z")
        .unwrap();
    let (table, list) = named_handles(&frame, column);
    let error = question_failure(client.schema(&context(CALL_BUDGET), &frame));
    let fault = worker_failure(&error);
    assert!(matches!(fault.underlying(), WorkerFailure::Protocol(_)));
    assert_eq!(fault.correlation(), Some((initial.epoch, None)));
    wait_for_worker_exit(&fixture, initial.epoch);

    let stale_column = question_failure(client.describe_inputs(&context(CALL_BUDGET), &list));
    assert_stale_handle(&stale_column, initial.epoch, "connected column");
    for error in [
        question_failure(client.read_column(&context(CALL_BUDGET), &frame, "z")),
        question_failure(client.describe_inputs(&context(CALL_BUDGET), &table)),
    ] {
        assert_stale_handle(&error, initial.epoch, "connected frame");
    }
    drop((table, list, frame));
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
    assert!(!fixture.0.join("frame-releases").exists());
}

fn mixed_inputs(client: &EngineClient) -> (Frame, ConnectedColumn, Inputs) {
    let frame = scan_fixture(client);
    let column = client
        .read_column(&context(CALL_BUDGET), &frame, "z")
        .unwrap();
    assert_eq!(column.dtype(), &Dtype::UInt16);
    let scalar = client
        .parse_parameter(&context(CALL_BUDGET), "Int128", FIXTURE_PARAMETER)
        .unwrap();
    assert_eq!(scalar.dtype(), &Dtype::Int128);
    assert_eq!(scalar.value(), &ScalarValue::Integer(i128::MAX));
    let mut inputs = Inputs::new();
    inputs.add_frame("z_table", "source-node", &frame).unwrap();
    inputs
        .add_list("n_alias", ListOrigin::Parameter, column.clone())
        .unwrap();
    inputs
        .add_column("m_column", "source-node", "z", column.clone())
        .unwrap();
    inputs.add_parameter("a_value", scalar).unwrap();
    (frame, column, inputs)
}

fn named_handles(frame: &Frame, column: ConnectedColumn) -> (Inputs, Inputs) {
    let mut table = Inputs::new();
    table.add_frame("table", "source-node", frame).unwrap();
    let mut list = Inputs::new();
    list.add_column("list", "source-node", "z", column).unwrap();
    (table, list)
}
