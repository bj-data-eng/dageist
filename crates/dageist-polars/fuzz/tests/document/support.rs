//! Builders for the JSON of a document, so a test says what a step does and
//! not how it is spelled.

use serde_json::{Value, json};

use polars::prelude::{DataFrame, DataType, Scalar as NativeScalar};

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

#[path = "../../../../../tests/support/document_json.rs"]
mod document_json;

pub use document_json::*;

/// The argument that is the pattern `text`.
pub fn pattern(text: &str) -> Value {
    json!({ "pattern": text })
}
