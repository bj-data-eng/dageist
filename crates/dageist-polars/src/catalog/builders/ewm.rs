//! Builders of the exponentially weighted methods: the statistics of the values before each row,
//! each weighted by how long before it came, by the rows or by the time between the rows of a key.

use super::super::{Argument, Arguments, BuildError, TOO_LARGE, backend_error, fits_polars};
use super::reading::refused;
use super::rolling::count;
use dageist_catalog::{Decay, KindName, alpha_of};
use polars::prelude::{Duration, EWMOptions, Expr, PolarsError};

/// The smoothing factor of the decay given, as Python's `_prepare_alpha` works it out of the one of
/// `com`, `span`, `half_life` and `alpha` it is given, or Python's refusal of none, of more than one
/// and of one outside its range, in the words Python gives it.
fn alpha(arguments: &Arguments) -> Result<f64, BuildError> {
    let mut given = Vec::new();
    for way in Decay::ALL {
        let number = match arguments.get(way.parameter()) {
            None | Some(Argument::Boolean(None)) => continue,
            Some(Argument::Float(number)) => *number,
            #[allow(clippy::cast_precision_loss)]
            Some(Argument::Integer(number)) => *number as f64,
            Some(other) => {
                return Err(Arguments::wrong(
                    way.parameter(),
                    KindName::IntegerOrFloat.name(),
                    other,
                ));
            }
        };
        given.push((way, number));
    }
    alpha_of(&given).map_err(|said| backend_error(PolarsError::InvalidOperation(said.into())))
}

/// The options Python's binding is given: the smoothing factor, the Booleans and the minimum
/// number of values it reads, where a method that does not take `adjust` or `bias` has the
/// options' own.
fn options(
    arguments: &Arguments,
    takes_adjust: bool,
    takes_bias: bool,
) -> Result<EWMOptions, BuildError> {
    let alpha = alpha(arguments)?;
    let adjust = if takes_adjust {
        arguments.boolean("adjust", true)?
    } else {
        EWMOptions::default().adjust
    };
    let bias = if takes_bias {
        arguments.boolean("bias", false)?
    } else {
        false
    };
    Ok(EWMOptions {
        alpha,
        adjust,
        bias,
        min_samples: match arguments.get("min_samples") {
            None => 1,
            Some(argument) => count("min_samples", argument)?,
        },
        ignore_nulls: arguments.boolean("ignore_nulls", false)?,
    })
}

/// The half-life of a method of a key, which Python parses where it is built, and Polars adds the
/// amounts of up unchecked, so a string whose amounts it cannot hold is refused here, in the words
/// the editor refuses it in.
fn half_life(arguments: &Arguments) -> Result<Duration, BuildError> {
    let duration = arguments.duration("half_life")?;
    if !fits_polars(&duration) {
        return Err(refused(TOO_LARGE));
    }
    Duration::try_parse(&duration).map_err(backend_error)
}

pub(super) fn ewm_mean(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.ewm_mean(options(arguments, true, false)?))
}

pub(super) fn ewm_sum(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.ewm_sum(options(arguments, false, false)?))
}

pub(super) fn ewm_std(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.ewm_std(options(arguments, true, true)?))
}

pub(super) fn ewm_var(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.ewm_var(options(arguments, true, true)?))
}

pub(super) fn ewm_mean_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.ewm_mean_by(by, half_life(arguments)?))
}

pub(super) fn ewm_sum_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    Ok(expr.ewm_sum_by(by, half_life(arguments)?))
}
