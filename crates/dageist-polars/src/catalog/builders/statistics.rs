//! Builders of the functions that read two expressions together, as a statistic or an angle, and
//! of the methods that follow a column with more values or give the places of its true ones.

use super::super::refusals::extension_count;
use super::super::{Arguments, BuildError};
use super::aggregates::ddof;
use super::functions::lazily;
use super::rolling::{min_samples, window_size};
use dageist_catalog::KindName;
use dageist_catalog::choices::CORRELATION_METHOD;
use polars::lazy::dsl::{
    RollingCovOptions, arg_where, cov, pearson_corr, rolling_corr, rolling_cov, spearman_rank_corr,
};
use polars::prelude::{Expr, IdxSize};

/// A count that Python's binding takes as an unsigned 32-bit number: a number it cannot hold is
/// refused, as Python's binding refuses it.
fn index_size(parameter: &'static str, value: usize) -> Result<IdxSize, BuildError> {
    IdxSize::try_from(value).map_err(|_| BuildError::OutOfRange {
        parameter: parameter.into(),
        expected: format!("{} `0 <= n <= 2^{} - 1`", KindName::Integer, IdxSize::BITS).into(),
    })
}

/// The two expressions a call reads, by the names Python gives them.
fn pair(
    arguments: &Arguments,
    first: &'static str,
    second: &'static str,
) -> Result<(Expr, Expr), BuildError> {
    Ok((
        arguments.required_expression(first)?,
        arguments.required_expression(second)?,
    ))
}

pub(super) fn polars_corr(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (a, b) = pair(arguments, "a", "b")?;
    let propagate_nans = arguments.flag("propagate_nans", false)?;
    Ok(
        match arguments.choice("method", CORRELATION_METHOD, "pearson")? {
            "spearman" => spearman_rank_corr(a, b, propagate_nans),
            _ => pearson_corr(a, b),
        },
    )
}

pub(super) fn polars_cov(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (a, b) = pair(arguments, "a", "b")?;
    Ok(cov(a, b, ddof(arguments)?))
}

/// The window of a rolling statistic of two expressions: its length, and the values of it that
/// must be given, which Python sets to the length where it is not set.
fn window(arguments: &Arguments) -> Result<(IdxSize, IdxSize), BuildError> {
    let size = window_size(arguments, None)?;
    let needed = min_samples(arguments)?.unwrap_or(size);
    Ok((
        index_size("window_size", size)?,
        index_size("min_samples", needed)?,
    ))
}

pub(super) fn polars_rolling_corr(arguments: &Arguments) -> Result<Expr, BuildError> {
    let (a, b) = pair(arguments, "a", "b")?;
    let (window_size, min_samples) = window(arguments)?;
    Ok(rolling_corr(
        a,
        b,
        RollingCovOptions {
            window_size,
            min_samples,
            ddof: None,
        },
    ))
}

pub(super) fn polars_rolling_cov(arguments: &Arguments) -> Result<Expr, BuildError> {
    let (a, b) = pair(arguments, "a", "b")?;
    let (window_size, min_samples) = window(arguments)?;
    Ok(rolling_cov(
        a,
        b,
        RollingCovOptions {
            window_size,
            min_samples,
            ddof: Some(ddof(arguments)?),
        },
    ))
}

/// The angle of the point `x`, `y`, which Python's function gives its arguments to in the order
/// `y`, `x`.
pub(super) fn polars_arctan2(arguments: &Arguments) -> Result<Expr, BuildError> {
    let (y, x) = pair(arguments, "y", "x")?;
    Ok(y.arctan2(x))
}

pub(super) fn append(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(expr.append(other, arguments.flag("upcast", true)?))
}

pub(super) fn extend_constant(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let value = arguments.required_expression("value")?;
    let n = extension_count(arguments.required_expression("n")?);
    Ok(expr.extend_constant(value, n))
}

pub(super) fn arg_true(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arg_where(expr))
}
