//! Builders for the JSON of a document, so a test says what a step does and
//! not how it is spelled.

use polars::prelude::{DataFrame, DataType, Scalar as NativeScalar};
use serde_json::{Value, json};

use std::sync::OnceLock;

pub use dageist_engine_contract::RequestContext;
use dageist_engine_contract::{Dtype, EngineContext, Scalar, WorkingRows};
use dageist_polars::InProcessEngine;
use dageist_polars::polars_types::{from_polars_scalar, try_to_polars_dtype};

/// The engine that owns the test executable's native fixtures.
pub fn fixture_engine() -> &'static InProcessEngine {
    static ENGINE: OnceLock<InProcessEngine> = OnceLock::new();
    ENGINE.get_or_init(InProcessEngine::new)
}

/// The in-process engine executing a local test request.
pub fn engine_context(request: &RequestContext) -> EngineContext<'_> {
    EngineContext::new(fixture_engine(), request)
}

/// Holds the rows of a native fixture for an editor operation.
pub fn working_rows(rows: &DataFrame) -> WorkingRows {
    fixture_engine().working_rows_from_native(rows.clone())
}

/// Borrows native output for assertions against the existing Polars controls.
pub fn native_rows(rows: &WorkingRows) -> &DataFrame {
    fixture_engine()
        .working_rows_native(rows)
        .expect("the fixture engine owns these rows")
}

/// Converts a native scalar fixture at the contract's binding boundary.
pub fn parameter_scalar(scalar: NativeScalar) -> Scalar {
    from_polars_scalar(&scalar).expect("a supported fixture scalar")
}

/// Reads a reported dtype for a comparison with a native fixture or oracle.
pub fn native_dtype(dtype: &Dtype) -> DataType {
    try_to_polars_dtype(dtype).expect("the reported dtype has a native representation")
}

/// A call of the catalogue entry `entry`.
pub fn call(entry: &str, arguments: Value) -> Value {
    json!({ "entry": entry, "arguments": arguments })
}

/// An expression argument that starts with `start` and continues with `then`.
pub fn chain(start: Value, then: Vec<Value>) -> Value {
    json!({ "expression": { "start": start, "then": then } })
}

/// The start `polars.col(name)`.
pub fn col_call(name: &str) -> Value {
    call("polars.col", json!({ "name": { "columns": [name] } }))
}

/// The expression argument `polars.col(name)`.
pub fn field(name: &str) -> Value {
    chain(col_call(name), vec![])
}

/// The expression argument `polars.col(name)` followed by `then`.
pub fn field_then(name: &str, then: Vec<Value>) -> Value {
    chain(col_call(name), then)
}

/// The start `polars.lit("text")`.
pub fn text_call(text: &str) -> Value {
    call("polars.lit", json!({ "value": { "string": text } }))
}

/// The expression argument `polars.lit("text")`.
pub fn text(text: &str) -> Value {
    chain(text_call(text), vec![])
}

/// The expression argument `polars.lit(number)`.
pub fn whole(number: i64) -> Value {
    chain(
        call("polars.lit", json!({ "value": { "integer": number } })),
        vec![],
    )
}

/// A list argument.
pub fn many(items: Vec<Value>) -> Value {
    json!({ "many": items })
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
    json!({ "id": id, "call": call("LazyFrame.group_by", arguments), "then": then })
}

/// The text of a document of `steps`.
pub fn document(steps: Vec<Value>) -> String {
    json!({ "version": 1, "steps": steps }).to_string()
}

/// The argument that is the pattern `text`.
pub fn pattern(text: &str) -> Value {
    json!({ "pattern": text })
}
