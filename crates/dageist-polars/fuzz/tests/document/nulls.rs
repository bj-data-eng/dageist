//! Native reports for identical condition branches and the actual cast schema.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, fixture_engine,
    integer_literal, many, native_dtype, step, working_rows,
};
use dageist_editor::document::{Document, Outcome, Report, Walk};
use dageist_engine_contract::{Inputs, TimeZonePolicy};
use polars::prelude::*;
use serde_json::{Value, json};

fn source() -> DataFrame {
    df!(
        "a" => [1_i64, 2, 3],
        "b" => ["x", "y", "z"],
        "f" => [true, false, true],
        "k" => [1_i64, 1, 2],
    )
    .expect("the table")
}

fn report_of(entry: &str, arguments: Value) -> Report {
    ran_on(
        &Document::read(
            &document(vec![step("s", entry, arguments)]),
            TimeZonePolicy::Validate,
        )
        .expect("a document"),
        &source(),
    )
}

fn ran_on(document: &Document, working: &DataFrame) -> Report {
    let right = df!("ra" => [1_i64, 2, 3], "rk" => [1_i64, 2, 3]).expect("the other table");
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame_from_lazy(right.lazy()),
        )
        .expect("a first input");
    document
        .run_on(
            &inputs,
            &working_rows(working),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema")
}

fn walk(report: &Report) -> &Walk {
    report.steps()[0].walk()
}

fn outcome(report: &Report) -> &Outcome {
    report.steps()[0].outcome()
}

fn select(items: Vec<Value>) -> Value {
    json!({ "exprs": many(items) })
}

fn dtype(word: &str) -> Value {
    json!({ "dtype": word })
}

/// The Polars dtype of the one column the report gives, which the step must have run for.
fn dtype_of_the_column(report: &Report) -> DataType {
    let step = &report.steps()[0];
    assert!(
        matches!(step.outcome(), Outcome::Valid { .. }),
        "{:?}",
        step.outcome()
    );
    step.schema()
        .expect("a schema")
        .iter()
        .next()
        .map(|field| native_dtype(field.dtype()))
        .expect("a column")
}

#[test]
fn a_method_that_follows_a_condition_of_identical_values_beside_many_predicates_is_not_one_value_in_a_native_report()
 {
    // `when(f).then(1).otherwise(1).mod(1)`: the values are one expression, so Polars may drop
    // the predicate and the condition is one value or three, and a method that gives a value for
    // each of what it follows, as the remainder does, gives the same number. It is no aggregate
    // that gives one value of any, so what is not counted is still not counted after it: Polars
    // allows the strict replacement with a default of three that it would refuse beside one value.
    let one = || {
        json!({ "expression": { "root": call("polars.lit", json!({
            "value": { "integer": 1 }, "dtype": dtype("Int32") })), "methods": [] } })
    };
    let condition = json!({ "expression": {
        "root": call("polars.when", json!({ "predicates": many(vec![column_argument("f")]) })),
        "methods": [
            call("When.then", json!({ "statement": one() })),
            call("Then.otherwise", json!({ "statement": one() })),
            call("Expr.mod", json!({ "other": integer_literal(1) })),
            call("Expr.replace_strict", json!({
                "old": column_argument("a"), "new": column_argument("f"), "default": column_argument("f") })),
        ],
    } });
    let report = report_of("LazyFrame.select", select(vec![condition]));
    assert_eq!(walk(&report).refusal(), None);
    assert!(matches!(outcome(&report), Outcome::Valid { .. }));
}

#[test]
fn a_cast_to_int32_reports_its_actual_schema() {
    let only = report_of(
        "LazyFrame.select",
        select(vec![col_then(
            "a",
            vec![call("Expr.cast", json!({ "dtype": dtype("Int32") }))],
        )]),
    );
    assert_eq!(dtype_of_the_column(&only), DataType::Int32);
}
