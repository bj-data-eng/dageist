use std::future::poll_fn;
use std::num::NonZeroU64;
use std::sync::atomic::Ordering;
use std::task::Poll;
use std::time::Duration;

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    CompatibilityDigest, ControlBody, HandleKind, Hello, ModelError, PROTOCOL_VERSION,
    TransferError, TransferRole, WireBlockStream, WireDecision, WireDocumentExecution,
    WireDocumentMode, WireFrame, WireHandle, WireNativeOutcome, WireNativeStep, WireOperation,
    WireQueryAnswer, WireReply, WireRequest, WireResult, WireStepId, WireStepRefusal, WireStepRows,
    WireTableRef, WireWalkTurn,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::document::{decision_stream, validate_document_preview, validate_document_report};
use super::reader::{read_frame, read_reply};
use super::writer::{write_frame, write_frames};
use super::*;
use crate::ProtocolViolation;
use crate::request::{CALL_CAPACITY, WriteClaim};

fn reply_scope(epoch: u64, id: u64) -> ReplyScope {
    ReplyScope {
        epoch: Epoch::new(epoch).unwrap(),
        id: RequestId::new(id).unwrap(),
    }
}

fn reply_state() -> Arc<CallState> {
    Arc::new(CallState::new(
        std::time::Instant::now() + Duration::from_secs(5),
    ))
}

fn block_operation(epoch: Epoch) -> WireOperation {
    WireOperation::Block {
        table: WireTableRef::WorkingWindow(WireHandle::new(
            epoch,
            NonZeroU64::new(1).unwrap(),
            HandleKind::Table,
        )),
        offset: 0,
        length: 1,
        columns: vec!["value".to_owned()],
    }
}

async fn read_direct_reply(
    expectations: &ReplyExpectations,
    epoch: Epoch,
    scope: ReplyScope,
) -> Result<Option<Incoming>, WorkerFailure> {
    let frame = WireControl::new(
        scope.epoch,
        Some(scope.id),
        ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
            WireResult::Value(String::new()),
        ))),
    )
    .unwrap()
    .encode()
    .unwrap();
    let (mut sender, mut reader) = tokio::io::duplex(1024);
    sender.write_all(&frame.header().encode()).await.unwrap();
    sender.write_all(frame.payload()).await.unwrap();
    read_reply(&mut reader, expectations, epoch).await
}

async fn write_duplex_frame(sender: &mut tokio::io::DuplexStream, frame: &WireFrame) {
    sender.write_all(&frame.header().encode()).await.unwrap();
    sender.write_all(frame.payload()).await.unwrap();
}

#[tokio::test]
async fn direct_reply_publishes_before_another_blocks_final_chunk() {
    use dageist_engine_contract::wire::{ChunkAddress, WireChunk, WireQuery, WireQueryAnswer};

    let block = reply_scope(7, 2);
    let later = reply_scope(7, 9);
    let arrow = StreamId::new(4).unwrap();
    let expectations = ReplyExpectations::default();
    let block_state = reply_state();
    let later_state = reply_state();
    let reserved_block = expectations
        .reserve(
            block,
            Arc::clone(&block_state),
            &block_operation(block.epoch),
        )
        .unwrap();
    let _reserved_later = expectations
        .reserve(
            later,
            Arc::clone(&later_state),
            &WireOperation::Ask(WireQuery::ParseDate {
                date: "requested".to_owned(),
            }),
        )
        .unwrap();
    block_state.claim(None).unwrap();
    later_state.claim(None).unwrap();

    let header = WireControl::new(
        block.epoch,
        Some(block.id),
        ControlBody::Reply(WireReply::Block(WireResult::Value(WireBlockStream::new(
            arrow,
            6,
            1,
            1,
            Duration::from_nanos(123),
        )))),
    )
    .unwrap()
    .encode()
    .unwrap();
    let first =
        WireChunk::encode(ChunkAddress::new(block.epoch, block.id, arrow, 0), b"ab").unwrap();
    let direct = WireControl::new(
        later.epoch,
        Some(later.id),
        ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
            WireResult::Value("interleaved date".to_owned()),
        ))),
    )
    .unwrap()
    .encode()
    .unwrap();
    let (mut sender, mut input) = tokio::io::duplex(1024);
    for frame in [&header, &first, &direct] {
        write_duplex_frame(&mut sender, frame).await;
    }

    let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
    let early = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
        .await
        .expect("the direct reply cannot wait for the terminal Arrow chunk")
        .expect("a claimed direct reply can interrupt the Arrow body")
        .expect("the direct reply is present");
    let Incoming::Control(control) = early else {
        panic!("the second request publishes first");
    };
    assert_eq!(control.epoch(), later.epoch);
    assert_eq!(control.request_id(), Some(later.id));
    let ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(WireResult::Value(string)))) =
        control.into_body()
    else {
        panic!("the direct reply keeps its operation");
    };
    assert_eq!(string, "interleaved date");
    assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
    assert!(expectations.open(later).is_err());

    // A's final chunk is unavailable until B has actually been published.
    let last =
        WireChunk::encode(ChunkAddress::new(block.epoch, block.id, arrow, 1), b"cdef").unwrap();
    write_duplex_frame(&mut sender, &last).await;
    let finished = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
        .await
        .expect("the first request resumes after the direct reply")
        .expect("the first request still owns its Arrow body")
        .expect("the complete Arrow block is present");
    let Incoming::Block {
        epoch,
        id,
        block: received,
    } = finished
    else {
        panic!("the last chunk completes the original block");
    };
    assert_eq!((epoch, id), (block.epoch, block.id));
    let received = received.into_model();
    assert_eq!(
        (received.rows(), received.columns(), received.ipc()),
        (1, 1, b"abcdef".as_slice())
    );
    assert_eq!(reserved_block.unfinished_block(), None);
}

fn promised_date_question() -> WireOperation {
    use dageist_engine_contract::wire::WireQuery;

    WireOperation::Ask(WireQuery::ParseDate {
        date: "requested".to_owned(),
    })
}

fn duplex_date_reply(scope: ReplyScope) -> WireFrame {
    use dageist_engine_contract::wire::WireQueryAnswer;

    WireControl::new(
        scope.epoch,
        Some(scope.id),
        ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
            WireResult::Value("interleaved date".to_owned()),
        ))),
    )
    .unwrap()
    .encode()
    .unwrap()
}

fn duplex_block_header(scope: ReplyScope, stream: StreamId) -> WireFrame {
    WireControl::new(
        scope.epoch,
        Some(scope.id),
        ControlBody::Reply(WireReply::Block(WireResult::Value(WireBlockStream::new(
            stream,
            6,
            1,
            1,
            Duration::from_nanos(123),
        )))),
    )
    .unwrap()
    .encode()
    .unwrap()
}

async fn start_duplex_block(
    sender: &mut tokio::io::DuplexStream,
    scope: ReplyScope,
    stream: StreamId,
) {
    use dageist_engine_contract::wire::{ChunkAddress, WireChunk};

    write_duplex_frame(sender, &duplex_block_header(scope, stream)).await;
    let first =
        WireChunk::encode(ChunkAddress::new(scope.epoch, scope.id, stream, 0), b"ab").unwrap();
    write_duplex_frame(sender, &first).await;
}

fn reserve_duplex_block(expectations: &ReplyExpectations, block: ReplyScope) -> ReplyReservation {
    let state = reply_state();
    let reservation = expectations
        .reserve(block, Arc::clone(&state), &block_operation(block.epoch))
        .unwrap();
    state.claim(None).unwrap();
    reservation
}

#[tokio::test]
async fn interleaved_reply_rejects_a_forged_epoch_or_request() {
    for forged in [reply_scope(8, 9), reply_scope(7, 10)] {
        let block = reply_scope(7, 2);
        let later = reply_scope(7, 9);
        let arrow = StreamId::new(4).unwrap();
        let expectations = ReplyExpectations::default();
        let reserved_block = reserve_duplex_block(&expectations, block);
        let later_state = reply_state();
        let _reserved_later = expectations
            .reserve(later, Arc::clone(&later_state), &promised_date_question())
            .unwrap();
        later_state.claim(None).unwrap();

        let (mut sender, mut input) = tokio::io::duplex(1024);
        start_duplex_block(&mut sender, block, arrow).await;
        write_duplex_frame(&mut sender, &duplex_date_reply(forged)).await;
        let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
        let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .unwrap()
        else {
            panic!("an unreserved direct reply must not be published");
        };
        assert!(matches!(
            error.underlying(),
            WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply)
        ));
        assert_eq!(error.correlation(), Some((block.epoch, None)));
        assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
    }
}

#[tokio::test]
async fn truncation_after_a_direct_interruption_keeps_the_block_scope() {
    let block = reply_scope(7, 2);
    let later = reply_scope(7, 9);
    let expectations = ReplyExpectations::default();
    let reserved_block = reserve_duplex_block(&expectations, block);
    let later_state = reply_state();
    let _reserved_later = expectations
        .reserve(later, Arc::clone(&later_state), &promised_date_question())
        .unwrap();
    later_state.claim(None).unwrap();

    let (mut sender, mut input) = tokio::io::duplex(1024);
    start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
    write_duplex_frame(&mut sender, &duplex_date_reply(later)).await;
    let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(3), reader.next_reply()).await.unwrap().unwrap(),
        Some(Incoming::Control(control)) if control.epoch() == later.epoch && control.request_id() == Some(later.id)
    ));
    drop(sender);
    let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
        .await
        .unwrap()
    else {
        panic!("Arrow EOF cannot publish a partial block");
    };
    assert!(matches!(
        error.underlying(),
        WorkerFailure::BlockIncomplete {
            expected: 6,
            received: 2,
            cause: None
        }
    ));
    assert_eq!(error.correlation(), Some((block.epoch, Some(block.id))));
    assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
}

#[tokio::test]
async fn interleaved_invalid_truncation_preserves_frame_attribution() {
    use dageist_engine_contract::wire::{ChunkAddress, WireChunk};

    for tail in ["clean EOF", "partial BinaryChunk", "partial Control"] {
        let block = reply_scope(7, 2);
        let later = reply_scope(7, 9);
        let arrow = StreamId::new(4).unwrap();
        let expectations = ReplyExpectations::default();
        let reserved_block = reserve_duplex_block(&expectations, block);
        let later_state = reply_state();
        let _reserved_later = expectations
            .reserve(later, Arc::clone(&later_state), &promised_date_question())
            .unwrap();
        later_state.claim(None).unwrap();

        let (mut sender, mut input) = tokio::io::duplex(1024);
        start_duplex_block(&mut sender, block, arrow).await;
        let next_frame = match tail {
            "clean EOF" => None,
            "partial BinaryChunk" => Some(
                WireChunk::encode(ChunkAddress::new(block.epoch, block.id, arrow, 1), b"cdef")
                    .unwrap(),
            ),
            "partial Control" => Some(duplex_date_reply(later)),
            _ => unreachable!(),
        };
        if let Some(frame) = next_frame {
            assert!(frame.payload().len() > 1);
            sender.write_all(&frame.header().encode()).await.unwrap();
            sender.write_all(&frame.payload()[..1]).await.unwrap();
        }
        drop(sender);

        let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
        let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .unwrap()
        else {
            panic!("{tail} cannot publish an incomplete result");
        };
        match tail {
            "clean EOF" => {
                assert!(matches!(
                    error.underlying(),
                    WorkerFailure::BlockIncomplete {
                        expected: 6,
                        received: 2,
                        cause: None,
                    }
                ));
                assert_eq!(error.correlation(), Some((block.epoch, Some(block.id))));
            }
            "partial BinaryChunk" => {
                assert!(matches!(
                    error.underlying(),
                    WorkerFailure::BlockIncomplete {
                        expected: 6,
                        received: 2,
                        cause: Some(_),
                    }
                ));
                assert_eq!(error.correlation(), Some((block.epoch, Some(block.id))));
            }
            "partial Control" => {
                assert!(
                    matches!(error.underlying(), WorkerFailure::Io("read worker frame payload", cause)
                    if cause.kind() == std::io::ErrorKind::UnexpectedEof),
                    "unexpected Control attribution: {error:?}"
                );
                assert_eq!(error.correlation(), Some((block.epoch, None)));
            }
            _ => unreachable!(),
        }
        assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
    }
}

#[tokio::test]
async fn interleaved_invalid_direct_role_is_scoped_to_the_other_claim() {
    use dageist_engine_contract::wire::{ModelError, WireEngineError, WireSchema};
    use dageist_engine_contract::{EngineError, Schema};

    let block = reply_scope(7, 2);
    let later = reply_scope(7, 9);
    let empty_schema = Schema::try_from_columns(vec![]).unwrap();
    for (operation, reply) in [
        (
            promised_date_question(),
            WireReply::Block(WireResult::Rejected(WireEngineError::from_model(
                &EngineError::request("fixture block", "rejected"),
            ))),
        ),
        (
            block_operation(later.epoch),
            WireReply::Schema(WireResult::Value(
                WireSchema::from_model(&empty_schema).unwrap(),
            )),
        ),
    ] {
        let expectations = ReplyExpectations::default();
        let reserved_block = reserve_duplex_block(&expectations, block);
        let later_state = reply_state();
        let _reserved_later = expectations
            .reserve(later, Arc::clone(&later_state), &operation)
            .unwrap();
        later_state.claim(None).unwrap();
        let frame = WireControl::new(later.epoch, Some(later.id), ControlBody::Reply(reply))
            .unwrap()
            .encode()
            .unwrap();
        let (mut sender, mut input) = tokio::io::duplex(1024);
        start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
        write_duplex_frame(&mut sender, &frame).await;

        let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
        let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .unwrap()
        else {
            panic!("an interleaved terminal must match the operation of its own claim");
        };
        assert!(matches!(
            error.underlying(),
            WorkerFailure::Model(ModelError::Shape {
                model: "engine reply",
                expected: "the requested operation",
            })
        ));
        assert_eq!(error.correlation(), Some((later.epoch, Some(later.id))));
        assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
    }
}

#[tokio::test]
async fn transfer_expiry_during_a_block_requires_its_own_written_stream() {
    let transfer = StreamId::new(5).unwrap();
    let wrong = StreamId::new(6).unwrap();
    for (claim, notice, accepted) in [
        (Some(transfer), transfer, true),
        (Some(transfer), wrong, false),
        (None, transfer, false),
    ] {
        let block = reply_scope(7, 2);
        let later = reply_scope(7, 9);
        let expectations = ReplyExpectations::default();
        let reserved_block = reserve_duplex_block(&expectations, block);
        let later_state = reply_state();
        let _reserved_later = expectations
            .reserve(later, Arc::clone(&later_state), &promised_date_question())
            .unwrap();
        later_state.claim(claim).unwrap();
        let expiry = WireControl::new(
            later.epoch,
            Some(later.id),
            ControlBody::TransferExpired { stream: notice },
        )
        .unwrap()
        .encode()
        .unwrap();

        let (mut sender, mut input) = tokio::io::duplex(1024);
        start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
        write_duplex_frame(&mut sender, &expiry).await;
        let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
        let result = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .unwrap();
        if accepted {
            let Some(Incoming::Control(control)) = result.unwrap() else {
                panic!("the original transfer expiry is published before Arrow finishes");
            };
            assert_eq!(control.epoch(), later.epoch);
            assert_eq!(control.request_id(), Some(later.id));
            assert!(
                matches!(control.into_body(), ControlBody::TransferExpired { stream } if stream == transfer)
            );
        } else {
            let Err(error) = result else {
                panic!("expiry belongs only to the written transfer");
            };
            assert_eq!(error.correlation(), Some((later.epoch, Some(later.id))));
            assert!(matches!(
                error.underlying(),
                WorkerFailure::Protocol(ProtocolViolation::ExpiryForUnwrittenStream)
            ));
        }
        assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
    }
}

#[tokio::test]
async fn direct_interruptions_cannot_start_another_stream_or_request() {
    use dageist_engine_contract::wire::{ControlStream, WireRequest};

    let block = reply_scope(7, 2);
    let later = reply_scope(7, 9);
    let second_arrow = StreamId::new(7).unwrap();
    let request = WireControl::new(
        later.epoch,
        Some(later.id),
        ControlBody::Request(WireRequest {
            remaining_ms: 5,
            parent_document: None,
            operation: promised_date_question(),
        }),
    )
    .unwrap()
    .encode()
    .unwrap();
    let transfer = WireControl::new(
        later.epoch,
        Some(later.id),
        ControlBody::Transfer(ControlStream {
            stream: second_arrow,
            length: 8 * 1024 * 1024 + 1,
            remaining_ms: None,
            role: TransferRole::Reply,
        }),
    )
    .unwrap()
    .encode()
    .unwrap();
    let second_block = duplex_block_header(later, second_arrow);
    for (operation, frame, reason) in [
        (
            promised_date_question(),
            request,
            ProtocolViolation::DirectReplyDuringBlock,
        ),
        (
            promised_date_question(),
            transfer,
            ProtocolViolation::DirectReplyDuringBlock,
        ),
        (
            block_operation(later.epoch),
            second_block,
            ProtocolViolation::RepeatedBlockReply,
        ),
    ] {
        let expectations = ReplyExpectations::default();
        let reserved_block = reserve_duplex_block(&expectations, block);
        let later_state = reply_state();
        let _reserved_later = expectations
            .reserve(later, Arc::clone(&later_state), &operation)
            .unwrap();
        later_state.claim(None).unwrap();

        let (mut sender, mut input) = tokio::io::duplex(1024);
        start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
        write_duplex_frame(&mut sender, &frame).await;
        let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
        let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .unwrap()
        else {
            panic!("the second request cannot open a stream or send a request here");
        };
        assert!(
            matches!(error.underlying(), WorkerFailure::Protocol(violation) if *violation == reason)
        );
        assert_eq!(error.correlation(), Some((later.epoch, Some(later.id))));
        assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
    }
}

#[tokio::test]
async fn opening_stop_and_settle_receipts_keep_the_exact_wire_scope_and_role() {
    let scope = reply_scope(7, 12);
    let state = reply_state();
    let frame = WireHandle::new(scope.epoch, NonZeroU64::new(4).unwrap(), HandleKind::Frame);
    let request = Arc::new(
        PreparedRequest::new(scope, WireOperation::WorkingRows { frame, rows: 3 }).unwrap(),
    );
    let expectations = ReplyExpectations::default();
    let _reservation = expectations
        .reserve(request.scope(), Arc::clone(&state), request.operation())
        .unwrap();
    let (mut output, mut peer) = tokio::io::duplex(1024);

    let opened = write_frame(
        &mut output,
        Outgoing::Operation {
            request: Arc::clone(&request),
            state: Arc::clone(&state),
        },
    )
    .await
    .unwrap();
    assert_eq!(opened, WriteReceipt::Open(scope));
    assert!(state.may_have_written());
    let sent = read_frame(&mut peer, ExpectedFrame::Control)
        .await
        .map_err(FrameReadError::into_failure)
        .unwrap()
        .unwrap();
    let control = WireControl::decode(&sent).unwrap();
    assert_eq!(
        (control.epoch(), control.request_id()),
        (scope.epoch, Some(scope.id))
    );
    assert!(matches!(
        control.body(),
        ControlBody::Request(WireRequest { operation: WireOperation::WorkingRows { frame: actual, rows: 3 }, .. })
            if *actual == frame
    ));

    let working_rows = StoppableCall::WorkingRows;
    for signal in [
        CallSignal::Stop(working_rows),
        CallSignal::Settle(working_rows),
    ] {
        let receipt = write_frame(
            &mut output,
            Outgoing::Signal {
                request: Arc::clone(&request),
                state: Arc::clone(&state),
                signal,
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt, WriteReceipt::Signal(scope, signal));
        let sent = read_frame(&mut peer, ExpectedFrame::Control)
            .await
            .map_err(FrameReadError::into_failure)
            .unwrap()
            .unwrap();
        let control = WireControl::decode(&sent).unwrap();
        assert_eq!(
            (control.epoch(), control.request_id()),
            (scope.epoch, Some(scope.id))
        );
        assert!(matches!(
            (signal, control.body()),
            (
                CallSignal::Stop(_),
                ControlBody::Stop {
                    call: StoppableCall::WorkingRows
                }
            ) | (
                CallSignal::Settle(_),
                ControlBody::Settle {
                    call: StoppableCall::WorkingRows
                }
            )
        ));
        assert!(receipt.require(opened, "opening receipt").is_err());
    }

    assert!(
        WriteReceipt::Signal(scope, CallSignal::Settle(working_rows))
            .require(
                WriteReceipt::Signal(reply_scope(7, 13), CallSignal::Settle(working_rows)),
                "settlement receipt"
            )
            .is_err()
    );
}

#[tokio::test]
async fn writer_waits_for_an_occupied_command_slot() {
    let hello = || {
        Outgoing::Control(
            WireControl::new(
                Epoch::new(1).unwrap(),
                None,
                ControlBody::Hello(Hello {
                    version: PROTOCOL_VERSION,
                    compatibility: CompatibilityDigest::from_bytes([0; 32]),
                    time_zone_policy: TimeZonePolicy::Validate,
                }),
            )
            .unwrap(),
        )
    };
    let (mailbox, mut commands) = mpsc::channel(1);
    let (completion, abandoned) = oneshot::channel();
    mailbox
        .send(Write {
            outgoing: hello(),
            completion,
        })
        .await
        .ok()
        .unwrap();
    drop(abandoned);

    let next = WorkerWriter(mailbox).send(hello());
    tokio::pin!(next);
    poll_fn(|context| {
        assert!(next.as_mut().poll(context).is_pending());
        Poll::Ready(())
    })
    .await;

    drop(commands.recv().await.unwrap());
    let release = async {
        let command = commands.recv().await.unwrap();
        assert!(
            command
                .completion
                .send(Ok(WriteReceipt::Hello(Epoch::new(1).unwrap())))
                .is_ok()
        );
    };
    let (written, ()) = tokio::join!(next, release);
    assert_eq!(
        written.unwrap(),
        WriteReceipt::Hello(Epoch::new(1).unwrap())
    );
}
#[tokio::test]
async fn child_transfer_requires_the_claimed_lookup_and_its_exact_live_turn() {
    use dageist_engine_contract::wire::{
        ControlStream, HandleKind, WireDocumentMode, WireDocumentRequest, WireHandle, WireInputs,
        WireSchema,
    };
    use dageist_engine_contract::{RequestContext, Schema, StepId};

    let parent_scope = reply_scope(7, 3);
    let child_scope = reply_scope(7, 4);
    let turn = WireDocumentTurn {
        request: parent_scope.id,
        ordinal: 0,
    };
    let expected = TransferRole::ChildReply { parent: turn };
    let unrelated = WireDocumentTurn {
        request: RequestId::new(6).unwrap(),
        ..turn
    };
    let stale = WireDocumentTurn { ordinal: 1, ..turn };
    for (role, budget, claimed, cancelled, eof) in [
        (TransferRole::Reply, None, true, false, false),
        (
            TransferRole::ChildReply { parent: unrelated },
            None,
            true,
            false,
            false,
        ),
        (
            TransferRole::ChildReply { parent: stale },
            None,
            true,
            false,
            false,
        ),
        (expected, Some(500), true, false, false),
        (expected, None, false, false, false),
        (expected, None, true, true, false),
        (expected, None, true, false, true),
    ] {
        let context = RequestContext::within(std::time::Duration::from_secs(60));
        let parent_state = Arc::new(CallState::document(
            std::time::Instant::now() + Duration::from_secs(10),
            context.cancellation_observer(),
        ));
        let frame = WireHandle::new(
            parent_scope.epoch,
            std::num::NonZeroU64::MIN,
            HandleKind::Frame,
        );
        let id = WireStepId::from_model(&StepId::new("lookup").unwrap());
        let parent = Arc::new(
            PreparedRequest::new(
                parent_scope,
                WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::SchemaResolution { source: frame },
                    steps: vec![id.clone()],
                    inputs: WireInputs(vec![]),
                }),
            )
            .unwrap(),
        );
        let expectations = ReplyExpectations::default();
        let _parent = expectations
            .reserve_with_document(
                parent_scope,
                Arc::clone(&parent_state),
                parent.operation(),
                Some(Arc::clone(&parent)),
                None,
            )
            .unwrap();
        parent_state.claim(None).unwrap();
        parent
            .observe_walk(&WireWalkTurn {
                index: 0,
                ordinal: 0,
                id,
                schema: WireSchema::from_model(&Schema::try_from_columns(vec![]).unwrap()).unwrap(),
            })
            .unwrap();

        let child_state = Arc::new(parent_state.document_child());
        let _child = expectations
            .reserve_with_document(
                child_scope,
                Arc::clone(&child_state),
                &WireOperation::Schema { frame },
                None,
                Some(turn),
            )
            .unwrap();
        if claimed {
            child_state.claim(None).unwrap();
        }
        if cancelled {
            context.cancel();
        }
        let header = WireControl::new(
            child_scope.epoch,
            Some(child_scope.id),
            ControlBody::Transfer(ControlStream {
                stream: StreamId::new(1).unwrap(),
                length: 128,
                remaining_ms: budget,
                role,
            }),
        )
        .unwrap()
        .encode()
        .unwrap();
        let (mut writer, mut input) = tokio::io::duplex(1024);
        write_duplex_frame(&mut writer, &header).await;
        let writer = (!eof).then_some(writer);
        let Err(failure) = tokio::time::timeout(
            Duration::from_secs(1),
            read_reply(&mut input, &expectations, child_scope.epoch),
        )
        .await
        .expect("an invalid header cannot wait for child bytes") else {
            panic!("no child body was delivered");
        };
        drop(writer);
        assert_eq!(
            failure.correlation(),
            Some((child_scope.epoch, claimed.then_some(child_scope.id)))
        );
        match failure.underlying() {
            WorkerFailure::Transfer(TransferError::DeclarationRole {
                expected: found,
                actual,
            }) => {
                assert_ne!(role, expected);
                assert_eq!((*found, *actual), (expected, role));
            }
            WorkerFailure::Transfer(TransferError::BudgetRole(found)) => {
                assert_eq!(role, expected);
                assert!(budget.is_some());
                assert_eq!(*found, expected);
            }
            WorkerFailure::Protocol(ProtocolViolation::ChildReplyForSettledParent) => {
                assert!(cancelled)
            }
            WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply) => {
                assert!(!claimed)
            }
            WorkerFailure::Transfer(TransferError::Incomplete {
                expected: 128,
                received: 0,
            }) => assert!(eof),
            error => panic!("unexpected child transfer failure: {error}"),
        }
        assert!(
            expectations.0.lock().unwrap()[&parent_scope]
                .opening
                .is_some()
        );
    }
}

#[test]
fn successive_decision_streams_skip_the_reserved_parent_opening() {
    let parent = RequestId::new(2).unwrap();
    assert_eq!(decision_stream(parent, 0).unwrap().get(), 1);
    assert_eq!(decision_stream(parent, 1).unwrap().get(), 3);
    assert_eq!(decision_stream(parent, 2).unwrap().get(), 4);
    assert!(matches!(
        decision_stream(parent, u64::MAX),
        Err(WorkerFailure::IdentityExhausted)
    ));
}

#[tokio::test]
async fn document_terminal_transfer_uses_claimed_phase_and_distinct_inbound_stream() {
    use dageist_engine_contract::wire::{
        ChunkAddress, ControlStream, HandleKind, WireChunk, WireDocumentMode, WireDocumentRequest,
        WireHandle, WireInputs, WireSchema,
    };
    use dageist_engine_contract::{Schema, StepId};

    let scope = reply_scope(7, 2);
    let source = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
    let id = WireStepId::from_model(&StepId::new("step").unwrap());
    let schema = WireSchema::from_model(&Schema::try_from_columns(vec![]).unwrap()).unwrap();
    let parent = Arc::new(
        PreparedRequest::new(
            scope,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source },
                steps: vec![id.clone()],
                inputs: WireInputs(vec![]),
            }),
        )
        .unwrap(),
    );
    let walk_stream = StreamId::new(7).unwrap();
    let fresh_stream = StreamId::new(2).unwrap();
    parent.admit_walk_stream(0, walk_stream).unwrap();
    parent
        .observe_walk(&WireWalkTurn {
            id,
            index: 0,
            ordinal: 0,
            schema: schema.clone(),
        })
        .unwrap();
    let decision = parent
        .prepare_decision(&WireContinuation {
            remaining_ms: 0,
            ordinal: 0,
            decision: WireDecision::Stop {},
        })
        .unwrap();

    for (claimed, stream, fault) in [
        (
            false,
            fresh_stream,
            ProtocolViolation::TerminalAfterDecisionClaim,
        ),
        (true, walk_stream, ProtocolViolation::RepeatedTerminalStream),
    ] {
        if claimed {
            decision.commit(None).unwrap();
        }
        let expectations = ReplyExpectations::default();
        let state = reply_state();
        state.claim(None).unwrap();
        let _reservation = expectations
            .reserve_with_document(
                scope,
                state,
                parent.operation(),
                Some(Arc::clone(&parent)),
                None,
            )
            .unwrap();
        let frame = WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Transfer(ControlStream {
                stream,
                length: 128,
                remaining_ms: None,
                role: TransferRole::Reply,
            }),
        )
        .unwrap()
        .encode()
        .unwrap();
        let (mut writer, mut input) = tokio::io::duplex(1024);
        write_duplex_frame(&mut writer, &frame).await;
        let Err(error) = tokio::time::timeout(
            Duration::from_secs(1),
            read_reply(&mut input, &expectations, scope.epoch),
        )
        .await
        .expect("faulty terminal header cannot consume bytes") else {
            panic!("expected rejection of the terminal declaration");
        };
        assert_eq!(error.correlation(), Some((scope.epoch, Some(scope.id))));
        assert!(matches!(error.underlying(), WorkerFailure::Protocol(actual) if *actual == fault));
    }

    // This declaration is authorized, but the completed Report tries to
    // publish a Frame after Stop. The ordinary causal validator must run
    // before handing any reassembled result to the supervisor.
    let expectations = ReplyExpectations::default();
    let state = reply_state();
    state.claim(None).unwrap();
    let _reservation = expectations
        .reserve_with_document(
            scope,
            state,
            parent.operation(),
            Some(Arc::clone(&parent)),
            None,
        )
        .unwrap();
    let forged_output = WireHandle::new(
        scope.epoch,
        std::num::NonZeroU64::new(2).unwrap(),
        HandleKind::Frame,
    );
    let result = WireControl::new(
        scope.epoch,
        Some(scope.id),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source: schema,
                steps: vec![],
                output: Some(forged_output),
            },
        )))),
    )
    .unwrap()
    .encode()
    .unwrap();
    let frame = WireControl::new(
        scope.epoch,
        Some(scope.id),
        ControlBody::Transfer(ControlStream {
            stream: fresh_stream,
            length: u64::try_from(result.payload().len()).unwrap(),
            remaining_ms: None,
            role: TransferRole::Reply,
        }),
    )
    .unwrap()
    .encode()
    .unwrap();
    let chunk = WireChunk::encode(
        ChunkAddress::new(scope.epoch, scope.id, fresh_stream, 0),
        result.payload(),
    )
    .unwrap();
    let (mut writer, mut input) = tokio::io::duplex(1024);
    write_duplex_frame(&mut writer, &frame).await;
    write_duplex_frame(&mut writer, &chunk).await;
    let Err(error) = read_reply(&mut input, &expectations, scope.epoch).await else {
        panic!("Stop cannot authorize a transferred Frame grant");
    };
    assert_eq!(error.correlation(), Some((scope.epoch, Some(scope.id))));
    assert!(matches!(
        error.underlying(),
        WorkerFailure::Model(ModelError::Shape {
            model: "document report",
            ..
        })
    ));
}

#[tokio::test]
async fn walk_transfer_rejects_before_reading_chunks_without_a_live_exact_parent() {
    use dageist_engine_contract::wire::{
        ControlStream, HandleKind, WireDocumentMode, WireDocumentRequest, WireHandle, WireInputs,
    };
    use dageist_engine_contract::{RequestContext, StepId};

    let scope = reply_scope(7, 2);
    let original = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
    let prepared = Arc::new(
        PreparedRequest::new(
            scope,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source: original },
                steps: vec![WireStepId::from_model(&StepId::new("step").unwrap())],
                inputs: WireInputs(vec![]),
            }),
        )
        .unwrap(),
    );
    for (called, claimed, cancelled, ordinal, attributed) in [
        (scope, false, false, 0, None),
        (reply_scope(8, 2), true, false, 0, None),
        (reply_scope(7, 3), true, false, 0, None),
        (scope, true, false, 1, Some(scope.id)),
        (scope, true, true, 0, Some(scope.id)),
    ] {
        let context = RequestContext::within(std::time::Duration::from_secs(60));
        let state = Arc::new(CallState::document(
            std::time::Instant::now() + Duration::from_secs(10),
            context.cancellation_observer(),
        ));
        let expectations = ReplyExpectations::default();
        let _reservation = expectations
            .reserve_with_document(
                scope,
                Arc::clone(&state),
                prepared.operation(),
                Some(Arc::clone(&prepared)),
                None,
            )
            .unwrap();
        if claimed {
            assert!(matches!(state.claim(None), Ok(WriteClaim::Started)));
        }
        if cancelled {
            context.cancel();
        }
        let frame = WireControl::new(
            called.epoch,
            Some(called.id),
            ControlBody::Transfer(ControlStream {
                stream: StreamId::new(42).unwrap(),
                length: 128,
                remaining_ms: None,
                role: TransferRole::Walk { ordinal },
            }),
        )
        .unwrap()
        .encode()
        .unwrap();
        let (mut writer, mut input) = tokio::io::duplex(1024);
        write_duplex_frame(&mut writer, &frame).await;
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            read_reply(&mut input, &expectations, scope.epoch),
        )
        .await
        .expect("a rejected declaration cannot wait for its first chunk");
        let Err(fault) = result else {
            panic!("an inadmissible Walk must not publish");
        };
        assert_eq!(fault.correlation(), Some((scope.epoch, attributed)));
        assert!(matches!(fault.underlying(), WorkerFailure::Protocol(_)));
        assert!(expectations.0.lock().unwrap()[&scope].opening.is_some());
    }
}

#[test]
fn document_advance_requires_the_current_decide_first_claim() {
    use dageist_engine_contract::wire::{
        HandleKind, WireCall, WireDocumentMode, WireDocumentRequest, WireEngineError, WireHandle,
        WireInputs, WireSchema, WireStepId,
    };
    use dageist_engine_contract::{Call, EngineError, Schema, StepId};

    let scope = reply_scope(7, 1);
    let source = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
    let id = ["first", "next"].map(|id| WireStepId::from_model(&StepId::new(id).unwrap()));
    let request = PreparedRequest::new(
        scope,
        WireOperation::Document(WireDocumentRequest {
            mode: WireDocumentMode::SchemaResolution { source },
            steps: id.to_vec(),
            inputs: WireInputs(vec![]),
        }),
    )
    .unwrap();
    let walk = |index: u64, id: WireStepId| WireWalkTurn {
        index,
        ordinal: index,
        id,
        schema: WireSchema::from_model(&Schema::try_from_columns(vec![]).unwrap()).unwrap(),
    };
    let first = walk(0, id[0].clone());
    let next = walk(1, id[1].clone());
    let terminal = ControlBody::Reply(WireReply::Document(WireResult::Rejected(
        WireEngineError::from_model(&EngineError::request("document fixture", "refused")),
    )));
    let initial = StreamId::new(scope.id.get());
    assert_eq!(request.active_outgoing_stream(initial).unwrap(), initial);
    let first_stream = StreamId::new(10).unwrap();
    request.admit_walk_stream(0, first_stream).unwrap();
    request.observe_walk(&first).unwrap();
    assert_eq!(request.active_outgoing_stream(initial).unwrap(), None);
    assert!(request.expect_document_terminal(&terminal).is_err());
    assert!(request.observe_walk(&next).is_err());
    let claimed = request
        .prepare_decision(&WireContinuation {
            remaining_ms: 0,
            ordinal: 0,
            decision: WireDecision::Allow {
                index: 0,
                id: id[0].clone(),
                ordinal: 0,
                call: WireCall::from_model(&Call::from_parts("LazyFrame.reverse", Vec::new()))
                    .unwrap(),
                methods: vec![],
                unjudged: false,
            },
        })
        .unwrap();
    assert!(request.observe_walk(&next).is_err());
    assert!(
        request
            .admit_walk_stream(1, StreamId::new(1).unwrap())
            .is_err()
    );
    assert!(request.expect_document_terminal(&terminal).is_err());
    assert_eq!(request.active_outgoing_stream(initial).unwrap(), None);
    let outbound = decision_stream(scope.id, 0).unwrap();
    claimed.commit(Some(outbound)).unwrap();
    assert_eq!(
        request
            .active_outgoing_stream(StreamId::new(scope.id.get()))
            .unwrap(),
        Some(outbound)
    );
    assert!(request.expect_document_terminal(&terminal).is_ok());
    assert!(request.admit_walk_stream(1, first_stream).is_err());
    // A distinct lower ID is still admissible under the wire grammar.
    request
        .admit_walk_stream(1, StreamId::new(1).unwrap())
        .unwrap();
    request.observe_walk(&next).unwrap();
    assert_eq!(
        request
            .active_outgoing_stream(StreamId::new(scope.id.get()))
            .unwrap(),
        None
    );
    assert!(request.observe_walk(&next).is_err());
}

#[test]
fn counted_report_keeps_zero_counts_and_the_original_row_failure() {
    use dageist_engine_contract::wire::{WireEngineError, WireSchema};
    use dageist_engine_contract::{EngineError, Schema, StepId};

    let resolved =
        ["first", "second", "third"].map(|id| WireStepId::from_model(&StepId::new(id).unwrap()));
    let schema = WireSchema::from_model(&Schema::try_from_columns(vec![]).unwrap()).unwrap();
    let mut observed = resolved
        .each_ref()
        .into_iter()
        .enumerate()
        .map(|(index, id)| WireNativeStep {
            index: u64::try_from(index).unwrap(),
            id: id.clone(),
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: schema.clone(),
                changes: vec![],
            },
            rows: WireStepRows::Counted {
                received: 0,
                kept: 0,
                first: vec![],
            },
        })
        .collect::<Vec<_>>();
    let validates = |steps: &[WireNativeStep], counted| {
        validate_document_report(
            &resolved,
            steps,
            true,
            Some((2, DocumentDecisionKind::Allow)),
            counted,
        )
        .is_ok()
    };
    assert!(validates(&observed, true));
    assert!(!validates(&observed, false));

    observed[0].rows = WireStepRows::Failed {
        error: WireEngineError::from_model(&EngineError::request("count", "bad row")),
    };
    observed[1].rows = WireStepRows::NotReached {
        failed: resolved[0].clone(),
    };
    observed[2].rows = WireStepRows::NotReached {
        failed: resolved[0].clone(),
    };
    assert!(validates(&observed, true));
    observed[2].rows = WireStepRows::NotReached {
        failed: resolved[1].clone(),
    };
    assert!(!validates(&observed, true));

    for step in &mut observed {
        step.rows = WireStepRows::NotCounted {};
    }
    assert!(validates(&observed, true));
    observed[2].rows = WireStepRows::Counted {
        received: 0,
        kept: 0,
        first: vec![],
    };
    assert!(!validates(&observed, true));
}

fn report_refusal_with_location(
    location: dageist_engine_contract::Location,
    counted: bool,
) -> Result<dageist_engine_contract::Location, WorkerFailure> {
    use dageist_engine_contract::wire::WireSchema;
    use dageist_engine_contract::{NativeOutcome, RunCause, Schema, StepId, StepRefusal};

    let resolved =
        ["first", "second"].map(|name| WireStepId::from_model(&StepId::new(name).unwrap()));
    let schema = WireSchema::from_model(&Schema::try_from_columns(vec![]).unwrap()).unwrap();
    let refusal = WireStepRefusal::from_model(&StepRefusal::new(
        location,
        RunCause::UnknownTable("absent".to_owned()),
    ))
    .unwrap();
    let observed = [
        WireNativeStep {
            index: 0,
            id: resolved[0].clone(),
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema,
                changes: vec![],
            },
            rows: if counted {
                WireStepRows::Counted {
                    received: 0,
                    kept: 0,
                    first: vec![],
                }
            } else {
                WireStepRows::NotCounted {}
            },
        },
        WireNativeStep {
            index: 1,
            id: resolved[1].clone(),
            expressions: vec![],
            outcome: WireNativeOutcome::Refused { refusal },
            rows: WireStepRows::NotCounted {},
        },
    ];
    validate_document_report(
        &resolved,
        &observed,
        false,
        Some((1, DocumentDecisionKind::Allow)),
        counted,
    )?;
    let [_, refused] = observed;
    let NativeOutcome::Refused(refusal) =
        refused.into_model().map_err(WorkerFailure::Model)?.outcome
    else {
        panic!("the decoded report retains its refusal");
    };
    Ok(refusal.location().clone())
}

fn report_refusal_location(index: usize, id: &str) -> dageist_engine_contract::Location {
    use dageist_engine_contract::{Location, Segment, StepId};
    Location::of_step(index, Some(StepId::new(id).unwrap()))
        .then(Segment::Parameter("exprs".to_owned()))
        .then(Segment::Root)
}

#[test]
fn counted_refusal_cannot_name_the_wrong_step_index() {
    assert!(report_refusal_with_location(report_refusal_location(1, "second"), true).is_ok());
    assert!(matches!(
        report_refusal_with_location(report_refusal_location(0, "second"), true),
        Err(WorkerFailure::Model(ModelError::Shape {
            model: "document report",
            ..
        }))
    ));
}

#[test]
fn counted_refusal_cannot_name_the_wrong_stable_step_id() {
    assert!(report_refusal_with_location(report_refusal_location(1, "second"), true).is_ok());
    assert!(matches!(
        report_refusal_with_location(report_refusal_location(1, "first"), true),
        Err(WorkerFailure::Model(ModelError::Shape {
            model: "document report",
            ..
        }))
    ));
}

#[test]
fn schema_resolution_refusal_cannot_name_the_wrong_step_index() {
    assert!(matches!(
        report_refusal_with_location(report_refusal_location(0, "second"), false),
        Err(WorkerFailure::Model(ModelError::Shape {
            model: "document report",
            ..
        }))
    ));
}

#[test]
fn schema_resolution_refusal_cannot_name_the_wrong_stable_step_id() {
    assert!(matches!(
        report_refusal_with_location(report_refusal_location(1, "first"), false),
        Err(WorkerFailure::Model(ModelError::Shape {
            model: "document report",
            ..
        }))
    ));
}

#[test]
fn schema_resolution_refusal_preserves_a_valid_nested_path() {
    let expected = report_refusal_location(1, "second");
    assert_eq!(
        report_refusal_with_location(expected.clone(), false).unwrap(),
        expected
    );
}

#[test]
fn preview_terminal_is_authorized_only_by_its_selected_prefix() {
    use dageist_engine_contract::wire::{WireDocumentRequest, WireInputs, WireSchema};
    use dageist_engine_contract::{Location, RunCause, Schema, StepId, StepRefusal};

    let steps = ["first", "second"].map(|id| StepId::new(id).unwrap());
    let resolved = steps.each_ref().map(WireStepId::from_model);
    let refusal = |index: usize, step: &StepId| {
        WireStepRefusal::from_model(&StepRefusal::new(
            Location::of_step(index, Some(step.clone())),
            RunCause::UnknownTable("absent".to_owned()),
        ))
        .unwrap()
    };
    let first = refusal(0, &steps[0]);
    let first_with_wrong_id = refusal(0, &steps[1]);
    let first_with_wrong_index = refusal(1, &steps[0]);
    let early_allow = Some((0, DocumentDecisionKind::Allow));
    let last_allow = Some((1, DocumentDecisionKind::Allow));
    assert!(validate_document_preview(&[], true, None, None).is_ok());
    assert!(validate_document_preview(&resolved, true, None, None).is_err());
    assert!(validate_document_preview(&resolved, true, None, early_allow).is_err());
    assert!(validate_document_preview(&resolved, true, None, last_allow).is_ok());
    assert!(validate_document_preview(&resolved, false, None, last_allow).is_err());
    assert!(validate_document_preview(&resolved, false, Some(&first), early_allow).is_ok());
    assert!(validate_document_preview(&resolved, true, Some(&first), early_allow).is_err());
    for refusal in [&first_with_wrong_id, &first_with_wrong_index] {
        assert!(validate_document_preview(&resolved, false, Some(refusal), early_allow).is_err());
    }
    let editor_stop = Some((0, DocumentDecisionKind::Stop));
    assert!(validate_document_preview(&resolved, false, None, editor_stop).is_ok());
    assert!(validate_document_preview(&resolved, true, None, editor_stop).is_err());

    let scope = reply_scope(7, 3);
    let source = WireHandle::new(scope.epoch, NonZeroU64::MIN, HandleKind::WorkingRows);
    let output = WireHandle::new(scope.epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    let request = PreparedRequest::new(
        scope,
        WireOperation::Document(WireDocumentRequest {
            mode: WireDocumentMode::Preview { source, limit: 1 },
            steps: vec![],
            inputs: WireInputs(vec![]),
        }),
    )
    .unwrap();
    let report = WireDocumentExecution::Report {
        source: WireSchema::from_model(&Schema::try_from_columns(vec![]).unwrap()).unwrap(),
        steps: vec![],
        output: Some(output),
    };
    assert!(matches!(
        request.expect_document_terminal(&ControlBody::Reply(WireReply::Document(
            WireResult::Value(Some(report))
        ))),
        Err(WorkerFailure::Model(ModelError::Shape {
            model: "document reply",
            ..
        }))
    ));
}

#[tokio::test]
async fn a_schema_resolution_none_requires_its_own_stop_before_reader_publication() {
    use dageist_engine_contract::wire::{WireDocumentRequest, WireInputs};
    use dageist_engine_contract::{RequestContext, StepId};

    let scope = reply_scope(7, 3);
    let other = reply_scope(7, 4);
    let make_request = |scope: ReplyScope| {
        let source = WireHandle::new(scope.epoch, NonZeroU64::MIN, HandleKind::Frame);
        Arc::new(
            PreparedRequest::new(
                scope,
                WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::SchemaResolution { source },
                    steps: vec![WireStepId::from_model(&StepId::new("head").unwrap())],
                    inputs: WireInputs(vec![]),
                }),
            )
            .unwrap(),
        )
    };

    for exact_claim_first in [false, true] {
        let original = RequestContext::within(std::time::Duration::from_secs(60));
        let state = reply_state();
        let request = make_request(scope);
        let other_request = make_request(other);
        other_request.claim_schema_resolution_stop().unwrap();
        state.claim(None).unwrap();
        state.observe_caller(&original, Some(&|| true)).unwrap();
        let expectations = ReplyExpectations::default();
        let _reservation = expectations
            .reserve_with_document(
                scope,
                Arc::clone(&state),
                request.operation(),
                Some(Arc::clone(&request)),
                None,
            )
            .unwrap();
        let frame = WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Reply(WireReply::Document(WireResult::Value(None))),
        )
        .unwrap()
        .encode()
        .unwrap();
        let (mut peer, mut incoming) = tokio::io::duplex(1024);
        write_duplex_frame(&mut peer, &frame).await;

        // Force the real writer to stop after claiming its exact scope but before ACK.
        let (mut outgoing, mut received) = tokio::io::duplex(1);
        let send_stop = write_frame(
            &mut outgoing,
            Outgoing::Signal {
                request: Arc::clone(&request),
                state,
                signal: CallSignal::Stop(StoppableCall::SchemaResolution),
            },
        );
        tokio::pin!(send_stop);
        if exact_claim_first {
            poll_fn(|cx| {
                assert!(send_stop.as_mut().poll(cx).is_pending());
                Poll::Ready(())
            })
            .await;
        }
        let observed = read_reply(&mut incoming, &expectations, scope.epoch).await;
        if !exact_claim_first {
            poll_fn(|cx| {
                assert!(send_stop.as_mut().poll(cx).is_pending());
                Poll::Ready(())
            })
            .await;
        }
        // Consider the result only after the claim in both paths. The reader must
        // retain a actual preclaim rejection despite later client-side scheduling.
        if exact_claim_first {
            assert!(matches!(
                observed,
                Ok(Some(Incoming::Control(control)))
                    if matches!(control.body(), ControlBody::Reply(WireReply::Document(WireResult::Value(None))))
            ));
        } else {
            let Err(error) = observed else {
                panic!("local intent and a different parent's claim cannot authorize None");
            };
            assert_eq!(error.correlation(), Some((scope.epoch, Some(scope.id))));
            assert!(matches!(
                error.underlying(),
                WorkerFailure::Model(ModelError::Shape {
                    model: "document reply",
                    expected: "a claimed stop of the active plan",
                })
            ));
        }
        let read_stop = async {
            let frame = read_frame(&mut received, ExpectedFrame::Control)
                .await
                .map_err(FrameReadError::into_failure)
                .unwrap()
                .unwrap();
            let control = WireControl::decode(&frame).unwrap();
            assert_eq!(
                (control.epoch(), control.request_id()),
                (scope.epoch, Some(scope.id))
            );
            assert!(matches!(
                control.body(),
                ControlBody::Stop {
                    call: StoppableCall::SchemaResolution
                }
            ));
        };
        let (receipt, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(send_stop, read_stop)
        })
        .await
        .unwrap();
        assert_eq!(
            receipt.unwrap(),
            WriteReceipt::Signal(scope, CallSignal::Stop(StoppableCall::SchemaResolution))
        );
    }
}

#[tokio::test]
async fn an_unclaimed_oversized_document_action_yields_to_cooperative_stop() {
    use dageist_engine_contract::wire::{WireEngineError, WireQuery};
    use dageist_engine_contract::{EngineError, RequestContext};

    let original = RequestContext::within(std::time::Duration::from_secs(60));
    let parent = reply_scope(7, 3);
    let child = reply_scope(7, 4);
    let state = reply_state();
    state.claim(None).unwrap();
    state.observe_caller(&original, Some(&|| true)).unwrap();
    let turn = WireDocumentTurn {
        request: parent.id,
        ordinal: 0,
    };
    // JSON escapes every NUL as six bytes. The decoded string is much smaller
    // than the 64 MiB wire budget which either control would exceed.
    let string = "\0".repeat(11 * 1024 * 1024);
    let continuation = WireContinuation {
        remaining_ms: 0,
        ordinal: turn.ordinal,
        decision: WireDecision::Engine {
            error: WireEngineError::from_model(&EngineError::request(
                "oversized decision",
                &string,
            )),
        },
    };
    let claim = Arc::new(DecisionClaim::default());
    let (mut output, mut peer) = tokio::io::duplex(1);
    let receipt = write_frame(
        &mut output,
        Outgoing::DocumentDecision {
            scope: parent,
            continuation: Box::new(continuation),
            state: Arc::clone(&state),
            claimed: Arc::clone(&claim),
        },
    )
    .await
    .unwrap();
    assert_eq!(receipt, WriteReceipt::DecideStopped(parent, turn.ordinal));
    assert!(claim.publication().is_none());

    let child_state = Arc::new(state.document_child());
    let request = Arc::new(
        PreparedRequest::child(
            child,
            WireOperation::Ask(WireQuery::ParseDate { date: string }),
            turn,
        )
        .unwrap(),
    );
    let receipt = write_frame(
        &mut output,
        Outgoing::DocumentChild {
            request,
            state: Arc::clone(&child_state),
            parent_state: state,
        },
    )
    .await
    .unwrap();
    assert_eq!(receipt, WriteReceipt::ChildStopped(child, turn));
    assert!(!child_state.may_have_written());
    drop(output);
    assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
}

#[tokio::test]
async fn cancelled_document_cannot_claim_its_queued_first_write() {
    use dageist_engine_contract::RequestContext;
    use dageist_engine_contract::wire::{
        HandleKind, WireDocumentMode, WireDocumentRequest, WireHandle, WireInputs,
    };

    let scope = reply_scope(7, 1);
    let original = RequestContext::within(std::time::Duration::from_secs(60));
    let state = Arc::new(CallState::document(
        std::time::Instant::now() + Duration::from_secs(10),
        original.cancellation_observer(),
    ));
    let source = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
    let request = Arc::new(
        PreparedRequest::new(
            scope,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source },
                steps: Vec::new(),
                inputs: WireInputs(Vec::new()),
            }),
        )
        .unwrap(),
    );
    let (writes, queued) = mpsc::channel(1);
    let (completion, written) = oneshot::channel();
    assert!(
        writes
            .try_send(Write {
                outgoing: Outgoing::Operation {
                    request,
                    state: Arc::clone(&state)
                },
                completion,
            })
            .is_ok()
    );
    drop(writes);

    original.cancel();
    let (output, mut peer) = tokio::io::duplex(1024);
    write_frames(output, queued, Arc::new(AtomicBool::new(false))).await;
    assert!(matches!(written.await.unwrap(), Err(Failure::Cancelled)));
    assert!(!state.may_have_written());
    assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
}

#[tokio::test]
async fn stdout_eof_latch_prevents_a_queued_opening_from_claiming() {
    let scope = reply_scope(7, 1);
    let state = reply_state();
    let request = Arc::new(PreparedRequest::new(scope, promised_date_question()).unwrap());
    let (writes, queued) = mpsc::channel(1);
    let (completion, written) = oneshot::channel();
    assert!(
        writes
            .try_send(Write {
                outgoing: Outgoing::Operation {
                    request,
                    state: Arc::clone(&state),
                },
                completion,
            })
            .is_ok()
    );

    let stop_writes = Arc::new(AtomicBool::new(false));
    let (output, mut peer) = tokio::io::duplex(1024);
    // The request is in the writer queue when the actor observes stdout EOF.
    stop_writes.store(true, Ordering::Release);
    write_frames(output, queued, stop_writes).await;
    assert!(written.await.is_err());
    assert!(!state.may_have_written());
    assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
}

#[tokio::test]
async fn block_header_cannot_start_assembly_without_a_claimed_block_request() {
    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(1).unwrap();
    let metadata = WireBlockStream::new(StreamId::new(2).unwrap(), 10, 1, 1, Duration::ZERO);
    let header = WireControl::new(
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::Block(WireResult::Value(metadata))),
    )
    .unwrap()
    .encode()
    .unwrap();

    for (claimed, expects_block, message) in [
        (false, true, ProtocolViolation::UnrequestedReply),
        (
            true,
            false,
            ProtocolViolation::BlockReplyWithoutBlockRequest,
        ),
    ] {
        let state = reply_state();
        let operation = if expects_block {
            block_operation(epoch)
        } else {
            crate::questions::any_question()
        };
        let expectations = ReplyExpectations::default();
        let reservation = expectations
            .reserve(ReplyScope { epoch, id }, Arc::clone(&state), &operation)
            .unwrap();
        if claimed {
            state.claim(None).unwrap();
        }
        let (mut sender, mut reader) = tokio::io::duplex(1024);
        sender.write_all(&header.header().encode()).await.unwrap();
        sender.write_all(header.payload()).await.unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            read_reply(&mut reader, &expectations, epoch),
        )
        .await
        .expect("the unclaimed header must fail before reading a body");
        let Err(fault) = result else {
            panic!("an ineligible header opened a block");
        };
        assert!(
            matches!(fault.underlying(), WorkerFailure::Protocol(actual) if *actual == message)
        );
        assert_eq!(fault.correlation(), Some((epoch, claimed.then_some(id))));
        assert!(reservation.unfinished_block().is_none());
    }
}

fn assert_generation_opening_rejection(
    result: Result<Option<Incoming>, WorkerFailure>,
    epoch: Epoch,
) {
    let Err(fault) = result else {
        panic!("an unavailable opening accepted a reply");
    };
    assert_eq!(fault.correlation(), Some((epoch, None)));
    assert!(matches!(
        fault.underlying(),
        WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply)
    ));
}

#[tokio::test]
async fn direct_reply_requires_the_first_write_claim_before_publication() {
    let scope = reply_scope(1, 1);
    for claimed in [false, true] {
        let state = reply_state();
        let expectations = ReplyExpectations::default();
        let _reservation = expectations
            .reserve(scope, Arc::clone(&state), &crate::questions::any_question())
            .unwrap();
        if claimed {
            state.claim(None).unwrap();
        }
        let result = read_direct_reply(&expectations, scope.epoch, scope).await;
        if claimed {
            assert!(
                matches!(result, Ok(Some(Incoming::Control(control))) if control.request_id() == Some(scope.id))
            );
        } else {
            assert_generation_opening_rejection(result, scope.epoch);
        }
    }
}

#[tokio::test]
async fn independently_reserved_replies_claim_out_of_order_and_open_once() {
    let expectations = ReplyExpectations::default();
    let first = reply_scope(7, 21);
    let second = reply_scope(7, 22);
    let first_state = reply_state();
    let second_state = reply_state();
    let operation = crate::questions::any_question();
    let first_reservation = expectations
        .reserve(first, Arc::clone(&first_state), &operation)
        .unwrap();
    let second_reservation = expectations
        .reserve(second, Arc::clone(&second_state), &operation)
        .unwrap();
    second_state.claim(None).unwrap();

    for unavailable in [first, reply_scope(8, 22), reply_scope(7, 23)] {
        assert_generation_opening_rejection(
            read_direct_reply(&expectations, first.epoch, unavailable).await,
            first.epoch,
        );
    }
    let later = read_direct_reply(&expectations, first.epoch, second)
        .await
        .unwrap();
    assert!(matches!(
        later,
        Some(Incoming::Control(control)) if
            control.epoch() == second.epoch && control.request_id() == Some(second.id)
    ));
    assert_generation_opening_rejection(
        read_direct_reply(&expectations, first.epoch, second).await,
        first.epoch,
    );
    assert!(matches!(
        expectations.reserve(second, reply_state(), &operation),
        Err(WorkerFailure::Unexpected(
            "one reservation for each worker request"
        ))
    ));
    drop(second_reservation);

    first_state.claim(None).unwrap();
    let earlier = read_direct_reply(&expectations, first.epoch, first)
        .await
        .unwrap();
    assert!(matches!(
        earlier,
        Some(Incoming::Control(control)) if
            control.epoch() == first.epoch && control.request_id() == Some(first.id)
    ));
    drop(first_reservation);
}

#[test]
fn an_open_block_uses_capacity_until_its_own_reservation_drops() {
    let expectations = ReplyExpectations::default();
    let block = reply_scope(7, 1);
    let state = reply_state();
    let reservation = expectations
        .reserve(block, Arc::clone(&state), &block_operation(block.epoch))
        .unwrap();
    state.claim(None).unwrap();
    let ReplyOpening::Block(opening) = expectations.open(block).unwrap().opening else {
        panic!("the block request owns its dimension limits");
    };
    assert_eq!(opening.row_limit, 1);
    assert_eq!(opening.projection_width, Some(1));
    assert!(matches!(
        expectations.open(block),
        Err(WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply))
    ));

    let capacity = u64::try_from(CALL_CAPACITY).unwrap();
    let operation = crate::questions::any_question();
    let other_reservations = (2..=capacity)
        .map(|id| {
            expectations
                .reserve(reply_scope(7, id), reply_state(), &operation)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let next = reply_scope(7, capacity + 1);
    assert!(matches!(
        expectations.reserve(next, reply_state(), &operation),
        Err(WorkerFailure::Unexpected(
            "bounded worker reply reservations"
        ))
    ));

    drop(reservation);
    let _next = expectations
        .reserve(next, reply_state(), &operation)
        .unwrap();
    assert!(matches!(
        expectations.reserve(reply_scope(7, 2), reply_state(), &operation),
        Err(WorkerFailure::Unexpected(
            "one reservation for each worker request"
        ))
    ));
    assert_eq!(other_reservations.len(), CALL_CAPACITY - 1);
}

#[test]
fn the_question_of_the_workers_memory_has_a_reservation_beside_the_calls() {
    let expectations = ReplyExpectations::default();
    let capacity = u64::try_from(CALL_CAPACITY).unwrap();
    let operation = crate::questions::any_question();
    let calls = (1..=capacity)
        .map(|id| {
            expectations
                .reserve(reply_scope(7, id), reply_state(), &operation)
                .unwrap()
        })
        .collect::<Vec<_>>();

    let memory = reply_scope(7, capacity + 1);
    let reservation = expectations
        .reserve(memory, reply_state(), &WireOperation::Memory)
        .unwrap();
    assert!(matches!(
        expectations.reserve(
            reply_scope(7, capacity + 2),
            reply_state(),
            &WireOperation::Memory
        ),
        Err(WorkerFailure::Unexpected(
            "one reservation for the worker's memory"
        ))
    ));
    assert!(matches!(
        expectations.reserve(reply_scope(7, capacity + 2), reply_state(), &operation),
        Err(WorkerFailure::Unexpected(
            "bounded worker reply reservations"
        ))
    ));

    drop(reservation);
    drop(calls);
    expectations
        .reserve(memory, reply_state(), &WireOperation::Memory)
        .unwrap();
}
