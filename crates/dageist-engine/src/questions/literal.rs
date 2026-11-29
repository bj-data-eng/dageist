//! Polars questions about the dtype, value and spelling of one authored literal.

use std::fmt;

use polars::chunked_array::temporal::string::StringMethods;
use polars::prelude::{DataFrame, DataType, IntoLazy, IntoSeries, NamedFrom, Series};

use crate::catalog::{self, Argument, Arguments, Build};
use crate::document::polars_types::{from_polars_dtype, from_polars_scalar, try_to_polars_dtype};
use crate::document::{DocumentDtype, Dtype, LiteralValue, Scalar};

/// Why Polars could not resolve or cast a literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralError {
    reason: String,
}

impl LiteralError {
    /// The reason reported by the probe.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    fn of(error: impl fmt::Display) -> Self {
        Self {
            reason: error.to_string(),
        }
    }
}

impl fmt::Display for LiteralError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.reason())
    }
}

impl std::error::Error for LiteralError {}

/// Why Polars could not read a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateReadError {
    reason: String,
}

impl DateReadError {
    /// The reason reported by the probe.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for DateReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.reason())
    }
}

impl std::error::Error for DateReadError {}

/// Resolves the dtype of the untyped literal by asking for its schema on an empty frame.
///
/// The reported dtype does not determine whether an authored number can adapt to an operand.
///
/// # Errors
///
/// When the literal cannot be planned.
pub fn literal_dtype(value: &LiteralValue) -> Result<Option<Dtype>, LiteralError> {
    literal_argument_dtype(literal_argument(value))
}

/// Classifies a programmatic float candidate, including observed nonfinite values.
pub(crate) fn float_literal_dtype(value: f64) -> Result<Option<Dtype>, LiteralError> {
    literal_argument_dtype(Argument::Float(value))
}

fn literal_argument_dtype(value: Argument) -> Result<Option<Dtype>, LiteralError> {
    crate::startup::ensure();
    let entry = catalog::entry("polars.lit")
        .ok_or_else(|| LiteralError::of("no literal catalogue entry"))?;
    let Some(Build::Function(build)) = catalog::builder(&entry.id()) else {
        return Err(LiteralError::of("no literal function builder"));
    };
    let arguments = Arguments::for_entry(entry, [("value", value)]).map_err(LiteralError::of)?;
    let expression = build(&arguments).map_err(LiteralError::of)?;
    let schema = DataFrame::empty()
        .lazy()
        .select([expression])
        .collect_schema()
        .map_err(LiteralError::of)?;
    Ok(schema.iter_values().next().map(from_polars_dtype))
}

/// Casts the value as Polars casts a typed literal, strictly on a one-row series.
///
/// # Errors
///
/// When Polars refuses the cast or its result cannot be represented as a scalar.
pub fn typed_literal(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    crate::startup::ensure();
    let dtype = try_to_polars_dtype(dtype.as_dtype()).map_err(LiteralError::of)?;
    let scalar =
        catalog::typed_literal(&literal_argument(value), &dtype).map_err(LiteralError::of)?;
    from_polars_scalar(&scalar).map_err(LiteralError::of)
}

pub(super) fn literal_argument(value: &LiteralValue) -> Argument {
    match value {
        LiteralValue::Integer(number) => Argument::Integer(*number),
        LiteralValue::Float(number) => Argument::Float(number.get()),
        LiteralValue::String(text) => Argument::String(text.clone()),
        LiteralValue::Boolean(flag) => Argument::Flag(Some(*flag)),
        LiteralValue::Null => Argument::Flag(None),
    }
}

/// Reads a date with Polars' format-less parser and writes it as canonical date text.
///
/// # Errors
///
/// When Polars cannot read the text as a date.
pub fn read_date(text: &str) -> Result<String, DateReadError> {
    crate::startup::ensure();
    let series = Series::new("".into(), [text]);
    let days = series
        .str()
        .and_then(|strings| strings.as_date(None, false))
        .and_then(|dates| dates.into_series().cast(&DataType::String))
        .map_err(|error| DateReadError {
            reason: error.to_string(),
        })?;
    days.str()
        .ok()
        .and_then(|strings| strings.get(0))
        .map(str::to_owned)
        .ok_or_else(|| DateReadError {
            reason: format!("{text:?} is not a date"),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ScalarValue;

    #[test]
    fn an_untyped_literal_reports_the_dtype_of_its_own_schema() {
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
    fn typed_literals_keep_wide_integers_float_bits_and_typed_nulls() {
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
            let target = spelling.parse().expect("a document dtype");
            let scalar = typed_literal(&literal, &target).expect("a literal scalar");
            assert_eq!(scalar.into_parts(), (dtype, expected), "{literal:?}");
        }
    }

    #[test]
    fn a_refused_literal_cast_keeps_the_native_reason() {
        let target = "Int8".parse().expect("a document dtype");
        let error = typed_literal(&LiteralValue::Integer(128), &target).expect_err("overflow");
        let native = Series::new("literal".into(), [128_i64])
            .strict_cast(&DataType::Int8)
            .expect_err("Polars refuses the narrowing cast");
        assert_eq!(error.reason(), native.to_string());
    }

    #[test]
    fn a_date_is_canonical_and_a_refusal_keeps_the_native_reason() {
        for text in ["2024/02/29", "29.02.2024"] {
            assert_eq!(read_date(text), Ok("2024-02-29".to_owned()));
        }
        let text = "not a date";
        let series = Series::new("".into(), [text]);
        let native = series
            .str()
            .expect("a string series")
            .as_date(None, false)
            .map(|_| ())
            .expect_err("Polars cannot infer a date format");
        assert_eq!(
            read_date(text).expect_err("no date").reason(),
            native.to_string()
        );
    }
}
