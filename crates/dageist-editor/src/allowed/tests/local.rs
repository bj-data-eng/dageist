//! In-process answer helpers for the measured behavior tests.

use std::sync::OnceLock;

use crate::allowed::{
    self, Candidate, Chosen, DefaultArgument, Fit, Literal, Offer, Place, Read, Slot, Typed,
    Unread, Verdict,
};
use dageist_catalog::Entry;
use dageist_catalog::allowed::Representative;
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{EngineError, RequestContext};
use dageist_polars::InProcessEngine;

pub(super) fn fixture_engine() -> &'static InProcessEngine {
    static ENGINE: OnceLock<InProcessEngine> = OnceLock::new();
    ENGINE.get_or_init(InProcessEngine::new)
}

fn ask<T>(question: impl FnOnce(QuestionContext<'_>) -> Result<T, EngineError>) -> T {
    let request = RequestContext::local();
    question(QuestionContext::new(fixture_engine(), &request))
        .expect("the in-process engine answers the question")
}

pub(super) fn literal_class(literal: &Literal) -> Option<Representative> {
    ask(|questions| literal.class(questions))
}

pub(super) fn offer(entry: &'static Entry, place: &Place, chosen: &Chosen<'_>) -> Verdict {
    ask(|questions| allowed::offer(entry, place, chosen, questions))
}

pub(super) fn offers(place: &Place) -> Vec<Offer> {
    ask(|questions| allowed::offers(place, questions))
}

pub(super) fn fit(candidate: &Candidate, slot: &Slot<'_>) -> Option<Fit> {
    ask(|questions| allowed::fit(candidate, slot, questions))
}

pub(super) fn default_argument(entry: &'static Entry, place: &Place) -> Option<DefaultArgument> {
    ask(|questions| allowed::default_argument(entry, place, questions))
}

pub(super) fn read_typed(text: &str, typed: Typed) -> Vec<Result<Read, Unread>> {
    ask(|questions| allowed::read_typed(text, typed, questions))
}
