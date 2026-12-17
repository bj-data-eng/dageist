//! In-process answer helpers for the measured behavior tests.

use std::sync::OnceLock;

use dageist_catalog::Entry;
use dageist_catalog::allowed::Representative;
use dageist_editor::allowed::{
    self, Candidate, Chosen, Fit, InsertionPoint, Literal, LiteralTarget, Read, Slot, Unread,
    Verdict,
};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{EngineError, RequestContext};
use dageist_polars::InProcessEngine;

pub(super) fn fixture_engine() -> &'static InProcessEngine {
    static ENGINE: OnceLock<InProcessEngine> = OnceLock::new();
    ENGINE.get_or_init(InProcessEngine::new)
}

fn ask<T>(question: impl FnOnce(QuestionContext<'_>) -> Result<T, EngineError>) -> T {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    question(QuestionContext::new(fixture_engine(), &request))
        .expect("the in-process engine answers the question")
}

pub(super) fn literal_class(literal: &Literal) -> Option<Representative> {
    ask(|questions| literal.class(questions))
}

pub(super) fn offer(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
) -> Verdict {
    ask(|questions| allowed::offer(entry, insertion_point, chosen, questions))
}

pub(super) fn fit(candidate: &Candidate, slot: &Slot<'_>) -> Option<Fit> {
    ask(|questions| allowed::fit(candidate, slot, questions))
}

pub(super) fn read_literal(text: &str, target: LiteralTarget) -> Vec<Result<Read, Unread>> {
    ask(|questions| allowed::read_literal(text, target, questions))
}
