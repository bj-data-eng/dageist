//! The worker's serial native question lane.

use std::sync::mpsc::{Receiver, SyncSender};

use dageist_engine_contract::wire::{WireEngineError, WireQuery, WireQueryAnswer, WireResult};
use dageist_engine_contract::{EngineError, RequestContext, TimeZonePolicy};
use dageist_polars::{InProcessEngine, PolarsSession};

use super::{Event, Lifecycle, send_event};

pub(super) struct Job {
    pub(super) questions: Vec<WireQuery>,
    pub(super) context: RequestContext,
}

pub(super) fn run(
    jobs: Receiver<Job>,
    events: &SyncSender<Event>,
    lifecycle: &Lifecycle,
    policy: TimeZonePolicy,
) {
    let engine = InProcessEngine::new();
    let mut session = None;
    while let Ok(job) = jobs.recv() {
        let answers = if job.context.check().is_err() {
            Ok(deadline_answers(&job.questions))
        } else {
            if session.is_none() {
                session = Some(PolarsSession::start());
            }
            job.questions
                .into_iter()
                .map(|query| query.execute(&engine, &job.context, policy))
                .collect()
        };
        lifecycle.finish_native();
        if !send_event(events, lifecycle, Event::Answered(answers)) {
            return;
        }
    }
}

pub(super) fn deadline_answers(queries: &[WireQuery]) -> Vec<WireQueryAnswer> {
    let error = WireEngineError::from_model(&EngineError::deadline_exceeded("engine request"));
    queries
        .iter()
        .map(|query| match query {
            WireQuery::LiteralDtype { .. } => {
                WireQueryAnswer::LiteralDtype(WireResult::Engine(error.clone()))
            }
            WireQuery::TypedLiteral { .. } => {
                WireQueryAnswer::TypedLiteral(WireResult::Engine(error.clone()))
            }
            WireQuery::ReadDate { .. } => {
                WireQueryAnswer::ReadDate(WireResult::Engine(error.clone()))
            }
            WireQuery::CheckPattern { .. } => {
                WireQueryAnswer::CheckPattern(WireResult::Engine(error.clone()))
            }
            WireQuery::PatternGroups { .. } => {
                WireQueryAnswer::PatternGroups(WireResult::Engine(error.clone()))
            }
            WireQuery::CheckDuration { .. } => {
                WireQueryAnswer::CheckDuration(WireResult::Engine(error.clone()))
            }
            WireQuery::RangeCount(_) => {
                WireQueryAnswer::RangeCount(WireResult::Engine(error.clone()))
            }
        })
        .collect()
}
