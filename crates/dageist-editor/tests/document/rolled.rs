//! `Expr.rolling`: what the walk refuses of its index and its durations, the context it judges the
//! receiver in, the dtype it says of the call and how many values it takes the call to give.

use dageist_catalog::allowed::{Context, Inner, Outer, Representative, ResultDtype, ResultLength};
use dageist_editor::allowed::{After, Chosen, InsertionPoint, offer};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::polars::{DurationError, DurationUse, TemporalDtype};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Scalar, ScalarValue, Segment, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_call, col_then, column_argument, document,
    enumeration, expression_from, grouping, integer_literal, many, schema, step,
};

fn lists_of_lists() -> Dtype {
    Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Int64))))
}

fn walked_by(engine: &FixtureEngine, step: Value) -> Walk {
    let table = schema([
        ("i", Dtype::Int64),
        ("d", Dtype::Date),
        ("t", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ("f", Dtype::Float64),
        ("u", Dtype::UInt32),
        ("g", Dtype::String),
        ("v", Dtype::Int64),
        ("s", Dtype::Int8),
        ("e", enumeration()),
        ("fs", Dtype::List(Box::new(Dtype::Float64))),
        ("ll", lists_of_lists()),
        (
            "llb",
            Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Binary)))),
        ),
        ("st", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
    ]);
    let text = document(vec![step]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let mut inputs = Inputs::new();
    let other = schema([("k", Dtype::Int64), ("i", Dtype::Int64)]);
    inputs
        .add_frame("other", "Other", &engine.frame(other))
        .expect("a first input");
    inputs
        .add_parameter(
            "one",
            Scalar::new(Dtype::Int64, ScalarValue::Integer(1)).expect("an integer"),
        )
        .expect("a second input");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    document.steps()[0]
        .walk(
            0,
            &table,
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

fn taken(_: &str, _: DurationUse, _: &TemporalDtype) -> Result<(), DurationError> {
    Ok(())
}

fn walked(step: Value) -> Walk {
    walked_by(&FixtureEngine::with_duration(taken), step)
}

fn select(items: Vec<Value>) -> Value {
    step("s", "LazyFrame.select", json!({ "exprs": many(items) }))
}

/// `rolling` over windows of `period` of the column `index`.
fn rolling_over(index: &str, period: &str) -> Value {
    call(
        "Expr.rolling",
        json!({
            "index_column": { "columns": [index] },
            "period": { "duration": period },
        }),
    )
}

fn rolling() -> Value {
    rolling_over("i", "2i")
}

fn method(entry: &str) -> Value {
    call(entry, json!({}))
}

fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

/// The way to a parameter of the method at `at` of the first item of a select.
fn at_method(at: usize, rest: &[Segment]) -> Vec<Segment> {
    let mut way = vec![parameter("exprs"), Segment::Item(0), Segment::Method(at)];
    way.extend_from_slice(rest);
    way
}

/// The rule that the walk refuses with, and where.
fn refused(walk: &Walk) -> Option<(String, Vec<Segment>)> {
    walk.refusal().map(|found| {
        let name = match found.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        };
        (name, found.location().path().to_vec())
    })
}

/// The first item of the select, which the walk reports after what it holds.
fn item(walk: &Walk) -> &WalkedExpression {
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == [parameter("exprs"), Segment::Item(0)])
        .expect("the first item")
}

/// The dtype that the call at `at` of the calls of the first item gives, the root being 0.
fn gives(walk: &Walk, at: usize) -> Option<Dtype> {
    item(walk).calls()[at]
        .verdict()?
        .allowance()?
        .result()?
        .dtype()
        .cloned()
}

fn listed(dtype: Dtype) -> Dtype {
    Dtype::List(Box::new(dtype))
}

#[test]
fn the_index_of_a_rolling_expression_is_one_column_of_a_date_a_datetime_or_an_integer() {
    let over = |index: &str| {
        refused(&walked(select(vec![col_then(
            "v",
            vec![rolling_over(index, "2i")],
        )])))
    };
    for name in ["i", "d", "t", "u"] {
        assert_eq!(over(name), None, "{name}");
    }
    let at = |rule: &str| Some((rule.to_owned(), at_method(0, &[parameter("index_column")])));
    for name in ["*", "^i$", "z"] {
        assert_eq!(over(name), at("window-index-is-a-column"), "{name}");
    }
    for name in ["f", "g", "e", "fs"] {
        assert_eq!(
            over(name),
            at("window-index-is-a-date-or-integer"),
            "{name}"
        );
    }
}

#[test]
fn the_index_and_the_durations_are_judged_where_the_receiver_has_no_dtype_the_walk_reads() {
    // A list of lists has no class, so the walk asks the tables of no call after it.
    let over = |index: &str| {
        refused(&walked(select(vec![col_then(
            "ll",
            vec![rolling_over(index, "2i")],
        )])))
    };
    assert_eq!(
        over("g"),
        Some((
            "window-index-is-a-date-or-integer".to_owned(),
            at_method(0, &[parameter("index_column")])
        ))
    );
    assert_eq!(over("i"), None);
}

/// A reply that refuses the `period`, on the dtype of an integer index alone.
fn no_period_of_an_integer_index(
    text: &str,
    using: DurationUse,
    on: &TemporalDtype,
) -> Result<(), DurationError> {
    if using == DurationUse::RollingPeriod && *on == TemporalDtype::Counted {
        return Err(DurationError::new(format!("`{text}` is refused")));
    }
    Ok(())
}

#[test]
fn the_durations_of_a_rolling_expression_are_asked_on_the_dtype_of_its_index() {
    let engine = FixtureEngine::with_duration(no_period_of_an_integer_index);
    let over = |receiver: &str, index: &str| {
        refused(&walked_by(
            &engine,
            select(vec![col_then(receiver, vec![rolling_over(index, "2i")])]),
        ))
    };
    let at = Some((
        "duration-is-valid".to_owned(),
        at_method(0, &[parameter("period")]),
    ));
    // The receiver is a `Date`, a list of lists and an integer: the index alone decides.
    for receiver in ["d", "ll", "v"] {
        assert_eq!(over(receiver, "i"), at, "{receiver}");
        assert_eq!(over(receiver, "d"), None, "{receiver}");
    }
}

/// A reply that refuses the `offset` alone.
fn no_offset(text: &str, using: DurationUse, _: &TemporalDtype) -> Result<(), DurationError> {
    if using == DurationUse::RollingOffset {
        return Err(DurationError::new(format!("`{text}` is refused")));
    }
    Ok(())
}

#[test]
fn an_offset_that_is_not_given_is_judged_as_the_negated_period_at_the_period() {
    let walk = walked_by(
        &FixtureEngine::with_duration(no_offset),
        select(vec![col_then("v", vec![rolling()])]),
    );
    let found = walk.refusal().expect("refused");
    assert_eq!(
        found.location().path(),
        at_method(0, &[parameter("period")])
    );
    assert!(found.refusal().reason().contains("`-2i`"), "{found:?}");
}

#[test]
fn a_column_gives_a_list_of_its_dtype_and_an_aggregation_or_a_literal_its_own_dtype() {
    let one = |root: Value, mut methods: Vec<Value>| {
        methods.push(rolling());
        let at = methods.len();
        let walk = walked(select(vec![expression_from(root, methods)]));
        assert_eq!(walk.refusal(), None);
        assert_eq!(walk.not_known(), None);
        gives(&walk, at)
    };
    assert_eq!(one(col_call("v"), vec![]), Some(listed(Dtype::Int64)));
    assert_eq!(
        one(col_call("fs"), vec![]),
        Some(listed(listed(Dtype::Float64)))
    );
    assert_eq!(one(col_call("e"), vec![]), Some(listed(enumeration())));
    assert_eq!(
        one(col_call("v"), vec![method("Expr.sum")]),
        Some(Dtype::Int64)
    );
    assert_eq!(
        one(col_call("e"), vec![method("Expr.first")]),
        Some(enumeration())
    );
    assert_eq!(
        one(col_call("fs"), vec![method("Expr.first")]),
        Some(listed(Dtype::Float64))
    );
    assert_eq!(
        one(call("polars.len", json!({})), vec![]),
        Some(Dtype::UInt32)
    );
    assert_eq!(
        one(
            call("polars.lit", json!({ "value": { "string": "a" } })),
            vec![]
        ),
        Some(Dtype::String)
    );
    // A value that is set on the graph is a scalar.
    assert_eq!(
        walked(select(vec![expression_from(
            json!({ "input": "one" }),
            vec![rolling()]
        )]))
        .expressions()
        .iter()
        .flat_map(WalkedExpression::calls)
        .last()
        .and_then(|call| call.verdict()?.allowance()?.result()?.dtype().cloned()),
        Some(Dtype::Int64)
    );
    // A column after `exclude` is a column still.
    assert_eq!(
        one(
            col_call("v"),
            vec![call(
                "Expr.exclude",
                json!({ "columns": { "columns": ["g"] } })
            )]
        ),
        Some(listed(Dtype::Int64))
    );
}

#[test]
fn another_expression_before_rolling_leaves_its_dtype_not_known() {
    for (root, methods) in [
        (col_call("v"), vec![method("Expr.abs")]),
        // After the sum, what takes some of its values is planned as a list.
        (col_call("v"), vec![method("Expr.sum"), method("Expr.head")]),
        (col_call("v"), vec![method("Expr.sum"), method("Expr.sort")]),
    ] {
        let mut methods = methods;
        methods.push(rolling());
        let at = methods.len();
        let walk = walked(select(vec![expression_from(root, methods)]));
        assert_eq!(walk.refusal(), None);
        assert_eq!(gives(&walk, at), None, "{at}");
        assert!(walk.not_known().is_some());
    }
}

#[test]
fn a_literal_that_a_rolling_gives_stays_dynamic() {
    // `lit(1).rolling(..) + s` is the `Int8` of `s`, as `lit(1) + s` is.
    let walk = walked(select(vec![expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![
            rolling(),
            call("Expr.add", json!({ "other": column_argument("s") })),
        ],
    )]));
    assert_eq!(walk.refusal(), None);
    assert_eq!(gives(&walk, 2), Some(Dtype::Int8));
}

#[test]
fn a_rolling_expression_gives_one_value_for_each_row_after_every_receiver() {
    for receiver in [
        vec![],
        vec![method("Expr.sum")],
        vec![method("Expr.head")],
        vec![method("Expr.unique")],
        vec![method("Expr.drop_nulls")],
    ] {
        let mut methods = receiver.clone();
        methods.push(rolling());
        let walk = walked(select(vec![col_then("v", methods)]));
        assert_eq!(walk.refusal(), None, "{receiver:?}");
        let Some(After::Value { result_length, .. }) = item(&walk)
            .insertion_points()
            .last()
            .copied()
            .flatten()
            .map(|point| point.after())
        else {
            // A receiver of which the walk does not tell the dtype.
            assert_eq!(item(&walk).count(), None, "{receiver:?}");
            continue;
        };
        assert_eq!(result_length, ResultLength::FrameLength, "{receiver:?}");
    }
    // Two values of a receiver beside one value for each row are no longer a count: a filter
    // takes the `Boolean` column that the call gives of them.
    let walk = walked(step(
        "s",
        "LazyFrame.filter",
        json!({ "predicates": many(vec![col_then(
            "v",
            vec![method("Expr.head"), method("Expr.sum"), rolling(), method("Expr.is_null")],
        )]) }),
    ));
    assert_eq!(walk.refusal(), None);
}

#[test]
fn the_receiver_is_judged_in_the_aggregation_context_and_what_follows_where_it_stands() {
    let walk = walked(select(vec![col_then(
        "v",
        vec![method("Expr.sum"), rolling(), method("Expr.abs")],
    )]));
    let contexts: Vec<Option<Context>> = item(&walk)
        .insertion_points()
        .iter()
        .map(|point| point.map(|point| point.context()))
        .collect();
    let aggregation = Some(Context::step(Outer::Aggregate));
    let select_item = Some(Context::step(Outer::Select));
    assert_eq!(
        contexts,
        [aggregation, aggregation, select_item, select_item]
    );
    assert_eq!(item(&walk).context(), select_item);
}

#[test]
fn the_walk_refuses_of_a_receiver_what_it_refuses_in_the_agg_of_a_grouping() {
    // The walk refuses a literal that is replaced by the values of the group in `agg`, and not in
    // a select.
    let replaced = |methods: Vec<Value>| {
        let mut all = vec![call(
            "Expr.replace",
            json!({ "old": column_argument("v"), "new": column_argument("v") }),
        )];
        all.extend(methods);
        refused(&walked(select(vec![expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            all,
        )])))
    };
    assert_eq!(replaced(vec![]), None);
    assert!(replaced(vec![rolling()]).is_some());
    // A window inside an aggregation takes an elementwise key alone.
    let windowed = |methods: Vec<Value>| {
        let key = col_then(
            "v",
            vec![
                method("Expr.sum"),
                call("Expr.add", json!({ "other": column_argument("v") })),
            ],
        );
        let mut all = vec![call(
            "Expr.over",
            json!({ "partition_by": many(vec![key]) }),
        )];
        all.extend(methods);
        refused(&walked(select(vec![col_then("v", all)])))
    };
    assert_eq!(windowed(vec![]), None);
    // The words are those of the table's line for `add` in the key of a window in `agg`.
    assert!(windowed(vec![rolling()]).is_some());
}

#[test]
fn a_window_after_a_rolling_expression_takes_what_it_gives_as_a_column() {
    // `dt.replace` of one value with a column is a value that a part widened, which `over`
    // refuses. What `rolling` gives of it is not.
    let widened = |methods: Vec<Value>| {
        let mut all = vec![
            method("Expr.first"),
            call("Expr.dt.replace", json!({ "year": column_argument("v") })),
        ];
        all.extend(methods);
        all.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![column_argument("g")]) }),
        ));
        refused(&walked(select(vec![col_then("d", all)]))).map(|(rule, _)| rule)
    };
    assert_eq!(
        widened(vec![]),
        Some("window-input-is-not-widened".to_owned())
    );
    assert_eq!(widened(vec![rolling()]), None);
}

#[test]
fn name_keep_after_a_receiver_that_reads_no_column_takes_the_name_of_the_index() {
    let walk = walked(select(vec![expression_from(
        call("polars.len", json!({})),
        vec![rolling(), method("Expr.name.keep")],
    )]));
    assert_eq!(walk.refusal(), None);
    assert_eq!(item(&walk).written_names(), Some(&["i".to_owned()][..]));
}

#[test]
fn a_pivot_aggregate_keeps_its_context_around_a_rolling_expression() {
    let walk = walked(step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["g"] },
            "on_columns": { "table": "other" },
            "index": { "columns": ["i"] },
            "values": { "columns": ["v"] },
            "aggregate_function": expression_from(
                call("polars.element", json!({})),
                vec![method("Expr.sum"), rolling()],
            ),
        }),
    ));
    let aggregate = walk
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == [parameter("aggregate_function")])
        .expect("the aggregate");
    let pivot = Some(Context::step(Outer::PivotAggregate));
    assert_eq!(
        aggregate
            .insertion_points()
            .first()
            .copied()
            .flatten()
            .map(|point| point.context()),
        pivot
    );
    assert_eq!(
        refused(&walk).map(|(_, way)| way),
        Some(vec![parameter("aggregate_function"), Segment::Method(1)])
    );
}

#[test]
fn a_list_of_the_column_that_a_rolling_expression_gives_holds_its_inner_dtype() {
    let walk = walked(select(vec![col_then(
        "v",
        vec![rolling(), method("Expr.list.sum")],
    )]));
    assert_eq!(walk.refusal(), None);
    let points = item(&walk).insertion_points();
    assert!(matches!(
        points[1].map(|point| point.after()),
        Some(After::Value {
            dtype: Representative::List(Inner::Int64),
            ..
        })
    ));
    assert_eq!(gives(&walk, 2), Some(Dtype::Int64));
}

#[test]
fn an_expression_in_a_receiver_stands_where_it_is_written_and_is_offered_in_the_aggregation() {
    // `when(v).then(1).rolling(..)`: the predicate is in the receiver.
    let walk = walked(select(vec![expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("v")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument("v") })),
            rolling(),
        ],
    )]));
    let predicate = walk
        .expressions()
        .iter()
        .find(|expression| {
            expression
                .location()
                .path()
                .last()
                .is_some_and(|segment| *segment == Segment::Item(0))
                && expression.location().path().contains(&Segment::Root)
        })
        .expect("the predicate");
    let written = Some(Context::inside(
        Outer::Select,
        dageist_catalog::allowed::Nested::ConditionPredicate,
    ));
    assert_eq!(predicate.context(), written);
    let offered = predicate
        .insertion_points()
        .first()
        .copied()
        .flatten()
        .map(|point| point.context());
    assert_eq!(
        offered,
        Some(Context::inside(
            Outer::Aggregate,
            dageist_catalog::allowed::Nested::ConditionPredicate
        ))
    );
}

#[test]
fn a_receiver_is_judged_as_in_a_group_by_of_a_key_where_the_step_has_no_key() {
    // A group by of no key evaluates a replaced literal as a select does. The windows of
    // `rolling` are groups whatever the step is.
    let aggregate = |methods: Vec<Value>| {
        let mut all = vec![call(
            "Expr.replace",
            json!({ "old": column_argument("v"), "new": column_argument("v") }),
        )];
        all.extend(methods);
        refused(&walked(grouping(
            "g",
            json!({ "by": many(vec![]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![expression_from(
                    call("polars.lit", json!({ "value": { "integer": 1 } })),
                    all,
                )]) }),
            )],
        )))
    };
    assert_eq!(aggregate(vec![]), None);
    assert!(aggregate(vec![rolling()]).is_some());
}

#[test]
fn a_rolling_expression_is_no_elementwise_key_where_the_tables_are_not_asked_of_it() {
    // A list of lists has no class, so no line of the tables says what `rolling` is in a key.
    let join = |methods: Vec<Value>| {
        refused(&walked(step(
            "j",
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![col_then("ll", methods)]),
                "right_on": many(vec![column_argument("k")]),
            }),
        )))
        .map(|(rule, _)| rule)
    };
    let not_elementwise = Some("key-is-elementwise".to_owned());
    assert_eq!(join(vec![rolling()]), not_elementwise);
    // The receiver is a scalar, and what `rolling` gives of it is not.
    assert_eq!(join(vec![method("Expr.first"), rolling()]), not_elementwise);
}

#[test]
fn what_a_rolling_expression_gives_of_a_literal_is_no_literal() {
    // Polars panics on a literal that is clipped by a struct, which the walk refuses. What
    // `rolling` gives of a literal is a column.
    let clipped = |methods: Vec<Value>| {
        let mut all = methods;
        all.push(call(
            "Expr.clip",
            json!({ "lower_bound": column_argument("st") }),
        ));
        refused(&walked(select(vec![expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            all,
        )])))
        .map(|(rule, _)| rule)
    };
    let of_a_literal = Some("struct-is-no-bound-of-a-literal".to_owned());
    assert_eq!(clipped(vec![]), of_a_literal);
    assert_ne!(clipped(vec![rolling()]), of_a_literal);
}

/// A reply that refuses every duration asked on a `Datetime`.
fn no_duration_of_a_datetime(
    text: &str,
    _: DurationUse,
    on: &TemporalDtype,
) -> Result<(), DurationError> {
    if matches!(on, TemporalDtype::Datetime(..)) {
        return Err(DurationError::new(format!("`{text}` is refused")));
    }
    Ok(())
}

#[test]
fn a_duration_of_a_rolling_expression_is_never_asked_on_the_value_that_it_follows() {
    let walk = walked_by(
        &FixtureEngine::with_duration(no_duration_of_a_datetime),
        select(vec![col_then("v", vec![rolling()])]),
    );
    assert_eq!(walk.refusal(), None);
}

#[test]
fn an_offer_of_rolling_after_a_scalar_says_no_dtype() {
    let engine = FixtureEngine::with_duration(taken);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let offered = |result_length: ResultLength| {
        let point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Int64,
                result_length,
            },
        );
        let entry = dageist_catalog::entry("Expr.rolling").expect("an entry");
        let verdict = offer(entry, &point, &Chosen::default(), context.questions())
            .expect("the fixture answers");
        let allowance = verdict.allowance().expect("allowed");
        (
            allowance.result().and_then(ResultDtype::dtype).cloned(),
            allowance.result_length(),
        )
    };
    assert_eq!(
        offered(ResultLength::FrameLength),
        (Some(listed(Dtype::Int64)), ResultLength::FrameLength)
    );
    assert_eq!(
        offered(ResultLength::Scalar),
        (None, ResultLength::FrameLength)
    );
}

#[test]
fn a_window_takes_what_rolling_gives_though_the_receiver_ranks_rows_by_a_taken_value() {
    // A window refuses rows ranked by the first of a first value, which is that of no row. What
    // `rolling` gives is a value of its own for each row.
    let windowed = |methods: Vec<Value>| {
        let key = col_then(
            "v",
            vec![
                method("Expr.first"),
                call("Expr.head", json!({ "n": integer_literal(1) })),
            ],
        );
        let mut all = vec![call("Expr.sort_by", json!({ "by": many(vec![key]) }))];
        all.extend(methods);
        all.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![column_argument("g")]) }),
        ));
        refused(&walked(select(vec![col_then("v", all)]))).map(|(rule, _)| rule)
    };
    assert_eq!(
        windowed(vec![]),
        Some("window-input-is-not-counted".to_owned())
    );
    assert_eq!(windowed(vec![rolling()]), None);
}

#[test]
fn what_follows_a_rolling_expression_of_no_class_reads_the_dtype_that_the_walk_carries() {
    // Polars panics on `struct.json_encode` of a value that holds `Binary`. The walk has no class
    // for a list of lists, and carries its dtype through `rolling` of the column and of its first
    // value.
    let first_of_named = call(
        "polars.first",
        json!({ "columns": many(vec![json!({ "columns": ["llb"] })]) }),
    );
    for root in [col_call("llb"), first_of_named] {
        let walk = walked(select(vec![expression_from(
            root,
            vec![rolling(), method("Expr.struct.json_encode")],
        )]));
        assert_eq!(
            refused(&walk).map(|(rule, _)| rule),
            Some("json-encode-takes-no-binary".to_owned())
        );
    }
}

#[test]
fn a_window_takes_what_rolling_gives_of_a_receiver_of_no_class() {
    // The rows ranked by a taken value keep that mark through two `implode`s, after which the
    // walk has no class for the receiver.
    let windowed = |methods: Vec<Value>| {
        let key = col_then(
            "v",
            vec![
                method("Expr.first"),
                call("Expr.head", json!({ "n": integer_literal(1) })),
            ],
        );
        let mut all = vec![
            call("Expr.sort_by", json!({ "by": many(vec![key]) })),
            method("Expr.implode"),
            method("Expr.implode"),
        ];
        all.extend(methods);
        all.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![column_argument("g")]) }),
        ));
        refused(&walked(select(vec![col_then("v", all)]))).map(|(rule, _)| rule)
    };
    assert_eq!(
        windowed(vec![]),
        Some("window-input-is-not-counted".to_owned())
    );
    assert_eq!(windowed(vec![rolling()]), None);
}

#[test]
fn a_receiver_stands_alone_as_an_operand_as_it_does_where_it_is_an_item() {
    // The walk refuses in `agg` a literal that is sorted by the values of a group and stands
    // alone. What stands before `rolling` does, as an operand too.
    let added = |methods: Vec<Value>| {
        let mut all = vec![call(
            "Expr.sort_by",
            json!({ "by": many(vec![column_argument("v")]) }),
        )];
        all.extend(methods);
        let operand = expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            all,
        );
        refused(&walked(select(vec![col_then(
            "v",
            vec![call("Expr.add", json!({ "other": operand }))],
        )])))
        .map(|(rule, _)| rule)
    };
    assert_eq!(added(vec![]), None);
    assert_eq!(
        added(vec![rolling()]),
        Some("literal-beside-values-in-a-group".to_owned())
    );
}

#[test]
fn what_a_rolling_expression_gives_of_an_aggregation_ends_as_its_own_dtype() {
    // The tables measured `rolling` of a column, whose `List` no filter takes.
    let filtered = |methods: Vec<Value>| {
        refused(&walked(step(
            "s",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![col_then("v", methods)]) }),
        )))
        .map(|(rule, _)| rule)
    };
    let not_boolean = Some("filter-predicate-is-boolean".to_owned());
    let is_null = || method("Expr.is_null");
    assert_eq!(filtered(vec![rolling()]), not_boolean);
    assert_eq!(
        filtered(vec![is_null(), method("Expr.any"), rolling()]),
        None
    );
}

/// The value that stands before the method at `at` of the expression at `path`, as a method
/// added there is offered it: its result length.
fn result_length_before(walk: &Walk, path: &[Segment], at: usize) -> Option<ResultLength> {
    let expression = walk
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .expect("the expression");
    match expression
        .insertion_points()
        .get(at)
        .copied()
        .flatten()?
        .after()
    {
        After::Value { result_length, .. } => Some(result_length),
        _ => None,
    }
}

/// `pl.when(..).then(1).otherwise(otherwise)` before `rolling`, of the arguments of `when`.
fn rolled_condition(when: Value, otherwise: i64) -> Value {
    let literal = |number: i64| {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": number } })),
            vec![],
        )
    };
    expression_from(
        call("polars.when", when),
        vec![
            call("When.then", json!({ "statement": literal(1) })),
            call("Then.otherwise", json!({ "statement": literal(otherwise) })),
            rolling(),
        ],
    )
}

#[test]
fn a_condition_before_rolling_keeps_its_predicate_as_in_an_agg() {
    // Polars drops the predicate of two equal values in a select, and keeps it in each window,
    // where the condition gives the rows of the window.
    let when = json!({ "predicates": many(vec![col_then("v", vec![method("Expr.is_null")])]) });
    let walk = walked(select(vec![rolled_condition(when, 1)]));
    assert_eq!(walk.refusal(), None);
    assert_eq!(
        result_length_before(&walk, &[parameter("exprs"), Segment::Item(0)], 2),
        Some(ResultLength::FrameLength)
    );
}

#[test]
fn a_constraint_before_rolling_in_a_key_of_a_window_grouping_is_read_as_in_an_agg() {
    // A key of a window grouping takes a condition of a constraint as one value for each row.
    // Its receiver is no key: it is judged as the same condition is in an `agg`, where the first
    // `when` or a chained one holds the constraint.
    let constraint = || {
        json!({
            "predicates": many(vec![]),
            "constraints": { "pairs": [[{ "columns": ["v"] }, integer_literal(1)]] },
        })
    };
    let chained = || {
        let literal =
            |value: Value| expression_from(call("polars.lit", json!({ "value": value })), vec![]);
        let one = || literal(json!({ "integer": 1 }));
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![literal(json!({ "boolean": true }))]) }),
            ),
            vec![
                call("When.then", json!({ "statement": one() })),
                call("Then.when", constraint()),
                call("ChainedWhen.then", json!({ "statement": one() })),
                call(
                    "ChainedThen.otherwise",
                    json!({ "statement": literal(json!({ "integer": 2 })) }),
                ),
                rolling(),
            ],
        )
    };
    let conditions: [(&dyn Fn() -> Value, usize); 2] =
        [(&|| rolled_condition(constraint(), 2), 2), (&chained, 4)];
    for (condition, before_rolling) in conditions {
        let key = walked(json!({
            "id": "r",
            "call": call(
                "LazyFrame.rolling",
                json!({
                    "index_column": { "columns": ["i"] },
                    "period": { "duration": "2i" },
                    "group_by": many(vec![condition()]),
                }),
            ),
            "methods": [call("LazyGroupBy.len", json!({}))],
        }));
        let aggregate = walked(grouping(
            "g",
            json!({ "by": many(vec![column_argument("g")]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![condition()]) }),
            )],
        ));
        let in_the_key = result_length_before(
            &key,
            &[parameter("group_by"), Segment::Item(0)],
            before_rolling,
        );
        assert!(in_the_key.is_some());
        assert_eq!(
            in_the_key,
            result_length_before(
                &aggregate,
                &[Segment::Method(0), parameter("aggs"), Segment::Item(0)],
                before_rolling
            )
        );
    }
}

#[test]
fn a_rolling_expression_of_a_counted_receiver_is_one_value_for_each_row_in_a_window_key() {
    // Two values of a column are a count, which is no key of a window grouping. What `rolling`
    // gives of them is one value for each row.
    let key = |methods: Vec<Value>| {
        let walk = walked(json!({
            "id": "r",
            "call": call(
                "LazyFrame.rolling",
                json!({
                    "index_column": { "columns": ["i"] },
                    "period": { "duration": "2i" },
                    "group_by": many(vec![col_then("v", methods)]),
                }),
            ),
            "methods": [call("LazyGroupBy.len", json!({}))],
        }));
        refused(&walk).map(|(rule, _)| rule)
    };
    let head = || call("Expr.head", json!({ "n": integer_literal(2) }));
    assert_eq!(
        key(vec![head()]),
        Some("window-key-gives-each-row-a-value".to_owned())
    );
    assert_eq!(key(vec![head(), rolling()]), None);
}
