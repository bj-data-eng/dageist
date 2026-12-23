use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, QuestionContext, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::{
    DocumentDtype, Dtype, Field, InputFacts, InputLiteral, LiteralValue, RefusalSource,
    RequestContext, Rule, Scalar, TimeUnit, TimeZonePolicy,
};

use super::{
    Document, DocumentGate, EditorGate, EngineError, Halt, Schema, StepDecision, WalkTurn,
};

#[test]
fn gate_uses_the_provider_and_request_of_each_turn() {
    let document = duration_document();
    let step = &document.steps()[0];
    let schema = duration_schema();
    for refuses in [true, false] {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let provider = DurationProbe::new(&request, refuses);
        let mut gate = EditorGate::new(document.steps(), true);
        let decision = gate
            .decide(WalkTurn {
                index: 0,
                id: step.id(),
                ordinal: 0,
                schema: &schema,
                input_facts: &EmptyFacts,
                questions: QuestionContext::new(&provider, &request),
            })
            .unwrap();
        match (refuses, decision) {
            (true, StepDecision::Stop) => {
                assert!(matches!(gate.terminal, Some(Halt::Refused(_))));
                let walk = &gate.walks.as_ref().unwrap()[0];
                let refusal = walk.refusal().unwrap().refusal();
                assert_eq!(refusal.source(), RefusalSource::Rule(Rule::DurationIsValid));
                assert!(refusal.reason().contains("turn duration refused"));
            }
            (false, StepDecision::Allow(allowed)) => {
                assert_eq!(
                    (allowed.index, allowed.ordinal, allowed.id),
                    (0, 0, step.id())
                );
                assert!(std::ptr::eq(allowed.call, step.call()));
            }
            _ => panic!("gate decision must reflect the turn provider's duration answer"),
        }
        assert!(provider.checks.load(Ordering::Relaxed) > 0);
    }
}

#[test]
fn gate_observes_an_expired_turn_before_asking_questions() {
    let document = duration_document();
    let expired = RequestContext::new(Instant::now());
    let provider = DurationProbe::new(&expired, false);
    let mut gate = EditorGate::new(document.steps(), true);
    let Err(error) = gate.decide(WalkTurn {
        index: 0,
        id: document.steps()[0].id(),
        ordinal: 0,
        schema: &duration_schema(),
        input_facts: &EmptyFacts,
        questions: QuestionContext::new(&provider, &expired),
    }) else {
        panic!("an expired turn must fail before its duration question");
    };
    assert!(error.is_deadline_exceeded());
    assert_eq!(provider.checks.load(Ordering::Relaxed), 0);
}

fn duration_document() -> Document {
    Document::read(
        r#"{
            "version": 1,
            "steps": [{
                "id": "truncate_datetime",
                "call": {"entry": "LazyFrame.select", "arguments": {
                    "exprs": {"list": [{"expression": {
                        "root": {"entry": "polars.col", "arguments": {"name": {"columns": ["datetime"]}}},
                        "methods": [{"entry": "Expr.dt.truncate", "arguments": {
                            "every": {"expression": {
                                "root": {"entry": "polars.lit", "arguments": {"value": {"string": "2d12h"}}},
                                "methods": []
                            }}
                        }}]
                    }}]}
                }}
            }]
        }"#, TimeZonePolicy::Validate,
)
    .unwrap()
}

fn duration_schema() -> Schema {
    Schema::try_from_columns(vec![Field::new(
        "datetime",
        Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
    )])
    .unwrap()
}

struct EmptyFacts;

impl InputFacts for EmptyFacts {
    fn literal(&self, _name: &str) -> Option<InputLiteral<'_>> {
        None
    }

    fn table_schema(&self, _name: &str) -> Result<Option<Schema>, EngineError> {
        Ok(None)
    }
}

struct DurationProbe<'a> {
    request: &'a RequestContext,
    refuses: bool,
    checks: AtomicUsize,
}

impl<'a> DurationProbe<'a> {
    fn new(request: &'a RequestContext, refuses: bool) -> Self {
        Self {
            request,
            refuses,
            checks: AtomicUsize::new(0),
        }
    }
}

impl LocalPolarsQuestions for DurationProbe<'_> {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        TimeZonePolicy::Validate
    }

    fn literal_dtype(
        &self,
        request: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        assert!(std::ptr::eq(request, self.request));
        assert!(matches!(value, LiteralValue::String(string) if string == "2d12h"));
        Ok(Some(Dtype::String))
    }

    fn cast_literal(
        &self,
        _request: &RequestContext,
        _value: &LiteralValue,
        _dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        panic!("unexpected cast literal question");
    }

    fn parse_date(
        &self,
        _request: &RequestContext,
        _text: &str,
    ) -> Result<String, QueryError<DateParseError>> {
        panic!("unexpected date question");
    }

    fn check_pattern(
        &self,
        _request: &RequestContext,
        _text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        panic!("unexpected pattern question");
    }

    fn check_json_path(
        &self,
        _request: &RequestContext,
        _text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        panic!("unexpected json path question");
    }

    fn pattern_groups(
        &self,
        _request: &RequestContext,
        _text: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        panic!("unexpected pattern groups question");
    }

    fn matching_names(
        &self,
        _request: &RequestContext,
        _text: &str,
        _names: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        panic!("unexpected matching-names question");
    }

    fn check_duration(
        &self,
        request: &RequestContext,
        text: &str,
        using: DurationUse,
        on: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>> {
        assert!(std::ptr::eq(request, self.request));
        assert_eq!(text, "2d12h");
        assert_eq!(using, DurationUse::Truncate);
        assert_eq!(
            on,
            &TemporalDtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned()))
        );
        self.checks.fetch_add(1, Ordering::Relaxed);
        if self.refuses {
            Err(QueryError::Rejected(DurationError::new(
                "turn duration refused".to_owned(),
            )))
        } else {
            Ok(())
        }
    }

    fn range_count(
        &self,
        _request: &RequestContext,
        _range: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        panic!("unexpected range question");
    }
}
