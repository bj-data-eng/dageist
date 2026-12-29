//! What the walk says of `list.eval` and its body: the dtype of each element, what the body gives,
//! how a column is read there and what the rules of a body refuse.
//!
//! The table holds `a` (`Int64`), `k` (`Int64`), `l` (a `List` of `Int64`), `ll` (a `List` of
//! lists of `Int64`) and `t` (a `List` of `Datetime(ms)`). Every expected value is worked out by
//! hand from what Python Polars 2.2.0 does with such a table and from the rules of the catalogue,
//! not read from a run.

use crate::support::{
    RequestContext, call, col_call, column_argument, document, engine_context, expression_from,
    grouping, integer_literal, many, schema, step,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Rule, Schema, Segment, TimeUnit, TimeZonePolicy,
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
        ("t", list(Dtype::Datetime(TimeUnit::Milliseconds, None))),
    ])
}

/// The walk of the document of one step.
fn walk_of(held: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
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

/// The body of the root `root` and the methods `then`.
fn body(root: Value, then: Vec<Value>) -> Value {
    expression_from(root, then)
}

fn evaluated(body: Value) -> Value {
    call("Expr.list.eval", json!({ "expr": body }))
}

/// `col(name)`, then `list.eval` of `held`, then the calls `then`.
fn on(name: &str, held: Value, then: Vec<Value>) -> Value {
    let mut calls = vec![evaluated(held)];
    calls.extend(then);
    expression_from(col_call(name), calls)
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
fn list_eval_gives_a_list_of_what_its_body_gives_of_the_elements() {
    let added = call("Expr.add", json!({ "other": integer_literal(1) }));
    let cases = [
        ("l", body(element(), vec![added]), list(Dtype::Int64)),
        (
            "l",
            body(element(), vec![call("Expr.sum", json!({}))]),
            list(Dtype::Int64),
        ),
        (
            "l",
            body(
                element(),
                vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
            ),
            list(Dtype::Boolean),
        ),
        // The elements of a list of lists are lists, whose sum is an `Int64` of each.
        (
            "ll",
            body(element(), vec![call("Expr.list.len", json!({}))]),
            list(Dtype::UInt32),
        ),
        ("ll", body(element(), vec![]), list(list(Dtype::Int64))),
        // The time unit of an element is that of the column.
        (
            "t",
            body(element(), vec![]),
            list(Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ),
    ];
    for (column, held, expected) in cases {
        let walk = selected(on(column, held.clone(), Vec::new()));
        assert_eq!(given(&walk), expected, "{column}: {held}");
    }
}

#[test]
fn a_body_after_a_body_and_a_body_in_a_body_read_the_elements_of_their_own_lists() {
    // A body on each element of `ll`, a list of `Int64`, whose own elements are `Int64`.
    let added = body(
        element(),
        vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
    );
    let walk = selected(on(
        "ll",
        body(element(), vec![evaluated(added)]),
        Vec::new(),
    ));
    assert_eq!(given(&walk), list(list(Dtype::Int64)));
    // The second body reads the elements that the first one gives.
    let lengths = body(element(), vec![call("Expr.list.len", json!({}))]);
    let walk = selected(on("ll", lengths, vec![evaluated(body(element(), vec![]))]));
    assert_eq!(given(&walk), list(Dtype::UInt32));
}

#[test]
fn first_nth_zero_and_the_empty_column_are_the_element_and_exclude_reads_the_table() {
    for root in [
        call("polars.first", json!({})),
        call(
            "polars.nth",
            json!({ "indices": { "list": [{ "integer": 0 }] } }),
        ),
        call("polars.col", json!({ "name": { "columns": [""] } })),
    ] {
        let walk = selected(on("l", body(root.clone(), vec![]), Vec::new()));
        assert_eq!(given(&walk), list(Dtype::Int64), "{root}");
    }
    // `first().exclude("k")` is the first column of the table, `a`, and no element.
    let excluded = body(
        call("polars.first", json!({})),
        vec![call(
            "Expr.exclude",
            json!({ "columns": { "columns": ["k"] } }),
        )],
    );
    let walk = selected(on("ll", excluded, Vec::new()));
    assert_eq!(given(&walk), list(Dtype::Int64));
}

#[test]
fn a_column_in_a_body_needs_a_value_for_each_row_where_polars_needs_it() {
    let reads = || {
        body(
            element(),
            vec![call("Expr.add", json!({ "other": column_argument("a") }))],
        )
    };
    let head = |n| call("Expr.head", json!({ "n": integer_literal(n) }));
    let first = call("Expr.first", json!({}));
    let held = |receiver: Vec<Value>| {
        let mut calls = receiver;
        calls.push(evaluated(reads()));
        expression_from(col_call("l"), calls)
    };
    let literal = || {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "list": [{ "integer": 1 }] } }),
            ),
            vec![evaluated(reads())],
        )
    };
    // In a select, a scalar and one value are broadcast to the rows.
    assert_eq!(refused_by(&selected(held(vec![]))), None);
    assert_eq!(refused_by(&selected(held(vec![first.clone()]))), None);
    assert_eq!(refused_by(&selected(held(vec![head(1)]))), None);
    assert_eq!(refused_by(&selected(literal())), None);
    assert_eq!(
        refused_by(&selected(held(vec![head(2)]))),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
    // In `agg`, a literal is taken and an aggregation or a count is not.
    assert_eq!(refused_by(&aggregated(held(vec![]))), None);
    assert_eq!(refused_by(&aggregated(literal())), None);
    for receiver in [vec![first.clone()], vec![head(1)]] {
        assert_eq!(
            refused_by(&aggregated(held(receiver))),
            rule(Rule::ColumnInABodyMeetsTheRows)
        );
    }
    // A window that follows evaluates the receiver for each group.
    let over = call(
        "Expr.over",
        json!({ "partition_by": many(vec![column_argument("k")]) }),
    );
    let mut windowed = vec![first.clone(), evaluated(reads())];
    windowed.push(over);
    assert_eq!(
        refused_by(&selected(expression_from(col_call("l"), windowed))),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
    // A body in a body reads the value of the row whatever it follows.
    let inner = body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    );
    let nested = body(
        element(),
        vec![
            call("Expr.first", json!({})),
            call("Expr.implode", json!({})),
            evaluated(inner),
        ],
    );
    assert_eq!(refused_by(&aggregated(on("l", nested, Vec::new()))), None);
}

#[test]
fn element_stands_in_no_context_outside_a_body() {
    assert_eq!(
        refused_by(&aggregated(expression_from(element(), vec![]))),
        rule(Rule::ElementOnlyInABody)
    );
}

#[test]
fn a_body_gives_one_column() {
    let two = body(
        call("polars.col", json!({ "name": { "columns": ["a", "k"] } })),
        vec![],
    );
    assert_eq!(
        refused_by(&selected(on("l", two, Vec::new()))),
        rule(Rule::BodyGivesOneColumn)
    );
}

#[test]
fn rolling_stands_in_no_body_of_a_list() {
    let rolled = body(
        element(),
        vec![
            call("Expr.sum", json!({})),
            call(
                "Expr.rolling",
                json!({ "index_column": { "columns": ["a"] }, "period": { "duration": "2i" } }),
            ),
        ],
    );
    assert_eq!(
        refused_by(&selected(on("l", rolled, Vec::new()))),
        rule(Rule::RollingStandsInNoListBody)
    );
}

#[test]
fn arg_sort_by_in_a_body_names_its_first_key() {
    let sorted = |key: Value| body(call("polars.arg_sort_by", json!({ "exprs": key })), vec![]);
    assert_eq!(
        refused_by(&selected(on(
            "l",
            sorted(body(element(), vec![])),
            Vec::new()
        ))),
        rule(Rule::ArgSortByNamesItsFirstKey)
    );
    let added = body(
        element(),
        vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
    );
    assert_eq!(
        refused_by(&selected(on("l", sorted(added), Vec::new()))),
        None
    );
}

#[test]
fn name_keep_takes_no_name_from_the_element_and_one_from_a_column_of_a_body() {
    let keep = || call("Expr.name.keep", json!({}));
    let element_alone = body(element(), vec![keep()]);
    assert_eq!(
        refused_by(&selected(on("l", element_alone, Vec::new()))),
        rule(Rule::NameKeepNeedsAColumn)
    );
    // After a literal receiver, `name.keep` names the result after the column of the body.
    let reads = body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    );
    let item = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }] } }),
        ),
        vec![evaluated(reads), keep()],
    );
    let walk = selected(item);
    assert_eq!(walk.refusal(), None);
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    let names = walk
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .and_then(|expression| expression.written_names())
        .expect("the names");
    assert_eq!(names, ["a".to_owned()]);
}
