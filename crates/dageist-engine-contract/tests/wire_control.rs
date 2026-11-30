use std::num::NonZeroU64;

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    CompatibilityDigest, ControlBody, ControlError, Epoch, FrameKind, HandleKind, Hello, RequestId,
    WireControl, WireFrame, WireHandle, WireOperation, WireRequest,
};

#[test]
fn hello_has_exact_named_fields_and_hex_identity() {
    let control = WireControl::new(
        Epoch::new(39).unwrap(),
        None,
        ControlBody::Hello(Hello {
            version: 1,
            compatibility: CompatibilityDigest::from_bytes([7; 32]),
            time_zone_policy: TimeZonePolicy::Validate,
        }),
    )
    .unwrap();
    let expected = concat!(
        r#"{"epoch":39,"id":0,"body":{"hello":{"version":1,"compatibility":""#,
        "0707070707070707070707070707070707070707070707070707070707070707",
        r#"","time_zone_policy":"validate"}}}"#,
    );
    let frame = control.encode().unwrap();
    assert_eq!(frame.header().kind(), FrameKind::Control);
    assert_eq!(String::from_utf8_lossy(frame.payload()), expected);
    let round_trip = WireControl::decode(&frame).unwrap();
    assert_eq!(round_trip.epoch(), Epoch::new(39).unwrap());
    assert_eq!(round_trip.request_id(), None);
    assert!(matches!(round_trip.body(), ControlBody::Hello(hello) if
        hello.compatibility.as_bytes() == &[7; 32] && hello.time_zone_policy == TimeZonePolicy::Validate));
}

#[test]
fn malformed_root_and_wrong_frame_kind_do_not_enter_the_message_model() {
    let frame = WireFrame::new(FrameKind::BinaryChunk, br#"{"epoch":0}"#.to_vec()).unwrap();
    assert!(matches!(
        WireControl::decode(&frame),
        Err(ControlError::WrongKind)
    ));
    for bytes in [
        br#"[39,0,{"release":[]}]"#.as_slice(),
        br#"{"epoch":39,"epoch":39,"id":0,"body":{"release":[]}}"#,
        br#"{"epoch":39,"id":0,"body":{"release":[]},"extra":0}"#,
        br#"{"epoch":39,"id":0,"body":{"unknown":[]}}"#,
        br#"{"epoch":0,"id":0,"body":{"release":[]}}"#,
        br#"{"epoch":39,"body":{"release":[]}}"#,
    ] {
        assert!(WireControl::decode_payload(bytes, 200).is_err());
    }
    let wrong_id = br#"{"epoch":39,"id":4,"body":{"release":[]}}"#;
    assert!(matches!(
        WireControl::decode_payload(wrong_id, 200),
        Err(ControlError::Correlation { .. })
    ));
}

#[test]
fn nested_requests_keep_parent_and_own_ids_separate() {
    let epoch = Epoch::new(39).unwrap();
    let request = RequestId::new(5).unwrap();
    let parent = RequestId::new(4).unwrap();
    let issue = |parent_document| {
        ControlBody::Request(WireRequest {
            remaining_ms: 1,
            parent_document,
            operation: WireOperation::AskBatch(vec![]),
        })
    };
    let control = WireControl::new(epoch, Some(request), issue(Some(parent))).unwrap();
    let frame = control.encode().unwrap();
    let decoded = WireControl::decode(&frame).unwrap();
    assert_eq!(decoded.request_id(), Some(request));
    assert!(
        matches!(decoded.into_body(), ControlBody::Request(body) if body.parent_document == Some(parent))
    );
    assert!(matches!(
        WireControl::new(epoch, Some(request), issue(Some(request))),
        Err(ControlError::ParentIsRequest)
    ));
    assert!(matches!(
        WireControl::new(epoch, None, issue(None)),
        Err(ControlError::Correlation { .. })
    ));
}

#[test]
fn body_limits_apply_before_json_decoding_and_serialization_growth() {
    let wrong = b"_____";
    assert!(matches!(
        WireControl::decode_payload(wrong, 4),
        Err(ControlError::PayloadLimit { limit: 4, .. })
    ));
    let control =
        WireControl::new(Epoch::new(1).unwrap(), None, ControlBody::Release(vec![])).unwrap();
    assert!(matches!(
        control.encode_payload(5),
        Err(ControlError::PayloadLimit { limit: 5, .. })
    ));
    let payload = control.encode_payload(100).unwrap();
    assert!(WireControl::decode_payload(&payload, payload.len()).is_ok());
}

#[test]
fn decoding_an_envelope_preserves_the_value_for_operation_validation() {
    let epoch = Epoch::new(39).unwrap();
    let request = WireRequest {
        remaining_ms: 1,
        parent_document: None,
        operation: WireOperation::Schema {
            frame: WireHandle::new(epoch, NonZeroU64::new(1).unwrap(), HandleKind::Table),
        },
    };
    let control =
        WireControl::new(epoch, RequestId::new(1), ControlBody::Request(request)).unwrap();
    let decoded = WireControl::decode(&control.encode().unwrap()).unwrap();
    let ControlBody::Request(request) = decoded.into_body() else {
        panic!("schema request expected");
    };
    assert!(
        request.operation.validate().is_err(),
        "a schema read requires a frame"
    );
}
