//! The filled-in arguments an entry is built from, and why building fails.

use std::collections::BTreeMap;

use polars::prelude::{DataType, Expr, LazyFrame, TimeZone};

use crate::questions::check_pattern;

use dageist_catalog::{ArgumentValue, ArgumentView, Entry, KindName, validate_argument};
use dageist_engine_contract::BuildError;

#[cfg(test)]
use dageist_catalog::Parameter;

use super::timezone::check_time_zone;

/// What the string of a pattern stands for: a regular expression, or, where a Boolean such as
/// `literal` says so, a literal string that matches itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternMeans {
    /// A regular expression, which must be one Polars can compile.
    RegularExpression,
    /// A literal string, which is never refused.
    Literal,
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
    /// An integer literal.
    Integer(i64),
    /// A float literal.
    Float(f64),
    /// A string literal.
    String(String),
    /// `true`, `false`, or unset, which leaves the choice to Polars.
    Boolean(Option<bool>),
    /// One word of a closed set.
    Choice(String),
    /// A Polars dtype.
    Dtype(DataType),
    /// A Polars duration string.
    Duration(String),
    /// A regular expression, as written: whether it is one is asked when the entry is built.
    Pattern(String),
    /// A time zone as written, or `None`: whether it is one is asked when the entry is built.
    TimeZone(Option<String>),
    /// A frame from the graph.
    Table(LazyFrame),
    /// A file, folder or cloud location.
    Path(String),
    /// Key and value entries.
    Pairs(Vec<(Argument, Argument)>),
    /// An ordered list.
    Many(Vec<Argument>),
    /// Python's `None`, of a parameter that takes it as a value of its own.
    PythonNone,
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
            Self::Boolean(_) => ArgumentView::Boolean,
            Self::Choice(word) => ArgumentView::Choice(word),
            Self::Dtype(_) => ArgumentView::Dtype,
            Self::Duration(_) => ArgumentView::Duration,
            Self::Pattern(_) => ArgumentView::Pattern,
            Self::TimeZone(_) => ArgumentView::TimeZone,
            Self::Table(_) => ArgumentView::Table,
            Self::Path(_) => ArgumentView::Path,
            Self::Pairs(pairs) => ArgumentView::Pairs(pairs),
            Self::Many(items) => ArgumentView::Many(items),
            Self::PythonNone => ArgumentView::PythonNone,
        }
    }

    fn is_null(&self) -> bool {
        matches!(self, Self::Boolean(None))
    }
}

/// The filled-in arguments of one use of an entry, by Python parameter name.
/// A parameter left out takes its default.
#[derive(Clone, Default)]
pub struct Arguments {
    given: BTreeMap<&'static str, Argument>,
    /// The Python scalar each expression of a parameter is, where the document wrote it as a
    /// numeric or a Boolean literal without an explicit dtype: Python reads it as that scalar,
    /// where a literal given a dtype is an expression, which a built expression cannot tell.
    scalars_without_dtype: BTreeMap<String, Vec<Option<dageist_catalog::fill::Scalar>>>,
    #[cfg(test)]
    declared: Option<(super::EntryId, &'static [Parameter])>,
}

impl Arguments {
    #[cfg(test)]
    pub(super) fn audit_lookups(mut self, entry: &Entry) -> Self {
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

    /// These arguments, told that each expression of `parameter`, in order, was written as the
    /// Python scalar given for it, where it was a numeric or a Boolean literal without an explicit
    /// dtype.
    #[must_use]
    pub fn with_scalars_without_dtype(
        mut self,
        parameter: &str,
        scalars: impl IntoIterator<Item = Option<dageist_catalog::fill::Scalar>>,
    ) -> Self {
        self.scalars_without_dtype
            .insert(parameter.to_owned(), scalars.into_iter().collect());
        self
    }

    /// These arguments, told what Python reads each expression of `call` as, where the document
    /// wrote it as a numeric or a Boolean literal without an explicit dtype, which a built
    /// expression cannot say.
    #[must_use]
    pub fn reading_scalars_without_dtype_of(
        mut self,
        call: &dageist_engine_contract::Call,
    ) -> Self {
        use dageist_engine_contract::Value;
        for argument in call.arguments() {
            let scalars: Vec<Option<dageist_catalog::fill::Scalar>> = match argument.value() {
                Value::Expression(expression) => {
                    vec![dageist_catalog::fill::scalar_without_dtype(expression)]
                }
                Value::List(items) => items
                    .iter()
                    .map(|item| match item {
                        Value::Expression(expression) => {
                            dageist_catalog::fill::scalar_without_dtype(expression)
                        }
                        _ => None,
                    })
                    .collect(),
                _ => continue,
            };
            if scalars.iter().any(Option::is_some) {
                self = self.with_scalars_without_dtype(argument.parameter(), scalars);
            }
        }
        self
    }

    /// The Python scalar that the one expression of `parameter` was written as, where it was a
    /// numeric or a Boolean literal without an explicit dtype.
    #[must_use]
    pub fn scalar_without_dtype(&self, parameter: &str) -> Option<dageist_catalog::fill::Scalar> {
        self.scalars_without_dtype_in(parameter)
            .first()
            .copied()
            .flatten()
    }

    /// The Python scalar each expression of `parameter` was written as, in order.
    #[must_use]
    pub fn scalars_without_dtype_in(
        &self,
        parameter: &str,
    ) -> &[Option<dageist_catalog::fill::Scalar>] {
        self.scalars_without_dtype
            .get(parameter)
            .map_or(&[], Vec::as_slice)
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
            parameter: parameter.into(),
            expected: expected.into(),
            found: found.view().kind_name().into(),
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
            Some(other) => Err(Self::wrong(parameter, KindName::Expression.name(), other)),
        }
    }

    /// The expression given for `parameter`.
    ///
    /// # Errors
    ///
    /// When no argument was given, or another kind of argument was.
    pub fn required_expression(&self, parameter: &'static str) -> Result<Expr, BuildError> {
        self.expression(parameter)?.ok_or(BuildError::Missing {
            parameter: parameter.into(),
        })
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
                    other => Err(Self::wrong(parameter, KindName::Expression.name(), other)),
                })
                .collect(),
            Some(other) => Err(Self::wrong(parameter, KindName::Expression.name(), other)),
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
                        other => {
                            return Err(Self::wrong(
                                parameter,
                                KindName::ColumnNames.name(),
                                other,
                            ));
                        }
                    }
                }
                Ok(names)
            }
            Some(other) => Err(Self::wrong(parameter, KindName::ColumnNames.name(), other)),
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
                    other => Err(Self::wrong(parameter, KindName::FieldName.name(), other)),
                })
                .collect(),
            Some(other) => Err(Self::wrong(parameter, KindName::FieldName.name(), other)),
        }
    }

    /// The strings given for `parameter`, a list of them in order, or `None` if it was not given.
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
                    Argument::String(string) => Ok(string.clone()),
                    other => Err(Self::wrong(parameter, KindName::String.name(), other)),
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Some),
            Some(other) => Err(Self::wrong(
                parameter,
                KindName::ListOfStrings.name(),
                other,
            )),
        }
    }

    /// The Boolean given for `parameter`, or `default` when it was not given.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn boolean(&self, parameter: &'static str, default: bool) -> Result<bool, BuildError> {
        match self.get(parameter) {
            None | Some(Argument::Boolean(None)) => Ok(default),
            Some(Argument::Boolean(Some(value))) => Ok(*value),
            Some(other) => Err(Self::wrong(parameter, KindName::Boolean.name(), other)),
        }
    }

    /// The string given for `parameter`, if any.
    ///
    /// # Errors
    ///
    /// When another kind of argument was given.
    pub fn string(&self, parameter: &'static str) -> Result<Option<String>, BuildError> {
        match self.get(parameter) {
            None => Ok(None),
            Some(Argument::String(string)) => Ok(Some(string.clone())),
            Some(other) => Err(Self::wrong(parameter, KindName::String.name(), other)),
        }
    }

    /// The duration given for `parameter`.
    ///
    /// # Errors
    ///
    /// When no argument was given, or another kind of argument was.
    pub fn duration(&self, parameter: &'static str) -> Result<String, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing {
                parameter: parameter.into(),
            }),
            Some(Argument::Duration(duration)) => Ok(duration.clone()),
            Some(other) => Err(Self::wrong(
                parameter,
                KindName::DurationString.name(),
                other,
            )),
        }
    }

    /// The pattern given for the required `parameter`, as it was written. Where it `means` a
    /// literal string the string is no regular expression and is given as it is; otherwise Polars
    /// is asked whether it is one, which is the reason it is refused with where it is not.
    ///
    /// # Errors
    ///
    /// When no argument was given, another kind of argument was, or the string is a pattern
    /// that Polars cannot compile.
    pub fn pattern(
        &self,
        parameter: &'static str,
        means: PatternMeans,
    ) -> Result<String, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing {
                parameter: parameter.into(),
            }),
            Some(Argument::Pattern(pattern)) => {
                if means == PatternMeans::RegularExpression {
                    check_pattern(pattern).map_err(|error| BuildError::NotAPattern {
                        parameter: parameter.into(),
                        error,
                    })?;
                }
                Ok(pattern.clone())
            }
            Some(other) => Err(Self::wrong(
                parameter,
                KindName::RegularExpression.name(),
                other,
            )),
        }
    }

    /// The time zone given for the required `parameter`, as Polars parses it: the zone, or `None`
    /// for a parameter that takes `None` and was given `None`.
    ///
    /// # Errors
    ///
    /// When no argument was given, another kind of argument was, the string is no time zone, or
    /// `None` was given to a parameter that needs a zone.
    pub fn time_zone(
        &self,
        parameter: &'static str,
        takes_none: bool,
    ) -> Result<Option<TimeZone>, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing {
                parameter: parameter.into(),
            }),
            Some(Argument::TimeZone(Some(time_zone))) => {
                check_time_zone(time_zone).map_err(|error| BuildError::NotATimeZone {
                    parameter: parameter.into(),
                    error,
                })
            }
            Some(Argument::TimeZone(None)) if takes_none => Ok(None),
            Some(Argument::TimeZone(None)) => Err(BuildError::OutOfRange {
                parameter: parameter.into(),
                expected: format!("{}, not `None`", KindName::TimeZone).into(),
            }),
            Some(other) => Err(Self::wrong(parameter, KindName::TimeZone.name(), other)),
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
                    parameter: parameter.into(),
                    word: word.clone(),
                }),
            Some(other) => Err(Self::wrong(parameter, KindName::Choice.name(), other)),
        }
    }

    /// The table given for `parameter`.
    ///
    /// # Errors
    ///
    /// When no argument was given, or another kind of argument was.
    pub fn table(&self, parameter: &'static str) -> Result<LazyFrame, BuildError> {
        match self.get(parameter) {
            None => Err(BuildError::Missing {
                parameter: parameter.into(),
            }),
            Some(Argument::Table(frame)) => Ok(frame.clone()),
            Some(other) => Err(Self::wrong(parameter, KindName::Table.name(), other)),
        }
    }

    /// The tables given for `parameter`, a list of them, in the order they are written.
    ///
    /// # Errors
    ///
    /// When no argument was given, another kind of argument was, or an item is no table.
    pub fn tables(&self, parameter: &'static str) -> Result<Vec<LazyFrame>, BuildError> {
        let wrong = |other| Self::wrong(parameter, KindName::Table.name(), other);
        match self.get(parameter) {
            None => Err(BuildError::Missing {
                parameter: parameter.into(),
            }),
            Some(Argument::Many(items)) => items
                .iter()
                .map(|item| match item {
                    Argument::Table(frame) => Ok(frame.clone()),
                    other => Err(wrong(other)),
                })
                .collect(),
            Some(other) => Err(wrong(other)),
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
            Some(other) => Err(Self::wrong(parameter, KindName::Dict.name(), other)),
        }
    }
}

// ---------------------------------------------------------------------------
// Checking arguments against an entry

#[cfg(test)]
mod tests {
    use super::{Argument, Arguments};

    #[test]
    fn native_arguments_keep_nonfinite_floats_as_native() {
        let lit = dageist_catalog::entry("polars.lit").expect("an entry");
        let arguments = Arguments::for_entry(lit, [("value", Argument::Float(f64::NAN))])
            .expect("native float");
        assert!(matches!(arguments.get("value"), Some(Argument::Float(value)) if value.is_nan()));
    }
}
