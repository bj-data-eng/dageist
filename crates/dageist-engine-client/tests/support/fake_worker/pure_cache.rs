//! The controlled worker's side of the pure-answer cache scenarios.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::num::NonZeroU64;
use std::path::Path;

use dageist_engine_contract::polars::DateReadError;
use dageist_engine_contract::wire::{
    ControlBody, Epoch, HandleKind, RequestId, WireControl, WireDateReadError, WireDecision,
    WireDocumentExecution, WireDocumentMode, WireDocumentTurn, WireHandle, WireOperation,
    WireQuery, WireQueryAnswer, WireReply, WireRequest, WireResult, WireSchema, WireStepId,
    WireWalkTurn,
};
use dageist_engine_contract::{Schema, StepId};

use super::wire::{expect_plan_settle, read_control, send_control};
use crate::scenarios::epoch_marker;
use crate::scenarios::pure_cache::{
    Case, DISTINCT, REBUILT_ANSWER, REJECT_REASON, REJECTED, REPEATED, RETIRE,
};

pub(crate) fn record(root: &Path, epoch: Epoch, text: &str) {
    let mut trace = OpenOptions::new()
        .create(true)
        .append(true)
        .open(epoch_marker(root, "pure-cache-wire", epoch))
        .unwrap();
    writeln!(trace, "{text}").unwrap();
}

pub(crate) fn request(control: WireControl, epoch: Epoch) -> (RequestId, WireRequest) {
    assert_eq!(control.epoch(), epoch);
    let id = control.request_id().expect("an addressed fixture request");
    let ControlBody::Request(request) = control.into_body() else {
        panic!("expected a request at this fixture boundary");
    };
    assert!(request.remaining_ms > 0);
    (id, request)
}

pub(crate) fn date_text(operation: WireOperation) -> String {
    let WireOperation::AskBatch(queries) = operation else {
        panic!("expected a pure question");
    };
    let [WireQuery::ReadDate { text }]: [WireQuery; 1] =
        queries.try_into().expect("exactly one date question")
    else {
        panic!("expected ReadDate");
    };
    text
}

pub(crate) fn answer_date(
    output: &mut impl Write,
    epoch: Epoch,
    id: RequestId,
    text: &str,
    rebuilt: bool,
) {
    let result = match text {
        REPEATED if rebuilt => WireResult::Value(REBUILT_ANSWER.to_owned()),
        REPEATED | DISTINCT => WireResult::Value(text.to_owned()),
        REJECTED => WireResult::Rejected(WireDateReadError::from_model(&DateReadError::new(
            REJECT_REASON.to_owned(),
        ))),
        other => panic!("unexpected fixture question {other:?}"),
    };
    send_control(
        output,
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(result)])),
    );
}

pub(crate) fn serve(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    case: Case,
    first: bool,
) {
    if matches!(case, Case::ParentTurn | Case::CancelledTurn) {
        serve_parent_turn(input, output, root, epoch, case == Case::CancelledTurn);
        return;
    }
    while let Some(open) = read_control(input) {
        let (id, question) = request(open, epoch);
        assert!(question.parent_document.is_none());
        let text = date_text(question.operation);
        record(root, epoch, &text);
        if text == RETIRE {
            assert!(matches!(case, Case::Rebuilt | Case::SameBuild) && first);
            return;
        }
        answer_date(output, epoch, id, &text, case == Case::Rebuilt && !first);
    }
}

pub(crate) fn serve_parent_turn(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    cancelled: bool,
) {
    let (id, question) = request(read_control(input).unwrap(), epoch);
    assert!(question.parent_document.is_none());
    assert_eq!(date_text(question.operation), REPEATED);
    record(root, epoch, REPEATED);
    answer_date(output, epoch, id, REPEATED, false);

    let (id, scan) = request(read_control(input).unwrap(), epoch);
    assert!(scan.parent_document.is_none());
    assert!(matches!(scan.operation, WireOperation::Scan { .. }));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );

    let (id, parent) = request(read_control(input).unwrap(), epoch);
    assert!(parent.parent_document.is_none());
    let WireOperation::Document(document) = parent.operation else {
        panic!("expected the Plan parent");
    };
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(document.mode, WireDocumentMode::Plan { source });
    assert_eq!(document.steps.as_slice(), std::slice::from_ref(&step));
    assert!(document.inputs.0.is_empty());
    let schema = WireSchema::from_model(&Schema::try_from_fields(vec![]).unwrap()).unwrap();
    send_control(
        output,
        epoch,
        Some(id),
        ControlBody::Walk(WireWalkTurn {
            id: step,
            index: 0,
            ordinal: 0,
            schema: schema.clone(),
        }),
    );

    if cancelled {
        if read_control(input).is_some() {
            fs::write(epoch_marker(root, "unexpected-warm-turn-wire", epoch), []).unwrap();
        }
        return;
    }

    let mut next = read_control(input).unwrap();
    // Accept the uncached baseline child so RED is the final wire-count assertion.
    if matches!(next.body(), ControlBody::Request(_)) {
        let (child_id, question) = request(next, epoch);
        assert_ne!(child_id, id);
        assert_eq!(
            question.parent_document,
            Some(WireDocumentTurn {
                request: id,
                ordinal: 0
            })
        );
        assert_eq!(date_text(question.operation), REPEATED);
        record(root, epoch, REPEATED);
        answer_date(output, epoch, child_id, REPEATED, false);
        next = read_control(input).unwrap();
    }
    assert_eq!((next.epoch(), next.request_id()), (epoch, Some(id)));
    let ControlBody::Decide(decide) = next.into_body() else {
        panic!("the addressed Plan has its Decide after the borrowed question");
    };
    assert_eq!(decide.ordinal, 0);
    assert_eq!(decide.decision, WireDecision::Stop {});
    let report = WireDocumentExecution::Report {
        source: schema,
        steps: vec![],
        output: None,
    };
    send_control(
        output,
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(report)))),
    );
    expect_plan_settle(input, epoch, id);
    fs::write(epoch_marker(root, "pure-cache-settled", epoch), []).unwrap();
    assert!(read_control(input).is_none());
}
