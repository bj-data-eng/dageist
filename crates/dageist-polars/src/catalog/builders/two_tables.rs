//! Builders of the steps that take a second table, but `join`, which is built beside the other
//! steps of a frame.

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::reading::{refused, required_columns};
use dageist_catalog::KindName;
use dageist_catalog::choices::{ASOF_STRATEGY, MAINTAIN_ORDER, UPDATE_HOW};
use polars::error::PolarsError;
use polars::prelude::{
    AnyValue, AsOfOptions, AsofStrategy, Expr, JoinCoalesce, JoinType, LazyFrame,
    MaintainOrderJoin, PlSmallStr, Scalar, by_name, coalesce, col, lit, when,
};

/// The two sorted tables merged by `key`, as Python builds `merge_sorted`: `key`, one name or
/// several, is the list the native method takes, which refuses a list of no name. Polars checks
/// the two schemas at schema resolution and not the order of the rows.
pub(super) fn frame_merge_sorted(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let other = arguments.table("other")?;
    let key = required_columns(arguments, "key")?;
    let maintain_order = arguments.boolean("maintain_order", false)?;
    frame
        .merge_sorted(other, key, maintain_order)
        .map_err(backend_error)
}

/// The expression of the key `parameter` gives, if it is given.
fn key(arguments: &Arguments, parameter: &'static str) -> Result<Option<Expr>, BuildError> {
    arguments
        .get(parameter)
        .map(|_| arguments.required_expression(parameter))
        .transpose()
}

/// The `tolerance` of an asof join as Python passes it on: a duration string beside a number, of
/// which a string is the one and every other value the other.
fn tolerance(arguments: &Arguments) -> Result<(Option<Scalar>, Option<PlSmallStr>), BuildError> {
    let number = |value: AnyValue<'static>| (Some(Scalar::new(value.dtype(), value)), None);
    match arguments.get("tolerance") {
        None | Some(Argument::Boolean(None)) => Ok((None, None)),
        Some(Argument::String(text)) => Ok((None, Some(text.into()))),
        Some(Argument::Integer(amount)) => Ok(number(AnyValue::Int64(*amount))),
        Some(Argument::Float(amount)) => Ok(number(AnyValue::Float64(*amount))),
        Some(Argument::Boolean(Some(value))) => Ok(number(AnyValue::Boolean(*value))),
        Some(other) => Err(Arguments::wrong(
            "tolerance",
            KindName::Literal.name(),
            other,
        )),
    }
}

/// Refuses two `by` columns of one pair that differ in dtype, which Polars matches by their stored
/// numbers where those are of one dtype, such as two `Enum`s of other categories, without an
/// error. A name a table lacks and names of other counts are left to Polars.
fn refuse_by_columns_of_two_dtypes(
    left: &mut LazyFrame,
    right: &mut LazyFrame,
    left_by: &[PlSmallStr],
    right_by: &[PlSmallStr],
) -> Result<(), BuildError> {
    let left_schema = left.collect_schema().map_err(backend_error)?;
    let right_schema = right.collect_schema().map_err(backend_error)?;
    for (mine, theirs) in left_by.iter().zip(right_by) {
        if let (Some(held), Some(other)) = (left_schema.get(mine), right_schema.get(theirs))
            && held != other
        {
            return Err(backend_error(PolarsError::InvalidOperation(
                format!(
                    "the `by` columns \"{mine}\" and \"{theirs}\" are {held} and {other}, which Polars \
                     would match by their stored values"
                )
                .into(),
            )));
        }
    }
    Ok(())
}

/// Each row joined to the nearest row of `other` by a sorted key, as Python builds `join_asof`:
/// `on`, a column name or an expression, is both keys, and `by` is both lists of `by` columns.
/// The other options are the builder methods of the native join, and `coalesce` is one of
/// Python's two words for the native join's three.
///
/// `on` beside `left_on` or `right_on`, and `by` beside `by_left` or `by_right`, are refused,
/// where Python ignores the two. So are `by` columns of a pair of two dtypes.
pub(super) fn frame_join_asof(
    mut frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let mut other = arguments.table("other")?;
    let (on, left_on, right_on) = (
        key(arguments, "on")?,
        key(arguments, "left_on")?,
        key(arguments, "right_on")?,
    );
    if on.is_some() && (left_on.is_some() || right_on.is_some()) {
        return Err(refused(
            "cannot use 'on' in conjunction with 'left_on' or 'right_on'",
        ));
    }
    let (left_on, right_on) = match (on, left_on, right_on) {
        (Some(on), ..) => (on.clone(), on),
        (None, Some(left_on), Some(right_on)) => (left_on, right_on),
        _ => {
            return Err(refused(
                "you should pass the column to join on as an argument",
            ));
        }
    };
    let names = |names: Vec<String>| -> Vec<PlSmallStr> {
        names.into_iter().map(PlSmallStr::from).collect()
    };
    let (by, by_left, by_right) = (
        keys(arguments, "by")?.map(names),
        keys(arguments, "by_left")?.map(names),
        keys(arguments, "by_right")?.map(names),
    );
    if by.is_some() && (by_left.is_some() || by_right.is_some()) {
        return Err(refused(
            "cannot use 'by' in conjunction with 'by_left' or 'by_right'",
        ));
    }
    let (left_by, right_by) = match by {
        Some(by) => (Some(by.clone()), Some(by)),
        None => (by_left, by_right),
    };
    if let (Some(left_by), Some(right_by)) = (&left_by, &right_by)
        && left_by.len() == right_by.len()
    {
        refuse_by_columns_of_two_dtypes(&mut frame, &mut other, left_by, right_by)?;
    }
    let strategy = match arguments.choice("strategy", ASOF_STRATEGY, "backward")? {
        "forward" => AsofStrategy::Forward,
        "nearest" => AsofStrategy::Nearest,
        _ => AsofStrategy::Backward,
    };
    let coalesce = if arguments.boolean("coalesce", true)? {
        JoinCoalesce::CoalesceColumns
    } else {
        JoinCoalesce::KeepColumns
    };
    let (tolerance, tolerance_str) = tolerance(arguments)?;
    let suffix = arguments
        .string("suffix")?
        .unwrap_or_else(|| "_right".to_owned());
    let options = AsOfOptions {
        strategy,
        tolerance,
        tolerance_str,
        left_by,
        right_by,
        allow_eq: arguments.boolean("allow_exact_matches", true)?,
        check_sortedness: arguments.boolean("check_sortedness", true)?,
    };
    frame
        .join_builder()
        .with(other)
        .left_on([left_on])
        .right_on([right_on])
        .allow_parallel(arguments.boolean("allow_parallel", true)?)
        .force_parallel(arguments.boolean("force_parallel", false)?)
        .coalesce(coalesce)
        .how(JoinType::AsOf(Box::new(options)))
        .suffix(suffix)
        .finish()
        .map_err(backend_error)
}

/// The column of the row index that Python adds to both tables where `update` is given no key.
const ROW_INDEX: &str = "__POLARS_ROW_INDEX";
/// The suffix Python gives a column of the second table that the first table has too.
const RIGHT: &str = "__POLARS_RIGHT";
/// The column Python adds to the second table to mark its rows where `include_nulls` is true.
const VALIDITY: &str = "__POLARS_VALIDITY";

/// The key names given for `parameter`, if it is given.
fn keys(arguments: &Arguments, parameter: &'static str) -> Result<Option<Vec<String>>, BuildError> {
    arguments
        .get(parameter)
        .map(|_| arguments.columns(parameter))
        .transpose()
}

/// Refuses a key that `table` does not have, as Python refuses it before it joins the tables.
fn refuse_a_missing_key(
    table: &mut LazyFrame,
    keys: &[String],
    side: &str,
) -> Result<usize, BuildError> {
    let schema = table.collect_schema().map_err(backend_error)?;
    if let Some(name) = keys.iter().find(|name| !schema.contains(name)) {
        return Err(backend_error(PolarsError::ColumnNotFound(
            format!("{side} join column '{name}' not found").into(),
        )));
    }
    Ok(schema.len())
}

/// The values of the first table updated by those of `other`, as Python builds `update`, which
/// Polars has no method for. `on` is the keys of both tables, and with no key a column of the row
/// index is added to each. Where `how` is not `full` and `other` has exactly as many columns as
/// right keys are written, the first table is the result. Otherwise the two are joined, `other`
/// selected to its keys and the columns both have, coalescing the keys, and each such column is the
/// coalesce of the two, or with `include_nulls` the value of `other` where the row matched one of
/// its rows.
///
/// `on` beside `left_on` or `right_on` is refused, as `join` refuses it, where Python ignores
/// the two.
pub(super) fn frame_update(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    crate::startup::ensure();
    let mut other = arguments.table("other")?;
    let how = match arguments.choice("how", UPDATE_HOW, "left")? {
        "inner" => JoinType::Inner,
        "full" => JoinType::Full,
        _ => JoinType::Left,
    };
    let (on, left_on, right_on) = (
        keys(arguments, "on")?,
        keys(arguments, "left_on")?,
        keys(arguments, "right_on")?,
    );
    if on.is_some() && (left_on.is_some() || right_on.is_some()) {
        return Err(refused(
            "cannot use 'on' in conjunction with 'left_on' or 'right_on'",
        ));
    }
    let mut first = frame.clone();
    let mut by_row_index = false;
    let (left_on, right_on) = match (on, left_on, right_on) {
        (Some(on), ..) => (on.clone(), on),
        (None, Some(left_on), Some(right_on)) => (left_on, right_on),
        (None, Some(_), None) => return Err(refused("missing join columns for right frame")),
        (None, None, Some(_)) => return Err(refused("missing join columns for left frame")),
        (None, None, None) => {
            by_row_index = true;
            first = first.with_row_index(ROW_INDEX, None);
            other = other.with_row_index(ROW_INDEX, None);
            (vec![ROW_INDEX.to_owned()], vec![ROW_INDEX.to_owned()])
        }
    };
    refuse_a_missing_key(&mut first, &left_on, "left")?;
    let columns_of_other = refuse_a_missing_key(&mut other, &right_on, "right")?;
    let include_nulls = arguments.boolean("include_nulls", false)?;
    // No column of `other` updates a column of the table, so Python gives the table back before
    // it joins the two.
    if how != JoinType::Full && columns_of_other == right_on.len() {
        return Ok(frame);
    }
    let maintain_order = match arguments.choice("maintain_order", MAINTAIN_ORDER, "left")? {
        "right" => MaintainOrderJoin::Right,
        "left_right" => MaintainOrderJoin::LeftRight,
        "right_left" => MaintainOrderJoin::RightLeft,
        "none" => MaintainOrderJoin::None,
        _ => MaintainOrderJoin::Left,
    };
    let left_schema = first.collect_schema().map_err(backend_error)?;
    let shared: Vec<PlSmallStr> = other
        .collect_schema()
        .map_err(backend_error)?
        .iter_names()
        .filter(|name| {
            left_schema.contains(name) && !right_on.iter().any(|key| key.as_str() == name.as_str())
        })
        .cloned()
        .collect();
    let mut selected: Vec<Expr> = right_on
        .iter()
        .map(String::as_str)
        .chain(shared.iter().map(PlSmallStr::as_str))
        .map(col)
        .collect();
    let mut dropped: Vec<PlSmallStr> = shared
        .iter()
        .map(|name| PlSmallStr::from(format!("{name}{RIGHT}")))
        .collect();
    if include_nulls {
        other = other.with_columns([lit(true).alias(VALIDITY)]);
        selected.push(col(VALIDITY));
        dropped.push(VALIDITY.into());
    }
    let updated: Vec<Expr> = shared
        .iter()
        .map(|name| {
            let right = col(format!("{name}{RIGHT}"));
            let value = if include_nulls {
                when(col(VALIDITY).is_null())
                    .then(col(name.clone()))
                    .otherwise(right)
            } else {
                coalesce(&[right, col(name.clone())])
            };
            value.alias(name.clone())
        })
        .collect();
    let mut result = first
        .join_builder()
        .with(other.select(selected))
        .left_on(
            left_on
                .iter()
                .map(|name| col(name.as_str()))
                .collect::<Vec<_>>(),
        )
        .right_on(
            right_on
                .iter()
                .map(|name| col(name.as_str()))
                .collect::<Vec<_>>(),
        )
        .how(how)
        .suffix(RIGHT)
        .coalesce(JoinCoalesce::CoalesceColumns)
        .maintain_order(maintain_order)
        .finish()
        .map_err(backend_error)?
        .with_columns(updated)
        .drop(by_name(dropped, true, true));
    if by_row_index {
        result = result.drop(by_name([PlSmallStr::from_static(ROW_INDEX)], true, true));
    }
    Ok(result)
}
