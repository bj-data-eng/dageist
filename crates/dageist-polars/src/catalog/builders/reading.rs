//! Reading the arguments of a call the way Python reads them: the Booleans, the integers
//! and floats, the names and the lists that the builders take.

use super::super::{Argument, Arguments, BuildError, PatternMeans, backend_error};
use dageist_catalog::choices::TRANSFER_ENCODING;
use dageist_catalog::{Entry, Kind, KindName, Writes};
use polars::prelude::{DataType, Expr, PolarsError, col, lit};

/// Polars refused the arguments the way Python refuses them, with a message.
pub(super) fn refused(message: &'static str) -> BuildError {
    backend_error(PolarsError::InvalidOperation(message.into()))
}

/// The Boolean given for `parameter`, or `None` when it is unset.
pub(super) fn optional_boolean(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<bool>, BuildError> {
    match arguments.get(parameter) {
        None | Some(Argument::Boolean(None)) => Ok(None),
        Some(Argument::Boolean(Some(value))) => Ok(Some(*value)),
        Some(other) => Err(Arguments::wrong(parameter, KindName::Boolean.name(), other)),
    }
}

/// The seed a method is given, as Python passes it on: a `u64`, or `None` where it is not given.
pub(in crate::catalog) fn optional_seed(arguments: &Arguments) -> Result<Option<u64>, BuildError> {
    match arguments.get("seed") {
        None | Some(Argument::Boolean(None)) => Ok(None),
        Some(Argument::Integer(value)) => Ok(Some(u64::try_from(*value).map_err(|_| {
            BuildError::OutOfRange {
                parameter: "seed".into(),
                expected: format!("{} `n >= 0`", KindName::Integer).into(),
            }
        })?)),
        Some(other) => Err(Arguments::wrong("seed", KindName::Integer.name(), other)),
    }
}

/// What Python's `sample` and the sample of a list are given: the size, with replacement or not,
/// whether the values are shuffled and a seed.
pub(in crate::catalog) struct Sampling {
    pub size: Size,
    pub with_replacement: bool,
    pub shuffle: Option<bool>,
    pub seed: Option<u64>,
}

/// The size of a sample: a count, or a fraction.
pub(in crate::catalog) enum Size {
    Count(Expr),
    Float(Expr),
}

/// As Python's `sample` takes its arguments: `n` or a `fraction`, and not both, in Python's words,
/// before it reads the Booleans and the seed; a call given neither takes one value.
pub(in crate::catalog) fn sampling(arguments: &Arguments) -> Result<Sampling, BuildError> {
    let n = arguments.expression("n")?;
    let fraction = arguments.expression("fraction")?;
    if arguments.get("n").is_some() && arguments.get("fraction").is_some() {
        return Err(refused("cannot specify both `n` and `fraction`"));
    }
    let with_replacement = arguments.boolean("with_replacement", false)?;
    let shuffle = optional_boolean(arguments, "shuffle")?;
    let seed = optional_seed(arguments)?;
    let size = match fraction {
        Some(fraction) => Size::Float(fraction),
        None => Size::Count(n.unwrap_or_else(|| lit(1))),
    };
    Ok(Sampling {
        size,
        with_replacement,
        shuffle,
        seed,
    })
}

/// The Boolean given for `parameter`: `default` where the call is not given it, and `None` where
/// it is given as `None`, which Python's parameters of the type `bool | None` keep apart.
pub(super) fn boolean_or_none(
    arguments: &Arguments,
    parameter: &'static str,
    default: bool,
) -> Result<Option<bool>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(Some(default)),
        Some(Argument::Boolean(value)) => Ok(*value),
        Some(other) => Err(Arguments::wrong(parameter, KindName::Boolean.name(), other)),
    }
}

/// The Booleans of a parameter of shape per item: one for each of `count` items. One Boolean
/// applies to every item, as Python's `extend_bool` does, and a list is as long as the items
/// and holds no Boolean that is unset, which Python's binding refuses.
pub(super) fn per_item_booleans(
    arguments: &Arguments,
    parameter: &'static str,
    count: usize,
    default: bool,
) -> Result<Vec<bool>, BuildError> {
    let one = |argument: &Argument| match argument {
        Argument::Boolean(value) => Ok(value.unwrap_or(default)),
        other => Err(Arguments::wrong(parameter, KindName::Boolean.name(), other)),
    };
    let listed = |argument: &Argument| match argument {
        Argument::Boolean(None) => Err(BuildError::WrongKind {
            parameter: parameter.into(),
            expected: format!("{}, `True` or `False`", KindName::Boolean).into(),
            found: "`None`".into(),
        }),
        other => one(other),
    };
    match arguments.get(parameter) {
        None => Ok(vec![default; count]),
        Some(Argument::Many(items)) if items.len() == count => items.iter().map(listed).collect(),
        Some(Argument::Many(_)) => Err(BuildError::WrongKind {
            parameter: parameter.into(),
            expected: format!(
                "{}, or {}, one for each sort key",
                KindName::Boolean,
                KindName::ListOfBooleans
            )
            .into(),
            found: format!("{} of another length", KindName::List).into(),
        }),
        Some(single) => Ok(vec![one(single)?; count]),
    }
}

/// The integer given for `parameter` as a `u32`, as Python's binding takes it, or
/// `default` when it was not given.
pub(super) fn unsigned(
    arguments: &Arguments,
    parameter: &'static str,
    default: u32,
) -> Result<u32, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Integer(value)) => {
            u32::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: parameter.into(),
                expected: format!("{} `0 <= n <= 2^32 - 1`", KindName::Integer).into(),
            })
        }
        Some(other) => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
    }
}

/// A refusal of an argument of a reader or a writer, as Python refuses it.
pub(super) fn wrapper_refused(message: String) -> BuildError {
    backend_error(PolarsError::InvalidOperation(message.into()))
}

/// The Boolean of a parameter of which Python refuses `None`, such as one that its binding takes
/// as a `bool`, or `default` where the call does not give it.
pub(super) fn binding_boolean(
    arguments: &Arguments,
    parameter: &'static str,
    default: bool,
) -> Result<bool, BuildError> {
    boolean_or_none(arguments, parameter, default)?.ok_or_else(|| BuildError::WrongKind {
        parameter: parameter.into(),
        expected: format!("{}, `True` or `False`", KindName::Boolean).into(),
        found: "`None`".into(),
    })
}

/// The count of rows, of lines or of bytes given for `parameter`, which Python takes as an
/// unsigned integer, where it is given.
pub(super) fn count(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<usize>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(None),
        Some(Argument::Integer(count)) => {
            usize::try_from(*count)
                .map(Some)
                .map_err(|_| BuildError::OutOfRange {
                    parameter: parameter.into(),
                    expected: format!("{} `0 <= n <= 2^64 - 1`", KindName::Integer).into(),
                })
        }
        Some(other) => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
    }
}

/// The integer given for `parameter` as a `u32`, as Python's binding takes it, or `None` when
/// it was not given.
pub(super) fn optional_unsigned(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<u32>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(None),
        Some(_) => unsigned(arguments, parameter, 0).map(Some),
    }
}

/// The float given for `parameter`, or `default` when it was not given. An integer is the float
/// it equals, as Python's `float` takes it.
pub(super) fn float(
    arguments: &Arguments,
    parameter: &'static str,
    default: f64,
) -> Result<f64, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Float(value)) => Ok(*value),
        #[allow(clippy::cast_precision_loss)]
        Some(Argument::Integer(value)) => Ok(*value as f64),
        Some(other) => Err(Arguments::wrong(
            parameter,
            KindName::IntegerOrFloat.name(),
            other,
        )),
    }
}

/// The dtype given for `parameter`, if one was.
pub(super) fn optional_dtype(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<DataType>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(None),
        Some(Argument::Dtype(dtype)) => Ok(Some(dtype.clone())),
        Some(other) => Err(Arguments::wrong(parameter, KindName::Dtype.name(), other)),
    }
}

/// The encoding that `decode` and `encode` of `str` and `bin` are given, Python's
/// `TransferEncoding`.
#[derive(Debug, Clone, Copy)]
pub(super) enum TransferEncoding {
    Hex,
    Base64,
}

/// The word of `encoding`, which Python's signature requires.
pub(super) fn transfer_encoding(arguments: &Arguments) -> Result<TransferEncoding, BuildError> {
    if arguments.get("encoding").is_none() {
        return Err(BuildError::Missing {
            parameter: "encoding".into(),
        });
    }
    Ok(
        match arguments.choice("encoding", TRANSFER_ENCODING, "hex")? {
            "base64" => TransferEncoding::Base64,
            _ => TransferEncoding::Hex,
        },
    )
}

/// The integer given for the required `parameter` as an `i32`, as Python's binding takes it.
pub(super) fn signed(arguments: &Arguments, parameter: &'static str) -> Result<i32, BuildError> {
    match arguments.get(parameter) {
        None => Err(BuildError::Missing {
            parameter: parameter.into(),
        }),
        Some(Argument::Integer(value)) => {
            i32::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: parameter.into(),
                expected: format!("{} `-2^31 <= n <= 2^31 - 1`", KindName::Integer).into(),
            })
        }
        Some(other) => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
    }
}

/// The integer given for `parameter`, which Python passes on as it is, or `default` when it was
/// not given.
pub(in crate::catalog) fn integer(
    arguments: &Arguments,
    parameter: &'static str,
    default: i64,
) -> Result<i64, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Integer(value)) => Ok(*value),
        Some(other) => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
    }
}

/// The index of a group that Python passes on as an unsigned integer, or `default` when it was
/// not given: a negative integer is refused, as Python's binding refuses it.
pub(in crate::catalog) fn index(
    arguments: &Arguments,
    parameter: &'static str,
    default: usize,
) -> Result<usize, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Integer(value)) => {
            usize::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: parameter.into(),
                expected: format!("{} `n >= 0`", KindName::Integer).into(),
            })
        }
        Some(other) => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
    }
}

/// The pattern `pattern` of a call that takes `literal`, as a literal: a literal string where
/// `literal` is true, and otherwise a regular expression, which Polars is asked is one.
pub(super) fn pattern_with_literal(arguments: &Arguments) -> Result<(Expr, bool), BuildError> {
    let literal = arguments.boolean("literal", false)?;
    let means = if literal {
        PatternMeans::Literal
    } else {
        PatternMeans::RegularExpression
    };
    Ok((lit(arguments.pattern("pattern", means)?), literal))
}

/// The one character given for `parameter`, as Python's binding takes it, or `default` when it
/// was not given: a string of another length is refused.
pub(super) fn one_character(
    arguments: &Arguments,
    parameter: &'static str,
    default: char,
) -> Result<char, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::String(string)) => {
            let mut characters = string.chars();
            match (characters.next(), characters.next()) {
                (Some(character), None) => Ok(character),
                _ => Err(BuildError::OutOfRange {
                    parameter: parameter.into(),
                    expected: format!("{} of length 1", KindName::String).into(),
                }),
            }
        }
        Some(other) => Err(Arguments::wrong(parameter, KindName::String.name(), other)),
    }
}

/// The name in one key or value of a pairs argument of kind column.
pub(in crate::catalog) fn name_of(
    parameter: &'static str,
    argument: &Argument,
) -> Result<String, BuildError> {
    match argument {
        Argument::Columns(names) if names.len() == 1 => Ok(names[0].clone()),
        Argument::Columns(_) => Err(BuildError::WrongKind {
            parameter: parameter.into(),
            expected: KindName::ColumnName.name().into(),
            found: KindName::ColumnNames.name().into(),
        }),
        other => Err(Arguments::wrong(
            parameter,
            KindName::ColumnNames.name(),
            other,
        )),
    }
}

/// The entries of a pairs argument whose keys are column names and whose
/// values are expressions.
pub(super) fn named_expressions(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Vec<(String, Expr)>, BuildError> {
    arguments
        .pairs(parameter)?
        .iter()
        .map(|(key, value)| match value {
            Argument::Expression(expr) => Ok((name_of(parameter, key)?, expr.clone())),
            other => Err(Arguments::wrong(
                parameter,
                KindName::Expression.name(),
                other,
            )),
        })
        .collect()
}

/// The expressions of `*exprs` followed by those of `**named_exprs`, each of
/// the latter named for its key.
pub(super) fn positional_and_named(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut exprs = arguments.expressions("exprs")?;
    for (name, expr) in named_expressions(arguments, "named_exprs")? {
        exprs.push(expr.alias(name));
    }
    Ok(exprs)
}

/// The expressions a step writes as columns of the table it gives, each
/// named as it is written: those of the parameters whose [`Writes`] is
/// [`Writes::Columns`], where a pair gives its expression the name of its
/// key. An expression that is a bare column reference passes the column on
/// and is not written.
///
/// # Errors
///
/// When `arguments` are not those the entry builds from.
pub(crate) fn written_columns(
    entry: &Entry,
    arguments: &Arguments,
) -> Result<Vec<Expr>, BuildError> {
    let mut written = Vec::new();
    for parameter in entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.writes() == Writes::Columns)
    {
        match parameter.kind() {
            Kind::Expression(_) => written.extend(arguments.expressions(parameter.name())?),
            Kind::Pairs(..) => written.extend(
                named_expressions(arguments, parameter.name())?
                    .into_iter()
                    .map(|(name, expr)| expr.alias(name)),
            ),
            // No other kind holds an expression that is written.
            _ => {}
        }
    }
    // A bare column reference, or a selection of columns by name, gives them back as they are.
    written.retain(|expr| !matches!(expr, Expr::Column(_) | Expr::Selector(_)));
    Ok(written)
}

/// The conditions of `*predicates` followed by the equalities of
/// `**constraints`, each a column that must equal its value.
pub(super) fn predicates_and_constraints(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut predicates = arguments.expressions("predicates")?;
    for (name, value) in named_expressions(arguments, "constraints")? {
        predicates.push(col(name).eq(value));
    }
    Ok(predicates)
}

/// The column names given for a required parameter.
pub(super) fn required_columns(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Vec<String>, BuildError> {
    match arguments.get(parameter) {
        None => Err(BuildError::Missing {
            parameter: parameter.into(),
        }),
        Some(_) => arguments.columns(parameter),
    }
}

/// The keys of a join, as given for `parameter`, if any were.
pub(super) fn join_keys(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<Vec<Expr>>, BuildError> {
    arguments
        .get(parameter)
        .map(|_| arguments.expressions(parameter))
        .transpose()
}
