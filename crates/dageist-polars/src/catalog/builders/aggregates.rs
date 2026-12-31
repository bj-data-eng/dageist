//! Builders of the methods that aggregate the values of an expression: sums, extremes,
//! cumulative values, deviations and quantiles.

use super::super::{Argument, Arguments, BuildError};
use super::reading::{count, float};
use dageist_catalog::KindName;
use dageist_catalog::choices::{APPROX_QUANTILE_METHOD, ERROR_TIGHTNESS, QUANTILE_METHOD};
use polars::prelude::{ApproxQuantileMethod, Expr, QuantileMethod};

pub(super) fn sum(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.sum())
}

/// The value where another column is lowest, as Python makes it: `by` is the one expression it is
/// given.
pub(super) fn min_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.min_by(arguments.required_expression("by")?))
}

/// The value where another column is highest.
pub(super) fn max_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.max_by(arguments.required_expression("by")?))
}

pub(super) fn min(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.min())
}

pub(super) fn max(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.max())
}

pub(super) fn len(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.len())
}

pub(super) fn first(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.boolean("ignore_nulls", false)? {
        expr.first_non_null()
    } else {
        expr.first()
    })
}

pub(super) fn last(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.boolean("ignore_nulls", false)? {
        expr.last_non_null()
    } else {
        expr.last()
    })
}

pub(super) fn item(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.item(arguments.boolean("allow_empty", false)?))
}

pub(super) fn cum_sum(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_sum(arguments.boolean("reverse", false)?))
}

/// Python's `Expr.cumulative_eval` gives Polars the body and `min_samples`, which it takes as an
/// unsigned integer and which is 1 where it is not given.
pub(super) fn cumulative_eval(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cumulative_eval(
        arguments.required_expression("expr")?,
        count(arguments, "min_samples")?.unwrap_or(1),
    ))
}

pub(super) fn cum_count(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_count(arguments.boolean("reverse", false)?))
}

pub(super) fn cum_max(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_max(arguments.boolean("reverse", false)?))
}

pub(super) fn cum_min(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_min(arguments.boolean("reverse", false)?))
}

pub(super) fn cum_prod(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_prod(arguments.boolean("reverse", false)?))
}

/// The delta degrees of freedom, which Python's binding takes as a `UInt8`.
pub(in crate::catalog) fn ddof(arguments: &Arguments) -> Result<u8, BuildError> {
    match arguments.get("ddof") {
        None => Ok(1),
        Some(Argument::Integer(value)) => {
            u8::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: "ddof".into(),
                expected: format!("{} `0 <= n <= 255`", KindName::Integer).into(),
            })
        }
        Some(other) => Err(Arguments::wrong("ddof", KindName::Integer.name(), other)),
    }
}

pub(super) fn std_deviation(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.std(ddof(arguments)?))
}

pub(super) fn variance(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.var(ddof(arguments)?))
}

/// The way a quantile is found between two values, as Python's `interpolation` words it.
pub(super) fn quantile_method(arguments: &Arguments) -> Result<QuantileMethod, BuildError> {
    Ok(
        match arguments.choice("interpolation", QUANTILE_METHOD, "nearest")? {
            "higher" => QuantileMethod::Higher,
            "lower" => QuantileMethod::Lower,
            "midpoint" => QuantileMethod::Midpoint,
            "linear" => QuantileMethod::Linear,
            "equiprobable" => QuantileMethod::Equiprobable,
            _ => QuantileMethod::Nearest,
        },
    )
}

pub(super) fn quantile(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let quantile = arguments.required_expression("quantile")?;
    Ok(expr.quantile(quantile, quantile_method(arguments)?))
}

pub(super) fn approx_quantile(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let quantile = arguments.required_expression("quantile")?;
    let method = match arguments.choice("method", APPROX_QUANTILE_METHOD, "auto")? {
        "kll" => ApproxQuantileMethod::KLL,
        "req_lo" => ApproxQuantileMethod::ReqSketch { hra: false },
        "req_hi" => ApproxQuantileMethod::ReqSketch { hra: true },
        "req_both" => ApproxQuantileMethod::DoubleReqSketch,
        _ => ApproxQuantileMethod::Auto,
    };
    let formal = arguments.choice("error_tightness", ERROR_TIGHTNESS, "empirical")? == "formal";
    let error = float(arguments, "error", 0.001)?;
    Ok(expr.approx_quantile(quantile, error, formal, method))
}

pub(super) fn skew(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.skew(arguments.boolean("bias", true)?))
}

pub(super) fn kurtosis(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.kurtosis(
        arguments.boolean("fisher", true)?,
        arguments.boolean("bias", true)?,
    ))
}

pub(super) fn entropy(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.entropy(
        float(arguments, "base", std::f64::consts::E)?,
        arguments.boolean("normalize", true)?,
    ))
}

pub(super) fn all_values(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.all(arguments.boolean("ignore_nulls", true)?))
}

pub(super) fn any_value(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.any(arguments.boolean("ignore_nulls", true)?))
}
