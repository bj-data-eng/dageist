//! Independent native Polars controls and observations joined with the editor walk.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    fixture_engine, integer_literal, many, named, parameter_scalar, step,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::{
    Dtype, Inputs, ListOrigin, RefusalSource, Resolution, Rule, Segment, TimeZonePolicy,
};
use dageist_polars::polars_types::from_polars_schema;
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

/// A table another table joins: `ra` is a string column, `rk` an integer column.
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
        .add_parameter(
            "cutoff",
            parameter_scalar(Scalar::new(DataType::Int64, AnyValue::Int64(2))),
        )
        .expect("a value");
    inputs
        .add_parameter(
            "on",
            parameter_scalar(Scalar::new(DataType::Boolean, AnyValue::Boolean(true))),
        )
        .expect("a Boolean");
    inputs
        .add_list(
            "holidays",
            ListOrigin::Parameter,
            fixture_engine()
                .connected_column_from_native(Series::new("holidays".into(), [1_i64, 2])),
        )
        .expect("a list");
    inputs
}

fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

fn document_of(entry: &str, arguments: Value) -> Document {
    Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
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

/// The expression of `walk` at the way `path` from the step.
fn expression_at<'a>(walk: &'a Walk, path: &[Segment]) -> &'a WalkedExpression {
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .unwrap_or_else(|| panic!("no expression at {path:?}"))
}

fn after(dtype: Representative, shape: ResultLength) -> After {
    After::Value {
        dtype,
        result_length: shape,
    }
}

fn at(context: Context, after: After) -> Option<InsertionPoint> {
    Some(InsertionPoint::new(context, after))
}

fn item(name: &str, at: usize) -> Vec<Segment> {
    vec![parameter(name), Segment::Item(at)]
}

/// The expression argument with the connected input `name` as its root, followed by the methods
/// `then`.
fn from_input(name: &str, then: Vec<Value>) -> Value {
    expression_from(json!({ "input": name }), then)
}

/// The step that adds the column `day` from `expression`.
fn adding_day(expression: Value) -> Walk {
    walk_of(
        "LazyFrame.with_columns",
        json!({ "named_exprs": named(vec![("day", expression)]) }),
    )
}

#[test]
fn a_literal_without_dtype_is_the_dtype_polars_gives_it_and_is_no_predicate_with_polars_control() {
    // `lit(1)` is an `Int32` by itself, which Polars refuses as a filter predicate when it runs.
    let table = source().lazy();
    assert!(table.filter(lit(1)).collect().is_err());
    let walk = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![],
        )]) }),
    );
    let refusal = walk.refusal().expect("an integer is no predicate");
    assert!(refusal.at_end());
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
}

#[test]
fn a_literal_without_dtype_that_ends_a_condition_takes_the_dtype_of_the_values_beside_it_with_polars_control()
 {
    // `when(f).then(a).otherwise(0)`: the literal adapts to the integers `a` holds, so the
    // condition gives `Int64`, as Polars gives it.
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument("a") })),
            call("Then.otherwise", json!({ "statement": integer_literal(0) })),
            call("Expr.is_null", json!({})),
        ],
    );
    let adapted = source()
        .lazy()
        .select([when(col("f")).then(col("a")).otherwise(lit(0))])
        .collect_schema()
        .expect("Polars resolves it");
    assert_eq!(adapted.get("a"), Some(&DataType::Int64));
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![condition]) }),
    );
    let select = Context::step(Outer::Select);
    assert_eq!(
        expression_at(&walk, &item("exprs", 0)).insertion_points()[2..],
        [
            at(
                select,
                after(Representative::Int64, ResultLength::FrameLength)
            ),
            at(
                select,
                after(Representative::Boolean, ResultLength::FrameLength)
            ),
        ]
    );
}

#[test]
fn a_connected_list_is_refused_where_the_rows_of_the_table_are_needed_with_polars_control() {
    // Polars refuses the same step where the rows run: a column of two values cannot be added to a
    // table of three rows.
    let failed = source()
        .lazy()
        .with_columns([lit(Series::new("day".into(), [1_i64, 2])).alias("day")])
        .collect();
    assert!(failed.is_err(), "Polars takes a list of two for three rows");

    let walk = adding_day(from_input("holidays", vec![]));
    let refusal = walk.refusal().expect("a connected list is not the rows");
    assert!(refusal.at_end());
    let said = refusal.refusal().reason();
    assert!(
        said.contains("A connected list") && said.contains("a column of another table"),
        "{said}"
    );
    // The same of an expression that goes on from the list and still gives a count of its values.
    let sorted = adding_day(from_input("holidays", vec![call("Expr.sort", json!({}))]));
    let said = sorted.refusal().expect("a refusal").refusal().reason();
    assert!(said.contains("a column of another table"), "{said}");
}

#[test]
fn the_report_gives_each_expression_its_context_and_what_each_method_follows() {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    let document = document_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then(
            "a",
            vec![call("Expr.cum_sum", json!({}))],
        )]) }),
    );
    let report = document
        .run_frame(
            &inputs(),
            &fixture_engine().frame_from_lazy(source().lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a report");
    let step = &report.steps()[0];
    let found = step
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == item("exprs", 0).as_slice())
        .expect("the item");
    // The walk owns the context and the locations, and is the one the step gives.
    let walk = step.walk();
    assert_eq!(
        walk,
        &document.steps()[0]
            .walk(
                0,
                &from_polars_schema(source().schema()),
                &inputs().facts(context.engine, context.request),
                context.questions()
            )
            .expect("the in-process engine answers")
    );
    let select = Context::step(Outer::Select);
    let walked = expression_at(walk, &item("exprs", 0));
    assert_eq!(walked.context(), Some(select));
    assert_eq!(
        walked.insertion_points(),
        [
            at(
                select,
                after(Representative::Int64, ResultLength::FrameLength)
            ),
            at(
                select,
                after(Representative::Int64, ResultLength::FrameLength)
            ),
        ]
    );
    // Polars' own answer is beside it.
    assert!(matches!(found.root(), Resolution::Dtype(Dtype::Int64)));
}

#[test]
fn an_expression_after_a_refused_one_is_walked_all_the_same() {
    // `dt.date` of integers is refused by the tables, so the step stops there when it is built; the
    // second expression is walked all the same.
    let document = document_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![
            col_then("a", vec![call("Expr.dt.date", json!({}))]),
            col_then("b", vec![call("Expr.is_null", json!({}))]),
        ]) }),
    );
    let report = document
        .run_frame(
            &inputs(),
            &fixture_engine().frame_from_lazy(source().lazy()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a report");
    let step = &report.steps()[0];
    assert!(step.walk().refusal().is_some());
    let second = expression_at(step.walk(), &item("exprs", 1));
    assert_eq!(second.calls().len(), 2);
    assert!(second.calls()[1].verdict().is_some_and(|v| v.is_allowed()));
}
