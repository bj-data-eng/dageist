//! Builders of the methods of the `bin` namespace.

use super::super::{Arguments, BuildError};
use super::reading::{TransferEncoding, optional_dtype, transfer_encoding};
use super::strings::match_parameters;
use dageist_catalog::choices::{ENDIANNESS, SIZE_UNIT};
use polars::prelude::{Expr, NULL, Operator, binary_expr, lit};

pub(super) fn bin_contains(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .binary()
        .contains_literal(arguments.required_expression("literal")?))
}

pub(super) fn bin_starts_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .binary()
        .starts_with(arguments.required_expression("prefix")?))
}

pub(super) fn bin_ends_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .binary()
        .ends_with(arguments.required_expression("suffix")?))
}

pub(super) fn bin_find(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .binary()
        .find(arguments.required_expression("literal")?))
}

pub(super) fn bin_find_many(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (ascii_case_insensitive, overlapping, leftmost) = match_parameters(arguments)?;
    Ok(expr.binary().find_many(
        arguments.required_expression("patterns")?,
        ascii_case_insensitive,
        overlapping,
        leftmost,
    ))
}

/// As Python's `decode` takes its arguments: `strict` is true where it is not given.
pub(super) fn bin_decode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let strict = arguments.boolean("strict", true)?;
    Ok(match transfer_encoding(arguments)? {
        TransferEncoding::Base64 => expr.binary().base64_decode(strict),
        TransferEncoding::Hex => expr.binary().hex_decode(strict),
    })
}

pub(super) fn bin_encode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(match transfer_encoding(arguments)? {
        TransferEncoding::Base64 => expr.binary().base64_encode(),
        TransferEncoding::Hex => expr.binary().hex_encode(),
    })
}

/// As Python's `size` builds it: the count of bytes, divided by the power of 1024 of `unit` for
/// each unit but `b`, which gives a `Float64`.
pub(super) fn bin_size(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let size = expr.binary().size_bytes();
    let divisor: i64 = match arguments.choice("unit", SIZE_UNIT, "b")? {
        "kb" => 1 << 10,
        "mb" => 1 << 20,
        "gb" => 1 << 30,
        "tb" => 1 << 40,
        _ => return Ok(size),
    };
    Ok(binary_expr(size, Operator::TrueDivide, lit(divisor)))
}

pub(super) fn bin_reinterpret(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let dtype = optional_dtype(arguments, "dtype")?.ok_or_else(|| BuildError::Missing {
        parameter: "dtype".into(),
    })?;
    let little = arguments.choice("endianness", ENDIANNESS, "little")? == "little";
    Ok(expr.binary().reinterpret(dtype, little))
}

/// As Python's `slice` takes its arguments: a length that is not given is the null literal, which
/// is the rest of the value.
pub(super) fn bin_slice(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.binary().slice(
        arguments.required_expression("offset")?,
        arguments.expression("length")?.unwrap_or_else(|| lit(NULL)),
    ))
}

/// The count of bytes that `head` and `tail` keep, which is 5 where it is not given.
fn kept(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments.expression("n")?.unwrap_or_else(|| lit(5)))
}

pub(super) fn bin_head(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.binary().head(kept(arguments)?))
}

pub(super) fn bin_tail(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.binary().tail(kept(arguments)?))
}

pub(super) fn bin_get(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.binary().get(
        arguments.required_expression("index")?,
        arguments.boolean("null_on_oob", false)?,
    ))
}
