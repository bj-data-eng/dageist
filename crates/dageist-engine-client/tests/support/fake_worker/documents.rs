//! The controlled worker's document scenarios: plans, walks, multipart transfers and working
//! documents.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::num::NonZeroU64;
use std::path::Path;

use dageist_engine_contract::LiteralValue;
use dageist_engine_contract::wire::{
    ControlBody, ControlPacket, ControlTransfer, Epoch, FrameKind, HandleKind, RequestId, StreamId,
    TransferRole, WireChunk, WireControl, WireDtype, WireEngineError, WireFrame, WireHandle,
    WireInput, WireOperation, WirePreview, WireQuery, WireQueryAnswer, WireReply, WireRequest,
    WireResult, WireScalar, WireSchema, WireWorkingRows,
};
use dageist_engine_contract::wire::{StoppableCall, WireDocumentTurn};
use dageist_engine_contract::wire::{
    WireDecision, WireDocumentExecution, WireDocumentMode, WireNativeOutcome, WireNativeStep,
    WireStepId, WireStepRefusal, WireStepRows, WireWalkTurn,
};
use dageist_engine_contract::{
    Dtype, EngineError, Field, Scalar, ScalarValue, Schema, TimeZonePolicy,
};

use dageist_engine_contract::{
    Location, NativeOutcome, RunCause, StepId, StepRefusal, StepRows, Value,
};

use dageist_engine_contract::{ExpressionDtypes, NativeStep, Resolution, Segment};

use dageist_engine_contract::DocumentDtype;

use super::wire::*;
use crate::scenarios::*;

pub(crate) fn multipart_walk_column() -> Field {
    let mut name = "x".repeat(multipart_walk_column_prefix_len());
    name.push_str(MULTIPART_WALK_COLUMN_TAIL);
    Field::new(name, Dtype::Int64)
}

pub(crate) fn serve_cooperative_schema_resolution_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    scenario: CooperativeSchemaResolutionFixture,
) {
    let held_lookup = scenario == CooperativeSchemaResolutionFixture::HeldLookup;
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let lookup = if held_lookup {
        assert!(matches!(
            read_request_opening(input, epoch, 2),
            WireOperation::Scan { .. }
        ));
        let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
        send_control(
            output,
            epoch,
            RequestId::new(2),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(lookup))),
        );
        Some(lookup)
    } else {
        None
    };
    let parent = RequestId::new(if held_lookup { 3 } else { 2 }).unwrap();
    let child_number = parent.get() + 1;
    let sibling_number = parent.get() + 2;
    let opening = read_control(input).expect("the exact document opening");
    assert_eq!(
        (opening.epoch(), opening.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Request(plan) = opening.into_body() else {
        panic!("the caller opens a top-level schema resolution");
    };
    assert!(plan.parent_document.is_none());
    assert!(plan.remaining_ms > 0 && u128::from(plan.remaining_ms) <= CALL_BUDGET.as_millis());
    let WireOperation::Document(document) = plan.operation else {
        panic!("the caller opens a schema resolution");
    };
    assert_eq!(document.mode, WireDocumentMode::SchemaResolution { source });
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(document.steps.as_slice(), std::slice::from_ref(&step));
    if let Some(lookup) = lookup {
        assert!(matches!(document.inputs.0.as_slice(),
            [WireInput::Table { name, node, frame }] if name == "lookup" && node == "Lookup" && *frame == lookup));
    } else {
        assert!(document.inputs.0.is_empty());
    }

    let source_schema =
        WireSchema::from_model(&cooperative_schema_resolution_source_schema()).unwrap();
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step,
            index: 0,
            ordinal: 0,
            schema: source_schema.clone(),
        }),
    );

    let child_reply = if scenario.holds_a_child() {
        let child = read_control(input).expect("the borrowed gate's admitted child");
        assert_eq!(
            (child.epoch(), child.request_id()),
            (epoch, RequestId::new(child_number))
        );
        let ControlBody::Request(child) = child.into_body() else {
            panic!("the child opens as its own exact request");
        };
        assert_eq!(
            child.parent_document,
            Some(WireDocumentTurn {
                request: parent,
                ordinal: 0
            })
        );
        assert!(child.remaining_ms > 0 && child.remaining_ms <= plan.remaining_ms);
        let reply = if let Some(lookup) = lookup {
            assert!(matches!(child.operation, WireOperation::Schema { frame } if frame == lookup));
            WireReply::Schema(WireResult::Value(
                WireSchema::from_model(&cooperative_schema_resolution_lookup_schema()).unwrap(),
            ))
        } else {
            let WireOperation::Ask(WireQuery::CastLiteral { value, dtype }) = child.operation
            else {
                panic!("the held cast literal question opens as a named Ask child");
            };
            assert_eq!(
                value.clone().into_model().unwrap(),
                LiteralValue::String(COOPERATIVE_CAST_LITERAL.to_owned()),
            );
            assert_eq!(
                dtype.clone().into_model(TimeZonePolicy::Validate).unwrap(),
                DocumentDtype::new(Dtype::String, TimeZonePolicy::Validate).unwrap()
            );
            let value = Scalar::new(
                Dtype::String,
                ScalarValue::String(COOPERATIVE_CAST_LITERAL.to_owned()),
            )
            .unwrap();
            WireReply::Ask(WireQueryAnswer::CastLiteral(WireResult::Value(
                WireScalar::from_model(&value).unwrap(),
            )))
        };
        fs::write(
            epoch_marker(root, "schema-resolution-stop-child-open", epoch),
            [],
        )
        .unwrap();
        assert!(matches!(
            read_request_opening(input, epoch, sibling_number),
            WireOperation::Schema { frame } if frame == source
        ));
        fs::write(epoch_marker(root, "schema-resolution-stop-now", epoch), []).unwrap();
        Some(reply)
    } else {
        None
    };

    let action = read_control(input).expect("the active schema resolution's next control");
    assert_eq!((action.epoch(), action.request_id()), (epoch, Some(parent)));
    let terminal = match (scenario, action.into_body()) {
        (CooperativeSchemaResolutionFixture::Engine, ControlBody::Decide(decide)) => {
            assert_eq!(decide.ordinal, 0);
            assert!(decide.remaining_ms > 0 && decide.remaining_ms <= plan.remaining_ms);
            let WireDecision::Engine { error } = decide.decision else {
                panic!("the ordinary gate error crosses the exact Decide");
            };
            assert_eq!(
                error.clone().into_model().to_string(),
                cooperative_schema_resolution_gate_error().to_string()
            );
            WireResult::Engine(error)
        }
        (CooperativeSchemaResolutionFixture::LateDecision, ControlBody::Decide(decide)) => {
            // The baseline forwards the invalid late action. Return an attributable result
            // so the focused test fails at that behavior rather than at peer exit.
            assert_eq!(decide.ordinal, 0);
            assert!(matches!(decide.decision, WireDecision::Allow { .. }));
            send_control(
                output,
                epoch,
                Some(parent),
                ControlBody::Reply(WireReply::Document(WireResult::Engine(
                    WireEngineError::from_model(&EngineError::request(
                        "fixture schema resolution editor",
                        "late Decide escaped after cooperative stop",
                    )),
                ))),
            );
            return;
        }
        (
            CooperativeSchemaResolutionFixture::HeldLookup
            | CooperativeSchemaResolutionFixture::HeldCastLiteral
            | CooperativeSchemaResolutionFixture::LateDecision,
            ControlBody::Stop {
                call: StoppableCall::SchemaResolution,
            },
        ) => WireResult::Value(None),
        (_, other) => panic!("unexpected exact schema resolution control {other:?}"),
    };
    if let Some(reply) = child_reply {
        send_control(
            output,
            epoch,
            RequestId::new(child_number),
            ControlBody::Reply(reply),
        );
    }
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(terminal)),
    );
    expect_schema_resolution_settle(input, epoch, parent);
    fs::write(
        epoch_marker(root, "schema-resolution-stop-settled", epoch),
        [],
    )
    .unwrap();

    if scenario.holds_a_child() {
        send_control(
            output,
            epoch,
            RequestId::new(sibling_number),
            ControlBody::Reply(WireReply::Schema(WireResult::Value(source_schema.clone()))),
        );
    }
    let followup = parent.get() + if scenario.holds_a_child() { 3 } else { 1 };
    assert!(matches!(
        read_request_opening(input, epoch, followup),
        WireOperation::Schema { frame } if frame == source
    ));
    send_control(
        output,
        epoch,
        RequestId::new(followup),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(source_schema))),
    );
    assert!(read_control(input).is_none());
}

pub(crate) fn serve_document_schema_resolution_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    epoch: Epoch,
    scenario: SchemaResolutionFixture,
) {
    let mut read = |id| {
        let control = read_control(input).expect("next exact schema resolution control");
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), RequestId::new(id));
        control.into_body()
    };
    let ControlBody::Request(scan) = read(1) else {
        panic!("expected the source scan");
    };
    assert!(scan.parent_document.is_none());
    assert!(matches!(scan.operation, WireOperation::Scan { .. }));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );

    let ControlBody::Request(plan) = read(2) else {
        panic!("expected one top-level schema resolution parent");
    };
    assert!(plan.parent_document.is_none());
    let mut budget = plan.remaining_ms;
    assert!(budget > 0 && u128::from(budget) <= CALL_BUDGET.as_millis());
    let WireOperation::Document(document) = plan.operation else {
        panic!("expected the document operation");
    };
    assert_eq!(document.mode, WireDocumentMode::SchemaResolution { source });
    let steps = if scenario == SchemaResolutionFixture::Empty {
        &[][..]
    } else {
        &["head", "reverse"][..]
    };
    assert_eq!(document.steps.len(), steps.len());
    for (actual, expected) in document.steps.into_iter().zip(steps) {
        assert_eq!(actual.into_model().unwrap().as_str(), *expected);
    }
    let [WireInput::Value { name, value }] = document.inputs.0.as_slice() else {
        panic!("expected the typed schema resolution binding");
    };
    assert_eq!(name, "limit");
    let value = value.clone().into_model().unwrap();
    assert_eq!(value.dtype(), &Dtype::Int64);
    assert!(matches!(value.value(), ScalarValue::Integer(2)));

    let schema = Schema::try_from_columns(vec![Field::new("a", Dtype::Int64)]).unwrap();
    let wire_schema = WireSchema::from_model(&schema).unwrap();
    let mut observed = Vec::new();
    let grant = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    let terminal = match scenario {
        SchemaResolutionFixture::Deadline => Some(WireResult::Engine(WireEngineError::from_model(
            &EngineError::deadline_exceeded("fixture plan"),
        ))),
        SchemaResolutionFixture::Rejected => Some(WireResult::Rejected(
            WireEngineError::from_model(&EngineError::request("fixture plan", "rejected source")),
        )),
        SchemaResolutionFixture::Empty | SchemaResolutionFixture::BeforeWalk => {
            Some(WireResult::Value(Some(WireDocumentExecution::Report {
                source: wire_schema.clone(),
                steps: vec![],
                output: (scenario == SchemaResolutionFixture::Empty).then_some(grant),
            })))
        }
        _ => None,
    };
    let terminal = if let Some(terminal) = terminal {
        terminal
    } else {
        for (ordinal, &name) in (0..).zip(steps) {
            let id = WireStepId::from_model(&StepId::new(name).unwrap());
            send_control(
                output,
                epoch,
                RequestId::new(2),
                ControlBody::Walk(WireWalkTurn {
                    id: id.clone(),
                    index: ordinal,
                    ordinal,
                    schema: wire_schema.clone(),
                }),
            );
            let ControlBody::Decide(decide) = read(2) else {
                panic!("the active schema resolution expects its next Decide");
            };
            assert_eq!(decide.ordinal, ordinal);
            assert!(decide.remaining_ms > 0 && decide.remaining_ms <= budget);
            budget = decide.remaining_ms;
            if scenario == SchemaResolutionFixture::Stop && ordinal == 1 {
                assert_eq!(decide.decision, WireDecision::Stop {});
                break;
            }

            if scenario.gate_engine() && ordinal == 0 {
                let WireDecision::Engine { error } = decide.decision else {
                    panic!("expected the editor's engine decision");
                };
                assert_eq!(
                    error.into_model().to_string(),
                    "fixture editor: gate engine failure"
                );
                break;
            }

            let WireDecision::Allow {
                index,
                id: allowed,
                ordinal: continued,
                call,
                methods,
                unjudged,
            } = decide.decision
            else {
                panic!("expected the exact admitted schema resolution turn");
            };
            assert_eq!((index, allowed, continued), (ordinal, id.clone(), ordinal));
            assert!(methods.is_empty() && !unjudged);
            let call = call.into_model(TimeZonePolicy::Validate).unwrap();
            if ordinal == 0 {
                assert_eq!(call.entry_id(), "LazyFrame.head");
                assert_eq!(call.arguments().len(), 1);
                assert_eq!(call.argument("n"), Some(&Value::Integer(2)));
            } else {
                assert_eq!(call.entry_id(), "LazyFrame.reverse");
                assert!(call.arguments().is_empty());
            }
            let outcome = if matches!(
                scenario,
                SchemaResolutionFixture::Refusal | SchemaResolutionFixture::RefusalThenValid
            ) && ordinal == 0
            {
                let step = id.clone().into_model().unwrap();
                let refusal = StepRefusal::new(
                    Location::of_step(0, Some(step)),
                    RunCause::UnknownTable("absent".to_owned()),
                );
                WireNativeOutcome::Refused {
                    refusal: WireStepRefusal::from_model(&refusal).unwrap(),
                }
            } else {
                WireNativeOutcome::Valid {
                    schema: wire_schema.clone(),
                    changes: vec![],
                }
            };
            observed.push(WireNativeStep {
                index: ordinal,
                id,
                expressions: vec![],
                outcome,
                rows: WireStepRows::NotCounted {},
            });
            if matches!(
                scenario,
                SchemaResolutionFixture::AfterAllow | SchemaResolutionFixture::Refusal
            ) {
                break;
            }
        }
        if scenario == SchemaResolutionFixture::EngineDecision {
            WireResult::Engine(WireEngineError::from_model(&EngineError::request(
                "fixture editor",
                "gate engine failure",
            )))
        } else {
            WireResult::Value(Some(WireDocumentExecution::Report {
                source: wire_schema.clone(),
                steps: observed,
                output: (scenario == SchemaResolutionFixture::Complete).then_some(grant),
            }))
        }
    };
    send_control(
        output,
        epoch,
        RequestId::new(2),
        ControlBody::Reply(WireReply::Document(terminal)),
    );
    if scenario.malformed() || scenario == SchemaResolutionFixture::Deadline {
        assert!(
            read_control(input).is_none(),
            "a retiring schema resolution sends no follow-up control"
        );
        return;
    }

    assert!(matches!(
        read(2),
        ControlBody::Settle {
            call: StoppableCall::SchemaResolution
        }
    ));
    let ControlBody::Request(followup) = read(3) else {
        panic!(
            "the ordinary direct schema resolution terminal must allow a same-epoch schema request"
        );
    };
    let WireOperation::Schema { frame } = followup.operation else {
        panic!("expected the follow-up schema on the proper lease");
    };
    assert_eq!(
        frame,
        if scenario.produces_output() {
            grant
        } else {
            source
        }
    );
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(wire_schema))),
    );
    assert!(
        read_control(input).is_none(),
        "scoped fixture followed by shutdown"
    );
}

pub(crate) fn serve_document_child_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    fn exact_control(input: &mut impl Read, epoch: Epoch, number: u64) -> ControlBody {
        let control = read_control(input).expect("exact direct document fixture control");
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), RequestId::new(number));
        control.into_body()
    }

    fn exact_request(input: &mut impl Read, epoch: Epoch, number: u64) -> WireRequest {
        let ControlBody::Request(request) = exact_control(input, epoch, number) else {
            panic!("expected request {number}");
        };
        assert!(request.remaining_ms > 0);
        request
    }

    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    for (number, handle) in [(1, source), (2, lookup)] {
        let scan = exact_request(input, epoch, number);
        assert!(scan.parent_document.is_none());
        assert!(matches!(scan.operation, WireOperation::Scan { .. }));
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(handle))),
        );
    }
    let mut held = BTreeMap::new();
    for number in 3..=9 {
        let request = exact_request(input, epoch, number);
        assert!(request.parent_document.is_none());
        let WireOperation::Ask(WireQuery::ParseDate { date: string }) = request.operation else {
            panic!("each earlier public holder opens one ordinary question");
        };
        assert!(
            held.insert(string.clone(), RequestId::new(number).unwrap())
                .is_none()
        );
    }
    for index in 0..7 {
        assert!(held.contains_key(&format!("held-for-child-{index}")));
    }
    fs::write(epoch_marker(root, "document-seven-held", epoch), []).unwrap();

    let plan = exact_request(input, epoch, 10);
    assert!(plan.parent_document.is_none());
    assert!(u128::from(plan.remaining_ms) <= MARKER_BUDGET.as_millis());
    let parent = WireDocumentTurn {
        request: RequestId::new(10).unwrap(),
        ordinal: 0,
    };
    let WireOperation::Document(document) = plan.operation else {
        panic!("the eighth public credit belongs to the schema resolution parent");
    };
    assert_eq!(document.mode, WireDocumentMode::SchemaResolution { source });
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(document.steps.as_slice(), std::slice::from_ref(&step));
    assert!(matches!(document.inputs.0.as_slice(),
        [WireInput::Table { name, node, frame }] if name == "lookup" && node == "Lookup" && *frame == lookup));
    let source_schema = Schema::try_from_columns(vec![Field::new("amount", Dtype::Int64)]).unwrap();
    let source_schema = WireSchema::from_model(&source_schema).unwrap();
    send_control(
        output,
        epoch,
        Some(parent.request),
        ControlBody::Walk(WireWalkTurn {
            id: step.clone(),
            index: 0,
            ordinal: 0,
            schema: source_schema.clone(),
        }),
    );

    let opening = read_control(input).expect("the first action from the borrowed gate");
    assert_eq!(opening.epoch(), epoch);
    if opening.request_id() == Some(parent.request) {
        let ControlBody::Decide(decide) = opening.into_body() else {
            panic!("expected the baseline gate's typed decision");
        };
        assert_eq!(decide.ordinal, parent.ordinal);
        let WireDecision::Engine { error } = decide.decision else {
            panic!("the gate declined without a typed engine cause");
        };
        assert_eq!(
            error.clone().into_model().to_string(),
            "executing the document: a document table schema question is unavailable"
        );
        send_control(
            output,
            epoch,
            Some(parent.request),
            ControlBody::Reply(WireReply::Document(WireResult::Engine(error))),
        );
        assert!(
            read_control(input).is_none(),
            "the unsupported schema resolution returns to its caller"
        );
        return;
    }
    assert_eq!(opening.request_id(), RequestId::new(11));
    let ControlBody::Request(schema) = opening.into_body() else {
        panic!("expected the exact schema child");
    };
    assert!(schema.remaining_ms > 0);
    assert_eq!(schema.parent_document, Some(parent));
    assert!(schema.remaining_ms <= plan.remaining_ms);
    assert!(matches!(schema.operation, WireOperation::Schema { frame } if frame == lookup));
    let lookup_schema = Schema::try_from_columns(vec![Field::new("code", Dtype::String)]).unwrap();
    send_control(
        output,
        epoch,
        RequestId::new(11),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&lookup_schema).unwrap(),
        ))),
    );

    let literal = exact_request(input, epoch, 12);
    assert_eq!(literal.parent_document, Some(parent));
    assert!(literal.remaining_ms <= schema.remaining_ms);
    let WireOperation::Ask(WireQuery::LiteralDtype { value }) = literal.operation else {
        panic!("the literal question is a hosted child");
    };
    assert_eq!(
        value.clone().into_model().unwrap(),
        LiteralValue::Integer(7)
    );
    send_control(
        output,
        epoch,
        RequestId::new(12),
        ControlBody::Reply(WireReply::Ask(WireQueryAnswer::LiteralDtype(
            WireResult::Value(Some(WireDtype::from_model(&Dtype::Int32).unwrap())),
        ))),
    );

    let ControlBody::Decide(decide) = exact_control(input, epoch, 10) else {
        panic!("child completion reopens the same parent turn to Decide");
    };
    assert_eq!(decide.ordinal, parent.ordinal);
    assert!(decide.remaining_ms > 0 && decide.remaining_ms <= literal.remaining_ms);
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        methods,
        unjudged,
    } = decide.decision
    else {
        panic!("the gate admits the head step after both hosted answers");
    };
    assert_eq!((index, id, ordinal), (0, step.clone(), 0));
    assert!(methods.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    assert_eq!(call.entry_id(), "LazyFrame.head");
    assert_eq!(call.arguments().len(), 1);
    assert_eq!(call.argument("n"), Some(&Value::Integer(2)));

    let grant = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
    let report = WireDocumentExecution::Report {
        source: source_schema.clone(),
        steps: vec![WireNativeStep {
            index: 0,
            id: step,
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: source_schema.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(grant),
    };
    send_control(
        output,
        epoch,
        Some(parent.request),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(report)))),
    );
    expect_schema_resolution_settle(input, epoch, parent.request);
    let followup = exact_request(input, epoch, 13);
    assert!(followup.parent_document.is_none());
    assert!(matches!(followup.operation, WireOperation::Schema { frame } if frame == grant));
    send_control(
        output,
        epoch,
        RequestId::new(13),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(source_schema))),
    );
    for (string, id) in held {
        send_control(
            output,
            epoch,
            Some(id),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
                WireResult::Value(string),
            ))),
        );
    }
    while let Some(control) = read_control(input) {
        // The granted output can be released as its final caller clone drops.
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), None);
        assert!(matches!(control.into_body(), ControlBody::Release(handles) if handles == [grant]));
    }
}

pub(crate) fn serve_held_document_cancellation(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    first: bool,
) {
    if !first {
        let operation = read_request_opening(input, epoch, 1);
        assert!(
            matches!(operation, WireOperation::Ask(WireQuery::ParseDate { date: string }) if string == "fresh after the gate")
        );
        send_control(
            output,
            epoch,
            RequestId::new(1),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
                WireResult::Value("1:fresh after the gate".to_owned()),
            ))),
        );
        assert!(
            read_control(input).is_none(),
            "the replacement receives only fresh work"
        );
        return;
    }

    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let WireOperation::Document(plan) = read_request_opening(input, epoch, 2) else {
        panic!("expected a parent scope for the held gate");
    };
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(plan.mode, WireDocumentMode::SchemaResolution { source });
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    let schema = Schema::try_from_columns(vec![Field::new("amount", Dtype::Int64)]).unwrap();
    send_control(
        output,
        epoch,
        RequestId::new(2),
        ControlBody::Walk(WireWalkTurn {
            id: step,
            index: 0,
            ordinal: 0,
            schema: WireSchema::from_model(&schema).unwrap(),
        }),
    );
    // The process holds its lease and waits for a real next frame or closure.
    // It never manufactures a deadline, cancellation terminal, or editor Stop.
    if read_control(input).is_some() {
        fs::write(epoch_marker(root, "unexpected-held-gate-action", epoch), []).unwrap();
        panic!("the held parent emitted an action after cancellation");
    }
}

pub(crate) fn serve_multipart_walk_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    stopping: bool,
) {
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );

    let WireOperation::Document(plan) = read_request_opening(input, epoch, 2) else {
        panic!("expected the claimed schema resolution parent");
    };
    let step = WireStepId::from_model(&StepId::new("wide").unwrap());
    assert_eq!(plan.mode, WireDocumentMode::SchemaResolution { source });
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    assert!(plan.inputs.0.is_empty());
    let parent = RequestId::new(2).unwrap();
    let stream = StreamId::new(71).unwrap();
    let schema = Schema::try_from_columns(vec![multipart_walk_column()]).unwrap();
    let walk = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step,
            index: 0,
            ordinal: 0,
            schema: WireSchema::from_model(&schema).unwrap(),
        }),
    )
    .unwrap();
    let pending = write_multipart_prefix(output, &walk, stream, TransferRole::Walk { ordinal: 0 });
    let tail = MULTIPART_WALK_COLUMN_TAIL.as_bytes();
    assert!(
        WireChunk::decode(&pending)
            .unwrap()
            .bytes()
            .windows(tail.len())
            .any(|bytes| bytes == tail)
    );
    fs::write(epoch_marker(root, "walk-held-last", epoch), []).unwrap();
    if stopping {
        let stopped = read_control(input).expect("Stop while the final Walk chunk is held");
        assert_eq!(
            (stopped.epoch(), stopped.request_id()),
            (epoch, Some(parent))
        );
        assert!(matches!(
            stopped.into_body(),
            ControlBody::Stop {
                call: StoppableCall::SchemaResolution
            }
        ));
        write_frame(output, &pending);
        fs::write(epoch_marker(root, "walk-stop-released", epoch), []).unwrap();
        send_control(
            output,
            epoch,
            Some(parent),
            ControlBody::Reply(WireReply::Document(WireResult::Value(None))),
        );
    } else {
        wait_for_path(&epoch_marker(root, "walk-release-last", epoch));
        write_frame(output, &pending);

        let decide =
            read_control(input).expect("the caller's exact decision for its reassembled Walk");
        assert_eq!((decide.epoch(), decide.request_id()), (epoch, Some(parent)));
        let ControlBody::Decide(decide) = decide.into_body() else {
            panic!("the caller answers the exact Walk");
        };
        assert_eq!(decide.ordinal, 0);
        assert!(
            decide.remaining_ms > 0
                && u128::from(decide.remaining_ms) <= (MARKER_BUDGET * 2).as_millis()
        );
        let WireDecision::Engine { error } = decide.decision else {
            panic!("expected the caller's authored typed Engine decision");
        };
        assert_eq!(
            error.clone().into_model().to_string(),
            "multipart Walk fixture: schema reached the borrowed gate"
        );
        send_control(
            output,
            epoch,
            Some(parent),
            ControlBody::Reply(WireReply::Document(WireResult::Engine(error))),
        );
    }

    expect_schema_resolution_settle(input, epoch, parent);
    let later = read_request_opening(input, epoch, 3);
    assert!(
        matches!(later, WireOperation::Ask(WireQuery::ParseDate { date: string }) if string == "ordinary request after multipart Walk")
    );
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
            WireResult::Value("3:ordinary request after multipart Walk".to_owned()),
        ))),
    );
    assert!(read_control(input).is_none());
}

pub(crate) fn write_multipart_prefix(
    output: &mut impl Write,
    control: &WireControl,
    stream: StreamId,
    role: TransferRole,
) -> WireFrame {
    let packet = ControlPacket::encode(control, stream).unwrap();
    write_multipart_packet_prefix(output, control, packet, stream, role)
}

pub(crate) fn write_multipart_packet_prefix(
    output: &mut impl Write,
    control: &WireControl,
    mut packet: ControlPacket,
    stream: StreamId,
    role: TransferRole,
) -> WireFrame {
    assert_eq!(packet.stream_id(), Some(stream));
    let announcement = packet.next_frame().unwrap().unwrap();
    let declared = WireControl::decode(&announcement).unwrap();
    assert_eq!(
        (declared.epoch(), declared.request_id()),
        (control.epoch(), control.request_id())
    );
    let ControlBody::Transfer(metadata) = declared.into_body() else {
        panic!("the large control must use an actual transfer");
    };
    assert_eq!(metadata.stream, stream);
    assert_eq!(metadata.role, role);
    assert_eq!(metadata.remaining_ms, None);
    assert!(metadata.length > u64::try_from(FrameKind::Control.payload_limit()).unwrap());
    write_frame(output, &announcement);
    let mut pending = packet.next_frame().unwrap().unwrap();
    let mut count = 0;
    while let Some(next) = packet.next_frame().unwrap() {
        write_frame(output, &pending);
        pending = next;
        count += 1;
    }
    assert!(count > 0);
    pending
}

pub(crate) fn serve_multipart_terminal_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let WireOperation::Document(plan) = read_request_opening(input, epoch, 2) else {
        panic!("expected the claimed schema resolution parent");
    };
    assert_eq!(plan.mode, WireDocumentMode::SchemaResolution { source });
    let steps = ["select", "reverse-after-multipart"].map(|step| StepId::new(step).unwrap());
    assert_eq!(plan.steps, steps.each_ref().map(WireStepId::from_model),);
    assert!(plan.inputs.0.is_empty());
    let parent = RequestId::new(2).unwrap();
    let walk_stream = StreamId::new(71).unwrap();
    let terminal_stream = StreamId::new(parent.get()).unwrap();
    assert_ne!(walk_stream, terminal_stream);
    let narrow = amount_schema();
    let wide = Schema::try_from_columns(vec![multipart_walk_column(), narrow.columns()[0].clone()])
        .unwrap();
    let calls = multipart_terminal_schema_resolution_calls();

    for (index, step) in steps.iter().enumerate() {
        let ordinal = u64::try_from(index).unwrap();
        let schema = if index == 0 { &wide } else { &narrow };
        let walk = WireControl::new(
            epoch,
            Some(parent),
            ControlBody::Walk(WireWalkTurn {
                id: WireStepId::from_model(step),
                index: ordinal,
                ordinal,
                schema: WireSchema::from_model(schema).unwrap(),
            }),
        )
        .unwrap();
        if index == 0 {
            let last =
                write_multipart_prefix(output, &walk, walk_stream, TransferRole::Walk { ordinal });
            write_frame(output, &last);
        } else {
            write_frame(output, &walk.encode().unwrap());
        }

        let control = read_control(input).expect("exact Decide for the published Walk");
        assert_eq!(
            (control.epoch(), control.request_id()),
            (epoch, Some(parent))
        );
        let ControlBody::Decide(decide) = control.into_body() else {
            panic!("expected a normal authored schema resolution decision");
        };
        assert_eq!(decide.ordinal, ordinal);
        assert!(
            decide.remaining_ms > 0
                && u128::from(decide.remaining_ms) <= (MARKER_BUDGET * 2).as_millis()
        );
        let WireDecision::Allow {
            index: reported,
            id,
            ordinal: allowed,
            call,
            methods,
            unjudged,
        } = decide.decision
        else {
            panic!("expected Allow for each planned step");
        };
        assert_eq!(
            (reported, id.into_model().unwrap(), allowed),
            (ordinal, step.clone(), ordinal)
        );
        assert_eq!(
            call.into_model(TimeZonePolicy::Validate).unwrap(),
            calls[index]
        );
        assert!(methods.is_empty() && !unjudged);
    }

    let output_handle = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    let observed = steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let expressions = if index == 0 {
                vec![ExpressionDtypes::new(
                    Location::of_step(0, Some(step.clone()))
                        .then(Segment::Parameter("exprs".to_owned()))
                        .then(Segment::Item(0)),
                    Resolution::Dtype(Dtype::Int64),
                    vec![],
                )]
            } else {
                vec![]
            };
            WireNativeStep::from_model(&NativeStep {
                index,
                id: step.clone(),
                expressions,
                outcome: NativeOutcome::Valid {
                    schema: narrow.clone(),
                    changes: vec![],
                },
                rows: StepRows::NotCounted,
            })
            .unwrap()
        })
        .collect();
    let control = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source: WireSchema::from_model(&wide).unwrap(),
                steps: observed,
                output: Some(output_handle),
            },
        )))),
    )
    .unwrap();
    let last = write_multipart_prefix(output, &control, terminal_stream, TransferRole::Reply);
    let step_tail = steps[1].as_str().as_bytes();
    assert!(
        WireChunk::decode(&last)
            .unwrap()
            .bytes()
            .windows(step_tail.len())
            .any(|bytes| bytes == step_tail)
    );
    fs::write(epoch_marker(root, "terminal-held-last", epoch), []).unwrap();
    wait_for_path(&epoch_marker(root, "terminal-release-last", epoch));
    write_frame(output, &last);

    expect_schema_resolution_settle(input, epoch, parent);
    let later = read_request_opening(input, epoch, 3);
    assert!(matches!(later, WireOperation::Schema { frame } if frame == output_handle));
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&narrow).unwrap(),
        ))),
    );
    assert!(read_control(input).is_none());
}

pub(crate) fn serve_multipart_decide_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    case: MultipartDecideFixture,
) {
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let parent = RequestId::new(2).unwrap();
    let opening = read_control(input).expect("one claimed schema resolution opening");
    assert_eq!(
        (opening.epoch(), opening.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Request(opening) = opening.into_body() else {
        panic!("expected the exact direct schema resolution opening");
    };
    assert!(opening.parent_document.is_none());
    assert!(opening.remaining_ms > 0);
    let original_budget = opening.remaining_ms;
    let WireOperation::Document(plan) = opening.operation else {
        panic!("expected the schema resolution operation");
    };
    assert_eq!(plan.mode, WireDocumentMode::SchemaResolution { source });
    assert!(plan.inputs.0.is_empty());
    let step = StepId::new("large-select").unwrap();
    let wire_step = WireStepId::from_model(&step);
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&wire_step));
    let name = multipart_selected_column();
    let wide = Schema::try_from_columns(vec![Field::new(name.clone(), Dtype::Int64)]).unwrap();
    let wide = WireSchema::from_model(&wide).unwrap();
    let walk = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            index: 0,
            ordinal: 0,
            id: wire_step,
            schema: wide.clone(),
        }),
    )
    .unwrap();
    let terminal_stream = StreamId::new(parent.get()).unwrap();
    let walk_frame = write_multipart_prefix(
        output,
        &walk,
        StreamId::new(71).unwrap(),
        TransferRole::Walk { ordinal: 0 },
    );
    write_frame(output, &walk_frame);

    let Some(announcement) = read_control(input) else {
        // A direct-only baseline closes without opening a transfer.
        return;
    };
    assert_eq!(
        (announcement.epoch(), announcement.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Transfer(metadata) = announcement.into_body() else {
        panic!("the authored selection must declare a multipart Decide");
    };
    assert_eq!(metadata.role, TransferRole::Decide { ordinal: 0 });
    assert_ne!(
        metadata.stream, terminal_stream,
        "the parent opening stream ID is reserved"
    );
    assert!(metadata.length > u64::try_from(FrameKind::Control.payload_limit()).unwrap());
    let budget = metadata
        .remaining_ms
        .expect("the Decide carries its remaining budget");
    assert!(budget > 0 && budget <= original_budget);
    if case != MultipartDecideFixture::Report {
        let _ = observe_started_request_chunk(input, metadata);
        fs::write(
            epoch_marker(root, "multipart-decide-body-started", epoch),
            [],
        )
        .unwrap();
        let stream = if case == MultipartDecideFixture::Deadline {
            metadata.stream
        } else {
            terminal_stream
        };
        send_control(
            output,
            epoch,
            Some(parent),
            ControlBody::TransferExpired { stream },
        );
        // Keep the stdin body held until the host retires this process.
        wait_for_path(&epoch_marker(
            root,
            "multipart-decide-unexpected-release",
            epoch,
        ));
        return;
    }

    let mut transfer =
        ControlTransfer::new(epoch, parent, metadata, TransferRole::Decide { ordinal: 0 }).unwrap();
    let mut count = 0;
    let complete = loop {
        let next = read_frame(input).expect("every decision chunk arrives");
        count += 1;
        if let Some(complete) = transfer.push(&next).unwrap() {
            break complete;
        }
    };
    assert!(count > 1);
    let ControlBody::Decide(complete) = complete.into_body() else {
        panic!("the authenticated multipart payload is a Decide");
    };
    assert_eq!((complete.ordinal, complete.remaining_ms), (0, budget));
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        methods,
        unjudged,
    } = complete.decision
    else {
        panic!("expected the actual UTF-8 selection admission");
    };
    assert_eq!(
        (index, id.into_model().unwrap(), ordinal),
        (0, step.clone(), 0)
    );
    assert!(methods.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    let expected = multipart_select_call(&name);
    assert!(
        call == expected,
        "the exact authored call and all UTF-8 selection bytes arrive"
    );

    let narrow = Schema::try_from_columns(vec![Field::new("kept", Dtype::Int64)]).unwrap();
    let narrow = WireSchema::from_model(&narrow).unwrap();
    let output_handle = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    let report = WireDocumentExecution::Report {
        source: wide,
        steps: vec![WireNativeStep {
            index: 0,
            id: WireStepId::from_model(&step),
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: narrow.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(output_handle),
    };
    let control = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(report)))),
    )
    .unwrap();
    let last = write_multipart_prefix(output, &control, terminal_stream, TransferRole::Reply);
    write_frame(output, &last);
    expect_schema_resolution_settle(input, epoch, parent);
    let schema = read_request_opening(input, epoch, 3);
    assert!(matches!(schema, WireOperation::Schema { frame } if frame == output_handle));
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(narrow))),
    );
    assert!(read_control(input).is_none());
}

pub(crate) fn serve_multipart_lookup_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    for (number, frame) in [(1, source), (2, lookup)] {
        assert!(matches!(
            read_request_opening(input, epoch, number),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let parent = RequestId::new(3).unwrap();
    let open = read_control(input).expect("an exact parent opening");
    assert_eq!((open.epoch(), open.request_id()), (epoch, Some(parent)));
    let ControlBody::Request(open) = open.into_body() else {
        panic!("expected the schema resolution Request");
    };
    assert!(open.parent_document.is_none() && open.remaining_ms > 0);
    let WireOperation::Document(plan) = open.operation else {
        panic!("expected the schema resolution request");
    };
    assert_eq!(plan.mode, WireDocumentMode::SchemaResolution { source });
    assert!(
        matches!(&plan.inputs.0[..], [WireInput::Table { name, node, frame }] if
        name == "lookup" && node == "Lookup" && *frame == lookup)
    );
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    let narrow = WireSchema::from_model(&amount_schema()).unwrap();
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step.clone(),
            index: 0,
            ordinal: 0,
            schema: narrow.clone(),
        }),
    );

    let child = RequestId::new(4).unwrap();
    let turn = WireDocumentTurn {
        request: parent,
        ordinal: 0,
    };
    let request = read_control(input).expect("the exact Schema child opening");
    assert_eq!(
        (request.epoch(), request.request_id()),
        (epoch, Some(child))
    );
    let ControlBody::Request(request) = request.into_body() else {
        panic!("expected Schema under the exact borrowed turn");
    };
    assert_eq!(request.parent_document, Some(turn));
    assert!(request.remaining_ms > 0 && request.remaining_ms <= open.remaining_ms);
    assert!(matches!(request.operation, WireOperation::Schema { frame } if frame == lookup));
    let wide = Schema::try_from_columns(vec![multipart_walk_column()]).unwrap();
    let reply = WireControl::new(
        epoch,
        Some(child),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&wide).unwrap(),
        ))),
    )
    .unwrap();
    let stream = StreamId::new(43).unwrap();
    let packet = ControlPacket::encode_child_reply(&reply, stream, turn).unwrap();
    let final_frame = write_multipart_packet_prefix(
        output,
        &reply,
        packet,
        stream,
        TransferRole::ChildReply { parent: turn },
    );
    let tail = MULTIPART_WALK_COLUMN_TAIL.as_bytes();
    assert!(
        WireChunk::decode(&final_frame)
            .unwrap()
            .bytes()
            .windows(tail.len())
            .any(|bytes| bytes == tail)
    );
    fs::write(epoch_marker(root, "lookup-held-last", epoch), []).unwrap();
    wait_for_path(&epoch_marker(root, "lookup-release-last", epoch));
    write_frame(output, &final_frame);

    let control = read_control(input).expect("the resumed gate answers its own parent");
    assert_eq!(
        (control.epoch(), control.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Decide(decide) = control.into_body() else {
        panic!("expected a normal Decide for the resumed schema resolution");
    };
    assert_eq!(decide.ordinal, turn.ordinal);
    assert!(decide.remaining_ms > 0 && decide.remaining_ms <= request.remaining_ms);
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        methods,
        unjudged,
    } = decide.decision
    else {
        panic!("the completed lookup permits the gate to Allow");
    };
    assert_eq!((index, id, ordinal), (0, step.clone(), 0));
    assert!(methods.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    assert_eq!(call.entry_id(), "LazyFrame.head");
    assert_eq!(call.arguments().len(), 1);
    assert_eq!(call.argument("n"), Some(&Value::Integer(2)));

    let grant = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
    let body = WireDocumentExecution::Report {
        source: narrow.clone(),
        steps: vec![WireNativeStep {
            index: 0,
            id: step,
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: narrow.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(grant),
    };
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(body)))),
    );
    expect_schema_resolution_settle(input, epoch, parent);
    assert!(
        matches!(read_request_opening(input, epoch, 5), WireOperation::Schema { frame } if frame == grant)
    );
    send_control(
        output,
        epoch,
        RequestId::new(5),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(narrow))),
    );
    assert!(read_control(input).is_none());
}

pub(crate) fn serve_multipart_cast_literal_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    case: MultipartCastLiteralFixture,
) {
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    for (number, frame) in [(1, source), (2, lookup)] {
        assert!(matches!(
            read_request_opening(input, epoch, number),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let parent = RequestId::new(3).unwrap();
    let opening = read_control(input).expect("the exact hosted schema resolution opening");
    assert_eq!(
        (opening.epoch(), opening.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Request(opening) = opening.into_body() else {
        panic!("expected the top-level schema resolution request");
    };
    assert!(opening.parent_document.is_none() && opening.remaining_ms > 0);
    let WireOperation::Document(plan) = opening.operation else {
        panic!("expected the document operation");
    };
    assert_eq!(plan.mode, WireDocumentMode::SchemaResolution { source });
    let step = WireStepId::from_model(&StepId::new("literal-head").unwrap());
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    assert!(matches!(plan.inputs.0.as_slice(),
        [WireInput::Table { name, node, frame }] if name == "lookup" && node == "Lookup" && *frame == lookup));
    let turn = WireDocumentTurn {
        request: parent,
        ordinal: 0,
    };
    let schema = WireSchema::from_model(&amount_schema()).unwrap();
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step.clone(),
            index: 0,
            ordinal: 0,
            schema: schema.clone(),
        }),
    );

    let metadata_lookup = read_control(input).expect("the named lookup opens first");
    assert_eq!(
        (metadata_lookup.epoch(), metadata_lookup.request_id()),
        (epoch, RequestId::new(4))
    );
    let ControlBody::Request(metadata_lookup) = metadata_lookup.into_body() else {
        panic!("expected the exact named Schema child request");
    };
    assert_eq!(metadata_lookup.parent_document, Some(turn));
    assert!(
        metadata_lookup.remaining_ms > 0 && metadata_lookup.remaining_ms <= opening.remaining_ms
    );
    assert!(
        matches!(metadata_lookup.operation, WireOperation::Schema { frame } if frame == lookup)
    );
    send_control(
        output,
        epoch,
        RequestId::new(4),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&cast_literal_lookup_schema()).unwrap(),
        ))),
    );

    let child = RequestId::new(5).unwrap();
    let Some(opened) = read_control(input) else {
        // Direct-only baseline rejects the large child before opening it.
        return;
    };
    assert_eq!((opened.epoch(), opened.request_id()), (epoch, Some(child)));
    let ControlBody::Transfer(metadata) = opened.into_body() else {
        panic!("expected the multipart CastLiteral child declaration");
    };
    assert_eq!(metadata.role, TransferRole::ChildRequest { parent: turn });
    let budget = metadata
        .remaining_ms
        .expect("the child samples the original parent budget");
    assert!(budget > 0 && budget <= metadata_lookup.remaining_ms);
    assert!(metadata.length > u64::try_from(FrameKind::Control.payload_limit()).unwrap());
    assert_eq!(metadata.stream, StreamId::new(child.get()).unwrap());
    if case != MultipartCastLiteralFixture::Report {
        let _ = observe_started_request_chunk(input, metadata);
        fs::write(
            epoch_marker(root, "multipart-child-body-started", epoch),
            [],
        )
        .unwrap();
        let stream = if case == MultipartCastLiteralFixture::Deadline {
            metadata.stream
        } else {
            StreamId::new(4).unwrap()
        };
        send_control(
            output,
            epoch,
            Some(child),
            ControlBody::TransferExpired { stream },
        );
        // Leave remaining stdin unread until the host handles the exact notice.
        wait_for_path(&epoch_marker(
            root,
            "multipart-child-unexpected-release",
            epoch,
        ));
        return;
    }

    let mut transfer = ControlTransfer::new(
        epoch,
        child,
        metadata,
        TransferRole::ChildRequest { parent: turn },
    )
    .unwrap();
    let mut chunks = 0;
    let request = loop {
        let frame = read_frame(input).expect("all consecutive child chunks");
        chunks += 1;
        if let Some(control) = transfer.push(&frame).unwrap() {
            break control;
        }
    };
    assert!(chunks > 1);
    let ControlBody::Request(request) = request.into_body() else {
        panic!("the authenticated child payload is a request");
    };
    assert_eq!(request.parent_document, Some(turn));
    assert_eq!(request.remaining_ms, budget);
    let WireOperation::Ask(WireQuery::CastLiteral { value, dtype }) = request.operation else {
        panic!("expected the hosted cast literal question");
    };
    assert_eq!(
        dtype.into_model(TimeZonePolicy::Validate).unwrap(),
        DocumentDtype::new(Dtype::String, TimeZonePolicy::Validate).unwrap()
    );
    let LiteralValue::String(received) = value.into_model().unwrap() else {
        panic!("expected the full authored UTF-8 string");
    };
    let LiteralValue::String(expected) = oversized_cast_literal() else {
        unreachable!("fixture string")
    };
    assert!(
        received.as_bytes() == expected.as_bytes(),
        "the complete child literal arrives byte-for-byte"
    );
    drop(expected);
    let answer = Scalar::new(Dtype::String, ScalarValue::String(received)).unwrap();
    let reply = WireControl::new(
        epoch,
        Some(child),
        ControlBody::Reply(WireReply::Ask(WireQueryAnswer::CastLiteral(
            WireResult::Value(WireScalar::from_model(&answer).unwrap()),
        ))),
    )
    .unwrap();
    let role = TransferRole::ChildReply { parent: turn };
    let stream = StreamId::new(57).unwrap();
    let packet = ControlPacket::encode_child_reply(&reply, stream, turn).unwrap();
    let last = write_multipart_packet_prefix(output, &reply, packet, stream, role);
    write_frame(output, &last);

    let decision = read_control(input).expect("the completed typed query resumes the same parent");
    assert_eq!(
        (decision.epoch(), decision.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Decide(decision) = decision.into_body() else {
        panic!("expected Decide for the parent");
    };
    assert_eq!(decision.ordinal, turn.ordinal);
    assert!(decision.remaining_ms > 0 && decision.remaining_ms <= budget);
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        methods,
        unjudged,
    } = decision.decision
    else {
        panic!("the typed result reaches the borrowed gate and allows its step");
    };
    assert_eq!((index, id, ordinal), (0, step.clone(), 0));
    assert!(methods.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    assert_eq!(call.entry_id(), "LazyFrame.head");
    assert_eq!(call.arguments().len(), 1);
    assert_eq!(call.argument("n"), Some(&Value::Integer(2)));

    let grant = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
    let report = WireDocumentExecution::Report {
        source: schema.clone(),
        steps: vec![WireNativeStep {
            index: 0,
            id: step,
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: schema.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(grant),
    };
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(report)))),
    );
    expect_schema_resolution_settle(input, epoch, parent);
    assert!(
        matches!(read_request_opening(input, epoch, 6), WireOperation::Schema { frame } if frame == grant)
    );
    send_control(
        output,
        epoch,
        RequestId::new(6),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(schema))),
    );
    assert!(read_control(input).is_none());
}

pub(crate) fn serve_working_document(
    input: &mut impl Read,
    output: &mut impl Write,
    epoch: Epoch,
    case: WorkingDocumentFixture,
) {
    let read = |input: &mut _, id| {
        let control = read_control(input).expect("working-document control");
        assert_eq!(
            (control.epoch(), control.request_id()),
            (epoch, RequestId::new(id))
        );
        control.into_body()
    };
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let source = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::WorkingRows);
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
    assert!(
        matches!(read_request_opening(input, epoch, 2), WireOperation::WorkingRows { frame: actual, rows }
        if actual == frame && rows == case.source_limit())
    );
    send_control(
        output,
        epoch,
        RequestId::new(2),
        ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(
            WireWorkingRows {
                handle: source,
                estimated_bytes: 4096,
            },
        )))),
    );
    assert!(matches!(
        read(input, 2),
        ControlBody::Settle {
            call: StoppableCall::WorkingRows
        }
    ));

    let Some(parent) = read_control(input) else {
        // Baseline supports working rows and closes after locally refusing the mode.
        return;
    };
    assert_eq!(
        (parent.epoch(), parent.request_id()),
        (epoch, RequestId::new(3))
    );
    let ControlBody::Request(parent) = parent.into_body() else {
        panic!("Counted or Preview opens as its own parent");
    };
    assert!(parent.parent_document.is_none());
    assert!(parent.remaining_ms > 0 && u128::from(parent.remaining_ms) <= CALL_BUDGET.as_millis());
    let WireOperation::Document(document) = parent.operation else {
        panic!("expected the document mode")
    };
    let (steps, calls) = case.steps_and_calls();
    let ids = steps.each_ref().map(WireStepId::from_model);
    assert_eq!(
        document.mode,
        if case.counted() {
            WireDocumentMode::Counted { source }
        } else {
            WireDocumentMode::Preview { source, limit: 1 }
        }
    );
    assert_eq!(document.steps, ids[..case.selected_steps()]);
    assert!(document.inputs.0.is_empty());

    let schema = WireSchema::from_model(&case.source_schema()).unwrap();
    let mut preceding_budget = parent.remaining_ms;
    for (index, id) in ids.iter().enumerate().take(case.visits()) {
        let ordinal = u64::try_from(index).unwrap();
        send_control(
            output,
            epoch,
            RequestId::new(3),
            ControlBody::Walk(WireWalkTurn {
                index: ordinal,
                ordinal,
                id: id.clone(),
                schema: schema.clone(),
            }),
        );
        let ControlBody::Decide(decide) = read(input, 3) else {
            panic!("expected the exact Decide")
        };
        assert_eq!(decide.ordinal, ordinal);
        assert!(decide.remaining_ms > 0 && decide.remaining_ms <= preceding_budget);
        preceding_budget = decide.remaining_ms;
        if matches!(case, WorkingDocumentFixture::PreviewStop) {
            assert_eq!(decide.decision, WireDecision::Stop {});
        } else {
            let WireDecision::Allow {
                index: decided,
                ordinal: continuation,
                id: step,
                call,
                methods,
                unjudged,
            } = decide.decision
            else {
                panic!("expected the application to Allow the observed prefix");
            };
            assert_eq!((decided, continuation, &step), (ordinal, ordinal, id));
            assert!(!unjudged && methods.is_empty());
            assert_eq!(
                call.into_model(TimeZonePolicy::Validate).unwrap(),
                calls[index]
            );
        }
    }
    let (terminal, followup_handle) =
        working_document_terminal(case, epoch, source, schema.clone(), &steps, &ids);
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(terminal)))),
    );
    let reply = if case.counted() {
        assert!(
            matches!(read_request_opening(input, epoch, 4), WireOperation::Schema { frame } if frame == followup_handle)
        );
        WireReply::Schema(WireResult::Value(schema))
    } else {
        assert!(
            matches!(read_request_opening(input, epoch, 4), WireOperation::RenderPreview { rows } if rows == followup_handle)
        );
        WireReply::RenderPreview(WireResult::Value(WirePreview::from_model(
            &working_document_preview(),
        )))
    };
    send_control(output, epoch, RequestId::new(4), ControlBody::Reply(reply));
    assert!(read_control(input).is_none());
}

pub(crate) fn working_document_terminal(
    case: WorkingDocumentFixture,
    epoch: Epoch,
    source: WireHandle,
    schema: WireSchema,
    steps: &[StepId; 2],
    ids: &[WireStepId; 2],
) -> (WireDocumentExecution, WireHandle) {
    if case.counted() {
        let output = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
        let steps = ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let failed = matches!(case, WorkingDocumentFixture::CountedFailure);
                let rows = match (failed, index) {
                    (true, 0) => WireStepRows::Failed {
                        error: WireEngineError::from_model(&working_document_row_error()),
                    },
                    (true, _) => WireStepRows::NotReached {
                        failed: ids[0].clone(),
                    },
                    _ => WireStepRows::Counted {
                        received: 0,
                        kept: 0,
                        first: vec![],
                    },
                };
                WireNativeStep {
                    index: u64::try_from(index).unwrap(),
                    id: id.clone(),
                    expressions: vec![],
                    outcome: WireNativeOutcome::Valid {
                        schema: schema.clone(),
                        changes: if failed && index == 0 {
                            vec![dageist_engine_contract::wire::WireColumnChange::Replaced {
                                name: "timestamp".to_owned(),
                            }]
                        } else {
                            vec![]
                        },
                    },
                    rows,
                }
            })
            .collect();
        (
            WireDocumentExecution::Report {
                source: schema,
                steps,
                output: Some(output),
            },
            output,
        )
    } else {
        let handle = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::WorkingRows);
        let (rows, refusal, followup) = match case {
            WorkingDocumentFixture::PreviewPrefix => (
                Some(WireWorkingRows {
                    handle,
                    estimated_bytes: 512,
                }),
                None,
                handle,
            ),
            WorkingDocumentFixture::PreviewRefusal => (
                None,
                Some(
                    WireStepRefusal::from_model(&working_document_refusal(steps[0].clone()))
                        .unwrap(),
                ),
                source,
            ),
            _ => (None, None, source),
        };
        (WireDocumentExecution::Preview { rows, refusal }, followup)
    }
}
