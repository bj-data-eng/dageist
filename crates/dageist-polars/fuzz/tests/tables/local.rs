//! Runs the editor side of a native comparison with the in-process questions.

use std::sync::OnceLock;

use dageist_catalog::Entry;
use dageist_editor::allowed::{self, Chosen, OfferPlace, Verdict};
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QuestionContext;
use dageist_polars::InProcessEngine;

pub(super) fn offer(entry: &'static Entry, place: &OfferPlace, chosen: &Chosen<'_>) -> Verdict {
    static ENGINE: OnceLock<InProcessEngine> = OnceLock::new();
    let engine = ENGINE.get_or_init(InProcessEngine::new);
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    allowed::offer(entry, place, chosen, QuestionContext::new(engine, &request))
        .expect("the in-process engine answers the question")
}
