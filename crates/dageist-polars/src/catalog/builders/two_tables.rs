//! Builders of the steps that take a second table, but `join`, which is built beside the other
//! steps of a frame.

use super::super::{Arguments, BuildError, backend_error};
use super::reading::{refused, required_columns};
use dageist_catalog::choices::{MAINTAIN_ORDER, UPDATE_HOW};
use polars::error::PolarsError;
use polars::prelude::{
    Expr, JoinCoalesce, JoinType, LazyFrame, MaintainOrderJoin, PlSmallStr, by_name, coalesce, col,
    lit, when,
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
