//! What the walk says of `struct.json_encode` of a value that holds `Binary`, which Polars panics
//! on as it writes it.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Field, Inputs, RefusalSource, Schema, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_call, document, engine_context, expression_from, many, schema, step,
};

fn unclassified(name: &str) -> Dtype {
    Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_owned(),
    }
}

fn a_struct(fields: &[(&str, Dtype)]) -> Dtype {
    Dtype::Struct(
        fields
            .iter()
            .map(|(name, dtype)| Field::new(*name, dtype.clone()))
            .collect(),
    )
}

fn table() -> Schema {
    let binary = || unclassified("Binary");
    let list = |inner| Dtype::List(Box::new(inner));
    schema([
        ("i", Dtype::Int64),
        ("g", Dtype::Int64),
        ("b", binary()),
        ("c", unclassified("Categorical")),
        ("f", Dtype::Boolean),
        ("l", list(binary())),
        ("a", Dtype::Array(Box::new(binary()), 2)),
        ("li", list(Dtype::Int64)),
        ("s", a_struct(&[("x", binary()), ("y", Dtype::Int64)])),
        (
            "n",
            a_struct(&[("inner", a_struct(&[("y", list(binary()))]))]),
        ),
        ("si", a_struct(&[("x", Dtype::Int64)])),
        ("ls", list(a_struct(&[("x", binary())]))),
        ("m", unclassified("Map")),
        ("sm", a_struct(&[("m", unclassified("Map"))])),
        ("sc", a_struct(&[("x", unclassified("Categorical"))])),
        ("se", a_struct(&[("x", unclassified("Enum"))])),
        (
            "mb",
            a_struct(&[("m", unclassified("Map")), ("b", binary())]),
        ),
        (
            "bm",
            a_struct(&[("b", binary()), ("m", unclassified("Map"))]),
        ),
    ])
}

/// What the walk says of a select of the one expression of `root` and `methods`, then
/// `struct.json_encode`.
fn walked(root: Value, mut methods: Vec<Value>) -> Walk {
    methods.push(call("Expr.struct.json_encode", json!({})));
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(root, methods)]) }),
    )]);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            &table(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

fn made_of(columns: &[&str]) -> Value {
    call(
        "polars.struct",
        json!({ "exprs": many(
            columns
                .iter()
                .map(|name| expression_from(col_call(name), Vec::new()))
                .collect(),
        ) }),
    )
}

fn refused_by_the_rule(walk: &Walk, what: &str) {
    let refusal = walk
        .refusal()
        .unwrap_or_else(|| panic!("the walk refuses {what}: {:?}", walk.not_known()));
    let RefusalSource::Rule(rule) = refusal.refusal().source() else {
        panic!("a rule refuses {what}: {refusal:?}");
    };
    assert_eq!(rule.name(), "json-encode-takes-no-binary", "{what}");
}

fn allowed(walk: &Walk, what: &str) {
    assert_eq!(walk.refusal(), None, "the walk allows {what}");
    assert_eq!(walk.not_known(), None, "the walk can tell {what}");
}

fn cannot_tell(walk: &Walk, words: &str, what: &str) {
    assert_eq!(walk.refusal(), None, "the walk does not refuse {what}");
    let said = walk.not_known().unwrap_or_default();
    assert!(said.ends_with(words), "{what}: {said:?}");
}

const OF_THE_VALUE: &str =
    "the dtype of the expression before `Expr.struct.json_encode` is not known";
const OF_A_FIELD: &str = "the dtype of a field before `Expr.struct.json_encode` is not known";

#[test]
fn json_encode_of_a_column_that_holds_binary_is_refused() {
    // In `mb` and `bm` a field that holds `Binary` answers beside a `Map`, whose values are not
    // told, on either side of it.
    for column in ["b", "l", "a", "s", "n", "ls", "mb", "bm"] {
        refused_by_the_rule(&walked(col_call(column), Vec::new()), column);
    }
}

#[test]
fn json_encode_of_a_column_that_holds_no_binary_is_allowed() {
    for column in ["i", "li", "si", "sc", "se"] {
        allowed(&walked(col_call(column), Vec::new()), column);
    }
}

#[test]
fn json_encode_of_a_struct_that_the_step_makes_of_binary_is_refused() {
    for columns in [&["b"][..], &["i", "l"], &["a"], &["s"]] {
        refused_by_the_rule(&walked(made_of(columns), Vec::new()), &columns.join(", "));
    }
    // A struct of the struct that is made of `Binary`.
    let nested = call(
        "polars.struct",
        json!({ "exprs": many(vec![expression_from(made_of(&["b"]), Vec::new())]) }),
    );
    refused_by_the_rule(&walked(nested, Vec::new()), "a struct of a struct of b");
    for columns in [&["i", "g"][..], &["li"]] {
        allowed(&walked(made_of(columns), Vec::new()), &columns.join(", "));
    }
    // A `Categorical` has no class, so the walk does not tell the dtype of the argument.
    let categorical = walked(made_of(&["c"]), Vec::new());
    assert_eq!(categorical.refusal(), None);
}

#[test]
fn json_encode_of_binary_after_a_call_that_gives_some_of_its_values_is_refused() {
    for method in ["first", "item", "last", "head", "tail", "implode"] {
        let walk = walked(
            col_call("b"),
            vec![call(&format!("Expr.{method}"), json!({}))],
        );
        refused_by_the_rule(&walk, method);
    }
    let first_then_listed = walked(
        col_call("b"),
        vec![
            call("Expr.first", json!({})),
            call("Expr.implode", json!({})),
        ],
    );
    refused_by_the_rule(&first_then_listed, "first, implode");
    let made_of_the_first = call(
        "polars.struct",
        json!({ "exprs": many(vec![expression_from(
            col_call("b"),
            vec![call("Expr.first", json!({}))],
        )]) }),
    );
    refused_by_the_rule(&walked(made_of_the_first, Vec::new()), "a struct of first");
}

#[test]
fn json_encode_of_a_list_of_structs_that_hold_binary_is_refused() {
    let implode = || vec![call("Expr.implode", json!({}))];
    refused_by_the_rule(&walked(made_of(&["b"]), implode()), "a struct made of b");
    refused_by_the_rule(&walked(col_call("s"), implode()), "the column s");
}

#[test]
fn json_encode_of_a_binary_field_that_is_read_is_refused() {
    let field = |name: &str| call("Expr.struct.field", json!({ "name": { "field": name } }));
    refused_by_the_rule(&walked(col_call("s"), vec![field("x")]), "the field x of s");
    refused_by_the_rule(
        &walked(col_call("n"), vec![field("inner")]),
        "the field inner",
    );
    allowed(
        &walked(col_call("si"), vec![field("x")]),
        "the field x of si",
    );
}

#[test]
fn json_encode_of_the_binary_column_that_exclude_leaves_is_refused() {
    let every_column_but = |left: &str| {
        let excluded: Vec<Value> = table()
            .iter()
            .map(|field| field.name().to_owned())
            .filter(|name| name != left)
            .map(|name| json!({ "columns": [name] }))
            .collect();
        let (first, more) = excluded.split_first().expect("columns to leave out");
        vec![call(
            "Expr.exclude",
            json!({ "columns": first, "more_columns": many(more.to_vec()) }),
        )]
    };
    let all = || call("polars.all", json!({}));
    refused_by_the_rule(&walked(all(), every_column_but("b")), "b, left by exclude");
    refused_by_the_rule(&walked(all(), every_column_but("s")), "s, left by exclude");
    assert_eq!(walked(all(), every_column_but("i")).refusal(), None);
}

#[test]
fn json_encode_of_a_value_whose_inner_dtype_is_not_given_cannot_be_told() {
    cannot_tell(&walked(col_call("m"), Vec::new()), OF_THE_VALUE, "a Map");
    cannot_tell(
        &walked(col_call("sm"), Vec::new()),
        OF_A_FIELD,
        "a struct with a Map",
    );
    // The walk is given no class for a `Struct` that the step makes of a `Map`, and says first
    // that it does not know the dtype of the argument.
    cannot_tell(
        &walked(made_of(&["m"]), Vec::new()),
        "the dtype of an argument of `polars.struct` is not known",
        "a struct made of a Map",
    );
}

#[test]
fn json_encode_of_a_struct_whose_fields_are_not_known_cannot_be_told() {
    // The walk does not follow the fields through a condition.
    let condition = || {
        call(
            "polars.when",
            json!({ "predicates": many(vec![expression_from(col_call("f"), Vec::new())]) }),
        )
    };
    let chosen = || {
        ["When.then", "Then.otherwise"].map(|entry| {
            call(
                entry,
                json!({ "statement": expression_from(col_call("s"), Vec::new()) }),
            )
        })
    };
    cannot_tell(
        &walked(condition(), chosen().to_vec()),
        OF_A_FIELD,
        "a condition of structs",
    );
    // A struct that the step makes of it holds a field of a struct whose fields are not known.
    let made = call(
        "polars.struct",
        json!({ "exprs": many(vec![expression_from(condition(), chosen().to_vec())]) }),
    );
    cannot_tell(
        &walked(made, Vec::new()),
        OF_A_FIELD,
        "a struct of a condition of structs",
    );
}
