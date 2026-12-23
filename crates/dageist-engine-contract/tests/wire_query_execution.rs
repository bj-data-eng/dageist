//! Checked dispatch from wire queries to the portable question interface.

use std::sync::Mutex;

use dageist_engine_contract::polars::{
    DateParseError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, PatternError,
    QueryError, RangeBound, RangeCount, RangeError, RangeRequest, TemporalDtype,
};
use dageist_engine_contract::wire::{
    ModelError, WireDocumentDtype, WireDtype, WireLiteralValue, WirePatternError, WireQuery,
    WireQueryAnswer, WireRangeError, WireRangeRequest, WireResult, WireTemporalDtype,
};
use dageist_engine_contract::{
    DocumentDtype, Dtype, EngineError, LiteralValue, RequestContext, Scalar, ScalarValue, TimeUnit,
    TimeZonePolicy,
};

struct Questions<'a> {
    context: &'a RequestContext,
    called: Mutex<Vec<&'static str>>,
}

impl<'a> Questions<'a> {
    fn new(context: &'a RequestContext) -> Self {
        Self {
            context,
            called: Mutex::new(Vec::new()),
        }
    }

    fn record(&self, context: &RequestContext, question: &'static str) {
        assert!(std::ptr::eq(context, self.context));
        self.called.lock().unwrap().push(question);
    }
}

fn repeat() -> RangeRequest {
    RangeRequest::Repeat {
        count: RangeBound::Constant(3),
    }
}

impl LocalPolarsQuestions for Questions<'_> {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        TimeZonePolicy::Validate
    }

    fn literal_dtype(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        self.record(context, "literal dtype");
        assert_eq!(value, &LiteralValue::Integer(7));
        Ok(Some(Dtype::Int32))
    }

    fn cast_literal(
        &self,
        context: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        self.record(context, "cast literal");
        let payload = match dtype.as_dtype() {
            Dtype::Float32 => {
                assert_eq!(value, &LiteralValue::float(-0.0).unwrap());
                ScalarValue::Float32(0x8000_0000)
            }
            Dtype::Datetime(TimeUnit::Microseconds, Some(zone)) => {
                assert_eq!(value, &LiteralValue::Null);
                assert_eq!(zone, "Unknown/Place");
                assert!(dtype.has_unchecked_time_zone());
                ScalarValue::Null
            }
            wrong => panic!("unexpected requested dtype {wrong:?}"),
        };
        Ok(Scalar::new(dtype.as_dtype().clone(), payload).unwrap())
    }

    fn parse_date(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<String, QueryError<DateParseError>> {
        self.record(context, "read date");
        assert_eq!(string, "13 Mar 2026");
        Ok("2026-03-13".into())
    }

    fn check_pattern(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.record(context, "check pattern");
        assert_eq!(string, "[");
        Err(QueryError::Rejected(PatternError::new(
            "unclosed class".into(),
        )))
    }

    fn check_json_path(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.record(context, "check json path");
        assert_eq!(string, "$.");
        Err(QueryError::Rejected(PatternError::new(
            "unexpected end of the path".into(),
        )))
    }

    fn pattern_groups(
        &self,
        context: &RequestContext,
        string: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        self.record(context, "pattern groups");
        assert_eq!(string, "(?<later>a)(?<first>b)");
        Ok(vec!["later".into(), "first".into()])
    }

    fn matching_names(
        &self,
        context: &RequestContext,
        string: &str,
        names: &[String],
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        self.record(context, "matching names");
        assert_eq!(string, "^a");
        assert_eq!(names, ["ab", "b"]);
        Ok(vec!["ab".into()])
    }

    fn check_duration(
        &self,
        context: &RequestContext,
        string: &str,
        using: DurationUse,
        on: &TemporalDtype,
    ) -> Result<(), QueryError<DurationError>> {
        self.record(context, "check duration");
        assert_eq!(string, "3h");
        assert_eq!(using, DurationUse::Truncate);
        assert_eq!(
            on,
            &TemporalDtype::Datetime(TimeUnit::Milliseconds, Some("UTC".into()))
        );
        Err(QueryError::Engine(EngineError::cancelled("engine request")))
    }

    fn range_count(
        &self,
        context: &RequestContext,
        request: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        self.record(context, "range count");
        match request {
            RangeRequest::Repeat {
                count: RangeBound::Constant(3),
            } => Ok(RangeCount::Exact(3)),
            RangeRequest::Repeat {
                count: RangeBound::Constant(-2),
            } => Err(QueryError::Rejected(RangeError::NegativeRepeats(-2))),
            wrong => panic!("unexpected range request {wrong:?}"),
        }
    }
}

fn queries() -> [WireQuery; 9] {
    [
        WireQuery::LiteralDtype {
            value: WireLiteralValue::from_model(&LiteralValue::Integer(7)),
        },
        WireQuery::CastLiteral {
            value: WireLiteralValue::from_model(&LiteralValue::float(-0.0).unwrap()),
            dtype: WireDocumentDtype::from_model(
                &DocumentDtype::new(Dtype::Float32, TimeZonePolicy::Validate).unwrap(),
            )
            .unwrap(),
        },
        WireQuery::ParseDate {
            date: "13 Mar 2026".into(),
        },
        WireQuery::CheckPattern {
            pattern: "[".into(),
        },
        WireQuery::CheckJsonPath { path: "$.".into() },
        WireQuery::PatternGroups {
            pattern: "(?<later>a)(?<first>b)".into(),
        },
        WireQuery::CheckDuration {
            duration: "3h".into(),
            using: DurationUse::Truncate.into(),
            on: WireTemporalDtype::from(&TemporalDtype::Datetime(
                TimeUnit::Milliseconds,
                Some("UTC".into()),
            )),
        },
        WireQuery::RangeCount(WireRangeRequest::from_model(&repeat()).unwrap()),
        WireQuery::MatchingNames {
            pattern: "^a".into(),
            names: vec!["ab".into(), "b".into()],
        },
    ]
}

#[test]
fn each_wire_query_checks_its_input_and_uses_the_supplied_context() {
    let context = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = Questions::new(&context);
    let answers = queries().map(|query| {
        query
            .execute(&questions, &context, TimeZonePolicy::Validate)
            .unwrap()
    });
    let [
        WireQueryAnswer::LiteralDtype(WireResult::Value(Some(dtype))),
        WireQueryAnswer::CastLiteral(WireResult::Value(scalar)),
        WireQueryAnswer::ParseDate(WireResult::Value(date)),
        WireQueryAnswer::CheckPattern(rejection),
        WireQueryAnswer::CheckJsonPath(path_rejection),
        WireQueryAnswer::PatternGroups(WireResult::Value(groups)),
        WireQueryAnswer::CheckDuration(operational),
        WireQueryAnswer::RangeCount(WireResult::Value(count)),
        WireQueryAnswer::MatchingNames(WireResult::Value(matched)),
    ] = answers
    else {
        panic!("the answer variants do not match the queries");
    };

    assert_eq!(dtype.into_model().unwrap(), Dtype::Int32);
    assert_eq!(
        scalar.into_model().unwrap().value(),
        &ScalarValue::Float32(0x8000_0000)
    );
    assert_eq!(date, "2026-03-13");
    assert_eq!(groups, ["later", "first"]);
    assert_eq!(RangeCount::from(count), RangeCount::Exact(3));
    assert!(matches!(
        rejection.into_query(Ok, |error| Ok(error.into_model())).unwrap(),
        Err(QueryError::Rejected(error)) if error.reason() == "unclosed class"
    ));
    assert!(matches!(
        path_rejection.into_query(Ok, |error| Ok(error.into_model())).unwrap(),
        Err(QueryError::Rejected(error)) if error.reason() == "unexpected end of the path"
    ));
    assert!(matches!(
        operational.into_query(Ok, |error| Ok(error.into_model())).unwrap(),
        Err(QueryError::Engine(error)) if error.is_cancelled()
    ));
    assert_eq!(
        questions.called.into_inner().unwrap(),
        [
            "literal dtype",
            "cast literal",
            "read date",
            "check pattern",
            "check json path",
            "pattern groups",
            "check duration",
            "range count",
            "matching names",
        ]
    );
    assert_eq!(matched, ["ab"]);
}

#[test]
fn cast_literals_use_the_explicit_timezone_policy_before_dispatch() {
    fn unchecked_query() -> WireQuery {
        let dtype = serde_json::from_value(serde_json::json!({
            "spelling": "Datetime(time_unit='us', time_zone='Unknown/Place')",
            "unchecked_time_zone": true,
        }))
        .unwrap();
        WireQuery::CastLiteral {
            value: WireLiteralValue::from_model(&LiteralValue::Null),
            dtype,
        }
    }

    let context = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = Questions::new(&context);
    assert!(matches!(
        unchecked_query().execute(&questions, &context, TimeZonePolicy::Validate),
        Err(ModelError::DocumentDtype(_))
    ));
    assert!(questions.called.lock().unwrap().is_empty());
    let answer = unchecked_query()
        .execute(&questions, &context, TimeZonePolicy::Bypass)
        .unwrap();
    let WireQueryAnswer::CastLiteral(WireResult::Value(scalar)) = answer else {
        panic!("a checked cast answer");
    };
    assert!(scalar.into_model().unwrap().is_null());
    assert_eq!(questions.called.into_inner().unwrap(), ["cast literal"]);
}

#[test]
fn deadline_answers_retain_the_original_query_role_and_engine_failure() {
    for query in queries() {
        query.deadline_answer().validate_for(&query).unwrap();
    }
    let query = WireQuery::CheckPattern {
        pattern: "[".into(),
    };
    let WireQueryAnswer::CheckPattern(result) = query.deadline_answer() else {
        panic!("a pattern answer");
    };
    let result = result
        .into_query(Ok, |error: WirePatternError| Ok(error.into_model()))
        .unwrap();
    assert!(matches!(
        result,
        Err(QueryError::Engine(error))
            if error.is_deadline_exceeded() && error.to_string() == "engine request: deadline exceeded"
    ));
}

#[test]
fn malformed_wire_values_and_rejections_are_conversion_errors() {
    let empty_dtype: WireDtype = serde_json::from_str(r#"{"nodes":[]}"#).unwrap();
    let value = WireResult::<_, WireRangeError>::Value(empty_dtype);
    assert!(matches!(
        value.into_query(WireDtype::into_model, WireRangeError::into_model),
        Err(ModelError::Shape { .. })
    ));

    let empty_dtype: WireDtype = serde_json::from_str(r#"{"nodes":[]}"#).unwrap();
    let rejection =
        WireResult::<(), _>::Rejected(WireRangeError::IntegerDtype { dtype: empty_dtype });
    assert!(matches!(
        rejection.into_query(Ok, WireRangeError::into_model),
        Err(ModelError::Shape { .. })
    ));
}

#[test]
fn a_range_domain_error_survives_both_conversions() {
    let context = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = Questions::new(&context);
    let request = RangeRequest::Repeat {
        count: RangeBound::Constant(-2),
    };
    let query = WireQuery::RangeCount(WireRangeRequest::from_model(&request).unwrap());
    let answer = query
        .execute(&questions, &context, TimeZonePolicy::Validate)
        .unwrap();
    let WireQueryAnswer::RangeCount(result) = answer else {
        panic!("a range count answer");
    };
    assert!(matches!(
        result.into_query(
            |count| Ok(RangeCount::from(count)),
            WireRangeError::into_model
        ),
        Ok(Err(QueryError::Rejected(RangeError::NegativeRepeats(-2))))
    ));
}
