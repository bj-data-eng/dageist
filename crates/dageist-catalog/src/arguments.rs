//! Structural validation shared by document arguments and built arguments.

use dageist_engine_contract::BuildError;

use crate::{Entry, Kind, Parameter, Shape, ValueType};

/// The parts of an argument the parameter metadata can inspect.
#[derive(Debug)]
pub enum ArgumentView<'a, A> {
    Expression,
    Columns,
    Field,
    Integer,
    Float,
    String,
    Flag,
    Choice(&'a str),
    Dtype,
    Duration,
    Pattern,
    TimeZone,
    Table,
    Path,
    Pairs(&'a [(A, A)]),
    Many(&'a [A]),
}

impl<A> ArgumentView<'_, A> {
    /// Names the kind in an argument diagnostic.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Expression => "an expression",
            Self::Columns => "column names",
            Self::Field => "a field name",
            Self::Integer => "a whole number",
            Self::Float => "a number",
            Self::String => "text",
            Self::Flag => "a flag",
            Self::Choice(_) => "a choice",
            Self::Dtype => "a dtype",
            Self::Duration => "a duration",
            Self::Pattern => "a pattern",
            Self::TimeZone => "a time zone",
            Self::Table => "a table",
            Self::Path => "a path",
            Self::Pairs(_) => "pairs",
            Self::Many(_) => "a list",
        }
    }
}

/// An authored or built argument, inspected without copying its leaves.
pub trait ArgumentValue: Sized {
    /// Borrows the parts that participate in structural validation.
    fn view(&self) -> ArgumentView<'_, Self>;
}

const fn expects(kind: Kind) -> &'static str {
    match kind {
        Kind::Expression(_) => "an expression",
        Kind::Column => "column names",
        Kind::Field => "a field name",
        Kind::Value(ValueType::Integer) => "a whole number",
        Kind::Value(ValueType::Float) => "a number",
        Kind::Value(ValueType::String) => "text",
        // No argument holds a date yet, so no argument fits it.
        Kind::Value(ValueType::Date) => "a date",
        Kind::Value(ValueType::Any) => "a number, text or a flag",
        Kind::Value(ValueType::AnyOrList) => "a number, text, a flag or a list of them",
        Kind::Flag => "a flag",
        Kind::Choice(_) => "a choice",
        Kind::Dtype => "a dtype",
        Kind::Duration => "a duration",
        Kind::Pattern => "a pattern",
        Kind::TimeZone => "a time zone",
        Kind::Table => "a table",
        Kind::Path => "a path",
        Kind::Pairs(..) => "pairs",
        Kind::ColumnDtypes => "pairs of a column and a dtype, or a dtype",
    }
}

/// A part of the way from a parameter to a refused argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgumentPart {
    Item(usize),
    Key(usize),
    Value(usize),
}

/// The structural reason an argument was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentErrorKind {
    UnknownParameter(String),
    Repeated {
        parameter: &'static str,
    },
    WrongKind {
        parameter: &'static str,
        expected: &'static str,
        found: &'static str,
    },
    UnknownChoice {
        parameter: &'static str,
        word: String,
    },
}

/// The reason a given argument does not fit, with the place inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgumentError {
    reason: ArgumentErrorKind,
    parts: Vec<ArgumentPart>,
}

impl ArgumentError {
    const fn new(reason: ArgumentErrorKind) -> Self {
        Self {
            reason,
            parts: Vec::new(),
        }
    }

    fn wrong<A>(
        parameter: &'static str,
        expected: &'static str,
        found: &ArgumentView<'_, A>,
    ) -> Self {
        Self::new(ArgumentErrorKind::WrongKind {
            parameter,
            expected,
            found: found.kind_name(),
        })
    }

    /// The structural reason without its nested place.
    #[must_use]
    pub fn into_kind(self) -> ArgumentErrorKind {
        self.reason
    }

    /// The name of the parameter that was refused.
    #[must_use]
    pub fn parameter(&self) -> &str {
        match &self.reason {
            ArgumentErrorKind::UnknownParameter(name) => name,
            ArgumentErrorKind::Repeated { parameter }
            | ArgumentErrorKind::WrongKind { parameter, .. }
            | ArgumentErrorKind::UnknownChoice { parameter, .. } => parameter,
        }
    }

    /// The nested place from the parameter to the refused argument part.
    pub fn parts(&self) -> impl Iterator<Item = &ArgumentPart> {
        self.parts.iter().rev()
    }

    fn under(mut self, part: ArgumentPart) -> Self {
        self.parts.push(part);
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckPurpose {
    Admission,
    DocumentPlace,
}

/// Whether `argument` is one value of `kind`.
fn check_kind<A: ArgumentValue>(
    parameter: &'static str,
    kind: Kind,
    argument: ArgumentView<'_, A>,
    purpose: CheckPurpose,
) -> Result<(), ArgumentError> {
    use ArgumentView as V;

    match (kind, argument) {
        (Kind::Expression(_), V::Expression)
        | (Kind::Column, V::Columns)
        | (Kind::Value(ValueType::Integer), V::Integer)
        | (Kind::Value(ValueType::Float), V::Float)
        | (Kind::Value(ValueType::String), V::String)
        | (
            Kind::Value(ValueType::Any | ValueType::AnyOrList),
            V::Integer | V::Float | V::String | V::Flag,
        )
        | (Kind::Flag, V::Flag)
        | (Kind::Dtype, V::Dtype)
        | (Kind::Duration, V::Duration)
        | (Kind::Pattern, V::Pattern)
        | (Kind::TimeZone, V::TimeZone)
        | (Kind::Table, V::Table)
        | (Kind::Path, V::Path) => Ok(()),
        // The document's historical error path treats field names as mismatches.
        (Kind::Field, V::Field) if purpose == CheckPurpose::Admission => Ok(()),
        (Kind::Choice(words), V::Choice(word)) if words.contains(&word) => Ok(()),
        (Kind::Choice(_), V::Choice(word)) => {
            Err(ArgumentError::new(ArgumentErrorKind::UnknownChoice {
                parameter,
                word: word.to_owned(),
            }))
        }
        (Kind::Pairs(key, value), V::Pairs(pairs)) => {
            for (at, (first, second)) in pairs.iter().enumerate() {
                check_kind(parameter, *key, first.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Key(at)))?;
                check_kind(parameter, *value, second.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Value(at)))?;
            }
            Ok(())
        }
        (Kind::ColumnDtypes, V::Dtype) => Ok(()),
        (Kind::ColumnDtypes, V::Pairs(pairs)) => {
            for (at, (first, second)) in pairs.iter().enumerate() {
                check_kind(parameter, Kind::Column, first.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Key(at)))?;
                check_kind(parameter, Kind::Dtype, second.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Value(at)))?;
            }
            Ok(())
        }
        (kind, other) => Err(ArgumentError::wrong(parameter, expects(kind), &other)),
    }
}

/// Whether `argument` is what `parameter` holds: its kind, in its shape.
fn check<A: ArgumentValue>(
    parameter: &Parameter,
    argument: &A,
    purpose: CheckPurpose,
) -> Result<(), ArgumentError> {
    let (name, kind) = (parameter.name(), parameter.kind());
    match (parameter.shape(), argument.view()) {
        (Shape::Many | Shape::PerItem(_), ArgumentView::Many(items)) => {
            for (at, item) in items.iter().enumerate() {
                check_kind(name, kind, item.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Item(at)))?;
            }
            Ok(())
        }
        (Shape::Many, other) if purpose == CheckPurpose::Admission => {
            Err(ArgumentError::wrong(name, "a list", &other))
        }
        // A list of whole numbers typed in, where the parameter is an expression that takes one.
        (Shape::One, ArgumentView::Many(items)) if parameter.takes_a_list_of_whole_numbers() => {
            for (at, item) in items.iter().enumerate() {
                check_kind(name, Kind::Value(ValueType::Integer), item.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Item(at)))?;
            }
            Ok(())
        }
        // A list typed in holds values of one deep, never another list.
        (Shape::One, ArgumentView::Many(items)) if kind == Kind::Value(ValueType::AnyOrList) => {
            for (at, item) in items.iter().enumerate() {
                check_kind(name, Kind::Value(ValueType::Any), item.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Item(at)))?;
            }
            Ok(())
        }
        (Shape::One | Shape::PerItem(_) | Shape::Many, one) => check_kind(name, kind, one, purpose),
    }
}

/// Checks one argument's name, shape, kind, choice and uniqueness, in that order.
///
/// # Errors
///
/// Returns its first structural fault. The caller supplies the names already accepted.
pub fn validate_argument(
    entry: &Entry,
    name: &str,
    argument: &impl ArgumentValue,
    seen: impl FnOnce(&'static str) -> bool,
) -> Result<&'static str, ArgumentError> {
    let parameter = entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .ok_or_else(|| ArgumentError::new(ArgumentErrorKind::UnknownParameter(name.to_owned())))?;
    check(parameter, argument, CheckPurpose::Admission)?;
    let name = parameter.name();
    if seen(name) {
        return Err(ArgumentError::new(ArgumentErrorKind::Repeated {
            parameter: name,
        }));
    }
    Ok(name)
}

/// Check authored arguments in order. Omitted parameters keep their defaults,
/// even when a later stage needs a value for them.
///
/// # Errors
///
/// Returns the first structural fault and its document argument place.
pub fn validate_arguments(
    entry: &Entry,
    given: &[(&str, impl ArgumentValue)],
) -> Result<(), ArgumentError> {
    validate_argument_sequence(entry, given.iter().map(|(name, value)| (*name, value)))
}

pub(crate) fn validate_argument_sequence<'a, A: ArgumentValue + 'a>(
    entry: &Entry,
    given: impl Iterator<Item = (&'a str, &'a A)> + Clone,
) -> Result<(), ArgumentError> {
    for (at, (name, argument)) in given.clone().enumerate() {
        validate_argument(entry, name, argument, |name| {
            given.clone().take(at).any(|(prior, _)| prior == name)
        })
        .map_err(|mut error| {
            error.parts = document_parts(entry, given.clone(), &error);
            error
        })?;
    }
    Ok(())
}

/// The document locates shape and choice refusals against the first argument
/// for the parameter, including when a later occurrence caused the refusal.
fn document_parts<'a, A: ArgumentValue + 'a>(
    entry: &Entry,
    mut given: impl Iterator<Item = (&'a str, &'a A)>,
    error: &ArgumentError,
) -> Vec<ArgumentPart> {
    if !matches!(
        error.reason,
        ArgumentErrorKind::WrongKind { .. } | ArgumentErrorKind::UnknownChoice { .. }
    ) {
        return Vec::new();
    }
    let name = error.parameter();
    let parameter = entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name);
    let first = given.find(|(given_name, _)| *given_name == name);
    parameter
        .zip(first)
        .and_then(|(parameter, (_, argument))| {
            check(parameter, argument, CheckPurpose::DocumentPlace).err()
        })
        .map_or_else(Vec::new, |error| error.parts)
}

impl From<ArgumentError> for BuildError {
    fn from(error: ArgumentError) -> Self {
        match error.into_kind() {
            ArgumentErrorKind::UnknownParameter(parameter) => Self::UnknownParameter { parameter },
            ArgumentErrorKind::Repeated { parameter } => Self::Repeated {
                parameter: parameter.into(),
            },
            ArgumentErrorKind::WrongKind {
                parameter,
                expected,
                found,
            } => Self::WrongKind {
                parameter: parameter.into(),
                expected: expected.into(),
                found: found.into(),
            },
            ArgumentErrorKind::UnknownChoice { parameter, word } => Self::UnknownChoice {
                parameter: parameter.into(),
                word,
            },
        }
    }
}
