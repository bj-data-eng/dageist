//! What the walk says of `cumulative_eval` and its body: the dtype of each element, what the body
//! gives, and the rules that refuse a body that is no scalar, a column or a scalar that stands
//! where a group or a window evaluates the call, a constant body and a negative `min_samples`.
//!
//! The table holds `a` and `k` (`Int64`), `l` (a `List` of `Int64`) and `ll` (a `List` of lists of
//! `Int64`), which the walk gives no class. Every expected value is worked out by hand from what
//! Python Polars 2.2.0 does with such a table and from the rules of the catalogue, not read from a
//! run.

use crate::support::{
    FixtureEngine, RequestContext, call, col_call, column_argument, document, expression_from,
    grouping, integer_literal, many, schema, step,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Rule, Schema, Segment, TimeZonePolicy, polars::RangeCount,
};
use serde_json::{Value, json};

fn list(inner: Dtype) -> Dtype {
    Dtype::List(Box::new(inner))
}

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("l", list(Dtype::Int64)),
        ("ll", list(list(Dtype::Int64))),
    ])
}

/// The walk of the document of one step.
fn walk_of(held: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    // A range of the written ends of one test holds three values.
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    let document =
        Document::read(&document(vec![held]), TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk")
}

/// The walk of a select of `item`.
fn selected(item: Value) -> Walk {
    walk_of(step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    ))
}

/// The walk of an `agg` of `item` in a group by `k`.
fn aggregated(item: Value) -> Walk {
    walk_of(grouping(
        "g",
        json!({ "by": many(vec![column_argument("k")]) }),
        vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
    ))
}

fn element() -> Value {
    call("polars.element", json!({}))
}

fn bare(method: &str) -> Value {
    call(method, json!({}))
}

fn of_one(method: &str, other: Value) -> Value {
    call(method, json!({ "other": other }))
}

fn body(root: Value, then: Vec<Value>) -> Value {
    expression_from(root, then)
}

fn elements(then: Vec<Value>) -> Value {
    body(element(), then)
}

fn summed() -> Value {
    elements(vec![bare("Expr.sum")])
}

/// `cumulative_eval(body)`, with `min_samples` where it is given.
fn accumulated(body: Value, min_samples: Option<i64>) -> Value {
    let mut arguments = json!({ "expr": body });
    if let Some(samples) = min_samples {
        arguments["min_samples"] = json!({ "integer": samples });
    }
    call("Expr.cumulative_eval", arguments)
}

/// `col(name)`, then the calls `then`.
fn on(name: &str, then: Vec<Value>) -> Value {
    expression_from(col_call(name), then)
}

/// `item` followed by `over(k)`.
fn over() -> Value {
    call(
        "Expr.over",
        json!({ "partition_by": many(vec![column_argument("k")]) }),
    )
}

/// The dtype that the walk says the last call of the first item of a select gives.
fn given(walk: &Walk) -> Dtype {
    assert_eq!(walk.refusal(), None);
    assert_eq!(walk.not_known(), None);
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .expect("the item")
        .calls()
        .last()
        .and_then(|call| call.verdict()?.allowance()?.result()?.dtype())
        .expect("a dtype")
        .clone()
}

fn refused_by(walk: &Walk) -> Option<RefusalSource> {
    walk.refusal().map(|refusal| refusal.refusal().source())
}

fn rule(rule: Rule) -> Option<RefusalSource> {
    Some(RefusalSource::Rule(rule))
}

#[test]
fn cumulative_eval_gives_the_scalar_of_its_body_for_each_row() {
    let cases = [
        ("a", summed(), Dtype::Int64),
        (
            "a",
            elements(vec![bare("Expr.implode")]),
            list(Dtype::Int64),
        ),
        ("l", elements(vec![bare("Expr.last")]), list(Dtype::Int64)),
        ("ll", body(bare("polars.len"), Vec::new()), Dtype::UInt32),
        ("a", body(bare("polars.len"), Vec::new()), Dtype::UInt32),
    ];
    for (column, body, expected) in cases {
        let item = on(column, vec![accumulated(body, None)]);
        assert_eq!(given(&selected(item.clone())), expected, "{item}");
    }
}

#[test]
fn a_body_of_cumulative_eval_that_is_no_scalar_is_refused() {
    let bodies = [
        elements(vec![of_one("Expr.mul", integer_literal(2))]),
        elements(Vec::new()),
        elements(vec![bare("Expr.cum_sum")]),
        elements(vec![call("Expr.head", json!({ "n": integer_literal(1) }))]),
        // A call makes each value here, as a column does.
        body(
            bare("polars.len"),
            vec![of_one("Expr.add", elements(Vec::new()))],
        ),
    ];
    for held in bodies {
        let walk = selected(on("a", vec![accumulated(held.clone(), None)]));
        assert_eq!(
            refused_by(&walk),
            rule(Rule::CumulativeEvalBodyIsScalar),
            "{held}"
        );
    }
    // The same bodies ended by an aggregation are taken.
    let ended = elements(vec![
        of_one("Expr.mul", integer_literal(2)),
        bare("Expr.last"),
    ]);
    assert_eq!(
        selected(on("a", vec![accumulated(ended, None)])).refusal(),
        None
    );
}

/// The items that hold `item`, in each place where a group or a window evaluates it.
fn grouped_walks(item: &Value) -> [(&'static str, Walk); 3] {
    let windowed = {
        let mut methods = item["expression"]["methods"]
            .as_array()
            .expect("methods")
            .clone();
        methods.push(over());
        expression_from(item["expression"]["root"].clone(), methods)
    };
    let in_a_body = on(
        "l",
        vec![call(
            "Expr.list.eval",
            json!({ "expr": item_of_the_elements(item) }),
        )],
    );
    [
        ("agg", aggregated(item.clone())),
        ("over", selected(windowed)),
        ("a body", selected(in_a_body)),
    ]
}

/// `item` with the element as its root.
fn item_of_the_elements(item: &Value) -> Value {
    let methods = item["expression"]["methods"]
        .as_array()
        .expect("methods")
        .clone();
    expression_from(element(), methods)
}

#[test]
fn a_column_in_a_body_of_cumulative_eval_is_refused_in_a_group_and_a_window_alone() {
    let reads_k = elements(vec![
        of_one("Expr.add", column_argument("k")),
        bare("Expr.sum"),
    ]);
    let item = on("a", vec![accumulated(reads_k, None)]);
    for (context, walk) in grouped_walks(&item) {
        assert_eq!(
            refused_by(&walk),
            rule(Rule::CumulativeEvalBodyReadsNoColumnInAGroup),
            "{context}"
        );
    }
    assert_eq!(selected(item).refusal(), None);
}

#[test]
fn a_scalar_is_followed_by_cumulative_eval_in_a_select_alone() {
    let scalars = [
        (col_call("a"), vec![bare("Expr.first")]),
        (col_call("a"), vec![bare("Expr.sum")]),
        (bare("polars.len"), Vec::new()),
        (
            call("polars.lit", json!({ "value": { "integer": 5 } })),
            Vec::new(),
        ),
        // A call builds a value for a scalar as it does for a column.
        (
            col_call("a"),
            vec![bare("Expr.first"), of_one("Expr.add", integer_literal(1))],
        ),
    ];
    for (root, methods) in scalars {
        let mut methods = methods;
        methods.push(accumulated(summed(), None));
        let item = expression_from(root.clone(), methods);
        assert_eq!(
            refused_by(&aggregated(item.clone())),
            rule(Rule::CumulativeEvalFollowsNoScalarInAGroup),
            "{item}"
        );
        assert_eq!(selected(item.clone()).refusal(), None, "{item}");
    }
    // A column, and a value that a call builds of one, give a value for each row.
    for methods in [
        Vec::new(),
        vec![bare("Expr.cum_sum")],
        vec![bare("Expr.cum_sum"), of_one("Expr.add", integer_literal(1))],
    ] {
        let mut methods = methods;
        methods.push(accumulated(summed(), None));
        let item = on("a", methods);
        for (context, walk) in grouped_walks(&item) {
            assert_eq!(walk.refusal(), None, "{item} in {context}");
        }
    }
}

#[test]
fn a_scalar_beside_a_column_is_one_value_for_each_row_outside_a_body_alone() {
    // In a group, the sum of the column and the column is one value for each row of the group. In a
    // body, the column is the value of the row, and so the sum is a scalar.
    let item = on(
        "a",
        vec![
            bare("Expr.first"),
            of_one("Expr.add", column_argument("a")),
            accumulated(summed(), None),
        ],
    );
    let [agg, over, body] = grouped_walks(&item).map(|(_, walk)| refused_by(&walk));
    assert_eq!((agg, over), (None, None));
    assert_eq!(body, rule(Rule::CumulativeEvalFollowsNoScalarInAGroup));
}

#[test]
fn a_constant_body_of_cumulative_eval_is_refused_at_min_samples_0() {
    let constants = [
        body(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            Vec::new(),
        ),
        body(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![bare("Expr.sum")],
        ),
        elements(vec![bare("Expr.upper_bound")]),
    ];
    for constant in constants {
        let item = |samples| on("a", vec![accumulated(constant.clone(), samples)]);
        for (context, walk) in [
            ("select", selected(item(Some(0)))),
            ("agg", aggregated(item(Some(0)))),
        ] {
            assert_eq!(
                refused_by(&walk),
                rule(Rule::AggregatedBodyIsNoConstant),
                "{constant} in {context}"
            );
        }
        assert_ne!(
            refused_by(&selected(item(Some(1)))),
            rule(Rule::AggregatedBodyIsNoConstant),
            "{constant}"
        );
        assert_ne!(
            refused_by(&selected(item(None))),
            rule(Rule::AggregatedBodyIsNoConstant),
            "{constant}"
        );
    }
    // A body that reads the prefix varies at `min_samples=0`.
    assert_eq!(
        selected(on("a", vec![accumulated(summed(), Some(0))])).refusal(),
        None
    );
}

#[test]
fn a_condition_of_scalars_is_a_scalar_in_a_group_and_a_window() {
    let when = |predicate: Value, value: Value| {
        let condition = call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        );
        let then = call("When.then", json!({ "statement": value.clone() }));
        let otherwise = call("Then.otherwise", json!({ "statement": value }));
        expression_from(
            condition,
            vec![then, otherwise, accumulated(summed(), None)],
        )
    };
    let first = on("a", vec![bare("Expr.first")]);
    let column = column_argument("a");
    // The predicate is a column here, which Polars may drop where both values are one expression.
    for predicate in [
        on("a", vec![of_one("Expr.gt", integer_literal(0))]),
        on(
            "a",
            vec![bare("Expr.sum"), of_one("Expr.gt", integer_literal(0))],
        ),
    ] {
        let windowed = |item: &Value| {
            let mut methods = item["expression"]["methods"]
                .as_array()
                .expect("methods")
                .clone();
            methods.push(over());
            expression_from(item["expression"]["root"].clone(), methods)
        };
        let item = when(predicate.clone(), first.clone());
        assert_eq!(
            refused_by(&selected(windowed(&item))),
            rule(Rule::CumulativeEvalFollowsNoScalarInAGroup),
            "{predicate}"
        );
        assert_eq!(selected(item).refusal(), None, "{predicate}");
        let of_the_column = when(predicate.clone(), column.clone());
        assert_eq!(
            selected(windowed(&of_the_column)).refusal(),
            None,
            "{predicate}"
        );
    }
}

#[test]
fn a_window_over_a_column_in_a_body_of_cumulative_eval_is_refused_in_each_place() {
    let windowed = |key: Value| {
        elements(vec![
            bare("Expr.sum"),
            call("Expr.over", json!({ "partition_by": many(vec![key]) })),
            bare("Expr.first"),
        ])
    };
    let by_a_column = on("a", vec![accumulated(windowed(column_argument("k")), None)]);
    for (context, walk) in [
        ("select", selected(by_a_column.clone())),
        ("agg", aggregated(by_a_column.clone())),
    ] {
        assert_eq!(
            refused_by(&walk),
            rule(Rule::CumulativeEvalWindowReadsNoColumn),
            "{context}"
        );
    }
    // A second partition is a partition too.
    let by_two = elements(vec![
        bare("Expr.sum"),
        call(
            "Expr.over",
            json!({
                "partition_by": many(vec![elements(Vec::new())]),
                "more_exprs": many(vec![column_argument("k")]),
            }),
        ),
        bare("Expr.first"),
    ]);
    assert_eq!(
        refused_by(&selected(on("a", vec![accumulated(by_two, None)]))),
        rule(Rule::CumulativeEvalWindowReadsNoColumn)
    );
    // Polars takes a column that only orders a window.
    let ordered = elements(vec![
        bare("Expr.sum"),
        call(
            "Expr.over",
            json!({ "order_by": many(vec![column_argument("k")]) }),
        ),
        bare("Expr.first"),
    ]);
    assert_eq!(
        selected(on("a", vec![accumulated(ordered, None)])).refusal(),
        None
    );
    // A window over the element is taken.
    let by_the_element = on("a", vec![accumulated(windowed(elements(Vec::new())), None)]);
    assert_eq!(selected(by_the_element).refusal(), None);
    // So is one that a call after the body reads, and one in a body of a list.
    let after = on("a", vec![accumulated(summed(), None), over()]);
    assert_eq!(selected(after).refusal(), None);
    let in_a_list = on(
        "l",
        vec![call(
            "Expr.list.eval",
            json!({ "expr": windowed(column_argument("k")) }),
        )],
    );
    assert_ne!(
        refused_by(&selected(in_a_list)),
        rule(Rule::CumulativeEvalWindowReadsNoColumn)
    );
}

#[test]
fn a_constraint_of_a_body_of_cumulative_eval_compares_the_value_of_the_row() {
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "constraints": { "pairs": [[{ "columns": ["k"] }, { "expression": { "root": { "entry": "polars.lit", "arguments": { "value": { "integer": 1 } } }, "methods": [] } }]] } }),
        ),
        vec![
            call("When.then", json!({ "statement": summed() })),
            call("Then.otherwise", json!({ "statement": summed() })),
        ],
    );
    let item = on("a", vec![accumulated(condition, None)]);
    assert_eq!(given(&selected(item)), Dtype::Int64);
}

#[test]
fn a_call_that_can_lose_the_dtype_of_a_body_of_cumulative_eval_is_refused() {
    let lost = rule(Rule::CumulativeEvalBodyKeepsItsDtype);
    let running = elements(vec![bare("Expr.cum_sum"), bare("Expr.last")]);
    let ranked = elements(vec![bare("Expr.rank"), bare("Expr.sum")]);
    let multiplied = elements(vec![bare("Expr.product")]);
    for body in [running, ranked, multiplied] {
        // In a `select`, Polars runs the body on no prefix where too few values are not `null`:
        // not given, `min_samples` is 1.
        for samples in [None, Some(1), Some(2)] {
            let item = on("a", vec![accumulated(body.clone(), samples)]);
            assert_eq!(refused_by(&selected(item)), lost, "{body} {samples:?}");
        }
        // At 0 it runs the body on every prefix, so the call stands in a `select`.
        let at_each = on("a", vec![accumulated(body.clone(), Some(0))]);
        assert_eq!(selected(at_each.clone()).refusal(), None, "{body}");
        // In a group, the walk refuses the body at each `min_samples`, which is stricter than
        // Polars by design: nothing can be asked there.
        assert_eq!(refused_by(&aggregated(at_each.clone())), lost, "{body}");
        let windowed = on("a", vec![accumulated(body.clone(), Some(0)), over()]);
        assert_eq!(refused_by(&selected(windowed)), lost, "{body}");
    }
    // Aggregations, arithmetic, `sort`, `shift` and `abs` keep the dtype, and so does the example
    // of Python's documentation.
    let kept = elements(vec![
        call("Expr.sort", json!({})),
        call("Expr.shift", json!({})),
        bare("Expr.abs"),
        bare("Expr.sum"),
    ]);
    let squared = body(
        element(),
        vec![
            bare("Expr.last"),
            call("Expr.pow", json!({ "exponent": integer_literal(2) })),
        ],
    );
    let documented = elements(vec![bare("Expr.first"), of_one("Expr.sub", squared)]);
    for body in [kept, documented] {
        let item = on("a", vec![accumulated(body.clone(), None)]);
        assert_eq!(selected(item.clone()).refusal(), None, "{body}");
        assert_eq!(aggregated(item).refusal(), None, "{body}");
    }
}

/// `when(predicate).then(statement).otherwise(other)`, a null literal where no `other` is given,
/// ended by `last`.
fn condition(predicate: Value, statement: Value, other: Option<Value>) -> Value {
    let null = || call("polars.lit", json!({ "value": { "boolean": null } }));
    let other = other.unwrap_or_else(|| body(null(), Vec::new()));
    let when = call(
        "polars.when",
        json!({ "predicates": many(vec![predicate]) }),
    );
    body(
        when,
        vec![
            call("When.then", json!({ "statement": statement })),
            call("Then.otherwise", json!({ "statement": other })),
            bare("Expr.last"),
        ],
    )
}

#[test]
fn a_condition_whose_parts_are_of_two_kinds_is_refused_in_a_body_of_cumulative_eval() {
    let lost = rule(Rule::CumulativeEvalBodyKeepsItsDtype);
    let each = |method: &str| elements(vec![bare(method)]);
    let column = || body(col_call("k"), Vec::new());
    let positive = || of_one("Expr.gt", integer_literal(0));
    let filled = |followed: &str, value: Value| {
        let mut methods = Vec::new();
        if !followed.is_empty() {
            methods.push(bare(followed));
        }
        methods.push(call("Expr.fill_nan", json!({ "value": value })));
        methods.push(bare("Expr.last"));
        elements(methods)
    };
    // One part is one value for each prefix beside another that is a value for each element.
    let mixed = [
        condition(each("Expr.is_null"), each("Expr.max"), None),
        condition(each("Expr.has_nulls"), elements(Vec::new()), None),
        condition(
            each("Expr.is_not_null"),
            elements(Vec::new()),
            Some(each("Expr.min")),
        ),
        condition(
            body(col_call("k"), vec![positive()]),
            elements(Vec::new()),
            None,
        ),
        condition(each("Expr.is_null"), column(), None),
        filled("", each("Expr.first")),
        filled("Expr.first", elements(Vec::new())),
    ];
    // Parts of which the walk cannot tell what they give: a call of a literal or a range that does
    // not keep a literal, and a call whose number of values the data decide.
    let one = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    let untold = [
        body(one(), vec![bare("Expr.shift")]),
        body(
            one(),
            vec![call("Expr.get", json!({ "index": integer_literal(0) }))],
        ),
        body(
            call("polars.int_range", json!({ "end": integer_literal(3) })),
            vec![bare("Expr.sum")],
        ),
        body(
            call(
                "polars.corr",
                json!({ "a": integer_literal(1), "b": integer_literal(2) }),
            ),
            Vec::new(),
        ),
        elements(vec![bare("Expr.max"), bare("Expr.unique")]),
    ]
    .map(|part| condition(each("Expr.is_null"), part, Some(elements(Vec::new()))));
    for held in mixed.into_iter().chain(untold) {
        let item = on("a", vec![accumulated(held.clone(), None)]);
        assert_eq!(refused_by(&selected(item)), lost, "{held}");
        // At `min_samples=0` a `select` runs the body on every prefix.
        let item = on("a", vec![accumulated(held.clone(), Some(0))]);
        assert_eq!(selected(item.clone()).refusal(), None, "{held}");
        // In a group, a column in the body is refused first.
        let grouped = refused_by(&aggregated(item));
        assert!(
            grouped == lost || grouped == rule(Rule::CumulativeEvalBodyReadsNoColumnInAGroup),
            "{held}: {grouped:?}"
        );
    }
    // Parts of one kind, each beside a literal.
    let alike = [
        condition(each("Expr.is_null"), elements(Vec::new()), None),
        condition(
            each("Expr.is_null"),
            integer_literal(1),
            Some(elements(Vec::new())),
        ),
        condition(
            elements(vec![bare("Expr.sum"), positive()]),
            each("Expr.max"),
            Some(integer_literal(1)),
        ),
        filled("", integer_literal(1)),
    ];
    for held in alike {
        let item = on("a", vec![accumulated(held.clone(), None)]);
        assert_eq!(selected(item.clone()).refusal(), None, "{held}");
        assert_eq!(aggregated(item).refusal(), None, "{held}");
    }
}

#[test]
fn list_diff_in_a_body_of_cumulative_eval_stands_in_a_select_at_min_samples_0_alone() {
    let lost = rule(Rule::CumulativeEvalBodyKeepsItsDtype);
    let diffed = elements(vec![
        bare("Expr.implode"),
        bare("Expr.list.diff"),
        bare("Expr.list.sum"),
    ]);
    let item = on("a", vec![accumulated(diffed.clone(), None)]);
    assert_eq!(refused_by(&selected(item)), lost);
    let item = on("a", vec![accumulated(diffed, Some(0))]);
    assert_eq!(selected(item.clone()).refusal(), None);
    assert_eq!(refused_by(&aggregated(item)), lost);
}

/// `list.gather_every` with a step for each list gives a `List` of `Null` values in place of the
/// planned dtype, with the elements that are lists, so no body of it keeps its dtype.
#[test]
fn list_gather_every_in_a_body_of_cumulative_eval_stands_in_a_select_at_min_samples_0_alone() {
    let lost = rule(Rule::CumulativeEvalBodyKeepsItsDtype);
    let length = elements(vec![bare("Expr.implode"), bare("Expr.list.len")]);
    let gathered = elements(vec![
        bare("Expr.implode"),
        call("Expr.list.gather_every", json!({ "n": length })),
        bare("Expr.list.sum"),
    ]);
    let item = on("a", vec![accumulated(gathered.clone(), None)]);
    assert_eq!(refused_by(&selected(item)), lost);
    let item = on("a", vec![accumulated(gathered, Some(0))]);
    assert_eq!(selected(item.clone()).refusal(), None);
    assert_eq!(refused_by(&aggregated(item)), lost);
}

#[test]
fn a_column_that_a_body_of_cumulative_eval_reads_keeps_it_from_being_constant() {
    let constant = rule(Rule::AggregatedBodyIsNoConstant);
    let one = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    let column = || body(col_call("k"), Vec::new());
    // The other operand of `dot`, and a column that a body of a list in the body reads.
    let dotted = body(one(), vec![of_one("Expr.dot", column())]);
    let listed = body(
        one(),
        vec![
            bare("Expr.implode"),
            call(
                "Expr.list.eval",
                json!({ "expr": body(col_call("k"), vec![of_one("Expr.add", elements(Vec::new()))]) }),
            ),
            bare("Expr.list.sum"),
        ],
    );
    for held in [dotted, listed] {
        let item = on("a", vec![accumulated(held.clone(), Some(0))]);
        assert_ne!(refused_by(&selected(item)), constant, "{held}");
    }
    // The element beside a literal in `dot` is no more than in a body of a list.
    let of_the_element = body(one(), vec![of_one("Expr.dot", elements(Vec::new()))]);
    let item = on("a", vec![accumulated(of_the_element, Some(0))]);
    assert_eq!(refused_by(&selected(item)), constant);
}

#[test]
fn a_column_that_only_orders_or_partitions_leaves_a_body_of_cumulative_eval_constant() {
    let constant = rule(Rule::AggregatedBodyIsNoConstant);
    let one = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    let sorted = body(
        one(),
        vec![call(
            "Expr.sort_by",
            json!({ "by": many(vec![column_argument("k")]) }),
        )],
    );
    // Polars gives one value of this body for the whole column, at `min_samples=0`.
    let item = on("a", vec![accumulated(sorted.clone(), Some(0))]);
    assert_eq!(refused_by(&selected(item)), constant);
    // At 1, Polars repeats the value over the prefixes, as it means to.
    let item = on("a", vec![accumulated(sorted, Some(1))]);
    assert_eq!(selected(item).refusal(), None);
    // Partitions make nothing vary either, those of `more_exprs` among them.
    let partitioned = body(
        one(),
        vec![
            bare("Expr.sum"),
            call(
                "Expr.over",
                json!({
                    "partition_by": many(vec![elements(Vec::new())]),
                    "more_exprs": many(vec![elements(Vec::new())]),
                }),
            ),
            bare("Expr.last"),
        ],
    );
    let item = on("a", vec![accumulated(partitioned, Some(0))]);
    assert_eq!(refused_by(&selected(item)), constant);
    // A column that the body gives the value of varies it.
    let read = body(col_call("k"), vec![bare("Expr.last")]);
    let item = on("a", vec![accumulated(read, Some(0))]);
    assert_eq!(selected(item).refusal(), None);
}

#[test]
fn a_rolling_in_a_body_of_cumulative_eval_is_refused() {
    let rolled = elements(vec![
        call(
            "Expr.rolling",
            json!({ "index_column": { "columns": [""] }, "period": { "duration": "2i" } }),
        ),
        bare("Expr.last"),
    ]);
    let walk = selected(on("a", vec![accumulated(rolled, None)]));
    assert_eq!(refused_by(&walk), rule(Rule::RollingStandsInNoElementBody));
}

#[test]
fn a_negative_min_samples_of_cumulative_eval_is_refused() {
    let item = |samples| on("a", vec![accumulated(summed(), Some(samples))]);
    assert_eq!(
        refused_by(&selected(item(-1))),
        rule(Rule::CumulativeEvalMinSamplesIsUnsigned)
    );
    for samples in [0, 1, i64::MAX] {
        assert_eq!(selected(item(samples)).refusal(), None, "{samples}");
    }
}
