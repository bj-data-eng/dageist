//! Builders of the calls of a group by.

use super::super::{Arguments, BuildError};
use super::reading::{float, index, named_expressions};
use dageist_catalog::choices::QUANTILE_METHOD;
use dageist_catalog::{Entry, Variadic};
use polars::lazy::frame::LazyGroupBy;
use polars::prelude::{Expr, LazyFrame, QuantileMethod, col, lit};

/// Python's `group_by`: the keys given by position, then those given by name, each named for its
/// name, grouped by in a stable order where `maintain_order` is true.
pub(super) fn group_by(frame: LazyFrame, arguments: &Arguments) -> Result<LazyGroupBy, BuildError> {
    let keys = positional_and_named_by(arguments, "by", "named_by")?;
    Ok(if arguments.boolean("maintain_order", false)? {
        frame.group_by_stable(keys)
    } else {
        frame.group_by(keys)
    })
}

/// The keys that the call of `entry`, which begins a step that groups, groups by: those of its key
/// parameters in Python's order, those given by name each named for its name.
pub(crate) fn group_keys(entry: &Entry, arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut keys = Vec::new();
    for parameter in entry.key_parameters() {
        if parameter.variadic() == Some(Variadic::Kwargs) {
            let named = named_expressions(arguments, parameter.name())?;
            keys.extend(named.into_iter().map(|(name, key)| key.alias(name)));
        } else {
            keys.extend(arguments.expressions(parameter.name())?);
        }
    }
    Ok(keys)
}

/// The conditions a call of `having` keeps the groups for.
pub(crate) fn group_conditions(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    arguments.expressions("predicates")
}

/// The aggregates a call of `agg` makes, those given by position followed by those given by name.
pub(crate) fn group_aggregates(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    positional_and_named_by(arguments, "aggs", "named_aggs")
}

/// The expressions of the starred parameter `positional` followed by those of the double-starred
/// `named`, each of the latter named for its key.
fn positional_and_named_by(
    arguments: &Arguments,
    positional: &'static str,
    named: &'static str,
) -> Result<Vec<Expr>, BuildError> {
    let mut exprs = arguments.expressions(positional)?;
    for (name, expr) in named_expressions(arguments, named)? {
        exprs.push(expr.alias(name));
    }
    Ok(exprs)
}

/// Python's `having` adds each predicate to the group by in turn, and Polars keeps the groups that
/// every one holds for.
pub(super) fn group_having(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyGroupBy, BuildError> {
    Ok(arguments
        .expressions("predicates")?
        .into_iter()
        .fold(grouped, LazyGroupBy::having))
}

pub(super) fn group_agg(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(grouped.agg(positional_and_named_by(arguments, "aggs", "named_aggs")?))
}

/// What Python's shortcuts of a group by aggregate: every column that is not a key, by `agg` of
/// `col("*")` with a method, which Polars expands to the columns the keys do not name.
fn group_every_column(
    grouped: LazyGroupBy,
    method: impl FnOnce(Expr) -> Expr,
) -> Result<LazyFrame, BuildError> {
    Ok(grouped.agg([method(col("*"))]))
}

pub(super) fn group_all(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, |every| every)
}

pub(super) fn group_first(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let ignore_nulls = arguments.boolean("ignore_nulls", false)?;
    group_every_column(grouped, |every| {
        if ignore_nulls {
            every.first_non_null()
        } else {
            every.first()
        }
    })
}

pub(super) fn group_last(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let ignore_nulls = arguments.boolean("ignore_nulls", false)?;
    group_every_column(grouped, |every| {
        if ignore_nulls {
            every.last_non_null()
        } else {
            every.last()
        }
    })
}

pub(super) fn group_len(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let count = polars::prelude::len();
    Ok(grouped.agg([match arguments.string("name")? {
        Some(name) => count.alias(name),
        None => count,
    }]))
}

pub(super) fn group_max(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::max)
}

pub(super) fn group_mean(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::mean)
}

pub(super) fn group_median(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::median)
}

pub(super) fn group_min(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::min)
}

pub(super) fn group_n_unique(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::n_unique)
}

pub(super) fn group_sum(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::sum)
}

pub(super) fn group_quantile(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    if arguments.get("quantile").is_none() {
        return Err(BuildError::Missing {
            parameter: "quantile".into(),
        });
    }
    let quantile = float(arguments, "quantile", 0.0)?;
    let method = match arguments.choice("interpolation", QUANTILE_METHOD, "nearest")? {
        "higher" => QuantileMethod::Higher,
        "lower" => QuantileMethod::Lower,
        "midpoint" => QuantileMethod::Midpoint,
        "linear" => QuantileMethod::Linear,
        "equiprobable" => QuantileMethod::Equiprobable,
        _ => QuantileMethod::Nearest,
    };
    group_every_column(grouped, |every| every.quantile(lit(quantile), method))
}

/// Python's binding takes the number of rows of `head` and `tail` as an integer of the
/// platform's width, so a negative one is refused.
pub(super) fn group_head(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(grouped.head(Some(index(arguments, "n", 5)?)))
}

pub(super) fn group_tail(
    grouped: LazyGroupBy,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(grouped.tail(Some(index(arguments, "n", 5)?)))
}
