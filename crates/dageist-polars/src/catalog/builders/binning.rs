//! Builders of `bin_intervals`, `bin_quantiles` and `bin_ranks`, as Python builds them.
//!
//! Python takes a count of bins or a list in one parameter, and a list of labels or `False` in
//! `labels`. It refuses a count of zero and a negative one as it builds the expression, and
//! Polars allocates the breakpoints of a count before it reads the column, so a count is held to
//! [`MAX_BIN_COUNT`](dageist_engine_contract::limits::MAX_BIN_COUNT) here.

use std::borrow::Cow;

use dageist_catalog::KindName;
use dageist_engine_contract::limits::Limit;
use polars::lazy::dsl::{BinMethod, BinOptions, DslIntervalSpec, FractionSpec};
use polars::prelude::{Expr, PlSmallStr};

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::functions::series_of;

/// What the labels of the bins take.
const LABELS: &str = "a list of strings, or `False`";

pub(super) fn bin_intervals(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let right_closed = arguments.boolean("right_closed", false)?;
    let spec = match required(arguments, "intervals")? {
        Argument::Integer(count) => {
            DslIntervalSpec::from_count(bin_count("intervals", *count)?).map_err(backend_error)?
        }
        // Python makes a `Series` of the list, as its constructor makes one, strictly.
        Argument::Many(items) => DslIntervalSpec::from_breaks(series_of(items)?),
        other => {
            return Err(Arguments::wrong(
                "intervals",
                "an integer, or a list of breakpoints",
                other,
            ));
        }
    };
    binned(expr, arguments, BinMethod::Intervals { spec, right_closed })
}

pub(super) fn bin_quantiles(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let right_closed = arguments.boolean("right_closed", false)?;
    let spec = match required(arguments, "quantiles")? {
        // Python takes one quantile that is a float as a list of it.
        Argument::Float(quantile) => {
            FractionSpec::from_fractions(vec![*quantile]).map_err(backend_error)?
        }
        given => fractions("quantiles", given)?,
    };
    binned(expr, arguments, BinMethod::Quantiles { spec, right_closed })
}

pub(super) fn bin_ranks(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let spec = fractions("ranks", required(arguments, "ranks")?)?;
    binned(expr, arguments, BinMethod::Ranks { spec })
}

fn required<'a>(
    arguments: &'a Arguments,
    parameter: &'static str,
) -> Result<&'a Argument, BuildError> {
    arguments.get(parameter).ok_or(BuildError::Missing {
        parameter: parameter.into(),
    })
}

/// The count of bins `count` given for `parameter`.
fn bin_count(parameter: &'static str, count: i64) -> Result<usize, BuildError> {
    let out_of_range = || BuildError::OutOfRange {
        parameter: parameter.into(),
        expected: format!("{} `n >= 1`", KindName::Integer).into(),
    };
    let count = u64::try_from(count)
        .ok()
        .filter(|count| *count > 0)
        .ok_or_else(out_of_range)?;
    Limit::BinCount
        .within(count)
        .map_err(|exceeded| BuildError::OverLimit {
            parameter: Cow::Borrowed(parameter),
            exceeded,
        })?;
    usize::try_from(count).map_err(|_| out_of_range())
}

/// The count of bins, or the list of fractions, given for `parameter`.
fn fractions(parameter: &'static str, given: &Argument) -> Result<FractionSpec, BuildError> {
    let wrong =
        |found: &Argument| Arguments::wrong(parameter, "an integer, or a list of fractions", found);
    match given {
        Argument::Integer(count) => {
            FractionSpec::from_count(bin_count(parameter, *count)?).map_err(backend_error)
        }
        Argument::Many(items) => {
            let fractions = items
                .iter()
                .map(|item| match item {
                    Argument::Float(fraction) => Ok(*fraction),
                    #[allow(clippy::cast_precision_loss)]
                    Argument::Integer(fraction) => Ok(*fraction as f64),
                    other => Err(wrong(other)),
                })
                .collect::<Result<Vec<_>, _>>()?;
            FractionSpec::from_fractions(fractions).map_err(backend_error)
        }
        other => Err(wrong(other)),
    }
}

/// The labels of the bins, or `None` for `False`, which gives the index of the bin.
fn labels(arguments: &Arguments) -> Result<Option<Vec<PlSmallStr>>, BuildError> {
    match required(arguments, "labels")? {
        Argument::Boolean(Some(false)) => Ok(None),
        Argument::Many(items) => items
            .iter()
            .map(|item| match item {
                Argument::String(label) => Ok(PlSmallStr::from_str(label)),
                other => Err(Arguments::wrong("labels", LABELS, other)),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        other => Err(Arguments::wrong("labels", LABELS, other)),
    }
}

fn binned(expr: Expr, arguments: &Arguments, method: BinMethod) -> Result<Expr, BuildError> {
    Ok(expr.bin(BinOptions {
        method,
        labels: labels(arguments)?,
        include_intervals: arguments.boolean("include_intervals", false)?,
    }))
}
