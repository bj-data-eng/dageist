//! Builders of the methods that fill, cast and replace the values of an expression.

use super::super::{Argument, Arguments, BuildError};
use super::functions::series_of;
use super::reading::{integer, optional_boolean, optional_dtype, optional_unsigned, refused};
use dageist_catalog::KindName;
use dageist_catalog::choices::{FILL_STRATEGY, INTERPOLATION};
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{Expr, FillNullStrategy, InterpolationMethod, lit};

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
/// neither; a `signed` given as `None` is not given, and the refusal is Python's own.
pub(super) fn reinterpret(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let signed = optional_boolean(arguments, "signed")?;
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

/// `interpolate` with the method of Python's word, `linear` where none is given.
pub(super) fn interpolate(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(
        expr.interpolate(match arguments.choice("method", INTERPOLATION, "linear")? {
            "nearest" => InterpolationMethod::Nearest,
            _ => InterpolationMethod::Linear,
        }),
    )
}

pub(super) fn interpolate_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.interpolate_by(arguments.required_expression("by")?))
}

pub(super) fn fill_nan(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.fill_nan(arguments.required_expression("value")?))
}

/// As the binding does: `wrap_numerical` wraps what overflows, and otherwise `strict` says
/// whether a value that cannot be cast is refused or becomes a null.
pub(super) fn cast(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let dtype = optional_dtype(arguments, "dtype")?.ok_or(BuildError::Missing {
        parameter: "dtype".into(),
    })?;
    let options = if arguments.boolean("wrap_numerical", false)? {
        CastOptions::Overflowing
    } else if arguments.boolean("strict", true)? {
        CastOptions::Strict
    } else {
        CastOptions::NonStrict
    };
    Ok(expr.cast_with_options(dtype, options))
}

/// Each value in a list as many times as `by` says for its row.
pub(super) fn repeat_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.repeat_by(arguments.required_expression("by")?))
}

/// The values in the shape `dimensions` says, as the binding gives Polars the integers, a negative
/// one an inferred dimension.
pub(super) fn reshape(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(Argument::Many(items)) = arguments.get("dimensions") else {
        return Err(BuildError::Missing {
            parameter: "dimensions".into(),
        });
    };
    let dimensions = items
        .iter()
        .map(|item| match item {
            Argument::Integer(dimension) => Ok(*dimension),
            other => Err(Arguments::wrong(
                "dimensions",
                KindName::Integer.name(),
                other,
            )),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(expr.reshape(&dimensions))
}

/// The counts of the values in bins, as Python builds it: a list of edges is a `Series` of them,
/// and any other `bins` an expression.
pub(super) fn hist(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let bins = match arguments.get("bins") {
        None => None,
        Some(Argument::Many(items)) => Some(lit(series_of(items)?)),
        Some(_) => Some(arguments.required_expression("bins")?),
    };
    let bin_count = optional_unsigned(arguments, "bin_count")?
        .map(|count| usize::try_from(count).unwrap_or(usize::MAX));
    Ok(expr.hist(
        bins,
        bin_count,
        arguments.boolean("include_category", false)?,
        arguments.boolean("include_breakpoint", false)?,
    ))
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

/// Python's `hash`, whose `seed` its binding takes as a `u64`: a negative seed is refused as the
/// binding refuses it, and the seed is 0 where none was given.
pub(super) fn hash(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let seed = integer(arguments, "seed", 0)?;
    let seed = u64::try_from(seed).map_err(|_| BuildError::OutOfRange {
        parameter: "seed".into(),
        expected: format!("{} `n >= 0`", KindName::Integer).into(),
    })?;
    Ok(expr.hash(seed))
}
