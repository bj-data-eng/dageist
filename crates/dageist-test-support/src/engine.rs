//! A fake engine for the tests of the step editor: it answers the editor's questions from a
//! script and holds frames that carry only a schema, so no test needs Polars.
//!
//! It offers only what those tests use, the questions and a frame's schema. It has no file to
//! scan and no rows to collect, so a test that needs either does not compile against it.

use std::sync::OnceLock;

use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::{
    ConnectedColumn, DocumentDtype, Dtype, EngineContext, Field, Frame, FrameSchemas, HandleOwner,
    LiteralValue, OperationResult, RequestContext, Scalar, Schema, TimeZonePolicy,
};

use crate::questions::{
    CastLiteralReply, DurationReply, FixtureQuestions, MatchingReply, RangeReply,
};

/// The engine that answers the editor's questions from a script.
pub struct FixtureEngine {
    owner: HandleOwner,
    questions: FixtureQuestions,
}

impl FixtureEngine {
    fn new() -> Self {
        Self {
            owner: HandleOwner::new(),
            questions: FixtureQuestions {
                basic_literals: true,
                ..FixtureQuestions::default()
            },
        }
    }

    pub fn with_duration(reply: DurationReply) -> Self {
        let mut engine = Self::new();
        engine.questions.duration = Some(reply);
        engine
    }

    /// An engine that fails on every duration question, as one that is cancelled does.
    #[must_use]
    pub fn with_failing_duration() -> Self {
        let mut engine = Self::new();
        engine.questions.duration_fails = true;
        engine
    }

    pub fn with_cast_literal(reply: CastLiteralReply) -> Self {
        let mut engine = Self::new();
        engine.questions.cast_literal = Some(reply);
        engine
    }

    /// An engine that resolves time zones under `policy`, as the host chose it.
    pub fn with_time_zone_policy(policy: TimeZonePolicy) -> Self {
        let mut engine = Self::new();
        engine.questions.time_zone_policy = policy;
        engine
    }

    pub fn with_range(reply: RangeReply) -> Self {
        let mut engine = Self::new();
        engine.questions.range = Some(reply);
        // Every interval string is accepted as a duration, so that the range is what is asked.
        engine.questions.duration = Some(|_, _, _| Ok(()));
        engine
    }

    /// An engine that answers which names a pattern matches by `reply`.
    #[must_use]
    pub fn with_matching(reply: MatchingReply) -> Self {
        Self::new().matching(reply)
    }

    /// This engine, which also answers which names a pattern matches by `reply`.
    #[must_use]
    pub fn matching(mut self, reply: MatchingReply) -> Self {
        self.questions.matching = Some(reply);
        self
    }

    /// An engine that fails on every cast of a literal, as one that is cancelled does.
    #[must_use]
    pub fn with_failing_cast_literal() -> Self {
        let mut engine = Self::new();
        engine.questions.cast_literal_fails = true;
        engine
    }

    /// This engine, which also answers a cast of a literal by `reply`.
    #[must_use]
    pub fn casting(mut self, reply: CastLiteralReply) -> Self {
        self.questions.cast_literal = Some(reply);
        self
    }

    /// An engine that fails on every question of the names a pattern matches.
    #[must_use]
    pub fn with_failing_matching() -> Self {
        let mut engine = Self::new();
        engine.questions.matching_fails = true;
        engine
    }

    /// This engine, which also accepts every string as a regular expression.
    #[must_use]
    pub fn accepting_patterns(mut self) -> Self {
        self.questions.pattern = Some(|_| Ok(()));
        self
    }

    /// The range questions the editor has asked this engine, in the order asked.
    #[must_use]
    pub fn range_requests(&self) -> Vec<RangeRequest> {
        self.questions.range_requests()
    }

    /// This engine and `request`, for the editor's questions and the schemas of frames.
    pub fn context<'a>(&'a self, request: &'a RequestContext) -> EngineContext<'a, Self> {
        EngineContext::new(self, request)
    }

    pub fn frame(&self, schema: Schema) -> Frame {
        Frame::with_payload(&self.owner, schema)
    }

    pub fn column(&self, dtype: Dtype) -> ConnectedColumn {
        ConnectedColumn::with_payload(&self.owner, (), dtype)
    }
}

pub fn fixture_engine() -> &'static FixtureEngine {
    static ENGINE: OnceLock<FixtureEngine> = OnceLock::new();
    ENGINE.get_or_init(FixtureEngine::new)
}

pub fn engine_context(request: &RequestContext) -> EngineContext<'_, FixtureEngine> {
    fixture_engine().context(request)
}

pub fn schema<const N: usize>(columns: [(&str, Dtype); N]) -> Schema {
    Schema::try_from_columns(
        columns
            .into_iter()
            .map(|(name, dtype)| Field::new(name, dtype))
            .collect(),
    )
    .expect("the schema fixture has unique column names")
}

impl LocalPolarsQuestions for FixtureEngine {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        self.questions.time_zone_policy()
    }

    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        self.questions.literal_dtype(context, value)
    }

    fn cast_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        self.questions.cast_literal(context, value, dtype)
    }

    fn parse_date(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<String, QueryError<DateParseError>> {
        self.questions.parse_date(context, string)
    }

    fn check_pattern(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.questions.check_pattern(context, string)
    }

    fn check_json_path(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.questions.check_json_path(context, string)
    }

    fn pattern_groups(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        self.questions.pattern_groups(context, string)
    }

    fn matching_names(
        &self,
        context: &RequestContext,
        string: &str,
        names: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        self.questions.matching_names(context, string, names)
    }

    fn check_duration(
        &self,
        context: &RequestContext,
        string: &str,
        using: DurationUse,
        on: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>> {
        self.questions.check_duration(context, string, using, on)
    }

    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        self.questions.range_count(context, request)
    }
}

impl FrameSchemas for FixtureEngine {
    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        request.check().map_err(QueryError::Engine)?;
        Ok(frame
            .payload::<Schema>(&self.owner)
            .expect("a frame from this fixture engine")
            .clone())
    }
}
