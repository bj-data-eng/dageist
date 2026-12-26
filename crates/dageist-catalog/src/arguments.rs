//! Structural validation shared by document arguments and built arguments.

use dageist_engine_contract::BuildError;

use crate::{Entry, Held, Kind, KindName, LaterForm, ListItems, Parameter, Shape, ValueType};

/// The parts of an argument the parameter metadata can inspect.
#[derive(Debug)]
pub enum ArgumentView<'a, A> {
    Expression,
    Columns,
    Field,
    Integer,
    Float,
    String,
    Boolean,
    Choice(&'a str),
    Dtype,
    Duration,
    Pattern,
    TimeZone,
    Table,
    Path,
    /// Python's `None`, given to a parameter that takes it as a value of its own.
    PythonNone,
    Pairs(&'a [(A, A)]),
    Many(&'a [A]),
}

impl<A> ArgumentView<'_, A> {
    /// Names the kind in an argument diagnostic.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Expression => KindName::Expression,
            Self::Columns => KindName::ColumnNames,
            Self::Field => KindName::FieldName,
            Self::Integer => KindName::Integer,
            Self::Float => KindName::Float,
            Self::String => KindName::String,
            Self::Boolean => KindName::Boolean,
            Self::Choice(_) => KindName::Choice,
            Self::Dtype => KindName::Dtype,
            Self::Duration => KindName::DurationString,
            Self::Pattern => KindName::RegularExpression,
            Self::TimeZone => KindName::TimeZone,
            Self::Table => KindName::Table,
            Self::Path => KindName::Path,
            Self::PythonNone => KindName::PythonNone,
            Self::Pairs(_) => KindName::Dict,
            Self::Many(_) => KindName::List,
        }
        .name()
    }
}

/// An authored or built argument, inspected without copying its leaves.
pub trait ArgumentValue: Sized {
    /// Borrows the parts that participate in structural validation.
    fn view(&self) -> ArgumentView<'_, Self>;

    /// Whether the argument is a null, as a list of integers or floats may hold.
    fn is_null(&self) -> bool {
        false
    }
}

const fn expects(kind: Kind) -> &'static str {
    match kind {
        Kind::Expression(_) => KindName::Expression,
        Kind::Column => KindName::ColumnNames,
        Kind::Field => KindName::FieldName,
        Kind::Value(ValueType::Integer) => KindName::Integer,
        Kind::Value(ValueType::Float) => KindName::Float,
        Kind::Value(ValueType::String) => KindName::String,
        // No argument holds a date yet, so no argument fits it.
        Kind::Value(ValueType::Date) => KindName::Date,
        Kind::Value(ValueType::Any) => KindName::Literal,
        Kind::Value(ValueType::AnyOrList) => KindName::LiteralOrList,
        Kind::Boolean => KindName::Boolean,
        Kind::Choice(_) => KindName::Choice,
        Kind::Dtype => KindName::Dtype,
        Kind::Duration => KindName::DurationString,
        Kind::Pattern => KindName::RegularExpression,
        Kind::TimeZone => KindName::TimeZone,
        Kind::Table => KindName::Table,
        Kind::Path => KindName::Path,
        Kind::Pairs(..) => KindName::Dict,
        Kind::ColumnDtypes => KindName::ColumnDtypes,
        // `check_kind` refuses each argument of a held parameter before it names a kind.
        Kind::Held(_) => return "no argument",
    }
    .name()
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
    /// An argument for a parameter that stays at its default.
    Held {
        parameter: &'static str,
        held: Held,
    },
}

/// The reason a given argument does not fit, with the path inside it.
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

    /// The structural reason without its nested path.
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
            | ArgumentErrorKind::UnknownChoice { parameter, .. }
            | ArgumentErrorKind::Held { parameter, .. } => parameter,
        }
    }

    /// The nested path from the parameter to the refused argument part.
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
    DocumentLocation,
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
        (Kind::Held(held), _) => Err(ArgumentError::new(ArgumentErrorKind::Held {
            parameter,
            held,
        })),
        (Kind::Expression(_), V::Expression)
        | (Kind::Column, V::Columns)
        | (Kind::Value(ValueType::Integer), V::Integer)
        | (Kind::Value(ValueType::Float), V::Float)
        | (Kind::Value(ValueType::String), V::String)
        | (
            Kind::Value(ValueType::Any | ValueType::AnyOrList),
            V::Integer | V::Float | V::String | V::Boolean,
        )
        | (Kind::Boolean, V::Boolean)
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
        (Shape::One, ArgumentView::PythonNone) if parameter.takes_none() => Ok(()),
        (_, ArgumentView::Many(_)) if parameter.later_form() == Some(LaterForm::ListOfDtypes) => {
            Err(not_yet_offered(parameter, LaterForm::ListOfDtypes))
        }
        (_, ArgumentView::Pairs(_)) if parameter.later_form() == Some(LaterForm::DictOfStrings) => {
            Err(not_yet_offered(parameter, LaterForm::DictOfStrings))
        }
        (_, ArgumentView::String | ArgumentView::Pairs(_))
            if parameter.later_form() == Some(LaterForm::StatisticsByName) =>
        {
            Err(not_yet_offered(parameter, LaterForm::StatisticsByName))
        }
        (Shape::Many | Shape::PerItem(_), ArgumentView::Many(items)) => {
            for (at, item) in items.iter().enumerate() {
                check_kind(name, kind, item.view(), purpose)
                    .map_err(|error| error.under(ArgumentPart::Item(at)))?;
            }
            Ok(())
        }
        (Shape::Many, other) if purpose == CheckPurpose::Admission => {
            Err(ArgumentError::wrong(name, KindName::List.name(), &other))
        }
        // A list literal of integers, or of integers, floats and nulls, where the parameter is an
        // expression that takes one.
        (Shape::One, ArgumentView::Many(items)) if let Some(held) = parameter.list_items() => {
            for (at, item) in items.iter().enumerate() {
                let checked = match held {
                    ListItems::Integers => {
                        check_kind(name, Kind::Value(ValueType::Integer), item.view(), purpose)
                    }
                    ListItems::Numeric => match item.view() {
                        ArgumentView::Integer | ArgumentView::Float => Ok(()),
                        _ if item.is_null() => Ok(()),
                        other => Err(ArgumentError::wrong(
                            name,
                            KindName::IntegerOrFloat.name(),
                            &other,
                        )),
                    },
                };
                checked.map_err(|error| error.under(ArgumentPart::Item(at)))?;
            }
            Ok(())
        }
        // A list literal holds values one level deep, never another list.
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

/// The refusal of an argument of `form`, which Python takes for `parameter` and the catalogue
/// does not offer yet.
fn not_yet_offered(parameter: &Parameter, form: LaterForm) -> ArgumentError {
    ArgumentError::new(ArgumentErrorKind::WrongKind {
        parameter: parameter.name(),
        expected: match parameter.shape() {
            Shape::Many => KindName::ListOfStrings.name(),
            Shape::One | Shape::PerItem(_) => expects(parameter.kind()),
        },
        found: form.refused_as(),
    })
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
/// Returns the first structural fault and its document argument path.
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
            check(parameter, argument, CheckPurpose::DocumentLocation).err()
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
            ArgumentErrorKind::Held { parameter, held } => Self::Held {
                parameter: parameter.into(),
                reason: held.reason().into(),
            },
        }
    }
}
