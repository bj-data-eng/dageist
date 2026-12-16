//! Builders of the functions that combine several expressions row by row.

use super::super::{Arguments, BuildError, backend_error};
use super::functions::lazily;
use polars::lazy::dsl::{
    all_horizontal, any_horizontal, coalesce, concat_str, cum_sum_horizontal, max_horizontal,
    mean_horizontal, min_horizontal, sum_horizontal,
};
use polars::prelude::{Expr, PolarsResult};

/// The expressions of a call that takes them as Python's `*exprs`: a call given none is
/// refused as Polars refuses it, whatever the values.
fn starred(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let exprs = arguments.expressions("exprs")?;
    if exprs.is_empty() {
        return Err(BuildError::Missing {
            parameter: "exprs".into(),
        });
    }
    Ok(exprs)
}

/// The expressions of a call that takes a first one and more, as Python's `exprs` and
/// `*more_exprs`.
fn first_and_more(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut exprs = vec![arguments.required_expression("exprs")?];
    exprs.extend(arguments.expressions("more_exprs")?);
    Ok(exprs)
}

fn combined(
    arguments: &Arguments,
    combine: impl FnOnce(Vec<Expr>) -> PolarsResult<Expr>,
) -> Result<Expr, BuildError> {
    combine(starred(arguments)?).map_err(backend_error)
}

pub(super) fn polars_all_horizontal(arguments: &Arguments) -> Result<Expr, BuildError> {
    combined(arguments, all_horizontal)
}

pub(super) fn polars_any_horizontal(arguments: &Arguments) -> Result<Expr, BuildError> {
    combined(arguments, any_horizontal)
}

pub(super) fn polars_min_horizontal(arguments: &Arguments) -> Result<Expr, BuildError> {
    combined(arguments, min_horizontal)
}

pub(super) fn polars_max_horizontal(arguments: &Arguments) -> Result<Expr, BuildError> {
    combined(arguments, max_horizontal)
}

pub(super) fn polars_sum_horizontal(arguments: &Arguments) -> Result<Expr, BuildError> {
    let ignore_nulls = arguments.boolean("ignore_nulls", true)?;
    combined(arguments, |exprs| sum_horizontal(exprs, ignore_nulls))
}

pub(super) fn polars_mean_horizontal(arguments: &Arguments) -> Result<Expr, BuildError> {
    let ignore_nulls = arguments.boolean("ignore_nulls", true)?;
    combined(arguments, |exprs| mean_horizontal(exprs, ignore_nulls))
}

/// The cumulative sum of the values of each row, as a `Struct` with a field for each
/// expression, named as the expression is, which Python names `cum_sum`.
pub(super) fn polars_cum_sum_horizontal(arguments: &Arguments) -> Result<Expr, BuildError> {
    combined(arguments, cum_sum_horizontal).map(|expr| expr.alias("cum_sum"))
}

pub(super) fn polars_coalesce(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    Ok(coalesce(&first_and_more(arguments)?))
}

pub(super) fn polars_concat_str(arguments: &Arguments) -> Result<Expr, BuildError> {
    let separator = arguments.string("separator")?.unwrap_or_default();
    let ignore_nulls = arguments.boolean("ignore_nulls", false)?;
    Ok(concat_str(
        first_and_more(arguments)?,
        &separator,
        ignore_nulls,
    ))
}
