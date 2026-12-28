//! Scripted question answers for editor tests that do not run native Polars.

use std::sync::Mutex;

use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::{
    DocumentDtype, Dtype, EngineError, LiteralValue, RequestContext, Scalar, ScalarValue,
    TimeZonePolicy,
};

pub type DurationReply = fn(&str, DurationUse, &TemporalDtype) -> Result<(), DurationError>;
pub type CastLiteralReply = fn(&LiteralValue, &DocumentDtype) -> Result<Scalar, LiteralError>;
pub type RangeReply = fn(&RangeRequest) -> Result<RangeCount, RangeError>;
pub type PatternReply = fn(&str) -> Result<(), PatternError>;
pub type MatchingReply = fn(&str, &[String]) -> Result<Vec<String>, PatternError>;

/// Answers the editor's questions from a script, and keeps the range questions it is asked.
#[derive(Default)]
pub struct FixtureQuestions {
    pub basic_literals: bool,
    pub duration: Option<DurationReply>,
    /// Whether the engine fails on a duration question, in place of answering it.
    pub duration_fails: bool,
    pub cast_literal: Option<CastLiteralReply>,
    /// Whether the engine fails on a cast of a literal, in place of answering it.
    pub cast_literal_fails: bool,
    pub range: Option<RangeReply>,
    /// Whether a string is a regular expression, for a test that asks the question.
    pub pattern: Option<PatternReply>,
    /// The names among some that a pattern matches, for a test that asks the question.
    pub matching: Option<MatchingReply>,
    /// Whether the engine fails on a question of the names a pattern matches, in place of
    /// answering it.
    pub matching_fails: bool,
    /// The policy these questions resolve time zones under; validation unless a test chooses.
    pub time_zone_policy: TimeZonePolicy,
    /// Every range question asked so far, in the order asked, each exactly as the editor sent it.
    pub ranges_asked: Mutex<Vec<RangeRequest>>,
}

impl FixtureQuestions {
    /// The range questions asked so far, in the order asked.
    ///
    /// # Panics
    ///
    /// When a thread panicked while it recorded a question.
    #[must_use]
    pub fn range_requests(&self) -> Vec<RangeRequest> {
        self.ranges_asked
            .lock()
            .expect("no thread panicked while recording a question")
            .clone()
    }
}

impl LocalPolarsQuestions for FixtureQuestions {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        self.time_zone_policy
    }

    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        context.check().map_err(QueryError::Engine)?;
        assert!(
            self.basic_literals,
            "unexpected literal question: {value:?}"
        );
        let dtype = match value {
            LiteralValue::Integer(value) if i32::try_from(*value).is_ok() => Dtype::Int32,
            LiteralValue::Float(_) => Dtype::Float64,
            LiteralValue::String(_) => Dtype::String,
            LiteralValue::Boolean(_) => Dtype::Boolean,
            LiteralValue::Null => Dtype::Null,
            LiteralValue::Integer(_) => panic!("no reply specified for literal {value:?}"),
        };
        Ok(Some(dtype))
    }

    fn cast_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        context.check().map_err(QueryError::Engine)?;
        if self.cast_literal_fails {
            return Err(QueryError::Engine(EngineError::cancelled(
                "cast-literal question",
            )));
        }
        if let Some(reply) = self.cast_literal {
            return reply(value, dtype).map_err(QueryError::Rejected);
        }
        assert!(
            self.basic_literals,
            "unexpected cast literal: {value:?} as {dtype:?}"
        );
        let value = match (value, dtype.as_dtype()) {
            (LiteralValue::Integer(value @ (1 | 2)), Dtype::Int64)
            | (LiteralValue::Integer(value @ 1), Dtype::Int32) => {
                ScalarValue::Integer(i128::from(*value))
            }
            (
                LiteralValue::Null,
                Dtype::UInt8 | Dtype::UInt32 | Dtype::Float32 | Dtype::Float64,
            ) => ScalarValue::Null,
            _ => panic!("no cast literal reply specified for {value:?} as {dtype:?}"),
        };
        Ok(Scalar::new(dtype.as_dtype().clone(), value).expect("a valid scripted literal"))
    }

    fn parse_date(
        &self,
        _: &RequestContext,
        string: &str,
    ) -> Result<String, QueryError<DateParseError>> {
        panic!("unexpected date question: {string:?}")
    }

    fn check_pattern(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<(), QueryError<PatternError>> {
        context.check().map_err(QueryError::Engine)?;
        match self.pattern {
            Some(reply) => reply(string).map_err(QueryError::Rejected),
            None => panic!("unexpected pattern question: {string:?}"),
        }
    }

    fn check_json_path(
        &self,
        _: &RequestContext,
        string: &str,
    ) -> Result<(), QueryError<PatternError>> {
        panic!("unexpected json-path question: {string:?}")
    }

    fn pattern_groups(
        &self,
        _: &RequestContext,
        string: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        panic!("unexpected pattern-groups question: {string:?}")
    }

    fn matching_names(
        &self,
        context: &RequestContext,
        string: &str,
        names: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        context.check().map_err(QueryError::Engine)?;
        if self.matching_fails {
            return Err(QueryError::Engine(EngineError::cancelled(
                "matching-names question",
            )));
        }
        match self.matching {
            Some(reply) => reply(string, names).map_err(QueryError::Rejected),
            None => panic!("unexpected matching-names question: {string:?}"),
        }
    }

    fn check_duration(
        &self,
        context: &RequestContext,
        string: &str,
        using: DurationUse,
        on: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>> {
        context.check().map_err(QueryError::Engine)?;
        if self.duration_fails {
            return Err(QueryError::Engine(EngineError::cancelled(
                "duration question",
            )));
        }
        let reply = self.duration.expect("unexpected duration question");
        reply(string, using, on).map_err(QueryError::Rejected)
    }

    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        context.check().map_err(QueryError::Engine)?;
        self.ranges_asked
            .lock()
            .expect("no thread panicked while recording a question")
            .push(request.clone());
        match self.range {
            Some(reply) => reply(request).map_err(QueryError::Rejected),
            None => panic!("unexpected range question: {request:?}"),
        }
    }
}
