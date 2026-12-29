//! Builders of the calls of a group by.

use super::super::refusals::one_value_per_row;
use super::super::{Argument, Arguments, BuildError, TOO_LARGE, fits_polars};
use super::reading::{float, index, named_expressions, refused};
use dageist_catalog::choices::{CLOSED, LABEL, QUANTILE_METHOD, START_BY};
use dageist_catalog::interval::negated_duration;
use dageist_catalog::{Entry, KindName, Variadic};
use polars::lazy::frame::LazyGroupBy;
use polars::prelude::{
    ClosedWindow, Duration, DynamicGroupOptions, Expr, Label, LazyFrame, QuantileMethod,
    RollingGroupOptions, StartBy, col, lit,
};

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

/// Python's `rolling`: one window for each row over the `index_column`, of length `period` at
/// `offset` from the row, grouped by the keys of `group_by` as well. As Python does, an `offset`
/// that is not given is the negated `period`. The binding reads `closed` before it parses
/// `period` and then `offset`.
pub(super) fn rolling(frame: LazyFrame, arguments: &Arguments) -> Result<LazyGroupBy, BuildError> {
    let index = index_column(arguments)?;
    let period = arguments.duration("period")?;
    let offset = match arguments.get("offset") {
        None => negated_duration(&period),
        Some(_) => arguments.duration("offset")?,
    };
    let keys = arguments.expressions("group_by")?;
    let closed_window = closed(arguments, "right")?;
    let options = RollingGroupOptions {
        index_column: "".into(),
        period: duration(&period)?,
        offset: duration(&offset)?,
        closed_window,
    };
    Ok(held_to_the_rows(keys, |keys| {
        frame.clone().rolling(index.clone(), keys, options.clone())
    }))
}

/// Python's `Expr.rolling`: the expression aggregated over one window for each row of the
/// `index_column`, of length `period` at `offset` from the row, the columns of the windows being
/// those Python's `rolling` of a table gives. As Python does, an `offset` that is not given is the
/// negated `period`, and the binding reads `closed` before it parses `period` and then `offset`.
pub(super) fn rolling_expression(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let index = index_column(arguments)?;
    let period = arguments.duration("period")?;
    let offset = match arguments.get("offset") {
        None => negated_duration(&period),
        Some(_) => arguments.duration("offset")?,
    };
    let closed_window = closed(arguments, "right")?;
    Ok(expr.rolling(index, duration(&period)?, duration(&offset)?, closed_window))
}

/// Python's `group_by_dynamic`: windows of `period` at each `every` of the `index_column`, placed
/// by `start_by` and `offset`, grouped by the keys of `group_by` as well. As Python does, a
/// `period` that is not given is `every` and an `offset` is zero. The binding reads the words of
/// `label`, `closed` and `start_by` before it parses `every`, `period` and `offset`.
pub(super) fn group_by_dynamic(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyGroupBy, BuildError> {
    let index = index_column(arguments)?;
    let every = arguments.duration("every")?;
    let period = match arguments.get("period") {
        None => every.clone(),
        Some(_) => arguments.duration("period")?,
    };
    let offset = match arguments.get("offset") {
        None => "0ns".to_owned(),
        Some(_) => arguments.duration("offset")?,
    };
    let label = match arguments.choice("label", LABEL, "left")? {
        "right" => Label::Right,
        "datapoint" => Label::DataPoint,
        _ => Label::Left,
    };
    let closed_window = closed(arguments, "left")?;
    let start_by = match arguments.choice("start_by", START_BY, "window")? {
        "datapoint" => StartBy::DataPoint,
        "monday" => StartBy::Monday,
        "tuesday" => StartBy::Tuesday,
        "wednesday" => StartBy::Wednesday,
        "thursday" => StartBy::Thursday,
        "friday" => StartBy::Friday,
        "saturday" => StartBy::Saturday,
        "sunday" => StartBy::Sunday,
        _ => StartBy::WindowBound,
    };
    let keys = arguments.expressions("group_by")?;
    let options = DynamicGroupOptions {
        index_column: "".into(),
        every: duration(&every)?,
        period: duration(&period)?,
        offset: duration(&offset)?,
        label,
        include_boundaries: arguments.boolean("include_boundaries", false)?,
        closed_window,
        start_by,
    };
    Ok(held_to_the_rows(keys, |keys| {
        frame
            .clone()
            .group_by_dynamic(index.clone(), keys, options.clone())
    }))
}

/// The window grouping that `grouping` makes of the keys `keys` of `group_by`, each held to one
/// value for each row of the table, which Polars does not ask of them.
///
/// Where Polars refuses to plan the grouping of the keys as they are, it takes them as they are,
/// so that Polars refuses the step in its own words: such a grouping reads no row. Polars refuses
/// some keys only where the key is the whole of its expression, such as `append` of a `Date` and a
/// literal without an explicit dtype, and the check would be around them.
fn held_to_the_rows(keys: Vec<Expr>, grouping: impl Fn(Vec<Expr>) -> LazyGroupBy) -> LazyGroupBy {
    if grouping(keys.clone()).agg([]).collect_schema().is_err() {
        return grouping(keys);
    }
    grouping(keys.into_iter().map(one_value_per_row).collect())
}

/// The `index_column` of a window grouping, which Python reads as the name of a column.
fn index_column(arguments: &Arguments) -> Result<Expr, BuildError> {
    match arguments.get("index_column") {
        Some(Argument::Columns(names)) if let [name] = names.as_slice() => Ok(col(name.as_str())),
        Some(other) => Err(Arguments::wrong(
            "index_column",
            KindName::ColumnNames.name(),
            other,
        )),
        None => Err(BuildError::Missing {
            parameter: "index_column".into(),
        }),
    }
}

/// The sides of a window that hold their bound, `default` where `closed` is not given.
fn closed(arguments: &Arguments, default: &'static str) -> Result<ClosedWindow, BuildError> {
    Ok(match arguments.choice("closed", CLOSED, default)? {
        "left" => ClosedWindow::Left,
        "right" => ClosedWindow::Right,
        "both" => ClosedWindow::Both,
        _ => ClosedWindow::None,
    })
}

/// A duration string as Polars parses it where Python builds a window grouping. Polars adds its
/// amounts up unchecked, so a string whose amounts it cannot hold is refused here, in the words
/// the editor refuses it in.
fn duration(text: &str) -> Result<Duration, BuildError> {
    if !fits_polars(text) {
        return Err(refused(TOO_LARGE));
    }
    Duration::try_parse(text).map_err(super::super::backend_error)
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
