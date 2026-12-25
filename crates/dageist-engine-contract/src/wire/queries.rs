//! Pure query messages and lossless range arguments.

use serde::{Deserialize, Serialize};

use crate::polars::{
    DateParts, DurationUse, PolarsQuestions, RangeAmbiguity, RangeBound, RangeClosed, RangeCount,
    RangeRequest, TemporalConstant, TemporalDtype, TemporalRange, TimeParts,
};
use crate::{RequestContext, TimeZonePolicy};

use super::control::encode_control_payload;
use super::model::{Postorder, check_depth, required_option};
use super::numbers::decode_decimal;
use super::{
    ControlError, ModelError, WireDateParseError, WireDocumentDtype, WireDtype, WireDurationError,
    WireEngineError, WireLiteralError, WireLiteralValue, WirePatternError, WireRangeError,
    WireResult, WireScalar, WireTimeUnit,
};

/// One pure question.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireQuery {
    /// Resolves the dtype of a literal without an explicit dtype.
    LiteralDtype {
        /// The authored literal.
        value: WireLiteralValue,
    },
    /// Casts an authored literal strictly to a document dtype.
    CastLiteral {
        /// The authored literal.
        value: WireLiteralValue,
        /// The requested authored dtype.
        dtype: WireDocumentDtype,
    },
    /// Parses a date into its canonical display string.
    ParseDate {
        /// The authored date.
        date: String,
    },
    /// Checks whether a regular expression is accepted.
    CheckPattern {
        /// The authored pattern.
        pattern: String,
    },
    /// Checks whether a JSONPath string is parsed by the engine.
    CheckJsonPath {
        /// The authored path.
        path: String,
    },
    /// Reads capture group names in schema order.
    PatternGroups {
        /// The authored pattern.
        pattern: String,
    },
    /// Gives the names among some that a pattern matches.
    MatchingNames {
        /// The authored pattern.
        pattern: String,
        /// The names, in order.
        names: Vec<String>,
    },
    /// Checks the duration as used by an operation and receiver.
    CheckDuration {
        /// The authored duration.
        duration: String,
        /// The use of the duration.
        using: WireDurationUse,
        /// The receiver at the call site.
        on: WireTemporalDtype,
    },
    /// Counts a range where its input determines the count.
    RangeCount(WireRangeRequest),
}

/// One pure answer, with its query type and typed rejection intact.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireQueryAnswer {
    /// The resolved dtype of the literal without an explicit dtype, when known.
    LiteralDtype(WireResult<Option<WireDtype>, WireLiteralError>),
    /// The checked cast value.
    CastLiteral(WireResult<WireScalar, WireLiteralError>),
    /// Canonical date string.
    ParseDate(WireResult<String, WireDateParseError>),
    /// The regular-expression validation.
    CheckPattern(WireResult<(), WirePatternError>),
    /// The JSONPath validation.
    CheckJsonPath(WireResult<(), WirePatternError>),
    /// The ordered capture group names.
    PatternGroups(WireResult<Vec<String>, WirePatternError>),
    /// The names the pattern matches, in order.
    MatchingNames(WireResult<Vec<String>, WirePatternError>),
    /// The contextual duration validation.
    CheckDuration(WireResult<(), WireDurationError>),
    /// The exact count, or unknown.
    RangeCount(WireResult<WireRangeCount, WireRangeError>),
}

impl WireQuery {
    /// Encodes the question as its canonical JSON, which names it exactly: two questions are the
    /// same question when their encodings are the same bytes.
    ///
    /// # Errors
    ///
    /// When the encoding exceeds `limit` bytes.
    pub fn encode(&self, limit: usize) -> Result<Vec<u8>, ControlError> {
        encode_control_payload(self, limit)
    }

    /// Validates the wire arguments and asks the matching engine question.
    ///
    /// # Errors
    ///
    /// Returns a model error if the wire arguments are invalid under the supplied timezone
    /// policy or the engine answer cannot be encoded. Domain refusals and operational failures
    /// remain in the typed answer.
    pub fn execute(
        self,
        questions: &dyn PolarsQuestions,
        context: &RequestContext,
        policy: TimeZonePolicy,
    ) -> Result<WireQueryAnswer, ModelError> {
        Ok(match self {
            Self::LiteralDtype { value } => WireQueryAnswer::LiteralDtype(WireResult::from_query(
                questions.literal_dtype(context, &value.into_model()?),
                |dtype| dtype.as_ref().map(WireDtype::from_model).transpose(),
                |error| Ok(WireLiteralError::from_model(&error)),
            )?),
            Self::CastLiteral { value, dtype } => {
                let value = value.into_model()?;
                let dtype = dtype.into_model(policy)?;
                WireQueryAnswer::CastLiteral(WireResult::from_query(
                    questions.cast_literal(context, &value, &dtype),
                    |scalar| WireScalar::from_model(&scalar),
                    |error| Ok(WireLiteralError::from_model(&error)),
                )?)
            }
            Self::ParseDate { date } => WireQueryAnswer::ParseDate(WireResult::from_query(
                questions.parse_date(context, &date),
                Ok,
                |error| Ok(WireDateParseError::from_model(&error)),
            )?),
            Self::CheckPattern { pattern } => WireQueryAnswer::CheckPattern(
                WireResult::from_query(questions.check_pattern(context, &pattern), Ok, |error| {
                    Ok(WirePatternError::from_model(&error))
                })?,
            ),
            Self::CheckJsonPath { path } => WireQueryAnswer::CheckJsonPath(WireResult::from_query(
                questions.check_json_path(context, &path),
                Ok,
                |error| Ok(WirePatternError::from_model(&error)),
            )?),
            Self::PatternGroups { pattern } => WireQueryAnswer::PatternGroups(
                WireResult::from_query(questions.pattern_groups(context, &pattern), Ok, |error| {
                    Ok(WirePatternError::from_model(&error))
                })?,
            ),
            Self::MatchingNames { pattern, names } => {
                WireQueryAnswer::MatchingNames(WireResult::from_query(
                    questions.matching_names(context, &pattern, &names),
                    Ok,
                    |error| Ok(WirePatternError::from_model(&error)),
                )?)
            }
            Self::CheckDuration {
                duration,
                using,
                on,
            } => WireQueryAnswer::CheckDuration(WireResult::from_query(
                questions.check_duration(context, &duration, using.into(), &on.into()),
                Ok,
                |error| Ok(WireDurationError::from_model(&error)),
            )?),
            Self::RangeCount(request) => WireQueryAnswer::RangeCount(WireResult::from_query(
                questions.range_count(context, &request.into_model()?),
                |count| Ok(count.into()),
                |error| WireRangeError::from_model(&error),
            )?),
        })
    }

    /// The matching operational failure for a question whose request has expired.
    #[must_use]
    pub fn deadline_answer(&self) -> WireQueryAnswer {
        self.failure_answer(WireEngineError::deadline())
    }

    /// The answer in the role of this question that says the engine failed it with `error`.
    #[must_use]
    pub fn failure_answer(&self, error: WireEngineError) -> WireQueryAnswer {
        match self {
            Self::LiteralDtype { .. } => WireQueryAnswer::LiteralDtype(WireResult::Engine(error)),
            Self::CastLiteral { .. } => WireQueryAnswer::CastLiteral(WireResult::Engine(error)),
            Self::ParseDate { .. } => WireQueryAnswer::ParseDate(WireResult::Engine(error)),
            Self::CheckPattern { .. } => WireQueryAnswer::CheckPattern(WireResult::Engine(error)),
            Self::CheckJsonPath { .. } => WireQueryAnswer::CheckJsonPath(WireResult::Engine(error)),
            Self::PatternGroups { .. } => WireQueryAnswer::PatternGroups(WireResult::Engine(error)),
            Self::MatchingNames { .. } => WireQueryAnswer::MatchingNames(WireResult::Engine(error)),
            Self::CheckDuration { .. } => WireQueryAnswer::CheckDuration(WireResult::Engine(error)),
            Self::RangeCount(_) => WireQueryAnswer::RangeCount(WireResult::Engine(error)),
        }
    }
}

impl WireQueryAnswer {
    /// Encodes the answer as JSON, for an answer kept beside the encoding of its question.
    ///
    /// # Errors
    ///
    /// When the encoding exceeds `limit` bytes.
    pub fn encode(&self, limit: usize) -> Result<Vec<u8>, ControlError> {
        encode_control_payload(self, limit)
    }

    /// Reads an answer from bytes that [`WireQueryAnswer::encode`] wrote.
    ///
    /// # Errors
    ///
    /// When the bytes exceed `limit`, are not an answer, or name an error that only the client
    /// concludes.
    pub fn decode(bytes: &[u8], limit: usize) -> Result<Self, ControlError> {
        if bytes.len() > limit {
            return Err(ControlError::PayloadLimit {
                limit,
                attempted: bytes.len(),
            });
        }
        serde_json::from_slice(bytes).map_err(ControlError::Json)
    }

    /// Checks that this answer is of the question's type.
    ///
    /// # Errors
    ///
    /// When the question and answer tags differ.
    pub fn validate_for(&self, question: &WireQuery) -> Result<(), ModelError> {
        match (question, self) {
            (WireQuery::LiteralDtype { .. }, Self::LiteralDtype(_))
            | (WireQuery::CastLiteral { .. }, Self::CastLiteral(_))
            | (WireQuery::ParseDate { .. }, Self::ParseDate(_))
            | (WireQuery::CheckPattern { .. }, Self::CheckPattern(_))
            | (WireQuery::CheckJsonPath { .. }, Self::CheckJsonPath(_))
            | (WireQuery::PatternGroups { .. }, Self::PatternGroups(_))
            | (WireQuery::MatchingNames { .. }, Self::MatchingNames(_))
            | (WireQuery::CheckDuration { .. }, Self::CheckDuration(_))
            | (WireQuery::RangeCount(_), Self::RangeCount(_)) => Ok(()),
            _ => Err(ModelError::shape(
                "question answer",
                "the requested question",
            )),
        }
    }
}

/// The operation using a temporal interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireDurationUse {
    /// The offset a `Date` or `Datetime` is shifted by.
    Offset,
    /// The periods a `Date` or `Datetime` is truncated to.
    Truncate,
    /// The periods a `Date` or `Datetime` is rounded to.
    Round,
    /// The length of the window of a rolling method over a time-based window.
    Window,
    /// The `half_life` of an exponentially weighted method by a key.
    HalfLife,
    /// The `tolerance` of an asof join.
    Tolerance,
    /// The `period` of a rolling grouping.
    RollingPeriod,
    /// The `offset` of a rolling grouping.
    RollingOffset,
    /// The `every` of a dynamic grouping.
    DynamicEvery {
        /// Whether `every` aligns the window starts.
        aligned: bool,
    },
    /// The `period` of a dynamic grouping.
    DynamicPeriod,
    /// The `offset` of a dynamic grouping.
    DynamicOffset,
}

impl From<DurationUse> for WireDurationUse {
    fn from(using: DurationUse) -> Self {
        match using {
            DurationUse::Offset => Self::Offset,
            DurationUse::Truncate => Self::Truncate,
            DurationUse::Round => Self::Round,
            DurationUse::Window => Self::Window,
            DurationUse::HalfLife => Self::HalfLife,
            DurationUse::Tolerance => Self::Tolerance,
            DurationUse::RollingPeriod => Self::RollingPeriod,
            DurationUse::RollingOffset => Self::RollingOffset,
            DurationUse::DynamicEvery { aligned } => Self::DynamicEvery { aligned },
            DurationUse::DynamicPeriod => Self::DynamicPeriod,
            DurationUse::DynamicOffset => Self::DynamicOffset,
        }
    }
}

impl From<WireDurationUse> for DurationUse {
    fn from(using: WireDurationUse) -> Self {
        match using {
            WireDurationUse::Offset => Self::Offset,
            WireDurationUse::Truncate => Self::Truncate,
            WireDurationUse::Round => Self::Round,
            WireDurationUse::Window => Self::Window,
            WireDurationUse::HalfLife => Self::HalfLife,
            WireDurationUse::Tolerance => Self::Tolerance,
            WireDurationUse::RollingPeriod => Self::RollingPeriod,
            WireDurationUse::RollingOffset => Self::RollingOffset,
            WireDurationUse::DynamicEvery { aligned } => Self::DynamicEvery { aligned },
            WireDurationUse::DynamicPeriod => Self::DynamicPeriod,
            WireDurationUse::DynamicOffset => Self::DynamicOffset,
        }
    }
}

/// The receiver a duration is checked against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireTemporalDtype {
    /// A `Date`.
    Date,
    /// A `Datetime` with its time unit and observed optional time zone spelling.
    Datetime {
        /// The time unit.
        unit: WireTimeUnit,
        /// The optional zone spelling.
        #[serde(deserialize_with = "required_option")]
        zone: Option<String>,
    },
    /// An `Int32` or `Int64` key, whose window counts rows.
    Counted,
    /// The receiver is not known.
    Unknown,
}

impl From<&TemporalDtype> for WireTemporalDtype {
    fn from(temporal: &TemporalDtype) -> Self {
        match temporal {
            TemporalDtype::Date => Self::Date,
            TemporalDtype::Datetime(unit, zone) => Self::Datetime {
                unit: (*unit).into(),
                zone: zone.clone(),
            },
            TemporalDtype::Counted => Self::Counted,
            TemporalDtype::Unknown => Self::Unknown,
        }
    }
}

impl From<WireTemporalDtype> for TemporalDtype {
    fn from(temporal: WireTemporalDtype) -> Self {
        match temporal {
            WireTemporalDtype::Date => Self::Date,
            WireTemporalDtype::Datetime { unit, zone } => Self::Datetime(unit.into(), zone),
            WireTemporalDtype::Counted => Self::Counted,
            WireTemporalDtype::Unknown => Self::Unknown,
        }
    }
}

/// A range argument's authored presence and whether it holds a constant.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireRangeBound<T> {
    /// Leave the argument to its default.
    Omitted,
    /// The supplied expression has no established constant.
    Dynamic,
    /// A supplied constant.
    Constant(T),
}

impl<T> WireRangeBound<T> {
    fn from_bound<U>(
        value: &RangeBound<U>,
        convert: impl FnOnce(&U) -> Result<T, ModelError>,
    ) -> Result<Self, ModelError> {
        Ok(match value {
            RangeBound::Omitted => Self::Omitted,
            RangeBound::Dynamic => Self::Dynamic,
            RangeBound::Constant(value) => Self::Constant(convert(value)?),
        })
    }

    fn into_bound<U>(
        self,
        convert: impl FnOnce(T) -> Result<U, ModelError>,
    ) -> Result<RangeBound<U>, ModelError> {
        Ok(match self {
            Self::Omitted => RangeBound::Omitted,
            Self::Dynamic => RangeBound::Dynamic,
            Self::Constant(value) => RangeBound::Constant(convert(value)?),
        })
    }
}

/// The endpoints a temporal range includes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Closed {
    Both,
    Left,
    Right,
    None,
}

impl From<RangeClosed> for Closed {
    fn from(value: RangeClosed) -> Self {
        match value {
            RangeClosed::Both => Self::Both,
            RangeClosed::Left => Self::Left,
            RangeClosed::Right => Self::Right,
            RangeClosed::None => Self::None,
        }
    }
}

impl From<Closed> for RangeClosed {
    fn from(value: Closed) -> Self {
        match value {
            Closed::Both => Self::Both,
            Closed::Left => Self::Left,
            Closed::Right => Self::Right,
            Closed::None => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Ambiguity {
    Raise,
    Earliest,
    Latest,
    Null,
}

impl From<RangeAmbiguity> for Ambiguity {
    fn from(value: RangeAmbiguity) -> Self {
        match value {
            RangeAmbiguity::Raise => Self::Raise,
            RangeAmbiguity::Earliest => Self::Earliest,
            RangeAmbiguity::Latest => Self::Latest,
            RangeAmbiguity::Null => Self::Null,
        }
    }
}

impl From<Ambiguity> for RangeAmbiguity {
    fn from(value: Ambiguity) -> Self {
        match value {
            Ambiguity::Raise => Self::Raise,
            Ambiguity::Earliest => Self::Earliest,
            Ambiguity::Latest => Self::Latest,
            Ambiguity::Null => Self::Null,
        }
    }
}

/// Authored bounds and options shared by the temporal range questions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireTemporalRange {
    start: WireRangeBound<WireTemporalConstant>,
    end: WireRangeBound<WireTemporalConstant>,
    #[serde(deserialize_with = "required_option")]
    interval: Option<String>,
    #[serde(deserialize_with = "required_option")]
    closed: Option<Closed>,
    eager: bool,
    for_each_row: bool,
}

impl WireTemporalRange {
    fn from_model(range: &TemporalRange) -> Result<Self, ModelError> {
        Ok(Self {
            start: WireRangeBound::from_bound(&range.start, |bound| {
                WireTemporalConstant::from_model(bound.as_ref())
            })?,
            end: WireRangeBound::from_bound(&range.end, |bound| {
                WireTemporalConstant::from_model(bound.as_ref())
            })?,
            interval: range.interval.clone(),
            closed: range.closed.map(Closed::from),
            eager: range.eager,
            for_each_row: range.for_each_row,
        })
    }

    fn into_model(self) -> Result<TemporalRange, ModelError> {
        let convert = |bound: WireTemporalConstant| bound.into_model().map(Box::new);
        Ok(TemporalRange {
            start: self.start.into_bound(convert)?,
            end: self.end.into_bound(convert)?,
            interval: self.interval,
            closed: self.closed.map(RangeClosed::from),
            eager: self.eager,
            for_each_row: self.for_each_row,
        })
    }
}

/// An independently typed range or repeat question.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireRangeRequest {
    /// An integer range.
    Integer {
        /// The supplied starting bound or the only bound.
        start: WireRangeBound<String>,
        /// The supplied end, where given.
        end: WireRangeBound<String>,
        /// The step as a canonical signed decimal, if given.
        #[serde(deserialize_with = "required_option")]
        step: Option<String>,
        /// An explicitly requested runtime dtype.
        #[serde(deserialize_with = "required_option")]
        dtype: Option<WireDtype>,
    },
    /// Evenly spaced samples.
    LinearSpace {
        /// Number of samples as a canonical signed decimal if constant.
        samples: WireRangeBound<String>,
    },
    /// A repeat of one value.
    Repeat {
        /// Number of repeats as a canonical signed decimal if constant.
        count: WireRangeBound<String>,
    },
    /// A range of dates.
    Date(WireTemporalRange),
    /// A range of datetimes.
    Datetime {
        /// The supplied bounds and options.
        range: WireTemporalRange,
        /// The authored unit if supplied.
        #[serde(deserialize_with = "required_option")]
        time_unit: Option<WireTimeUnit>,
        /// The authored zone string if supplied.
        #[serde(deserialize_with = "required_option")]
        time_zone: Option<String>,
    },
    /// A range of times.
    Time(WireTemporalRange),
}

impl WireRangeRequest {
    /// Encodes range arguments without resolving default or dynamic bounds.
    ///
    /// # Errors
    ///
    /// When a temporal input or dtype exceeds its wire model bound.
    pub fn from_model(request: &RangeRequest) -> Result<Self, ModelError> {
        let integer = |value: &i64| Ok(value.to_string());
        Ok(match request {
            RangeRequest::Integer {
                start,
                end,
                step,
                dtype,
            } => Self::Integer {
                start: WireRangeBound::from_bound(start, integer)?,
                end: WireRangeBound::from_bound(end, integer)?,
                step: step.map(|value| value.to_string()),
                dtype: dtype.as_ref().map(WireDtype::from_model).transpose()?,
            },
            RangeRequest::LinearSpace { samples } => Self::LinearSpace {
                samples: WireRangeBound::from_bound(samples, integer)?,
            },
            RangeRequest::Repeat { count } => Self::Repeat {
                count: WireRangeBound::from_bound(count, integer)?,
            },
            RangeRequest::Date(range) => Self::Date(WireTemporalRange::from_model(range)?),
            RangeRequest::Datetime {
                range,
                time_unit,
                time_zone,
            } => Self::Datetime {
                range: WireTemporalRange::from_model(range)?,
                time_unit: time_unit.map(WireTimeUnit::from),
                time_zone: time_zone.clone(),
            },
            RangeRequest::Time(range) => Self::Time(WireTemporalRange::from_model(range)?),
        })
    }

    /// Rebuilds the complete range question, preserving raw temporal argument spellings.
    ///
    /// # Errors
    ///
    /// When a numeric argument is noncanonical, the dtype violates its wire model,
    /// or a temporal value's postorder representation is malformed.
    pub fn into_model(self) -> Result<RangeRequest, ModelError> {
        let integer = |string: String| decode_decimal("range integer", &string);
        Ok(match self {
            Self::Integer {
                start,
                end,
                step,
                dtype,
            } => RangeRequest::Integer {
                start: start.into_bound(integer)?,
                end: end.into_bound(integer)?,
                step: step.map(integer).transpose()?,
                dtype: dtype.map(WireDtype::into_model).transpose()?,
            },
            Self::LinearSpace { samples } => RangeRequest::LinearSpace {
                samples: samples.into_bound(integer)?,
            },
            Self::Repeat { count } => RangeRequest::Repeat {
                count: count.into_bound(integer)?,
            },
            Self::Date(range) => RangeRequest::Date(range.into_model()?),
            Self::Datetime {
                range,
                time_unit,
                time_zone,
            } => RangeRequest::Datetime {
                range: range.into_model()?,
                time_unit: time_unit.map(crate::TimeUnit::from),
                time_zone,
            },
            Self::Time(range) => RangeRequest::Time(range.into_model()?),
        })
    }
}

/// The range length that the engine could determine without input rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireRangeCount {
    /// The exact number of values.
    Exact(u64),
    /// The inputs or bounded probe could not establish a count.
    Unknown,
}

impl From<RangeCount> for WireRangeCount {
    fn from(count: RangeCount) -> Self {
        match count {
            RangeCount::Exact(value) => Self::Exact(value),
            RangeCount::Unknown => Self::Unknown,
        }
    }
}

impl From<WireRangeCount> for RangeCount {
    fn from(count: WireRangeCount) -> Self {
        match count {
            WireRangeCount::Exact(value) => Self::Exact(value),
            WireRangeCount::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireTemporalConstant {
    nodes: Vec<TemporalNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum TemporalNode {
    Literal {
        value: WireLiteralValue,
        #[serde(deserialize_with = "required_option")]
        dtype: Option<WireDtype>,
        allow_object: bool,
    },
    Date {},
    Datetime {
        time: WireTimeParts,
        #[serde(deserialize_with = "required_option")]
        time_unit: Option<WireTimeUnit>,
        #[serde(deserialize_with = "required_option")]
        time_zone: Option<String>,
        #[serde(deserialize_with = "required_option")]
        ambiguous: Option<Ambiguity>,
    },
    Time {
        time: WireTimeParts,
    },
}

/// The four optional children of a time constructor, in argument order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireTimeParts {
    hour: bool,
    minute: bool,
    second: bool,
    microsecond: bool,
}

impl WireTimeParts {
    fn count(&self) -> usize {
        [self.hour, self.minute, self.second, self.microsecond]
            .into_iter()
            .filter(|present| *present)
            .count()
    }

    fn into_time(self, children: &mut impl Iterator<Item = TemporalConstant>) -> TimeParts {
        let mut next = |present: bool| {
            present.then(|| Box::new(children.next().expect("the verified clock child count")))
        };
        TimeParts {
            hour: next(self.hour),
            minute: next(self.minute),
            second: next(self.second),
            microsecond: next(self.microsecond),
        }
    }
}

impl WireTemporalConstant {
    fn from_model(value: &TemporalConstant) -> Result<Self, ModelError> {
        let mut nodes = Vec::new();
        push_constant(value, 1, &mut nodes)?;
        Ok(Self { nodes })
    }

    fn into_model(self) -> Result<TemporalConstant, ModelError> {
        let mut stack = Postorder::new("temporal constant");
        for node in self.nodes {
            stack.node(node.child_count(), |children| node.into_constant(children))?;
        }
        stack.finish()
    }
}

fn push_constant(
    value: &TemporalConstant,
    depth: usize,
    nodes: &mut Vec<TemporalNode>,
) -> Result<(), ModelError> {
    check_depth(depth)?;
    let node = match value {
        TemporalConstant::Literal {
            value,
            dtype,
            allow_object,
        } => TemporalNode::Literal {
            value: WireLiteralValue::from_model(value),
            dtype: dtype.as_ref().map(WireDtype::from_model).transpose()?,
            allow_object: *allow_object,
        },
        TemporalConstant::Date(date) => {
            push_date(date, depth + 1, nodes)?;
            TemporalNode::Date {}
        }
        TemporalConstant::Datetime {
            date,
            time,
            time_unit,
            time_zone,
            ambiguous,
        } => {
            push_date(date, depth + 1, nodes)?;
            let clock = push_time(time, depth + 1, nodes)?;
            TemporalNode::Datetime {
                time: clock,
                time_unit: time_unit.map(WireTimeUnit::from),
                time_zone: time_zone.clone(),
                ambiguous: ambiguous.map(Ambiguity::from),
            }
        }
        TemporalConstant::Time(time) => TemporalNode::Time {
            time: push_time(time, depth + 1, nodes)?,
        },
    };
    nodes.push(node);
    Ok(())
}

fn push_date(
    date: &DateParts,
    depth: usize,
    nodes: &mut Vec<TemporalNode>,
) -> Result<(), ModelError> {
    for part in [&date.year, &date.month, &date.day] {
        push_constant(part, depth, nodes)?;
    }
    Ok(())
}

fn push_time(
    time: &TimeParts,
    depth: usize,
    nodes: &mut Vec<TemporalNode>,
) -> Result<WireTimeParts, ModelError> {
    for part in [&time.hour, &time.minute, &time.second, &time.microsecond]
        .into_iter()
        .flatten()
    {
        push_constant(part, depth, nodes)?;
    }
    Ok(WireTimeParts {
        hour: time.hour.is_some(),
        minute: time.minute.is_some(),
        second: time.second.is_some(),
        microsecond: time.microsecond.is_some(),
    })
}

impl TemporalNode {
    fn child_count(&self) -> usize {
        match self {
            Self::Literal { .. } => 0,
            Self::Date {} => 3,
            Self::Time { time: clock } => clock.count(),
            Self::Datetime { time: clock, .. } => 3 + clock.count(),
        }
    }

    fn into_constant(
        self,
        children: Vec<TemporalConstant>,
    ) -> Result<TemporalConstant, ModelError> {
        let mut children = children.into_iter();
        Ok(match self {
            Self::Literal {
                value,
                dtype,
                allow_object,
            } => TemporalConstant::Literal {
                value: value.into_model()?,
                dtype: dtype.map(WireDtype::into_model).transpose()?,
                allow_object,
            },
            Self::Date {} => TemporalConstant::Date(read_date_parts(&mut children)),
            Self::Datetime {
                time: clock,
                time_unit,
                time_zone,
                ambiguous,
            } => TemporalConstant::Datetime {
                date: read_date_parts(&mut children),
                time: clock.into_time(&mut children),
                time_unit: time_unit.map(crate::TimeUnit::from),
                time_zone,
                ambiguous: ambiguous.map(RangeAmbiguity::from),
            },
            Self::Time { time: clock } => TemporalConstant::Time(clock.into_time(&mut children)),
        })
    }
}

fn read_date_parts(children: &mut impl Iterator<Item = TemporalConstant>) -> DateParts {
    let mut next = || Box::new(children.next().expect("the verified date child count"));
    DateParts {
        year: next(),
        month: next(),
        day: next(),
    }
}
