use dageist_engine_contract::wire::{
    ControlBody, ControlStream, MAX_OUTSTANDING_REQUESTS, TransferRole, WireOperation,
};

use super::publication::reply;
use super::*;
use crate::engine_worker::EVENT_CAPACITY;

#[test]
fn ordinary_schema_resolution_engine_error_requires_its_exact_writer_receipt_and_settlement() {
    use super::super::document::NamedFrames;
    use dageist_engine_contract::EngineError;
    use dageist_engine_contract::polars::QueryError;
    use dageist_engine_contract::wire::{WireEngineError, WireResult};
    use std::sync::mpsc;

    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(2).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let terminal = WriteScope::Request(id);
    let settle = WireControl::new(
        epoch,
        Some(id),
        ControlBody::Settle {
            call: StoppableCall::SchemaResolution,
        },
    )
    .unwrap();
    let wrong = WireControl::new(
        epoch,
        Some(id),
        ControlBody::Settle {
            call: StoppableCall::WorkingRows,
        },
    )
    .unwrap();

    for settle_before_receipt in [false, true] {
        let mut connection = Connection::new(epoch, false);
        connection.document_policy = Some(TimeZonePolicy::Validate);
        connection.open(
            id,
            deadline,
            Phase::Active {
                expired: WireReply::Document(WireResult::Engine(WireEngineError::from_model(
                    &EngineError::deadline_exceeded("engine request"),
                ))),
                stop: Some(StopSignal::default()),
                ready: None,
            },
        );
        let (decisions, _native) = mpsc::sync_channel(1);
        connection.requests.get_mut(&id).unwrap().document = Some(Box::new(ActiveDocument::new(
            Conversation::new(decisions),
            NamedFrames::default(),
        )));
        let answer = operations::Outcome::Document(Err(QueryError::Engine(EngineError::request(
            "deciding the schema resolution",
            "ordinary gate error",
        ))));
        assert!(
            connection
                .answered(id, Ok(answer), Instant::now())
                .unwrap()
                .is_none()
        );

        let (writes, writer) = mpsc::sync_channel(1);
        assert!(matches!(
            connection.publish_ready(&writes).unwrap(),
            Publication::Started
        ));
        assert!(
            connection
                .settle_request(&settle, Instant::now(), StoppableCall::SchemaResolution)
                .is_err()
        );
        let command = writer.try_recv().unwrap();
        assert_eq!(command.scope(), terminal);
        let mut bytes = Vec::new();
        let written = command.write(&mut bytes, &Lifecycle::default()).unwrap();
        assert_eq!(written, WriteStatus::Flushed);
        let (control, _) = super::super::transport::read_control(&mut bytes.as_slice())
            .unwrap()
            .unwrap();
        let ControlBody::Reply(WireReply::Document(WireResult::Engine(error))) =
            control.into_body()
        else {
            panic!("expected the ordinary typed Engine result");
        };
        let error = error.into_model();
        assert!(error.is_invalid_request());
        assert_eq!(
            error.to_string(),
            "deciding the schema resolution: ordinary gate error"
        );
        assert!(
            connection
                .settle_request(&wrong, Instant::now(), StoppableCall::WorkingRows)
                .is_err()
        );

        if settle_before_receipt {
            connection
                .settle_request(&settle, Instant::now(), StoppableCall::SchemaResolution)
                .unwrap();
            assert!(connection.requests.contains_key(&id));
            connection.acknowledge(terminal, Ok(written)).unwrap();
        } else {
            connection.acknowledge(terminal, Ok(written)).unwrap();
            assert!(connection.requests.contains_key(&id));
            connection
                .settle_request(&settle, Instant::now(), StoppableCall::SchemaResolution)
                .unwrap();
        }
        assert!(!connection.requests.contains_key(&id));
        assert!(
            connection
                .settle_request(&settle, Instant::now(), StoppableCall::SchemaResolution)
                .is_err()
        );
    }
}

#[test]
fn successive_decide_transfers_reject_a_reused_stream_before_approval() {
    use super::super::document::{GateCommand, NamedFrames};
    use dageist_engine_contract::wire::{
        ChunkAddress, WireCall, WireChunk, WireContinuation, WireDecision, WireResult, WireSchema,
        WireStepId, WireWalkTurn,
    };
    use dageist_engine_contract::{Call, Schema, StepId};
    use std::sync::mpsc;

    let epoch = Epoch::new(1).unwrap();
    let parent = RequestId::new(2).unwrap();
    let due = Instant::now() + Duration::from_secs(15);
    let mut connection = Connection::new(epoch, false);
    connection.document_policy = Some(TimeZonePolicy::Validate);
    let (decisions, native) = mpsc::sync_channel(1);
    connection.open(
        parent,
        due,
        Phase::Active {
            expired: WireReply::Document(WireResult::Value(None)),
            stop: None,
            ready: None,
        },
    );
    connection.requests.get_mut(&parent).unwrap().document = Some(Box::new(ActiveDocument::new(
        Conversation::new(decisions),
        NamedFrames::default(),
    )));
    let (writes, writer) = mpsc::sync_channel(1);
    let step = StepId::new("step").unwrap();
    let begin_turn = |connection: &mut Connection, ordinal| {
        connection
            .queue_walk(
                parent,
                WireWalkTurn {
                    index: ordinal,
                    id: WireStepId::from_model(&step),
                    ordinal,
                    schema: WireSchema::from_model(&Schema::default()).unwrap(),
                },
            )
            .unwrap();
        assert!(matches!(
            connection.publish_ready(&writes).unwrap(),
            Publication::Started
        ));
        let command = writer.try_recv().unwrap();
        let scope = WriteScope::Walk(WireDocumentTurn {
            request: parent,
            ordinal,
        });
        assert_eq!(command.scope(), scope);
        let written = command.write(&mut Vec::new(), &Lifecycle::default());
        assert!(matches!(written, Ok(WriteStatus::Flushed)));
        (scope, written)
    };

    let allow = WireDecision::Allow {
        index: 0,
        id: WireStepId::from_model(&step),
        ordinal: 0,
        call: WireCall::from_model(&Call::from_parts("LazyFrame.head", Vec::new())).unwrap(),
        methods: Vec::new(),
        unjudged: false,
    };
    let decision = |ordinal, decision| {
        WireControl::new(
            epoch,
            Some(parent),
            ControlBody::Decide(WireContinuation {
                ordinal,
                remaining_ms: 15_000,
                decision,
            }),
        )
        .unwrap()
    };
    let declare = |ordinal, stream, payload_len| {
        let stream = StreamId::new(stream).unwrap();
        let metadata = ControlStream {
            stream,
            role: TransferRole::Decide { ordinal },
            length: u64::try_from(payload_len).unwrap(),
            remaining_ms: Some(15_000),
        };
        let announcement =
            WireControl::new(epoch, Some(parent), ControlBody::Transfer(metadata)).unwrap();
        (stream, announcement)
    };
    let complete = |connection: &mut Connection,
                    mut transfer: ControlTransfer,
                    stream,
                    frame: &dageist_engine_contract::wire::WireFrame| {
        let chunk = WireChunk::encode(ChunkAddress::new(epoch, parent, stream, 0), frame.payload())
            .unwrap();
        let assembled = transfer.push(&chunk).unwrap().unwrap();
        let (resume, ready) = ResumeInput::pause();
        connection.completed(assembled, resume).unwrap();
        assert_eq!(ready.try_recv(), Ok(()));
    };

    let (first_receipt, written) = begin_turn(&mut connection, 0);
    let first = decision(0, allow).encode().unwrap();
    let (stream, declaration) = declare(0, 44, first.payload().len());
    let (approve, reader) = mpsc::sync_channel(1);
    let announced = Instant::now();
    connection.reserve(declaration, announced, approve).unwrap();
    let reserved = connection.document_transfer.as_ref().unwrap();
    assert_eq!(
        (reserved.stream, reserved.received, reserved.cutoff),
        (stream, announced, due)
    );
    assert!(matches!(reader.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert!(
        connection
            .acknowledge(
                WriteScope::Walk(WireDocumentTurn {
                    request: parent,
                    ordinal: 1
                }),
                Ok(WriteStatus::Flushed),
            )
            .is_err()
    );
    assert!(matches!(reader.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert!(connection.acknowledge(first_receipt, written).unwrap());
    complete(&mut connection, reader.try_recv().unwrap(), stream, &first);
    assert!(matches!(native.try_recv(), Ok(GateCommand::Decide(_))));

    let (second_receipt, written) = begin_turn(&mut connection, 1);
    assert!(connection.acknowledge(second_receipt, written).unwrap());
    let next = decision(1, WireDecision::Stop {}).encode().unwrap();
    let (_, repeated) = declare(1, 44, next.payload().len());
    let (approve, reader) = mpsc::sync_channel(1);
    assert!(matches!(
        connection.reserve(repeated, Instant::now(), approve),
        Err(WorkerError::Protocol("document decision stream was reused"))
    ));
    assert!(matches!(
        reader.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    assert!(matches!(native.try_recv(), Err(mpsc::TryRecvError::Empty)));

    let (lower, declaration) = declare(1, 17, next.payload().len());
    let (approve, reader) = mpsc::sync_channel(1);
    connection
        .reserve(declaration, Instant::now(), approve)
        .unwrap();
    complete(&mut connection, reader.try_recv().unwrap(), lower, &next);
    assert!(matches!(native.try_recv(), Ok(GateCommand::Decide(_))));
    assert_eq!(connection.last_id, parent.get());
}

#[test]
fn a_native_answer_at_cutoff_waits_for_the_flushed_walk_receipt() {
    use std::sync::mpsc;

    use dageist_engine_contract::polars::QueryError;
    use dageist_engine_contract::wire::{
        WireEngineError, WireResult, WireSchema, WireStepId, WireWalkTurn,
    };
    use dageist_engine_contract::{EngineError, Schema, StepId};

    let epoch = Epoch::new(1).unwrap();
    let parent = RequestId::new(2).unwrap();
    let turn = WireDocumentTurn {
        request: parent,
        ordinal: 0,
    };
    let due = Instant::now() + Duration::from_secs(5);
    let mut connection = Connection::new(epoch, false);
    connection.document_policy = Some(TimeZonePolicy::Validate);
    let (decisions, _native) = mpsc::sync_channel(1);
    let mut document = Conversation::new(decisions);
    document
        .queue(WireWalkTurn {
            index: 0,
            id: WireStepId::from_model(&StepId::new("first").unwrap()),
            ordinal: 0,
            schema: WireSchema::from_model(&Schema::default()).unwrap(),
        })
        .unwrap();
    connection.open(
        parent,
        due,
        Phase::Active {
            expired: WireReply::Document(WireResult::Engine(WireEngineError::from_model(
                &EngineError::deadline_exceeded("engine request"),
            ))),
            stop: None,
            ready: None,
        },
    );
    connection.requests.get_mut(&parent).unwrap().document = Some(Box::new(ActiveDocument::new(
        document,
        super::super::document::NamedFrames::default(),
    )));
    let (writes, writer) = mpsc::sync_channel(1);
    assert!(matches!(
        connection.publish_ready(&writes).unwrap(),
        Publication::Started
    ));
    assert_eq!(connection.due(), Some((parent, due)));
    let mut frames = Vec::new();
    let command = writer.recv().unwrap();
    assert_eq!(command.scope(), WriteScope::Walk(turn));
    assert_eq!(
        command.write(&mut frames, &Lifecycle::default()).unwrap(),
        WriteStatus::Flushed,
    );
    // The native schema resolution may time out while the completed Walk's receipt
    // is still in transit. The parent cutoff must remain armed.
    assert_eq!(connection.due(), Some((parent, due)));
    let wrong = WireDocumentTurn { ordinal: 1, ..turn };
    assert!(
        connection
            .acknowledge(WriteScope::Walk(wrong), Ok(WriteStatus::Flushed))
            .is_err()
    );
    assert_eq!(connection.writer, Some(WriteScope::Walk(turn)));
    let answer = operations::Outcome::Document(Err(QueryError::Engine(
        EngineError::deadline_exceeded("document walk"),
    )));
    let notice = connection
        .answered(parent, Ok(answer), due)
        .unwrap()
        .unwrap();
    assert!(connection.due().is_none());
    assert_eq!(connection.writer, Some(WriteScope::Walk(turn)));
    assert!(writer.try_recv().is_err());

    let (events, inbound) = mpsc::sync_channel(2);
    for scope in [WriteScope::Walk(turn), WriteScope::Request(parent)] {
        events
            .send(Event::Written {
                scope,
                written: Ok(WriteStatus::Flushed),
            })
            .unwrap();
    }
    retire(
        &mut EventInbox::new(&inbound),
        &writes,
        connection.writer,
        None,
        notice,
    )
    .unwrap();
    let WriteCommand::Control(terminal, None) = writer.try_recv().unwrap() else {
        panic!("expected the typed schema resolution retirement control after the Walk receipt");
    };
    assert_eq!(terminal.epoch(), epoch);
    assert_eq!(terminal.request_id(), Some(parent));
    let ControlBody::Reply(WireReply::Document(WireResult::Engine(error))) = terminal.into_body()
    else {
        panic!("expected the original schema resolution deadline");
    };
    let error = error.into_model();
    assert!(error.is_deadline_exceeded());
    assert_eq!(error.to_string(), "engine request: deadline exceeded");
}

#[test]
fn a_queued_walk_follows_the_final_arrow_acknowledgement() {
    use dageist_engine_contract::wire::{WireSchema, WireStepId, WireWalkTurn};
    use dageist_engine_contract::{Schema, StepId};

    let epoch = Epoch::new(1).unwrap();
    let arrow = RequestId::new(2).unwrap();
    let plan = RequestId::new(3).unwrap();
    let mut connection = Connection::new(epoch, false);
    connection.document_policy = Some(TimeZonePolicy::Validate);
    let deadline = Instant::now() + Duration::from_secs(5);
    connection.open(
        arrow,
        deadline,
        Phase::Writing {
            deadline: None,
            settlement: None,
        },
    );
    connection.arrow = Some(ArrowOutput {
        id: arrow,
        next_is_final: true,
        offer_direct: true,
    });
    let (decisions, _native) = std::sync::mpsc::sync_channel(1);
    let mut document = Conversation::new(decisions);
    document
        .queue(WireWalkTurn {
            index: 0,
            id: WireStepId::from_model(&StepId::new("first").unwrap()),
            ordinal: 0,
            schema: WireSchema::from_model(&Schema::try_from_columns(Vec::new()).unwrap()).unwrap(),
        })
        .unwrap();
    connection.open(
        plan,
        deadline,
        Phase::Active {
            expired: WireReply::Document(dageist_engine_contract::wire::WireResult::Value(None)),
            stop: None,
            ready: None,
        },
    );
    connection.requests.get_mut(&plan).unwrap().document = Some(Box::new(ActiveDocument::new(
        document,
        super::super::document::NamedFrames::default(),
    )));
    let (sender, writer) = std::sync::mpsc::sync_channel(1);
    assert!(matches!(
        connection.publish_ready(&sender).unwrap(),
        Publication::Started
    ));
    assert!(matches!(writer.try_recv(), Ok(WriteCommand::AdvanceArrow(id)) if id == arrow));
    assert!(matches!(
        connection.publish_ready(&sender).unwrap(),
        Publication::None
    ));
    connection
        .acknowledge(WriteScope::Request(arrow), Ok(WriteStatus::Flushed))
        .unwrap();
    assert!(matches!(
        connection.publish_ready(&sender).unwrap(),
        Publication::Started
    ));
    assert!(
        matches!(writer.try_recv(), Ok(WriteCommand::Walk { scope, .. }) if scope.request == plan && scope.ordinal == 0)
    );
    assert_eq!(connection.requests[&plan].deadline, deadline);
}

#[test]
fn a_zero_budget_reserves_the_id_without_granting_chunk_retention() {
    use dageist_engine_contract::wire::{ControlStream, FrameKind};
    use std::sync::mpsc::{self, TryRecvError};

    let epoch = Epoch::new(1).expect("an epoch");
    let id = RequestId::new(3).expect("a request");
    let stream = StreamId::new(5).expect("a stream");
    let declared = WireControl::new(
        epoch,
        Some(id),
        ControlBody::Transfer(ControlStream {
            stream,
            length: u64::try_from(FrameKind::Control.payload_limit()).unwrap() + 1,
            remaining_ms: Some(0),
            role: TransferRole::Request,
        }),
    )
    .expect("a correlated declaration");
    let mut connection = Connection::new(epoch, false);
    let (approve, grant) = mpsc::sync_channel(1);
    connection
        .reserve(declared, Instant::now(), approve)
        .expect("a reserved transfer");
    assert!(matches!(grant.try_recv(), Err(TryRecvError::Disconnected)));
    assert_eq!(connection.last_id, id.get());
    let DeadlineAction::Retire(Some(notice)) = connection.expired(id).unwrap() else {
        panic!("a terminal notice")
    };
    assert_eq!(notice.request_id(), Some(id));
    assert!(matches!(
        notice.into_body(),
        ControlBody::TransferExpired { stream: actual } if actual == stream
    ));
}

#[test]
fn working_rows_settlement_closes_only_its_scope_in_either_ack_order() {
    use dageist_engine_contract::EngineError;

    let epoch = Epoch::new(1).expect("an epoch");
    let other = Epoch::new(2).expect("another epoch");
    let id = RequestId::new(3).expect("a request");
    let next = RequestId::new(4).expect("another request");
    let stop = |epoch, id| {
        WireControl::new(
            epoch,
            Some(id),
            ControlBody::Stop {
                call: StoppableCall::WorkingRows,
            },
        )
        .unwrap()
    };
    let settle = |epoch, id| {
        WireControl::new(
            epoch,
            Some(id),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            },
        )
        .unwrap()
    };
    let next_request = || {
        WireControl::new(
            epoch,
            Some(next),
            ControlBody::Request(WireRequest {
                remaining_ms: 5_000,
                parent_document: None,
                operation: operations::examples::question(),
            }),
        )
        .unwrap()
    };

    for ack_first in [false, true] {
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut connection = Connection::new(epoch, false);
        connection.open(
            id,
            deadline,
            Phase::Active {
                expired: Operation::WorkingRows {
                    frame: Err(EngineError::request("test", "an unused frame")),
                    rows: 0,
                    stop: StopSignal::default(),
                }
                .expired(),
                stop: Some(StopSignal::default()),
                ready: None,
            },
        );
        let early = Instant::now();
        assert!(
            connection
                .settle_request(&settle(epoch, id), early, StoppableCall::WorkingRows)
                .is_err()
        );
        let first_write = FirstWriteClaim::new(deadline);
        let scope = WriteScope::Request(id);
        connection.writer = Some(scope);
        connection.requests.get_mut(&id).unwrap().phase = Phase::Writing {
            deadline: Some(WritingDeadline {
                claim: first_write.clone(),
                expired: operations::examples::answer(),
            }),
            settlement: Some(SettlementScope {
                kind: StoppableCall::WorkingRows,
                stop: StopSignal::default(),
                first_write: first_write.clone(),
            }),
        };
        let command = WriteCommand::Control(
            reply(epoch, id, operations::examples::answer()).unwrap(),
            Some(first_write.clone()),
        );
        assert_eq!(
            command
                .write(&mut Vec::new(), &Lifecycle::default())
                .unwrap(),
            WriteStatus::Flushed
        );
        let claimed = first_write.first().unwrap();
        let early = claimed - Duration::from_nanos(1);
        if ack_first {
            assert!(
                connection
                    .acknowledge(scope, Ok(WriteStatus::Flushed))
                    .unwrap()
            );
        }
        assert_eq!(connection.due(), Some((id, deadline)));
        assert!(
            connection
                .settle_request(&settle(epoch, id), early, StoppableCall::WorkingRows)
                .is_err()
        );
        assert!(
            connection
                .settle_request(&settle(other, id), claimed, StoppableCall::WorkingRows)
                .is_err()
        );
        assert!(
            connection
                .settle_request(&settle(epoch, next), claimed, StoppableCall::WorkingRows)
                .is_err()
        );
        let next_received = Instant::now();
        connection
            .accept(next_request(), next_received, ResumeInput::detached())
            .unwrap();
        assert!(
            connection
                .stop_request(&stop(other, id), StoppableCall::WorkingRows)
                .is_err()
        );
        assert!(
            connection
                .stop_request(&stop(epoch, next), StoppableCall::WorkingRows)
                .is_err()
        );
        assert!(
            connection
                .stop_request(&stop(epoch, id), StoppableCall::WorkingRows)
                .is_ok()
        );
        assert!(
            connection
                .stop_request(&stop(epoch, id), StoppableCall::WorkingRows)
                .is_err()
        );

        connection
            .accept(settle(epoch, id), claimed, ResumeInput::detached())
            .unwrap();
        assert_eq!(
            connection.due(),
            Some((next, next_received + Duration::from_secs(5)))
        );
        assert_eq!(connection.requests.contains_key(&id), !ack_first);
        assert!(
            connection
                .stop_request(&stop(epoch, id), StoppableCall::WorkingRows)
                .is_err()
        );
        assert!(
            connection
                .settle_request(&settle(epoch, id), claimed, StoppableCall::WorkingRows)
                .is_err()
        );
        assert!(
            connection
                .settle_request(&settle(epoch, next), claimed, StoppableCall::WorkingRows)
                .is_err()
        );
        if !ack_first {
            assert!(connection.requests.contains_key(&id));
            assert!(
                connection
                    .acknowledge(scope, Ok(WriteStatus::Flushed))
                    .unwrap()
            );
        }
        assert!(!connection.requests.contains_key(&id));
        assert_eq!(connection.ready().map(|pending| pending.id), Some(next));
    }
}

#[test]
fn working_rows_rejects_settlement_while_the_terminal_is_unclaimed() {
    use std::num::NonZeroU64;
    use std::sync::mpsc;
    use std::thread;

    use dageist_engine_contract::wire::{HandleKind, WireHandle, WireOperation, WireResult};

    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(1).unwrap();
    let lifecycle = &Arc::new(Lifecycle::default());
    let (events, incoming) = mpsc::sync_channel(4);
    let (jobs, tasks) = mpsc::sync_channel(1);
    let (writes, outgoing) = mpsc::sync_channel(1);
    thread::scope(move |scope| {
        let dispatch = scope.spawn(move || {
            serve(
                epoch,
                &incoming,
                |job| {
                    jobs.try_send(job)
                        .map_err(|_| WorkerError::Protocol("native test lane unavailable"))
                },
                lifecycle,
                &writes,
                false,
                None,
            )
        });
        let request = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Request(WireRequest {
                remaining_ms: 5_000,
                parent_document: None,
                operation: WireOperation::WorkingRows {
                    frame: WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame),
                    rows: 1,
                },
            }),
        )
        .unwrap();
        events
            .send(Event::Received(
                request,
                Instant::now(),
                ResumeInput::detached(),
            ))
            .unwrap();
        let job = tasks
            .recv_timeout(Duration::from_secs(2))
            .expect("native job is admitted");
        let completed_id = job.permit.request_id();
        drop(job);
        events
            .send(Event::Answered {
                id: completed_id,
                answer: Ok(operations::Outcome::Materialized(Ok(None))),
            })
            .unwrap();
        let WriteCommand::Direct {
            id: written_id,
            frame: terminal,
            first_write: Some(claim),
        } = outgoing
            .recv_timeout(Duration::from_secs(2))
            .expect("the terminal is queued")
        else {
            panic!("the terminal reply needs its first-write claim");
        };
        let terminal = WireControl::decode(&terminal).unwrap();
        assert_eq!(written_id, id);
        assert_eq!(terminal.request_id(), Some(id));
        assert!(matches!(
            terminal.body(),
            ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(None)))
        ));
        assert!(claim.first().is_none());

        let early = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            },
        )
        .unwrap();
        events
            .send(Event::Received(
                early,
                Instant::now(),
                ResumeInput::detached(),
            ))
            .unwrap();
        let _ = events.send(Event::InputEnded);
        assert!(matches!(
            dispatch.join().unwrap(),
            Err(WorkerError::Protocol(
                "settlement arrived before the working rows reply write"
            ))
        ));
    });
}

#[test]
fn retirement_checks_the_prior_and_terminal_receipt_scopes() {
    use std::sync::mpsc;

    use dageist_engine_contract::EngineError;
    use dageist_engine_contract::wire::{WireEngineError, WireResult};

    let epoch = Epoch::new(1).unwrap();
    let previous = WriteScope::Request(RequestId::new(1).unwrap());
    let expired = RequestId::new(2).unwrap();
    let terminal = WriteScope::Request(expired);
    let connection = WriteScope::Connection;
    for (prior_receipt, terminal_receipt, sends_terminal, succeeds) in [
        (terminal, terminal, false, false),
        (previous, connection, true, false),
        (previous, terminal, true, true),
    ] {
        let (events, inbound) = mpsc::sync_channel(2);
        let (writes, outbound) = mpsc::sync_channel(1);
        for scope in [prior_receipt, terminal_receipt] {
            events
                .send(Event::Written {
                    scope,
                    written: Ok(WriteStatus::Flushed),
                })
                .unwrap();
        }
        let notice = reply(
            epoch,
            expired,
            WireReply::Schema(WireResult::Engine(WireEngineError::from_model(
                &EngineError::deadline_exceeded("engine request"),
            ))),
        )
        .unwrap();
        let result = retire(
            &mut EventInbox::new(&inbound),
            &writes,
            Some(previous),
            None,
            notice,
        );
        if succeeds {
            result.unwrap();
        } else {
            assert!(matches!(
                result,
                Err(WorkerError::Protocol(
                    "stdout acknowledgement has the wrong scope"
                ))
            ));
        }
        if sends_terminal {
            let command = outbound.try_recv().unwrap();
            assert_eq!(command.scope(), terminal);
            let WriteCommand::Control(control, None) = command else {
                panic!("expected the existing typed retirement control");
            };
            let ControlBody::Reply(WireReply::Schema(WireResult::Engine(error))) =
                control.into_body()
            else {
                panic!("expected the original typed deadline");
            };
            assert!(error.into_model().is_deadline_exceeded());
        } else {
            assert!(outbound.try_recv().is_err());
        }
    }
}

#[test]
fn expiry_withholds_an_unclaimed_reply_and_preserves_its_typed_terminal() {
    use dageist_engine_contract::EngineError;
    use dageist_engine_contract::wire::{WireEngineError, WireResult};

    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(1).unwrap();
    let scope = WriteScope::Request(id);
    let deadline = Instant::now();
    let claim = FirstWriteClaim::new(deadline);
    let mut connection = Connection::new(epoch, false);
    connection.open(
        id,
        deadline,
        Phase::Writing {
            deadline: Some(WritingDeadline {
                claim: claim.clone(),
                expired: WireReply::Schema(WireResult::Engine(WireEngineError::from_model(
                    &EngineError::deadline_exceeded("engine request"),
                ))),
            }),
            settlement: None,
        },
    );
    connection.writer = Some(scope);
    let original = WriteCommand::Control(
        reply(epoch, id, operations::examples::answer()).unwrap(),
        Some(claim.clone()),
    );
    let DeadlineAction::Retire(Some(notice)) = connection.expired(id).unwrap() else {
        panic!("an unclaimed reply has a typed retirement terminal");
    };
    assert_eq!(notice.request_id(), Some(id));
    let ControlBody::Reply(WireReply::Schema(WireResult::Engine(error))) = notice.into_body()
    else {
        panic!("the request keeps its typed deadline");
    };
    assert!(error.into_model().is_deadline_exceeded());
    let mut wire = Vec::new();
    assert_eq!(
        original.write(&mut wire, &Lifecycle::default()).unwrap(),
        WriteStatus::ExpiredBeforeStart
    );
    assert!(wire.is_empty());
    assert!(claim.first().is_none());
}

#[test]
fn timely_settlement_is_found_behind_other_events_without_reordering_them() {
    use std::sync::mpsc;

    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(1).unwrap();
    let later = RequestId::new(2).unwrap();
    let scope = WriteScope::Request(id);
    let deadline = Instant::now() + Duration::from_secs(5);
    let claim = FirstWriteClaim::new(deadline);
    let mut connection = Connection::new(epoch, false);
    connection.open(
        id,
        deadline,
        Phase::Writing {
            deadline: Some(WritingDeadline {
                claim: claim.clone(),
                expired: operations::examples::answer(),
            }),
            settlement: Some(SettlementScope {
                kind: StoppableCall::WorkingRows,
                stop: StopSignal::default(),
                first_write: claim.clone(),
            }),
        },
    );
    connection.writer = Some(scope);
    let command = WriteCommand::Control(
        reply(epoch, id, operations::examples::answer()).unwrap(),
        Some(claim.clone()),
    );
    assert_eq!(
        command
            .write(&mut Vec::new(), &Lifecycle::default())
            .unwrap(),
        WriteStatus::Flushed
    );
    let received = claim.first().unwrap();
    let (sender, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let mut inbox = EventInbox::new(&events);
    let settled = || {
        WireControl::new(
            epoch,
            Some(id),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            },
        )
        .unwrap()
    };
    let (resume, wait) = ResumeInput::pause();
    sender
        .send(Event::Answered {
            id: later,
            answer: Ok(operations::Outcome::Reply(operations::examples::answer())),
        })
        .unwrap();
    sender
        .send(Event::Written {
            scope,
            written: Ok(WriteStatus::Flushed),
        })
        .unwrap();
    sender
        .send(Event::Received(settled(), received, resume))
        .unwrap();

    let Some(Event::Received(control, stamped, resume)) =
        inbox.timely_settlement(epoch, id, deadline, StoppableCall::WorkingRows)
    else {
        panic!("the already queued timely settlement must be found")
    };
    assert_eq!(stamped, received);
    connection.accept(control, stamped, resume).unwrap();
    assert_eq!(wait.try_recv(), Ok(()));
    assert_eq!(connection.due(), None);
    assert!(connection.requests.contains_key(&id));
    assert!(matches!(inbox.next(None).unwrap(), Some(Event::Answered { id, .. }) if id == later));
    let Some(Event::Written { scope, written }) = inbox.next(None).unwrap() else {
        panic!("the original ACK stays after the unrelated completion")
    };
    assert!(connection.acknowledge(scope, written).unwrap());
    assert!(!connection.requests.contains_key(&id));
    sender
        .send(Event::Received(
            settled(),
            deadline,
            ResumeInput::detached(),
        ))
        .unwrap();
    assert!(
        inbox
            .timely_settlement(epoch, id, deadline, StoppableCall::WorkingRows)
            .is_none()
    );
    assert!(
        matches!(inbox.next(None).unwrap(), Some(Event::Received(_, received, _)) if received == deadline)
    );
}

#[test]
fn a_timely_settlement_keeps_the_original_deadline_for_an_incomplete_write() {
    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(1).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let claim = FirstWriteClaim::new(deadline);
    assert!(claim.try_begin());
    let mut connection = Connection::new(epoch, false);
    connection.open(
        id,
        deadline,
        Phase::Writing {
            deadline: Some(WritingDeadline {
                claim: claim.clone(),
                expired: operations::examples::answer(),
            }),
            settlement: Some(SettlementScope {
                kind: StoppableCall::WorkingRows,
                stop: StopSignal::default(),
                first_write: claim.clone(),
            }),
        },
    );
    connection.writer = Some(WriteScope::Request(id));
    let control = WireControl::new(
        epoch,
        Some(id),
        ControlBody::Settle {
            call: StoppableCall::WorkingRows,
        },
    )
    .unwrap();
    connection
        .accept(control, claim.first().unwrap(), ResumeInput::detached())
        .unwrap();
    assert!(
        connection
            .requests
            .get(&id)
            .unwrap()
            .phase
            .settlement()
            .is_none()
    );
    assert_eq!(connection.due(), Some((id, deadline)));
    assert!(matches!(
        connection.expired(id).unwrap(),
        DeadlineAction::Retire(None)
    ));
}

#[test]
fn retirement_uses_an_in_hand_writer_error_without_waiting_for_another_receipt() {
    use std::sync::mpsc;

    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(1).unwrap();
    let scope = WriteScope::Request(id);
    let deadline = Instant::now();
    let claim = FirstWriteClaim::new(deadline);
    let mut connection = Connection::new(epoch, false);
    connection.open(
        id,
        deadline,
        Phase::Writing {
            deadline: Some(WritingDeadline {
                claim,
                expired: operations::examples::answer(),
            }),
            settlement: None,
        },
    );
    connection.writer = Some(scope);
    let (_sender, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let (writes, commands) = mpsc::sync_channel(1);
    let mut inbox = EventInbox::new(&events);
    inbox.pending.push_front(Event::Written {
        scope,
        written: Err(WorkerError::Protocol("synthetic writer failure")),
    });
    assert!(matches!(
        connection.retire_expired(id, &mut inbox, &writes, false),
        Err(WorkerError::Protocol("synthetic writer failure"))
    ));
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_timely_ordinary_flush_disarms_its_deadline_but_ack_releases_credit() {
    let epoch = Epoch::new(1).unwrap();
    let id = RequestId::new(1).unwrap();
    let scope = WriteScope::Request(id);
    let deadline = Instant::now() + Duration::from_secs(5);
    let claim = FirstWriteClaim::new(deadline);
    let mut connection = Connection::new(epoch, false);
    connection.open(
        id,
        deadline,
        Phase::Writing {
            deadline: Some(WritingDeadline {
                claim: claim.clone(),
                expired: operations::examples::answer(),
            }),
            settlement: None,
        },
    );
    connection.writer = Some(scope);
    let command = WriteCommand::Control(
        reply(epoch, id, operations::examples::answer()).unwrap(),
        Some(claim),
    );
    assert_eq!(connection.due(), Some((id, deadline)));
    let mut wire = Vec::new();
    assert_eq!(
        command.write(&mut wire, &Lifecycle::default()).unwrap(),
        WriteStatus::Flushed
    );
    assert!(!wire.is_empty());
    assert_eq!(connection.due(), None);
    assert!(matches!(
        connection.expired(id).unwrap(),
        DeadlineAction::Flushed
    ));
    assert!(connection.requests.contains_key(&id));
    assert!(
        connection
            .acknowledge(scope, Ok(WriteStatus::Flushed))
            .unwrap()
    );
    assert!(!connection.requests.contains_key(&id));
}

#[test]
fn nonfinal_arrow_turn_holds_credit_and_keeps_the_original_deadline() {
    use std::sync::mpsc::{self, TryRecvError};

    let epoch = Epoch::new(1).unwrap();
    let first = RequestId::new(1).unwrap();
    let scope = WriteScope::Request(first);
    let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
    let now = Instant::now();
    let deadline = now + Duration::from_secs(5);
    let mut connection = full_credit(epoch, deadline, None);
    let claim = FirstWriteClaim::new(deadline);
    assert!(claim.try_begin());
    connection.requests.get_mut(&first).unwrap().phase = Phase::Writing {
        deadline: Some(WritingDeadline {
            claim,
            expired: operations::examples::answer(),
        }),
        settlement: None,
    };
    connection.arrow = Some(ArrowOutput {
        id: first,
        next_is_final: false,
        offer_direct: false,
    });
    let opening = || {
        WireControl::new(
            epoch,
            Some(next),
            ControlBody::Request(WireRequest {
                remaining_ms: 10_000,
                parent_document: None,
                operation: operations::examples::question(),
            }),
        )
        .unwrap()
    };
    assert!(
        connection
            .acknowledge(scope, Ok(WriteStatus::Flushed))
            .is_err()
    );
    assert!(
        connection
            .accept(opening(), now, ResumeInput::detached())
            .is_err()
    );
    connection.arrow_boundary(first, true).unwrap();
    assert!(connection.writer.is_none());
    assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
    assert_eq!(connection.due(), Some((first, deadline)));

    let (writes, commands) = mpsc::sync_channel(1);
    assert!(matches!(
        connection.publish_ready(&writes).unwrap(),
        Publication::Started
    ));
    assert!(matches!(commands.try_recv(), Ok(WriteCommand::AdvanceArrow(id)) if id == first));
    let (resume, wait) = ResumeInput::pause();
    connection.accept(opening(), now, resume).unwrap();
    assert!(matches!(wait.try_recv(), Err(TryRecvError::Empty)));
    assert!(
        connection
            .acknowledge(scope, Ok(WriteStatus::Flushed))
            .unwrap()
    );
    assert!(connection.arrow.is_none());
    connection.promote_parked().unwrap();
    assert_eq!(wait.try_recv(), Ok(()));
    assert!(connection.requests.contains_key(&next));
}

#[test]
fn typed_retirement_uses_a_matching_arrow_boundary_without_acking_its_body() {
    use std::sync::mpsc;

    use dageist_engine_contract::EngineError;
    use dageist_engine_contract::wire::WireResult;
    let epoch = Epoch::new(1).unwrap();
    let arrow = RequestId::new(1).unwrap();
    let expired = RequestId::new(2).unwrap();
    let operation = Operation::Schema(Err(EngineError::request("test", "unused frame")));
    let notice = reply(epoch, expired, operation.expired()).unwrap();
    let (events, incoming) = mpsc::sync_channel(2);
    let (writes, outgoing) = mpsc::sync_channel(1);
    events
        .send(Event::ArrowBoundary {
            id: arrow,
            next_is_final: false,
        })
        .unwrap();
    events
        .send(Event::Written {
            scope: WriteScope::Request(expired),
            written: Ok(WriteStatus::Flushed),
        })
        .unwrap();
    retire(
        &mut EventInbox::new(&incoming),
        &writes,
        Some(WriteScope::Request(arrow)),
        Some(arrow),
        notice,
    )
    .unwrap();
    let WriteCommand::Direct {
        id,
        frame,
        first_write: None,
    } = outgoing.try_recv().unwrap()
    else {
        panic!("an independent retirement must use a direct control on open Arrow");
    };
    assert_eq!(id, expired);
    let terminal = WireControl::decode(&frame).unwrap();
    assert_eq!(terminal.request_id(), Some(expired));
    let ControlBody::Reply(WireReply::Schema(WireResult::Engine(error))) = terminal.into_body()
    else {
        panic!("the independent terminal keeps its typed deadline");
    };
    assert!(error.into_model().is_deadline_exceeded());
    assert!(outgoing.try_recv().is_err());
}

fn full_credit(epoch: Epoch, deadline: Instant, settlement: Option<SettlementScope>) -> Connection {
    let mut connection = Connection::new(epoch, false);
    let first = RequestId::new(1).unwrap();
    let output_deadline = settlement.as_ref().map(|scope| WritingDeadline {
        claim: scope.first_write.clone(),
        expired: operations::examples::answer(),
    });
    connection.open(
        first,
        deadline,
        Phase::Writing {
            deadline: output_deadline,
            settlement,
        },
    );
    connection.writer = Some(WriteScope::Request(first));
    for id in 2..=u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() {
        connection.open(
            RequestId::new(id).unwrap(),
            deadline,
            Phase::Active {
                expired: operations::examples::answer(),
                stop: None,
                ready: None,
            },
        );
    }
    connection
}

#[test]
fn the_memory_has_a_slot_beside_the_outstanding_requests_and_is_open_once() {
    let epoch = Epoch::new(1).unwrap();
    let limit = u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap();
    let now = Instant::now();
    let deadline = now + Duration::from_secs(10);
    let ask = |id: u64, operation: WireOperation| {
        WireControl::new(
            epoch,
            RequestId::new(id),
            ControlBody::Request(WireRequest {
                remaining_ms: 10_000,
                parent_document: None,
                operation,
            }),
        )
        .unwrap()
    };

    let mut connection = full_credit(epoch, deadline, None);
    assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);
    connection
        .accept(
            ask(limit + 1, WireOperation::Memory),
            now,
            ResumeInput::detached(),
        )
        .expect("the memory has a place of its own");
    assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS + 1);
    assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);
    assert!(
        connection
            .accept(
                ask(limit + 2, WireOperation::Memory),
                now,
                ResumeInput::detached()
            )
            .is_err(),
        "a second request for the memory while one is open"
    );

    // A request that is not the memory's still waits for credit when eight are open.
    let mut full = full_credit(epoch, deadline, None);
    let (resume, _wait) = ResumeInput::pause();
    full.accept(
        ask(limit + 1, operations::examples::question()),
        now,
        resume,
    )
    .unwrap();
    assert_eq!(full.requests.len(), MAX_OUTSTANDING_REQUESTS);
    assert!(full.parked.is_some());
}

#[test]
fn a_memory_request_may_arrive_while_the_reply_to_the_last_is_being_written() {
    let epoch = Epoch::new(1).unwrap();
    let limit = u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap();
    let now = Instant::now();
    let ask = |id: u64| {
        WireControl::new(
            epoch,
            RequestId::new(id),
            ControlBody::Request(WireRequest {
                remaining_ms: 10_000,
                parent_document: None,
                operation: WireOperation::Memory,
            }),
        )
        .unwrap()
    };
    let mut connection = full_credit(epoch, now + Duration::from_secs(10), None);
    connection
        .accept(ask(limit + 1), now, ResumeInput::detached())
        .unwrap();
    // The client frees its slot when it reads the reply, which the worker keeps as a request
    // until its write is acknowledged, so the next one arrives while the last is written.
    let first = RequestId::new(limit + 1).unwrap();
    connection.requests.get_mut(&first).unwrap().phase = Phase::Writing {
        deadline: None,
        settlement: None,
    };
    assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);

    connection
        .accept(ask(limit + 2), now, ResumeInput::detached())
        .expect("a request for the memory while the last reply is written");
    assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS + 2);
    assert_eq!(connection.outstanding(), MAX_OUTSTANDING_REQUESTS);
    // The one that is open is still the only one.
    assert!(
        connection
            .accept(ask(limit + 3), now, ResumeInput::detached())
            .is_err()
    );
}

#[test]
fn full_credit_parks_only_after_settle_and_pins_only_after_the_exact_ack() {
    use super::super::resources::Resource;
    use dageist_engine_contract::wire::{HandleKind, WireOperation};
    use dageist_engine_contract::{Frame, HandleOwner};
    use std::sync::mpsc::TryRecvError;

    let epoch = Epoch::new(1).unwrap();
    let first = RequestId::new(1).unwrap();
    let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
    let received = Instant::now();
    let first_write = FirstWriteClaim::new(received + Duration::from_secs(10));
    assert!(first_write.try_begin());
    let claimed = first_write.first().unwrap();
    let mut connection = full_credit(
        epoch,
        received + Duration::from_secs(10),
        Some(SettlementScope {
            kind: StoppableCall::WorkingRows,
            stop: StopSignal::default(),
            first_write,
        }),
    );
    let handle = connection.resources.next_handle(HandleKind::Frame).unwrap();
    let opening = || {
        WireControl::new(
            epoch,
            Some(next),
            ControlBody::Request(WireRequest {
                remaining_ms: 5_000,
                parent_document: None,
                operation: WireOperation::Schema { frame: handle },
            }),
        )
        .unwrap()
    };
    assert!(matches!(
        connection.accept(opening(), received, ResumeInput::detached()),
        Err(WorkerError::Protocol("too many outstanding requests"))
    ));
    assert!(connection.parked.is_none());

    let settle = WireControl::new(
        epoch,
        Some(first),
        ControlBody::Settle {
            call: StoppableCall::WorkingRows,
        },
    )
    .unwrap();
    connection
        .accept(settle, claimed, ResumeInput::detached())
        .unwrap();
    let (resume, wait) = ResumeInput::pause();
    connection.accept(opening(), received, resume).unwrap();
    assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
    assert!(!connection.requests.contains_key(&next));
    assert_eq!(connection.last_id, next.get() - 1);
    assert_eq!(
        connection.due(),
        Some((next, received + Duration::from_secs(5)))
    );
    connection.promote_parked().unwrap();
    assert!(
        connection
            .acknowledge(WriteScope::Request(next), Ok(WriteStatus::Flushed))
            .is_err()
    );
    assert!(matches!(wait.try_recv(), Err(TryRecvError::Empty)));

    assert!(
        connection
            .acknowledge(WriteScope::Request(first), Ok(WriteStatus::Flushed))
            .unwrap()
    );
    // If the dispatcher had resolved the prospective token earlier, the job would be a typed
    // rejection.
    let owner = HandleOwner::new();
    connection
        .resources
        .publish(
            handle,
            Resource::Frame(Frame::with_payload(&owner, "after ACK")),
        )
        .unwrap();
    connection.promote_parked().unwrap();
    assert_eq!(wait.try_recv(), Ok(()));
    assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
    assert!(connection.parked.is_none());
    let pending = connection.ready().unwrap();
    assert_eq!(pending.id, next);
    assert_eq!(pending.deadline, received + Duration::from_secs(5));
    let Operation::Schema(Ok(frame)) = pending.operation else {
        panic!("pin on admission")
    };
    assert_eq!(frame.payload::<&str>(&owner).unwrap(), &"after ACK");
}

#[test]
fn full_credit_defers_the_transfer_body_then_pins_only_on_completion() {
    use std::sync::mpsc::{self, TryRecvError};

    use dageist_engine_contract::wire::{ControlPacket, FrameKind, HandleKind, WireOperation};
    use dageist_engine_contract::{Frame, HandleOwner};

    use super::super::resources::Resource;

    let epoch = Epoch::new(1).unwrap();
    let prior = WriteScope::Request(RequestId::new(1).unwrap());
    let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
    let received = Instant::now();
    let mut connection = full_credit(epoch, received + Duration::from_secs(10), None);
    let handle = connection.resources.next_handle(HandleKind::Frame).unwrap();
    let column_len = FrameKind::Control.payload_limit();
    let stream = StreamId::new(17).unwrap();
    let request = WireControl::new(
        epoch,
        Some(next),
        ControlBody::Request(WireRequest {
            remaining_ms: 5_000,
            parent_document: None,
            operation: WireOperation::ReadColumn {
                frame: handle,
                column: "c".repeat(column_len),
            },
        }),
    )
    .unwrap();
    let mut packet = ControlPacket::encode(&request, stream).unwrap();
    drop(request);
    let declaration = WireControl::decode(&packet.next_frame().unwrap().unwrap()).unwrap();
    let (approve, grant) = mpsc::sync_channel(1);
    connection.reserve(declaration, received, approve).unwrap();
    assert!(matches!(grant.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
    assert!(!connection.requests.contains_key(&next));
    assert_eq!(
        connection.due(),
        Some((next, received + Duration::from_secs(5)))
    );
    connection.promote_parked().unwrap();
    assert!(
        connection
            .acknowledge(WriteScope::Request(next), Ok(WriteStatus::Flushed))
            .is_err()
    );
    assert!(matches!(grant.try_recv(), Err(TryRecvError::Empty)));

    assert!(
        connection
            .acknowledge(prior, Ok(WriteStatus::Flushed))
            .unwrap()
    );
    connection.promote_parked().unwrap();
    let mut transfer = grant
        .try_recv()
        .expect("the exact prior ACK now permits the body");
    assert!(
        matches!(connection.requests.get(&next).unwrap().phase, Phase::Receiving(found) if found == stream)
    );
    assert!(connection.ready().is_none());
    assert!(connection.resources.frame(handle).unwrap().is_err());
    // A still-prospective frame at grant time distinguishes body approval from pinning.
    let owner = HandleOwner::new();
    connection
        .resources
        .publish(
            handle,
            Resource::Frame(Frame::with_payload(&owner, "after body grant")),
        )
        .unwrap();
    let assembled = loop {
        let frame = packet.next_frame().unwrap().expect("a transfer chunk");
        if let Some(assembled) = transfer.push(&frame).unwrap() {
            break assembled;
        }
    };
    assert!(packet.next_frame().unwrap().is_none());
    let (resume, wait) = ResumeInput::pause();
    connection.completed(assembled, resume).unwrap();
    assert_eq!(wait.try_recv(), Ok(()));
    let release = WireControl::new(epoch, None, ControlBody::Release(vec![handle])).unwrap();
    connection
        .accept(release, received, ResumeInput::detached())
        .unwrap();
    let pending = connection.ready().unwrap();
    assert_eq!(pending.id, next);
    assert_eq!(pending.deadline, received + Duration::from_secs(5));
    let Operation::ReadColumn {
        frame: Ok(frame),
        column,
    } = pending.operation
    else {
        panic!("the completed operation now owns its frame pin");
    };
    assert_eq!(column.len(), column_len);
    assert_eq!(frame.payload::<&str>(&owner).unwrap(), &"after body grant");
}

#[test]
fn parked_direct_expiry_is_typed_and_wakes_the_input() {
    use std::sync::mpsc::TryRecvError;

    let epoch = Epoch::new(1).unwrap();
    let next = RequestId::new(u64::try_from(MAX_OUTSTANDING_REQUESTS).unwrap() + 1).unwrap();
    let received = Instant::now();
    let mut connection = full_credit(epoch, received + Duration::from_secs(10), None);
    let opening = WireControl::new(
        epoch,
        Some(next),
        ControlBody::Request(WireRequest {
            remaining_ms: 0,
            parent_document: None,
            operation: operations::examples::question(),
        }),
    )
    .unwrap();
    let (resume, wait) = ResumeInput::pause();
    connection.accept(opening, received, resume).unwrap();
    assert_eq!(connection.due(), Some((next, received)));
    let DeadlineAction::Retire(Some(notice)) = connection.expired(next).unwrap() else {
        panic!("a parked terminal notice")
    };
    assert_eq!(notice.request_id(), Some(next));
    assert!(
        matches!(notice.into_body(), ControlBody::Reply(WireReply::Ask(
            dageist_engine_contract::wire::WireQueryAnswer::ParseDate(
                dageist_engine_contract::wire::WireResult::Engine(error)
            )
        )) if error.clone().into_model().is_deadline_exceeded())
    );
    assert!(matches!(wait.try_recv(), Err(TryRecvError::Disconnected)));
    assert_eq!(connection.requests.len(), MAX_OUTSTANDING_REQUESTS);
}

#[test]
fn the_next_record_pins_and_computes_before_the_exact_prior_write_ack() {
    use dageist_engine_contract::wire::{HandleKind, WireOperation};
    use dageist_engine_contract::{Frame, HandleOwner};

    use super::super::resources::Resource;

    let epoch = Epoch::new(1).unwrap();
    let prior_id = RequestId::new(2).unwrap();
    let prior = WriteScope::Request(prior_id);
    let id = RequestId::new(3).unwrap();
    let received = Instant::now();
    let owner = HandleOwner::new();
    let frame = Frame::with_payload(&owner, "pinned before prior acknowledgement");
    let mut connection = Connection::new(epoch, false);
    let handle = connection.resources.next_handle(HandleKind::Frame).unwrap();
    connection
        .resources
        .publish(handle, Resource::Frame(frame))
        .unwrap();
    connection.open(
        prior_id,
        received,
        Phase::Writing {
            deadline: None,
            settlement: None,
        },
    );
    connection.writer = Some(prior);
    let request = WireControl::new(
        epoch,
        Some(id),
        ControlBody::Request(WireRequest {
            remaining_ms: 5_000,
            parent_document: None,
            operation: WireOperation::Schema { frame: handle },
        }),
    )
    .unwrap();
    connection
        .accept(request, received, ResumeInput::detached())
        .unwrap();
    let release = WireControl::new(epoch, None, ControlBody::Release(vec![handle])).unwrap();
    connection
        .accept(release, received, ResumeInput::detached())
        .unwrap();
    assert!(connection.resources.frame(handle).unwrap().is_err());
    assert_eq!(connection.requests.len(), 2);
    assert_eq!(
        connection.due(),
        Some((id, received + Duration::from_secs(5)))
    );
    let pending = connection.ready().unwrap();
    assert_eq!(pending.id, id);
    let Operation::Schema(Ok(frame)) = pending.operation else {
        panic!("the next record kept its admitted frame pin");
    };
    assert_eq!(
        frame.payload::<&str>(&owner).unwrap(),
        &"pinned before prior acknowledgement"
    );

    assert!(matches!(
        connection.acknowledge(WriteScope::Request(id), Ok(WriteStatus::Flushed)),
        Err(WorkerError::Protocol(
            "stdout acknowledgement has the wrong scope"
        ))
    ));
    assert!(connection.requests.contains_key(&prior_id));
    assert!(
        connection
            .acknowledge(prior, Ok(WriteStatus::Flushed))
            .unwrap()
    );
    assert!(connection.requests.is_empty());
}
