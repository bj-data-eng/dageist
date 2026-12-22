//! A numeric, string, Boolean or list literal, and the dtype Polars gives it.

use dageist_engine_contract::polars::{QueryError, QuestionContext};
use dageist_engine_contract::{EngineError, LiteralValue};

use crate::document::{value_from_literal, value_python};
use dageist_catalog::allowed::{ListElement, Representative, list_literal_dtype};
use dageist_catalog::{Kind, ValueType};

/// A numeric, string, Boolean or list literal, as a document writes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    /// An integer.
    Integer(i64),
    /// A float, or an integer too large for an `i64`.
    Float(f64),
    /// A string.
    String(String),
    /// A Boolean, `True` or `False`.
    Boolean(bool),
    /// A list of integers, floats, strings and Booleans, one deep: no item of it is a list. The
    /// dtype of the list is the one Python gives its items, which [`class`](Self::class) works out.
    List(Vec<Literal>),
}

impl Literal {
    /// The literal as the editor shows it, which is the words the engine writes it with
    /// elsewhere:
    ///
    /// - an integer as its digits;
    /// - a float as Python writes it, so that an integral one keeps its decimal point, `1.0`, and
    ///   is not taken for an integer, and one below 1e-4 or from 1e16 on is written with an
    ///   exponent, `1e+20`, as a summary writes it;
    /// - a string as it is, with no quotation marks and no character escaped. The editor draws a
    ///   string between quotation marks of its own, and a summary, which has no such drawing,
    ///   writes it as a Python string literal;
    /// - a Boolean as Python writes it, `True` or `False`;
    /// - a list in square brackets, each item written as a summary writes it, so that a string in a
    ///   list is quoted and escaped, which the editor draws no quotation marks for.
    #[must_use]
    pub fn shown(&self) -> String {
        match self {
            Self::Integer(value) => value.to_string(),
            Self::Float(value) => dageist_engine_contract::format_float(*value),
            Self::String(string) => string.clone(),
            Self::Boolean(true) => "True".to_owned(),
            Self::Boolean(false) => "False".to_owned(),
            Self::List(items) => {
                let written: Vec<String> = items
                    .iter()
                    .map(|item| {
                        value_python(&value_from_literal(item, Kind::Value(ValueType::Any)))
                            .unwrap_or_default()
                    })
                    .collect();
                format!("[{}]", written.join(", "))
            }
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
            // A Boolean literal is a `Boolean` and a list the one Python types its items as, which
            // the walk reads as they are written, without asking Polars.
            Self::Boolean(_) => {
                questions.request.check()?;
                return Ok(Some(Representative::Boolean));
            }
            Self::List(_) => {
                questions.request.check()?;
                return Ok(self
                    .list_dtype()
                    .and_then(Result::ok)
                    .as_ref()
                    .and_then(Representative::of));
            }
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

    /// The dtype Python gives a list of `items`, or the rule and the words that refuse it where
    /// it gives it none. `None` for what is no list.
    pub(crate) fn list_dtype(
        &self,
    ) -> Option<Result<dageist_engine_contract::Dtype, (dageist_engine_contract::Rule, String)>>
    {
        let Self::List(items) = self else {
            return None;
        };
        let elements: Vec<ListElement> = items
            .iter()
            .map(|item| match item {
                Self::Integer(_) => Some(ListElement::Integer),
                Self::Float(_) => Some(ListElement::Float),
                Self::String(_) => Some(ListElement::String),
                Self::Boolean(_) => Some(ListElement::Boolean),
                Self::List(_) => None,
            })
            .collect::<Option<_>>()?;
        Some(list_literal_dtype(&elements, None))
    }
}
