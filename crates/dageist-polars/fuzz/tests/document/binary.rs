//! What the walk says of a `Binary` value: of a column, of the inner dtype of a `List` and of an
//! `Array`, of a value that a cast or a typed literal makes, and of a value that joins a `Binary`
//! with another dtype where Polars plans a dtype that does not show the `Binary`.

use crate::support::{
    RequestContext, call, col_call, column_argument, engine_context, expression_from,
    integer_literal, many, string_literal,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Inputs, RefusalSource, Rule, TimeZonePolicy};
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::doc::{dtype, float_literal};
use polars::prelude::*;
use serde_json::{Value, json};

/// `b` holds `Binary`, `l` lists of it and `a` arrays of it; `t` holds strings, `ls` lists of
/// them, `day` dates and `f` Booleans.
fn table() -> DataFrame {
    let binary = Series::new("b".into(), ["1", "2"])
        .cast(&DataType::Binary)
        .expect("strings as bytes");
    let listed = |values: &Series, name: &str| {
        values
            .reshape_list(&[ReshapeDimension::new(2), ReshapeDimension::new(1)])
            .expect("lists of one value")
            .with_name(name.into())
    };
    let lists = listed(&binary, "l");
    let arrays = lists
        .cast(&DataType::Array(Box::new(DataType::Binary), 1))
        .expect("lists of one value as arrays")
        .with_name("a".into());
    let strings = Series::new("t".into(), ["a", "b"]);
    let days = Series::new("day".into(), [1_i32, 2])
        .cast(&DataType::Date)
        .expect("dates");
    let list_of_strings = listed(&strings, "ls");
    DataFrame::new(
        2,
        [
            binary,
            lists,
            arrays,
            strings,
            list_of_strings,
            days,
            Series::new("f".into(), [true, false]),
        ]
        .into_iter()
        .map(Column::from)
        .collect(),
    )
    .expect("columns of two rows")
}

/// The walk of a `select` of the one expression of `root` and `methods`.
fn walked(root: Value, methods: Vec<Value>) -> Walk {
    let text = crate::support::document(vec![crate::support::step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(root, methods)]) }),
    )]);
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &from_polars_schema(table().schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

fn method(entry: &str) -> Value {
    call(entry, json!({}))
}

fn given(entry: &str, parameter: &str, argument: Value) -> Value {
    call(entry, json!({ parameter: argument }))
}

#[test]
fn the_walk_judges_a_call_after_a_binary_value() {
    let typed = || {
        call(
            "polars.lit",
            json!({ "value": { "string": "a" }, "dtype": dtype("Binary") }),
        )
    };
    let lists = || given("Expr.cast", "dtype", dtype("Binary"));
    let refused = [
        ("a column", col_call("b"), vec![]),
        (
            "the values of a list",
            col_call("l"),
            vec![method("Expr.list.first")],
        ),
        (
            "the values of an array",
            col_call("a"),
            vec![method("Expr.arr.first")],
        ),
        (
            "two values joined",
            col_call("b"),
            vec![given("Expr.add", "other", column_argument("b"))],
        ),
        ("a cast", col_call("t"), vec![lists()]),
        ("a literal", typed(), vec![]),
        (
            "the first of a column",
            col_call("b"),
            vec![method("Expr.first")],
        ),
    ];
    for (what, root, mut methods) in refused {
        // Polars takes the year of no `Binary`.
        methods.push(method("Expr.dt.year"));
        let walk = walked(root, methods);
        assert!(
            walk.refusal().is_some(),
            "the walk refuses the year of {what}: {:?}",
            walk.not_known()
        );
    }
}

#[test]
fn the_walk_allows_what_polars_takes_of_a_binary_value() {
    for (what, root, methods) in [
        ("sort", col_call("b"), vec![method("Expr.sort")]),
        (
            "add",
            col_call("b"),
            vec![given("Expr.add", "other", column_argument("b"))],
        ),
        (
            "add of a string",
            col_call("b"),
            vec![given("Expr.add", "other", string_literal("a"))],
        ),
        ("implode", col_call("b"), vec![method("Expr.implode")]),
        (
            "a cast to String",
            col_call("b"),
            vec![given("Expr.cast", "dtype", dtype("String"))],
        ),
        (
            "the values of a list",
            col_call("l"),
            vec![method("Expr.list.first")],
        ),
        (
            "the length of an array",
            col_call("a"),
            vec![method("Expr.arr.len")],
        ),
    ] {
        let walk = walked(root, methods);
        assert_eq!(walk.refusal(), None, "the walk allows {what}");
        assert_eq!(walk.not_known(), None, "the walk can tell {what}");
    }
}

/// `when(f).then(statement).otherwise(1)`: of a `Date` statement, Polars plans no dtype.
fn chosen_or_one(statement: Value) -> Value {
    json!({ "expression": {
        "root": call("polars.when", json!({ "predicates": many(vec![column_argument("f")]) })),
        "methods": [
            call("When.then", json!({ "statement": statement })),
            call("Then.otherwise", json!({ "statement": integer_literal(1) })),
        ],
    } })
}

#[test]
fn the_walk_refuses_a_set_method_that_takes_a_binary_from_its_second_list() {
    // Polars plans the dtype of the first list, a `List(String)`, gives a `List(Binary)`, and
    // panics as it writes it to JSON.
    let walk = walked(
        col_call("ls"),
        vec![
            given("Expr.list.set_union", "other", column_argument("l")),
            method("Expr.struct.json_encode"),
        ],
    );
    assert!(
        walk.refusal().is_some(),
        "the walk refuses list.set_union: {:?}",
        walk.not_known()
    );
}

#[test]
fn the_walk_cannot_tell_a_coalesce_of_a_binary_and_a_condition_of_a_date_and_an_integer() {
    // Polars plans no dtype for the `coalesce`, and the walk tells no dtype of the condition, a
    // `Date` beside an integer literal without a dtype (#227).
    let coalesce = call(
        "polars.coalesce",
        json!({
            "exprs": expression_from(col_call("b"), vec![method("Expr.first")]),
            "more_exprs": many(vec![chosen_or_one(column_argument("day"))]),
        }),
    );
    let walk = walked(coalesce, vec![method("Expr.struct.json_encode")]);
    assert_eq!(walk.refusal(), None);
    let said = walk.not_known().unwrap_or_default();
    assert!(
        said.ends_with("the dtype of an argument of `polars.coalesce` is not known"),
        "{said:?}"
    );
}

/// The rule by which the walk refuses the call of `entry` on the column `b`, if it refuses it by
/// a rule.
fn rule_refusing(entry: &str, arguments: Value) -> Option<Rule> {
    let walk = walked(col_call("b"), vec![call(entry, arguments)]);
    match walk.refusal()?.refusal().source() {
        RefusalSource::Rule(rule) => Some(rule),
        _ => None,
    }
}

#[test]
fn the_walk_refuses_a_negative_length_of_bin_slice_whatever_dtype_it_is_given() {
    let typed = |value: Value, word: &str| {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": value, "dtype": dtype(word) }),
            ),
            vec![],
        )
    };
    let refused = [
        ("an integer literal", integer_literal(-1)),
        ("a float literal", float_literal(-1.5)),
        ("a typed integer", typed(json!({ "integer": -1 }), "Int64")),
        ("a typed float", typed(json!({ "float": -1.5 }), "Float64")),
        ("a date", typed(json!({ "integer": -1 }), "Date")),
        (
            "a duration",
            typed(json!({ "integer": -1 }), "Duration(time_unit='ms')"),
        ),
    ];
    for (what, length) in refused {
        assert_eq!(
            rule_refusing(
                "Expr.bin.slice",
                json!({ "offset": integer_literal(0), "length": length }),
            ),
            Some(Rule::RangeIsValid),
            "{what}"
        );
    }
    for length in [integer_literal(0), integer_literal(2)] {
        assert_eq!(
            rule_refusing(
                "Expr.bin.slice",
                json!({ "offset": integer_literal(-1), "length": length }),
            ),
            None
        );
    }
}

#[test]
fn the_walk_refuses_bin_find_many_told_to_overlap_and_to_take_the_leftmost_match() {
    let asked = |overlapping: bool, leftmost: bool| {
        rule_refusing(
            "Expr.bin.find_many",
            json!({
                "patterns": column_argument("ls"),
                "overlapping": { "boolean": overlapping },
                "leftmost": { "boolean": leftmost },
            }),
        )
    };
    assert_eq!(asked(true, true), Some(Rule::OverlappingIsNotLeftmost));
    assert_eq!(asked(true, false), None);
    assert_eq!(asked(false, true), None);
}
