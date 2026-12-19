//! Builders of arithmetic, logic, rounding and comparison.

use super::super::{Arguments, BuildError};
use super::reading::{float, signed, unsigned};
use dageist_catalog::choices::{CLOSED, ROUND_MODE};
use polars::prelude::{
    AnyValue, ClosedInterval, DataType, Expr, Operator, RoundMode, Scalar, binary_expr, lit,
};

pub(super) fn add(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Plus, other))
}

pub(super) fn sub(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Minus, other))
}

pub(super) fn mul(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Multiply, other))
}

pub(super) fn truediv(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::TrueDivide, other))
}

pub(super) fn floordiv(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::FloorDivide, other))
}

/// Divides and rounds the quotient toward zero: `Expr::trunc_div` of Polars, which Python's
/// `truncdiv` calls.
pub(super) fn truncdiv(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::TruncDivide, other))
}

pub(super) fn modulo(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Modulus, other))
}

pub(super) fn pow(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.pow(arguments.required_expression("exponent")?))
}

pub(super) fn neg(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(-expr)
}

pub(super) fn abs(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.abs())
}

/// As Python folds `self & *others`: each operand is combined with what the ones before it gave,
/// and with none the expression is as it was.
pub(super) fn and_(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments
        .expressions("others")?
        .into_iter()
        .fold(expr, Expr::and))
}

/// As Python folds `self | *others`.
pub(super) fn or_(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments
        .expressions("others")?
        .into_iter()
        .fold(expr, Expr::or))
}

pub(super) fn xor(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.xor(arguments.required_expression("other")?))
}

pub(super) fn not_(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.not())
}

/// The base defaults to `math.e`, which Python makes a float literal without an explicit dtype,
/// as it does a base given. Polars leaves the logarithm of an integer to such a base a dynamic
/// float, which a join's key or a sort key does not resolve, so the default is a `Float64`, which
/// gives the logarithm of an integer the `Float64` it has in every other context.
pub(super) fn log(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let base = arguments.expression("base")?.unwrap_or_else(|| {
        lit(Scalar::new(
            DataType::Float64,
            AnyValue::Float64(std::f64::consts::E),
        ))
    });
    Ok(expr.log(base))
}

/// Python's `log10` is `log(10.0)`, a base that Python makes a float literal without an
/// explicit dtype, and the builder gives it the `Float64` that [`log`] gives its default, for
/// the same reason.
pub(super) fn log10(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.log(lit(Scalar::new(DataType::Float64, AnyValue::Float64(10.0)))))
}

/// `x * log(y, base)`, which is 0 where `x` is 0 unless `y` is `NaN`. The base is the value Python
/// passes as a float, integral or not, and defaults to `math.e`.
pub(super) fn x_log_y(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let y = arguments.required_expression("y")?;
    let base = float(arguments, "base", std::f64::consts::E)?;
    Ok(expr.x_log_y(y, base))
}

/// The dot product, which Polars makes of the product of the two and its sum.
pub(super) fn dot(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dot(arguments.required_expression("other")?))
}

pub(super) fn round(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let mode = match arguments.choice("mode", ROUND_MODE, "half_to_even")? {
        "half_away_from_zero" => RoundMode::HalfAwayFromZero,
        _ => RoundMode::HalfToEven,
    };
    Ok(expr.round(unsigned(arguments, "decimals", 0)?, mode))
}

pub(super) fn round_sig_figs(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.round_sig_figs(signed(arguments, "digits")?))
}

pub(super) fn truncate(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.truncate(unsigned(arguments, "decimals", 0)?))
}

/// As the binding does: one bound clips on that side, both clip on both, and neither leaves the
/// expression as it was.
pub(super) fn clip(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(
        match (
            arguments.expression("lower_bound")?,
            arguments.expression("upper_bound")?,
        ) {
            (Some(lower), Some(upper)) => expr.clip(lower, upper),
            (Some(lower), None) => expr.clip_min(lower),
            (None, Some(upper)) => expr.clip_max(upper),
            (None, None) => expr,
        },
    )
}

pub(super) fn is_between(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let closed = match arguments.choice("closed", CLOSED, "both")? {
        "left" => ClosedInterval::Left,
        "right" => ClosedInterval::Right,
        "none" => ClosedInterval::None,
        _ => ClosedInterval::Both,
    };
    Ok(expr.is_between(
        arguments.required_expression("lower_bound")?,
        arguments.required_expression("upper_bound")?,
        closed,
    ))
}

pub(super) fn is_close(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_close(
        arguments.required_expression("other")?,
        float(arguments, "abs_tol", 0.0)?,
        float(arguments, "rel_tol", 1e-9)?,
        arguments.boolean("nans_equal", false)?,
    ))
}

pub(super) fn eq_missing(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.eq_missing(arguments.required_expression("other")?))
}

pub(super) fn ne_missing(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.neq_missing(arguments.required_expression("other")?))
}

pub(super) fn eq(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.eq(arguments.required_expression("other")?))
}

pub(super) fn ne(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.neq(arguments.required_expression("other")?))
}

pub(super) fn gt(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.gt(arguments.required_expression("other")?))
}

pub(super) fn ge(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.gt_eq(arguments.required_expression("other")?))
}

pub(super) fn lt(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.lt(arguments.required_expression("other")?))
}

pub(super) fn le(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.lt_eq(arguments.required_expression("other")?))
}

pub(super) fn is_null(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_null())
}

pub(super) fn is_not_null(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_not_null())
}
