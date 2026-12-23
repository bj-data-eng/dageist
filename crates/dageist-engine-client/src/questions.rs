use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::wire::{
    ModelError, WireDocumentDtype, WireDtype, WireLiteralValue, WireOperation, WireQuery,
    WireQueryAnswer, WireRangeRequest, WireScalar,
};
use dageist_engine_contract::{
    DocumentDtype, Dtype, EngineError, LiteralValue, RequestContext, Scalar, TimeZonePolicy,
};

use crate::EngineClient;
use crate::document::HostedTurn;
use crate::failure::{WorkerFailure, retires_generation};
use crate::request::{Demand, Response, call};

pub(crate) enum Answer {
    LiteralDtype(Result<Option<Dtype>, QueryError<LiteralError>>),
    CastLiteral(Result<Scalar, QueryError<LiteralError>>),
    ParseDate(Result<String, QueryError<DateParseError>>),
    CheckPattern(Result<(), QueryError<PatternError>>),
    CheckJsonPath(Result<(), QueryError<PatternError>>),
    PatternGroups(Result<Vec<String>, QueryError<PatternError>>),
    MatchingNames(Result<Vec<String>, QueryError<PatternError>>),
    CheckDuration(Result<(), QueryError<DurationError>>),
    RangeCount(Result<RangeCount, QueryError<RangeError>>),
}

pub(crate) fn engine_error<T, E>(outcome: &Result<T, QueryError<E>>) -> Option<&EngineError> {
    match outcome {
        Err(QueryError::Engine(error)) => Some(error),
        _ => None,
    }
}

impl Answer {
    pub(crate) fn engine_error(&self) -> Option<&EngineError> {
        match self {
            Self::LiteralDtype(outcome) => engine_error(outcome),
            Self::CastLiteral(outcome) => engine_error(outcome),
            Self::ParseDate(outcome) => engine_error(outcome),
            Self::CheckPattern(outcome) => engine_error(outcome),
            Self::CheckJsonPath(outcome) => engine_error(outcome),
            Self::PatternGroups(outcome) | Self::MatchingNames(outcome) => engine_error(outcome),
            Self::CheckDuration(outcome) => engine_error(outcome),
            Self::RangeCount(outcome) => engine_error(outcome),
        }
    }

    pub(crate) fn decode(answer: WireQueryAnswer) -> Result<(Self, bool), ModelError> {
        match answer {
            WireQueryAnswer::LiteralDtype(outcome) => checked(
                outcome.into_query(
                    |dtype| dtype.map(WireDtype::into_model).transpose(),
                    |error| Ok(error.into_model()),
                ),
                Self::LiteralDtype,
            ),
            WireQueryAnswer::CastLiteral(outcome) => checked(
                outcome.into_query(WireScalar::into_model, |error| Ok(error.into_model())),
                Self::CastLiteral,
            ),
            WireQueryAnswer::ParseDate(outcome) => checked(
                outcome.into_query(Ok, |error| Ok(error.into_model())),
                Self::ParseDate,
            ),
            WireQueryAnswer::CheckPattern(outcome) => checked(
                outcome.into_query(Ok, |error| Ok(error.into_model())),
                Self::CheckPattern,
            ),
            WireQueryAnswer::CheckJsonPath(outcome) => checked(
                outcome.into_query(Ok, |error| Ok(error.into_model())),
                Self::CheckJsonPath,
            ),
            WireQueryAnswer::PatternGroups(outcome) => checked(
                outcome.into_query(Ok, |error| Ok(error.into_model())),
                Self::PatternGroups,
            ),
            WireQueryAnswer::MatchingNames(outcome) => checked(
                outcome.into_query(Ok, |error| Ok(error.into_model())),
                Self::MatchingNames,
            ),
            WireQueryAnswer::CheckDuration(outcome) => checked(
                outcome.into_query(Ok, |error| Ok(error.into_model())),
                Self::CheckDuration,
            ),
            WireQueryAnswer::RangeCount(outcome) => checked(
                outcome.into_query(|count| Ok(count.into()), |error| error.into_model()),
                Self::RangeCount,
            ),
        }
    }
}

fn checked<T, E>(
    outcome: Result<Result<T, QueryError<E>>, ModelError>,
    answer: impl FnOnce(Result<T, QueryError<E>>) -> Answer,
) -> Result<(Answer, bool), ModelError> {
    let outcome = outcome?;
    let retires_worker =
        matches!(&outcome, Err(QueryError::Engine(error)) if retires_generation(error));
    Ok((answer(outcome), retires_worker))
}

impl EngineClient {
    const fn policy(&self) -> TimeZonePolicy {
        self.time_zone_policy
    }

    fn question<E>(
        &self,
        context: &RequestContext,
        query: impl FnOnce() -> Result<WireQuery, ModelError>,
    ) -> Result<Answer, QueryError<E>> {
        let response = call(self, context, || {
            Ok(Demand::operation(
                WireOperation::Ask(query().map_err(WorkerFailure::Model)?),
                Vec::new(),
            ))
        })
        .map_err(QueryError::Engine)?;
        question_answer(response).map_err(QueryError::Engine)
    }
}

pub(crate) fn question_answer(response: Response) -> Result<Answer, EngineError> {
    match response {
        Response::Question(reply) => Ok(reply.answer),
        _ => Err(WorkerFailure::Unexpected("reply for this question").into()),
    }
}

fn wrong_answer<E>() -> QueryError<E> {
    QueryError::Engine(WorkerFailure::Unexpected("reply for this question").into())
}

// Both lanes share the same authored query and typed answer projections.
macro_rules! use_polars_questions {
    ($route:ty) => {
        impl LocalPolarsQuestions for $route {
            fn time_zone_policy(&self) -> TimeZonePolicy {
                self.policy()
            }

            fn literal_dtype(
                &self,
                context: &RequestContext,
                value: &LiteralValue,
            ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
                match self.question(context, || {
                    Ok(WireQuery::LiteralDtype {
                        value: WireLiteralValue::from_model(value),
                    })
                })? {
                    Answer::LiteralDtype(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn cast_literal(
                &self,
                context: &RequestContext,
                value: &LiteralValue,
                dtype: &DocumentDtype,
            ) -> Result<Scalar, QueryError<LiteralError>> {
                match self.question(context, || {
                    Ok(WireQuery::CastLiteral {
                        value: WireLiteralValue::from_model(value),
                        dtype: WireDocumentDtype::from_model(dtype)?,
                    })
                })? {
                    Answer::CastLiteral(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn parse_date(
                &self,
                context: &RequestContext,
                string: &str,
            ) -> Result<String, QueryError<DateParseError>> {
                match self.question(context, || {
                    Ok(WireQuery::ParseDate {
                        date: string.into(),
                    })
                })? {
                    Answer::ParseDate(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn check_pattern(
                &self,
                context: &RequestContext,
                string: &str,
            ) -> Result<(), QueryError<PatternError>> {
                match self.question(context, || {
                    Ok(WireQuery::CheckPattern {
                        pattern: string.into(),
                    })
                })? {
                    Answer::CheckPattern(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn check_json_path(
                &self,
                context: &RequestContext,
                string: &str,
            ) -> Result<(), QueryError<PatternError>> {
                match self.question(context, || {
                    Ok(WireQuery::CheckJsonPath {
                        path: string.into(),
                    })
                })? {
                    Answer::CheckJsonPath(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn pattern_groups(
                &self,
                context: &RequestContext,
                string: &str,
            ) -> Result<Vec<String>, QueryError<PatternError>> {
                match self.question(context, || {
                    Ok(WireQuery::PatternGroups {
                        pattern: string.into(),
                    })
                })? {
                    Answer::PatternGroups(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn matching_names(
                &self,
                context: &RequestContext,
                string: &str,
                names: &[String],
            ) -> Result<Vec<String>, QueryError<PatternError>> {
                match self.question(context, || {
                    Ok(WireQuery::MatchingNames {
                        pattern: string.into(),
                        names: names.to_vec(),
                    })
                })? {
                    Answer::MatchingNames(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn check_duration(
                &self,
                context: &RequestContext,
                string: &str,
                using: DurationUse,
                on: &TemporalDtype,
            ) -> Result<(), QueryError<DurationError>> {
                match self.question(context, || {
                    Ok(WireQuery::CheckDuration {
                        duration: string.into(),
                        using: using.into(),
                        on: on.into(),
                    })
                })? {
                    Answer::CheckDuration(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }

            fn range_count(
                &self,
                context: &RequestContext,
                request: &RangeRequest,
            ) -> Result<RangeCount, QueryError<RangeError>> {
                match self.question(context, || {
                    Ok(WireQuery::RangeCount(WireRangeRequest::from_model(
                        request,
                    )?))
                })? {
                    Answer::RangeCount(outcome) => outcome,
                    _ => Err(wrong_answer()),
                }
            }
        }
    };
}

use_polars_questions!(EngineClient);
use_polars_questions!(HostedTurn<'_>);

/// A question that asks nothing of interest, for tests that need a call to hold a slot.
#[cfg(test)]
pub(crate) fn any_question() -> WireOperation {
    WireOperation::Ask(WireQuery::ParseDate {
        date: String::new(),
    })
}
