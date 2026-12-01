//! Typed deadline answers for the pure questions of a batch.

use dageist_engine_contract::EngineError;
use dageist_engine_contract::wire::{WireEngineError, WireQuery, WireQueryAnswer, WireResult};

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
