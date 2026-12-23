//! What the walk asks the engine of a range or a repeat: the arguments a call types in, as the
//! request the engine is asked, and no value for an argument the rows decide. The engine's answer
//! to a request is held to Polars in the harness; here the engine is a fake that records each
//! request, so the editor's projection of the authored call is held on its own.

use dageist_catalog::allowed::Representative;
use dageist_editor::document::Document;
use dageist_engine_contract::polars::{
    DateParts, RangeAmbiguity, RangeBound, RangeClosed, RangeCount, RangeError, RangeRequest,
    TemporalConstant, TemporalRange, TimeParts,
};
use dageist_engine_contract::{
    Dtype, EngineError, Inputs, LiteralValue, RefusalSource, Rule, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, column_argument, document, expression_from,
    integer_literal, schema, step,
};

/// The requests the walk of `select(expression)` asks of an engine that counts every range as
/// three values, on a table of one column, `a`, of integers.
fn asked(expression: Value) -> Vec<RangeRequest> {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": [expression] } }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("a", Dtype::Int64)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered");
    engine.range_requests()
}

fn expression_of(entry: &str, arguments: Value) -> Value {
    expression_from(call(entry, arguments), vec![])
}

/// An integer literal, as the engine is asked of it.
const fn constant(value: i64) -> RangeBound<i64> {
    RangeBound::Constant(value)
}

/// The literal `value` that a date, a datetime or a time is made of.
fn part(value: i64) -> Box<TemporalConstant> {
    Box::new(TemporalConstant::Literal {
        value: LiteralValue::Integer(value),
        dtype: None,
        allow_object: false,
    })
}

fn date_of(year: i64, month: i64, day: i64) -> Value {
    expression_of(
        "polars.date",
        json!({ "year": integer_literal(year), "month": integer_literal(month), "day": integer_literal(day) }),
    )
}

fn date_parts(year: i64, month: i64, day: i64) -> DateParts {
    DateParts {
        year: part(year),
        month: part(month),
        day: part(day),
    }
}

fn datetime_of(year: i64, month: i64, day: i64, hour: i64) -> Value {
    expression_of(
        "polars.datetime",
        json!({
            "year": integer_literal(year), "month": integer_literal(month), "day": integer_literal(day), "hour": integer_literal(hour),
        }),
    )
}

fn hours(hour: i64) -> TimeParts {
    TimeParts {
        hour: Some(part(hour)),
        ..TimeParts::default()
    }
}

fn datetime_in(year: i64, month: i64, day: i64, hour: i64) -> Box<TemporalConstant> {
    Box::new(TemporalConstant::Datetime {
        date: date_parts(year, month, day),
        time: hours(hour),
        time_unit: None,
        time_zone: None,
        ambiguous: None,
    })
}

#[test]
fn an_integer_range_asks_the_bounds_the_step_and_the_dtype_that_are_literals() {
    let range = expression_of(
        "polars.int_range",
        json!({
            "start": integer_literal(1),
            "end": integer_literal(10),
            "step": { "integer": 3 },
            "dtype": { "dtype": "Int32" },
        }),
    );
    assert_eq!(
        asked(range),
        [RangeRequest::Integer {
            start: constant(1),
            end: constant(10),
            step: Some(3),
            dtype: Some(Dtype::Int32),
        }]
    );
}

#[test]
fn an_integer_range_asks_a_bound_the_call_leaves_out_as_omitted_and_one_a_column_gives_as_dynamic()
{
    let only_an_end = expression_of("polars.int_range", json!({ "end": integer_literal(4) }));
    assert_eq!(
        asked(only_an_end),
        [RangeRequest::Integer {
            start: RangeBound::Omitted,
            end: constant(4),
            step: None,
            dtype: None,
        }]
    );
    let by_a_column = expression_of(
        "polars.int_range",
        json!({ "start": integer_literal(0), "end": column_argument("a") }),
    );
    assert_eq!(
        asked(by_a_column),
        [RangeRequest::Integer {
            start: constant(0),
            end: RangeBound::Dynamic,
            step: None,
            dtype: None,
        }]
    );
}

#[test]
fn an_integer_that_is_cast_or_followed_by_a_method_is_dynamic_and_not_a_literal() {
    let cast = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "integer": 5 }, "dtype": { "dtype": "Int8" } }),
        ),
        vec![],
    );
    let followed = expression_from(
        call("polars.lit", json!({ "value": { "integer": 5 } })),
        vec![call("Expr.abs", json!({}))],
    );
    for (probe, bound) in [("a cast", cast), ("a method after it", followed)] {
        assert_eq!(
            asked(expression_of(
                "polars.int_range",
                json!({ "start": integer_literal(0), "end": bound })
            )),
            [RangeRequest::Integer {
                start: constant(0),
                end: RangeBound::Dynamic,
                step: None,
                dtype: None,
            }],
            "{probe}"
        );
    }
}

#[test]
fn a_linear_space_asks_its_number_of_samples_and_a_repeat_its_count_and_so_do_ones_and_zeros() {
    let space = expression_of(
        "polars.linear_space",
        json!({ "start": integer_literal(0), "end": integer_literal(1), "num_samples": integer_literal(5) }),
    );
    assert_eq!(
        asked(space),
        [RangeRequest::LinearSpace {
            samples: constant(5)
        }]
    );
    let by_the_rows = expression_of(
        "polars.linear_space",
        json!({ "start": integer_literal(0), "end": integer_literal(1), "num_samples": column_argument("a") }),
    );
    assert_eq!(
        asked(by_the_rows),
        [RangeRequest::LinearSpace {
            samples: RangeBound::Dynamic
        }]
    );
    let repeat = expression_of(
        "polars.repeat",
        json!({ "value": integer_literal(7), "n": integer_literal(4) }),
    );
    assert_eq!(asked(repeat), [RangeRequest::Repeat { count: constant(4) }]);
    // The ones and the zeros are a repeat of one value, and ask the same of their count.
    for entry in ["polars.ones", "polars.zeros"] {
        let made = expression_of(entry, json!({ "n": integer_literal(4) }));
        assert_eq!(
            asked(made),
            [RangeRequest::Repeat { count: constant(4) }],
            "{entry}"
        );
        let by_the_rows = expression_of(entry, json!({ "n": column_argument("a") }));
        assert_eq!(
            asked(by_the_rows),
            [RangeRequest::Repeat {
                count: RangeBound::Dynamic
            }],
            "{entry}"
        );
    }
}

#[test]
fn a_date_range_asks_its_dates_interval_and_closure_as_authored() {
    let range = expression_of(
        "polars.date_range",
        json!({
            "start": date_of(2024, 1, 1),
            "end": date_of(2024, 1, 5),
            "interval": { "duration": "2d" },
            "closed": { "choice": "left" },
        }),
    );
    let date = |day| Box::new(TemporalConstant::Date(date_parts(2024, 1, day)));
    assert_eq!(
        asked(range),
        [RangeRequest::Date(TemporalRange {
            start: RangeBound::Constant(date(1)),
            end: RangeBound::Constant(date(5)),
            interval: Some("2d".to_owned()),
            closed: Some(RangeClosed::Left),
            eager: false,
            for_each_row: false,
        })]
    );
}

#[test]
fn a_datetime_range_asks_its_datetimes_and_its_tick_unit_as_authored() {
    let range = expression_of(
        "polars.datetime_range",
        json!({
            "start": datetime_of(2024, 3, 1, 9),
            "end": datetime_of(2024, 3, 1, 17),
            "interval": { "duration": "1h" },
            "closed": { "choice": "none" },
            "time_unit": { "choice": "ms" },
        }),
    );
    assert_eq!(
        asked(range),
        [RangeRequest::Datetime {
            range: TemporalRange {
                start: RangeBound::Constant(datetime_in(2024, 3, 1, 9)),
                end: RangeBound::Constant(datetime_in(2024, 3, 1, 17)),
                interval: Some("1h".to_owned()),
                closed: Some(RangeClosed::None),
                eager: false,
                for_each_row: false,
            },
            time_unit: Some(TimeUnit::Milliseconds),
            time_zone: None,
        }]
    );
}

#[test]
fn a_time_range_asks_its_times_and_one_bound_of_a_column_is_dynamic() {
    let time = |hour| expression_of("polars.time", json!({ "hour": integer_literal(hour) }));
    let range = expression_of(
        "polars.time_range",
        json!({ "start": time(8), "end": column_argument("a"), "interval": { "duration": "30m" } }),
    );
    assert_eq!(
        asked(range),
        [RangeRequest::Time(TemporalRange {
            start: RangeBound::Constant(Box::new(TemporalConstant::Time(hours(8)))),
            end: RangeBound::Dynamic,
            interval: Some("30m".to_owned()),
            closed: None,
            eager: false,
            for_each_row: false,
        })]
    );
}

#[test]
fn a_call_that_is_not_a_range_asks_no_range_question() {
    let literal = expression_of("polars.lit", json!({ "value": { "integer": 5 } }));
    assert_eq!(asked(literal), []);
}

/// A `Datetime` on 2024-03-01 that also says `parts`, such as its tick unit, zone or ambiguity.
fn datetime_made_of(parts: Value) -> Value {
    let mut arguments = json!({ "year": integer_literal(2024), "month": integer_literal(3), "day": integer_literal(1) });
    for (name, value) in parts.as_object().expect("a map of arguments") {
        arguments[name] = value.clone();
    }
    expression_of("polars.datetime", arguments)
}

/// The `Datetime` of 2024-03-01 as the request holds it, with what the author said of it.
fn plain_datetime(
    time_unit: Option<TimeUnit>,
    time_zone: Option<&str>,
    ambiguous: Option<RangeAmbiguity>,
) -> Box<TemporalConstant> {
    Box::new(TemporalConstant::Datetime {
        date: date_parts(2024, 3, 1),
        time: TimeParts::default(),
        time_unit,
        time_zone: time_zone.map(str::to_owned),
        ambiguous,
    })
}

/// The first bound of a range of datetimes, as the request asks it.
fn start_bound_of(request: &RangeRequest) -> &RangeBound<Box<TemporalConstant>> {
    match request {
        RangeRequest::Datetime { range, .. } => &range.start,
        other => panic!("a datetime range was asked, not {other:?}"),
    }
}

#[test]
fn a_datetime_asks_its_tick_unit_zone_and_ambiguity_as_authored() {
    for (word, unit) in [
        ("ns", TimeUnit::Nanoseconds),
        ("us", TimeUnit::Microseconds),
        ("ms", TimeUnit::Milliseconds),
    ] {
        let datetime = datetime_made_of(json!({ "time_unit": { "choice": word } }));
        let range = expression_of(
            "polars.datetime_range",
            json!({ "start": datetime, "end": datetime_of(2024, 3, 2, 0) }),
        );
        let requests = asked(range);
        assert_eq!(requests.len(), 1, "{word}");
        assert_eq!(
            start_bound_of(&requests[0]),
            &RangeBound::Constant(plain_datetime(Some(unit), None, None)),
            "{word}"
        );
    }
    for (word, ambiguity) in [
        ("raise", RangeAmbiguity::Raise),
        ("earliest", RangeAmbiguity::Earliest),
        ("latest", RangeAmbiguity::Latest),
        ("null", RangeAmbiguity::Null),
    ] {
        let datetime = datetime_made_of(json!({
            "time_zone": { "time_zone": "UTC" },
            "ambiguous": { "choice": word },
        }));
        let range = expression_of(
            "polars.datetime_range",
            json!({ "start": datetime, "end": datetime_of(2024, 3, 2, 0) }),
        );
        let requests = asked(range);
        assert_eq!(requests.len(), 1, "{word}");
        assert_eq!(
            start_bound_of(&requests[0]),
            &RangeBound::Constant(plain_datetime(None, Some("UTC"), Some(ambiguity))),
            "{word}"
        );
    }
}

#[test]
fn a_datetime_range_asks_the_zone_it_names_and_none_when_it_names_none() {
    let bounds = json!({ "start": datetime_of(2024, 3, 1, 9), "end": datetime_of(2024, 3, 1, 17) });
    let mut named = bounds.clone();
    named["time_zone"] = json!({ "time_zone": "Asia/Tokyo" });
    let zone_of = |arguments: Value| match asked(expression_of("polars.datetime_range", arguments))
        .remove(0)
    {
        RangeRequest::Datetime { time_zone, .. } => time_zone,
        other => panic!("a datetime range was asked, not {other:?}"),
    };
    assert_eq!(zone_of(named), Some("Asia/Tokyo".to_owned()));
    assert_eq!(zone_of(bounds), None);
}

#[test]
fn a_range_asks_each_closure_as_authored_and_whether_it_runs_eagerly() {
    for (word, closed) in [
        ("both", RangeClosed::Both),
        ("left", RangeClosed::Left),
        ("right", RangeClosed::Right),
        ("none", RangeClosed::None),
    ] {
        for eager in [true, false] {
            let range = expression_of(
                "polars.date_range",
                json!({
                    "start": date_of(2024, 1, 1),
                    "end": date_of(2024, 1, 5),
                    "closed": { "choice": word },
                    "eager": { "boolean": eager },
                }),
            );
            let date = |day| Box::new(TemporalConstant::Date(date_parts(2024, 1, day)));
            assert_eq!(
                asked(range),
                [RangeRequest::Date(TemporalRange {
                    start: RangeBound::Constant(date(1)),
                    end: RangeBound::Constant(date(5)),
                    interval: None,
                    closed: Some(closed),
                    eager,
                    for_each_row: false,
                })],
                "{word}, eager {eager}"
            );
        }
    }
}

#[test]
fn a_literal_bound_asks_its_dtype_and_whether_it_allows_objects_as_authored() {
    let literal = |allow_object: Option<bool>| {
        let mut arguments =
            json!({ "value": { "string": "2024-01-01" }, "dtype": { "dtype": "Date" } });
        if let Some(allowed) = allow_object {
            arguments["allow_object"] = json!({ "boolean": allowed });
        }
        expression_from(call("polars.lit", arguments), vec![])
    };
    let constant = |allow_object| {
        RangeBound::Constant(Box::new(TemporalConstant::Literal {
            value: LiteralValue::String("2024-01-01".to_owned()),
            dtype: Some(Dtype::Date),
            allow_object,
        }))
    };
    for (given, allow_object) in [(Some(true), true), (Some(false), false), (None, false)] {
        let range = expression_of(
            "polars.date_range",
            json!({ "start": literal(given), "end": literal(Some(true)) }),
        );
        let requests = asked(range);
        let [RangeRequest::Date(range)] = &requests[..] else {
            panic!("a date range is asked once");
        };
        assert_eq!(range.start, constant(allow_object), "{given:?}");
        assert_eq!(range.end, constant(true), "{given:?}");
    }
}

/// The expression `entry` of the column or call each bound gives, with `more` arguments.
fn bounded(entry: &str, start: Value, end: Value, more: Value) -> Value {
    let mut arguments = json!({ "start": start, "end": end });
    if let Value::Object(more) = more {
        for (name, value) in more {
            arguments[name] = value;
        }
    }
    expression_of(entry, arguments)
}

#[test]
fn a_range_for_each_row_asks_its_literals_and_that_it_is_made_for_each_row() {
    let ints = |step: Value| {
        bounded(
            "polars.int_ranges",
            column_argument("a"),
            integer_literal(3),
            json!({ "step": step, "dtype": { "dtype": "Int8" } }),
        )
    };
    let asked_of_ints = |step| {
        [RangeRequest::Integer {
            start: RangeBound::Dynamic,
            end: RangeBound::Dynamic,
            step,
            dtype: Some(Dtype::Int8),
        }]
    };
    // A float step is cast to an integer, toward zero.
    let half = expression_from(
        call("polars.lit", json!({ "value": { "float": 0.5 } })),
        vec![],
    );
    assert_eq!(asked(ints(half)), asked_of_ints(Some(0)));
    assert_eq!(asked(ints(integer_literal(-2))), asked_of_ints(Some(-2)));
    assert_eq!(asked(ints(column_argument("a"))), asked_of_ints(None));
    let spaces = bounded(
        "polars.linear_spaces",
        column_argument("a"),
        column_argument("a"),
        json!({ "num_samples": integer_literal(5) }),
    );
    assert_eq!(
        asked(spaces),
        [RangeRequest::LinearSpace {
            samples: constant(5)
        }]
    );
    let date = |day| Box::new(TemporalConstant::Date(date_parts(2024, 1, day)));
    let range = TemporalRange {
        start: RangeBound::Constant(date(1)),
        end: RangeBound::Constant(date(5)),
        interval: Some("2d".to_owned()),
        closed: None,
        eager: false,
        for_each_row: true,
    };
    let interval = json!({ "interval": { "duration": "2d" } });
    let dates = |entry: &str| {
        bounded(
            entry,
            date_of(2024, 1, 1),
            date_of(2024, 1, 5),
            interval.clone(),
        )
    };
    assert_eq!(
        asked(dates("polars.date_ranges")),
        [RangeRequest::Date(range.clone())]
    );
    assert_eq!(
        asked(dates("polars.time_ranges")),
        [RangeRequest::Time(range.clone())]
    );
    assert_eq!(
        asked(dates("polars.datetime_ranges")),
        [RangeRequest::Datetime {
            range,
            time_unit: None,
            time_zone: None,
        }]
    );
}

/// What the walk says of `select(expression)` on a table of an integer `a`, a date `d` and a time
/// `t`, with the range question answered by `reply`: the rule that refuses it, if one does.
fn refused_by(
    expression: Value,
    reply: fn(&RangeRequest) -> Result<RangeCount, RangeError>,
    request: &RequestContext,
) -> Result<Option<Rule>, EngineError> {
    let engine = FixtureEngine::with_range(reply);
    let context = engine.context(request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": [expression] } }),
    )]);
    let walked = Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("a", Dtype::Int64), ("d", Dtype::Date), ("t", Dtype::Time)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )?;
    Ok(walked
        .refusal()
        .map(|refused| match refused.refusal().source() {
            RefusalSource::Rule(rule) => rule,
            other => panic!("refused by {other:?}, which is no rule"),
        }))
}

fn within_a_minute() -> RequestContext {
    RequestContext::within(std::time::Duration::from_secs(60))
}

#[test]
fn each_answer_of_the_range_question_decides_a_range_for_each_row() {
    let ranges = || {
        bounded(
            "polars.int_ranges",
            column_argument("a"),
            column_argument("a"),
            json!({}),
        )
    };
    let rule_of = |reply| refused_by(ranges(), reply, &within_a_minute()).expect("an answer");
    assert_eq!(rule_of(|_| Ok(RangeCount::Exact(3))), None);
    assert_eq!(rule_of(|_| Ok(RangeCount::Unknown)), None);
    assert_eq!(
        rule_of(|_| Err(RangeError::ZeroStep)),
        Some(Rule::RangeIsValid)
    );
    assert_eq!(
        rule_of(|_| Err(RangeError::NanosecondDatetime("out of range".to_owned()))),
        Some(Rule::NanosecondMomentIsHeld)
    );
    // An engine that cannot answer is the walk's failure, and no verdict.
    let past = RequestContext::within(std::time::Duration::ZERO);
    assert!(refused_by(ranges(), |_| Ok(RangeCount::Unknown), &past).is_err());
}

#[test]
fn an_argument_that_a_range_for_each_row_cannot_take_is_refused_by_its_rule() {
    let rule_of = |expression| {
        refused_by(expression, |_| Ok(RangeCount::Unknown), &within_a_minute()).expect("an answer")
    };
    let spaces = |samples: Value, as_array: bool| {
        bounded(
            "polars.linear_spaces",
            column_argument("a"),
            column_argument("a"),
            json!({ "num_samples": samples, "as_array": { "boolean": as_array } }),
        )
    };
    assert_eq!(
        rule_of(spaces(column_argument("a"), true)),
        Some(Rule::ArrayWidthIsALiteral)
    );
    assert_eq!(rule_of(spaces(integer_literal(2), true)), None);
    assert_eq!(rule_of(spaces(column_argument("a"), false)), None);
    // Polars reads a width of each integer dtype but `UInt128`.
    let typed = |dtype: &str| {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "integer": 2 }, "dtype": { "dtype": dtype } }),
            ),
            vec![],
        )
    };
    assert_eq!(rule_of(spaces(typed("Int128"), true)), None);
    assert_eq!(
        rule_of(spaces(typed("UInt128"), true)),
        Some(Rule::ArrayWidthIsALiteral)
    );
    assert_eq!(rule_of(spaces(typed("UInt128"), false)), None);
    // A negative literal is refused as a negative count, which the range question says.
    let negative = |request: &RangeRequest| match request {
        RangeRequest::LinearSpace {
            samples: RangeBound::Constant(samples),
        } if *samples < 0 => Err(RangeError::NegativeSamples(*samples)),
        _ => Ok(RangeCount::Unknown),
    };
    for as_array in [true, false] {
        assert_eq!(
            refused_by(
                spaces(integer_literal(-1), as_array),
                negative,
                &within_a_minute()
            )
            .expect("an answer"),
            Some(Rule::RangeIsValid),
            "{as_array}"
        );
    }
    let a_struct = expression_of(
        "polars.struct",
        json!({ "exprs": { "list": [column_argument("t")] } }),
    );
    let times =
        |start: Value| bounded("polars.time_ranges", start, column_argument("t"), json!({}));
    assert_eq!(
        rule_of(times(a_struct)),
        Some(Rule::TimeRangeBoundIsNoStruct)
    );
    assert_eq!(rule_of(times(column_argument("t"))), None);
}

#[test]
fn date_diff_is_refused_a_time_beside_a_date_and_a_calendar_unit_of_times() {
    let rule_of = |start: &str, end: &str, unit: &str| {
        let count = expression_of(
            "polars.date_diff",
            json!({
                "start": column_argument(start),
                "end": column_argument(end),
                "unit": { "choice": unit },
            }),
        );
        refused_by(count, |_| Ok(RangeCount::Unknown), &within_a_minute()).expect("an answer")
    };
    let refused = Some(Rule::DateDiffTakesDatesOrTimes);
    assert_eq!(rule_of("t", "d", "hour"), refused);
    assert_eq!(rule_of("d", "t", "hour"), refused);
    assert_eq!(rule_of("t", "t", "hour"), None);
    assert_eq!(rule_of("d", "d", "year"), None);
    assert_eq!(rule_of("t", "t", "nanosecond"), None);
}

#[test]
fn a_datetime_range_claims_the_time_unit_and_the_time_zone_of_its_bounds() {
    let tokyo = || Some("Asia/Tokyo".to_owned());
    let table = schema([
        ("ms", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ("tokyo", Dtype::Datetime(TimeUnit::Microseconds, tokyo())),
        ("date", Dtype::Date),
        (
            "tokyo_list",
            Dtype::List(Box::new(Dtype::Datetime(TimeUnit::Microseconds, tokyo()))),
        ),
    ]);
    // The dtype in full and the class that the walk claims for a range from one value of `column`,
    // taken after `before`, to the same value.
    let claimed = |column: &str, before: Vec<Value>, more: Value| {
        let request = within_a_minute();
        let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
        let context = engine.context(&request);
        let bound = || {
            let mut methods = before.clone();
            methods.push(call("Expr.first", json!({})));
            expression_from(
                call("polars.col", json!({ "name": { "columns": [column] } })),
                methods,
            )
        };
        let range = bounded("polars.datetime_range", bound(), bound(), more);
        let walked = Document::read(
            &document(vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": { "list": [range] } }),
            )]),
            TimeZonePolicy::Validate,
        )
        .expect("a document")
        .steps()[0]
            .walk(
                0,
                &table,
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("an answer");
        assert!(walked.refusal().is_none(), "{column}");
        let expression = walked
            .expressions()
            .iter()
            .min_by_key(|expression| expression.location().path().len())
            .expect("an expression");
        let result = expression.calls()[0]
            .verdict()
            .and_then(|verdict| verdict.allowance())
            .and_then(|allowance| allowance.result())
            .expect("the walk says what the range gives");
        (result.dtype().cloned(), result.class())
    };
    let datetime = |unit, zone| Some(Dtype::Datetime(unit, zone));
    assert_eq!(
        claimed("ms", vec![], json!({})).0,
        datetime(TimeUnit::Milliseconds, None)
    );
    assert_eq!(
        claimed("tokyo", vec![], json!({})).0,
        datetime(TimeUnit::Microseconds, tokyo())
    );
    // Two dates count in microseconds, and an interval that says `ns` in nanoseconds.
    assert_eq!(
        claimed("date", vec![], json!({})).0,
        datetime(TimeUnit::Microseconds, None)
    );
    assert_eq!(
        claimed("ms", vec![], json!({ "interval": { "duration": "1NS" } })).0,
        datetime(TimeUnit::Nanoseconds, None)
    );
    // The first of a list of `Datetime` values in Tokyo is in a zone that the walk does not
    // follow: it claims the class alone.
    assert_eq!(
        claimed(
            "tokyo_list",
            vec![call("Expr.list.first", json!({}))],
            json!({})
        ),
        (None, Some(Representative::DatetimeZoned))
    );
}
