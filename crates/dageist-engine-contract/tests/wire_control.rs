use std::{cell::Cell, num::NonZeroU64};

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    CompatibilityDigest, ControlBody, ControlError, Epoch, FrameKind, HandleKind, Hello, RequestId,
    StoppableCall, WireControl, WireDocumentTurn, WireFrame, WireHandle, WireOperation, WireQuery,
    WireRequest,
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
    assert_eq!(
        frame,
        control
            .encode_request_with_budget(|| panic!("hello sampled a request budget"))
            .unwrap()
    );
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
    let parent = WireDocumentTurn {
        request: RequestId::new(4).unwrap(),
        ordinal: 2,
    };
    let issue = |parent_document| {
        ControlBody::Request(WireRequest {
            remaining_ms: 1,
            parent_document,
            operation: WireOperation::Ask(WireQuery::ParseDate {
                date: String::new(),
            }),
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
        WireControl::new(
            epoch,
            Some(request),
            issue(Some(WireDocumentTurn {
                request,
                ordinal: 2
            }))
        ),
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
fn request_budget_is_sampled_once_and_keeps_canonical_bytes() {
    let string = "x".repeat(256 * 1024);
    let control = date_request(string.clone(), 1);
    let budget = Cell::new(300);
    let encode = || {
        control
            .encode_request_with_budget(|| budget.replace(budget.get() - 100))
            .unwrap()
    };

    let first = encode();
    assert_eq!(budget.get(), 200);
    assert_eq!(first, date_request(string.clone(), 300).encode().unwrap());
    assert_eq!(encode(), date_request(string, 200).encode().unwrap());
    assert_eq!(budget.get(), 100);
    assert!(matches!(control.body(), ControlBody::Request(request) if request.remaining_ms == 1));
}

#[test]
fn request_budget_respects_the_actual_payload_limit() {
    let limit = FrameKind::Control.payload_limit();
    let envelope = date_request(String::new(), 0)
        .encode()
        .unwrap()
        .payload()
        .len();
    let oversized = date_request("x".repeat(limit - envelope + 1), 0);
    assert!(matches!(
        oversized.encode_request_with_budget(|| panic!("oversized operation sampled a budget")),
        Err(ControlError::PayloadLimit { limit: bound, .. }) if bound == limit
    ));
    drop(oversized);

    let exact = date_request("x".repeat(limit - envelope), u64::MAX);
    for budget in [0, 9, 10, u64::MAX] {
        let frame = exact.encode_request_with_budget(|| budget).unwrap();
        assert_eq!(frame.payload().len(), limit);
        let ControlBody::Request(request) = WireControl::decode(&frame).unwrap().into_body() else {
            panic!("expected a request");
        };
        assert_eq!(request.remaining_ms, budget);
    }
}

fn date_request(string: String, remaining_ms: u64) -> WireControl {
    WireControl::new(
        Epoch::new(39).unwrap(),
        RequestId::new(5),
        ControlBody::Request(WireRequest {
            remaining_ms,
            parent_document: Some(WireDocumentTurn {
                request: RequestId::new(4).unwrap(),
                ordinal: 0,
            }),
            operation: WireOperation::Ask(WireQuery::ParseDate { date: string }),
        }),
    )
    .unwrap()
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

#[test]
fn cooperative_working_rows_stop_has_the_original_request_id() {
    let epoch = Epoch::new(4).unwrap();
    let request = RequestId::new(3).unwrap();
    assert!(
        WireControl::new(
            epoch,
            None,
            ControlBody::Stop {
                call: StoppableCall::WorkingRows,
            }
        )
        .is_err()
    );
    let stop = WireControl::new(
        epoch,
        Some(request),
        ControlBody::Stop {
            call: StoppableCall::WorkingRows,
        },
    )
    .unwrap();
    let frame = stop.encode().unwrap();
    assert_eq!(
        frame.payload(),
        br#"{"epoch":4,"id":3,"body":{"stop":{"call":"working_rows"}}}"#
    );
    let decoded = WireControl::decode(&frame).unwrap();
    assert_eq!(
        (decoded.epoch(), decoded.request_id()),
        (epoch, Some(request))
    );
    assert!(matches!(
        decoded.into_body(),
        ControlBody::Stop {
            call: StoppableCall::WorkingRows,
        }
    ));
}

#[test]
fn working_rows_settlement_has_the_original_request_id() {
    let epoch = Epoch::new(4).unwrap();
    let request = RequestId::new(3).unwrap();
    assert!(
        WireControl::new(
            epoch,
            None,
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            }
        )
        .is_err()
    );
    let settlement = WireControl::new(
        epoch,
        Some(request),
        ControlBody::Settle {
            call: StoppableCall::WorkingRows,
        },
    )
    .unwrap();
    let frame = settlement.encode().unwrap();
    assert_eq!(
        frame.payload(),
        br#"{"epoch":4,"id":3,"body":{"settle":{"call":"working_rows"}}}"#
    );
    let decoded = WireControl::decode(&frame).unwrap();
    assert_eq!(
        (decoded.epoch(), decoded.request_id()),
        (epoch, Some(request))
    );
    assert!(matches!(
        decoded.into_body(),
        ControlBody::Settle {
            call: StoppableCall::WorkingRows,
        }
    ));
}

#[test]
fn a_budget_is_twenty_decimal_digits_whatever_its_value() {
    let control = date_request("x".to_owned(), 0);
    let widths: Vec<usize> = [0, 7, 1_000_000, u64::MAX]
        .into_iter()
        .map(|budget| {
            control
                .encode_request_with_budget(|| budget)
                .unwrap()
                .payload()
                .len()
        })
        .collect();
    assert!(widths.windows(2).all(|pair| pair[0] == pair[1]));

    let frame = control.encode_request_with_budget(|| 42).unwrap();
    let string = std::str::from_utf8(frame.payload()).unwrap();
    assert!(string.contains(r#""remaining_ms":"00000000000000000042""#));
}

#[test]
fn a_budget_that_is_not_twenty_decimal_digits_is_refused() {
    let frame = date_request("x".to_owned(), 42).encode().unwrap();
    let string = String::from_utf8(frame.payload().to_vec()).unwrap();
    for wrong in [
        "42",
        "\"42\"",
        "\"0000000000000000042\"",
        "\"000000000000000000042\"",
        "\"0000000000000000004x\"",
        "\"-0000000000000000042\"",
        "\"18446744073709551616\"",
    ] {
        let bad = string.replace("\"00000000000000000042\"", wrong);
        assert_ne!(bad, string);
        let frame = WireFrame::new(FrameKind::Control, bad.into_bytes()).unwrap();
        assert!(
            matches!(WireControl::decode(&frame), Err(ControlError::Json(_))),
            "{wrong}"
        );
    }
}
