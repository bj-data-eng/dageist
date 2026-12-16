//! What a text typed into a slot reads as: a number, a flag, a list, a date, a
//! duration or text, as the engine reads it, with the dtype Polars gives the result.
//!
//! A step document holds a typed value as one of its kinds of argument, so what
//! the editor needs from the engine is which of them the text it was given is.
//! A text is read as each place that takes a typed value would read it:
//!
//! - **A number** as the document's own JSON reader reads one, so what it reads
//!   here is what the document holds once it is written: a whole number an
//!   `i64` holds is an [`Integer`](Literal::Integer), a number written with a
//!   fraction or an exponent is a [`Float`](Literal::Float), and `01`, `.5` and
//!   `+1` are no numbers. A whole number beyond [`LARGEST_WHOLE_NUMBER`] is read
//!   as the number with a fraction it is nearest to: a host writes a number as
//!   JSON, which does not carry it exactly past that, and the document is not
//!   to read back another number than the one that was read. A parameter that
//!   takes a number with a fraction reads a whole number as one.
//! - **A flag** as Python writes one, `True` or `False`, with white space around it left out: the
//!   text form of a step document reads no other word as one. It is a `Boolean`.
//! - **A list** as Python writes a list of numbers, texts and flags, one deep: square brackets
//!   around items apart by commas, each a number as above, a text between double or single
//!   quotation marks, or a flag. It has the dtype Python gives a list of its items, `List` of
//!   the dtype that types them, and is refused, with Python's words, where Python cannot read
//!   its items as one dtype. A text that is no such list is read as text only. Only a slot that
//!   takes a list reads one: an expression, and the value of `lit`.
//! - **A date** as Polars reads a text as a date when it is given no format:
//!   `str.to_date` infers it from a fixed list of patterns, and so does this.
//!   The document holds no date, so the date is carried as the ISO text of the
//!   day Polars read.
//! - **A duration** as Polars reads a duration string: the text given to
//!   `dt.offset_by`, whole amounts of units one after another,
//!   such as `1mo` or `2d12h`. A text typed into an expression that takes a
//!   duration is a `String` literal like any other, which Polars reads when it
//!   runs rows; only a slot that takes a duration itself reads the text as one.
//!   A duration whose months, weeks, days and nanoseconds do not fit an `i64` of
//!   nanoseconds, in the length Polars gives it and in the longest it may be, is
//!   refused in every build, for Polars converts them unchecked.
//! - **A pattern** as it is typed, with no dtype: it is not a value of any dtype, but the
//!   regular expression a method looks for. Whether it is one, which depends on the flag that may
//!   make it plain text, is for the step to say where it is built, with the reason, at the
//!   pattern's place.
//! - **A time zone** as it is typed, with no dtype: it is the name of a zone and not a value of
//!   any dtype. Whether Polars reads it is for the step to say where it is built, with the
//!   reason, at the parameter.
//! - **Text** as it is, with the dtype `String`, or none where the text is a
//!   path, which is not a value of any dtype.
//!
//! Nothing typed reads as nothing.

use std::fmt;

use crate::document::{NotWritten, WrittenNumber, read_number};
use dageist_catalog::{KindName, ValueType};
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::{DurationUse, MomentDtype, QueryError, QuestionContext};

use super::literal::Literal;
use dageist_catalog::allowed::Representative;

/// The largest whole number read as a whole number: the largest that a JSON
/// number carries exactly, because it is also the largest that an `f64` holds
/// with every whole number below it.
pub const LARGEST_WHOLE_NUMBER: i64 = (1 << 53) - 1;

/// What a text is typed into: a place that takes a typed value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed {
    /// An expression, where a typed value stands as a chain of one literal: a
    /// number or text.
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

/// A text as the slot it was typed into reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    literal: Literal,
    dtype: Option<Representative>,
}

impl Read {
    /// The literal the document holds for the text.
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
    const fn untyped(literal: Literal) -> Self {
        Self {
            literal,
            dtype: None,
        }
    }
}

/// Why a text is not read as what it was typed into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// It is not a number.
    NotANumber,
    /// It is a whole number written with a leading zero, such as `01`.
    LeadingZero,
    /// It is a number no `f64` holds.
    OutOfRange,
    /// It is a list whose items Python cannot read as one dtype, for this reason.
    NotAListOfOneDtype(String),
    /// It is a number with a fraction or an exponent, where a whole number is
    /// wanted.
    NotAWholeNumber,
    /// It is a whole number past [`LARGEST_WHOLE_NUMBER`], where a whole number
    /// is wanted.
    TooLargeForAWholeNumber,
    /// Polars reads it as no date, for this reason.
    NotADate(String),
    /// Polars reads it as no duration, for this reason.
    NotADuration(String),
}

impl fmt::Display for Unread {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotANumber => write!(
                formatter,
                "not {} or {}",
                KindName::Integer,
                KindName::Float
            ),
            Self::LeadingZero => {
                formatter.write_str("an integer or float literal is written without a leading zero")
            }
            Self::OutOfRange => formatter.write_str("the literal is out of range for `Float64`"),
            Self::NotAWholeNumber => write!(formatter, "not {}", KindName::Integer),
            Self::TooLargeForAWholeNumber => write!(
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

/// What `text` reads as where it is typed into `typed`: each way the slot reads
/// it, in the order it offers them, a [`Read`] or why it is not that. The text
/// is read as it is typed, white space included, except that a number may have
/// white space around it. Nothing is read of an empty text.
///
/// A slot that takes a number or text reads a text that is a number as one
/// first and as text after; a slot that takes one kind of value reads it as that.
///
/// # Errors
///
/// When the engine could not answer a question about a reading.
pub fn read_typed(
    text: &str,
    typed: Typed,
    questions: QuestionContext<'_>,
) -> Result<Vec<Result<Read, Unread>>, EngineError> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    Ok(match typed {
        Typed::Expression | Typed::Value(ValueType::Any | ValueType::AnyOrList) => {
            let mut readings = Vec::new();
            if let Ok(number) = number(text) {
                readings.push(Ok(Read::of_literal(number, questions)?));
            }
            if let Some(flag) = flag(text) {
                readings.push(Ok(Read::of_literal(flag, questions)?));
            }
            if !matches!(typed, Typed::Value(ValueType::Any))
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
        Typed::Value(ValueType::Integer) => {
            vec![read_number_as_literal(whole_number(text), questions)?]
        }
        Typed::Value(ValueType::Float) => {
            vec![read_number_as_literal(float_number(text), questions)?]
        }
        Typed::Value(ValueType::String) => {
            vec![Ok(Read::of_literal(
                Literal::String(text.to_owned()),
                questions,
            )?)]
        }
        Typed::Value(ValueType::Date) => vec![date(text, questions)?],
        Typed::Duration => vec![duration(text, questions)?],
        Typed::Pattern | Typed::TimeZone | Typed::Path => {
            vec![Ok(Read::untyped(Literal::String(text.to_owned())))]
        }
    })
}

fn read_number_as_literal(
    parsed: Result<Literal, Unread>,
    questions: QuestionContext<'_>,
) -> Result<Result<Read, Unread>, EngineError> {
    match parsed {
        Ok(literal) => Read::of_literal(literal, questions).map(Ok),
        Err(unread) => Ok(Err(unread)),
    }
}

/// Whether the whole number `value`, either side of zero, is no larger than [`LARGEST_WHOLE_NUMBER`].
/// The distance from zero is taken unsigned, so that the smallest `i64` is not negated.
const fn is_exact(value: i64) -> bool {
    value.unsigned_abs() <= LARGEST_WHOLE_NUMBER.unsigned_abs()
}

/// The number `text` is, as the document reads one, before it is given a literal.
fn written(text: &str) -> Result<WrittenNumber, Unread> {
    read_number(text).map_err(|problem| match problem {
        NotWritten::NotANumber => Unread::NotANumber,
        NotWritten::LeadingZero => Unread::LeadingZero,
        NotWritten::OutOfRange => Unread::OutOfRange,
    })
}

/// The number `text` is: a whole number where it is written as one that can be
/// written exactly, and otherwise a number with a fraction.
fn number(text: &str) -> Result<Literal, Unread> {
    Ok(match written(text)? {
        WrittenNumber::Integer(value) if is_exact(value) => Literal::Integer(value),
        WrittenNumber::Integer(value) => Literal::Float(value as f64),
        WrittenNumber::Float(value) | WrittenNumber::Large(value) => Literal::Float(value),
    })
}

/// The whole number `text` is, which a number with a fraction or too large is not.
fn whole_number(text: &str) -> Result<Literal, Unread> {
    match written(text)? {
        WrittenNumber::Integer(value) if is_exact(value) => Ok(Literal::Integer(value)),
        WrittenNumber::Integer(_) | WrittenNumber::Large(_) => Err(Unread::TooLargeForAWholeNumber),
        WrittenNumber::Float(_) => Err(Unread::NotAWholeNumber),
    }
}

/// The number with a fraction `text` is, which a whole number is as well.
fn float_number(text: &str) -> Result<Literal, Unread> {
    let value = match written(text)? {
        WrittenNumber::Integer(value) => value as f64,
        WrittenNumber::Float(value) | WrittenNumber::Large(value) => value,
    };
    Ok(Literal::Float(value))
}

/// The flag `text` is, `True` or `False` as Python writes one.
fn flag(text: &str) -> Option<Literal> {
    match text.trim() {
        "True" => Some(Literal::Flag(true)),
        "False" => Some(Literal::Flag(false)),
        _ => None,
    }
}

/// The reading of a list typed in: the list with the dtype Python gives its items, or why Python
/// does not read them as one.
fn list_reading(
    list: Literal,
    questions: QuestionContext<'_>,
) -> Result<Result<Read, Unread>, EngineError> {
    match list.list_type() {
        Some(Err((_, words))) => {
            questions.request.check()?;
            Ok(Err(Unread::NotAListOfOneDtype(words)))
        }
        _ => Read::of_literal(list, questions).map(Ok),
    }
}

/// The list `text` is, written as Python writes a list of numbers, texts and flags, or `None`
/// where it is no such list.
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

/// The first item of `text`, a number, a flag or a text between quotation marks, and what follows it.
fn list_item(text: &str) -> Option<(Literal, &str)> {
    let first = text.chars().next()?;
    if first == '"' || first == '\'' {
        return quoted(text, first);
    }
    let end = text.find(',').unwrap_or(text.len());
    let (word, after) = text.split_at(end);
    let item = flag(word).or_else(|| number(word.trim()).ok())?;
    Some((item, after))
}

/// The text between the quotation marks `quote` that `text` begins with, as Python reads it, and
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

/// The date Polars reads `text` as, with no format given.
fn date(text: &str, questions: QuestionContext<'_>) -> Result<Result<Read, Unread>, EngineError> {
    match questions.engine.read_date(questions.request, text) {
        Ok(written) => Ok(Ok(Read {
            literal: Literal::String(written),
            dtype: Some(Representative::Date),
        })),
        Err(QueryError::Rejected(error)) => Ok(Err(Unread::NotADate(error.to_string()))),
        Err(QueryError::Engine(error)) => Err(error),
    }
}

/// The duration Polars reads `text` as.
fn duration(
    text: &str,
    questions: QuestionContext<'_>,
) -> Result<Result<Read, Unread>, EngineError> {
    match questions.engine.check_duration(
        questions.request,
        text,
        DurationUse::Offset,
        &MomentDtype::Unknown,
    ) {
        Ok(()) => Ok(Ok(Read::untyped(Literal::String(text.to_owned())))),
        Err(QueryError::Rejected(error)) => {
            Ok(Err(Unread::NotADuration(error.reason().to_owned())))
        }
        Err(QueryError::Engine(error)) => Err(error),
    }
}
