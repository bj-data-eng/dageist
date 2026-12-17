//! Controlled peer observations for reuse of checked, worker-pure answers.

use std::fs;

use dageist_engine_contract::polars::{LocalPolarsQuestions, QueryError};
use dageist_engine_contract::wire::{BuildIdentity, Epoch};
use dageist_engine_contract::{
    DocumentExecution, DocumentGate, DocumentMode, EngineError, Inputs, RequestContext,
    StepDecision, StepId, TimeZonePolicy, WalkTurn,
};

use crate::scenarios::pure_cache::{
    Case, DISTINCT, REBUILT_ANSWER, REJECT_REASON, REJECTED, REPEATED, REPLACEMENT_BUILD, RETIRE,
};
use crate::scenarios::{BUILD, CALL_BUDGET, epoch_marker, wait_for_path};
use crate::support::{
    Fixture, context, parse_date, question_failure, question_rejection, ready,
    ready_after_retirement, scan_fixture, wait_for_worker_exit, worker_failure,
};

#[test]
fn repeated_answers_do_not_cross_the_wire() {
    let fixture = Fixture::new();
    let client = fixture.client(Case::Repeated.scenario(), TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    assert_eq!(parse_date(&client, REPEATED), REPEATED);
    assert_eq!(parse_date(&client, REPEATED), REPEATED);

    for _ in 0..2 {
        let rejection = question_rejection(client.parse_date(&context(CALL_BUDGET), REJECTED));
        assert_eq!(rejection.reason(), REJECT_REASON);
    }
    let cancelled = RequestContext::within(std::time::Duration::from_secs(60));
    cancelled.cancel();
    let error = question_failure(client.parse_date(&cancelled, REPEATED));
    assert!(error.is_cancelled());
    // A distinct question proves the peer is alive and orders the completed requests.
    assert_eq!(parse_date(&client, DISTINCT), DISTINCT);
    assert_eq!(ready(&client).epoch, epoch);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
    assert_eq!(fixture.launches().len(), 1);
    assert_wire_questions(&fixture, epoch, &[REPEATED, REJECTED, DISTINCT]);
}

#[test]
fn rebuilt_worker_asks_the_same_question_again() {
    check_replacement_build(
        Case::Rebuilt,
        REPLACEMENT_BUILD,
        REBUILT_ANSWER,
        &[REPEATED, DISTINCT],
    );
}

#[test]
fn a_new_epoch_of_the_same_build_reuses_the_answer() {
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
    assert_eq!(parse_date(&client, REPEATED), REPEATED);

    let error = question_failure(client.parse_date(&context(CALL_BUDGET), RETIRE));
    assert_eq!(worker_failure(&error).retired_epoch(), Some(first.epoch));
    wait_for_worker_exit(&fixture, first.epoch);

    let replacement = ready_after_retirement(&client);
    assert_ne!(replacement.epoch, first.epoch);
    assert_eq!(
        replacement.welcome.compatibility,
        first.welcome.compatibility
    );
    assert_eq!(replacement.welcome.build, build);
    assert_eq!(parse_date(&client, REPEATED), answer);
    assert_eq!(parse_date(&client, DISTINCT), DISTINCT);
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
        let unrelated = RequestContext::within(std::time::Duration::from_secs(60));
        assert!(matches!(
            turn.questions.engine.parse_date(&unrelated, REPEATED),
            Err(QueryError::Engine(error)) if error.is_invalid_request()
        ));
        if self.cancel {
            turn.questions.request.cancel();
            let failure = question_failure(
                turn.questions
                    .engine
                    .parse_date(turn.questions.request, REPEATED),
            );
            assert!(failure.is_cancelled());
            return Err(failure);
        }
        assert_eq!(
            turn.questions
                .engine
                .parse_date(turn.questions.request, REPEATED)
                .expect("the authorized borrowed turn can ask the warmed pure question"),
            REPEATED,
        );
        Ok(StepDecision::Stop)
    }
}

#[test]
fn nested_hit_still_requires_the_active_parent_turn() {
    check_turn(Case::ParentTurn);
}

#[test]
fn cancelled_parent_cannot_use_a_warm_answer() {
    check_turn(Case::CancelledTurn);
}

fn check_turn(case: Case) {
    let fixture = Fixture::new();
    let client = fixture.client(case.scenario(), TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    assert_eq!(parse_date(&client, REPEATED), REPEATED);
    let source = scan_fixture(&client);
    let request = context(CALL_BUDGET);
    let mut gate = CacheGate {
        visited: false,
        cancel: case == Case::CancelledTurn,
    };
    let result = client.execute_document(
        &request,
        &Inputs::new(),
        DocumentMode::SchemaResolution {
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
