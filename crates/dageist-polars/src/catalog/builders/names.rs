//! Builders of `alias` and the methods of the `name` namespace, as Python Polars 2.2.0 builds them
//! (`expr/expr.py` and `expr/name.py`).
//!
//! Python's `name.strip_prefix` and `name.strip_suffix` are `name.map` of a function that calls
//! `str.removeprefix` or `str.removesuffix` on the name of the column the expression reads. A
//! document holds no Python function, so the callback is the same function written in Rust, which
//! the native `map` takes as it takes Python's.

use super::super::{Arguments, BuildError, PatternMeans};
use polars::prelude::{Expr, PlSmallStr, PlanCallback};

/// The string given for the required `parameter`, which Python takes as a `str`.
fn required_string(arguments: &Arguments, parameter: &'static str) -> Result<String, BuildError> {
    arguments
        .string(parameter)?
        .ok_or_else(|| BuildError::Missing {
            parameter: parameter.into(),
        })
}

pub(super) fn alias(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.alias(required_string(arguments, "name")?.as_str()))
}

pub(super) fn keep(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.name().keep())
}

pub(super) fn prefix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.name().prefix(&required_string(arguments, "prefix")?))
}

pub(super) fn suffix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.name().suffix(&required_string(arguments, "suffix")?))
}

/// `name.map(lambda name: name.removeprefix(prefix))`: the prefix is taken off once, where the name
/// starts with it.
pub(super) fn strip_prefix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let prefix = required_string(arguments, "prefix")?;
    Ok(expr.name().map(PlanCallback::new(move |name: PlSmallStr| {
        Ok(name
            .as_str()
            .strip_prefix(prefix.as_str())
            .map_or(name.clone(), PlSmallStr::from_str))
    })))
}

/// `name.map(lambda name: name.removesuffix(suffix))`: the suffix is taken off once, where the name
/// ends with it.
pub(super) fn strip_suffix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let suffix = required_string(arguments, "suffix")?;
    Ok(expr.name().map(PlanCallback::new(move |name: PlSmallStr| {
        Ok(name
            .as_str()
            .strip_suffix(suffix.as_str())
            .map_or(name.clone(), PlSmallStr::from_str))
    })))
}

pub(super) fn to_lowercase(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.name().to_lowercase())
}

pub(super) fn to_uppercase(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.name().to_uppercase())
}

/// `name.replace(pattern, value, literal)`: every match of the pattern, a regular expression
/// unless `literal` is set, is replaced, with `$1` and `${name}` standing for a group.
pub(super) fn replace(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let literal = arguments.boolean("literal", false)?;
    let means = if literal {
        PatternMeans::Literal
    } else {
        PatternMeans::RegularExpression
    };
    let pattern = arguments.pattern("pattern", means)?;
    let value = required_string(arguments, "value")?;
    Ok(expr.name().replace(&pattern, &value, literal))
}

pub(super) fn prefix_fields(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .name()
        .prefix_fields(&required_string(arguments, "prefix")?))
}

pub(super) fn suffix_fields(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .name()
        .suffix_fields(&required_string(arguments, "suffix")?))
}
