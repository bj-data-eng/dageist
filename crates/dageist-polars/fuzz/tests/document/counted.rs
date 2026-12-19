//! The taken-array window control on the pinned native fixture.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, fixture_engine,
    integer_literal, many, step,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Inputs, RefusalSource, Rule, TimeZonePolicy};
use polars::prelude::*;
use serde_json::{Value, json};

fn source() -> DataFrame {
    // A column of arrays of two integers each, which a list casts to.
    let lists = Series::new(
        "arr".into(),
        [[1_i64, 2], [3, 4], [5, 6]].map(|pair| Series::new("".into(), pair)),
    );
    let arrays = lists
        .cast(&DataType::Array(Box::new(DataType::Int64), 2))
        .expect("lists of two cast to arrays of two");
    df!(
        "a" => [1_i64, 2, 3],
        "b" => ["x", "y", "z"],
        "f" => [true, false, true],
        "k" => [1_i64, 1, 2],
    )
    .expect("the table")
    .hstack(&[arrays.into()])
    .expect("a column of three rows")
}

/// A table another table joins: `rk` holds integers.
fn inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame_from_lazy(
                df!("ra" => ["x", "y", "z"], "rk" => [1_i64, 2, 3])
                    .expect("the other table")
                    .lazy(),
            ),
        )
        .expect("a first input");
    inputs
}

fn walk_of(entry: &str, arguments: Value) -> Walk {
    let document = Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    document
        .run_frame(
            &inputs(),
            &fixture_engine().frame_from_lazy(source().lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a report")
        .steps()[0]
        .walk()
        .clone()
}

/// The walk of a select of `items`.
fn select_of(items: Vec<Value>) -> Walk {
    walk_of("LazyFrame.select", json!({ "exprs": many(items) }))
}

fn head(n: i64) -> Value {
    call("Expr.head", json!({ "n": integer_literal(n) }))
}

fn on(name: &str, calls: Vec<Value>) -> Value {
    col_then(name, calls)
}

fn refusal_source(walk: &Walk) -> RefusalSource {
    walk.refusal().expect("a refusal").refusal().source()
}

#[test]
fn is_in_given_a_taken_array_is_refused_by_a_window_and_given_an_array_is_not() {
    // Python Polars 2.2.0: the sum of `a` asked of the first array of a column of arrays is the
    // value of every row of its group, and asked of the first one that `head` took of it is
    // not. A list is the same, and a column of the values' own dtype is their set, which
    // carries nothing.
    let asked_of = |other: Value| {
        select_of(vec![on(
            "a",
            vec![
                call("Expr.sum", json!({})),
                call("Expr.is_in", json!({ "other": other })),
                call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![column_argument("k")]) }),
                ),
            ],
        )])
    };
    let first = on("arr", vec![call("Expr.first", json!({}))]);
    assert_eq!(asked_of(first).refusal(), None);
    let taken = on("arr", vec![call("Expr.first", json!({})), head(1)]);
    assert_eq!(
        refusal_source(&asked_of(taken)),
        RefusalSource::Rule(Rule::WindowInputIsNotCounted)
    );
}
