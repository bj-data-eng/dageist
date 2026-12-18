//! The controlled worker's frame, working-row, input and table scenarios.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::num::NonZeroU64;
use std::path::Path;
use std::time::Duration;

use dageist_engine_contract::wire::{
    ChunkAddress, ControlBody, ControlStream, ControlTransfer, Epoch, FrameKind, HandleKind,
    MAX_BLOCK_BYTES, RequestId, StoppableCall, StreamId, TransferRole, WireBlockStream, WireChunk,
    WireColumnDescription, WireColumnInfo, WireConnectedColumn, WireControl, WireDtype,
    WireEngineError, WireFileFormat, WireFirstValues, WireHandle, WireInput, WireInputDescription,
    WireInputKind, WireInputs, WireListOrigin, WireOperation, WireOrigin, WirePreview, WireQuery,
    WireQueryAnswer, WireReply, WireResult, WireScalar, WireSchema, WireTableMetadata,
    WireTableRef, WireWorkingRows,
};
use dageist_engine_contract::{Dtype, EngineError, Field, Scalar, ScalarValue, Schema};

use super::wire::*;
use crate::scenarios::*;

pub(crate) fn serve_parallel_retirement_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    native: bool,
) {
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    if native {
        assert!(matches!(
            read_request_opening(input, epoch, 1),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(1),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let first = if native { 2 } else { 1 };
    let WireOperation::Ask(WireQuery::ParseDate { date: string }) =
        read_request_opening(input, epoch, first)
    else {
        panic!("the earlier request stays pending");
    };
    assert_eq!(string, "earlier held request");
    fs::write(epoch_marker(root, "parallel-earlier-open", epoch), []).unwrap();
    let initiating = RequestId::new(first + 1).unwrap();
    let later = read_request_opening(input, epoch, initiating.get());
    if native {
        assert!(
            matches!(later, WireOperation::WorkingRows { frame: found, rows: 3 } if found == frame)
        );
    } else {
        assert!(
            matches!(later, WireOperation::Ask(WireQuery::ParseDate { date: string }) if string == "later deadline request")
        );
    }
    fs::write(epoch_marker(root, "parallel-later-open", epoch), []).unwrap();
    if native {
        wait_for_path(&epoch_marker(root, "parallel-publish-retirement", epoch));
        record_working_rows_event(root, initiating, "retiring reply");
        send_control(
            output,
            epoch,
            Some(initiating),
            ControlBody::Reply(WireReply::WorkingRows(WireResult::Engine(
                WireEngineError::from_model(&EngineError::cancelled("fixture exact WorkingRows")),
            ))),
        );
        observe_retiring_working_rows_input(input, root, initiating);
    } else {
        wait_for_path(&epoch_marker(root, "parallel-release", epoch));
    }
}

pub(crate) fn serve_held_opening_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    queued_stop: bool,
) {
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    if queued_stop {
        assert!(matches!(
            read_request_opening(input, epoch, 1),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(1),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let number = if queued_stop { 2 } else { 1 };
    let id = RequestId::new(number).unwrap();
    let control = read_control(input).expect("large opening announcement");
    assert_eq!((control.epoch(), control.request_id()), (epoch, Some(id)));
    let ControlBody::Transfer(metadata) = control.into_body() else {
        panic!("expected an actual large opening");
    };
    let (header, first_byte) = observe_started_request_chunk(input, metadata);
    fs::write(epoch_marker(root, "held-opening", epoch), []).unwrap();
    wait_for_path(&epoch_marker(root, "resume-opening", epoch));

    let mut payload = vec![0; header.payload_len()];
    payload[0] = first_byte;
    input.read_exact(&mut payload[1..]).unwrap();
    let mut transfer = ControlTransfer::new(epoch, id, metadata, TransferRole::Request).unwrap();
    assert!(
        transfer
            .push(&header.finish(payload).unwrap())
            .unwrap()
            .is_none()
    );
    let control = read_transfer_tail(input, &mut transfer);
    let ControlBody::Request(request) = control.into_body() else {
        panic!("completed large question");
    };
    let WireOperation::Ask(WireQuery::ParseDate { date: string }) = request.operation else {
        panic!("expected only the held question");
    };
    assert!(
        string.len() > FrameKind::Control.payload_limit()
            && string.ends_with(" end of controlled streamed text")
    );
    send_control(
        output,
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
            WireResult::Value(format!("{number}:held")),
        ))),
    );

    let next = RequestId::new(number + 1).unwrap();
    let operation = read_request_opening(input, epoch, next.get());
    if queued_stop {
        assert!(matches!(operation, WireOperation::Columns { frame: found } if found == frame));
        send_control(
            output,
            epoch,
            Some(next),
            ControlBody::Reply(WireReply::Columns(WireResult::Value(fixture_columns()))),
        );
        let released = read_control(input).expect("the original frame is released");
        assert_eq!((released.epoch(), released.request_id()), (epoch, None));
        assert!(
            matches!(released.into_body(), ControlBody::Release(handles) if handles == [frame])
        );
        fs::write(
            root.join("queued-stop-requests"),
            "1 scan\n2 held transfer\n3 columns\n",
        )
        .unwrap();
        fs::write(root.join("frame-releases"), "1\n").unwrap();
        fs::write(epoch_marker(root, "released-1", epoch), []).unwrap();
    } else {
        assert!(
            matches!(operation, WireOperation::Ask(WireQuery::ParseDate { date: string }) if string == "after expiry")
        );
        send_control(
            output,
            epoch,
            Some(next),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
                WireResult::Value("2:after expiry".to_owned()),
            ))),
        );
    }
    assert!(
        read_control(input).is_none(),
        "no stopped or expired request was written"
    );
}

pub(crate) fn serve_overlap_release_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    let marker = |name| epoch_marker(root, name, epoch);
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
    );

    let expect_date = |input: &mut _, number, expected: &str| {
        let WireOperation::Ask(WireQuery::ParseDate { date: string }) =
            read_request_opening(input, epoch, number)
        else {
            panic!("expected a date question at {number}");
        };
        assert_eq!(string, expected);
    };
    let send_date = |output: &mut _, number, string: &str| {
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
                WireResult::Value(format!("{number}:{string}")),
            ))),
        );
    };
    expect_date(input, 2, "held release anchor");
    fs::write(marker("release-anchor-open"), []).unwrap();
    expect_date(input, 3, "release progress");
    fs::write(marker("release-progress-open"), []).unwrap();

    let release = read_control(input).expect("release while requests remain active");
    assert_eq!(release.epoch(), epoch);
    assert_eq!(release.request_id(), None);
    assert!(matches!(release.into_body(), ControlBody::Release(handles) if handles == [frame]));
    fs::write(marker("overlap-release-observed"), []).unwrap();

    send_date(output, 3, "release progress");
    expect_date(input, 4, "later overlap");
    send_date(output, 4, "later overlap");
    wait_for_path(&marker("release-answer-anchor"));
    send_date(output, 2, "held release anchor");
    assert!(read_control(input).is_none());
}

pub(crate) fn serve_settled_credit_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    let marker = |name| epoch_marker(root, name, epoch);
    let scan = RequestId::new(1).unwrap();
    assert!(matches!(
        read_request_opening(input, epoch, scan.get()),
        WireOperation::Scan { .. }
    ));
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        Some(scan),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
    );

    let first = RequestId::new(2).unwrap();
    assert!(matches!(
        read_request_opening(input, epoch, first.get()),
        WireOperation::WorkingRows { frame: found, rows: 1 } if found == frame
    ));
    fs::write(marker("credit-first-open"), []).unwrap();
    let mut held = BTreeMap::new();
    for number in 3..=9 {
        let WireOperation::Ask(WireQuery::ParseDate { date: string }) =
            read_request_opening(input, epoch, number)
        else {
            panic!("expected a held question at {number}");
        };
        assert!(
            held.insert(string.clone(), RequestId::new(number).unwrap())
                .is_none()
        );
    }
    for index in 0..7 {
        assert!(held.contains_key(&format!("credit-held-{index}")));
    }
    fs::write(marker("credit-eight-open"), []).unwrap();
    wait_for_path(&marker("credit-answer-first"));

    let answer_and_settle = |input: &mut _, output: &mut _, id| {
        send_control(
            output,
            epoch,
            Some(id),
            ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(None))),
        );
        assert!(matches!(
            read_working_rows_control(input, epoch, id),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows
            }
        ));
    };
    // The next frame must be the first request's settlement. A ninth opening
    // arriving before this complete frame fails the exact epoch and ID check.
    answer_and_settle(input, output, first);

    let ninth = RequestId::new(10).unwrap();
    assert!(matches!(
        read_request_opening(input, epoch, ninth.get()),
        WireOperation::WorkingRows { frame: found, rows: 9 } if found == frame
    ));
    fs::write(marker("credit-ninth-open"), []).unwrap();
    answer_and_settle(input, output, ninth);
    wait_for_path(&marker("credit-answer-rest"));

    for (string, id) in held {
        let reply = WireReply::Ask(WireQueryAnswer::ParseDate(WireResult::Value(string)));
        send_control(output, epoch, Some(id), ControlBody::Reply(reply));
    }
    assert!(
        read_control(input).is_none(),
        "the client should now shut down"
    );
}

pub(crate) fn serve_frame_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    scenario: &str,
) {
    let mut next_request = 1;
    let mut next_token = 1;
    let mut live = BTreeMap::new();
    while let Some(control) = read_control(input) {
        assert_eq!(control.epoch(), epoch);
        let request_id = control.request_id();
        match control.into_body() {
            ControlBody::Release(handles) => {
                assert!(request_id.is_none());
                assert!(!handles.is_empty());
                let mut records = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(root.join("frame-releases"))
                    .unwrap();
                for handle in handles {
                    let token = active_resource_token(handle, epoch, handle.kind(), &live);
                    assert_eq!(live.remove(&token), Some(handle.kind()));
                    writeln!(records, "{token}").unwrap();
                    fs::write(epoch_marker(root, &format!("released-{token}"), epoch), []).unwrap();
                }
                drop(records);
                fs::write(epoch_marker(root, "release-observed", epoch), []).unwrap();
            }
            ControlBody::Transfer(metadata) if scenario == "frame-early-duplicate-column-grant" => {
                let id = request_id.expect("correlated column request");
                assert_eq!(id.get(), 2);
                assert_eq!(next_token, 2, "the preceding scan must issue token 1");
                let _ = observe_started_request_chunk(input, metadata);
                let handle = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::ConnectedColumn);
                let reply = WireReply::ReadColumn(WireResult::Value(WireConnectedColumn {
                    handle,
                    dtype: WireDtype::from_model(&Dtype::UInt16).unwrap(),
                }));
                send_control(output, epoch, Some(id), ControlBody::Reply(reply));
                fs::write(
                    epoch_marker(root, "duplicate-column-grant-flushed", epoch),
                    [],
                )
                .unwrap();
                wait_for_path(&epoch_marker(root, "release", epoch));
                return;
            }
            ControlBody::Request(request) => {
                let id = request_id.expect("correlated frame request");
                if scenario == "frame-stop-local" {
                    assert!(
                        id.get() >= next_request,
                        "never reuse an earlier request ID"
                    );
                    next_request = id.get();
                }
                assert_eq!(id.get(), next_request);
                next_request += 1;
                assert!(request.parent_document.is_none());
                assert!(request.remaining_ms > 0);
                if scenario.starts_with("frame-stop-") {
                    let event = match &request.operation {
                        WireOperation::Scan { .. } => "scan",
                        WireOperation::Schema { .. } => "schema",
                        WireOperation::Columns { .. } => "columns",
                        WireOperation::WorkingRows { .. } => "working",
                        WireOperation::RenderPreview { .. } => "preview",
                        _ => panic!("unexpected working-rows fixture operation"),
                    };
                    record_working_rows_event(root, id, event);
                }
                let reply = match request.operation {
                    WireOperation::Scan { path, format } => {
                        assert_eq!(format, WireFileFormat::Parquet);
                        let path = path.into_path().unwrap();
                        if path == Path::new(REJECTED_FRAME_PATH) {
                            let rejected = EngineError::request("fixture scan", "path rejected");
                            WireReply::Scan(WireResult::Rejected(WireEngineError::from_model(
                                &rejected,
                            )))
                        } else {
                            assert_eq!(path, Path::new(FRAME_PATH));
                            let token = if scenario == "frame-duplicate-token" {
                                1
                            } else {
                                next_token
                            };
                            next_token += 1;
                            live.insert(token, HandleKind::Frame);
                            let handle_epoch = if scenario == "frame-wrong-epoch" {
                                Epoch::new(epoch.get() + 1).unwrap()
                            } else {
                                epoch
                            };
                            let kind = if scenario == "frame-wrong-kind" {
                                HandleKind::Table
                            } else {
                                HandleKind::Frame
                            };
                            let handle = WireHandle::new(
                                handle_epoch,
                                NonZeroU64::new(token).unwrap(),
                                kind,
                            );
                            WireReply::Scan(WireResult::Value(handle))
                        }
                    }
                    WireOperation::Schema { frame } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        let schema = Schema::try_from_columns(vec![
                            Field::new("z", Dtype::UInt16),
                            Field::new("a", Dtype::List(Box::new(Dtype::Date))),
                        ])
                        .unwrap();
                        WireReply::Schema(WireResult::Value(
                            WireSchema::from_model(&schema).unwrap(),
                        ))
                    }
                    WireOperation::Columns { frame } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        WireReply::Columns(WireResult::Value(fixture_columns()))
                    }
                    WireOperation::WorkingRows { frame, rows } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        if scenario == "frame-stop-caller-retire" {
                            assert_eq!(rows, 3);
                            fs::write(epoch_marker(root, "held-working", epoch), []).unwrap();
                            observe_retiring_working_rows_input(input, root, id);
                            return;
                        }
                        if matches!(scenario, "frame-stop-active" | "frame-stop-late") {
                            let checkpoint = if scenario == "frame-stop-active" {
                                "before-working-checkpoint"
                            } else {
                                "after-working-checkpoint"
                            };
                            fs::write(epoch_marker(root, checkpoint, epoch), []).unwrap();
                            assert!(matches!(
                                read_working_rows_control(input, epoch, id),
                                ControlBody::Stop {
                                    call: StoppableCall::WorkingRows
                                }
                            ));
                            record_working_rows_event(root, id, "stop");
                            fs::write(
                                epoch_marker(root, "working-stop-observed", epoch),
                                format!("{}\n", id.get()),
                            )
                            .unwrap();
                        }
                        let reply = match (scenario, rows) {
                            ("frame-stop-active", 3) => WireResult::Value(None),
                            ("frame-stale" | "frame-stop-late" | "frame-stop-ordinary", 3) => {
                                let token = NonZeroU64::new(next_token).unwrap();
                                next_token += 1;
                                assert!(
                                    live.insert(token.get(), HandleKind::WorkingRows).is_none()
                                );
                                WireResult::Value(Some(WireWorkingRows {
                                    handle: WireHandle::new(epoch, token, HandleKind::WorkingRows),
                                    estimated_bytes: 4_096,
                                }))
                            }
                            ("frame-stop-ordinary", 2) => {
                                WireResult::Rejected(WireEngineError::from_model(
                                    &EngineError::request("fixture WorkingRows", "window rejected"),
                                ))
                            }
                            ("frame-stop-peer-cancel", 3) => {
                                WireResult::Engine(WireEngineError::from_model(
                                    &EngineError::cancelled("fixture WorkingRows"),
                                ))
                            }
                            ("frame-stop-peer-deadline", 3) => {
                                WireResult::Engine(WireEngineError::from_model(
                                    &EngineError::deadline_exceeded("fixture WorkingRows"),
                                ))
                            }
                            _ => panic!("unexpected working-rows bytes in {scenario}"),
                        };
                        let retiring = matches!(&reply, WireResult::Engine(_));
                        let event = if retiring { "retiring reply" } else { "reply" };
                        record_working_rows_event(root, id, event);
                        send_control(
                            output,
                            epoch,
                            Some(id),
                            ControlBody::Reply(WireReply::WorkingRows(reply)),
                        );
                        if retiring {
                            observe_retiring_working_rows_input(input, root, id);
                            return;
                        }
                        assert!(matches!(
                            read_working_rows_control(input, epoch, id),
                            ControlBody::Settle {
                                call: StoppableCall::WorkingRows
                            }
                        ));
                        record_working_rows_event(root, id, "settle");
                        continue;
                    }
                    WireOperation::RenderPreview { rows } => {
                        active_resource_token(rows, epoch, HandleKind::WorkingRows, &live);
                        WireReply::RenderPreview(WireResult::Value(WirePreview {
                            columns: fixture_columns(),
                            rows: vec![
                                vec![Some("7".to_owned()), None],
                                vec![Some("21".to_owned()), Some("[2026-01-01]".to_owned())],
                            ],
                        }))
                    }
                    WireOperation::ReadColumn { frame, column } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        assert_eq!(column, "z");
                        let token = NonZeroU64::new(next_token).unwrap();
                        next_token += 1;
                        assert!(
                            live.insert(token.get(), HandleKind::ConnectedColumn)
                                .is_none()
                        );
                        WireReply::ReadColumn(WireResult::Value(WireConnectedColumn {
                            handle: WireHandle::new(epoch, token, HandleKind::ConnectedColumn),
                            dtype: WireDtype::from_model(&Dtype::UInt16).unwrap(),
                        }))
                    }
                    WireOperation::ParseParameter {
                        dtype,
                        text: string,
                    } => {
                        assert_eq!(dtype, "Int128");
                        assert_eq!(string, FIXTURE_PARAMETER);
                        let parameter =
                            Scalar::new(Dtype::Int128, ScalarValue::Integer(i128::MAX)).unwrap();
                        WireReply::ParseParameter(WireResult::Value(
                            WireScalar::from_model(&parameter).unwrap(),
                        ))
                    }
                    WireOperation::DescribeInputs(inputs) => WireReply::DescribeInputs(
                        WireResult::Value(fixture_describe_inputs(inputs, epoch, &live, scenario)),
                    ),
                    WireOperation::LoadKeys {
                        directory,
                        key_column,
                        keys,
                    } => {
                        assert_eq!(
                            directory.into_path().unwrap(),
                            Path::new(WORKING_WINDOW_DIRECTORY)
                        );
                        assert_eq!(keys, TABLE_KEYS);
                        if key_column == "missing_key" {
                            let error = EngineError::request("fixture table", "missing key");
                            WireReply::LoadKeys(WireResult::Rejected(WireEngineError::from_model(
                                &error,
                            )))
                        } else {
                            assert_eq!(key_column, TABLE_KEY_COLUMN);
                            let token = if scenario == "frame-table-working-window-lower" {
                                1
                            } else {
                                next_token
                            };
                            next_token += 1;
                            let kind = if matches!(
                                scenario,
                                "frame-table-working-window-wrong-kind"
                                    | "frame-table-wrong-operation"
                            ) {
                                HandleKind::ParquetTable
                            } else {
                                HandleKind::Table
                            };
                            live.insert(token, kind);
                            let granted = WireResult::Value(WireHandle::new(
                                epoch,
                                NonZeroU64::new(token).unwrap(),
                                kind,
                            ));
                            if scenario == "frame-table-wrong-operation" {
                                WireReply::OpenParquet(granted)
                            } else {
                                WireReply::LoadKeys(granted)
                            }
                        }
                    }
                    WireOperation::OpenParquet { directory } => {
                        assert_eq!(directory.into_path().unwrap(), Path::new(STORED_DIRECTORY));
                        let token = if scenario == "frame-table-stored-reused" {
                            1
                        } else {
                            next_token
                        };
                        next_token += 1;
                        let kind = if scenario == "frame-table-stored-wrong-kind" {
                            HandleKind::Table
                        } else {
                            HandleKind::ParquetTable
                        };
                        let grant_epoch = if scenario == "frame-table-stored-wrong-epoch" {
                            Epoch::new(epoch.get() + 1).unwrap()
                        } else {
                            epoch
                        };
                        live.insert(token, kind);
                        WireReply::OpenParquet(WireResult::Value(WireHandle::new(
                            grant_epoch,
                            NonZeroU64::new(token).unwrap(),
                            kind,
                        )))
                    }
                    WireOperation::TableMetadata { table } => {
                        let metadata = table_fixture_metadata(table, epoch, &live);
                        if scenario == "frame-table-block-wrong-operation" {
                            send_control(output, epoch, Some(id), block_fixture_header(8, 2, 2));
                            wait_for_path(&epoch_marker(root, "release", epoch));
                            return;
                        }
                        WireReply::TableMetadata(WireResult::Value(metadata))
                    }
                    WireOperation::Block {
                        table,
                        offset,
                        length,
                        columns,
                    } => {
                        let dimensions =
                            block_fixture_dimensions(table, offset, length, &columns, epoch, &live);
                        if scenario == MIXED_BLOCK_SCENARIO {
                            assert_eq!(id.get(), 2);
                            let token = NonZeroU64::new(next_token).unwrap();
                            let frame = WireHandle::new(epoch, token, HandleKind::Frame);
                            assert!(live.insert(token.get(), HandleKind::Frame).is_none());
                            next_token += 1;
                            write_mixed_fixture_block(input, output, root, id, frame, dimensions);
                            next_request += 1;
                            continue;
                        }
                        if scenario == "frame-table-block-healthy" {
                            write_fixture_block(output, epoch, id, dimensions);
                            continue;
                        }
                        write_faulty_block(output, root, epoch, id, scenario);
                        return;
                    }

                    _ => panic!("unexpected frame fixture operation"),
                };
                if matches!(
                    (scenario, &reply),
                    ("frame-stale" | "frame-inputs-stale", WireReply::Schema(_))
                        | ("frame-table-stale", WireReply::TableMetadata(_))
                ) {
                    let wrong_request = RequestId::new(id.get() + 1).unwrap();
                    send_control(
                        output,
                        epoch,
                        Some(wrong_request),
                        ControlBody::Reply(reply),
                    );
                    wait_for_path(&epoch_marker(root, "release", epoch));
                    return;
                }
                send_control(output, epoch, Some(id), ControlBody::Reply(reply));
                if scenario == "frame-table-block-unsolicited" {
                    wait_for_path(&epoch_marker(root, "send-unsolicited-block", epoch));
                    send_control(
                        output,
                        epoch,
                        RequestId::new(id.get() + 1),
                        block_fixture_header(8, 2, 2),
                    );
                    wait_for_path(&epoch_marker(root, "release", epoch));
                    return;
                }
            }
            ControlBody::Stop {
                call: StoppableCall::WorkingRows,
            } => {
                fs::write(epoch_marker(root, "unexpected-working-stop", epoch), []).unwrap();
                if let Some(id) = request_id {
                    record_working_rows_event(root, id, "unexpected stop");
                }
                panic!("stop outside its active working-rows request");
            }
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            } => {
                fs::write(epoch_marker(root, "unexpected-working-settle", epoch), []).unwrap();
                if let Some(id) = request_id {
                    record_working_rows_event(root, id, "unexpected settle");
                }
                panic!("settlement outside its active working-rows request");
            }
            _ => panic!("unexpected frame fixture control"),
        }
    }
    if scenario == "frame-cache-idle" {
        fs::write(
            epoch_marker(root, "stdin-eof", epoch),
            live.len().to_string(),
        )
        .unwrap();
    }
}

pub(crate) fn record_working_rows_event(root: &Path, id: RequestId, event: &str) {
    let mut trace = OpenOptions::new()
        .append(true)
        .create(true)
        .open(root.join("working-rows-trace"))
        .unwrap();
    writeln!(trace, "{} {event}", id.get()).unwrap();
}

pub(crate) fn read_working_rows_control(
    input: &mut impl Read,
    epoch: Epoch,
    id: RequestId,
) -> ControlBody {
    let notice = read_control(input).expect("control for the active working-rows request");
    assert_eq!(notice.epoch(), epoch);
    assert_eq!(notice.request_id(), Some(id));
    notice.into_body()
}

pub(crate) fn observe_retiring_working_rows_input(
    input: &mut impl Read,
    root: &Path,
    id: RequestId,
) {
    if input
        .read(&mut [0])
        .expect("look for input after retiring working rows")
        != 0
    {
        record_working_rows_event(root, id, "unexpected after retirement");
    }
}

pub(crate) fn block_fixture_dimensions(
    table: WireTableRef,
    offset: u64,
    length: u64,
    columns: &[String],
    epoch: Epoch,
    live: &BTreeMap<u64, HandleKind>,
) -> (usize, usize, u8) {
    match table {
        WireTableRef::WorkingWindow(handle) => {
            active_resource_token(handle, epoch, HandleKind::Table, live);
            assert_eq!((offset, length), (7, 3));
            assert_eq!(columns, &["a", "z"]);
            (2, 2, 0xc3)
        }
        WireTableRef::Stored(handle) => {
            active_resource_token(handle, epoch, HandleKind::ParquetTable, live);
            assert_eq!((offset, length), (0, 9));
            assert!(columns.is_empty());
            (4, 3, 0x6a)
        }
    }
}

pub(crate) fn block_fixture_stream() -> StreamId {
    StreamId::new(0xb10c).unwrap()
}

pub(crate) fn block_fixture_header(length: u64, rows: usize, columns: usize) -> ControlBody {
    ControlBody::Reply(WireReply::Block(WireResult::Value(WireBlockStream::new(
        block_fixture_stream(),
        length,
        rows,
        columns,
        Duration::from_nanos(321),
    ))))
}

pub(crate) fn write_mixed_fixture_block(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    block: RequestId,
    frame: WireHandle,
    (rows, columns, first_byte): (usize, usize, u8),
) {
    let epoch = frame.epoch();
    let stream = block_fixture_stream();
    send_control(
        output,
        epoch,
        Some(block),
        block_fixture_header(1_125_000, rows, columns),
    );
    let first = WireChunk::encode(
        ChunkAddress::new(epoch, block, stream, 0),
        &vec![first_byte; 900_000],
    )
    .unwrap();
    write_frame(output, &first);
    fs::write(epoch_marker(root, MIXED_BLOCK_PREFIX, epoch), []).unwrap();

    let next = block.get() + 1;
    let WireOperation::Scan { path, format } = read_request_opening(input, epoch, next) else {
        panic!("the later opening must be a native frame scan");
    };
    assert_eq!(path.into_path().unwrap(), Path::new(FRAME_PATH));
    assert_eq!(format, WireFileFormat::Parquet);
    send_control(
        output,
        epoch,
        RequestId::new(next),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
    );

    wait_for_path(&epoch_marker(root, MIXED_FRAME_RETURNED, epoch));
    let last = WireChunk::encode(
        ChunkAddress::new(epoch, block, stream, 1),
        &vec![!first_byte; 225_000],
    )
    .unwrap();
    write_frame(output, &last);
}

pub(crate) fn write_fixture_block(
    output: &mut impl Write,
    epoch: Epoch,
    request: RequestId,
    (rows, columns, first_byte): (usize, usize, u8),
) {
    send_control(
        output,
        epoch,
        Some(request),
        block_fixture_header(1_125_000, rows, columns),
    );
    for (ordinal, length, byte) in [(0, 900_000, first_byte), (1, 225_000, !first_byte)] {
        let address = ChunkAddress::new(epoch, request, block_fixture_stream(), ordinal);
        let frame = WireChunk::encode(address, &vec![byte; length]).unwrap();
        write_frame(output, &frame);
    }
}

pub(crate) fn write_faulty_block(
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    scenario: &str,
) {
    let expected_length = match scenario {
        "frame-table-block-overrun" => 3,
        // One byte more than a block may hold.
        "frame-table-block-too-large" => MAX_BLOCK_BYTES + 1,
        _ => 8,
    };
    let rows = if scenario == "frame-table-block-wrong-rows" {
        4
    } else {
        2
    };
    let columns = if scenario == "frame-table-block-wrong-columns" {
        3
    } else {
        2
    };
    let reply = block_fixture_header(expected_length, rows, columns);
    if scenario == "frame-table-block-json" {
        hide_block_header_in_transfer(output, epoch, request, reply);
        wait_for_path(&epoch_marker(root, "release", epoch));
        return;
    }
    let reply_id = if scenario == "frame-table-block-wrong-request" {
        RequestId::new(request.get() + 1).unwrap()
    } else {
        request
    };
    send_control(output, epoch, Some(reply_id), reply);
    match scenario {
        "frame-table-block-wrong-request"
        | "frame-table-block-wrong-rows"
        | "frame-table-block-wrong-columns"
        | "frame-table-block-too-large" => {}
        "frame-table-block-wrong-kind" => {
            let control =
                WireControl::new(epoch, Some(request), block_fixture_header(8, 2, 2)).unwrap();
            let frame = control.encode().unwrap();
            assert!(frame.header().payload_len() > 0);
            output.write_all(&frame.header().encode()).unwrap();
            output.flush().unwrap();
        }
        _ => {
            let body_epoch = if scenario == "frame-table-block-wrong-body-epoch" {
                Epoch::new(epoch.get() + 1).unwrap()
            } else {
                epoch
            };
            let stream = if scenario == "frame-table-block-wrong-stream" {
                StreamId::new(block_fixture_stream().get() + 1).unwrap()
            } else {
                block_fixture_stream()
            };
            let ordinal = u32::from(scenario == "frame-table-block-wrong-order");
            let address = ChunkAddress::new(body_epoch, request, stream, ordinal);
            let frame = WireChunk::encode(address, b"data").unwrap();
            if scenario == "frame-table-block-truncated" {
                output.write_all(&frame.header().encode()).unwrap();
                output.write_all(&frame.payload()[..1]).unwrap();
                output.flush().unwrap();
                return;
            }
            write_frame(output, &frame);
            if scenario == "frame-table-block-underrun" {
                return;
            }
            if scenario == "frame-table-block-held" {
                fs::write(epoch_marker(root, "partial-block", epoch), []).unwrap();
            }
        }
    }
    wait_for_path(&epoch_marker(root, "release", epoch));
}

pub(crate) fn hide_block_header_in_transfer(
    output: &mut impl Write,
    epoch: Epoch,
    request: RequestId,
    reply: ControlBody,
) {
    let control = WireControl::new(epoch, Some(request), reply).unwrap();
    let mut json = control.encode().unwrap().payload().to_vec();
    // A direct Block result is small. JSON whitespace makes the same success
    // syntactically valid as a large transferred control, without changing it.
    json.resize(FrameKind::Control.payload_limit() + 1, b' ');
    let stream = StreamId::new(0xce).unwrap();
    send_control(
        output,
        epoch,
        Some(request),
        ControlBody::Transfer(ControlStream {
            stream,
            length: u64::try_from(json.len()).unwrap(),
            remaining_ms: None,
            role: TransferRole::Reply,
        }),
    );
    let reference = WireChunk::encode(ChunkAddress::new(epoch, request, stream, 0), b" ").unwrap();
    let capacity = FrameKind::BinaryChunk.payload_limit() - (reference.payload().len() - 1);
    for (ordinal, bytes) in json.chunks(capacity).enumerate() {
        let address = ChunkAddress::new(epoch, request, stream, u32::try_from(ordinal).unwrap());
        let frame = WireChunk::encode(address, bytes).unwrap();
        write_frame(output, &frame);
    }
}

pub(crate) fn table_fixture_metadata(
    table: WireTableRef,
    epoch: Epoch,
    live: &BTreeMap<u64, HandleKind>,
) -> WireTableMetadata {
    let (height, columns): (u64, &[(&str, &str, bool)]) = match table {
        WireTableRef::WorkingWindow(handle) => {
            active_resource_token(handle, epoch, HandleKind::Table, live);
            (4, &[("z", "str", false), ("a", "i64", true)])
        }
        WireTableRef::Stored(handle) => {
            active_resource_token(handle, epoch, HandleKind::ParquetTable, live);
            (
                41,
                &[
                    ("z", "u64", true),
                    ("a", "bool", false),
                    ("dates", "date", false),
                ],
            )
        }
    };
    WireTableMetadata {
        height,
        columns: columns
            .iter()
            .map(|&(name, dtype, numeric)| WireColumnInfo {
                name: name.to_owned(),
                dtype: dtype.to_owned(),
                numeric,
            })
            .collect(),
    }
}

pub(crate) fn fixture_describe_inputs(
    inputs: WireInputs,
    epoch: Epoch,
    live: &BTreeMap<u64, HandleKind>,
    scenario: &str,
) -> Vec<WireInputDescription> {
    let [parameter, list, alias, table]: [WireInput; 4] = inputs.0.try_into().unwrap();
    let WireInput::Value { name, value } = parameter else {
        panic!("expected the parameter first");
    };
    assert_eq!(name, "a_value");
    let value = value.into_model().unwrap();
    assert_eq!(value.dtype(), &Dtype::Int128);
    assert_eq!(value.value(), &ScalarValue::Integer(i128::MAX));
    let WireInput::List {
        name,
        origin: WireListOrigin::Column {
            node,
            column: field,
        },
        column,
    } = list
    else {
        panic!("expected the connected column before its alias");
    };
    assert_eq!(
        (name.as_str(), node.as_str(), field.as_str()),
        ("m_column", "source-node", "z")
    );
    assert_eq!(
        active_resource_token(column, epoch, HandleKind::ConnectedColumn, live),
        2
    );
    let WireInput::List {
        name,
        origin: WireListOrigin::Parameter,
        column: alias,
    } = alias
    else {
        panic!("expected a parameter-origin alias of the same list");
    };
    assert_eq!(name, "n_alias");
    assert_eq!(alias, column);
    let WireInput::Table { name, node, frame } = table else {
        panic!("expected the table last");
    };
    assert_eq!((name.as_str(), node.as_str()), ("z_table", "source-node"));
    assert_eq!(
        active_resource_token(frame, epoch, HandleKind::Frame, live),
        1
    );

    let list_kind = || WireInputKind::List {
        dtype: "u16".to_owned(),
        values: WireFirstValues {
            shown: vec![Some("7".to_owned()), None],
            more: 2,
        },
    };
    let mut reply = vec![
        WireInputDescription {
            name: "a_value".to_owned(),
            origin: WireOrigin::Parameter,
            kind: WireInputKind::Value {
                dtype: "i128".to_owned(),
                value: Some(FIXTURE_PARAMETER.to_owned()),
            },
        },
        WireInputDescription {
            name: "m_column".to_owned(),
            origin: WireOrigin::Column {
                node: "source-node".to_owned(),
                column: "z".to_owned(),
            },
            kind: list_kind(),
        },
        WireInputDescription {
            name: "n_alias".to_owned(),
            origin: WireOrigin::Parameter,
            kind: list_kind(),
        },
        WireInputDescription {
            name: "z_table".to_owned(),
            origin: WireOrigin::Node("source-node".to_owned()),
            kind: WireInputKind::Table(fixture_columns()),
        },
    ];
    match scenario {
        "frame-inputs-disordered" => reply.swap(0, 1),
        "frame-inputs-wrong-origin" => {
            reply[3].origin = WireOrigin::Node("another-node".to_owned())
        }
        "frame-inputs-wrong-role" => reply[0].kind = list_kind(),
        _ => {}
    }
    reply
}

pub(crate) fn fixture_columns() -> Vec<WireColumnDescription> {
    [("z", "u16"), ("a", "list[date]")]
        .into_iter()
        .map(|(name, dtype)| WireColumnDescription {
            name: name.to_owned(),
            dtype: dtype.to_owned(),
        })
        .collect()
}

pub(crate) fn active_resource_token(
    handle: WireHandle,
    epoch: Epoch,
    kind: HandleKind,
    live: &BTreeMap<u64, HandleKind>,
) -> u64 {
    assert_eq!(handle.epoch(), epoch);
    assert_eq!(handle.kind(), kind);
    let token = handle.token().get();
    assert_eq!(
        live.get(&token),
        Some(&kind),
        "unknown or released token {token}"
    );
    token
}
