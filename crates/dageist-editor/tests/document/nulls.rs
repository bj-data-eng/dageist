//! What a step report says of nulls, replacements, comparisons and casts.

use crate::support::{
    RequestContext, call, chain, col_call, document, engine_context, field, field_then,
    fixture_engine, many, native_dtype, step, whole, working_rows,
};
use dageist_catalog::allowed::{Context, Outer, Representative, Shape};
use dageist_editor::allowed::{After, Place as OfferPlace};
use dageist_editor::document::{Document, Outcome, Report, Walk};
use dageist_engine_contract::{Inputs, RefusalSource, Rule, Segment};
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
        &Document::read(&document(vec![step("s", entry, arguments)])).expect("a document"),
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
            engine_context(&RequestContext::local()),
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

fn item(at: usize) -> Vec<Segment> {
    vec![Segment::Parameter("exprs".to_owned()), Segment::Item(at)]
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

fn join_on_a_column_of(dtype: &DataType, key: Value) -> Report {
    let working = df!("x" => [1_i64, 1, 2])
        .expect("the table")
        .lazy()
        .select([col("x").cast(dtype.clone())])
        .collect()
        .expect("the column cast to its dtype");
    let given = json!({
        "left_on": many(vec![key]),
        "right_on": many(vec![field("rk")]),
        "other": { "table": "other" },
    });
    ran_on(
        &Document::read(&document(vec![step("s", "LazyFrame.join", given)])).expect("a document"),
        &working,
    )
}

#[test]
fn a_replacement_given_many_new_values_beside_one_old_value_is_reported_at_the_replacement() {
    // The sum of a column is one value, and the column `a` is three.
    let one_old = call(
        "Expr.replace",
        json!({ "old": field_then("k", vec![call("Expr.sum", json!({}))]), "new": field("a") }),
    );
    let report = report_of(
        "LazyFrame.select",
        select(vec![chain(
            json!({ "entry": "polars.col", "arguments": { "name": { "columns": ["b"] } } }),
            vec![one_old],
        )]),
    );
    let refusal = walk(&report).refusal().expect("the walk refuses it");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::ReplacementValuesMatchInNumber)
    );
    assert_eq!(
        refusal.place().path(),
        [item(0), vec![Segment::Link(0)]].concat()
    );
}

#[test]
fn a_method_that_follows_a_condition_of_identical_values_beside_many_predicates_is_not_one_value() {
    // `when(f).then(1).otherwise(1).mod(1)`: the values are one expression, so Polars may drop
    // the predicate and the condition is one value or three, and a method that gives a value for
    // each of what it follows, as the remainder does, gives the same number. It is no aggregate
    // that gives one value of any, so what is not counted is still not counted after it: Polars
    // allows the strict replacement with a default of three that it would refuse beside one value.
    let one = || {
        json!({ "expression": { "start": call("polars.lit", json!({
            "value": { "integer": 1 }, "dtype": dtype("Int32") })), "then": [] } })
    };
    let condition = json!({ "expression": {
        "start": call("polars.when", json!({ "predicates": many(vec![field("f")]) })),
        "then": [
            call("When.then", json!({ "statement": one() })),
            call("Then.otherwise", json!({ "statement": one() })),
            call("Expr.mod", json!({ "other": whole(1) })),
            call("Expr.replace_strict", json!({
                "old": field("a"), "new": field("f"), "default": field("f") })),
        ],
    } });
    let report = report_of("LazyFrame.select", select(vec![condition]));
    assert_eq!(walk(&report).refusal(), None);
    assert!(matches!(outcome(&report), Outcome::Valid { .. }));
}

#[test]
fn a_new_value_and_a_default_of_other_dtypes_are_not_known_to_have_a_supertype() {
    // `new` is whole numbers and the default is text; each is judged apart, so whether Polars
    // finds a dtype for both is not said, and nothing is refused.
    let replace = call(
        "Expr.replace_strict",
        json!({ "old": field("a"), "new": field("a"), "default": field("b") }),
    );
    let walked = report_of(
        "LazyFrame.select",
        select(vec![field_then("a", vec![replace])]),
    );
    assert_eq!(walk(&walked).refusal(), None);
    assert!(walk(&walked).not_known().is_some());
}

#[test]
fn the_bounds_of_an_interval_of_other_dtypes_are_not_known_to_have_a_supertype() {
    // The receiver and both bounds meet in one dtype, so a bound of another dtype than the other
    // is not judged beside the receiver alone: a whole number and a truth value find none beside a
    // decimal, where each finds one beside it apart. Nothing is refused, and what follows is not
    // known.
    let interval = call(
        "Expr.is_between",
        json!({ "lower_bound": field("a"), "upper_bound": field("f") }),
    );
    let walked = report_of(
        "LazyFrame.select",
        select(vec![field_then("f", vec![interval])]),
    );
    assert_eq!(walk(&walked).refusal(), None);
    assert!(walk(&walked).not_known().is_some());
    // Bounds of one dtype are judged as they are.
    let same = call(
        "Expr.is_between",
        json!({ "lower_bound": field("a"), "upper_bound": field("k") }),
    );
    let known = report_of(
        "LazyFrame.select",
        select(vec![field_then("a", vec![same])]),
    );
    assert_eq!(walk(&known).refusal(), None);
    assert!(walk(&known).not_known().is_none());
}

#[test]
fn a_test_of_closeness_given_a_number_without_a_dtype_beside_a_date_does_not_say_what_it_gives() {
    // Polars refuses a date and a number typed without a dtype as ambiguous for this test, where
    // it takes a typed number, so what the test gives of them is not said, as it is beside a
    // number, which the number adapts to.
    let close = call("Expr.is_close", json!({ "other": whole(1) }));
    let as_a_date = call("Expr.cast", json!({ "dtype": dtype("Date") }));
    let after_a_date = report_of(
        "LazyFrame.select",
        select(vec![field_then(
            "a",
            vec![as_a_date, close.clone(), call("Expr.is_null", json!({}))],
        )]),
    );
    let outer = walk(&after_a_date)
        .expressions()
        .last()
        .expect("the expression");
    assert_eq!(outer.places()[2], None);
    let after_a_number = report_of(
        "LazyFrame.select",
        select(vec![field_then(
            "a",
            vec![close, call("Expr.is_null", json!({}))],
        )]),
    );
    assert_eq!(
        walk(&after_a_number)
            .expressions()
            .last()
            .expect("the expression")
            .places()[1],
        Some(OfferPlace::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Boolean,
                shape: Shape::Many
            }
        ))
    );
}

#[test]
fn a_cast_gives_the_dtype_it_is_told_and_the_walk_follows_it() {
    let cast = call(
        "Expr.cast",
        json!({ "dtype": dtype("Int32"), "strict": { "flag": true } }),
    );
    let report = report_of(
        "LazyFrame.select",
        select(vec![field_then(
            "a",
            vec![cast, call("Expr.is_null", json!({}))],
        )]),
    );
    let places = walk(&report).expressions()[0].places();
    // After the cast the chain has the dtype it was told, and a test for a null follows it.
    assert_eq!(
        places[1],
        Some(OfferPlace::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Int32,
                shape: Shape::Many
            }
        ))
    );
    assert_eq!(walk(&report).refusal(), None);
    let only = report_of(
        "LazyFrame.select",
        select(vec![field_then(
            "a",
            vec![call("Expr.cast", json!({ "dtype": dtype("Int32") }))],
        )]),
    );
    assert_eq!(dtype_of_the_column(&only), DataType::Int32);
}

#[test]
fn a_cast_to_a_dtype_the_tables_do_not_cover_leaves_what_follows_not_known() {
    // A list of lists is no representative dtype, so nothing is said of what a cast to it gives.
    let cast = call(
        "Expr.cast",
        json!({ "dtype": dtype("List(List(Float64))") }),
    );
    let report = report_of(
        "LazyFrame.select",
        select(vec![field_then(
            "a",
            vec![cast, call("Expr.is_null", json!({}))],
        )]),
    );
    assert_eq!(walk(&report).refusal(), None);
    assert!(walk(&report).not_known().is_some());
}

#[test]
fn a_missing_comparison_of_a_column_whose_dtype_is_not_known_is_not_judged_in_a_joins_key() {
    // A list of lists is no representative dtype, so the dtype of what a cast to it gives is not
    // known and whether it holds the number cannot be said: the walk neither refuses the key nor
    // takes it, but says that it cannot tell.
    let cast = || {
        call(
            "Expr.cast",
            json!({ "dtype": dtype("List(List(Float64))") }),
        )
    };
    for method in ["Expr.eq_missing", "Expr.ne_missing"] {
        let beside = chain(
            col_call("x"),
            vec![cast(), call(method, json!({ "other": whole(300) }))],
        );
        let swapped = chain(
            call("polars.lit", json!({ "value": { "integer": 300 } })),
            vec![call(
                method,
                json!({ "other": field_then("x", vec![cast()]) }),
            )],
        );
        for (form, key) in [("beside", beside), ("swapped", swapped)] {
            let report = join_on_a_column_of(&DataType::Int64, key);
            assert_eq!(walk(&report).refusal(), None, "{method} {form}");
            assert!(walk(&report).not_known().is_some(), "{method} {form}");
        }
    }
}

#[test]
fn a_null_literal_of_another_dtype_given_to_a_fill_leaves_what_it_gives_not_known() {
    // Polars gives the supertype of the two in its plan, and the dtype of what it fills in the
    // rows where the null is folded away, for a list, so the walk does not say which.
    let filler = chain(
        json!({
            "entry": "polars.lit",
            "arguments": { "value": { "flag": null }, "dtype": dtype("Float64") },
        }),
        Vec::new(),
    );
    let fill = call("Expr.fill_null", json!({ "value": filler }));
    let report = report_of(
        "LazyFrame.select",
        select(vec![field_then(
            "a",
            vec![fill, call("Expr.is_null", json!({}))],
        )]),
    );
    let outer = walk(&report).expressions().last().expect("the expression");
    assert_eq!(outer.places()[1], None);
    assert_eq!(walk(&report).refusal(), None);
}
