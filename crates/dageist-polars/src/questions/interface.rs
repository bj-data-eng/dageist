//! The in-process implementation of the pure editor questions.

use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::{
    DocumentDtype, Dtype, FrameCacheGeneration, HandleOwner, LiteralValue, RequestContext, Scalar,
    TimeZonePolicy, time_zone_policy,
};

use super::{
    cast_literal, check_duration, check_json_path, check_pattern, literal_dtype, matching_names,
    parse_date, pattern_groups, range_count,
};

/// Answers questions using the pinned Polars library in the calling process.
///
/// The request is checked before and after synchronous work. A probe already in Polars finishes
/// on the calling thread, and its answer is discarded if the request was interrupted.
#[derive(Debug, Clone)]
pub struct InProcessEngine {
    owner: HandleOwner,
    generation: FrameCacheGeneration,
}

impl Default for InProcessEngine {
    fn default() -> Self {
        let owner = HandleOwner::new();
        let generation = FrameCacheGeneration::with_payload(&owner, ());
        Self { owner, generation }
    }
}

impl InProcessEngine {
    /// Creates an engine with its own logical handle owner.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) const fn handle_owner(&self) -> &HandleOwner {
        &self.owner
    }

    pub(crate) const fn cache_generation(&self) -> &FrameCacheGeneration {
        &self.generation
    }
}

impl LocalPolarsQuestions for InProcessEngine {
    /// Polars runs in the calling process and reads its own time zone parse-error bypass from
    /// that process's environment, so this engine resolves time zones under the policy the
    /// environment asks for. A host that chooses the policy runs the engine in a worker it
    /// launches under that policy instead.
    fn time_zone_policy(&self) -> TimeZonePolicy {
        time_zone_policy()
    }

    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        probe(context, || literal_dtype(value))
    }

    fn cast_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        probe(context, || cast_literal(value, dtype))
    }

    fn parse_date(
        &self,
        context: &RequestContext,
        date: &str,
    ) -> Result<String, QueryError<DateParseError>> {
        probe(context, || parse_date(date))
    }

    fn check_pattern(
        &self,
        context: &RequestContext,
        pattern: &str,
    ) -> Result<(), QueryError<PatternError>> {
        probe(context, || check_pattern(pattern))
    }

    fn check_json_path(
        &self,
        context: &RequestContext,
        json_path: &str,
    ) -> Result<(), QueryError<PatternError>> {
        probe(context, || check_json_path(json_path))
    }

    fn pattern_groups(
        &self,
        context: &RequestContext,
        pattern: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        probe(context, || pattern_groups(pattern))
    }

    fn matching_names(
        &self,
        context: &RequestContext,
        pattern: &str,
        names: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        probe(context, || matching_names(pattern, names))
    }

    fn check_duration(
        &self,
        context: &RequestContext,
        duration: &str,
        using: DurationUse,
        on: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>> {
        probe(context, || check_duration(duration, using, on))
    }

    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        probe(context, || range_count(request))
    }
}

fn probe<T, E>(
    context: &RequestContext,
    ask: impl FnOnce() -> Result<T, E>,
) -> Result<T, QueryError<E>> {
    context.check()?;
    let answer = ask();
    context.check()?;
    answer.map_err(QueryError::Rejected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::polars::PolarsQuestions;
    use std::time::Instant;

    #[test]
    fn cloned_engines_share_handle_ownership_and_defaults_are_distinct() {
        use dageist_engine_contract::{Frame, HandleError};

        let engine = InProcessEngine::new();
        let clone = engine.clone();
        let other = InProcessEngine::default();
        let frame = Frame::with_payload(engine.handle_owner(), 19_u8);
        assert_eq!(frame.payload::<u8>(clone.handle_owner()), Ok(&19));
        assert_eq!(
            frame.payload::<u8>(other.handle_owner()),
            Err(HandleError::ForeignOwner),
        );
    }

    #[test]
    fn in_process_questions_are_object_safe_and_keep_domain_rejections() {
        let questions: &dyn PolarsQuestions = &InProcessEngine::new();
        let context = RequestContext::within(std::time::Duration::from_secs(60));
        let date = questions
            .parse_date(&context, "10/03/2026")
            .expect("a date");
        assert_eq!(date, "2026-03-10");
        let date = "not a date";
        let error = questions.parse_date(&context, date).expect_err("a refusal");
        let QueryError::Rejected(reason) = error else {
            panic!("a domain rejection");
        };
        assert_eq!(reason, parse_date(date).expect_err("the same refusal"));
    }

    #[test]
    fn expiry_and_cancellation_are_distinct_and_skip_the_probe() {
        let deadline = Instant::now();
        let expired = RequestContext::new(deadline);
        let local = RequestContext::within(std::time::Duration::from_secs(60));
        assert_eq!(expired.deadline(), deadline);
        assert!(local.deadline() > deadline);
        let ask = || -> Result<(), ()> { panic!("an interrupted request ran") };
        assert!(matches!(
            probe(&expired, ask),
            Err(QueryError::Engine(error))
                if error.is_deadline_exceeded() && !error.is_cancelled()
        ));
        expired.cancel();
        assert!(matches!(
            probe(&expired, ask),
            Err(QueryError::Engine(error))
                if error.is_cancelled() && !error.is_deadline_exceeded()
        ));
        assert!(local.check().is_ok());
    }

    #[test]
    fn a_cancelled_request_discards_even_a_completed_domain_answer() {
        let context = RequestContext::within(std::time::Duration::from_secs(60));
        let result = probe(&context, || {
            context.cancel();
            Err::<(), _>("a domain rejection")
        });
        assert!(matches!(
            result,
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
    }
}
