//! What the walk says of `arr.eval` and `arr.agg` and their bodies: the dtype of each element and
//! the width, what the body gives, the planned height that `arr.eval` needs of it, the constant
//! bodies and the counts of values beside the elements.
//!
//! The table holds `a` (`Int64`), `k` (`Int64`), `v` (an `Array` of `Int64` of width 3), `vv`
//! (an `Array` of width 2 of arrays of `Int64` of width 3), `bb` (an `Array` of width 3 of arrays
//! of `Binary` of width 2), `al` (an `Array` of width 2 of lists of `Int64`), `ll` (a `List` of
//! lists of `Int64`), `ls` (a `List` of structs) and `st` (a struct). The walk gives `al`, `ll`
//! and `ls` no class, and none to a list or an array of structs that a call makes of `st`. Every
//! expected value is worked out by hand from what Python Polars 2.2.0 does with such a table and
//! from the rules of the catalogue, not read from a run.

use crate::support::{
    FixtureEngine, RequestContext, call, col_call, column_argument, document, expression_from,
    fixture_engine, grouping, integer_literal, many, schema, step,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Field, Inputs, ListOrigin, RefusalSource, Rule, Schema, Segment, TimeZonePolicy,
    polars::{RangeBound, RangeCount, RangeRequest},
};
use serde_json::{Value, json};

fn list(inner: Dtype) -> Dtype {
    Dtype::List(Box::new(inner))
}

fn array(inner: Dtype, width: usize) -> Dtype {
    Dtype::Array(Box::new(inner), width)
}

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("v", array(Dtype::Int64, 3)),
        ("vv", array(array(Dtype::Int64, 3), 2)),
        ("bb", array(array(Dtype::Binary, 2), 3)),
        ("al", array(list(Dtype::Int64), 2)),
        ("ll", list(list(Dtype::Int64))),
        (
            "ls",
            list(Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
        ),
        ("st", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
    ])
}

/// The walk of the document of one step.
fn walk_with(inputs: &Inputs, held: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    // The engine counts a range of integers from 0 to a written end as that many values, and no
    // other range.
    let engine = FixtureEngine::with_range(|range| {
        Ok(match range {
            RangeRequest::Integer {
                end: RangeBound::Constant(end),
                ..
            } => RangeCount::Exact(u64::try_from(*end).expect("a written end")),
            _ => RangeCount::Unknown,
        })
    });
    let context = engine.context(&request);
    let document =
        Document::read(&document(vec![held]), TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            &source(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk")
}

/// The walk of a select of `item`.
fn selected(item: Value) -> Walk {
    walk_with(
        &Inputs::new(),
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        ),
    )
}

/// The walk of an `agg` of `item` in a group by `k`.
fn aggregated(item: Value) -> Walk {
    walk_with(
        &Inputs::new(),
        grouping(
            "g",
            json!({ "by": many(vec![column_argument("k")]) }),
            vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
        ),
    )
}

fn element() -> Value {
    call("polars.element", json!({}))
}

fn body(root: Value, then: Vec<Value>) -> Value {
    expression_from(root, then)
}

fn elements(then: Vec<Value>) -> Value {
    body(element(), then)
}

fn bare(method: &str) -> Value {
    call(method, json!({}))
}

fn of_one(method: &str, other: Value) -> Value {
    call(method, json!({ "other": other }))
}

fn integer(value: i64) -> Value {
    integer_literal(value)
}

fn head(n: i64) -> Value {
    call("Expr.head", json!({ "n": integer(n) }))
}

fn evaluated(body: Value) -> Value {
    call("Expr.arr.eval", json!({ "expr": body }))
}

fn listed(body: Value) -> Value {
    call(
        "Expr.arr.eval",
        json!({ "expr": body, "as_list": { "boolean": true } }),
    )
}

fn agg(body: Value) -> Value {
    call("Expr.arr.agg", json!({ "expr": body }))
}

/// `col(name)`, then the calls `then`.
fn on(name: &str, then: Vec<Value>) -> Value {
    expression_from(col_call(name), then)
}

fn int_range(end: Value) -> Value {
    body(
        call(
            "polars.int_range",
            json!({ "start": integer(0), "end": end }),
        ),
        Vec::new(),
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

fn added() -> Value {
    elements(vec![of_one("Expr.add", integer(1))])
}

fn sum_of_the_elements() -> Value {
    elements(vec![bare("Expr.sum")])
}

#[test]
fn arr_eval_gives_an_array_of_the_width_of_what_its_body_gives_and_a_list_with_as_list() {
    let compared = elements(vec![of_one("Expr.gt", integer(1))]);
    let cases = [
        (evaluated(added()), array(Dtype::Int64, 3)),
        (evaluated(compared), array(Dtype::Boolean, 3)),
        (listed(added()), list(Dtype::Int64)),
        (listed(sum_of_the_elements()), list(Dtype::Int64)),
        (listed(elements(vec![head(1)])), list(Dtype::Int64)),
    ];
    for (method, expected) in cases {
        let walk = selected(on("v", vec![method.clone()]));
        assert_eq!(given(&walk), expected, "{method}");
    }
    // The elements of `vv` are arrays of width 3, which the width of the next call reads.
    let nested = evaluated(elements(vec![evaluated(added())]));
    let walk = selected(on("vv", vec![nested]));
    assert_eq!(given(&walk), array(array(Dtype::Int64, 3), 2));
}

#[test]
fn arr_agg_gives_the_value_of_a_scalar_body_and_otherwise_a_list_of_it() {
    let cases = [
        ("v", agg(sum_of_the_elements()), Dtype::Int64),
        ("v", agg(added()), list(Dtype::Int64)),
        (
            "vv",
            agg(elements(vec![bare("Expr.first")])),
            array(Dtype::Int64, 3),
        ),
        (
            "vv",
            agg(elements(Vec::new())),
            list(array(Dtype::Int64, 3)),
        ),
        // The elements of `bb` are arrays of width 2 in an array of width 3.
        (
            "bb",
            agg(elements(vec![bare("Expr.first")])),
            array(Dtype::Binary, 2),
        ),
    ];
    for (column, method, expected) in cases {
        let walk = selected(on(column, vec![method.clone()]));
        assert_eq!(given(&walk), expected, "{method}");
    }
    // The width of the array that `first` gives is that of the elements, 3, and no other.
    let first = agg(elements(vec![bare("Expr.first")]));
    let walk = selected(on("vv", vec![first, evaluated(added())]));
    assert_eq!(given(&walk), array(Dtype::Int64, 3));
}

/// Polars decides the planned height by the calls of the body, so it refuses a body that keeps the
/// number of values too.
#[test]
fn arr_eval_without_as_list_takes_a_body_of_the_height_of_a_column_alone() {
    let filtered = call(
        "Expr.filter",
        json!({ "predicates": many(vec![elements(vec![bare("Expr.is_not_null")])]) }),
    );
    let refused = [
        sum_of_the_elements(),
        body(call("polars.len", json!({})), Vec::new()),
        body(col_call("a"), Vec::new()),
        // `first` of names reads the columns that it names, and not the elements.
        body(
            call(
                "polars.first",
                json!({ "columns": many(vec![json!({ "columns": ["a"] })]) }),
            ),
            Vec::new(),
        ),
        elements(vec![head(3)]),
        elements(vec![bare("Expr.drop_nulls")]),
        elements(vec![filtered]),
    ];
    for held in refused {
        let walk = selected(on("v", vec![evaluated(held.clone())]));
        assert_eq!(
            refused_by(&walk),
            rule(Rule::ArrayEvalBodyIsLengthPreserving),
            "{held}"
        );
        let walk = selected(on("v", vec![listed(held.clone())]));
        assert_eq!(refused_by(&walk), None, "{held}");
    }
    // A range reads no element, so it is a constant too.
    let range = int_range(integer(3));
    let walk = selected(on("v", vec![evaluated(range.clone())]));
    assert_eq!(
        refused_by(&walk),
        rule(Rule::ArrayEvalBodyIsLengthPreserving)
    );
    let walk = selected(on("v", vec![listed(range)]));
    assert_eq!(refused_by(&walk), rule(Rule::AggregatedBodyIsNoConstant));
    // A scalar beside the elements keeps the height of a column.
    let taken = [
        elements(vec![of_one("Expr.add", sum_of_the_elements())]),
        elements(vec![of_one("Expr.add", body(col_call("a"), Vec::new()))]),
        elements(vec![bare("Expr.cum_sum")]),
        elements(vec![of_one("Expr.add", int_range(integer(3)))]),
    ];
    for held in taken {
        let walk = selected(on("v", vec![evaluated(held.clone())]));
        assert_eq!(refused_by(&walk), None, "{held}");
    }
}

#[test]
fn a_constant_body_is_refused_by_arr_agg_and_by_arr_eval_with_as_list() {
    let constant = || {
        body(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            Vec::new(),
        )
    };
    for method in [agg(constant()), listed(constant())] {
        for walk in [
            selected(on("v", vec![method.clone()])),
            aggregated(on("v", vec![method.clone()])),
            selected(on("vv", vec![evaluated(elements(vec![method.clone()]))])),
        ] {
            assert_eq!(
                refused_by(&walk),
                rule(Rule::AggregatedBodyIsNoConstant),
                "{method}"
            );
        }
    }
    // Without `as_list`, the literal is refused by its height.
    let walk = selected(on("v", vec![evaluated(constant())]));
    assert_eq!(
        refused_by(&walk),
        rule(Rule::ArrayEvalBodyIsLengthPreserving)
    );
    // A literal beside a column is no constant.
    let varying = body(col_call("a"), vec![of_one("Expr.add", integer(1))]);
    let walk = selected(on("v", vec![agg(varying)]));
    assert_eq!(refused_by(&walk), None);
}

#[test]
fn a_count_of_the_width_or_of_no_written_length_stands_beside_the_elements() {
    let beside = |other: Value| elements(vec![of_one("Expr.add", other)]);
    let taken = [
        beside(int_range(integer(3))),
        beside(int_range(body(col_call("a"), Vec::new()))),
    ];
    for held in taken {
        for method in [
            evaluated(held.clone()),
            listed(held.clone()),
            agg(held.clone()),
        ] {
            let walk = selected(on("v", vec![method]));
            assert_eq!(refused_by(&walk), None, "{held}");
        }
    }
    let refused = [beside(int_range(integer(2))), beside(int_range(integer(4)))];
    for held in refused {
        for method in [evaluated(held.clone()), agg(held.clone())] {
            let walk = selected(on("v", vec![method]));
            assert_eq!(refused_by(&walk), rule(Rule::ValuesMeetInCount), "{held}");
        }
    }
}

#[test]
fn a_connected_list_beside_the_elements_is_left_to_polars() {
    // The list has no length that the document writes.
    let mut inputs = Inputs::new();
    inputs
        .add_list(
            "days",
            ListOrigin::Parameter,
            fixture_engine().column(list(Dtype::Int64)),
        )
        .expect("a connected list");
    let connected = body(
        element(),
        vec![of_one(
            "Expr.add",
            json!({ "expression": { "root": { "input": "days" }, "methods": [] } }),
        )],
    );
    for method in [evaluated(connected.clone()), agg(connected)] {
        let item = on("v", vec![method]);
        let held = step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        );
        let walk = walk_with(&inputs, held);
        assert_eq!(refused_by(&walk), None);
    }
}

fn of_a_list(entry: &str, parameter: &str, body: Value) -> Value {
    call(entry, json!({ parameter: body }))
}

/// Whether the walk neither allows nor refuses the last call of the first item of a select or of
/// an `agg`.
fn says_nothing_of_the_last_call(walk: &Walk) -> bool {
    walk.refusal().is_none()
        && walk
            .expressions()
            .iter()
            .filter(|expression| {
                matches!(
                    expression.location().path(),
                    [.., Segment::Parameter(name), Segment::Item(0)]
                        if name == "exprs" || name == "aggs"
                )
            })
            .all(|expression| {
                expression
                    .calls()
                    .last()
                    .is_some_and(|call| call.verdict().is_none())
            })
}

#[test]
fn a_method_of_the_other_namespace_after_a_value_of_no_class_is_not_told() {
    // Polars refuses each of these as it resolves the schema, so no rule of a body says why.
    let element = || elements(Vec::new());
    let shorter = || elements(vec![head(1)]);
    // The walk knows the dtype of this body whatever the element is.
    let counted = || elements(vec![bare("Expr.len")]);
    let column = || body(col_call("a"), Vec::new());
    let present = || elements(vec![bare("Expr.is_not_null")]);
    let cases = [
        ("ll", evaluated(element())),
        ("ll", evaluated(shorter())),
        ("ll", listed(element())),
        ("ll", agg(element())),
        ("ll", listed(counted())),
        ("ll", agg(counted())),
        ("ls", evaluated(element())),
        ("ls", evaluated(shorter())),
        ("ls", listed(element())),
        ("ls", agg(element())),
        ("al", of_a_list("Expr.list.eval", "expr", element())),
        ("al", of_a_list("Expr.list.agg", "expr", element())),
        ("al", of_a_list("Expr.list.filter", "predicate", present())),
        ("al", of_a_list("Expr.list.agg", "expr", counted())),
    ];
    for (name, method) in cases {
        let walk = selected(on(name, vec![method.clone()]));
        assert!(says_nothing_of_the_last_call(&walk), "{name}: {method}");
    }
    // An `Array` of no class is one that `arr.eval` takes, so its height is judged.
    let walk = selected(on("al", vec![evaluated(shorter())]));
    assert_eq!(
        refused_by(&walk),
        rule(Rule::ArrayEvalBodyIsLengthPreserving)
    );
    // A body that reads a column, after one value of each group.
    let cases = [
        ("ll", evaluated(column())),
        ("ll", agg(column())),
        ("al", of_a_list("Expr.list.agg", "expr", column())),
    ];
    for (name, method) in cases {
        let walk = aggregated(on(name, vec![bare("Expr.first"), method.clone()]));
        assert!(says_nothing_of_the_last_call(&walk), "{name}: {method}");
    }
}

#[test]
fn a_method_of_the_other_namespace_after_a_value_that_a_call_makes_is_not_told() {
    // The walk carries these dtypes as the call gives them, and not as the column has them.
    let repeated = || call("Expr.repeat_by", json!({ "by": integer(2) }));
    let reshaped = || {
        let list = json!([{ "integer": -1 }, { "integer": 2 }]);
        call("Expr.reshape", json!({ "dimensions": { "list": list } }))
    };
    let shorter = || elements(vec![head(1)]);
    let column = || body(col_call("a"), Vec::new());
    let walk = selected(on("st", vec![repeated(), evaluated(shorter())]));
    assert!(says_nothing_of_the_last_call(&walk));
    // A body that reads a column, after one value of each group.
    let cases = [
        (repeated(), evaluated(column())),
        (repeated(), listed(column())),
        (repeated(), agg(column())),
        (reshaped(), of_a_list("Expr.list.eval", "expr", column())),
        (reshaped(), of_a_list("Expr.list.agg", "expr", column())),
    ];
    for (made, method) in cases {
        let item = on("st", vec![made.clone(), bare("Expr.first"), method.clone()]);
        let walk = aggregated(item);
        assert!(says_nothing_of_the_last_call(&walk), "{made}: {method}");
    }
}

#[test]
fn a_column_in_an_array_body_needs_a_value_for_each_row() {
    let reading = agg(body(col_call("a"), Vec::new()));
    let summed = vec![bare("Expr.first"), reading.clone()];
    let walk = aggregated(on("v", summed));
    assert_eq!(refused_by(&walk), rule(Rule::ColumnInABodyMeetsTheRows));
    let walk = aggregated(on("v", vec![reading.clone()]));
    assert_eq!(refused_by(&walk), None);
    let walk = selected(on("v", vec![head(2), reading]));
    assert_eq!(refused_by(&walk), rule(Rule::ColumnInABodyMeetsTheRows));
}

#[test]
fn the_rules_of_a_body_hold_for_arr_eval_and_arr_agg() {
    let rolled = elements(vec![
        bare("Expr.sum"),
        call(
            "Expr.rolling",
            json!({ "index_column": { "columns": ["a"] }, "period": { "duration": "2i" } }),
        ),
    ]);
    let two = body(
        call("polars.col", json!({ "name": { "columns": ["a", "k"] } })),
        Vec::new(),
    );
    for method in [agg(rolled.clone()), listed(rolled)] {
        let walk = selected(on("v", vec![method]));
        assert_eq!(refused_by(&walk), rule(Rule::RollingStandsInNoElementBody));
    }
    for method in [agg(two.clone()), evaluated(two)] {
        let walk = selected(on("v", vec![method]));
        assert_eq!(refused_by(&walk), rule(Rule::BodyGivesOneColumn));
    }
    let walk = selected(body(element(), Vec::new()));
    assert_eq!(refused_by(&walk), rule(Rule::ElementOnlyInABody));
    // `first()` and `col("")` are the element in an array body.
    for root in [
        call("polars.first", json!({})),
        call("polars.col", json!({ "name": { "columns": [""] } })),
    ] {
        let walk = selected(on("v", vec![evaluated(body(root, Vec::new()))]));
        assert_eq!(given(&walk), array(Dtype::Int64, 3));
    }
}
