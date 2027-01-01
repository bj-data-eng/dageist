//! List and array classes and widths reported by the document walk.

use std::collections::BTreeMap;

use dageist_catalog::allowed::{Inner, Representative};
use dageist_editor::allowed::After;
use dageist_editor::document::Document;
use dageist_engine_contract::{Dtype, Field, Inputs, Schema, Segment, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_call, column_argument, document, engine_context, expression_from,
    many, step,
};

/// The name of the column that holds lists or arrays of `class`.
fn column_of(class: Representative) -> String {
    class.name().replace(['(', ')', ','], "_").replace(' ', "")
}

#[test]
fn the_walk_names_the_classes_of_the_columns_by_the_tables() {
    let scalar = Dtype::Int64;
    let list = Dtype::List(Box::new(scalar.clone()));
    let array = Dtype::Array(Box::new(scalar.clone()), 2);
    let record = Dtype::Struct(vec![Field::new("x", scalar)]);
    let beyond = [
        ("deep_list", Dtype::List(Box::new(list))),
        ("deep_array", Dtype::List(Box::new(array))),
        (
            "deep_struct",
            Dtype::List(Box::new(Dtype::List(Box::new(record)))),
        ),
    ];
    // The schema has a column of every measured list or array class and three deeper columns.
    let schema = Schema::try_from_columns(
        Representative::ALL
            .into_iter()
            .filter(|class| class.is_nested())
            .map(|class| Field::new(column_of(class), class.example_dtype()))
            .chain(
                beyond
                    .iter()
                    .map(|(name, dtype)| Field::new(*name, dtype.clone())),
            )
            .collect(),
    )
    .expect("distinct column names");
    let classes: BTreeMap<&str, Option<Representative>> = schema
        .iter()
        .map(|field| (field.name(), Representative::of(field.dtype())))
        .collect();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        assert_eq!(classes[column_of(class).as_str()], Some(class));
    }
    for (column, _) in beyond {
        assert_eq!(classes[column], None, "{column} is beyond one level");
    }
}

fn walked_class(schema: &Schema, expression: Value) -> Option<Representative> {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let inputs = Inputs::new();
    let facts = inputs.facts(context.engine, context.request);
    let walk = document.steps()[0]
        .walk(0, schema, &facts, context.questions())
        .expect("a walk");
    walk.expressions()
        .iter()
        .find(|walked| walked.location().path() == path)
        .and_then(|walked| walked.insertion_points().last().copied().flatten())
        .and_then(|insertion_point| match insertion_point.after() {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        })
}

#[test]
fn the_walk_claims_an_array_only_when_the_arrays_have_the_same_width() {
    let two = column_of(Representative::Array(Inner::Int64));
    let three = "arr_wide";
    let schema = Schema::try_from_columns(vec![
        Field::new(&two, Dtype::Array(Box::new(Dtype::Int64), 2)),
        Field::new(three, Dtype::Array(Box::new(Dtype::Int64), 3)),
    ])
    .expect("distinct column names");
    let on = |column: &str, methods: Vec<Value>| expression_from(col_call(column), methods);
    let true_literal = || {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": true } })),
            vec![],
        )
    };
    let condition = |then: &str, otherwise: &str| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![true_literal()]) }),
            ),
            vec![
                call("When.then", json!({ "statement": column_argument(then) })),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument(otherwise) }),
                ),
            ],
        )
    };
    let different = [
        (
            "an array of two plus an array of three",
            on(
                &two,
                vec![call("Expr.add", json!({ "other": column_argument(three) }))],
            ),
        ),
        (
            "an array of two filled with an array of three",
            on(
                &two,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(three) }),
                )],
            ),
        ),
        (
            "an array of three filled with an array of two",
            on(
                three,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(&two) }),
                )],
            ),
        ),
        (
            "a condition of an array of two and of three",
            condition(&two, three),
        ),
        (
            "a condition of an array of three and of two",
            condition(three, &two),
        ),
    ];
    let same = [
        (
            "an array of two filled with an array of two",
            on(
                &two,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(&two) }),
                )],
            ),
        ),
        ("a condition of two arrays of two", condition(&two, &two)),
        (
            "an array of three plus an array of three",
            on(
                three,
                vec![call("Expr.add", json!({ "other": column_argument(three) }))],
            ),
        ),
    ];

    for (label, expression) in different {
        let claimed = walked_class(&schema, expression);
        assert!(
            !matches!(claimed, Some(Representative::Array(_))),
            "{label}: {claimed:?}"
        );
    }
    for (label, expression) in same {
        assert_eq!(
            walked_class(&schema, expression),
            Some(Representative::Array(Inner::Int64)),
            "{label}",
        );
    }
}
