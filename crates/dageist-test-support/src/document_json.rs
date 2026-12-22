//! Shared authored JSON fixtures for document tests.

use serde_json::{Value, json};

/// A call of the catalogue entry `entry`.
pub fn call(entry: &str, arguments: Value) -> Value {
    json!({ "entry": entry, "arguments": arguments })
}

/// An expression argument whose root is `root` and whose methods are `methods`.
pub fn expression_from(root: Value, then: Vec<Value>) -> Value {
    json!({ "expression": { "root": root, "methods": then } })
}

/// The call `polars.col(name)`, as an expression's `root`.
pub fn col_call(name: &str) -> Value {
    call("polars.col", json!({ "name": { "columns": [name] } }))
}

/// The expression argument `polars.col(name)`.
pub fn column_argument(name: &str) -> Value {
    expression_from(col_call(name), vec![])
}

/// The expression argument `polars.col(name)` followed by `methods`.
pub fn col_then(name: &str, then: Vec<Value>) -> Value {
    expression_from(col_call(name), then)
}

/// The call `polars.lit("text")`, as an expression's `root`.
pub fn string_lit_call(string: &str) -> Value {
    call("polars.lit", json!({ "value": { "string": string } }))
}

/// The expression argument `polars.lit("text")`.
pub fn string_literal(string: &str) -> Value {
    expression_from(string_lit_call(string), vec![])
}

/// The expression argument `polars.lit` of an integer literal.
pub fn integer_literal(number: i64) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "integer": number } })),
        vec![],
    )
}

/// A list argument.
pub fn many(items: Vec<Value>) -> Value {
    json!({ "list": items })
}

/// The `**named_exprs` argument of a step: each name with its expression.
pub fn named(entries: Vec<(&str, Value)>) -> Value {
    json!({ "pairs": entries
        .into_iter()
        .map(|(name, expression)| json!([{ "columns": [name] }, expression]))
        .collect::<Vec<_>>() })
}

/// A step that calls `entry`.
pub fn step(id: &str, entry: &str, arguments: Value) -> Value {
    json!({ "id": id, "call": call(entry, arguments) })
}

/// A step that groups: the call `entry` of `group_by`, which gives a group by, and the calls
/// `then` on it, the last of which finishes the grouping.
pub fn grouping(id: &str, arguments: Value, then: Vec<Value>) -> Value {
    json!({ "id": id, "call": call("LazyFrame.group_by", arguments), "methods": then })
}

/// The JSON string of a document of `steps`.
pub fn document(steps: Vec<Value>) -> String {
    json!({ "version": 1, "steps": steps }).to_string()
}

/// The expression argument that holds a `hole`, with no function picked yet.
pub fn hole() -> Value {
    expression_from(json!({ "hole": null }), vec![])
}
