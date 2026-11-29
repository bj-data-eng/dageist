//! Native fixtures for comparing the measured catalogue with Polars.

use polars::prelude::DataType;

use crate::document::polars_types::try_to_polars_dtype;
use dageist_catalog::allowed::Representative;

/// The native fixture the tables were measured on for this class.
#[must_use]
pub fn polars_example_dtype(class: Representative) -> DataType {
    try_to_polars_dtype(&class.example_dtype())
        .expect("a measured dtype has an exact Polars representation")
}
