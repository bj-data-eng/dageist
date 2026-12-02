use std::cell::Cell;

use dageist_engine_contract::wire::{
    ChunkAddress, ControlBody, ControlError, ControlPacket, ControlStream, ControlTransfer, Epoch,
    FrameKind, RequestId, StreamId, TransferError, TransferRole, WireCall, WireChunk,
    WireContinuation, WireControl, WireDecision, WireDocumentDtype, WireDocumentTurn, WireFrame,
    WireLiteralValue, WireOperation, WireQuery, WireQueryAnswer, WireReply, WireRequest,
    WireResult, WireScalar, WireSchema, WireStepId, WireWalkTurn,
};
use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, Field, Given, LiteralValue, Scalar, ScalarValue, Schema, StepId,
    TimeZonePolicy, Value,
};

const EPOCH: Epoch = Epoch::new(3).unwrap();
const ID: RequestId = RequestId::new(7).unwrap();
const STREAM: StreamId = StreamId::new(11).unwrap();
const CONTROL_LIMIT: usize = 8 * 1024 * 1024;
const TRANSFER_LIMIT: usize = 64 * 1024 * 1024;
const CHUNK_DATA: usize = 1024 * 1024 - 28;

fn turn(request: u64, ordinal: u64) -> WireDocumentTurn {
    WireDocumentTurn {
        request: RequestId::new(request).unwrap(),
        ordinal,
    }
}

fn request(
    text: &str,
    remaining_ms: u64,
    parent_document: Option<WireDocumentTurn>,
) -> WireControl {
    let dtype = DocumentDtype::new(Dtype::String, TimeZonePolicy::Validate).unwrap();
    WireControl::new(
        EPOCH,
        Some(ID),
        ControlBody::Request(WireRequest {
            remaining_ms,
            parent_document,
            operation: WireOperation::AskBatch(vec![WireQuery::TypedLiteral {
                value: WireLiteralValue::from_model(&LiteralValue::String(text.to_owned())),
                dtype: WireDocumentDtype::from_model(&dtype).unwrap(),
            }]),
        }),
    )
    .unwrap()
}

fn reply(value: &Scalar) -> WireControl {
    WireControl::new(
        EPOCH,
        Some(ID),
        ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::TypedLiteral(
            WireResult::Value(WireScalar::from_model(value).unwrap()),
        )])),
    )
    .unwrap()
}

fn metadata(length: usize, remaining_ms: Option<u64>, role: TransferRole) -> ControlStream {
    ControlStream {
        stream: STREAM,
        length: u64::try_from(length).unwrap(),
        remaining_ms,
        role,
    }
}

fn chunk(address: ChunkAddress, bytes: &[u8]) -> WireFrame {
    WireChunk::encode(address, bytes).unwrap()
}

fn receive(
    mut packet: ControlPacket,
    role: TransferRole,
    remaining_ms: Option<u64>,
) -> WireControl {
    assert_eq!(packet.stream_id(), Some(STREAM));
    let first = packet.next_frame().unwrap().unwrap();
    let declaration = WireControl::decode(&first).unwrap();
    assert_eq!(declaration.epoch(), EPOCH);
    assert_eq!(declaration.request_id(), Some(ID));
    let ControlBody::Transfer(declaration) = declaration.into_body() else {
        panic!("transfer declaration expected");
    };
    assert_eq!(declaration.stream, STREAM);
    assert_eq!(declaration.remaining_ms, remaining_ms);
    assert_eq!(declaration.role, role);
    assert!(declaration.length > u64::try_from(CONTROL_LIMIT).unwrap());

    let mut transfer = ControlTransfer::new(EPOCH, ID, declaration, role).unwrap();
    let mut remaining = usize::try_from(declaration.length).unwrap();
    let mut ordinal = 0;
    while let Some(frame) = packet.next_frame().unwrap() {
        let data = WireChunk::decode(&frame).unwrap();
        assert_eq!(
            data.address(),
            ChunkAddress::new(EPOCH, ID, STREAM, ordinal)
        );
        assert_eq!(data.bytes().len(), remaining.min(CHUNK_DATA));
        remaining -= data.bytes().len();
        let completed = transfer.push(&frame).unwrap();
        if remaining == 0 {
            assert!(packet.next_frame().unwrap().is_none());
            transfer.finish().unwrap();
            return completed.expect("exact byte count completes");
        }
        assert!(completed.is_none());
        ordinal += 1;
    }
    panic!("transfer ended early");
}

#[test]
fn large_typed_query_and_answer_round_trip_through_sequential_chunks() {
    let text = "a".repeat(CONTROL_LIMIT);
    let budget = Cell::new(155);
    let original = request(&text, 99, None);
    let packet = ControlPacket::encode_request(&original, STREAM, || budget.replace(0)).unwrap();
    assert_eq!(budget.get(), 0);
    let decoded = receive(packet, TransferRole::Request, Some(155));
    let ControlBody::Request(decoded) = decoded.into_body() else {
        panic!("completed request expected");
    };
    assert_eq!(decoded.remaining_ms, 155);
    assert!(decoded.parent_document.is_none());
    let WireOperation::AskBatch(questions) = decoded.operation else {
        panic!("typed question expected");
    };
    let questions: [WireQuery; 1] = questions.try_into().unwrap();
    let [WireQuery::TypedLiteral { value, dtype }] = questions else {
        panic!("one typed string question expected");
    };
    assert_eq!(
        dtype
            .into_model(TimeZonePolicy::Validate)
            .unwrap()
            .as_dtype(),
        &Dtype::String
    );
    assert!(matches!(value.into_model().unwrap(), LiteralValue::String(actual) if actual == text));
    drop(original);

    let scalar = Scalar::new(Dtype::String, ScalarValue::String(text)).unwrap();
    let packet = ControlPacket::encode(&reply(&scalar), STREAM).unwrap();
    let decoded = receive(packet, TransferRole::Reply, None);
    let ControlBody::Reply(WireReply::AskBatch(answers)) = decoded.into_body() else {
        panic!("completed batch reply expected");
    };
    let answers: [WireQueryAnswer; 1] = answers.try_into().unwrap();
    let [WireQueryAnswer::TypedLiteral(WireResult::Value(value))] = answers else {
        panic!("one successful scalar answer expected");
    };
    assert_eq!(value.into_model().unwrap(), scalar);
}

#[test]
fn final_budget_digits_select_direct_or_streamed_encoding() {
    let envelope = request("", 0, None).encode().unwrap().payload().len();
    let text = "a".repeat(CONTROL_LIMIT - envelope);
    let control = request(&text, u64::MAX, None);

    let mut direct = ControlPacket::encode_request(&control, STREAM, || 0).unwrap();
    assert!(direct.stream_id().is_none());
    let exact = direct.next_frame().unwrap().unwrap();
    assert_eq!(exact, request(&text, 0, None).encode().unwrap());
    assert_eq!(exact.payload().len(), CONTROL_LIMIT);
    assert!(direct.next_frame().unwrap().is_none());

    let streamed = ControlPacket::encode_request(&control, STREAM, || 10).unwrap();
    let control = receive(streamed, TransferRole::Request, Some(10));
    assert!(matches!(control.body(), ControlBody::Request(request) if request.remaining_ms == 10));
}

#[test]
fn declaration_has_strict_role_budget_field_and_correlated_expiry() {
    let expiry = WireControl::new(
        EPOCH,
        Some(ID),
        ControlBody::TransferExpired { stream: STREAM },
    )
    .unwrap()
    .encode()
    .unwrap();
    assert_eq!(
        expiry.payload(),
        br#"{"epoch":3,"id":7,"body":{"transfer_expired":{"stream":11}}}"#
    );
    assert!(
        WireControl::new(EPOCH, None, ControlBody::TransferExpired { stream: STREAM }).is_err()
    );
    let missing = br#"{"epoch":3,"id":7,"body":{"transfer":{"stream":11,"length":8,"role":{"kind":"reply"}}}}"#;
    assert!(WireControl::decode_payload(missing, 1024).is_err());

    let declaration = WireControl::new(
        EPOCH,
        Some(ID),
        ControlBody::Transfer(metadata(8, None, TransferRole::Reply)),
    )
    .unwrap()
    .encode()
    .unwrap();
    assert_eq!(
        declaration.payload(),
        br#"{"epoch":3,"id":7,"body":{"transfer":{"stream":11,"length":8,"remaining_ms":null,"role":{"kind":"reply"}}}}"#
    );
    let ControlBody::Transfer(received) = WireControl::decode(&declaration).unwrap().into_body()
    else {
        panic!("reply declaration expected");
    };
    assert!(ControlTransfer::new(EPOCH, ID, received, TransferRole::Reply).is_ok());
    assert!(ControlTransfer::new(EPOCH, ID, received, TransferRole::Request).is_err());
    assert!(
        ControlTransfer::new(
            EPOCH,
            ID,
            metadata(8, Some(0), TransferRole::Request),
            TransferRole::Request
        )
        .is_ok()
    );
    assert!(
        ControlTransfer::new(
            EPOCH,
            ID,
            metadata(8, Some(0), TransferRole::Reply),
            TransferRole::Reply
        )
        .is_err()
    );
}

#[test]
fn aggregate_limit_is_checked_at_declaration_and_before_budget_sampling() {
    for length in [0, TRANSFER_LIMIT + 1] {
        assert!(
            ControlTransfer::new(
                EPOCH,
                ID,
                metadata(length, None, TransferRole::Reply),
                TransferRole::Reply
            )
            .is_err()
        );
    }
    assert!(
        ControlTransfer::new(
            EPOCH,
            ID,
            metadata(TRANSFER_LIMIT, None, TransferRole::Reply),
            TransferRole::Reply
        )
        .is_ok()
    );

    let envelope = date_request(String::new())
        .encode()
        .unwrap()
        .payload()
        .len();
    let oversized = date_request("a".repeat(TRANSFER_LIMIT - envelope + 1));
    assert!(matches!(
        ControlPacket::encode_request(&oversized, STREAM, || panic!("oversized operation sampled")),
        Err(TransferError::Control(ControlError::PayloadLimit {
            limit: TRANSFER_LIMIT,
            ..
        }))
    ));
    drop(oversized);

    let exact = date_request("a".repeat(TRANSFER_LIMIT - envelope));
    let mut packet = ControlPacket::encode_request(&exact, STREAM, || 9).unwrap();
    let announcement = WireControl::decode(&packet.next_frame().unwrap().unwrap()).unwrap();
    assert!(matches!(
        announcement.into_body(),
        ControlBody::Transfer(stream) if stream.length == u64::try_from(TRANSFER_LIMIT).unwrap()
            && stream.remaining_ms == Some(9)
    ));
    drop(packet);
    assert!(matches!(
        ControlPacket::encode_request(&exact, STREAM, || 10),
        Err(TransferError::Control(ControlError::PayloadLimit { limit: TRANSFER_LIMIT, attempted }))
            if attempted == TRANSFER_LIMIT + 1
    ));
}

fn date_request(text: String) -> WireControl {
    WireControl::new(
        EPOCH,
        Some(ID),
        ControlBody::Request(WireRequest {
            remaining_ms: 0,
            parent_document: None,
            operation: WireOperation::AskBatch(vec![WireQuery::ReadDate { text }]),
        }),
    )
    .unwrap()
}

#[test]
fn push_checks_every_chunk_address_and_ordinal_before_retaining_bytes() {
    let bytes = request("x", 2, None).encode_payload(1024).unwrap();
    let mut transfer = ControlTransfer::new(
        EPOCH,
        ID,
        metadata(bytes.len(), Some(2), TransferRole::Request),
        TransferRole::Request,
    )
    .unwrap();
    let wrong = [
        ChunkAddress::new(Epoch::new(4).unwrap(), ID, STREAM, 0),
        ChunkAddress::new(EPOCH, RequestId::new(8).unwrap(), STREAM, 0),
        ChunkAddress::new(EPOCH, ID, StreamId::new(12).unwrap(), 0),
        ChunkAddress::new(EPOCH, ID, STREAM, 1),
    ];
    for address in wrong {
        assert!(transfer.push(&chunk(address, &bytes)).is_err());
    }
    let first = chunk(ChunkAddress::new(EPOCH, ID, STREAM, 0), &bytes[..13]);
    assert!(transfer.push(&first).unwrap().is_none());
    assert!(transfer.push(&first).is_err());
    let interleaved = WireFrame::new(FrameKind::Control, bytes.clone()).unwrap();
    assert!(transfer.push(&interleaved).is_err());
    let second = chunk(ChunkAddress::new(EPOCH, ID, STREAM, 1), &bytes[13..]);
    assert!(transfer.push(&second).unwrap().is_some());
    assert!(transfer.push(&second).is_err());
    transfer.finish().unwrap();
}

#[test]
fn transfer_requires_exact_completion_and_checked_inner_scope() {
    let direct = request("", 3, None);
    let bytes = direct.encode_payload(1024).unwrap();
    let length = bytes.len();
    let first = chunk(ChunkAddress::new(EPOCH, ID, STREAM, 0), &bytes);
    let mut overdeclared = ControlTransfer::new(
        EPOCH,
        ID,
        metadata(length + 1, Some(3), TransferRole::Request),
        TransferRole::Request,
    )
    .unwrap();
    assert!(overdeclared.push(&first).unwrap().is_none());
    assert!(matches!(
        overdeclared.finish(),
        Err(TransferError::Incomplete { expected, received })
            if expected == length + 1 && received == length
    ));

    let mut underdeclared = ControlTransfer::new(
        EPOCH,
        ID,
        metadata(length - 1, Some(3), TransferRole::Request),
        TransferRole::Request,
    )
    .unwrap();
    assert!(underdeclared.push(&first).is_err());

    for (body, role, budget) in [
        (direct, TransferRole::Request, Some(4)),
        (
            request("", 3, Some(turn(6, 0))),
            TransferRole::Request,
            Some(3),
        ),
        (request("", 3, None), TransferRole::Reply, None),
        (
            WireControl::new(
                EPOCH,
                Some(ID),
                ControlBody::Transfer(metadata(length, None, TransferRole::Reply)),
            )
            .unwrap(),
            TransferRole::Reply,
            None,
        ),
        (
            WireControl::new(
                EPOCH,
                Some(ID),
                ControlBody::TransferExpired { stream: STREAM },
            )
            .unwrap(),
            TransferRole::Reply,
            None,
        ),
    ] {
        let bytes = body.encode_payload(1024).unwrap();
        reject_completed(&bytes, role, budget);
    }

    let bytes = br#"{"epoch":4,"id":7,"body":{"reply":{"ask_batch":[]}}}"#;
    reject_completed(bytes, TransferRole::Reply, None);
    let bytes = br#"{"epoch":3,"id":8,"body":{"reply":{"ask_batch":[]}}}"#;
    reject_completed(bytes, TransferRole::Reply, None);
    let bytes = br#"{"epoch":3,"id":0,"body":{"release":[]}}"#;
    reject_completed(bytes, TransferRole::Reply, None);
    reject_completed(b"{}", TransferRole::Reply, None);
}

fn reject_completed(bytes: &[u8], role: TransferRole, remaining_ms: Option<u64>) {
    let mut transfer =
        ControlTransfer::new(EPOCH, ID, metadata(bytes.len(), remaining_ms, role), role).unwrap();
    let frame = chunk(ChunkAddress::new(EPOCH, ID, STREAM, 0), bytes);
    assert!(transfer.push(&frame).is_err());
}

#[test]
fn document_walk_and_children_use_exact_scoped_control_transfers() {
    let parent = turn(6, 2);
    let text = "a".repeat(CONTROL_LIMIT);
    let schema = Schema::try_from_fields(vec![Field::new(text.clone(), Dtype::String)]).unwrap();
    let walk = walk_control(&schema, parent.ordinal);
    let walk = receive(
        ControlPacket::encode(&walk, STREAM).unwrap(),
        TransferRole::Walk {
            ordinal: parent.ordinal,
        },
        None,
    );
    let ControlBody::Walk(walk) = walk.into_body() else {
        panic!("expected an observed walk");
    };
    assert_eq!(walk.ordinal, parent.ordinal);
    assert_eq!(walk.schema.into_model().unwrap(), schema);

    let request = request(&text, 99, Some(parent));
    let request = receive(
        ControlPacket::encode_request(&request, STREAM, || 155).unwrap(),
        TransferRole::ChildRequest { parent },
        Some(155),
    );
    let ControlBody::Request(request) = request.into_body() else {
        panic!("expected a child request");
    };
    assert_eq!(request.parent_document, Some(parent));
    assert_eq!(request.remaining_ms, 155);
    let WireOperation::AskBatch(queries) = request.operation else {
        panic!("expected a question batch");
    };
    let queries: [WireQuery; 1] = queries.try_into().unwrap();
    let [WireQuery::TypedLiteral { value, .. }] = queries else {
        panic!("expected one literal question");
    };
    assert!(
        matches!(value.into_model().unwrap(), LiteralValue::String(observed) if observed == text)
    );

    let scalar = Scalar::new(Dtype::String, ScalarValue::String(text)).unwrap();
    let reply = reply(&scalar);
    let reply = receive(
        ControlPacket::encode_child_reply(&reply, STREAM, parent).unwrap(),
        TransferRole::ChildReply { parent },
        None,
    );
    let ControlBody::Reply(WireReply::AskBatch(answers)) = reply.into_body() else {
        panic!("expected a child question reply");
    };
    let answers: [WireQueryAnswer; 1] = answers.try_into().unwrap();
    let [WireQueryAnswer::TypedLiteral(WireResult::Value(value))] = answers else {
        panic!("expected one typed literal answer");
    };
    assert_eq!(value.into_model().unwrap(), scalar);
}

#[test]
fn decide_final_budget_selects_the_exact_direct_control_boundary_or_a_scoped_transfer() {
    let ordinal = 2;
    let empty = decide_control(String::new(), ordinal, 0);
    let overhead = empty.encode().unwrap().payload().len();
    let text = "d".repeat(CONTROL_LIMIT - overhead);
    let decision = decide_control(text.clone(), ordinal, u64::MAX);
    let mut direct = ControlPacket::encode_decide(&decision, STREAM, || 9).unwrap();
    assert_eq!(direct.stream_id(), None);
    let frame = direct.next_frame().unwrap().unwrap();
    assert_eq!(frame.header().kind(), FrameKind::Control);
    assert_eq!(frame.payload().len(), CONTROL_LIMIT);
    assert!(direct.next_frame().unwrap().is_none());
    let ControlBody::Decide(direct) = WireControl::decode(&frame).unwrap().into_body() else {
        panic!("expected a direct decision");
    };
    assert_eq!(direct.remaining_ms, 9);
    assert_eq!(direct.ordinal, ordinal);

    let streamed = receive(
        ControlPacket::encode_decide(&decision, STREAM, || 10).unwrap(),
        TransferRole::Decide { ordinal },
        Some(10),
    );
    let ControlBody::Decide(streamed) = streamed.into_body() else {
        panic!("expected a streamed decision");
    };
    assert_eq!(streamed.remaining_ms, 10);
    assert_eq!(streamed.ordinal, ordinal);
    let WireDecision::Allow { call, .. } = streamed.decision else {
        panic!("expected an admitted call");
    };
    assert_eq!(
        call.into_model(TimeZonePolicy::Validate).unwrap(),
        literal_call(text)
    );
}

#[test]
fn transfer_rejects_mixed_declaration_roles_before_the_first_chunk() {
    let parent = turn(6, 2);
    let expected = TransferRole::ChildReply { parent };
    for actual in [
        TransferRole::Reply,
        TransferRole::ChildRequest { parent },
        TransferRole::ChildReply { parent: turn(5, 2) },
        TransferRole::ChildReply { parent: turn(6, 1) },
        TransferRole::Walk { ordinal: 2 },
    ] {
        let declaration = metadata(CONTROL_LIMIT + 1, None, actual);
        assert!(matches!(
            ControlTransfer::new(EPOCH, ID, declaration, expected),
            Err(TransferError::DeclarationRole { expected: observed_expected, actual: observed_actual })
                if observed_expected == expected && observed_actual == actual
        ));
    }
    let role = TransferRole::Decide { ordinal: 2 };
    for length in [TRANSFER_LIMIT, TRANSFER_LIMIT + 1] {
        let declaration = metadata(length, Some(2), role);
        assert_eq!(
            ControlTransfer::new(EPOCH, ID, declaration, role).is_ok(),
            length == TRANSFER_LIMIT
        );
    }
    assert!(matches!(
        ControlTransfer::new(EPOCH, ID, metadata(TRANSFER_LIMIT, None, role), role),
        Err(TransferError::BudgetRole(observed)) if observed == role
    ));
}

#[test]
fn transfer_checks_inner_parent_turn_role_and_budget_and_rejects_another_stream() {
    let expected = TransferRole::ChildRequest { parent: turn(6, 2) };
    for parent in [turn(6, 1), turn(5, 2)] {
        assert!(matches!(
            transfer_fault(request("value", 3, Some(parent)), expected, Some(3)),
            TransferError::InnerScope
        ));
    }
    assert!(matches!(
        transfer_fault(request("value", 3, Some(turn(6, 2))), expected, Some(4)),
        TransferError::BudgetMismatch
    ));
    let schema = Schema::try_from_fields(vec![Field::new("a", Dtype::String)]).unwrap();
    assert!(matches!(
        transfer_fault(
            walk_control(&schema, 1),
            TransferRole::Walk { ordinal: 2 },
            None
        ),
        TransferError::InnerScope
    ));
    assert!(matches!(
        transfer_fault(
            decide_control("value".to_owned(), 1, 3),
            TransferRole::Decide { ordinal: 2 },
            Some(3)
        ),
        TransferError::InnerScope
    ));
    assert!(matches!(
        transfer_fault(
            walk_control(&schema, 2),
            TransferRole::Decide { ordinal: 2 },
            Some(3)
        ),
        TransferError::WrongRole(TransferRole::Decide { ordinal: 2 })
    ));

    let role = TransferRole::Decide { ordinal: 2 };
    let bytes = decide_control("value".to_owned(), 2, 3)
        .encode_payload(1024)
        .unwrap();
    let next_stream = StreamId::new(12).unwrap();
    let mut declaration = metadata(bytes.len(), Some(3), role);
    declaration.stream = next_stream;
    let mut transfer = ControlTransfer::new(EPOCH, ID, declaration, role).unwrap();
    let old_chunk = chunk(ChunkAddress::new(EPOCH, ID, STREAM, 0), &bytes);
    assert!(matches!(
        transfer.push(&old_chunk),
        Err(TransferError::ChunkAddress { .. })
    ));
    let matching = chunk(ChunkAddress::new(EPOCH, ID, next_stream, 0), &bytes);
    assert!(transfer.push(&matching).unwrap().is_some());
    transfer.finish().unwrap();
}

fn transfer_fault(body: WireControl, role: TransferRole, budget: Option<u64>) -> TransferError {
    let bytes = body.encode_payload(1024).unwrap();
    let mut transfer =
        ControlTransfer::new(EPOCH, ID, metadata(bytes.len(), budget, role), role).unwrap();
    transfer
        .push(&chunk(ChunkAddress::new(EPOCH, ID, STREAM, 0), &bytes))
        .unwrap_err()
}

fn walk_control(schema: &Schema, ordinal: u64) -> WireControl {
    WireControl::new(
        EPOCH,
        Some(ID),
        ControlBody::Walk(WireWalkTurn {
            index: ordinal,
            id: WireStepId::from_model(&StepId::new("step").unwrap()),
            ordinal,
            schema: WireSchema::from_model(schema).unwrap(),
        }),
    )
    .unwrap()
}

fn literal_call(text: String) -> Call {
    Call::from_parts("polars.lit", vec![Given::new("value", Value::String(text))])
}

fn decide_control(text: String, ordinal: u64, remaining_ms: u64) -> WireControl {
    WireControl::new(
        EPOCH,
        Some(ID),
        ControlBody::Decide(WireContinuation {
            ordinal,
            remaining_ms,
            decision: WireDecision::Allow {
                index: ordinal,
                id: WireStepId::from_model(&StepId::new("step").unwrap()),
                ordinal,
                call: WireCall::from_model(&literal_call(text)).unwrap(),
                links: Vec::new(),
                unjudged: false,
            },
        }),
    )
    .unwrap()
}
