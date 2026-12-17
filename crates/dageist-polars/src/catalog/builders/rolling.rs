//! Builders of the rolling methods: the statistics of a window that slides along a column, whose
//! length is a count of values or, with a key beside it, a `Duration`.

use super::super::{Argument, Arguments, BuildError, TOO_LARGE, fits_polars};
use super::reading::{float, refused};
use dageist_catalog::KindName;
use dageist_catalog::choices::{CLOSED, QUANTILE_METHOD, ROLLING_RANK_METHOD};
use polars::prelude::{
    ClosedWindow, Duration, Expr, QuantileMethod, RollingFnParams, RollingOptionsDynamicWindow,
    RollingOptionsFixedWindow, RollingRankMethod, RollingVarParams,
};

use super::aggregates::ddof;

/// An integer that Python passes on as an unsigned one of the width of a pointer: a negative
/// integer is refused, as Python's binding refuses it.
pub(super) fn count(parameter: &'static str, argument: &Argument) -> Result<usize, BuildError> {
    match argument {
        Argument::Integer(value) => usize::try_from(*value).map_err(|_| BuildError::OutOfRange {
            parameter: parameter.into(),
            expected: format!("{} `n >= 0`", KindName::Integer).into(),
        }),
        other => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
    }
}

/// The count of values of a window, which a rolling method must be given, or `default` where the
/// method has one.
pub(super) fn window_size(
    arguments: &Arguments,
    default: Option<usize>,
) -> Result<usize, BuildError> {
    match (arguments.get("window_size"), default) {
        (Some(argument), _) => count("window_size", argument),
        (None, Some(default)) => Ok(default),
        (None, None) => Err(BuildError::Missing {
            parameter: "window_size".into(),
        }),
    }
}

/// How many values of a window must be given for it to give one, where it was set.
pub(super) fn min_samples(arguments: &Arguments) -> Result<Option<usize>, BuildError> {
    match arguments.get("min_samples") {
        None | Some(Argument::Boolean(None)) => Ok(None),
        Some(argument) => count("min_samples", argument).map(Some),
    }
}

/// The options of a window of a count of values, which Python fills in from the arguments: the
/// window has as many values as it is long where `min_samples` is not set.
fn fixed(
    arguments: &Arguments,
    default_size: Option<usize>,
    fn_params: Option<RollingFnParams>,
) -> Result<RollingOptionsFixedWindow, BuildError> {
    let window_size = window_size(arguments, default_size)?;
    Ok(RollingOptionsFixedWindow {
        window_size,
        min_samples: min_samples(arguments)?.unwrap_or(window_size),
        weights: None,
        center: arguments.boolean("center", false)?,
        fn_params,
    })
}

/// The options of a window of a duration. Python parses its string where it is built, and Polars
/// adds the amounts of it up unchecked, so a string whose amounts it cannot hold is refused
/// here, in the words the editor refuses it in.
fn dynamic(
    arguments: &Arguments,
    min_samples_default: usize,
    fn_params: Option<RollingFnParams>,
) -> Result<RollingOptionsDynamicWindow, BuildError> {
    let duration = arguments.duration("window_size")?;
    if !fits_polars(&duration) {
        return Err(refused(TOO_LARGE));
    }
    Ok(RollingOptionsDynamicWindow {
        window_size: Duration::try_parse(&duration).map_err(super::super::backend_error)?,
        min_samples: match arguments.get("min_samples") {
            None => min_samples_default,
            Some(argument) => count("min_samples", argument)?,
        },
        closed_window: match arguments.choice("closed", CLOSED, "right")? {
            "left" => ClosedWindow::Left,
            "both" => ClosedWindow::Both,
            "none" => ClosedWindow::None,
            _ => ClosedWindow::Right,
        },
        fn_params,
    })
}

fn deviation(arguments: &Arguments) -> Result<Option<RollingFnParams>, BuildError> {
    Ok(Some(RollingFnParams::Var(RollingVarParams {
        ddof: ddof(arguments)?,
    })))
}

/// The ties of a rolling rank and the seed that draws the `random` ones.
fn ranking(arguments: &Arguments) -> Result<Option<RollingFnParams>, BuildError> {
    let method = match arguments.choice("method", ROLLING_RANK_METHOD, "average")? {
        "min" => RollingRankMethod::Min,
        "max" => RollingRankMethod::Max,
        "dense" => RollingRankMethod::Dense,
        "random" => RollingRankMethod::Random,
        _ => RollingRankMethod::Average,
    };
    let seed = match arguments.get("seed") {
        None | Some(Argument::Boolean(None)) => None,
        Some(Argument::Integer(value)) => {
            Some(u64::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: "seed".into(),
                expected: format!("{} `n >= 0`", KindName::Integer).into(),
            })?)
        }
        Some(other) => return Err(Arguments::wrong("seed", KindName::Integer.name(), other)),
    };
    Ok(Some(RollingFnParams::Rank { method, seed }))
}

/// The share of a rolling quantile and the way it is read between two values.
fn quantile_of(arguments: &Arguments) -> Result<(QuantileMethod, f64), BuildError> {
    if arguments.get("quantile").is_none() {
        return Err(BuildError::Missing {
            parameter: "quantile".into(),
        });
    }
    let method = match arguments.choice("interpolation", QUANTILE_METHOD, "nearest")? {
        "higher" => QuantileMethod::Higher,
        "lower" => QuantileMethod::Lower,
        "midpoint" => QuantileMethod::Midpoint,
        "linear" => QuantileMethod::Linear,
        "equiprobable" => QuantileMethod::Equiprobable,
        _ => QuantileMethod::Nearest,
    };
    Ok((method, float(arguments, "quantile", 0.0)?))
}

pub(super) fn rolling_sum(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_sum(fixed(arguments, None, None)?))
}

pub(super) fn rolling_min(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_min(fixed(arguments, None, None)?))
}

pub(super) fn rolling_max(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_max(fixed(arguments, None, None)?))
}

pub(super) fn rolling_mean(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_mean(fixed(arguments, None, None)?))
}

pub(super) fn rolling_median(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_median(fixed(arguments, None, None)?))
}

pub(super) fn rolling_std(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_std(fixed(arguments, None, deviation(arguments)?)?))
}

pub(super) fn rolling_var(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_var(fixed(arguments, None, deviation(arguments)?)?))
}

pub(super) fn rolling_quantile(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (method, quantile) = quantile_of(arguments)?;
    Ok(expr.rolling_quantile(method, quantile, fixed(arguments, Some(2), None)?))
}

pub(super) fn rolling_rank(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.rolling_rank(fixed(arguments, None, ranking(arguments)?)?))
}

pub(super) fn rolling_skew(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let params = RollingFnParams::Skew {
        bias: arguments.boolean("bias", true)?,
    };
    Ok(expr.rolling_skew(fixed(arguments, None, Some(params))?))
}

pub(super) fn rolling_kurtosis(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let params = RollingFnParams::Kurtosis {
        fisher: arguments.boolean("fisher", true)?,
        bias: arguments.boolean("bias", true)?,
    };
    Ok(expr.rolling_kurtosis(fixed(arguments, None, Some(params))?))
}

pub(super) fn rolling_sum_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_sum_by(by, dynamic(arguments, 0, None)?))
}

pub(super) fn rolling_min_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_min_by(by, dynamic(arguments, 1, None)?))
}

pub(super) fn rolling_max_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_max_by(by, dynamic(arguments, 1, None)?))
}

pub(super) fn rolling_mean_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_mean_by(by, dynamic(arguments, 1, None)?))
}

pub(super) fn rolling_median_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_median_by(by, dynamic(arguments, 1, None)?))
}

pub(super) fn rolling_std_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_std_by(by, dynamic(arguments, 1, deviation(arguments)?)?))
}

pub(super) fn rolling_var_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_var_by(by, dynamic(arguments, 1, deviation(arguments)?)?))
}

pub(super) fn rolling_quantile_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    let (method, quantile) = quantile_of(arguments)?;
    Ok(expr.rolling_quantile_by(by, method, quantile, dynamic(arguments, 1, None)?))
}

pub(super) fn rolling_rank_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.rolling_rank_by(by, dynamic(arguments, 1, ranking(arguments)?)?))
}
