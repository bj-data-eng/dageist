//! List and array classes and widths reported by the document walk.

use std::collections::BTreeMap;

use dageist_catalog::allowed::{Inner, Representative, dtype_name};
use dageist_editor::allowed::After;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Field, Inputs, Schema, Segment, TimeUnit, TimeZonePolicy};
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

/// The walk of `expression` in a `select` of a table of the columns `columns`.
fn walked(columns: &[(&str, Dtype)], expression: Value) -> Walk {
    let schema = Schema::try_from_columns(
        columns
            .iter()
            .map(|(name, dtype)| Field::new(*name, dtype.clone()))
            .collect(),
    )
    .expect("distinct column names");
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
    document.steps()[0]
        .walk(0, &schema, &facts, context.questions())
        .expect("a walk")
}

/// The dtype that the walk claims for the last method of `expression`.
fn claimed(columns: &[(&str, Dtype)], expression: Value) -> Option<String> {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    walked(columns, expression)
        .expressions()
        .iter()
        .find(|walked| walked.location().path() == path)
        .and_then(|walked| walked.calls().last())
        .and_then(|call| call.verdict()?.allowance()?.result()?.dtype())
        .map(dtype_name)
}

/// A cast gives the dtype that the document names, whatever it follows, so what follows it is
/// judged of that dtype: a `List` that a cast gives of an `Array` meets the width rules no more,
/// and one of `Boolean` that it gives of a `List` of integers is not added beside a null.
#[test]
fn what_a_cast_gives_is_the_dtype_that_the_document_names() {
    let datetime =
        |unit: TimeUnit, zone: Option<&str>| Dtype::Datetime(unit, zone.map(str::to_owned));
    let columns = [
        ("at", datetime(TimeUnit::Milliseconds, None)),
        (
            "in_tokyo",
            datetime(TimeUnit::Milliseconds, Some("Asia/Tokyo")),
        ),
        ("in_utc", datetime(TimeUnit::Nanoseconds, Some("UTC"))),
        ("number", Dtype::Int64),
        ("flag", Dtype::Boolean),
        ("flags", Dtype::Array(Box::new(Dtype::Boolean), 2)),
    ];
    let read = |column: &str, methods: Vec<Value>| expression_from(col_call(column), methods);
    let after = |mut held: Value, method: Value| {
        held["expression"]["methods"]
            .as_array_mut()
            .expect("the methods")
            .push(method);
        held
    };
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let bare = |method: &str| call(method, json!({}));
    let naive = "Datetime(time_unit='us', time_zone=None)";
    let in_utc = "Datetime(time_unit='ns', time_zone='UTC')";
    for (column, methods, said) in [
        ("number", vec![cast(naive)], "Datetime(us)"),
        (
            "number",
            vec![cast("Duration(time_unit='ns')")],
            "Duration(ns)",
        ),
        ("number", vec![cast("Float32")], "Float32"),
        (
            "at",
            vec![
                bare("Expr.implode"),
                cast("List(Datetime(time_unit='ns', time_zone=None))"),
            ],
            "List(Datetime(ns))",
        ),
        (
            "number",
            vec![bare("Expr.implode"), cast("List(Float64)")],
            "List(Float64)",
        ),
        (
            "at",
            vec![cast(naive), bare("Expr.dt.month_start")],
            "Datetime(us)",
        ),
        (
            "in_tokyo",
            vec![cast(in_utc), bare("Expr.dt.month_start")],
            "Datetime(ns, UTC)",
        ),
        ("flags", vec![cast("List(Float64)")], "List(Float64)"),
    ] {
        assert_eq!(
            claimed(&columns, read(column, methods)).as_deref(),
            Some(said)
        );
    }
    // The zone is that of the cast too, by which the walk finds zones that clash.
    let moved = || read("in_tokyo", vec![cast(in_utc)]);
    let filled = |column: &str| {
        after(
            moved(),
            call(
                "Expr.fill_null",
                json!({ "value": read(column, Vec::new()) }),
            ),
        )
    };
    assert!(walked(&columns, filled("in_tokyo")).refusal().is_some());
    assert_eq!(walked(&columns, filled("in_utc")).refusal(), None);
    let listed = || read("flags", vec![cast("List(Float64)")]);
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![read("flag", Vec::new())]) }),
        ),
        vec![
            call("When.then", json!({ "statement": listed() })),
            call("Then.otherwise", json!({ "statement": listed() })),
        ],
    );
    for held in [
        after(listed(), call("Expr.add", json!({ "other": listed() }))),
        after(
            listed(),
            call(
                "Expr.fill_null",
                json!({ "value": read("flags", Vec::new()) }),
            ),
        ),
        condition,
    ] {
        assert_eq!(walked(&columns, held).refusal(), None);
    }
    let nothing = expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    );
    let added = after(
        read("number", vec![bare("Expr.implode"), cast("List(Boolean)")]),
        call("Expr.add", json!({ "other": nothing })),
    );
    assert!(walked(&columns, added).refusal().is_some());
}
