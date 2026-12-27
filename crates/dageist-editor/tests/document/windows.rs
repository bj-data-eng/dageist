//! A step that groups a table by windows over an index column: what the walk refuses of its index,
//! its durations, its keys and the names of its columns, and what it asks the engine.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::{DurationError, DurationUse, RangeCount, TemporalDtype};
use dageist_engine_contract::{
    Dtype, EngineError, InputFacts, InputLiteral, Inputs, RefusalSource, Schema, Segment, TimeUnit,
    TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, expression_from,
    grouping, integer_literal, many, schema, step, string_literal,
};

fn index(name: &str) -> Value {
    json!({ "columns": [name] })
}

fn duration(text: &str) -> Value {
    json!({ "duration": text })
}

fn agg(aggs: Vec<Value>) -> Value {
    call("LazyGroupBy.agg", json!({ "aggs": many(aggs) }))
}

/// The step `group_by_dynamic` over `arguments`, finished by the sum of `v`.
fn dynamic(arguments: Value) -> Value {
    json!({
        "id": "w",
        "call": call("LazyFrame.group_by_dynamic", arguments),
        "methods": [agg(vec![col_then("v", vec![call("Expr.sum", json!({}))])])],
    })
}

/// The step `rolling` over `arguments`, finished by the sum of `v`.
fn rolling(arguments: Value) -> Value {
    rolling_of(
        arguments,
        vec![col_then("v", vec![call("Expr.sum", json!({}))])],
    )
}

fn rolling_of(arguments: Value, aggs: Vec<Value>) -> Value {
    json!({
        "id": "w",
        "call": call("LazyFrame.rolling", arguments),
        "methods": [agg(aggs)],
    })
}

fn walked_by(
    engine: &FixtureEngine,
    step: Value,
) -> Result<Walk, dageist_engine_contract::EngineError> {
    let table = schema([
        ("i", Dtype::Int64),
        ("d", Dtype::Date),
        ("t", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ("f", Dtype::Float64),
        ("u", Dtype::UInt32),
        ("g", Dtype::String),
        ("v", Dtype::Int64),
        ("a", Dtype::Array(Box::new(Dtype::Int64), 2)),
    ]);
    let text = document(vec![step]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let inputs = Inputs::new();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    document.steps()[0].walk(
        0,
        &table,
        &inputs.facts(context.engine, context.request),
        context.questions(),
    )
}

/// What the walk refuses the step with, as the rule and the parameter or method it is at, where
/// the engine answers every duration question with `reply`.
fn rule_of_with(
    reply: fn(&str, DurationUse, &TemporalDtype) -> Result<(), DurationError>,
    step: Value,
) -> Option<(String, Vec<Segment>)> {
    let walk = walked_by(&FixtureEngine::with_duration(reply), step).expect("answers");
    walk.refusal().map(|found| {
        let name = match found.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        };
        let way = found.location().path().to_vec();
        (name, way)
    })
}

fn taken(_: &str, _: DurationUse, _: &TemporalDtype) -> Result<(), DurationError> {
    Ok(())
}

fn rule_of(step: Value) -> Option<(String, Vec<Segment>)> {
    rule_of_with(taken, step)
}

fn at(rule: &str, way: &[Segment]) -> Option<(String, Vec<Segment>)> {
    Some((rule.to_owned(), way.to_vec()))
}

fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

#[test]
fn the_index_of_a_rolling_is_one_column_of_a_date_a_datetime_or_an_integer() {
    let over = |column: &str| {
        rule_of(rolling(
            json!({ "index_column": index(column), "period": duration("2i") }),
        ))
    };
    for name in ["i", "d", "t", "u"] {
        assert_eq!(over(name), None, "{name}");
    }
    let pattern = at("window-index-is-a-column", &[parameter("index_column")]);
    assert_eq!(over("*"), pattern);
    assert_eq!(over("^i$"), pattern);
    assert_eq!(over("z"), pattern);
    for name in ["f", "g"] {
        assert_eq!(
            over(name),
            at(
                "window-index-is-a-date-or-integer",
                &[parameter("index_column")]
            ),
            "{name}"
        );
    }
}

/// The reply that refuses the `offset` of `rolling`, on the dtype `Date` alone.
fn offset_of_dates_refused(
    text: &str,
    using: DurationUse,
    on: &TemporalDtype,
) -> Result<(), DurationError> {
    assert_eq!(*on, TemporalDtype::Date);
    match using {
        DurationUse::RollingPeriod => Ok(()),
        DurationUse::RollingOffset => Err(DurationError::new(format!("{text} refused"))),
        other => panic!("asked of {other:?}"),
    }
}

/// The reply that refuses a `period` on an integer index, and takes nothing else.
fn counted_period_refused(
    _: &str,
    using: DurationUse,
    on: &TemporalDtype,
) -> Result<(), DurationError> {
    assert_eq!(*on, TemporalDtype::Counted);
    assert_eq!(using, DurationUse::RollingPeriod);
    Err(DurationError::new("refused".to_owned()))
}

#[test]
fn each_duration_of_a_rolling_is_asked_on_the_dtype_of_its_index() {
    let given = |arguments: Value| rolling(arguments);
    let invalid = |way: &str| at("duration-is-valid", &[parameter(way)]);
    assert_eq!(
        rule_of_with(
            offset_of_dates_refused,
            given(
                json!({ "index_column": index("d"), "period": duration("2d"), "offset": duration("1d") })
            ),
        ),
        invalid("offset")
    );
    // Without an `offset` the negated `period` is asked of, and refused at `period`.
    let walk = walked_by(
        &FixtureEngine::with_duration(offset_of_dates_refused),
        given(json!({ "index_column": index("d"), "period": duration("2d") })),
    )
    .expect("answers");
    let refused = walk.refusal().expect("refused");
    assert_eq!(refused.location().path(), [parameter("period")]);
    assert!(
        refused.refusal().reason().ends_with("-2d refused"),
        "{}",
        refused.refusal().reason()
    );
    assert_eq!(
        rule_of_with(
            counted_period_refused,
            given(json!({ "index_column": index("i"), "period": duration("2i") })),
        ),
        invalid("period")
    );
    let failed = walked_by(
        &FixtureEngine::with_failing_duration(),
        given(json!({ "index_column": index("i"), "period": duration("2i") })),
    );
    assert!(failed.is_err());
}

#[test]
fn a_key_beside_the_index_gives_one_value_for_each_row() {
    let keyed = |key: Value| {
        rule_of(rolling(
            json!({ "index_column": index("i"), "period": duration("2i"), "group_by": many(vec![key]) }),
        ))
    };
    assert_eq!(keyed(column_argument("g")), None);
    let refused = at(
        "window-key-gives-each-row-a-value",
        &[parameter("group_by"), Segment::Item(0)],
    );
    assert_eq!(keyed(integer_literal(1)), refused);
    assert_eq!(
        keyed(col_then("g", vec![call("Expr.head", json!({}))])),
        refused
    );
    assert_eq!(
        keyed(col_then("g", vec![call("Expr.first", json!({}))])),
        refused
    );
    // A scalar is known where its dtype is not: the `List` of an `Array` is of no class.
    assert_eq!(
        keyed(col_then("a", vec![call("Expr.implode", json!({}))])),
        refused
    );
}

#[test]
fn the_columns_of_a_rolling_have_distinct_names() {
    let of = |arguments: Value, aggs: Vec<Value>| rule_of(rolling_of(arguments, aggs));
    let given = json!({ "index_column": index("i"), "period": duration("2i") });
    let twice = at(
        "grouped-names-are-distinct",
        &[Segment::Method(0), parameter("aggs"), Segment::Item(0)],
    );
    assert_eq!(of(given.clone(), vec![column_argument("i")]), twice);
    // `*` leaves the index column out, as it leaves the keys out.
    let all = json!({ "expression": { "root": call("polars.all", json!({})), "methods": [] } });
    assert_eq!(of(given.clone(), vec![all]), None);
    let mut keyed = given;
    keyed["group_by"] = many(vec![column_argument("i")]);
    assert_eq!(
        of(keyed, vec![column_argument("v")]),
        at("grouped-names-are-distinct", &[parameter("index_column")])
    );
}

#[test]
fn a_rolling_without_keys_is_walked_as_a_group_by_with_a_key() {
    // A literal that `replace` is given a value of each row beside: a group by of no key is one
    // group, where Polars takes it, and a window is a group, where it refuses it.
    let replaced = col_then_literal();
    let by_nothing = rule_of(grouping("g", json!({}), vec![agg(vec![replaced.clone()])]));
    assert_eq!(by_nothing, None);
    let over = rule_of(rolling_of(
        json!({ "index_column": index("i"), "period": duration("2i") }),
        vec![replaced],
    ));
    assert_eq!(
        over.map(|(rule, _)| rule),
        Some("literal-beside-values-in-a-group".to_owned())
    );
}

/// `lit(10).replace(col("v"), col("v"))`.
fn col_then_literal() -> Value {
    json!({ "expression": {
        "root": call("polars.lit", json!({ "value": { "integer": 10 } })),
        "methods": [call("Expr.replace", json!({ "old": column_argument("v"), "new": column_argument("v") }))],
    } })
}

#[test]
fn a_step_of_a_rolling_that_holds_no_grouping_call_is_refused() {
    let text = document(vec![step(
        "w",
        "LazyFrame.rolling",
        json!({ "index_column": index("i"), "period": duration("2i") }),
    )]);
    let refused = Document::read(&text, TimeZonePolicy::Validate).expect_err("unfinished");
    assert!(
        refused
            .to_string()
            .contains("finish the grouping with `agg`"),
        "{refused}"
    );
}

#[test]
fn the_index_of_a_group_by_dynamic_is_signed_and_a_weekday_needs_a_date() {
    let over = |column: &str, start_by: &str| {
        rule_of(dynamic(json!({
            "index_column": index(column),
            "every": duration("2i"),
            "start_by": { "choice": start_by },
        })))
    };
    for name in ["i", "d", "t"] {
        assert_eq!(over(name, "datapoint"), None, "{name}");
    }
    for name in ["u", "f"] {
        assert_eq!(
            over(name, "datapoint"),
            at(
                "window-index-is-a-date-or-integer",
                &[parameter("index_column")]
            )
        );
    }
    for name in ["d", "t"] {
        assert_eq!(over(name, "monday"), None, "{name}");
    }
    assert_eq!(over("i", "window"), None);
    assert_eq!(
        over("i", "monday"),
        at("weekday-start-needs-a-date", &[parameter("start_by")])
    );
}

#[test]
fn the_every_of_a_group_by_dynamic_is_asked_with_whether_it_aligns() {
    fn reply(_: &str, using: DurationUse, _: &TemporalDtype) -> Result<(), DurationError> {
        match using {
            DurationUse::DynamicEvery { aligned: true } => {
                Err(DurationError::new("aligned".to_owned()))
            }
            DurationUse::DynamicEvery { aligned: false } => {
                Err(DurationError::new("not aligned".to_owned()))
            }
            _ => Ok(()),
        }
    }
    let refused = |start_by: Option<&str>| {
        let mut given = json!({ "index_column": index("d"), "every": duration("2d") });
        if let Some(word) = start_by {
            given["start_by"] = json!({ "choice": word });
        }
        let walk =
            walked_by(&FixtureEngine::with_duration(reply), dynamic(given)).expect("answers");
        walk.refusal().expect("a refusal").refusal().to_string()
    };
    assert!(refused(None).contains("aligned"), "{}", refused(None));
    assert!(!refused(None).contains("not aligned"));
    assert!(refused(Some("window")).contains("aligned"));
    assert!(!refused(Some("window")).contains("not aligned"));
    assert!(refused(Some("datapoint")).contains("not aligned"));
    assert!(refused(Some("monday")).contains("not aligned"));
}

/// `when(predicates).then(statement)`, with the calls of `then` after it.
fn when_then(predicate: Value, statement: Value, then: Vec<Value>) -> Value {
    let mut methods = vec![call("When.then", json!({ "statement": statement }))];
    methods.extend(then);
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        methods,
    )
}

fn boolean_literal() -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": true } })),
        Vec::new(),
    )
}

#[test]
fn a_condition_of_scalars_without_otherwise_is_a_scalar_key_of_a_window_grouping() {
    let keyed = |key: Value| {
        rule_of(rolling(
            json!({ "index_column": index("i"), "period": duration("2i"), "group_by": many(vec![key]) }),
        ))
    };
    let refused = at(
        "window-key-gives-each-row-a-value",
        &[parameter("group_by"), Segment::Item(0)],
    );
    let one = || integer_literal(1);
    for key in [
        when_then(boolean_literal(), one(), Vec::new()),
        when_then(
            col_then(
                "v",
                vec![
                    call("Expr.sum", json!({})),
                    call("Expr.gt", json!({ "other": one() })),
                ],
            ),
            col_then("g", vec![call("Expr.first", json!({}))]),
            Vec::new(),
        ),
        when_then(
            boolean_literal(),
            one(),
            vec![
                call(
                    "Then.when",
                    json!({ "predicates": many(vec![boolean_literal()]) }),
                ),
                call("ChainedWhen.then", json!({ "statement": one() })),
            ],
        ),
    ] {
        assert_eq!(keyed(key.clone()), refused, "{key}");
    }
    // A predicate or a value of each row gives the rows.
    let of_the_index = col_then("i", vec![call("Expr.gt", json!({ "other": one() }))]);
    assert_eq!(keyed(when_then(of_the_index, one(), Vec::new())), None);
    assert_eq!(
        keyed(when_then(
            boolean_literal(),
            column_argument("g"),
            Vec::new()
        )),
        None
    );
    // A group by broadcasts a scalar key.
    assert_eq!(
        rule_of(grouping(
            "g",
            json!({ "by": many(vec![when_then(boolean_literal(), one(), Vec::new())]) }),
            vec![agg(vec![column_argument("v")])],
        )),
        None
    );
}

#[test]
fn a_condition_with_a_constraint_gives_each_row_a_value_in_a_window_key() {
    // A constraint compares a column with its value, so the predicate is as long as the table.
    // Python Polars 2.2.0 takes each of these as a key of `rolling` and of `group_by_dynamic`.
    let keyed = |key: Value| {
        rule_of(rolling(
            json!({ "index_column": index("i"), "period": duration("2i"), "group_by": many(vec![key]) }),
        ))
    };
    let one = || integer_literal(1);
    let constraints = || json!({ "pairs": [[{ "columns": ["v"] }, one()]] });
    let then = || call("When.then", json!({ "statement": one() }));
    let first = expression_from(
        call("polars.when", json!({ "constraints": constraints() })),
        vec![then()],
    );
    let ended = expression_from(
        call("polars.when", json!({ "constraints": constraints() })),
        vec![
            then(),
            call("Then.otherwise", json!({ "statement": one() })),
        ],
    );
    let chained = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![boolean_literal()]) }),
        ),
        vec![
            then(),
            call("Then.when", json!({ "constraints": constraints() })),
            call("ChainedWhen.then", json!({ "statement": one() })),
        ],
    );
    for key in [first, ended, chained] {
        assert_eq!(keyed(key.clone()), None, "{key}");
    }
}

/// The function `entry` with the arguments `arguments`, followed by `then`.
fn root_of(entry: &str, arguments: Value, then: Vec<Value>) -> Value {
    expression_from(call(entry, arguments), then)
}

/// `format` of the values of `parts`, each at a place of its own.
fn formatted_of(parts: Vec<Value>) -> Value {
    let places = "{}".repeat(parts.len());
    root_of(
        "polars.format",
        json!({ "f_string": { "string": places }, "args": many(parts) }),
        Vec::new(),
    )
}

fn first_of(column: &str, then: Vec<Value>) -> Value {
    root_of(
        "polars.first",
        json!({ "columns": many(vec![json!({ "columns": [column] })]) }),
        then,
    )
}

fn head_of(column: &str, n: i64) -> Value {
    col_then(
        column,
        vec![call("Expr.head", json!({ "n": integer_literal(n) }))],
    )
}

/// The first two values of `v` added to `w`, which the walk refuses: two counts that do not meet.
fn two_counts_added(then: Vec<Value>) -> Value {
    let mut methods = vec![
        call("Expr.head", json!({ "n": integer_literal(2) })),
        call("Expr.add", json!({ "other": column_argument("w") })),
    ];
    methods.extend(then);
    col_then("v", methods)
}

#[test]
fn a_key_that_holds_a_function_given_a_value_of_no_known_dtype_is_refused_no_length() {
    let over =
        |partition_by: Vec<Value>| call("Expr.over", json!({ "partition_by": many(partition_by) }));
    let a_date = root_of(
        "polars.lit",
        json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Date" } }),
        vec![
            call("Expr.dt.replace", json!({ "month": column_argument("v") })),
            over(vec![column_argument("w")]),
        ],
    );
    let above_one = col_then(
        "v",
        vec![
            call("Expr.head", json!({ "n": integer_literal(2) })),
            call("Expr.gt", json!({ "other": integer_literal(1) })),
        ],
    );
    // Each of these holds a length or a count that a rule refuses.
    let refused_alone = [
        // Two values of a function that broadcasts do not meet.
        (
            "values-meet-in-count",
            formatted_of(vec![head_of("v", 2), column_argument("w")]),
        ),
        // Two values of a method do not meet.
        ("values-meet-in-count", two_counts_added(Vec::new())),
        // `item` of no value.
        (
            "item-takes-one-value",
            col_then(
                "v",
                vec![
                    call("Expr.head", json!({ "n": integer_literal(0) })),
                    call("Expr.item", json!({})),
                ],
            ),
        ),
        // A window over a count.
        (
            "window-input-is-not-counted",
            col_then(
                "v",
                vec![
                    call("Expr.head", json!({ "n": integer_literal(2) })),
                    over(vec![column_argument("w")]),
                ],
            ),
        ),
        // A window over a value that a method took of a scalar.
        (
            "window-input-is-not-counted",
            col_then(
                "v",
                vec![
                    call("Expr.first", json!({})),
                    call("Expr.head", json!({ "n": integer_literal(1) })),
                    over(vec![column_argument("w")]),
                ],
            ),
        ),
        // A window over a value of one row that a part widened.
        ("window-input-is-not-widened", a_date),
        // The predicate and the value of a condition do not meet.
        (
            "values-meet-in-count",
            when_then(above_one, column_argument("w"), Vec::new()),
        ),
        // More values to replace by than values that are replaced.
        (
            "replacement-values-match-in-number",
            col_then(
                "v",
                vec![call(
                    "Expr.replace",
                    json!({ "old": integer_literal(1), "new": column_argument("w") }),
                )],
            ),
        ),
        // The values that a replacement lists and gives are of two numbers.
        (
            "values-meet-in-count",
            col_then(
                "v",
                vec![call(
                    "Expr.replace",
                    json!({ "old": head_of("w", 2), "new": column_argument("v") }),
                )],
            ),
        ),
        // The key of the values is not as long as they are.
        (
            "key-matches-the-values",
            col_then(
                "v",
                vec![call(
                    "Expr.ewm_mean_by",
                    json!({ "by": first_of("i", Vec::new()), "half_life": duration("2i") }),
                )],
            ),
        ),
        // A parameter that takes one value, of a method and of a range.
        (
            "parameter-takes-one-value",
            col_then(
                "v",
                vec![call("Expr.shift", json!({ "n": column_argument("w") }))],
            ),
        ),
        (
            "parameter-takes-one-value",
            col_then(
                "v",
                vec![call(
                    "Expr.gather",
                    json!({ "indices": root_of(
                        "polars.int_range",
                        json!({ "start": integer_literal(0), "end": column_argument("w") }),
                        Vec::new(),
                    ) }),
                )],
            ),
        ),
        // A count where a partition of a window takes none.
        (
            "Polars(Execution)",
            col_then(
                "v",
                vec![call("Expr.first", json!({})), over(vec![head_of("w", 2)])],
            ),
        ),
    ];
    for (rule, key) in refused_alone {
        let beside = |other: &str| formatted_of(vec![first_of(other, Vec::new()), key.clone()]);
        assert_eq!(
            walked_keys(vec![beside("v")]).0.as_deref(),
            Some(rule),
            "{key}"
        );
        assert_eq!(walked_keys(vec![beside("c")]), (None, true), "{key}");
    }
    // The call that the walk would refuse is itself given the value.
    let given = formatted_of(vec![
        first_of("c", Vec::new()),
        head_of("v", 2),
        column_argument("w"),
    ]);
    assert_eq!(walked_keys(vec![given]), (None, true));
}

#[test]
fn a_key_that_holds_a_method_given_a_value_of_no_known_dtype_is_refused_no_length() {
    let compared = |with: &str| {
        two_counts_added(vec![call(
            "Expr.eq",
            json!({ "other": first_of(with, Vec::new()) }),
        )])
    };
    assert!(walked_keys(vec![compared("v")]).0.is_some());
    assert_eq!(walked_keys(vec![compared("c")]), (None, true));
    // The values of a `then` and of an `otherwise` are arguments of their methods.
    let predicate = || {
        two_counts_added(vec![call(
            "Expr.gt",
            json!({ "other": integer_literal(0) }),
        )])
    };
    let then = |value: &str| when_then(predicate(), column_argument(value), Vec::new());
    let otherwise = |value: &str| {
        when_then(
            predicate(),
            integer_literal(1),
            vec![call(
                "Then.otherwise",
                json!({ "statement": column_argument(value) }),
            )],
        )
    };
    let keys: [&dyn Fn(&str) -> Value; 2] = [&then, &otherwise];
    for key in keys {
        assert!(walked_keys(vec![key("v")]).0.is_some());
        assert_eq!(walked_keys(vec![key("c")]), (None, true));
    }
}

#[test]
fn the_walk_says_why_at_the_first_call_whose_length_it_does_not_read() {
    // The counts that do not meet stand before the call that is given the value.
    let key = two_counts_added(vec![call(
        "Expr.eq",
        json!({ "other": first_of("c", Vec::new()) }),
    )]);
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let inputs = Inputs::new();
    let walk = walk_of_window_keys(vec![key], &inputs.facts(context.engine, context.request));
    let said = walk.not_known().expect("the walk cannot tell");
    assert!(
        said.contains("how many values a call gives is not known"),
        "{said}"
    );
}

#[test]
fn a_call_after_a_refused_one_leaves_its_window_key_to_polars() {
    // The counts that do not meet stand before the only call on a value of no known dtype.
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let followed = |dtype: &str| two_counts_added(vec![cast(dtype), call("Expr.abs", json!({}))]);
    assert_eq!(
        walked_keys(vec![followed("Int32")]).0.as_deref(),
        Some("values-meet-in-count")
    );
    assert_eq!(
        walked_keys(vec![followed("List(List(Int64))")]),
        (None, true)
    );
}

#[test]
fn a_condition_of_no_known_predicate_dtype_is_no_scalar_that_a_count_rule_reads() {
    // Python Polars 2.2.0 takes each of these as a key of `rolling`: the condition gives a value
    // for each row.
    let condition = |of: Value| {
        when_then(
            of,
            col_then("i", vec![call("Expr.first", json!({}))]),
            Vec::new(),
        )
    };
    let not_null = |name: &str| col_then(name, vec![call("Expr.is_not_null", json!({}))]);
    let weighted = |receiver: Value| {
        call(
            "Expr.ewm_mean_by",
            json!({ "by": receiver, "half_life": duration("2i") }),
        )
    };
    let summed = |name: &str| {
        col_then(
            "w",
            vec![
                call("Expr.first", json!({})),
                call("Expr.add", json!({ "other": condition(not_null(name)) })),
            ],
        )
    };
    let direct = col_then("v", vec![weighted(condition(not_null("c")))]);
    let as_the_key = col_then("v", vec![weighted(summed("c"))]);
    let as_the_values = {
        let mut key = summed("c");
        key["expression"]["methods"]
            .as_array_mut()
            .expect("methods")
            .push(weighted(column_argument("i")));
        key
    };
    for key in [direct, as_the_key, as_the_values] {
        assert_eq!(walked_keys(vec![key.clone()]), (None, true), "{key}");
    }
}

#[test]
fn a_value_made_of_a_call_with_a_value_of_no_known_dtype_is_no_column_that_a_parameter_refuses() {
    // Python Polars 2.2.0 takes it: the comparison is one value, and so is the string of it.
    let compared = col_then(
        "s",
        vec![
            call("Expr.first", json!({})),
            call("Expr.eq", json!({ "other": first_of("c", Vec::new()) })),
        ],
    );
    let key = col_then(
        "s",
        vec![call(
            "Expr.shift",
            json!({ "n": integer_literal(1), "fill_value": formatted_of(vec![compared]) }),
        )],
    );
    assert_eq!(walked_keys(vec![key]), (None, true));
}

#[test]
fn a_call_given_a_connected_input_of_no_class_leaves_its_window_key_to_polars() {
    struct OfNoClass(Dtype);
    impl InputFacts for OfNoClass {
        fn literal(&self, name: &str) -> Option<InputLiteral<'_>> {
            (name == "x").then_some(InputLiteral::Value(&self.0))
        }
        fn table_schema(&self, _: &str) -> Result<Option<Schema>, EngineError> {
            Ok(None)
        }
    }
    let connected = OfNoClass(Dtype::Unclassified {
        name: "cat".to_owned(),
        display: "cat".to_owned(),
    });
    let input = json!({ "expression": { "root": { "input": "x" }, "methods": [] } });
    let key = formatted_of(vec![two_counts_added(Vec::new()), input]);
    assert_eq!(walked_window_keys(vec![key], &connected), (None, true));
}

/// `filter` of `v` with the constraint that the column `column` equals `value`.
fn filtered_by_a_constraint(column: &str, value: Value) -> Value {
    let constraints = json!({ "pairs": [[{ "columns": [column] }, value]] });
    col_then(
        "v",
        vec![call("Expr.filter", json!({ "constraints": constraints }))],
    )
}

#[test]
fn a_constraint_on_a_column_of_no_known_dtype_leaves_its_window_key_to_polars() {
    // Python Polars 2.2.0 takes each of these conditions over a `Categorical` column `c` as a key
    // of `rolling` and of `group_by_dynamic`: each gives a value for each row.
    let head = || head_of("v", 1);
    let scalar = || first_of("w", Vec::new());
    let constrained =
        |column: &str| json!({ "pairs": [[{ "columns": [column] }, string_literal("a")]] });
    let predicates = || json!({ "predicates": many(vec![boolean_literal()]) });
    let then = |statement: Value| call("When.then", json!({ "statement": statement }));
    let chained_then =
        |statement: Value| call("ChainedWhen.then", json!({ "statement": statement }));
    let at_the_root = |column: &str| {
        root_of(
            "polars.when",
            json!({ "constraints": constrained(column) }),
            vec![then(head())],
        )
    };
    let after_then = |column: &str| {
        root_of(
            "polars.when",
            predicates(),
            vec![
                then(scalar()),
                call("Then.when", json!({ "constraints": constrained(column) })),
                chained_then(head()),
            ],
        )
    };
    let after_two = |column: &str| {
        root_of(
            "polars.when",
            predicates(),
            vec![
                then(scalar()),
                call("Then.when", predicates()),
                chained_then(scalar()),
                call(
                    "ChainedThen.when",
                    json!({ "constraints": constrained(column) }),
                ),
                chained_then(head()),
            ],
        )
    };
    let keys: [&dyn Fn(&str) -> Value; 3] = [&at_the_root, &after_then, &after_two];
    let walked = |column: &str| keys.map(|key| walked_keys(vec![key(column)]));
    // A column with a class is judged as before.
    let refused = (Some("window-key-gives-each-row-a-value".to_owned()), false);
    assert_eq!(walked("s"), [(); 3].map(|()| refused.clone()));
    assert_eq!(walked("c"), [(); 3].map(|()| (None, true)));

    // Every constraint of a call counts, wherever the column of no known dtype stands.
    for columns in [["s", "c"], ["c", "s"]] {
        let pairs = columns.map(|column| json!([{ "columns": [column] }, string_literal("a")]));
        let key = root_of(
            "polars.when",
            json!({ "constraints": { "pairs": pairs } }),
            vec![then(head())],
        );
        assert_eq!(walked_keys(vec![key]), (None, true), "{columns:?}");
    }
}

#[test]
fn a_filter_with_a_constraint_on_a_column_of_no_known_dtype_is_refused_no_count() {
    // The walk cannot tell the dtype of an integer literal as the value of a constraint of a
    // `filter`, and counts what the `filter` keeps.
    let numbered =
        |column: &str| walked_keys(vec![filtered_by_a_constraint(column, integer_literal(1))]);
    assert_eq!(
        numbered("v"),
        (Some("window-key-gives-each-row-a-value".to_owned()), true)
    );
    assert_eq!(numbered("c"), (None, true));
    // The tables hold no line for a constraint of a string, so the walk refuses it by the
    // structure of the call, in every context (#179).
    for column in ["s", "c"] {
        let key = filtered_by_a_constraint(column, string_literal("a"));
        assert_eq!(
            walked_keys(vec![key]),
            (Some("Structure".to_owned()), false)
        );
    }
}

#[test]
fn a_count_in_a_key_that_is_left_to_polars_is_not_met_with_the_other_keys() {
    // The first key is a count to the walk, which leaves a value of no known dtype out of it.
    let counted = |other: &str| formatted_of(vec![first_of(other, Vec::new()), head_of("s", 1)]);
    assert_eq!(
        walked_keys(vec![counted("s"), column_argument("v")])
            .0
            .as_deref(),
        Some("window-key-gives-each-row-a-value")
    );
    assert_eq!(
        walked_keys(vec![counted("c"), column_argument("v")]),
        (None, true)
    );
}

#[test]
fn a_constrained_condition_of_scalar_values_is_a_scalar_in_a_group() {
    // The walk takes it for one value in a `having`, though Python Polars 2.2.0 refuses it at
    // execution, as the constraint compares a column.
    let constraints = json!({ "pairs": [[{ "columns": ["v"] }, integer_literal(1)]] });
    let condition = root_of(
        "polars.when",
        json!({ "constraints": constraints }),
        vec![call("When.then", json!({ "statement": boolean_literal() }))],
    );
    let having = call(
        "LazyGroupBy.having",
        json!({ "predicates": many(vec![condition]) }),
    );
    assert_eq!(
        rule_of(grouping(
            "g",
            json!({ "by": many(vec![column_argument("g")]) }),
            vec![having, agg(vec![column_argument("v")])],
        )),
        None
    );
}

#[test]
fn a_key_of_several_columns_is_no_column_that_every_column_is_aggregated_of() {
    let finished = |key: Value, call_of: &str| {
        let step = json!({
            "id": "w",
            "call": call("LazyFrame.rolling", json!({ "index_column": index("i"), "period": duration("2i"), "group_by": many(vec![key]) })),
            "methods": [call(call_of, json!({}))],
        });
        rule_of(step)
    };
    let both = || json!({ "expression": { "root": call("polars.col", json!({ "name": { "columns": ["g", "v"] } })), "methods": [] } });
    for call_of in ["LazyGroupBy.sum", "LazyGroupBy.first", "LazyGroupBy.all"] {
        let walked = finished(both(), call_of);
        assert_ne!(
            walked.map(|(rule, _)| rule),
            Some("grouped-names-are-distinct".to_owned()),
            "{call_of}"
        );
    }
}

/// The walk of a `rolling` with the keys `keys`, on a table whose columns `c`, `d` and `l` are of
/// dtypes that the walk has no class for, beside the inputs `connected`.
fn walk_of_window_keys(keys: Vec<Value>, connected: &dyn InputFacts) -> Walk {
    // The aggregation is named apart from every column, so that no key takes its name.
    let total = col_then(
        "w",
        vec![
            call("Expr.sum", json!({})),
            call("Expr.alias", json!({ "name": { "string": "total" } })),
        ],
    );
    let text = document(vec![rolling_of(
        json!({ "index_column": index("i"), "period": duration("2i"), "group_by": many(keys) }),
        vec![total],
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let categorical = Dtype::Unclassified {
        name: "cat".to_owned(),
        display: "cat".to_owned(),
    };
    let table = schema([
        ("i", Dtype::Int64),
        ("v", Dtype::Int64),
        ("w", Dtype::Int64),
        ("s", Dtype::String),
        ("c", categorical.clone()),
        ("d", categorical.clone()),
        ("l", Dtype::List(Box::new(categorical))),
    ]);
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    document.steps()[0]
        .walk(0, &table, connected, context.questions())
        .expect("answers")
}

/// What the walk refuses a `rolling` with the keys `keys` with, and whether it cannot tell
/// something of it.
fn walked_window_keys(keys: Vec<Value>, connected: &dyn InputFacts) -> (Option<String>, bool) {
    let walk = walk_of_window_keys(keys, connected);
    let refused = walk.refusal().map(|found| match found.refusal().source() {
        RefusalSource::Rule(rule) => rule.name().to_owned(),
        other => format!("{other:?}"),
    });
    (refused, walk.not_known().is_some())
}

/// What [`walked_window_keys`] gives of the keys `keys` with no input connected.
fn walked_keys(keys: Vec<Value>) -> (Option<String>, bool) {
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let inputs = Inputs::new();
    walked_window_keys(keys, &inputs.facts(context.engine, context.request))
}

/// Whether the walk refuses the key `key` of a `rolling` as one that does not give one value per
/// row, and whether it cannot tell something of it.
fn walked_over_unclassed(key: Value) -> (bool, bool) {
    let (refused, not_known) = walked_keys(vec![key]);
    if let Some(rule) = &refused {
        assert_eq!(rule, "window-key-gives-each-row-a-value");
    }
    (refused.is_some(), not_known)
}

#[test]
fn a_column_of_a_bound_is_refused_where_every_column_is_aggregated() {
    let finished = |include_boundaries: bool, call_of: &str| {
        let text = document(vec![json!({
            "id": "w",
            "call": call("LazyFrame.group_by_dynamic", json!({
                "index_column": index("i"),
                "every": duration("2i"),
                "include_boundaries": { "boolean": include_boundaries },
            })),
            "methods": [call(call_of, json!({}))],
        })]);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let table = schema([("i", Dtype::Int64), ("_lower_boundary", Dtype::Int64)]);
        let engine = FixtureEngine::with_duration(taken);
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = engine.context(&request);
        let inputs = Inputs::new();
        let walk = document.steps()[0]
            .walk(
                0,
                &table,
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
            .expect("answers");
        walk.refusal().map(|found| match found.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        })
    };
    for call_of in ["LazyGroupBy.sum", "LazyGroupBy.first", "LazyGroupBy.all"] {
        assert_eq!(
            finished(true, call_of),
            Some("grouped-names-are-distinct".to_owned()),
            "{call_of}"
        );
        assert_eq!(finished(false, call_of), None, "{call_of}");
    }
}

#[test]
fn a_key_of_several_columns_leaves_the_other_columns_named_beside_the_bounds() {
    // The key names `g` and `v`, and `sum` names every other column for itself, so that the column
    // `_lower_boundary` of the table has the name of a bound of the windows. Python Polars 2.2.0
    // raises `DuplicateError` for it.
    let both = json!({ "expression": { "root": call("polars.col", json!({ "name": { "columns": ["g", "v"] } })), "methods": [] } });
    let text = document(vec![json!({
        "id": "w",
        "call": call("LazyFrame.group_by_dynamic", json!({
            "index_column": index("i"),
            "every": duration("2i"),
            "include_boundaries": { "boolean": true },
            "group_by": many(vec![both]),
        })),
        "methods": [call("LazyGroupBy.sum", json!({}))],
    })]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let table = schema([
        ("i", Dtype::Int64),
        ("g", Dtype::Int64),
        ("v", Dtype::Int64),
        ("_lower_boundary", Dtype::Int64),
    ]);
    let engine = FixtureEngine::with_duration(taken);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let inputs = Inputs::new();
    let walk = document.steps()[0]
        .walk(
            0,
            &table,
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("answers");
    assert_eq!(
        walk.refusal().map(|found| found.refusal().to_string()),
        Some(
            "The output columns of a grouping must have distinct names: keys, aggregations and, in \
             a window grouping, the index column and the bounds of the windows. Rename one with \
             `alias`. column `_lower_boundary`"
                .to_owned()
        )
    );
}

#[test]
fn a_condition_over_a_dtype_the_walk_does_not_know_is_no_known_scalar_key() {
    let one = || integer_literal(1);
    let null = || col_then("c", vec![call("Expr.is_null", json!({}))]);
    let otherwise =
        |statement: Value| vec![call("Then.otherwise", json!({ "statement": statement }))];
    for key in [
        when_then(null(), one(), Vec::new()),
        when_then(null(), one(), otherwise(one())),
        when_then(boolean_literal(), column_argument("c"), Vec::new()),
        when_then(
            boolean_literal(),
            column_argument("c"),
            otherwise(column_argument("c")),
        ),
        when_then(
            null(),
            one(),
            vec![
                call(
                    "Then.when",
                    json!({ "predicates": many(vec![boolean_literal()]) }),
                ),
                call("ChainedWhen.then", json!({ "statement": one() })),
            ],
        ),
    ] {
        assert_eq!(walked_over_unclassed(key.clone()), (false, true), "{key}");
    }
    // A condition of scalars whose dtypes the walk has is refused.
    assert!(walked_over_unclassed(when_then(boolean_literal(), one(), Vec::new())).0);
}

/// The first value of the column `c`, followed by `then`.
fn first_of_c(then: Vec<Value>) -> Value {
    expression_from(
        call(
            "polars.first",
            json!({ "columns": many(vec![json!({ "columns": ["c"] })]) }),
        ),
        then,
    )
}

#[test]
fn a_key_with_a_call_without_a_known_dtype_is_left_to_polars() {
    let with = |method: &str, arguments: Value| first_of_c(vec![call(method, arguments)]);
    let column = || column_argument("c");
    // Each of these holds a method after a receiver of no known dtype. Polars gives some of them
    // one value, which it does not broadcast beside the index.
    for key in [
        with("Expr.eq", json!({ "other": column() })),
        with(
            "Expr.sort_by",
            json!({ "by": many(vec![column_argument("v")]) }),
        ),
        with(
            "Expr.filter",
            json!({ "predicates": many(vec![column_argument("v")]) }),
        ),
        with("Expr.alias", json!({ "name": { "string": "k" } })),
        with("Expr.eq", json!({ "other": first_of_c(Vec::new()) })),
    ] {
        assert_eq!(walked_over_unclassed(key.clone()), (false, true), "{key}");
    }
    // No call follows the first value, so it is judged by its length.
    assert!(walked_over_unclassed(first_of_c(Vec::new())).0);
}

#[test]
fn a_comparison_of_a_first_or_last_value_with_a_list_or_a_column_is_left_to_polars() {
    let is_in = |other: Value| first_of_c(vec![call("Expr.is_in", json!({ "other": other }))]);
    let of_l = |method: &str, arguments: Value| col_then("l", vec![call(method, arguments)]);
    let both = root_of(
        "polars.concat_list",
        json!({ "exprs": column_argument("c"), "more_exprs": many(vec![column_argument("d")]) }),
        Vec::new(),
    );
    let last = root_of(
        "polars.last",
        json!({ "columns": many(vec![json!({ "columns": ["c"] })]) }),
        vec![call("Expr.ne", json!({ "other": column_argument("c") }))],
    );
    // Each gives a value for each row of a table of three rows.
    for key in [
        is_in(of_l("Expr.list.unique", json!({}))),
        is_in(of_l("Expr.reverse", json!({}))),
        is_in(of_l("Expr.head", json!({ "n": integer_literal(3) }))),
        is_in(both),
        last,
    ] {
        assert_eq!(walked_over_unclassed(key.clone()), (false, true), "{key}");
    }
}

#[test]
fn a_condition_without_a_known_dtype_leaves_its_key_to_polars() {
    let one = || integer_literal(1);
    let otherwise =
        |statement: Value| vec![call("Then.otherwise", json!({ "statement": statement }))];
    let of_field = |name: &str| {
        let value = expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call("Expr.alias", json!({ "name": { "string": name } }))],
        );
        expression_from(
            call("polars.struct", json!({ "exprs": many(vec![value]) })),
            Vec::new(),
        )
    };
    // The predicate has no known dtype and no call follows its root, with and without
    // `otherwise`, and the values are `Struct`s of other fields, whose supertype is not known.
    for key in [
        when_then(first_of_c(Vec::new()), one(), Vec::new()),
        when_then(first_of_c(Vec::new()), one(), otherwise(one())),
        when_then(boolean_literal(), of_field("a"), otherwise(of_field("b"))),
    ] {
        assert_eq!(walked_over_unclassed(key.clone()), (false, true), "{key}");
    }
}

#[test]
fn a_call_without_a_known_dtype_deep_in_a_key_leaves_the_key_to_polars() {
    let as_boolean = || {
        first_of_c(vec![call(
            "Expr.cast",
            json!({ "dtype": { "dtype": "Float64" } }),
        )])
    };
    // In an argument of a method: the key would be refused as a count of values.
    let of_a_method = col_then(
        "w",
        vec![call(
            "Expr.filter",
            json!({ "predicates": many(vec![as_boolean()]) }),
        )],
    );
    // In an argument of a function: the key would be refused as a scalar.
    let of_a_function = expression_from(
        call(
            "polars.corr",
            json!({ "a": as_boolean(), "b": column_argument("w") }),
        ),
        Vec::new(),
    );
    // In an operand of a condition whose predicate and value have known dtypes.
    let formatted = expression_from(
        call(
            "polars.format",
            json!({ "f_string": { "string": "{}" }, "args": many(vec![as_boolean()]) }),
        ),
        vec![call(
            "Expr.eq",
            json!({ "other": expression_from(
                call("polars.lit", json!({ "value": { "string": "1" } })),
                Vec::new(),
            ) }),
        )],
    );
    let of_a_condition = when_then(formatted, integer_literal(1), Vec::new());
    for key in [of_a_method, of_a_function, of_a_condition] {
        assert_eq!(walked_over_unclassed(key.clone()), (false, true), "{key}");
    }
}

/// What the walk refuses a `select` of `items` with, on a table of a `String` column `s`, a column
/// `v` and a column `c` of a dtype that the walk has no class for.
fn selected_over_unclassed(items: Vec<Value>) -> Option<String> {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let table = schema([
        ("s", Dtype::String),
        ("v", Dtype::Int64),
        (
            "c",
            Dtype::Unclassified {
                name: "cat".to_owned(),
                display: "cat".to_owned(),
            },
        ),
    ]);
    let engine = FixtureEngine::with_duration(taken);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let inputs = Inputs::new();
    let walk = document.steps()[0]
        .walk(
            0,
            &table,
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("answers");
    walk.refusal().map(|found| match found.refusal().source() {
        RefusalSource::Rule(rule) => rule.name().to_owned(),
        other => format!("{other:?}"),
    })
}

#[test]
fn outside_a_window_key_a_call_without_a_known_dtype_keeps_the_length_of_its_receiver() {
    let head = || {
        col_then(
            "s",
            vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
        )
    };
    // The comparison of the first value is one value, so `format` gives one, which Polars
    // compares with the two values of `head`.
    let compared = first_of_c(vec![call(
        "Expr.is_in",
        json!({ "other": column_argument("c") }),
    )]);
    let formatted = expression_from(
        call(
            "polars.format",
            json!({ "f_string": { "string": "{}" }, "args": many(vec![compared]) }),
        ),
        vec![call("Expr.eq", json!({ "other": head() }))],
    );
    assert_eq!(selected_over_unclassed(vec![formatted]), None);
    // A condition of a column is a value for each row, which Polars refuses beside `head`.
    let condition = when_then(
        first_of_c(vec![call(
            "Expr.eq",
            json!({ "other": column_argument("c") }),
        )]),
        column_argument("v"),
        Vec::new(),
    );
    assert_eq!(
        selected_over_unclassed(vec![condition, head()]),
        Some("values-meet-in-count".to_owned())
    );
}

#[test]
fn a_condition_of_identical_values_is_as_long_as_its_predicate_in_a_window_key() {
    // Python Polars 2.2.0 gives each row the value of `when(v > 1).then(1).otherwise(1)` as a key
    // beside the index, and one value where the predicate is one value.
    let keyed = |predicate: Value| {
        walked_over_unclassed(when_then(
            predicate,
            integer_literal(1),
            vec![call(
                "Then.otherwise",
                json!({ "statement": integer_literal(1) }),
            )],
        ))
        .0
    };
    assert!(!keyed(col_then(
        "v",
        vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
    )));
    assert!(keyed(boolean_literal()));
}

#[test]
fn a_condition_of_scalars_over_no_known_dtype_is_a_scalar_where_a_scalar_is_needed() {
    // Polars takes the shift of the column by the one value that the condition gives.
    let by = when_then(
        col_then(
            "c",
            vec![
                call("Expr.first", json!({})),
                call("Expr.is_null", json!({})),
            ],
        ),
        integer_literal(0),
        Vec::new(),
    );
    let key = col_then(
        "v",
        vec![
            call("Expr.shift", json!({ "n": by })),
            call("Expr.alias", json!({ "name": { "string": "k" } })),
        ],
    );
    assert!(!walked_over_unclassed(key).0);
}
