//! The catalogue's dtype names for displayed columns.

use dageist_engine_contract::{ColumnDescription, Schema};

use super::dtype_name;

/// Describes the columns of a schema in order, using the catalogue's dtype names.
#[must_use]
pub fn describe_columns(schema: &Schema) -> Vec<ColumnDescription> {
    schema
        .iter()
        .map(|field| ColumnDescription::new(field.name().to_owned(), dtype_name(field.dtype())))
        .collect()
}
