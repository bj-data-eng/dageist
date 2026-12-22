//! Polars questions about the dtype, value and spelling of one authored literal.

use dageist_engine_contract::polars::{DateParseError, LiteralError};
use polars::chunked_array::temporal::string::StringMethods;
use polars::prelude::{DataFrame, DataType, IntoLazy, IntoSeries, NamedFrom, Series};

use crate::catalog::{self, Argument, Arguments, Build};
use crate::polars_types::{from_polars_dtype, from_polars_scalar, try_to_polars_dtype};
use dageist_engine_contract::{DocumentDtype, Dtype, LiteralValue, Scalar};

/// Resolves the dtype of the literal without an explicit dtype by asking for its schema on an empty
/// frame.
///
/// The reported dtype does not determine whether an authored numeric literal can adapt to an
/// operand.
///
/// # Errors
///
/// When Polars cannot resolve the literal's schema.
pub fn literal_dtype(value: &LiteralValue) -> Result<Option<Dtype>, LiteralError> {
    literal_argument_dtype(literal_argument(value))
}

fn literal_argument_dtype(value: Argument) -> Result<Option<Dtype>, LiteralError> {
    crate::startup::ensure();
    let entry = dageist_catalog::entry("polars.lit")
        .ok_or_else(|| LiteralError::new("no literal catalogue entry".to_owned()))?;
    let Some(Build::Function(build)) = catalog::builder(&entry.id()) else {
        return Err(LiteralError::new("no literal function builder".to_owned()));
    };
    let arguments = Arguments::for_entry(entry, [("value", value)])
        .map_err(|error| LiteralError::new(error.to_string()))?;
    let expression = build(&arguments).map_err(|error| LiteralError::new(error.to_string()))?;
    let schema = DataFrame::empty()
        .lazy()
        .select([expression])
        .collect_schema()
        .map_err(|error| LiteralError::new(error.to_string()))?;
    Ok(schema.iter_values().next().map(from_polars_dtype))
}

/// Casts the value as Polars casts a literal with an explicit dtype, strictly on a one-row series.
///
/// # Errors
///
/// When Polars refuses the cast or its result cannot be represented as a scalar.
pub fn cast_literal(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    crate::startup::ensure();
    let dtype = try_to_polars_dtype(dtype.as_dtype())
        .map_err(|error| LiteralError::new(error.to_string()))?;
    let scalar = catalog::cast_literal(&literal_argument(value), &dtype)
        .map_err(|error| LiteralError::new(error.to_string()))?;
    from_polars_scalar(&scalar).map_err(|error| LiteralError::new(error.to_string()))
}

pub(super) fn literal_argument(value: &LiteralValue) -> Argument {
    match value {
        LiteralValue::Integer(integer) => Argument::Integer(*integer),
        LiteralValue::Float(float) => Argument::Float(float.get()),
        LiteralValue::String(string) => Argument::String(string.clone()),
        LiteralValue::Boolean(boolean) => Argument::Boolean(Some(*boolean)),
        LiteralValue::Null => Argument::Boolean(None),
    }
}

/// Reads a date with Polars' format-less parser and writes it as its canonical date string.
///
/// # Errors
///
/// When Polars cannot parse the string as a date.
pub fn parse_date(date: &str) -> Result<String, DateParseError> {
    crate::startup::ensure();
    let series = Series::new("".into(), [date]);
    let days = series
        .str()
        .and_then(|strings| strings.as_date(None, false))
        .and_then(|dates| dates.into_series().cast(&DataType::String))
        .map_err(|error| DateParseError::new(error.to_string()))?;
    days.str()
        .ok()
        .and_then(|strings| strings.get(0))
        .map(str::to_owned)
        .ok_or_else(|| DateParseError::new(format!("{date:?} is not a date")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::{ScalarValue, TimeZonePolicy};

    #[test]
    fn a_literal_without_an_explicit_dtype_reports_the_dtype_of_its_own_schema() {
        for (literal, dtype) in [
            (LiteralValue::Integer(i64::from(i32::MAX)), Dtype::Int32),
            (LiteralValue::Integer(i64::from(i32::MAX) + 1), Dtype::Int64),
            (
                LiteralValue::float(1.0).expect("a finite value"),
                Dtype::Float64,
            ),
            (LiteralValue::String("12.5".to_owned()), Dtype::String),
            (LiteralValue::Boolean(true), Dtype::Boolean),
            (LiteralValue::Null, Dtype::Null),
        ] {
            assert_eq!(literal_dtype(&literal), Ok(Some(dtype)), "{literal:?}");
        }
    }

    #[test]
    fn cast_literals_keep_wide_integers_float_bits_and_nulls_with_dtype() {
        for (literal, spelling, dtype, expected) in [
            (
                LiteralValue::String(u128::MAX.to_string()),
                "UInt128",
                Dtype::UInt128,
                ScalarValue::Unsigned(u128::MAX),
            ),
            (
                LiteralValue::float(-0.0).expect("a finite value"),
                "Float32",
                Dtype::Float32,
                ScalarValue::Float32(0x8000_0000),
            ),
            (
                LiteralValue::Null,
                "List(Int8)",
                Dtype::List(Box::new(Dtype::Int8)),
                ScalarValue::Null,
            ),
        ] {
            let target =
                DocumentDtype::parse(spelling, TimeZonePolicy::Validate).expect("a document dtype");
            let scalar = cast_literal(&literal, &target).expect("a literal scalar");
            assert_eq!(scalar.into_parts(), (dtype, expected), "{literal:?}");
        }
    }

    #[test]
    fn a_refused_literal_cast_keeps_the_native_reason() {
        let target =
            DocumentDtype::parse("Int8", TimeZonePolicy::Validate).expect("a document dtype");
        let error = cast_literal(&LiteralValue::Integer(128), &target).expect_err("overflow");
        let native = Series::new("literal".into(), [128_i64])
            .strict_cast(&DataType::Int8)
            .expect_err("Polars refuses the narrowing cast");
        assert_eq!(error.reason(), native.to_string());
    }

    #[test]
    fn a_date_is_canonical_and_a_refusal_keeps_the_native_reason() {
        for date in ["2024/02/29", "29.02.2024"] {
            assert_eq!(parse_date(date), Ok("2024-02-29".to_owned()));
        }
        let date = "not a date";
        let series = Series::new("".into(), [date]);
        let native = series
            .str()
            .expect("a string series")
            .as_date(None, false)
            .map(|_| ())
            .expect_err("Polars cannot infer a date format");
        assert_eq!(
            parse_date(date).expect_err("no date").reason(),
            native.to_string()
        );
    }
}
