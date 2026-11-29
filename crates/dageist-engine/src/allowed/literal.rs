//! A number or text typed in, and the dtype Polars gives it.

use crate::document::LiteralValue;
use crate::questions::{float_literal_dtype, literal_dtype};

use super::dtype::Representative;

/// A number or text typed in, as a document writes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    /// A whole number.
    Integer(i64),
    /// A number with a fraction, or too large for a whole number.
    Float(f64),
    /// Text.
    String(String),
}

impl Literal {
    /// The literal as the editor shows it, which is the words the engine writes it with
    /// elsewhere:
    ///
    /// - a whole number as its digits;
    /// - a number with a fraction as Python writes it, so that a whole one keeps its
    ///   fraction, `1.0`, and is not taken for a whole number, and one below 1e-4 or from
    ///   1e16 on is written with an exponent, `1e+20`, as a summary writes it;
    /// - text as it is, with no quotation marks and nothing escaped. The editor draws text
    ///   between quotation marks of its own, and a summary, which has no such drawing,
    ///   writes it as a Python string.
    #[must_use]
    pub fn shown(&self) -> String {
        match self {
            Self::Integer(value) => value.to_string(),
            Self::Float(value) => crate::document::float(*value),
            Self::String(text) => text.clone(),
        }
    }

    /// The class of the dtype Polars gives the literal, worked out as the
    /// schema of the literal on a table with no rows: no data is read. `None`
    /// where Polars refuses the literal or gives it a dtype that has no class.
    #[must_use]
    pub fn class(&self) -> Option<Representative> {
        let dtype = match self {
            Self::Integer(value) => literal_dtype(&LiteralValue::Integer(*value)),
            Self::Float(value) => float_literal_dtype(*value),
            Self::String(value) => literal_dtype(&LiteralValue::String(value.clone())),
        }
        .ok()??;
        Representative::of(&dtype)
    }
}
