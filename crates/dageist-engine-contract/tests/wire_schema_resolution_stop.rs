use dageist_engine_contract::wire::{
    ControlBody, ControlError, Epoch, FrameKind, RequestId, WireControl, WireDecision,
    WireDocumentExecution, WireReply, WireResult,
};
use serde_json::{Value, json};

const EPOCH: Epoch = Epoch::new(3).unwrap();
const PARENT: RequestId = RequestId::new(7).unwrap();
const STOP_SCHEMA_RESOLUTION: &[u8] =
    br#"{"epoch":3,"id":7,"body":{"stop":{"call":"schema_resolution"}}}"#;
const SETTLE_SCHEMA_RESOLUTION: &[u8] =
    br#"{"epoch":3,"id":7,"body":{"settle":{"call":"schema_resolution"}}}"#;

#[test]
fn cooperative_schema_resolution_stop_addresses_the_exact_parent_without_a_turn() {
    assert_parent_control(STOP_SCHEMA_RESOLUTION, "stop");
}

#[test]
fn cooperative_schema_resolution_settlement_addresses_the_same_parent_without_a_turn() {
    assert_parent_control(SETTLE_SCHEMA_RESOLUTION, "settle");
}

fn assert_parent_control(authored: &[u8], tag: &str) {
    let limit = FrameKind::Control.payload_limit();
    let control = WireControl::decode_payload(authored, limit)
        .expect("the scoped schema resolution control must be readable");
    assert_eq!(control.epoch(), EPOCH);
    assert_eq!(control.request_id(), Some(PARENT));
    let frame = control
        .encode()
        .expect("a single direct schema resolution control");
    assert_eq!(frame.header().kind(), FrameKind::Control);
    assert_eq!(frame.payload(), authored);

    let mut unscoped: Value = serde_json::from_slice(authored).unwrap();
    unscoped["id"] = json!(0);
    assert!(matches!(
        WireControl::decode_payload(&serde_json::to_vec(&unscoped).unwrap(), limit),
        Err(ControlError::Correlation { expects_id: true })
    ));

    let mut with_turn: Value = serde_json::from_slice(authored).unwrap();
    with_turn["body"][tag]["ordinal"] = json!(2);
    assert!(WireControl::decode_payload(&serde_json::to_vec(&with_turn).unwrap(), limit).is_err());
}

#[test]
fn editor_stop_addresses_its_turn_and_keeps_the_ordinary_report_shape() {
    let decide = decode(br#"{"epoch":3,"id":7,"body":{"decide":{"remaining_ms":"00000000000000000900","ordinal":2,"decision":{"kind":"stop"}}}}"#);
    assert!(matches!(
        decide.into_body(),
        ControlBody::Decide(continuation)
            if continuation.ordinal == 2 && matches!(continuation.decision, WireDecision::Stop {})
    ));

    let report = decode(br#"{"epoch":3,"id":7,"body":{"reply":{"document":{"value":{"kind":"report","source":{"columns":[]},"steps":[],"output":null}}}}}"#);
    assert!(matches!(
        report.into_body(),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report { steps, output: None, .. }
        )))) if steps.is_empty()
    ));
}

#[test]
fn cooperative_none_and_hard_engine_termination_are_distinct_schema_resolution_replies() {
    let success = decode(br#"{"epoch":3,"id":7,"body":{"reply":{"document":{"value":null}}}}"#);
    assert!(matches!(
        success.into_body(),
        ControlBody::Reply(WireReply::Document(WireResult::Value(None)))
    ));

    for (kind, cancelled) in [("cancelled", true), ("deadline_exceeded", false)] {
        let authored: Value = json!({
            "epoch": 3,
            "id": 7,
            "body": {"reply": {"document": {"engine": {
                "context": "engine request",
                "cause": {"kind": kind},
            }}}},
        });
        let hard = decode(&serde_json::to_vec(&authored).unwrap());
        let ControlBody::Reply(WireReply::Document(WireResult::Engine(error))) = hard.into_body()
        else {
            panic!("a hard schema resolution end remains a typed Engine outcome");
        };
        let error = error.into_model();
        assert_eq!(error.is_cancelled(), cancelled);
        assert_eq!(error.is_deadline_exceeded(), !cancelled);
    }
}

fn decode(authored: &[u8]) -> WireControl {
    let control =
        WireControl::decode_payload(authored, FrameKind::Control.payload_limit()).unwrap();
    assert_eq!(control.epoch(), EPOCH);
    assert_eq!(control.request_id(), Some(PARENT));
    control
}
