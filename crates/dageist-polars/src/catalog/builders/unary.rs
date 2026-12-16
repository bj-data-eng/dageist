//! Builders of the methods that take no arguments: each is the method of the same name that
//! Polars has.

use polars::prelude::Expr;

use super::super::{Arguments, BuildError};
use super::reading::boolean_or_none;

/// Each function applies the method of the same name that Polars' `Expr` has, as the binding
/// does, to the expression it follows: they take no other argument.
macro_rules! unary {
    ($($name:ident),+ $(,)?) => {
        $(
            pub(super) fn $name(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
                Ok(expr.$name())
            }
        )+
    };
}

unary!(
    sqrt,
    cbrt,
    exp,
    log1p,
    peak_max,
    peak_min,
    lower_bound,
    upper_bound,
    sign,
    ceil,
    floor,
    sin,
    cos,
    tan,
    cot,
    arcsin,
    arccos,
    arctan,
    sinh,
    cosh,
    tanh,
    arcsinh,
    arccosh,
    arctanh,
    degrees,
    radians,
    erf,
    erfc,
    drop_nulls,
    drop_nans,
    is_nan,
    is_not_nan,
    is_finite,
    is_infinite,
    is_duplicated,
    is_unique,
    is_first_distinct,
    is_last_distinct,
    has_nulls,
    null_count,
    reverse,
    rle,
    rle_id,
    to_physical,
    n_unique,
    count,
    mean,
    median,
    product,
    arg_max,
    arg_min,
    nan_max,
    nan_min,
    approx_n_unique,
    bitwise_and,
    bitwise_or,
    bitwise_xor,
    bitwise_count_ones,
    bitwise_count_zeros,
    bitwise_leading_ones,
    bitwise_leading_zeros,
    bitwise_trailing_ones,
    bitwise_trailing_zeros,
);

/// The methods of the `str` namespace that take no arguments, each the method of the same name
/// that Polars' `StringNameSpace` has.
macro_rules! unary_str {
    ($($name:ident => $method:ident),+ $(,)?) => {
        $(
            pub(super) fn $name(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
                Ok(expr.str().$method())
            }
        )+
    };
}

unary_str!(
    str_to_lowercase => to_lowercase,
    str_to_uppercase => to_uppercase,
    str_to_titlecase => to_titlecase,
    str_len_chars => len_chars,
    str_len_bytes => len_bytes,
    str_reverse => reverse,
    str_from_code_point => from_code_point,
);

/// Python passes `ignore_nulls` on as it is, and a column of zero rows or of nulls only gives
/// an empty result where it is set.
pub(super) fn is_empty(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_empty(arguments.boolean("ignore_nulls", false)?))
}

/// Python passes `descending` and `nulls_last` on as they are: each a Boolean or `None`, `False`
/// where the call is not given it, and `None` asks whether the values are sorted under either
/// setting.
pub(super) fn is_sorted(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_sorted(
        boolean_or_none(arguments, "descending", false)?,
        boolean_or_none(arguments, "nulls_last", false)?,
    ))
}
