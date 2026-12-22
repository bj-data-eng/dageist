//! What a string entered for an argument reads as, with the dtype Polars gives the result. It reads
//! as an integer, a float, a Boolean, a list, a date, a duration or a string, as the engine reads
//! it.
//!
//! A step document holds a literal as one of its types of argument, so what the editor
//! needs from the engine is which of them the string it was given is. A string is read as each
//! parameter that takes a literal would read it:
//!
//! - **A numeric literal** as the document's own JSON reader reads a JSON number. Thus, what it
//!   reads here is what the document holds once it is written. An integer that an `i64` holds is an
//!   [`Integer`](Literal::Integer). A JSON number written with a decimal point or an exponent is a
//!   [`Float`](Literal::Float). `01`, `.5` and `+1` are not numeric. An integer beyond
//!   [`MAX_SAFE_INTEGER`] is read as the float it is nearest to. A host writes a numeric literal as
//!   a JSON number, which does not carry such an integer exactly. The document must read back the
//!   value that was read. A parameter that takes a float reads an integer as a float.
//! - **A Boolean** as Python writes one, `True` or `False`, with white space around it left out:
//!   the text form of a step document reads no other word as one. It is a `Boolean`.
//! - **A list** as Python writes a list of integers, floats, strings and Booleans, one deep. It is
//!   square brackets around items apart by commas. Each item is a numeric literal as above, a
//!   string between double or single quotation marks, or a Boolean. It has the dtype Python gives a
//!   list of its items, `List` of the dtype that types them, and is refused, with Python's words,
//!   where Python cannot read its items as one dtype. A string that is no such list is read as a
//!   string only. Only an expression and the `value` of `lit` read one.
//! - **A date** as Polars parses a string as a date when it is given no format: `str.to_date`
//!   infers it from a fixed list of patterns, and so does this. The document holds no date. The
//!   date is carried as the ISO 8601 string of the day Polars parsed. The reading has the dtype
//!   `Date`.
//! - **A duration** as Polars parses a duration string, which is the string given to
//!   `dt.offset_by`. The string holds integer amounts of units one after another, such as `1mo` or
//!   `2d12h`. A string entered for an expression that takes a duration is a `String` literal like
//!   any other, which Polars parses at execution. A parameter that takes a duration itself reads
//!   the string as one, with no dtype. Every build refuses a duration whose months, weeks, days and
//!   nanoseconds are too large for an `i64` of nanoseconds. Polars converts them without an
//!   overflow check. The limit applies to the length Polars gives the duration and to the longest
//!   it may be.
//! - **A pattern** as it is entered, with no dtype: it is not a value of any dtype, but the regular
//!   expression a method searches for. Whether it is one, which depends on the Boolean parameter
//!   that may make it a literal string, is for the step to say where it is built, with the reason,
//!   at the pattern's location.
//! - **A time zone** as it is entered, with no dtype: it is the name of a time zone and not a value
//!   of any dtype. Whether Polars reads it is for the step to say where it is built, with the
//!   reason, at the parameter.
//! - **A string** as it is, with the dtype `String`, or no dtype where the string is a path, which
//!   is not a value of any dtype.
//!
//! [`read_literal`] answers with one [`Read`] or [`Unread`] for each reading. The target of an
//! expression offers a numeric literal, a Boolean, a list and the string as entered, in this order.
//! The target of [`ValueType::AnyOrList`] offers the same readings. The target of
//! [`ValueType::Any`] leaves out the list.
//!
//! An empty string reads as no value.

use std::fmt;

use crate::document::{NotWritten, WrittenNumber, read_number};
use dageist_catalog::{KindName, ValueType};
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::{DurationUse, QueryError, QuestionContext, TemporalDtype};

use super::literal::Literal;
use dageist_catalog::allowed::Representative;

/// The largest integer read as an integer: the largest that a JSON number
/// carries exactly, because it is also the largest that an `f64` holds with
/// every integer below it.
pub const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// What a string is entered for: a parameter or an expression that takes a literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiteralTarget {
    /// An expression, where a literal stands as an expression of one
    /// literal: a numeric or string literal.
    Expression,
    /// A parameter that takes a literal of a type.
    Value(ValueType),
    /// A parameter that takes a Polars duration string.
    Duration,
    /// A parameter that takes a regular expression.
    Pattern,
    /// A parameter that takes a time zone.
    TimeZone,
    /// A parameter that takes a file, folder or cloud location.
    Path,
}

/// A string as the parameter or expression it was entered for reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    literal: Literal,
    dtype: Option<Representative>,
}

impl Read {
    /// The literal the document holds for the string.
    #[must_use]
    pub const fn literal(&self) -> &Literal {
        &self.literal
    }

    /// The class of the dtype Polars gives the reading. `None` where it has no
    /// dtype of its own: a path, a duration string and what Polars gives a dtype
    /// that has no class.
    #[must_use]
    pub const fn dtype(&self) -> Option<Representative> {
        self.dtype
    }

    /// A reading as the literal it is, with the dtype Polars gives that literal.
    fn of_literal(literal: Literal, questions: QuestionContext<'_>) -> Result<Self, EngineError> {
        let dtype = literal.class(questions)?;
        Ok(Self { literal, dtype })
    }

    /// A reading that has no dtype of its own.
    const fn without_dtype(literal: Literal) -> Self {
        Self {
            literal,
            dtype: None,
        }
    }
}

/// Why a string is not read as what it was entered for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// It is not numeric.
    NotNumeric,
    /// It is an integer written with a leading zero, such as `01`.
    LeadingZero,
    /// It is a numeric value that no `f64` holds.
    OutOfRange,
    /// It is a list whose items Python cannot read as one dtype, for this reason.
    NotAListOfOneDtype(String),
    /// It is a float, written with a decimal point or an exponent, where an integer is wanted.
    NotAnInteger,
    /// It is an integer beyond [`MAX_SAFE_INTEGER`], where an integer is
    /// wanted.
    AboveMaxSafeInteger,
    /// Polars parses it as no date, for this reason.
    NotADate(String),
    /// Polars parses it as no duration, for this reason.
    NotADuration(String),
}

impl fmt::Display for Unread {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotNumeric => write!(
                formatter,
                "not {} or {}",
                KindName::Integer,
                KindName::Float
            ),
            Self::LeadingZero => {
                formatter.write_str("an integer or float literal is written without a leading zero")
            }
            Self::OutOfRange => formatter.write_str("the literal is out of range for `Float64`"),
            Self::NotAnInteger => write!(formatter, "not {}", KindName::Integer),
            Self::AboveMaxSafeInteger => write!(
                formatter,
                "the integer is too large to be held exactly; write it as {}",
                KindName::Float
            ),
            Self::NotADate(reason)
            | Self::NotADuration(reason)
            | Self::NotAListOfOneDtype(reason) => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for Unread {}

/// What `text` reads as where it is entered for `target`: each way the parameter or expression
/// reads it, in the order it offers them, a [`Read`] or why it is not that. The string is read as
/// it is entered, white space included, except that a numeric literal may have white space around
/// it. No value is read of an empty string.
///
/// An expression that takes a numeric or string literal reads a numeric string first as a numeric
/// literal and then as a string. A parameter that takes one type of value reads it as that.
///
/// # Errors
///
/// When the engine could not answer a question about a reading.
pub fn read_literal(
    text: &str,
    target: LiteralTarget,
    questions: QuestionContext<'_>,
) -> Result<Vec<Result<Read, Unread>>, EngineError> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    Ok(match target {
        LiteralTarget::Expression | LiteralTarget::Value(ValueType::Any | ValueType::AnyOrList) => {
            let mut readings = Vec::new();
            if let Ok(literal) = numeric_literal(text) {
                readings.push(Ok(Read::of_literal(literal, questions)?));
            }
            if let Some(boolean) = boolean(text) {
                readings.push(Ok(Read::of_literal(boolean, questions)?));
            }
            if !matches!(target, LiteralTarget::Value(ValueType::Any))
                && let Some(list) = list(text)
            {
                readings.push(list_reading(list, questions)?);
            }
            readings.push(Ok(Read::of_literal(
                Literal::String(text.to_owned()),
                questions,
            )?));
            readings
        }
        LiteralTarget::Value(ValueType::Integer) => {
            vec![read_parsed_literal(integer_literal(text), questions)?]
        }
        LiteralTarget::Value(ValueType::Float) => {
            vec![read_parsed_literal(float_literal(text), questions)?]
        }
        LiteralTarget::Value(ValueType::String) => {
            vec![Ok(Read::of_literal(
                Literal::String(text.to_owned()),
                questions,
            )?)]
        }
        LiteralTarget::Value(ValueType::Date) => vec![date(text, questions)?],
        LiteralTarget::Duration => vec![duration(text, questions)?],
        LiteralTarget::Pattern | LiteralTarget::TimeZone | LiteralTarget::Path => {
            vec![Ok(Read::without_dtype(Literal::String(text.to_owned())))]
        }
    })
}

fn read_parsed_literal(
    parsed: Result<Literal, Unread>,
    questions: QuestionContext<'_>,
) -> Result<Result<Read, Unread>, EngineError> {
    match parsed {
        Ok(literal) => Read::of_literal(literal, questions).map(Ok),
        Err(unread) => Ok(Err(unread)),
    }
}

/// Whether the integer `value`, either side of zero, is no larger than [`MAX_SAFE_INTEGER`].
/// The absolute value is taken unsigned, so that the smallest `i64` is not negated.
const fn is_exact(value: i64) -> bool {
    value.unsigned_abs() <= MAX_SAFE_INTEGER.unsigned_abs()
}

/// The numeric value of `text`, as the document reads it, before it becomes a literal.
fn written(text: &str) -> Result<WrittenNumber, Unread> {
    read_number(text).map_err(|problem| match problem {
        NotWritten::NotNumeric => Unread::NotNumeric,
        NotWritten::LeadingZero => Unread::LeadingZero,
        NotWritten::OutOfRange => Unread::OutOfRange,
    })
}

/// The numeric literal that `text` is: an integer where it is written as one that can be written
/// exactly, and otherwise a float.
fn numeric_literal(text: &str) -> Result<Literal, Unread> {
    Ok(match written(text)? {
        WrittenNumber::Integer(value) if is_exact(value) => Literal::Integer(value),
        WrittenNumber::Integer(value) => Literal::Float(value as f64),
        WrittenNumber::Float(value) | WrittenNumber::Large(value) => Literal::Float(value),
    })
}

/// The integer `text` is, which a float or an integer too large is not.
fn integer_literal(text: &str) -> Result<Literal, Unread> {
    match written(text)? {
        WrittenNumber::Integer(value) if is_exact(value) => Ok(Literal::Integer(value)),
        WrittenNumber::Integer(_) | WrittenNumber::Large(_) => Err(Unread::AboveMaxSafeInteger),
        WrittenNumber::Float(_) => Err(Unread::NotAnInteger),
    }
}

/// The float `text` is, which an integer is as well.
fn float_literal(text: &str) -> Result<Literal, Unread> {
    let value = match written(text)? {
        WrittenNumber::Integer(value) => value as f64,
        WrittenNumber::Float(value) | WrittenNumber::Large(value) => value,
    };
    Ok(Literal::Float(value))
}

/// The Boolean `text` is, `True` or `False` as Python writes one.
fn boolean(text: &str) -> Option<Literal> {
    match text.trim() {
        "True" => Some(Literal::Boolean(true)),
        "False" => Some(Literal::Boolean(false)),
        _ => None,
    }
}

/// The reading of a list literal: the list with the dtype Python gives its items, or why Python
/// does not read them as one dtype.
fn list_reading(
    list: Literal,
    questions: QuestionContext<'_>,
) -> Result<Result<Read, Unread>, EngineError> {
    match list.list_dtype() {
        Some(Err((_, words))) => {
            questions.request.check()?;
            Ok(Err(Unread::NotAListOfOneDtype(words)))
        }
        _ => Read::of_literal(list, questions).map(Ok),
    }
}

/// The list `text` is, written as Python writes a list of integers, floats, strings and Booleans,
/// or `None` where it is no such list.
fn list(text: &str) -> Option<Literal> {
    let inner = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut items = Vec::new();
    let mut rest = inner.trim_start();
    while !rest.is_empty() {
        let (item, after) = list_item(rest)?;
        items.push(item);
        let after = after.trim_start();
        rest = match after.strip_prefix(',') {
            // A comma may end the list, as Python allows.
            Some(more) => more.trim_start(),
            None if after.is_empty() => after,
            None => return None,
        };
    }
    Some(Literal::List(items))
}

/// The first item of `text`, a numeric literal, a Boolean or a string between quotation marks, and
/// what follows it.
fn list_item(text: &str) -> Option<(Literal, &str)> {
    let first = text.chars().next()?;
    if first == '"' || first == '\'' {
        return quoted(text, first);
    }
    let end = text.find(',').unwrap_or(text.len());
    let (word, after) = text.split_at(end);
    let item = boolean(word).or_else(|| numeric_literal(word.trim()).ok())?;
    Some((item, after))
}

/// The string between the quotation marks `quote` that `text` begins with, as Python reads it, and
/// what follows it.
fn quoted(text: &str, quote: char) -> Option<(Literal, &str)> {
    let mut read = String::new();
    let mut characters = text.char_indices().skip(1);
    while let Some((at, character)) = characters.next() {
        match character {
            found if found == quote => {
                return Some((Literal::String(read), &text[at + found.len_utf8()..]));
            }
            '\\' => {
                read.push(match characters.next()?.1 {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    escaped @ ('\\' | '"' | '\'') => escaped,
                    _ => return None,
                });
            }
            other => read.push(other),
        }
    }
    None
}

/// The date Polars parses `text` as, with no format given.
fn date(text: &str, questions: QuestionContext<'_>) -> Result<Result<Read, Unread>, EngineError> {
    match questions.engine.parse_date(questions.request, text) {
        Ok(written) => Ok(Ok(Read {
            literal: Literal::String(written),
            dtype: Some(Representative::Date),
        })),
        Err(QueryError::Rejected(error)) => Ok(Err(Unread::NotADate(error.to_string()))),
        Err(QueryError::Engine(error)) => Err(error),
    }
}

/// The duration Polars parses `text` as.
fn duration(
    text: &str,
    questions: QuestionContext<'_>,
) -> Result<Result<Read, Unread>, EngineError> {
    match questions.engine.check_duration(
        questions.request,
        text,
        DurationUse::Offset,
        &TemporalDtype::Unknown,
    ) {
        Ok(()) => Ok(Ok(Read::without_dtype(Literal::String(text.to_owned())))),
        Err(QueryError::Rejected(error)) => {
            Ok(Err(Unread::NotADuration(error.reason().to_owned())))
        }
        Err(QueryError::Engine(error)) => Err(error),
    }
}
