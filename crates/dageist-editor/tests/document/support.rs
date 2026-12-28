//! Neutral authored and engine-question fixtures for editor tests, which the test support
//! package holds.

pub use dageist_engine_contract::RequestContext;
pub use dageist_test_support::document_json::*;
pub use dageist_test_support::engine::{FixtureEngine, engine_context, fixture_engine, schema};

/// The `Categorical` of the global categories.
pub fn categorical() -> dageist_engine_contract::Dtype {
    dageist_engine_contract::Dtype::Categorical(dageist_engine_contract::Categories::global())
}

/// An `Enum` of the categories `"a"` and `"b"`.
pub fn enumeration() -> dageist_engine_contract::Dtype {
    dageist_engine_contract::Dtype::Enum(dageist_engine_contract::EnumCategories::listed_of(vec![
        "a".to_owned(),
        "b".to_owned(),
    ]))
}
