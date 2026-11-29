//! The synchronous engine interface for pure editor questions.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::EngineError;
use crate::document::{DocumentDtype, Dtype, LiteralValue, Scalar};

use super::{
    DateReadError, DurationError, DurationUse, LiteralError, MomentDtype, PatternError, RangeCount,
    RangeError, RangeRequest, check_duration, check_pattern, literal_dtype, pattern_groups,
    range_count, read_date, typed_literal,
};

/// The identity, deadline and cancellation state shared by the questions of one request.
#[derive(Debug)]
pub struct RequestContext {
    id: u64,
    deadline: Option<Instant>,
    cancelled: AtomicBool,
}

impl RequestContext {
    /// Starts a request with the caller's deadline on the local monotonic clock, if any.
    #[must_use]
    pub fn new(deadline: Option<Instant>) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            deadline,
            cancelled: AtomicBool::new(false),
        }
    }

    /// Starts a local request with no deadline.
    #[must_use]
    pub fn local() -> Self {
        Self::new(None)
    }

    /// The process-local request identity.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// The deadline on the local monotonic clock, if supplied.
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Cancels this request and all questions using it.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Whether this request was explicitly cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Checks whether the request may continue.
    ///
    /// # Errors
    ///
    /// When the request was cancelled or its deadline has arrived. Explicit cancellation takes
    /// precedence when both are observed.
    pub fn check(&self) -> Result<(), EngineError> {
        if self.is_cancelled() {
            return Err(EngineError::cancelled("engine request"));
        }
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Err(EngineError::deadline_exceeded("engine request"));
        }
        Ok(())
    }
}

/// The engine and request borrowed by an editor operation.
#[derive(Clone, Copy)]
pub struct QuestionContext<'a> {
    /// The engine answering the operation's questions.
    pub engine: &'a dyn PolarsQuestions,
    /// The request shared by those questions.
    pub request: &'a RequestContext,
}

impl<'a> QuestionContext<'a> {
    /// Borrows one engine and request for an editor operation.
    #[must_use]
    pub const fn new(engine: &'a dyn PolarsQuestions, request: &'a RequestContext) -> Self {
        Self { engine, request }
    }
}

/// A domain rejection or an engine failure while answering a question.
#[derive(Debug)]
pub enum QueryError<E> {
    /// The engine answered the question with a domain rejection.
    Rejected(E),
    /// The engine could not complete the request.
    Engine(EngineError),
}

impl<E> From<EngineError> for QueryError<E> {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl<E: fmt::Display> fmt::Display for QueryError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected(error) => fmt::Display::fmt(error, formatter),
            Self::Engine(error) => fmt::Display::fmt(error, formatter),
        }
    }
}

impl<E: Error + 'static> Error for QueryError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Rejected(error) => Some(error),
            Self::Engine(error) => Some(error),
        }
    }
}

/// Pure questions whose answers depend only on the inputs and the engine build.
///
/// Each question distinguishes rejection of its input from failure to complete the request.
pub trait PolarsQuestions: Send + Sync {
    /// Asks for the dtype of an untyped literal in its own schema.
    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>>;

    /// Strictly casts the value as a typed literal.
    fn typed_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>>;

    /// Reads a date as canonical date text.
    fn read_date(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<String, QueryError<DateReadError>>;

    /// Checks the regular expression in the engine.
    fn check_pattern(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>>;

    /// Reads capture group names in schema order.
    fn pattern_groups(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>>;

    /// Checks a duration in the requested operation and against the given receiver.
    fn check_duration(
        &self,
        context: &RequestContext,
        text: &str,
        using: DurationUse,
        on: &MomentDtype,
    ) -> Result<(), QueryError<DurationError>>;

    /// Counts the values of a range where its inputs determine the count.
    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>>;
}

/// Answers questions using the pinned Polars library in the calling process.
///
/// The request is checked before and after synchronous work. A probe already in Polars finishes
/// on the calling thread, and its answer is discarded if the request was interrupted.
#[derive(Debug, Clone, Copy, Default)]
pub struct InProcessQuestions;

impl PolarsQuestions for InProcessQuestions {
    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        probe(context, || literal_dtype(value))
    }

    fn typed_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        probe(context, || typed_literal(value, dtype))
    }

    fn read_date(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<String, QueryError<DateReadError>> {
        probe(context, || read_date(text))
    }

    fn check_pattern(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        probe(context, || check_pattern(text))
    }

    fn pattern_groups(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        probe(context, || pattern_groups(text))
    }

    fn check_duration(
        &self,
        context: &RequestContext,
        text: &str,
        using: DurationUse,
        on: &MomentDtype,
    ) -> Result<(), QueryError<DurationError>> {
        probe(context, || check_duration(text, using, on))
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

    #[test]
    fn in_process_questions_are_object_safe_and_keep_domain_rejections() {
        let questions: &dyn PolarsQuestions = &InProcessQuestions;
        let context = RequestContext::local();
        let date = questions.read_date(&context, "10/03/2026").expect("a date");
        assert_eq!(date, "2026-03-10");
        let text = "not a date";
        let error = questions.read_date(&context, text).expect_err("a refusal");
        let QueryError::Rejected(reason) = error else {
            panic!("a domain rejection");
        };
        assert_eq!(reason, read_date(text).expect_err("the same refusal"));
    }

    #[test]
    fn expiry_and_cancellation_are_distinct_and_skip_the_probe() {
        let deadline = Instant::now();
        let expired = RequestContext::new(Some(deadline));
        let local = RequestContext::local();
        assert_ne!(expired.id(), local.id());
        assert_eq!(expired.deadline(), Some(deadline));
        assert_eq!(local.deadline(), None);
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
        let context = RequestContext::local();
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
