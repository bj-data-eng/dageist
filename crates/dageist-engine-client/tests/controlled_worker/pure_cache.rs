//! Controlled peer observations for reuse of checked, worker-pure answers.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::num::NonZeroU64;
use std::path::Path;

use dageist_engine_contract::polars::{DateReadError, LocalPolarsQuestions, QueryError};
use dageist_engine_contract::wire::{
    BuildIdentity, ControlBody, Epoch, HandleKind, RequestId, WireControl, WireDateReadError,
    WireDecision, WireDocumentExecution, WireDocumentMode, WireDocumentTurn, WireHandle,
    WireOperation, WireQuery, WireQueryAnswer, WireReply, WireRequest, WireResult, WireSchema,
    WireStepId, WireWalkTurn,
};
use dageist_engine_contract::{
    DocumentExecution, DocumentGate, DocumentMode, EngineError, Inputs, RequestContext, Schema,
    StepDecision, StepId, TimeZonePolicy, WalkTurn,
};

use super::{
    BUILD, CALL_BUDGET, Fixture, context, epoch_marker, expect_plan_settle, question_failure,
    question_rejection, read_control, read_date, ready, ready_after_retirement, scan_fixture,
    send_control, wait_for_path, wait_for_worker_exit, worker_failure,
};

const REPEATED: &str = "2024-03-29";
const DISTINCT: &str = "2024-04-02";
const REJECTED: &str = "not a fixture date";
const REJECT_REASON: &str = "the fixture cannot read that date";
const RETIRE: &str = "retire the cache fixture";
const REBUILT_ANSWER: &str = "2024-03-30";

pub(super) const REPLACEMENT_BUILD: BuildIdentity = BuildIdentity::from_bytes([0x8a; 32]);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Repeated,
    Rebuilt,
    SameBuild,
    ParentTurn,
    CancelledTurn,
}

impl Case {
    const fn scenario(self) -> &'static str {
        match self {
            Self::Repeated => "pure-cache-repeat",
            Self::Rebuilt => "pure-cache-rebuilt",
            Self::SameBuild => "pure-cache-same-build",
            Self::ParentTurn => "frame-document-pure-cache-parent",
            Self::CancelledTurn => "frame-document-pure-cache-cancelled",
        }
    }

    pub(super) fn from_scenario(scenario: &str) -> Option<Self> {
        [
            Self::Repeated,
            Self::Rebuilt,
            Self::SameBuild,
            Self::ParentTurn,
            Self::CancelledTurn,
        ]
        .into_iter()
        .find(|case| case.scenario() == scenario)
    }
}

pub(super) fn repeated_answers_do_not_cross_the_wire() {
    let fixture = Fixture::new();
    let client = fixture.client(Case::Repeated.scenario(), TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    assert_eq!(read_date(&client, REPEATED), REPEATED);
    assert_eq!(read_date(&client, REPEATED), REPEATED);

    for _ in 0..2 {
        let rejection = question_rejection(client.read_date(&context(CALL_BUDGET), REJECTED));
        assert_eq!(rejection.reason(), REJECT_REASON);
    }
    let cancelled = RequestContext::local();
    cancelled.cancel();
    let error = question_failure(client.read_date(&cancelled, REPEATED));
    assert!(error.is_cancelled());
    // A distinct question proves the peer is alive and orders the completed requests.
    assert_eq!(read_date(&client, DISTINCT), DISTINCT);
    assert_eq!(ready(&client).epoch, epoch);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
    assert_eq!(fixture.launches().len(), 1);
    assert_wire_questions(&fixture, epoch, &[REPEATED, REJECTED, DISTINCT]);
}

pub(super) fn rebuilt_worker_asks_the_same_question_again() {
    check_replacement_build(
        Case::Rebuilt,
        REPLACEMENT_BUILD,
        REBUILT_ANSWER,
        &[REPEATED, DISTINCT],
    );
}

pub(super) fn a_new_epoch_of_the_same_build_reuses_the_answer() {
    check_replacement_build(Case::SameBuild, BUILD, REPEATED, &[DISTINCT]);
}

fn check_replacement_build(
    case: Case,
    build: BuildIdentity,
    answer: &str,
    replacement_questions: &[&str],
) {
    let fixture = Fixture::new();
    let client = fixture.client(case.scenario(), TimeZonePolicy::Validate);
    let first = ready(&client);
    assert_eq!(first.welcome.build, BUILD);
    assert_eq!(read_date(&client, REPEATED), REPEATED);

    let error = question_failure(client.read_date(&context(CALL_BUDGET), RETIRE));
    assert_eq!(worker_failure(&error).retired_epoch(), Some(first.epoch));
    wait_for_worker_exit(&fixture, first.epoch);

    let replacement = ready_after_retirement(&client);
    assert_ne!(replacement.epoch, first.epoch);
    assert_eq!(
        replacement.welcome.compatibility,
        first.welcome.compatibility
    );
    assert_eq!(replacement.welcome.build, build);
    assert_eq!(read_date(&client, REPEATED), answer);
    assert_eq!(read_date(&client, DISTINCT), DISTINCT);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, replacement.epoch);
    assert_eq!(fixture.launches().len(), 2);
    assert_wire_questions(&fixture, first.epoch, &[REPEATED, RETIRE]);
    assert_wire_questions(&fixture, replacement.epoch, replacement_questions);
}

#[derive(Default)]
struct CacheGate {
    visited: bool,
    cancel: bool,
}

impl<'doc> DocumentGate<'doc> for CacheGate {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert!(!std::mem::replace(&mut self.visited, true));
        assert_eq!((turn.index, turn.ordinal, turn.id.as_str()), (0, 0, "head"));
        // The same warmed key cannot be read through an unrelated request context.
        let unrelated = RequestContext::local();
        assert!(matches!(
            turn.questions.engine.read_date(&unrelated, REPEATED),
            Err(QueryError::Engine(error)) if error.is_invalid_request()
        ));
        if self.cancel {
            turn.questions.request.cancel();
            let failure = question_failure(
                turn.questions
                    .engine
                    .read_date(turn.questions.request, REPEATED),
            );
            assert!(failure.is_cancelled());
            return Err(failure);
        }
        assert_eq!(
            turn.questions
                .engine
                .read_date(turn.questions.request, REPEATED)
                .expect("the authorized borrowed turn can ask the warmed pure question"),
            REPEATED,
        );
        Ok(StepDecision::Stop)
    }
}

pub(super) fn nested_hit_still_requires_the_active_parent_turn() {
    check_turn(Case::ParentTurn);
}

pub(super) fn cancelled_parent_cannot_use_a_warm_answer() {
    check_turn(Case::CancelledTurn);
}

fn check_turn(case: Case) {
    let fixture = Fixture::new();
    let client = fixture.client(case.scenario(), TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    assert_eq!(read_date(&client, REPEATED), REPEATED);
    let source = scan_fixture(&client);
    let request = context(CALL_BUDGET);
    let mut gate = CacheGate {
        visited: false,
        cancel: case == Case::CancelledTurn,
    };
    let result = client.execute_document(
        &request,
        &Inputs::new(),
        DocumentMode::Plan {
            source: &source,
            stop: &|| false,
        },
        &[StepId::new("head").unwrap()],
        &mut gate,
    );
    assert!(gate.visited);
    if case == Case::CancelledTurn {
        let failure = question_failure(result);
        assert!(failure.is_cancelled());
        wait_for_worker_exit(&fixture, epoch);
        assert!(!epoch_marker(&fixture.0, "unexpected-warm-turn-wire", epoch).exists());
    } else {
        let report = result.unwrap().unwrap();
        assert!(
            matches!(report, DocumentExecution::Report { steps, output: None, .. } if steps.is_empty())
        );
        wait_for_path(&epoch_marker(&fixture.0, "pure-cache-settled", epoch));
        assert_eq!(ready(&client).epoch, epoch);
    }
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
    assert_eq!(fixture.launches().len(), 1);
    assert_wire_questions(&fixture, epoch, &[REPEATED]);
}

fn assert_wire_questions(fixture: &Fixture, epoch: Epoch, expected: &[&str]) {
    let transcript =
        fs::read_to_string(epoch_marker(&fixture.0, "pure-cache-wire", epoch)).unwrap();
    assert_eq!(transcript.lines().collect::<Vec<_>>(), expected);
}

fn record(root: &Path, epoch: Epoch, text: &str) {
    let mut trace = OpenOptions::new()
        .create(true)
        .append(true)
        .open(epoch_marker(root, "pure-cache-wire", epoch))
        .unwrap();
    writeln!(trace, "{text}").unwrap();
}

fn request(control: WireControl, epoch: Epoch) -> (RequestId, WireRequest) {
    assert_eq!(control.epoch(), epoch);
    let id = control.request_id().expect("an addressed fixture request");
    let ControlBody::Request(request) = control.into_body() else {
        panic!("expected a request at this fixture boundary");
    };
    assert!(request.remaining_ms > 0);
    (id, request)
}

fn date_text(operation: WireOperation) -> String {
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

fn answer_date(output: &mut impl Write, epoch: Epoch, id: RequestId, text: &str, rebuilt: bool) {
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

pub(super) fn serve(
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

fn serve_parent_turn(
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
