//! Table reads, grants and Arrow block streams.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, ProtocolViolation, WorkerFailure};
use dageist_engine_contract::wire::{
    Capability, ChunkError, HandleKind, MAX_BLOCK_BYTES, ModelError, RequestId,
};
use dageist_engine_contract::{
    ColumnInfo, HandleError, HandleOwner, ParquetTable, RequestContext, Table, TableMetadata,
    TableRef, TimeZonePolicy,
};

use crate::scenarios::*;
use crate::support::*;

#[test]
fn table_reads_preserve_roles_and_release_last_clones() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    assert_eq!(
        initial.welcome.capabilities,
        [
            Capability::Questions,
            Capability::Frames,
            Capability::Tables
        ]
    );
    let frame = scan_fixture(&client);
    let refusal = question_rejection(client.load_keys(
        &context(CALL_BUDGET),
        Path::new(WORKING_WINDOW_DIRECTORY),
        "missing_key",
        TABLE_KEYS,
    ));
    assert!(refusal.is_invalid_request());

    let working_window = load_fixture_working_window(&client);
    let stored = open_fixture_stored(&client);
    let retained_working_window = working_window.clone();
    let retained_stored = stored.clone();
    drop((working_window, stored));
    let working_window_metadata = client
        .table_metadata(
            &context(CALL_BUDGET),
            TableRef::WorkingWindow(&retained_working_window),
        )
        .unwrap();
    assert_eq!(
        working_window_metadata,
        TableMetadata {
            height: 4,
            columns: vec![
                ColumnInfo {
                    name: "z".to_owned(),
                    data_type: "str".to_owned(),
                    numeric: false
                },
                ColumnInfo {
                    name: "a".to_owned(),
                    data_type: "i64".to_owned(),
                    numeric: true
                },
            ],
        }
    );
    let stored_metadata = client
        .table_metadata(&context(CALL_BUDGET), TableRef::Stored(&retained_stored))
        .unwrap();
    assert_eq!(
        stored_metadata,
        TableMetadata {
            height: 41,
            columns: vec![
                ColumnInfo {
                    name: "z".to_owned(),
                    data_type: "u64".to_owned(),
                    numeric: true
                },
                ColumnInfo {
                    name: "a".to_owned(),
                    data_type: "bool".to_owned(),
                    numeric: false
                },
                ColumnInfo {
                    name: "dates".to_owned(),
                    data_type: "date".to_owned(),
                    numeric: false
                },
            ],
        }
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert!(!fixture.0.join("frame-releases").exists());
    drop(retained_working_window);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    drop(retained_stored);
    wait_for_path(&epoch_marker(&fixture.0, "released-3", initial.epoch));
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "2\n3\n1\n"
    );
}

#[test]
fn table_capability_is_required() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    for error in [
        question_failure(client.load_keys(
            &context(CALL_BUDGET),
            Path::new(WORKING_WINDOW_DIRECTORY),
            TABLE_KEY_COLUMN,
            TABLE_KEYS,
        )),
        question_failure(client.open_parquet(&context(CALL_BUDGET), Path::new(STORED_DIRECTORY))),
    ] {
        assert!(matches!(
            worker_failure(&error).underlying(),
            WorkerFailure::TablesUnavailable
        ));
    }
    let frame = scan_fixture(&client);
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
}

#[test]
fn foreign_tables_never_start_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-healthy", TimeZonePolicy::Validate);
    let owner = HandleOwner::new();
    let working_window = Table::with_payload(&owner, ());
    let stored = ParquetTable::with_payload(&owner, ());
    for table in [
        TableRef::WorkingWindow(&working_window),
        TableRef::Stored(&stored),
    ] {
        let error = question_rejection(client.table_metadata(&context(CALL_BUDGET), table));
        assert!(matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<HandleError>()),
            Some(HandleError::ForeignOwner)
        ));
    }
    drop((working_window, stored));
    client.shutdown().unwrap();
    assert!(!fixture.0.join("launches").exists());
}

#[test]
fn stale_tables_never_restart_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-stale", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let working_window = load_fixture_working_window(&client);
    let stored = open_fixture_stored(&client);
    let error = question_failure(client.table_metadata(
        &context(CALL_BUDGET),
        TableRef::WorkingWindow(&working_window),
    ));
    let failure = worker_failure(&error);
    assert!(matches!(failure.underlying(), WorkerFailure::Protocol(_)));
    assert_eq!(failure.correlation(), Some((initial.epoch, None)));
    wait_for_worker_exit(&fixture, initial.epoch);
    for table in [
        TableRef::WorkingWindow(&working_window),
        TableRef::Stored(&stored),
    ] {
        let error = question_failure(client.table_metadata(&context(CALL_BUDGET), table));
        assert_stale_handle(&error, initial.epoch, "table");
    }
    drop((working_window, stored));
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
    assert!(!fixture.0.join("frame-releases").exists());
}

#[test]
fn malformed_table_grants_retire_generation() {
    for scenario in [
        "frame-table-working-window-wrong-kind",
        "frame-table-stored-wrong-kind",
        "frame-table-wrong-operation",
        "frame-table-stored-reused",
        "frame-table-working-window-lower",
        "frame-table-stored-wrong-epoch",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let frame = (scenario == "frame-table-working-window-lower").then(|| scan_fixture(&client));
        let prior_stored =
            (scenario == "frame-table-working-window-lower").then(|| open_fixture_stored(&client));
        let prior_working_window =
            (scenario == "frame-table-stored-reused").then(|| load_fixture_working_window(&client));
        let error = if matches!(
            scenario,
            "frame-table-working-window-wrong-kind"
                | "frame-table-wrong-operation"
                | "frame-table-working-window-lower"
        ) {
            question_failure(client.load_keys(
                &context(CALL_BUDGET),
                Path::new(WORKING_WINDOW_DIRECTORY),
                TABLE_KEY_COLUMN,
                TABLE_KEYS,
            ))
        } else {
            question_failure(
                client.open_parquet(&context(CALL_BUDGET), Path::new(STORED_DIRECTORY)),
            )
        };
        let failure = worker_failure(&error);
        assert!(
            matches!(
                (scenario, failure.underlying()),
                (
                    "frame-table-working-window-wrong-kind" | "frame-table-stored-wrong-kind",
                    WorkerFailure::Model(_)
                ) | (
                    "frame-table-wrong-operation",
                    WorkerFailure::Model(ModelError::Shape { .. })
                ) | (
                    "frame-table-stored-reused",
                    WorkerFailure::Protocol(ProtocolViolation::HandleTokenNotNew(
                        HandleKind::ParquetTable
                    ))
                ) | (
                    "frame-table-working-window-lower",
                    WorkerFailure::Protocol(ProtocolViolation::HandleTokenNotNew(
                        HandleKind::Table
                    ))
                ) | (
                    "frame-table-stored-wrong-epoch",
                    WorkerFailure::Protocol(ProtocolViolation::HandleFromOtherEpoch(
                        HandleKind::ParquetTable
                    ))
                )
            ),
            "{scenario}: {failure:?}"
        );
        let sent_id = match scenario {
            "frame-table-working-window-lower" => 3,
            "frame-table-stored-reused" => 2,
            _ => 1,
        };
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(sent_id)))
        );
        wait_for_worker_exit(&fixture, initial.epoch);
        drop((frame, prior_stored, prior_working_window));
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

#[test]
fn block_reads_preserve_roles_and_chunk_bytes() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-block-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let working_window = load_fixture_working_window(&client);
    let stored = open_fixture_stored(&client);
    let block = client
        .block(
            &context(CALL_BUDGET),
            TableRef::WorkingWindow(&working_window),
            7,
            3,
            &block_projection(),
        )
        .unwrap();
    assert_eq!((block.rows(), block.columns()), (2, 2));
    assert_block_bytes(block.ipc(), 0xc3);
    let block = client
        .block(&context(CALL_BUDGET), TableRef::Stored(&stored), 0, 9, &[])
        .unwrap();
    assert_eq!((block.rows(), block.columns()), (4, 3));
    assert_block_bytes(block.ipc(), 0x6a);
    assert_eq!(
        client
            .table_metadata(
                &context(CALL_BUDGET),
                TableRef::WorkingWindow(&working_window)
            )
            .unwrap()
            .height,
        4
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(working_window);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    drop(stored);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "1\n2\n"
    );
}

#[test]
fn mixed_arrow_waits_for_a_later_public_frame_grant() {
    struct CancelBlockOnExit<'a>(&'a RequestContext);

    impl Drop for CancelBlockOnExit<'_> {
        fn drop(&mut self) {
            self.0.cancel();
        }
    }

    let fixture = Fixture::new();
    let client = fixture.client(MIXED_BLOCK_SCENARIO, TimeZonePolicy::Validate);
    let initial = ready(&client);
    let working_window = load_fixture_working_window(&client);
    let request = context(MARKER_BUDGET + CALL_BUDGET);
    let (frame, block) = thread::scope(|scope| {
        let _cancel_on_exit = CancelBlockOnExit(&request);
        let block = scope.spawn(|| {
            client.block(
                &request,
                TableRef::WorkingWindow(&working_window),
                7,
                3,
                &block_projection(),
            )
        });
        wait_for_path(&epoch_marker(&fixture.0, MIXED_BLOCK_PREFIX, initial.epoch));

        let frame = scan_fixture(&client);
        assert!(
            !block.is_finished(),
            "the direct Frame grant must return while the Arrow body is incomplete"
        );
        fs::write(
            epoch_marker(&fixture.0, MIXED_FRAME_RETURNED, initial.epoch),
            [],
        )
        .unwrap();
        (frame, block.join().unwrap().unwrap())
    });

    assert_eq!((block.rows(), block.columns()), (2, 2));
    assert_block_bytes(block.ipc(), 0xc3);
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    drop(working_window);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].epoch, initial.epoch);
    assert_exited(&fixture, &launches[0]);
}

fn assert_block_bytes(bytes: &[u8], first_byte: u8) {
    assert_eq!(bytes.len(), 1_125_000);
    let (first, second) = bytes.split_at(900_000);
    assert!(first.iter().all(|&byte| byte == first_byte));
    assert!(second.iter().all(|&byte| byte == !first_byte));
}

#[test]
fn partial_blocks_observe_context_stop() {
    for cancel in [true, false] {
        let fixture = Fixture::new();
        let client = fixture.client("frame-table-block-held", TimeZonePolicy::Validate);
        let initial = ready(&client);
        let working_window = load_fixture_working_window(&client);
        let budget = if cancel {
            CALL_BUDGET
        } else {
            Duration::from_secs(2)
        };
        let request = context(budget);
        thread::scope(|scope| {
            let active = scope.spawn(|| {
                client.block(
                    &request,
                    TableRef::WorkingWindow(&working_window),
                    7,
                    3,
                    &block_projection(),
                )
            });
            wait_for_path(&epoch_marker(&fixture.0, "partial-block", initial.epoch));
            assert!(Instant::now() < request.deadline());
            if cancel {
                request.cancel();
            }
            let error = question_failure(active.join().unwrap());
            if cancel {
                assert!(error.is_cancelled());
            } else {
                assert!(error.is_deadline_exceeded());
            }
        });
        wait_for_worker_exit(&fixture, initial.epoch);
        drop(working_window);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

#[test]
fn malformed_block_streams_retire_generation() {
    for scenario in [
        "frame-table-block-wrong-request",
        "frame-table-block-wrong-body-epoch",
        "frame-table-block-wrong-stream",
        "frame-table-block-wrong-order",
        "frame-table-block-wrong-kind",
        "frame-table-block-overrun",
        "frame-table-block-too-large",
        "frame-table-block-underrun",
        "frame-table-block-truncated",
        "frame-table-block-wrong-rows",
        "frame-table-block-wrong-columns",
        "frame-table-block-json",
        "frame-table-block-wrong-operation",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let working_window = load_fixture_working_window(&client);
        let request = context(CALL_BUDGET);
        let error = if scenario == "frame-table-block-wrong-operation" {
            question_failure(
                client.table_metadata(&request, TableRef::WorkingWindow(&working_window)),
            )
        } else {
            question_failure(client.block(
                &request,
                TableRef::WorkingWindow(&working_window),
                7,
                3,
                &block_projection(),
            ))
        };
        let failure = worker_failure(&error);
        let request_id = if scenario == "frame-table-block-wrong-request" {
            None
        } else {
            RequestId::new(2)
        };
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, request_id)),
            "{scenario}"
        );
        assert!(
            matches!(
                (scenario, failure.underlying()),
                (
                    "frame-table-block-wrong-request",
                    WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply)
                ) | (
                    "frame-table-block-wrong-operation",
                    WorkerFailure::Protocol(ProtocolViolation::BlockReplyWithoutBlockRequest)
                ) | (
                    "frame-table-block-json",
                    WorkerFailure::Protocol(ProtocolViolation::DirectBlockHeader)
                ) | (
                    "frame-table-block-wrong-rows" | "frame-table-block-wrong-columns",
                    WorkerFailure::Model(ModelError::Shape {
                        model: "block dimensions",
                        ..
                    })
                ) | (
                    "frame-table-block-wrong-stream"
                        | "frame-table-block-wrong-order"
                        | "frame-table-block-wrong-body-epoch",
                    WorkerFailure::Protocol(ProtocolViolation::BlockChunkOutOfOrder)
                ) | (
                    "frame-table-block-wrong-kind",
                    WorkerFailure::BlockChunk(ChunkError::WrongKind)
                ) | (
                    "frame-table-block-overrun",
                    WorkerFailure::BlockOverrun {
                        expected: 3,
                        attempted: 4
                    }
                ) | (
                    "frame-table-block-too-large",
                    WorkerFailure::Model(ModelError::BlockTooLarge {
                        maximum: MAX_BLOCK_BYTES,
                        ..
                    })
                ) | (
                    "frame-table-block-underrun",
                    WorkerFailure::BlockIncomplete {
                        expected: 8,
                        received: 4,
                        cause: None
                    }
                ) | (
                    "frame-table-block-truncated",
                    WorkerFailure::BlockIncomplete {
                        expected: 8,
                        received: 0,
                        cause: Some(_)
                    }
                )
            ),
            "{scenario}: {failure:?}"
        );
        assert!(
            Instant::now() < request.deadline(),
            "{scenario}: caller deadline is still live"
        );
        wait_for_worker_exit(&fixture, initial.epoch);
        drop(working_window);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

#[test]
fn unsolicited_block_does_not_claim_a_reply() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-block-unsolicited", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let working_window = load_fixture_working_window(&client);
    fs::write(
        epoch_marker(&fixture.0, "send-unsolicited-block", initial.epoch),
        [],
    )
    .unwrap();
    wait_for_worker_exit(&fixture, initial.epoch);
    let error = question_failure(client.table_metadata(
        &context(CALL_BUDGET),
        TableRef::WorkingWindow(&working_window),
    ));
    assert_stale_handle(&error, initial.epoch, "table");
    drop(working_window);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
}

fn block_projection() -> [String; 2] {
    ["a".to_owned(), "z".to_owned()]
}

fn load_fixture_working_window(client: &EngineClient) -> Table {
    client
        .load_keys(
            &context(CALL_BUDGET),
            Path::new(WORKING_WINDOW_DIRECTORY),
            TABLE_KEY_COLUMN,
            TABLE_KEYS,
        )
        .unwrap()
}

fn open_fixture_stored(client: &EngineClient) -> ParquetTable {
    client
        .open_parquet(&context(CALL_BUDGET), Path::new(STORED_DIRECTORY))
        .unwrap()
}
