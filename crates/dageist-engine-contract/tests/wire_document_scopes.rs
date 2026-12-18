use std::num::NonZeroU64;

use dageist_engine_contract::wire::{
    ControlBody, ControlError, Epoch, FrameKind, HandleKind, RequestId, WireCall, WireContinuation,
    WireControl, WireDecision, WireDocumentTurn, WireHandle, WireOperation, WireRequest,
    WireStepId,
};
use dageist_engine_contract::{Call, StepId};
use serde_json::Value;

const CHILD: &str = r#"{
    "epoch": 3,
    "id": 8,
    "body": {"request": {
        "remaining_ms": "00000000000000000901",
        "parent_document": {"request": 7, "ordinal": 2},
        "operation": {"ask": {"parse_date": {"date": ""}}}
    }}
}"#;

const DECIDE_STOP: &str = r#"{
    "epoch": 3,
    "id": 7,
    "body": {"decide": {
        "remaining_ms": "00000000000000000901",
        "ordinal": 2,
        "decision": {"kind": "stop"}
    }}
}"#;

const CHILD_DECLARATION: &str = r#"{
    "epoch": 3,
    "id": 8,
    "body": {"transfer": {
        "stream": 11,
        "length": 8388609,
        "remaining_ms": 901,
        "role": {"kind": "child_request", "parent": {"request": 7, "ordinal": 2}}
    }}
}"#;

fn assert_scoped_envelope(payload: &str) {
    let limit = FrameKind::Control.payload_limit();
    let authored: Value = serde_json::from_str(payload).expect("valid authored JSON");
    let decoded = WireControl::decode_payload(payload.as_bytes(), limit)
        .expect("the authored document scope must be readable");
    let encoded = decoded
        .encode_payload(limit)
        .expect("the scope is writable");
    let observed: Value =
        serde_json::from_slice(&encoded).expect("read emitted JSON independently");
    assert_eq!(observed, authored);
}

#[test]
fn direct_child_control_binds_parent_request_and_turn() {
    assert_scoped_envelope(CHILD);
}

#[test]
fn editor_stop_is_addressed_to_its_exact_turn() {
    assert_scoped_envelope(DECIDE_STOP);
}

#[test]
fn child_stream_declares_parent_and_turn_before_body() {
    assert_scoped_envelope(CHILD_DECLARATION);
}

#[test]
fn scoped_envelopes_require_the_full_parent_and_turn_identity() {
    let limit = FrameKind::Control.payload_limit();
    for (payload, key) in [
        (CHILD, "request"),
        (DECIDE_STOP, "decide"),
        (CHILD_DECLARATION, "transfer"),
    ] {
        let mut authored: Value = serde_json::from_str(payload).unwrap();
        let fields = authored["body"][key].as_object_mut().unwrap();
        match key {
            "request" => {
                fields.insert("parent_document".to_owned(), Value::from(7));
            }
            "decide" => {
                let _ = fields.remove("ordinal").unwrap();
            }
            "transfer" => {
                let _ = fields.remove("role").unwrap();
            }
            _ => unreachable!(),
        }
        let bytes = serde_json::to_vec(&authored).unwrap();
        assert!(matches!(
            WireControl::decode_payload(&bytes, limit),
            Err(ControlError::Json(_))
        ));
    }
}

#[test]
fn child_schema_is_checked_before_any_parent_work() {
    let epoch = Epoch::new(3).unwrap();
    let child = RequestId::new(8).unwrap();
    let parent = WireDocumentTurn {
        request: RequestId::new(7).unwrap(),
        ordinal: 2,
    };
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let scoped = |operation| {
        ControlBody::Request(WireRequest {
            remaining_ms: 100,
            parent_document: Some(parent),
            operation,
        })
    };
    let schema = WireControl::new(epoch, Some(child), scoped(WireOperation::Schema { frame }))
        .expect("a child Schema request is supported");
    let ControlBody::Request(decoded) = WireControl::decode(&schema.encode().unwrap())
        .unwrap()
        .into_body()
    else {
        panic!("expected a child Schema");
    };
    assert_eq!(decoded.parent_document, Some(parent));
    assert!(
        matches!(decoded.operation, WireOperation::Schema { frame: observed } if observed == frame)
    );
    assert!(matches!(
        WireControl::new(epoch, Some(child), scoped(WireOperation::Columns { frame })),
        Err(ControlError::UnexpectedParent)
    ));

    let mut self_parent: Value = serde_json::from_str(CHILD_DECLARATION).unwrap();
    self_parent["body"]["transfer"]["role"]["parent"]["request"] = Value::from(child.get());
    let bytes = serde_json::to_vec(&self_parent).unwrap();
    assert!(matches!(
        WireControl::decode_payload(&bytes, FrameKind::Control.payload_limit()),
        Err(ControlError::ParentIsRequest)
    ));
}

#[test]
fn allow_ordinal_cannot_disagree_with_its_continuation() {
    let allowed = WireDecision::Allow {
        index: 2,
        id: WireStepId::from_model(&StepId::new("same-step").unwrap()),
        ordinal: 2,
        call: WireCall::from_model(&Call::from_parts("select", Vec::new())).unwrap(),
        methods: Vec::new(),
        unjudged: false,
    };
    assert!(matches!(
        WireControl::new(
            Epoch::new(3).unwrap(),
            RequestId::new(7),
            ControlBody::Decide(WireContinuation {
                ordinal: 3,
                remaining_ms: 900,
                decision: allowed,
            }),
        ),
        Err(ControlError::DecisionOrdinal {
            continuation: 3,
            allowed: 2,
        })
    ));
}
