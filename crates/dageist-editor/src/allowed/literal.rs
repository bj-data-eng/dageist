//! A number or text typed in, and the dtype Polars gives it.

use dageist_engine_contract::polars::{QueryError, QuestionContext};
use dageist_engine_contract::{EngineError, LiteralValue};

use dageist_catalog::allowed::Representative;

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
            Self::Float(value) => dageist_engine_contract::format_float(*value),
            Self::String(text) => text.clone(),
        }
    }

    /// The class of the dtype Polars gives the literal, worked out as the
    /// schema of the literal on a table with no rows. Programmatic nonfinite floats
    /// have the pinned class `Float64`. When Polars refuses the literal or gives it
    /// a dtype that has no class, this returns `None`.
    ///
    /// # Errors
    ///
    /// When the request was interrupted or the engine could not complete the question.
    pub fn class(
        &self,
        questions: QuestionContext<'_>,
    ) -> Result<Option<Representative>, EngineError> {
        let value = match self {
            Self::Integer(value) => LiteralValue::Integer(*value),
            Self::Float(value) => match LiteralValue::float(*value) {
                Ok(literal) => literal,
                Err(_) => {
                    // Polars materializes a dynamic float as Float64 regardless of its value.
                    questions.request.check()?;
                    return Ok(Some(Representative::Float64));
                }
            },
            Self::String(value) => LiteralValue::String(value.clone()),
        };
        match questions.engine.literal_dtype(questions.request, &value) {
            Ok(dtype) => Ok(dtype.as_ref().and_then(Representative::of)),
            Err(QueryError::Rejected(_)) => Ok(None),
            Err(QueryError::Engine(error)) => Err(error),
        }
    }
}
