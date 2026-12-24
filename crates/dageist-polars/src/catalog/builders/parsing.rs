//! Builders of the methods that parse a string as a `Date`, a `Datetime`, a `Time`, a `Decimal` and
//! an integer.
//!
//! Python's `strptime` is no method of its own: it reads its dtype and calls `to_date`,
//! `to_datetime` or `to_time` with the format and the Booleans it was given. The catalogue's
//! [`TemporalParse`] owns that dispatch, so the four methods are one build here, of the dtype the
//! string is parsed as, and the walk and this build choose alike.

use super::super::timezone::check_time_zone;
use super::super::{Arguments, BuildError};
use super::datetimes::time_unit;
use super::reading::{index, optional_dtype};
use crate::polars_types::{from_polars_dtype, from_polars_unit, to_polars_unit};
use dageist_catalog::TemporalParse;
use dageist_catalog::choices::{AMBIGUOUS, TIME_UNIT};
use polars::prelude::{DataType, Expr, StrptimeOptions, lit};

/// The reading `strptime` is given by its dtype, which Python refuses where it is not one of
/// the three.
fn parse_target_of_dtype(dtype: &DataType) -> Result<TemporalParse, BuildError> {
    TemporalParse::of_dtype(&from_polars_dtype(dtype)).map_err(|expected| BuildError::OutOfRange {
        parameter: "dtype".into(),
        expected: expected.into(),
    })
}

/// The options of a parse: its format and its Booleans. A `Time` is always exact.
fn options(arguments: &Arguments, reading: &TemporalParse) -> Result<StrptimeOptions, BuildError> {
    Ok(StrptimeOptions {
        format: arguments.string("format")?.map(Into::into),
        strict: arguments.boolean("strict", true)?,
        exact: match reading {
            TemporalParse::Time => true,
            _ => arguments.boolean("exact", true)?,
        },
        cache: arguments.boolean("cache", true)?,
    })
}

/// How an ambiguous or a nonexistent local time is resolved: Python makes the word an expression.
fn ambiguous(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(lit(arguments.choice("ambiguous", AMBIGUOUS, "raise")?))
}

/// The string parsed as `target`, with the format, the Booleans and the word for an ambiguous
/// local time that the call was given.
fn parse(expr: Expr, reading: &TemporalParse, arguments: &Arguments) -> Result<Expr, BuildError> {
    let options = options(arguments, reading)?;
    Ok(match reading {
        TemporalParse::Date => expr.str().to_date(options),
        TemporalParse::Time => expr.str().to_time(options),
        TemporalParse::Datetime { unit, zone } => {
            let zone = match zone {
                None => None,
                Some(time_zone) => {
                    check_time_zone(time_zone).map_err(|error| BuildError::NotATimeZone {
                        parameter: "time_zone".into(),
                        error,
                    })?
                }
            };
            expr.str().to_datetime(
                unit.map(to_polars_unit),
                zone,
                options,
                ambiguous(arguments)?,
            )
        }
    })
}

pub(super) fn str_strptime(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let dtype = optional_dtype(arguments, "dtype")?.ok_or(BuildError::Missing {
        parameter: "dtype".into(),
    })?;
    parse(expr, &parse_target_of_dtype(&dtype)?, arguments)
}

pub(super) fn str_to_date(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    parse(expr, &TemporalParse::Date, arguments)
}

pub(super) fn str_to_time(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    parse(expr, &TemporalParse::Time, arguments)
}

/// A `Datetime` in the time unit given, or the one the format sets where none is, and in the
/// time zone given, which is `None` where it is `None` or empty.
pub(super) fn str_to_datetime(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let unit = match arguments.get("time_unit") {
        None => None,
        Some(_) => Some(from_polars_unit(time_unit(
            arguments,
            "time_unit",
            TIME_UNIT,
            Some("us"),
        )?)),
    };
    let zone = match arguments.get("time_zone") {
        None => None,
        Some(_) => arguments.time_zone("time_zone", true)?,
    };
    parse(
        expr,
        &TemporalParse::datetime(unit, zone.as_ref().map(|zone| zone.as_str())),
        arguments,
    )
}

/// A `Decimal` of 38 digits whose scale is the digits after the point: Python passes the scale on
/// as an unsigned integer, and Polars refuses one past the 38 at execution.
pub(super) fn str_to_decimal(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    arguments.get("scale").ok_or(BuildError::Missing {
        parameter: "scale".into(),
    })?;
    Ok(expr.str().to_decimal(index(arguments, "scale", 0)?))
}

/// The value of each string that holds JSON, as the dtype given, as Python builds `json_decode`.
/// Polars joins the strings of a column into one JSON array before it reads them, so that a string
/// that does not hold exactly one JSON value can change the count of the values, or move values to
/// other rows.
pub(super) fn str_json_decode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let dtype = optional_dtype(arguments, "dtype")?.ok_or_else(|| BuildError::Missing {
        parameter: "dtype".into(),
    })?;
    Ok(expr.str().json_decode(dtype))
}

/// An integer parsed in a base, which is 10 where none is given, as the dtype given, which is an
/// `Int64` where none is.
pub(super) fn str_to_integer(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let base = arguments.expression("base")?.unwrap_or_else(|| lit(10));
    let dtype = optional_dtype(arguments, "dtype")?.unwrap_or(DataType::Int64);
    Ok(expr
        .str()
        .to_integer(base, Some(dtype), arguments.boolean("strict", true)?))
}
