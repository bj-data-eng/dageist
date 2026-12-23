//! Builders of the functions that count the rows, gather expressions into a list or an array, write
//! a string from them, and give the indices where a condition holds or the order the rows would
//! take.

use super::super::{Arguments, BuildError, backend_error};
use super::functions::lazily;
use super::reading::per_item_booleans;
use polars::lazy::dsl::{
    arg_sort_by, arg_where, as_list, concat_arr, concat_list, format_str, len,
};
use polars::prelude::{Expr, SortMultipleOptions};

/// The expressions of a call that takes a first one and more, as Python's `exprs` and
/// `*more_exprs`.
fn first_and_more(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut exprs = vec![arguments.required_expression("exprs")?];
    exprs.extend(arguments.expressions("more_exprs")?);
    Ok(exprs)
}

/// The number of rows of the context, as a scalar of the index dtype.
pub(super) fn polars_len(_arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(len())
}

/// The values of each row, gathered into a list.
pub(super) fn polars_concat_list(arguments: &Arguments) -> Result<Expr, BuildError> {
    concat_list(first_and_more(arguments)?).map_err(backend_error)
}

/// The values of each row, collected into a list, each value one element: a list is not extended
/// with the values of another, as `concat_list` extends it.
pub(super) fn polars_list(arguments: &Arguments) -> Result<Expr, BuildError> {
    as_list(first_and_more(arguments)?).map_err(backend_error)
}

/// The values of each row, gathered into an array as wide as all of them together.
pub(super) fn polars_concat_arr(arguments: &Arguments) -> Result<Expr, BuildError> {
    concat_arr(first_and_more(arguments)?).map_err(backend_error)
}

/// A string written from a template, each `{}` of which is replaced by the next expression, row
/// by row: Polars parses the template as it builds the call and refuses a brace it cannot parse
/// and a placeholder for which there is no expression, or an expression for which there is no
/// placeholder.
pub(super) fn polars_format(arguments: &Arguments) -> Result<Expr, BuildError> {
    let template = arguments
        .string("f_string")?
        .ok_or_else(|| BuildError::Missing {
            parameter: "f_string".into(),
        })?;
    format_str(&template, &arguments.expressions("args")?).map_err(backend_error)
}

/// The indices of the rows of the context where a condition is true. `eager` makes a `Series`,
/// which a step never does.
pub(super) fn polars_arg_where(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    Ok(arg_where(arguments.required_expression("condition")?))
}

/// The indices the rows of the context would take if they were sorted by the expressions, the first
/// first and the others where it ties. One Boolean says how every expression is ordered, or there
/// is one for each.
pub(super) fn polars_arg_sort_by(arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = first_and_more(arguments)?;
    let options = SortMultipleOptions {
        descending: per_item_booleans(arguments, "descending", by.len(), false)?,
        nulls_last: per_item_booleans(arguments, "nulls_last", by.len(), false)?,
        maintain_order: arguments.boolean("maintain_order", false)?,
        multithreaded: arguments.boolean("multithreaded", true)?,
        limit: None,
    };
    Ok(arg_sort_by(by, options))
}
