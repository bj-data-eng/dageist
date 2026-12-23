//! In-process answer helpers for the measured behavior tests.

use crate::allowed::{
    self, Candidate, Chosen, DefaultArgument, Fit, InsertionPoint, LiteralTarget, Offer, Read,
    Slot, Unread, Verdict,
};
use dageist_catalog::Entry;
use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    PolarsQuestions, QueryError, QuestionContext, RangeCount, RangeError, RangeRequest,
    TemporalDtype,
};
use dageist_engine_contract::{
    DocumentDtype, Dtype, EngineError, LiteralValue, RequestContext, Scalar, TimeUnit,
    TimeZonePolicy,
};

struct FixtureQuestions;

impl LocalPolarsQuestions for FixtureQuestions {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        TimeZonePolicy::Validate
    }

    fn literal_dtype(
        &self,
        request: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        request.check()?;
        let dtype = match value {
            LiteralValue::Integer(-5 | -1 | 0 | 1 | 3 | 5 | 7 | 12 | 300) => Dtype::Int32,
            LiteralValue::Integer(
                -9_007_199_254_740_991 | -3_000_000_000 | 3_000_000_000 | 9_007_199_254_740_991,
            ) => Dtype::Int64,
            LiteralValue::Float(value)
                if [
                    -9_223_372_036_854_775_808.0,
                    -9_007_199_254_740_992.0,
                    -0.25,
                    0.25,
                    1.0,
                    1.5,
                    2.0,
                    2.5,
                    1_000.0,
                    9_007_199_254_740_992.0,
                    9_223_372_036_854_775_808.0,
                    1e20,
                ]
                .contains(&value.get()) =>
            {
                Dtype::Float64
            }
            LiteralValue::String(_) => Dtype::String,
            _ => panic!("unexpected literal question: {value:?}"),
        };
        Ok(Some(dtype))
    }

    fn cast_literal(
        &self,
        _: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        panic!("unexpected cast literal question: {value:?}, {dtype:?}")
    }

    fn parse_date(
        &self,
        request: &RequestContext,
        text: &str,
    ) -> Result<String, QueryError<DateParseError>> {
        request.check()?;
        assert_eq!(text, "2026-02-30", "unexpected date question");
        Err(QueryError::Rejected(DateParseError::new(
            "invalid date".to_owned(),
        )))
    }

    fn check_pattern(
        &self,
        request: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        request.check()?;
        match text {
            "(?<named>a)(b)" | "(?<year>\\d{4})-(\\d{2})" | "(a)" | "a" => Ok(()),
            "(" => Err(QueryError::Rejected(PatternError::new(
                "unclosed group".to_owned(),
            ))),
            _ => panic!("unexpected pattern question: {text:?}"),
        }
    }

    fn check_json_path(
        &self,
        request: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        request.check()?;
        match text {
            "$" | "$.a" | "$.a.b" | "$..a" | "$.a[0]" | "$['a']" => Ok(()),
            "" | "a" | "$." | "$.a[" | "$$" => Err(QueryError::Rejected(PatternError::new(
                "the path is not read".to_owned(),
            ))),
            _ => panic!("unexpected json path question: {text:?}"),
        }
    }

    fn pattern_groups(
        &self,
        request: &RequestContext,
        text: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        request.check()?;
        let names: &[&str] = match text {
            "(?<named>a)(b)" => &["named", "2"],
            "(?<year>\\d{4})-(\\d{2})" => &["year", "2"],
            "(a)" => &["1"],
            "a" => &[],
            "(" => {
                return Err(QueryError::Rejected(PatternError::new(
                    "unclosed group".to_owned(),
                )));
            }
            _ => panic!("unexpected pattern groups question: {text:?}"),
        };
        Ok(names.iter().map(|name| (*name).to_owned()).collect())
    }

    fn matching_names(
        &self,
        _: &RequestContext,
        text: &str,
        _: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        panic!("unexpected matching-names question: {text:?}")
    }

    fn check_duration(
        &self,
        request: &RequestContext,
        text: &str,
        using: DurationUse,
        temporal: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>> {
        request.check()?;
        assert_eq!(
            (text, using),
            ("1x", DurationUse::Offset),
            "unexpected duration question"
        );
        assert!(
            matches!(
                temporal,
                TemporalDtype::Unknown | TemporalDtype::Datetime(TimeUnit::Microseconds, None)
            ),
            "unexpected duration receiver: {temporal:?}"
        );
        Err(QueryError::Rejected(DurationError::new(
            "invalid duration".to_owned(),
        )))
    }

    fn range_count(
        &self,
        _: &RequestContext,
        range: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        panic!("unexpected range question: {range:?}")
    }
}

pub(super) fn fixture_engine() -> &'static dyn PolarsQuestions {
    &FixtureQuestions
}

fn ask<T>(question: impl FnOnce(QuestionContext<'_>) -> Result<T, EngineError>) -> T {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    question(QuestionContext::new(fixture_engine(), &request))
        .expect("the in-process engine answers the question")
}

pub(super) fn offer(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
) -> Verdict {
    ask(|questions| allowed::offer(entry, insertion_point, chosen, questions))
}

pub(super) fn offers(insertion_point: &InsertionPoint) -> Vec<Offer> {
    ask(|questions| allowed::offers(insertion_point, questions))
}

pub(super) fn wraps(expression: &InsertionPoint) -> Vec<Offer> {
    ask(|questions| allowed::wraps(expression, questions))
}

pub(super) fn fit(candidate: &Candidate, slot: &Slot<'_>) -> Option<Fit> {
    ask(|questions| allowed::fit(candidate, slot, questions))
}

pub(super) fn default_argument(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
) -> Option<DefaultArgument> {
    ask(|questions| allowed::default_argument(entry, insertion_point, questions))
}

pub(super) fn read_literal(text: &str, target: LiteralTarget) -> Vec<Result<Read, Unread>> {
    ask(|questions| allowed::read_literal(text, target, questions))
}
