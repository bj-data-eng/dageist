//! Engine failures at the same boundaries that return ordinary editor answers.

use std::time::Instant;

use super::local::fixture_engine;
use crate::allowed::{
    self, After, Candidate, Chosen, InsertionPoint, Literal, LiteralTarget, Slot, Unread,
};
use dageist_catalog::ValueType;
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, QuestionContext, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::{
    DocumentDtype, Dtype, EngineError, LiteralValue, RequestContext, Scalar, TimeZonePolicy,
};
use dageist_engine_contract::{RefusalSource, Rule};

#[derive(Clone, Copy, PartialEq, Eq)]
enum FailAt {
    LiteralInteger,
    LiteralString,
    LiteralFloat,
    Date,
    Duration,
    Pattern,
    JsonPath,
    Groups,
}

struct FailingQuestion(FailAt);

impl FailingQuestion {
    fn check(&self, operation: FailAt) -> Result<(), EngineError> {
        if self.0 == operation {
            Err(EngineError::cancelled("injected question failure"))
        } else {
            Ok(())
        }
    }
}

impl LocalPolarsQuestions for FailingQuestion {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        fixture_engine().time_zone_policy()
    }

    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        match value {
            LiteralValue::Integer(_) => self.check(FailAt::LiteralInteger)?,
            LiteralValue::String(_) => self.check(FailAt::LiteralString)?,
            LiteralValue::Float(_) => self.check(FailAt::LiteralFloat)?,
            _ => {}
        }
        fixture_engine().literal_dtype(context, value)
    }

    fn cast_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        fixture_engine().cast_literal(context, value, dtype)
    }

    fn parse_date(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<String, QueryError<DateParseError>> {
        self.check(FailAt::Date)?;
        fixture_engine().parse_date(context, text)
    }

    fn check_pattern(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.check(FailAt::Pattern)?;
        fixture_engine().check_pattern(context, text)
    }

    fn check_json_path(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.check(FailAt::JsonPath)?;
        fixture_engine().check_json_path(context, text)
    }

    fn pattern_groups(
        &self,
        context: &RequestContext,
        text: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        self.check(FailAt::Groups)?;
        fixture_engine().pattern_groups(context, text)
    }

    fn matching_names(
        &self,
        context: &RequestContext,
        text: &str,
        names: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        fixture_engine().matching_names(context, text, names)
    }

    fn check_duration(
        &self,
        context: &RequestContext,
        text: &str,
        using: DurationUse,
        on: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>> {
        self.check(FailAt::Duration)?;
        fixture_engine().check_duration(context, text, using, on)
    }

    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        fixture_engine().range_count(context, request)
    }
}

fn assert_failed<T>(answer: Result<T, EngineError>) {
    assert!(matches!(answer, Err(error) if error.is_cancelled()));
}

#[test]
fn an_unanswered_literal_question_fails_a_fit_and_the_whole_ordered_read() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let normal = QuestionContext::new(fixture_engine(), &request);
    let failing = FailingQuestion(FailAt::LiteralString);
    let failure = QuestionContext::new(&failing, &request);
    let candidate = Candidate::Literal(Literal::String("12".to_owned()));
    let slot = Slot::new(Some(Context::step(Outer::Select)), None).unwrap();
    let fit = allowed::fit(&candidate, &slot, normal).unwrap().unwrap();
    assert_eq!(fit.dtype(), Representative::String);
    assert_failed(allowed::fit(&candidate, &slot, failure));

    let readings = allowed::read_literal("12", LiteralTarget::Expression, normal).unwrap();
    assert_eq!(readings.len(), 2);
    assert_eq!(
        readings[0].as_ref().unwrap().literal(),
        &Literal::Integer(12)
    );
    assert_eq!(
        readings[1].as_ref().unwrap().literal(),
        &Literal::String("12".to_owned()),
    );
    assert_failed(allowed::read_literal(
        "12",
        LiteralTarget::Expression,
        failure,
    ));
}

#[test]
fn programmatic_nonfinite_candidates_use_the_pinned_class_and_observe_request_state() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FailingQuestion(FailAt::LiteralFloat);
    let questions = QuestionContext::new(&engine, &request);
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            Literal::Float(value).class(questions).unwrap(),
            Some(Representative::Float64)
        );
    }
    assert_failed(Literal::Float(1.0).class(questions));

    request.cancel();
    let literal = Literal::Float(f64::NAN);
    assert_failed(literal.class(questions));
    let expired = RequestContext::new(Instant::now());
    assert!(matches!(
        literal.class(QuestionContext::new(&engine, &expired)),
        Err(error) if error.is_deadline_exceeded()
    ));
}

#[test]
fn engine_failure_reaches_a_queried_default_without_affecting_a_method_with_none() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let normal = QuestionContext::new(fixture_engine(), &request);
    let failing = FailingQuestion(FailAt::LiteralInteger);
    let failure = QuestionContext::new(&failing, &request);
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::Int64,
            result_length: ResultLength::FrameLength,
        },
    );
    let shift = dageist_catalog::entry("Expr.shift").unwrap();
    let default = allowed::default_argument(shift, &insertion_point, normal)
        .unwrap()
        .unwrap();
    assert_eq!(default.parameter(), "n");
    assert_eq!(default.literal(), &Literal::Integer(1));
    assert_failed(allowed::default_argument(shift, &insertion_point, failure));

    let is_null = dageist_catalog::entry("Expr.is_null").unwrap();
    assert!(
        allowed::default_argument(is_null, &insertion_point, failure)
            .unwrap()
            .is_none()
    );
}

#[test]
fn date_and_duration_rejections_stay_unread_but_engine_failures_escape() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let normal = QuestionContext::new(fixture_engine(), &request);
    let date = LiteralTarget::Value(ValueType::Date);
    let date_answer = allowed::read_literal("2026-02-30", date, normal).unwrap();
    assert!(matches!(date_answer.as_slice(), [Err(Unread::NotADate(_))]));
    let failing = FailingQuestion(FailAt::Date);
    assert_failed(allowed::read_literal(
        "2026-02-30",
        date,
        QuestionContext::new(&failing, &request),
    ));

    let duration_answer = allowed::read_literal("1x", LiteralTarget::Duration, normal).unwrap();
    assert!(matches!(
        duration_answer.as_slice(),
        [Err(Unread::NotADuration(_))]
    ));
    let failing = FailingQuestion(FailAt::Duration);
    assert_failed(allowed::read_literal(
        "1x",
        LiteralTarget::Duration,
        QuestionContext::new(&failing, &request),
    ));
}

#[test]
fn offers_keep_pattern_and_duration_refusals_separate_from_engine_failure() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let normal = QuestionContext::new(fixture_engine(), &request);
    let after = |dtype| {
        InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype,
                result_length: ResultLength::FrameLength,
            },
        )
    };
    let pattern = dageist_catalog::entry("Expr.str.extract_groups").unwrap();
    let string = after(Representative::String);
    let groups = [("pattern", "(?<named>a)(b)")];
    let chosen_groups = Chosen::default().with_patterns(&groups);
    let allowed = allowed::offer(pattern, &string, &chosen_groups, normal).unwrap();
    let fields = allowed
        .allowance()
        .and_then(crate::allowed::Allowance::fields)
        .unwrap();
    assert_eq!(fields.names().collect::<Vec<_>>(), ["named", "2"]);
    let failing = FailingQuestion(FailAt::Groups);
    assert_failed(allowed::offer(
        pattern,
        &string,
        &chosen_groups,
        QuestionContext::new(&failing, &request),
    ));

    let invalid = [("pattern", "(")];
    let chosen_invalid = Chosen::default().with_patterns(&invalid);
    let refused = allowed::offer(pattern, &string, &chosen_invalid, normal).unwrap();
    let refused = refused.refusal().unwrap();
    assert_eq!(refused.source(), RefusalSource::Rule(Rule::PatternIsValid));
    assert!(refused.reason().contains("unclosed group"));
    let failing = FailingQuestion(FailAt::Pattern);
    assert_failed(allowed::offer(
        pattern,
        &string,
        &chosen_invalid,
        QuestionContext::new(&failing, &request),
    ));

    let json = dageist_catalog::entry("Expr.str.json_path_match").unwrap();
    for path in ["$", "$.a", "$.a.b", "$..a", "$.a[0]", "$['a']"] {
        let paths = [("json_path", path)];
        let chosen = Chosen::default().with_json_paths(&paths);
        let read = allowed::offer(json, &string, &chosen, normal).unwrap();
        assert!(read.refusal().is_none(), "{path}");
    }
    for path in ["", "a", "$.", "$.a[", "$$"] {
        let paths = [("json_path", path)];
        let chosen = Chosen::default().with_json_paths(&paths);
        let refused = allowed::offer(json, &string, &chosen, normal).unwrap();
        let refused = refused.refusal().expect(path);
        assert_eq!(refused.source(), RefusalSource::Rule(Rule::JsonPathIsValid));
        assert!(refused.reason().contains("the path is not read"), "{path}");
    }
    // An engine that fails to answer is no refusal of the path, whether the path is read or not.
    let failing = FailingQuestion(FailAt::JsonPath);
    for path in ["$.a", "$."] {
        let paths = [("json_path", path)];
        let chosen = Chosen::default().with_json_paths(&paths);
        assert_failed(allowed::offer(
            json,
            &string,
            &chosen,
            QuestionContext::new(&failing, &request),
        ));
    }

    let offset = dageist_catalog::entry("Expr.dt.offset_by").unwrap();
    let datetime = after(Representative::Datetime);
    let invalid = [("by", "1x", DurationUse::Offset)];
    let chosen_invalid = Chosen::default().with_durations(&invalid);
    let refused = allowed::offer(offset, &datetime, &chosen_invalid, normal).unwrap();
    assert_eq!(
        refused.refusal().unwrap().source(),
        RefusalSource::Rule(Rule::DurationIsValid),
    );
    let failing = FailingQuestion(FailAt::Duration);
    assert_failed(allowed::offer(
        offset,
        &datetime,
        &chosen_invalid,
        QuestionContext::new(&failing, &request),
    ));
}
