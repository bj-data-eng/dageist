//! What Polars says of the predicates of a `join_where`: the columns they read, and whether each is
//! elementwise.

use dageist_catalog::columns_of_both;
use polars::prelude::{DataType, Expr, Schema};

/// The schema of the columns that the predicates of a `join_where` read, of tables of the schemas
/// `first` and `second`: those of `first`, then those of `second`, as [`columns_of_both`] names
/// them with `suffix`. `None` where two columns take one name, which Polars refuses.
#[must_use]
pub fn columns_of_a_join_where(first: &Schema, second: &Schema, suffix: &str) -> Option<Schema> {
    let columns = |schema: &Schema| {
        schema
            .iter()
            .map(|(name, dtype)| (name.to_string(), dtype.clone()))
            .collect::<Vec<(String, DataType)>>()
    };
    let both = columns_of_both(columns(first), columns(second), suffix)?;
    Some(
        both.into_iter()
            .map(|(name, dtype)| (name.into(), dtype))
            .collect(),
    )
}

/// The index of the first of `predicates` that is not elementwise, of those that Polars' own
/// analysis of the expression answers over the schema `both`: it is elementwise where it is row
/// separable and keeps a value for each row or gives one scalar. A predicate that Polars cannot
/// resolve is not judged, and Polars refuses it.
pub(crate) fn predicate_that_is_not_elementwise(
    predicates: &[Expr],
    both: &Schema,
) -> Option<usize> {
    predicates.iter().position(|predicate| {
        let analysed = || predicate.clone().meta();
        match (
            analysed().is_row_separable(Some(both)),
            analysed().is_length_preserving(Some(both)),
            analysed().is_scalar(Some(both)),
        ) {
            (Ok(separable), Ok(keeps_length), Ok(scalar)) => {
                !(separable && (keeps_length || scalar))
            }
            _ => false,
        }
    })
}
