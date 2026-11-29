//! The filled-in arguments an entry is built from, and why building fails.

use std::collections::BTreeMap;

use polars::prelude::{DataType, Expr, LazyFrame, PolarsError, TimeZone};

use crate::EngineError;
use crate::questions::{PatternError, check_pattern};

use super::{
    DurationError, Entry, Kind, Parameter, Shape, TimeZoneError, ValueType, check_time_zone,
};

/// What the text of a pattern stands for: a regular expression, or, where a flag such as `literal`
/// says so, plain text that matches itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternMeans {
    /// A regular expression, which must be one Polars can compile.
    RegularExpression,
    /// Plain text, which is never refused.
    PlainText,
}

/// One filled-in argument, ready for Polars. Its variant follows the
/// parameter's kind; a parameter of shape many or per item holds `Many`.
#[derive(Clone)]
pub enum Argument {
    /// A built expression.
    Expression(Expr),
    /// Names of input columns.
    Columns(Vec<String>),
    /// The name of a field of a struct.
    Field(String),
    /// A whole number typed in.
    Integer(i64),
    /// A floating-point number typed in.
    Float(f64),
    /// Text typed in.
    String(String),
    /// True, false, or unset, which leaves the choice to Polars.
    Flag(Option<bool>),
    /// One word of a closed set.
    Choice(String),
    /// A Polars dtype.
    Dtype(DataType),
    /// A Polars duration string.
    Duration(String),
    /// A regular expression, as typed: whether it is one is asked when the entry is built.
    Pattern(String),
    /// A time zone as typed, or none: whether it is one is asked when the entry is built.
    TimeZone(Option<String>),
    /// A frame from the graph.
    Table(LazyFrame),
    /// A file, folder or cloud location.
    Path(String),
    /// Key and value entries.
    Pairs(Vec<(Argument, Argument)>),
    /// An ordered list.
    Many(Vec<Argument>),
}

/// The parts of an argument the parameter metadata can inspect.
pub(crate) enum ArgumentView<'a, A> {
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
    const fn kind_name(&self) -> &'static str {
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
pub(crate) trait ArgumentValue: Sized {
    fn view(&self) -> ArgumentView<'_, Self>;
}

impl ArgumentValue for Argument {
    fn view(&self) -> ArgumentView<'_, Self> {
        match self {
            Self::Expression(_) => ArgumentView::Expression,
            Self::Columns(_) => ArgumentView::Columns,
            Self::Field(_) => ArgumentView::Field,
            Self::Integer(_) => ArgumentView::Integer,
            Self::Float(_) => ArgumentView::Float,
            Self::String(_) => ArgumentView::String,
            Self::Flag(_) => ArgumentView::Flag,
            Self::Choice(word) => ArgumentView::Choice(word),
            Self::Dtype(_) => ArgumentView::Dtype,
            Self::Duration(_) => ArgumentView::Duration,
            Self::Pattern(_) => ArgumentView::Pattern,
            Self::TimeZone(_) => ArgumentView::TimeZone,
            Self::Table(_) => ArgumentView::Table,
            Self::Path(_) => ArgumentView::Path,
            Self::Pairs(pairs) => ArgumentView::Pairs(pairs),
            Self::Many(items) => ArgumentView::Many(items),
        }
    }
}

/// Why an entry could not be built.
#[derive(Debug)]
pub enum BuildError {
    /// A required argument was not given.
    Missing {
        /// The parameter's name.
        parameter: &'static str,
    },
    /// An argument of another kind was given.
    WrongKind {
        /// The parameter's name.
        parameter: &'static str,
        /// What the parameter takes.
        expected: &'static str,
        /// What it was given.
        found: &'static str,
    },
    /// A choice that is not one of the parameter's words.
    UnknownChoice {
        /// The parameter's name.
        parameter: &'static str,
        /// The word given.
        word: String,
    },
    /// An argument for a name the entry has no parameter of.
    UnknownParameter {
        /// The name given.
        parameter: String,
    },
    /// Two arguments for the same parameter.
    Repeated {
        /// The parameter's name.
        parameter: &'static str,
    },
    /// A whole number outside the range its parameter takes, as Python's binding refuses it.
    OutOfRange {
        /// The parameter's name.
        parameter: &'static str,
        /// What the parameter takes.
        expected: &'static str,
    },
    /// A link of a condition that cannot follow the state of the condition it
    /// was given, such as a `then` after a `then`.
    OutOfOrder {
        /// The state the link needs, such as `then`.
        expected: &'static str,
        /// The state it was given.
        found: &'static str,
    },
    /// A pattern that Polars cannot compile as a regular expression.
    NotAPattern {
        /// The parameter's name.
        parameter: &'static str,
        /// What Polars said of it.
        error: PatternError,
    },
    /// A time zone that Polars does not read.
    NotATimeZone {
        /// The parameter's name.
        parameter: &'static str,
        /// What Polars said of it.
        error: TimeZoneError,
    },
    /// A duration string that Polars does not read, or cannot hold.
    NotADuration {
        /// The parameter's name.
        parameter: &'static str,
        /// What Polars said of it.
        error: DurationError,
    },
    /// Polars refused the arguments.
    Polars(EngineError),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing { parameter } => write!(formatter, "{parameter} must be given"),
            Self::WrongKind {
                parameter,
                expected,
                found,
            } => write!(formatter, "{parameter} takes {expected}, not {found}"),
            Self::UnknownChoice { parameter, word } => {
                write!(formatter, "{parameter} has no choice {word:?}")
            }
            Self::UnknownParameter { parameter } => {
                write!(formatter, "there is no parameter {parameter}")
            }
            Self::Repeated { parameter } => {
                write!(formatter, "{parameter} was given more than once")
            }
            Self::OutOfRange {
                parameter,
                expected,
            } => write!(formatter, "{parameter} takes {expected}"),
            Self::OutOfOrder { expected, found } => {
                write!(
                    formatter,
                    "this needs a {expected} before it, not a {found}"
                )
            }
            Self::NotAPattern { parameter, error } => {
                write!(
                    formatter,
                    "{parameter} is not a valid regular expression: {error}"
                )
            }
            Self::NotATimeZone { parameter, error } => {
                write!(formatter, "{parameter} is not a time zone: {error}")
            }
            Self::NotADuration { parameter, error } => {
                write!(formatter, "{parameter} is not a duration: {error}")
            }
            Self::Polars(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotAPattern { error, .. } => Some(error),
            Self::NotADuration { error, .. } => Some(error),
            Self::NotATimeZone { error, .. } => Some(error),
            Self::Polars(error) => Some(error),
            _ => None,
        }
    }
}

impl From<PolarsError> for BuildError {
    fn from(error: PolarsError) -> Self {
        Self::Polars(EngineError::backend(error))
    }
}

/// The filled-in arguments of one use of an entry, by Python parameter name.
/// A parameter left out takes its default.
#[derive(Clone, Default)]
pub struct Arguments {
    given: BTreeMap<&'static str, Argument>,
    #[cfg(test)]
    declared: Option<(super::EntryId, &'static [Parameter])>,
}

impl Arguments {
    #[cfg(test)]
    pub(crate) fn audit_lookups(mut self, entry: &Entry) -> Self {
        self.declared = Some((entry.id(), entry.parameters()));
        self
    }

    /// No arguments: every parameter takes its default.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The arguments for one use of `entry`, by the name of each given parameter.
    ///
    /// A parameter of shape many takes a list. One of shape per item takes
    /// one argument or a list. A choice must be one of the parameter's words.
    /// The builder checks for missing arguments and what depends on the table.
    ///
    /// # Errors
    ///
    /// When a name is unknown, a parameter is given twice, or an argument
    /// does not fit its parameter.
    pub fn for_entry<'a>(
        entry: &Entry,
        given: impl IntoIterator<Item = (&'a str, Argument)>,
    ) -> Result<Self, BuildError> {
        let mut arguments = Self::new();
        for (name, argument) in given {
            let parameter = validate_argument(entry, name, &argument, |name| {
                arguments.given.contains_key(name)
            })?;
            arguments.given.insert(parameter, argument);
        }
        Ok(arguments)
    }

    /// These arguments with `parameter` set to `argument`, unchecked. The
    /// tests of the build functions use it to hand them what
    /// [`Self::for_entry`] would refuse.
    #[cfg(test)]
    #[must_use]
    pub(super) fn with(mut self, parameter: &'static str, argument: Argument) -> Self {
        self.given.insert(parameter, argument);
        self
    }

    /// The argument given for `parameter`, if any.
    #[must_use]
    pub fn get(&self, parameter: &str) -> Option<&Argument> {
        #[cfg(test)]
        if let Some((id, declared)) = self.declared {
            assert!(
                declared.iter().any(|spec| spec.name() == parameter),
                "undeclared builder parameter {parameter:?} for {id:?}"
            );
        }
        self.given.get(parameter)
    }

    /// The error for an argument of another kind than the parameter takes.
    pub(super) fn wrong(
        parameter: &'static str,
        expected: &'static str,
        found: &Argument,
    ) -> BuildError {
        BuildError::WrongKind {
            parameter,
            expected,
            found: found.view().kind_name(),
        }
    }

    /// The expression given for `parameter`, if one was given.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn expression(&self, parameter: &'static str) -> Result<Option<Expr>, BuildError> {
        match self.get(parameter) {
            None => Ok(None),
            Some(Argument::Expression(expr)) => Ok(Some(expr.clone())),
            Some(other) => Err(Self::wrong(parameter, "an expression", other)),
        }
    }

    /// The expression given for `parameter`.
    ///
    /// # Errors
    ///
    /// When none was given, or another kind of argument was.
    pub fn required_expression(&self, parameter: &'static str) -> Result<Expr, BuildError> {
        self.expression(parameter)?
            .ok_or(BuildError::Missing { parameter })
    }

    /// The expressions given for `parameter`: a list, or one expression.
    ///
    /// # Errors
    ///
    /// When anything but expressions was given.
    pub fn expressions(&self, parameter: &'static str) -> Result<Vec<Expr>, BuildError> {
        match self.get(parameter) {
            None => Ok(Vec::new()),
            Some(Argument::Expression(expr)) => Ok(vec![expr.clone()]),
            Some(Argument::Many(items)) => items
                .iter()
                .map(|item| match item {
                    Argument::Expression(expr) => Ok(expr.clone()),
                    other => Err(Self::wrong(parameter, "expressions", other)),
                })
                .collect(),
            Some(other) => Err(Self::wrong(parameter, "expressions", other)),
        }
    }

    /// The column names given for `parameter`: one list of names, or a list
    /// of them, as a parameter of shape many holds, joined in order.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn columns(&self, parameter: &'static str) -> Result<Vec<String>, BuildError> {
        match self.get(parameter) {
            None => Ok(Vec::new()),
            Some(Argument::Columns(names)) => Ok(names.clone()),
            Some(Argument::Many(items)) => {
                let mut names = Vec::new();
                for item in items {
                    match item {
                        Argument::Columns(more) => names.extend(more.iter().cloned()),
                        other => return Err(Self::wrong(parameter, "column names", other)),
                    }
                }
                Ok(names)
            }
            Some(other) => Err(Self::wrong(parameter, "column names", other)),
        }
    }

    /// The names of the fields given for `parameter`: one name, or a list of them, in order.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn fields(&self, parameter: &'static str) -> Result<Vec<String>, BuildError> {
        match self.get(parameter) {
            None => Ok(Vec::new()),
            Some(Argument::Field(name)) => Ok(vec![name.clone()]),
            Some(Argument::Many(items)) => items
                .iter()
                .map(|item| match item {
                    Argument::Field(name) => Ok(name.clone()),
                    other => Err(Self::wrong(parameter, "field names", other)),
                })
                .collect(),
            Some(other) => Err(Self::wrong(parameter, "a field name", other)),
        }
    }

    /// The texts given for `parameter`, a list of them in order, or none where it was not given.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn strings(&self, parameter: &'static str) -> Result<Option<Vec<String>>, BuildError> {
        match self.get(parameter) {
            None => Ok(None),
            Some(Argument::Many(items)) => items
                .iter()
                .map(|item| match item {
                    Argument::String(text) => Ok(text.clone()),
                    other => Err(Self::wrong(parameter, "text", other)),
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Some),
            Some(other) => Err(Self::wrong(parameter, "a list of text", other)),
        }
    }

    /// The flag given for `parameter`, or `default` when it was not given.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn flag(&self, parameter: &'static str, default: bool) -> Result<bool, BuildError> {
        match self.get(parameter) {
            None | Some(Argument::Flag(None)) => Ok(default),
            Some(Argument::Flag(Some(value))) => Ok(*value),
            Some(other) => Err(Self::wrong(parameter, "a flag", other)),
        }
    }

    /// The text given for `parameter`, if any.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn string(&self, parameter: &'static str) -> Result<Option<String>, BuildError> {
        match self.get(parameter) {
            None => Ok(None),
            Some(Argument::String(text)) => Ok(Some(text.clone())),
            Some(other) => Err(Self::wrong(parameter, "text", other)),
        }
    }

    /// The duration given for `parameter`.
    ///
    /// # Errors
    ///
    /// When none was given, or another kind of argument was.
    pub fn duration(&self, parameter: &'static str) -> Result<String, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing { parameter }),
            Some(Argument::Duration(text)) => Ok(text.clone()),
            Some(other) => Err(Self::wrong(parameter, "a duration", other)),
        }
    }

    /// The pattern given for the required `parameter`, as it was typed. Where it `means` plain text
    /// the text is no regular expression and is given as it is; otherwise Polars is asked whether
    /// it is one, which is the reason it is refused with where it is not.
    ///
    /// # Errors
    ///
    /// When none was given, another kind of argument was, or the text is a pattern that Polars
    /// cannot compile.
    pub fn pattern(
        &self,
        parameter: &'static str,
        means: PatternMeans,
    ) -> Result<String, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing { parameter }),
            Some(Argument::Pattern(text)) => {
                if means == PatternMeans::RegularExpression {
                    check_pattern(text)
                        .map_err(|error| BuildError::NotAPattern { parameter, error })?;
                }
                Ok(text.clone())
            }
            Some(other) => Err(Self::wrong(parameter, "a pattern", other)),
        }
    }

    /// The time zone given for the required `parameter`, as Polars reads it: the zone, or none for a
    /// parameter that takes none and was given none.
    ///
    /// # Errors
    ///
    /// When none was given, another kind of argument was, the text is no time zone, or none was
    /// given to a parameter that needs a zone.
    pub fn time_zone(
        &self,
        parameter: &'static str,
        takes_none: bool,
    ) -> Result<Option<TimeZone>, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing { parameter }),
            Some(Argument::TimeZone(Some(text))) => {
                check_time_zone(text).map_err(|error| BuildError::NotATimeZone { parameter, error })
            }
            Some(Argument::TimeZone(None)) if takes_none => Ok(None),
            Some(Argument::TimeZone(None)) => Err(BuildError::OutOfRange {
                parameter,
                expected: "a time zone, not none",
            }),
            Some(other) => Err(Self::wrong(parameter, "a time zone", other)),
        }
    }

    /// The word given for `parameter`, checked against `words`, or `default`.
    ///
    /// # Errors
    ///
    /// When another kind of argument, or a word not in `words`, was given.
    pub fn choice(
        &self,
        parameter: &'static str,
        words: &[&'static str],
        default: &'static str,
    ) -> Result<&'static str, BuildError> {
        match self.get(parameter) {
            None => Ok(default),
            Some(Argument::Choice(word)) => words
                .iter()
                .copied()
                .find(|known| known == word)
                .ok_or_else(|| BuildError::UnknownChoice {
                    parameter,
                    word: word.clone(),
                }),
            Some(other) => Err(Self::wrong(parameter, "a choice", other)),
        }
    }

    /// The table given for `parameter`.
    ///
    /// # Errors
    ///
    /// When none was given, or another kind of argument was.
    pub fn table(&self, parameter: &'static str) -> Result<LazyFrame, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing { parameter }),
            Some(Argument::Table(frame)) => Ok(frame.clone()),
            Some(other) => Err(Self::wrong(parameter, "a table", other)),
        }
    }

    /// The pairs given for `parameter`.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn pairs(&self, parameter: &'static str) -> Result<Vec<(Argument, Argument)>, BuildError> {
        match self.get(parameter) {
            None => Ok(Vec::new()),
            Some(Argument::Pairs(pairs)) => Ok(pairs.clone()),
            Some(other) => Err(Self::wrong(parameter, "pairs", other)),
        }
    }
}

// ---------------------------------------------------------------------------
// Checking arguments against an entry

/// What an argument for a parameter of `kind` is, as the error names it.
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
        Kind::Flag => "a flag",
        Kind::Choice(_) => "a choice",
        Kind::Dtype => "a dtype",
        Kind::Duration => "a duration",
        Kind::Pattern => "a pattern",
        Kind::TimeZone => "a time zone",
        Kind::Table => "a table",
        Kind::Path => "a path",
        Kind::Pairs(..) => "pairs",
    }
}

/// A part of the way from a parameter to a refused argument.
pub(crate) enum ArgumentPart {
    Item(usize),
    Key(usize),
    Value(usize),
}

enum InvalidArgument {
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
pub(crate) struct ArgumentError {
    reason: InvalidArgument,
    parts: Vec<ArgumentPart>,
}

impl ArgumentError {
    const fn new(reason: InvalidArgument) -> Self {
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
        Self::new(InvalidArgument::WrongKind {
            parameter,
            expected,
            found: found.kind_name(),
        })
    }

    pub(crate) fn parameter(&self) -> &str {
        match &self.reason {
            InvalidArgument::UnknownParameter(name) => name,
            InvalidArgument::Repeated { parameter }
            | InvalidArgument::WrongKind { parameter, .. }
            | InvalidArgument::UnknownChoice { parameter, .. } => parameter,
        }
    }

    pub(crate) fn parts(&self) -> impl Iterator<Item = &ArgumentPart> {
        self.parts.iter().rev()
    }

    fn under(mut self, part: ArgumentPart) -> Self {
        self.parts.push(part);
        self
    }
}

impl From<ArgumentError> for BuildError {
    fn from(error: ArgumentError) -> Self {
        match error.reason {
            InvalidArgument::UnknownParameter(parameter) => Self::UnknownParameter { parameter },
            InvalidArgument::Repeated { parameter } => Self::Repeated { parameter },
            InvalidArgument::WrongKind {
                parameter,
                expected,
                found,
            } => Self::WrongKind {
                parameter,
                expected,
                found,
            },
            InvalidArgument::UnknownChoice { parameter, word } => {
                Self::UnknownChoice { parameter, word }
            }
        }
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
        | (Kind::Value(ValueType::Any), V::Integer | V::Float | V::String | V::Flag)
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
            Err(ArgumentError::new(InvalidArgument::UnknownChoice {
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
        (Shape::One | Shape::PerItem(_) | Shape::Many, one) => check_kind(name, kind, one, purpose),
    }
}

fn validate_argument(
    entry: &Entry,
    name: &str,
    argument: &impl ArgumentValue,
    seen: impl FnOnce(&'static str) -> bool,
) -> Result<&'static str, ArgumentError> {
    let parameter = entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .ok_or_else(|| ArgumentError::new(InvalidArgument::UnknownParameter(name.to_owned())))?;
    check(parameter, argument, CheckPurpose::Admission)?;
    let name = parameter.name();
    if seen(name) {
        return Err(ArgumentError::new(InvalidArgument::Repeated {
            parameter: name,
        }));
    }
    Ok(name)
}

/// Check authored arguments in order. Omitted parameters keep their defaults,
/// even when a later stage needs a value for them.
pub(crate) fn validate_arguments(
    entry: &Entry,
    given: &[(&str, impl ArgumentValue)],
) -> Result<(), ArgumentError> {
    for (at, (name, argument)) in given.iter().enumerate() {
        validate_argument(entry, name, argument, |name| {
            given[..at].iter().any(|(prior, _)| *prior == name)
        })
        .map_err(|mut error| {
            error.parts = document_parts(entry, given, &error);
            error
        })?;
    }
    Ok(())
}

/// The document locates shape and choice refusals against the first argument
/// for the parameter, including when a later occurrence caused the refusal.
fn document_parts<A: ArgumentValue>(
    entry: &Entry,
    given: &[(&str, A)],
    error: &ArgumentError,
) -> Vec<ArgumentPart> {
    if !matches!(
        error.reason,
        InvalidArgument::WrongKind { .. } | InvalidArgument::UnknownChoice { .. }
    ) {
        return Vec::new();
    }
    let name = error.parameter();
    let parameter = entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name);
    let first = given.iter().find(|(given_name, _)| *given_name == name);
    parameter
        .zip(first)
        .and_then(|(parameter, (_, argument))| {
            check(parameter, argument, CheckPurpose::DocumentPlace).err()
        })
        .map_or_else(Vec::new, |error| error.parts)
}
