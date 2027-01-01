//! What the walk knows of the methods that take another list: `list.concat`, `list.gather`, the
//! four `list.set_*` methods and `arr.dot`. The grid of the adapter's harness holds the walk to
//! Polars; these are the walk's own answers to a document, each with the rule it names.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Schema, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_call, column_argument, document, engine_context, expression_from,
    integer_literal, many, step,
};

fn array(element: Dtype, width: usize) -> Dtype {
    Dtype::Array(Box::new(element), width)
}

fn list(element: Dtype) -> Dtype {
    Dtype::List(Box::new(element))
}

fn schema() -> Schema {
    Schema::try_from_columns(vec![
        Field::new("two", array(Dtype::Int64, 2)),
        Field::new("also_two", array(Dtype::Int64, 2)),
        Field::new("three", array(Dtype::Int64, 3)),
        Field::new("nulls_three", array(Dtype::Null, 3)),
        Field::new("nulls_two", array(Dtype::Null, 2)),
        Field::new("integers", list(Dtype::Int64)),
        Field::new("nulls", list(Dtype::Null)),
        Field::new(
            "datetimes",
            list(Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ),
        Field::new("integer", Dtype::Int64),
        Field::new("words", list(Dtype::String)),
    ])
    .expect("distinct column names")
}

fn walked(expression: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let inputs = Inputs::new();
    let facts = inputs.facts(context.engine, context.request);
    Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .steps()[0]
        .walk(0, &schema(), &facts, context.questions())
        .expect("a walk")
}

fn on(column: &str, method: &str, argument: &str, other: Value) -> Value {
    expression_from(
        col_call(column),
        vec![call(method, json!({ argument: other }))],
    )
}

/// The name of the rule that refuses the expression, `None` where the walk does not.
fn refused_by(expression: Value) -> Option<String> {
    let walk = walked(expression);
    walk.refusal()
        .map(|refusal| match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        })
}

#[test]
fn arrays_of_two_widths_have_no_dot_product() {
    assert_eq!(
        refused_by(on("two", "Expr.arr.dot", "other", column_argument("three"))).as_deref(),
        Some("arrays-meet-at-one-width")
    );
    assert_eq!(
        refused_by(on(
            "two",
            "Expr.arr.dot",
            "other",
            column_argument("also_two")
        )),
        None
    );
}

#[test]
fn arrays_of_two_widths_are_not_joined_into_lists() {
    let other = |name: &str| many(vec![column_argument(name)]);
    assert_eq!(
        refused_by(on("two", "Expr.list.concat", "other", other("three"))).as_deref(),
        Some("arrays-meet-at-one-width")
    );
    assert_eq!(
        refused_by(on("two", "Expr.list.concat", "other", other("also_two"))),
        None
    );
    // An array of nulls that is joined is a null for each element, whatever its width.
    assert_eq!(
        refused_by(on("two", "Expr.list.concat", "other", other("nulls_three"))),
        None
    );
    assert_eq!(
        refused_by(on(
            "nulls_two",
            "Expr.list.concat",
            "other",
            other("also_two")
        )),
        None
    );
}

#[test]
fn an_array_of_nulls_that_concat_follows_is_the_width_it_is() {
    // Polars refuses it beside an array of another width at execution: only an array of nulls
    // given as an operand is free of the width.
    let other = |name: &str| many(vec![column_argument(name)]);
    assert_eq!(
        refused_by(on("nulls_two", "Expr.list.concat", "other", other("three"))).as_deref(),
        Some("arrays-meet-at-one-width")
    );
}

fn a_null() -> Value {
    call("polars.lit", json!({ "value": { "boolean": null } }))
}

const SETS: [&str; 4] = [
    "Expr.list.set_union",
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
];

/// A null as the dtype `List(Int64)` gives it: a literal given the dtype.
fn a_null_with_dtype() -> Value {
    call(
        "polars.lit",
        json!({ "value": { "boolean": null }, "dtype": { "dtype": "List(Int64)" } }),
    )
}

/// A null that a cast gives the dtype `List(Int64)`.
fn a_cast_null() -> Value {
    expression_from(
        a_null(),
        vec![call(
            "Expr.cast",
            json!({ "dtype": { "dtype": "List(Int64)" } }),
        )],
    )
}

#[test]
fn a_set_beside_a_null_is_allowed_in_every_context() {
    // Polars means to accept a set beside a null, and panics where the null is a scalar broadcast
    // to many lists, which is a Polars bug (#292) the worker reports and the grid
    // `list-set-nulls` names: the walk allows a null literal, with a dtype or without one, or
    // cast, as the other list of each of the four sets, whatever the position and whatever
    // follows.
    let nulls = [
        ("untyped", expression_from(a_null(), Vec::new())),
        ("typed", expression_from(a_null_with_dtype(), Vec::new())),
        ("cast", a_cast_null()),
    ];
    for method in SETS {
        for (form, nulled) in &nulls {
            let without_methods = on("integers", method, "other", nulled.clone());
            assert_eq!(
                refused_by(without_methods.clone()),
                None,
                "{method} beside a null {form} in a select"
            );
            let followed = |tail: Vec<Value>| {
                let mut methods = vec![call(method, json!({ "other": nulled.clone() }))];
                methods.extend(tail);
                expression_from(col_call("integers"), methods)
            };
            for tail in [
                vec![call("Expr.first", json!({}))],
                vec![call("Expr.implode", json!({}))],
                vec![
                    call("Expr.list.len", json!({})),
                    call("Expr.sum", json!({})),
                ],
                vec![
                    call("Expr.list.len", json!({})),
                    call("Expr.max", json!({})),
                ],
                vec![call("Expr.list.sort", json!({}))],
            ] {
                assert_eq!(
                    refused_by(followed(tail)),
                    None,
                    "{method} beside a null {form}, followed"
                );
            }
            let windowed = expression_from(
                col_call("integers"),
                vec![
                    call(method, json!({ "other": nulled.clone() })),
                    call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![column_argument("integer")]) }),
                    ),
                ],
            );
            assert_eq!(
                refused_by(windowed),
                None,
                "{method} beside a null {form} in a window"
            );
        }
    }
}

#[test]
fn a_null_that_is_the_receiver_of_a_set_is_allowed_as_the_other_list_is() {
    for method in SETS {
        let expression = expression_from(
            a_null_with_dtype(),
            vec![call(
                method,
                json!({ "other": column_argument("integers") }),
            )],
        );
        assert_eq!(
            refused_by(expression),
            None,
            "{method} of a null with an explicit dtype"
        );
    }
}

#[test]
fn a_cast_null_that_a_set_follows_is_allowed_as_a_receiver() {
    for method in SETS {
        let expression = expression_from(
            a_null(),
            vec![
                call("Expr.cast", json!({ "dtype": { "dtype": "List(Int64)" } })),
                call(method, json!({ "other": column_argument("integers") })),
            ],
        );
        assert_eq!(refused_by(expression), None, "{method} of a cast null");
    }
}

#[test]
fn a_set_of_a_list_of_nulls_takes_no_list_of_nulls_as_operand() {
    assert_eq!(
        refused_by(on(
            "nulls",
            "Expr.list.set_union",
            "other",
            column_argument("nulls")
        ))
        .as_deref(),
        Some("element-dtype-is-implemented")
    );
    assert_ne!(
        refused_by(on(
            "integers",
            "Expr.list.set_union",
            "other",
            column_argument("integers")
        ))
        .as_deref(),
        Some("element-dtype-is-implemented")
    );
}

#[test]
fn a_set_of_two_lists_of_datetimes_gives_a_list_of_datetimes_whose_unit_the_walk_does_not_claim() {
    let walk = walked(on(
        "datetimes",
        "Expr.list.set_union",
        "other",
        column_argument("datetimes"),
    ));
    assert_eq!(walk.refusal(), None);
    let result = walk
        .expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len())
        .expect("an expression")
        .calls()
        .last()
        .and_then(|call| call.verdict())
        .and_then(|verdict| verdict.allowance())
        .and_then(|allowance| allowance.result())
        .expect("a result");
    assert_eq!(
        result.dtype(),
        None,
        "the unit is the receiver's, not the table's"
    );
}

#[test]
fn a_list_beside_a_list_of_integers_keeps_the_dtype_the_tables_measured() {
    let walk = walked(on(
        "integers",
        "Expr.list.set_union",
        "other",
        column_argument("integers"),
    ));
    let result = walk
        .expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len())
        .expect("an expression")
        .calls()
        .last()
        .and_then(|call| call.verdict())
        .and_then(|verdict| verdict.allowance())
        .and_then(|allowance| allowance.result())
        .expect("a result");
    assert_eq!(result.dtype(), Some(&list(Dtype::Int64)));
}

#[test]
fn a_column_that_is_no_list_is_not_given_for_the_indices_of_gather() {
    // Polars refuses a column of integers where it takes a list of indices, when it works out
    // the schema, and the tables hold that: no rule of the engine's is needed.
    assert_eq!(
        refused_by(on(
            "integers",
            "Expr.list.gather",
            "indices",
            column_argument("integer")
        ))
        .as_deref(),
        Some("Polars(SchemaResolution)")
    );
    assert_eq!(
        refused_by(on(
            "integers",
            "Expr.list.gather",
            "indices",
            column_argument("integers")
        )),
        None
    );
}

fn integer_root() -> Value {
    call("polars.lit", json!({ "value": { "integer": 1 } }))
}

fn literal_without_dtype() -> Value {
    integer_literal(1)
}

#[test]
fn a_numeric_literal_is_no_list_of_indices_no_array_and_no_value_beside_an_array() {
    let rule = Some("flat-number-is-no-list");
    assert_eq!(
        refused_by(on(
            "integers",
            "Expr.list.gather",
            "indices",
            literal_without_dtype()
        ))
        .as_deref(),
        rule
    );
    assert_eq!(
        refused_by(on("two", "Expr.arr.dot", "other", literal_without_dtype())).as_deref(),
        rule
    );
    assert_eq!(
        refused_by(on(
            "two",
            "Expr.list.concat",
            "other",
            many(vec![literal_without_dtype()])
        ))
        .as_deref(),
        rule
    );
    // The literal stays dynamic through the calls that keep it so, and when it is the value that is
    // joined to an array.
    let kept_dynamic = || expression_from(integer_root(), vec![call("Expr.abs", json!({}))]);
    assert_eq!(
        refused_by(on(
            "integers",
            "Expr.list.gather",
            "indices",
            kept_dynamic()
        ))
        .as_deref(),
        rule
    );
    assert_eq!(
        refused_by(on("two", "Expr.arr.dot", "other", kept_dynamic())).as_deref(),
        rule
    );
    assert_eq!(
        refused_by(expression_from(
            integer_root(),
            vec![call(
                "Expr.list.concat",
                json!({ "other": many(vec![column_argument("two")]) })
            )]
        ))
        .as_deref(),
        rule
    );
    // Beside a list a numeric literal is a value to join, which the tables and the rows decide.
    assert_ne!(
        refused_by(on(
            "integers",
            "Expr.list.concat",
            "other",
            many(vec![literal_without_dtype()])
        ))
        .as_deref(),
        rule
    );
}

#[test]
fn a_set_of_a_list_of_integers_and_a_list_of_one_field_structs_is_refused() {
    // A struct, imploded, is a list of structs, which Polars has no kernel of a set for, and panics
    // on with a table of three rows in the in-memory and the streaming engine where it names a
    // typed error for the bare struct (#292). The walk carries the field of the `Struct`, so the
    // rule of the dtypes refuses it.
    let imploded = |root: Value| expression_from(root, vec![call("Expr.implode", json!({}))]);
    let a_struct =
        |expression: Value| call("polars.struct", json!({ "exprs": many(vec![expression]) }));
    for (name, value) in [
        (
            "a struct of a column",
            imploded(a_struct(column_argument("integer"))),
        ),
        (
            "a struct of a null",
            imploded(a_struct(expression_from(a_null(), Vec::new()))),
        ),
    ] {
        for method in SETS {
            assert_eq!(
                refused_by(on("integers", method, "other", value.clone())).as_deref(),
                Some("element-dtype-is-implemented"),
                "{name} as the other list of {method}"
            );
        }
    }
}
