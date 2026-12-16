//! Builders of the methods that fill, cast and replace the values of an expression.

use super::super::{Arguments, BuildError};
use super::reading::{optional_dtype, optional_flag, optional_unsigned, refused, whole};
use dageist_catalog::KindName;
use dageist_catalog::choices::FILL_STRATEGY;
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{Expr, FillNullStrategy};

/// As Python's `fill_null` takes its arguments: a value or a strategy, and not both, and a limit
/// only with the strategy `forward` or `backward`; each refusal is Python's own.
pub(super) fn fill_null(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let value = arguments.expression("value")?;
    let strategy = match arguments.get("strategy") {
        None => None,
        Some(_) => Some(arguments.choice("strategy", FILL_STRATEGY, "forward")?),
    };
    let limit = optional_unsigned(arguments, "limit")?;
    if value.is_some() && strategy.is_some() {
        return Err(refused("cannot specify both `value` and `strategy`"));
    }
    if value.is_none() && strategy.is_none() {
        return Err(refused("must specify either a fill `value` or `strategy`"));
    }
    if !matches!(strategy, Some("forward" | "backward")) && limit.is_some() {
        return Err(refused(
            "can only specify `limit` when strategy is set to 'backward' or 'forward'",
        ));
    }
    Ok(match (value, strategy) {
        (Some(value), _) => expr.fill_null(value),
        (None, Some(strategy)) => expr.fill_null_with_strategy(match strategy {
            "forward" => FillNullStrategy::Forward(limit),
            "backward" => FillNullStrategy::Backward(limit),
            "min" => FillNullStrategy::Min,
            "max" => FillNullStrategy::Max,
            "mean" => FillNullStrategy::Mean,
            "zero" => FillNullStrategy::Zero,
            _ => FillNullStrategy::One,
        }),
        (None, None) => expr,
    })
}

/// As Python's `reinterpret` takes its arguments: `signed` or a `dtype`, and not both and not
/// neither; a `signed` given as none is not given, and the refusal is Python's own.
pub(super) fn reinterpret(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let signed = optional_flag(arguments, "signed")?;
    let dtype = optional_dtype(arguments, "dtype")?;
    if signed.is_some() == dtype.is_some() {
        return Err(refused(
            "reinterpret requires exactly one of `signed` or `dtype` to be specified",
        ));
    }
    Ok(expr.reinterpret(signed, dtype))
}

pub(super) fn forward_fill(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(
        expr.fill_null_with_strategy(FillNullStrategy::Forward(optional_unsigned(
            arguments, "limit",
        )?)),
    )
}

pub(super) fn backward_fill(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(
        expr.fill_null_with_strategy(FillNullStrategy::Backward(optional_unsigned(
            arguments, "limit",
        )?)),
    )
}

pub(super) fn fill_nan(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.fill_nan(arguments.required_expression("value")?))
}

/// As the binding does: `wrap_numerical` wraps what overflows, and otherwise `strict` says
/// whether a value that cannot be converted is refused or becomes a null.
pub(super) fn cast(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let dtype = optional_dtype(arguments, "dtype")?.ok_or(BuildError::Missing {
        parameter: "dtype".into(),
    })?;
    let options = if arguments.flag("wrap_numerical", false)? {
        CastOptions::Overflowing
    } else if arguments.flag("strict", true)? {
        CastOptions::Strict
    } else {
        CastOptions::NonStrict
    };
    Ok(expr.cast_with_options(dtype, options))
}

/// As the binding does, from the expressions the step gives: Python's mapping and its sequences
/// are sugar for two expressions, which the catalogue holds as they are.
pub(super) fn replace(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.replace(
        arguments.required_expression("old")?,
        arguments.required_expression("new")?,
    ))
}

pub(super) fn replace_strict(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.replace_strict(
        arguments.required_expression("old")?,
        arguments.required_expression("new")?,
        arguments.expression("default")?,
        optional_dtype(arguments, "return_dtype")?,
    ))
}

/// Python's `hash`, whose `seed` its binding takes as an unsigned 64-bit whole number: a negative
/// seed is refused as the binding refuses it, and the seed is 0 where none was given.
pub(super) fn hash(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let seed = whole(arguments, "seed", 0)?;
    let seed = u64::try_from(seed).map_err(|_| BuildError::OutOfRange {
        parameter: "seed".into(),
        expected: format!("{} `n >= 0`", KindName::Integer).into(),
    })?;
    Ok(expr.hash(seed))
}
