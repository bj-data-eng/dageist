//! What the walk asks the engine of a range or a repeat: the arguments a call types in, as the
//! request the engine is asked, and no value for an argument the rows decide. The engine's answer
//! to a request is held to Polars in the harness; here the engine is a fake that records each
//! request, so the editor's projection of the authored call is held on its own.

use dageist_editor::document::Document;
use dageist_engine_contract::polars::{
    DateParts, RangeAmbiguity, RangeBound, RangeClosed, RangeCount, RangeRequest, TemporalConstant,
    TemporalRange, TimeParts,
};
use dageist_engine_contract::{Dtype, Inputs, LiteralValue, TimeUnit, TimeZonePolicy};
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
const fn constant(number: i64) -> RangeBound<i64> {
    RangeBound::Constant(number)
}

/// The literal `number` that a date, a datetime or a time is made of.
fn part(number: i64) -> Box<TemporalConstant> {
    Box::new(TemporalConstant::Literal {
        value: LiteralValue::Integer(number),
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
