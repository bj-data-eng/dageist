//! The synchronous contract for pure editor questions.
//!
//! The answer to a question depends on its input and the pinned backend. [`PolarsQuestions`] is the
//! object-safe form that the editor holds by reference, beside the neutral engine operations. One
//! method of [`LocalPolarsQuestions`] asks each question. A further method reports the time zone
//! policy. Every question takes a [`RequestContext`] with its deadline and its cancellation.
//!
//! [`PolarsEngine`] adds these questions to the neutral [`Engine`]. An engine on another dataframe
//! library implements the capabilities of [`Engine`] and owes nothing to Polars. Running a Polars
//! step document is the one capability that asks for the questions. The gate of the document
//! receives a `WalkTurn`, and the turn carries a [`QuestionContext`].
//!
//! A method returns `Result<T, QueryError<E>>`. [`QueryError::Rejected`] holds the reason of a
//! domain rejection in its original words, including the message of Polars where that message is
//! the only diagnostic. [`QueryError::Engine`] holds a failure of transport, deadline, cancellation
//! or epoch. A caller propagates an engine failure separately from an unknown dtype, an unknown
//! count and a refused edit.

use std::{error::Error, fmt};

use crate::{
    DocumentDtype, Dtype, Engine, EngineError, LiteralValue, RequestContext, Scalar, TimeZonePolicy,
};

use super::{
    DateParseError, DurationError, DurationUse, LiteralError, PatternError, RangeCount, RangeError,
    RangeRequest, TemporalDtype,
};

/// The engine and request borrowed by an editor operation.
#[derive(Clone, Copy)]
pub struct QuestionContext<'a> {
    /// The engine answering the operation's questions.
    pub engine: &'a dyn LocalPolarsQuestions,
    /// The request shared by those questions.
    pub request: &'a RequestContext,
}

impl<'a> QuestionContext<'a> {
    /// Borrows one engine and request for an editor operation.
    #[must_use]
    pub const fn new(engine: &'a dyn LocalPolarsQuestions, request: &'a RequestContext) -> Self {
        Self { engine, request }
    }

    /// The policy the engine resolves time zones under, which the editor resolves them under too.
    #[must_use]
    pub fn time_zone_policy(&self) -> TimeZonePolicy {
        self.engine.time_zone_policy()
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
pub trait LocalPolarsQuestions {
    /// The policy this engine resolves time zones under, as the host chose it when it started the
    /// engine. The editor reads it from the engine it asks, so that it and the engine agree on
    /// which names are time zones; nothing reads it from the process environment.
    fn time_zone_policy(&self) -> TimeZonePolicy;

    /// Asks for the dtype of a literal without an explicit dtype in its own schema.
    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>>;

    /// Strictly casts the value as a cast literal.
    fn cast_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>>;

    /// Parses a date as its canonical string.
    fn parse_date(
        &self,
        context: &RequestContext,
        date: &str,
    ) -> Result<String, QueryError<DateParseError>>;

    /// Checks the regular expression in the engine.
    fn check_pattern(
        &self,
        context: &RequestContext,
        pattern: &str,
    ) -> Result<(), QueryError<PatternError>>;

    /// Checks the JSONPath string in the engine, as `json_path_match` reads it.
    fn check_json_path(
        &self,
        context: &RequestContext,
        path: &str,
    ) -> Result<(), QueryError<PatternError>>;

    /// Reads capture group names in schema order.
    fn pattern_groups(
        &self,
        context: &RequestContext,
        pattern: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>>;

    /// Gives the names among `names` that the pattern matches, in their order: the columns that
    /// Polars' selection of the pattern takes of a table of those names.
    fn matching_names(
        &self,
        context: &RequestContext,
        pattern: &str,
        names: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>>;

    /// Checks a duration in the requested operation and against the given receiver.
    fn check_duration(
        &self,
        context: &RequestContext,
        duration: &str,
        using: DurationUse,
        on: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>>;

    /// Counts the values of a range where its inputs determine the count.
    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>>;
}

/// Pure questions served by an engine that can be shared across threads.
pub trait PolarsQuestions: LocalPolarsQuestions + Send + Sync {}

impl<T: LocalPolarsQuestions + Send + Sync + ?Sized> PolarsQuestions for T {}

/// An engine that offers every neutral capability and also answers the Polars questions.
///
/// The questions sit on top of [`Engine`](crate::Engine) so that an engine built on another
/// dataframe library implements the neutral capabilities and owes nothing to Polars, except for
/// running Polars step documents, which hand their gate the questions.
pub trait PolarsEngine: Engine + PolarsQuestions {}

impl<T: Engine + PolarsQuestions + ?Sized> PolarsEngine for T {}
