//! Executing group-by steps and inspecting their reports and outputs.

use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{Dtype, Location, Resolution, Segment, StepId, TimeZonePolicy};
use polars::prelude::*;
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, grouping, many,
    named, step, working_rows,
};

fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

/// The key `k` of a group by.
fn by_k() -> Value {
    json!({ "list": [column_argument("k")] })
}

fn finish(entry: &str, arguments: Value) -> Value {
    call(entry, arguments)
}

fn len() -> Value {
    finish("LazyGroupBy.len", json!({}))
}

/// A `having` that keeps the groups in which the Boolean `b` is true on every row.
fn having() -> Value {
    finish(
        "LazyGroupBy.having",
        json!({ "predicates": many(vec![col_then("b", vec![call("Expr.all", json!({}))])]) }),
    )
}

/// Four rows of a key, an integer, a float and a Boolean.
fn table() -> DataFrame {
    df!(
        "k" => ["a", "b", "a", "b"],
        "x" => [1_i64, 2, 3, 4],
        "y" => [0.5_f64, 1.5, 2.5, 3.5],
        "b" => [true, false, true, true],
    )
    .expect("a table")
}

fn run(steps: Vec<Value>) -> Report {
    Document::read(&document(steps), TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &dageist_engine_contract::Inputs::new(),
            &working_rows(&table()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema")
}

fn location_of(id: &str, way: Vec<Segment>) -> Location {
    way.into_iter().fold(
        Location::of_step(0, Some(StepId::new(id).expect("an id"))),
        Location::then,
    )
}

#[test]
fn a_group_by_that_ends_in_one_finishing_call_is_a_step_that_gives_a_table() {
    let report = run(vec![grouping(
        "g",
        json!({ "by": by_k(), "maintain_order": { "boolean": true } }),
        vec![having(), len()],
    )]);
    let [group] = report.steps() else {
        panic!("one step")
    };
    match group.outcome() {
        Outcome::Valid { schema, .. } => {
            let columns: Vec<(String, Dtype)> = schema
                .iter()
                .map(|field| (field.name().to_owned(), field.dtype().clone()))
                .collect();
            assert_eq!(
                columns,
                [
                    ("k".to_owned(), Dtype::String),
                    ("len".to_owned(), Dtype::UInt32)
                ]
            );
        }
        other => panic!("not valid: {other:?}"),
    }
}

#[test]
fn an_aggregate_that_does_not_aggregate_is_reported_as_a_list_for_each_group() {
    let sum = crate::support::col_then("x", vec![call("Expr.sum", json!({}))]);
    let plus_one = crate::support::col_then(
        "x",
        vec![call(
            "Expr.add",
            json!({ "other": crate::support::integer_literal(1) }),
        )],
    );
    let report = run(vec![grouping(
        "g",
        json!({ "by": by_k() }),
        vec![finish(
            "LazyGroupBy.agg",
            json!({
                "named_aggs": named(vec![("total", sum), ("shifted", plus_one)])
            }),
        )],
    )]);
    let [group] = report.steps() else {
        panic!("one step")
    };
    let Outcome::Valid { schema, .. } = group.outcome() else {
        panic!("not valid: {:?}", group.outcome())
    };
    assert_eq!(schema.get("total"), Some(&Dtype::Int64));
    assert_eq!(
        schema.get("shifted"),
        Some(&Dtype::List(Box::new(Dtype::Int64)))
    );
    // The dtypes the report gives of the expressions are what they give in the group: the column
    // alone is the list of its values, and its sum is one value.
    let dtype_after = |parameter_of: usize, methods: usize| {
        let location = location_of(
            "g",
            vec![
                Segment::Method(0),
                parameter("named_aggs"),
                Segment::Value(parameter_of),
            ],
        );
        let expression = group
            .expressions()
            .iter()
            .find(|expression| expression.location() == &location)
            .unwrap_or_else(|| panic!("no expression at {location}"));
        let resolved = if methods == 0 {
            expression.root()
        } else {
            &expression.methods()[methods - 1]
        };
        match resolved {
            Resolution::Dtype(dtype) => dtype.clone(),
            other => panic!("not one dtype: {other:?}"),
        }
    };
    assert_eq!(dtype_after(0, 0), Dtype::List(Box::new(Dtype::Int64)));
    assert_eq!(dtype_after(0, 1), Dtype::Int64);
    assert_eq!(dtype_after(1, 1), Dtype::List(Box::new(Dtype::Int64)));
}

#[test]
fn a_key_read_in_an_aggregate_is_no_second_column_of_its_name_in_what_the_report_says() {
    // The window of `x` is ordered by the key, which the expression of the key says alone as the
    // column `k`, which an aggregate of that name beside the key is not.
    let ordered = col_then(
        "x",
        vec![call(
            "Expr.over",
            json!({ "order_by": many(vec![column_argument("k")]) }),
        )],
    );
    let report = run(vec![grouping(
        "g",
        json!({ "by": by_k() }),
        vec![finish(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![ordered]) }),
        )],
    )]);
    let [group] = report.steps() else {
        panic!("one step")
    };
    assert!(
        matches!(group.outcome(), Outcome::Valid { .. }),
        "{:?}",
        group.outcome()
    );
    for expression in group.expressions() {
        for resolved in std::iter::once(expression.root()).chain(expression.methods()) {
            assert!(
                !matches!(resolved, Resolution::Refused(_)),
                "{} says {resolved:?}",
                expression.location()
            );
        }
    }
}

#[test]
fn what_is_still_to_be_picked_in_a_call_after_group_by_makes_the_step_incomplete() {
    let hole = crate::support::hole();
    let report = run(vec![grouping(
        "g",
        json!({ "by": by_k() }),
        vec![finish(
            "LazyGroupBy.agg",
            json!({ "named_aggs": named(vec![("total", hole)]) }),
        )],
    )]);
    let [group] = report.steps() else {
        panic!("one step")
    };
    let Outcome::Incomplete { location } = group.outcome() else {
        panic!("not incomplete: {:?}", group.outcome())
    };
    assert_eq!(
        location,
        &location_of(
            "g",
            vec![
                Segment::Method(0),
                parameter("named_aggs"),
                Segment::Value(0),
                Segment::Root
            ]
        )
    );
}

#[test]
fn a_step_that_groups_runs_before_the_steps_after_it_and_gives_them_its_table() {
    let report = run(vec![
        grouping("g", json!({ "by": by_k() }), vec![len()]),
        step(
            "sorted",
            "LazyFrame.sort",
            json!({ "by": json!({ "list": [column_argument("len")] }) }),
        ),
    ]);
    assert_eq!(report.steps().len(), 2);
    assert!(matches!(report.steps()[0].outcome(), Outcome::Valid { .. }));
    assert!(matches!(report.steps()[1].outcome(), Outcome::Valid { .. }));
}
