//! Builders of the methods of the `cat` namespace, as Python builds them.

use super::super::{Arguments, BuildError};
use super::reading::{count, integer, optional_dtype};
use polars::prelude::Expr;

pub(super) fn cat_len_bytes(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cat().len_bytes())
}

pub(super) fn cat_len_chars(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cat().len_chars())
}

pub(super) fn cat_starts_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cat().starts_with(string(arguments, "prefix")?))
}

pub(super) fn cat_ends_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cat().ends_with(string(arguments, "suffix")?))
}

/// As Python's `slice`: an integer `offset`, and a `length` that is `None` where it is not given
/// and that the binding takes as an unsigned integer.
pub(super) fn cat_slice(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.get("offset").is_none() {
        return Err(BuildError::Missing {
            parameter: "offset".into(),
        });
    }
    let offset = integer(arguments, "offset", 0)?;
    let length = count(arguments, "length")?;
    Ok(expr.cat().slice(offset, length))
}

pub(super) fn cat_physical(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cat().physical())
}

/// As Python's `to`: `strict` is true where it is not given.
pub(super) fn cat_to(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let dtype = optional_dtype(arguments, "dtype")?.ok_or(BuildError::Missing {
        parameter: "dtype".into(),
    })?;
    Ok(expr.cat().to(dtype, arguments.boolean("strict", true)?))
}

/// The string literal given for the required `parameter`.
fn string(arguments: &Arguments, parameter: &'static str) -> Result<String, BuildError> {
    arguments.string(parameter)?.ok_or(BuildError::Missing {
        parameter: parameter.into(),
    })
}
