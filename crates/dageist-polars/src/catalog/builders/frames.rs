//! Builders of the steps that apply to a frame.

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::aggregates::{ddof, quantile_method};
use super::functions::untyped_literal;
use super::ordering::ranked_by;
use super::reading::{
    index, join_keys, name_of, optional_flag, per_item_flags, positional_and_named,
    predicates_and_constraints, refused, required_columns, unsigned,
};
use dageist_catalog::choices::{BUILD_SIDE, COLUMN_NAMING, HOW, MAINTAIN_ORDER, VALIDATE};
use polars::frame::PivotColumnNaming;
use polars::prelude::{
    AnyValue, DataType, JoinBuildSide, JoinCoalesce, JoinType, JoinValidation, LazyFrame,
    MaintainOrderJoin, Scalar, Selector, Slice, SortMultipleOptions, all, all_horizontal, by_name,
    col, cols, element, lit,
};
use std::sync::Arc;

pub(super) fn filter(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    // Python keeps the table as it is when it is given nothing to filter by.
    Ok(match predicates.len() {
        0 => frame,
        1 => frame.filter(predicates.remove(0)),
        _ => frame.filter(all_horizontal(&predicates).map_err(backend_error)?),
    })
}

pub(super) fn sort(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("by").is_none() {
        return Err(BuildError::Missing {
            parameter: "by".into(),
        });
    }
    let mut by = arguments.expressions("by")?;
    by.extend(arguments.expressions("more_by")?);
    let options = SortMultipleOptions {
        descending: per_item_flags(arguments, "descending", by.len(), false)?,
        nulls_last: per_item_flags(arguments, "nulls_last", by.len(), false)?,
        maintain_order: arguments.flag("maintain_order", false)?,
        multithreaded: arguments.flag("multithreaded", true)?,
        limit: None,
    };
    Ok(frame.sort_by_exprs(by, options))
}

/// The rows of the highest keys, as Python builds the step: the number of rows is an unsigned 32-bit
/// number in the binding, the keys are a list and each is ranked the other way by its own flag, one
/// flag being the flag of every key.
pub(super) fn frame_top_k(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let k = required_rows(arguments, "k")?;
    let (by, reverse) = ranked_by(arguments)?;
    Ok(frame.top_k(
        k,
        by,
        SortMultipleOptions::new().with_order_descending_multi(reverse),
    ))
}

/// The rows of the lowest keys, as [`frame_top_k`] builds the step.
pub(super) fn frame_bottom_k(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let k = required_rows(arguments, "k")?;
    let (by, reverse) = ranked_by(arguments)?;
    Ok(frame.bottom_k(
        k,
        by,
        SortMultipleOptions::new().with_order_descending_multi(reverse),
    ))
}

/// The number of rows a step must be given, as an unsigned 32-bit number.
fn required_rows(arguments: &Arguments, parameter: &'static str) -> Result<u32, BuildError> {
    if arguments.get(parameter).is_none() {
        return Err(BuildError::Missing {
            parameter: parameter.into(),
        });
    }
    unsigned(arguments, parameter, 0)
}

/// The number of rows `tail` takes: Python's binding passes it on as an index, an unsigned 32-bit
/// number in the Polars the engine builds, so a negative one and one that is too large are refused.
fn row_count(arguments: &Arguments) -> Result<u32, BuildError> {
    unsigned(arguments, "n", 5)
}

/// `head` and `limit` are a slice of the first rows, which Python gives the number of rows as the
/// length of a slice, a whole number of the platform: a negative one is refused, and one above 32 bits
/// is not.
pub(super) fn frame_head(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.slice(Slice::head(index(arguments, "n", 5)?)))
}

pub(super) fn frame_tail(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.tail(row_count(arguments)?))
}

pub(super) fn frame_slice(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let offset = match arguments.get("offset") {
        None => {
            return Err(BuildError::Missing {
                parameter: "offset".into(),
            });
        }
        Some(Argument::Integer(offset)) => *offset,
        Some(other) => return Err(Arguments::wrong("offset", "a whole number", other)),
    };
    // Python runs a slice that is given no length to the end of the table, and refuses a length
    // below nothing; a slice of nothing is the table.
    let length = match arguments.get("length") {
        None => None,
        Some(_) => Some(index(arguments, "length", 0)?),
    };
    Ok(match Slice::new(offset, length) {
        Some(slice) => frame.slice(slice),
        None => frame,
    })
}

pub(super) fn frame_first(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.slice(Slice::head(1)))
}

pub(super) fn frame_last(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.tail(1))
}

/// The name of the column Python's `LazyFrame` gives a table for a step that selects over every
/// column, so that a table of no columns keeps its height.
const HEIGHT_COLUMN: &str = "__POLARS_INTERNAL_HEIGHT_COLUMN";

/// As Python's `_height_preserving` runs `operation`: on the table with a column of its own that
/// holds one empty struct for each row, which it drops from what the operation gives. A table of
/// no columns has the height of its rows that way, and an operation that gathers or keeps rows
/// gives it the height it gathers.
fn height_preserving(
    frame: LazyFrame,
    operation: impl FnOnce(LazyFrame) -> LazyFrame,
) -> LazyFrame {
    let height = lit(Scalar::new(
        DataType::Struct(Vec::new()),
        AnyValue::StructOwned(Box::new((Vec::new(), Vec::new()))),
    ))
    .alias(HEIGHT_COLUMN);
    operation(frame.with_columns([height])).drop(by_name([HEIGHT_COLUMN], true, true))
}

/// Python gathers every `n`th row of every column, from the `offset`th, and takes both as unsigned
/// numbers. Polars refuses an `n` of zero when it runs the rows.
pub(super) fn frame_gather_every(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    if arguments.get("n").is_none() {
        return Err(BuildError::Missing {
            parameter: "n".into(),
        });
    }
    let n = index(arguments, "n", 0)?;
    let offset = index(arguments, "offset", 0)?;
    Ok(height_preserving(frame, |frame| {
        frame.select([col("*").gather_every(n, offset)])
    }))
}

pub(super) fn frame_reverse(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::reverse))
}

/// As Python's `drop` takes its columns: by name, each name read as a pattern where it is one, and
/// a name the table lacks refused where `strict` is true.
pub(super) fn frame_drop(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let names = arguments.columns("columns")?;
    Ok(frame.drop(by_name(names, arguments.flag("strict", true)?, true)))
}

/// The columns `drop_nulls` and `drop_nans` look at, if the step names them.
fn subset(arguments: &Arguments) -> Result<Option<Selector>, BuildError> {
    arguments
        .get("subset")
        .map(|_| arguments.columns("subset").map(cols))
        .transpose()
}

pub(super) fn frame_drop_nulls(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(frame.drop_nulls(subset(arguments)?))
}

pub(super) fn frame_drop_nans(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(frame.drop_nans(subset(arguments)?))
}

/// As Python's `fill_nan` makes a value that is not an expression: a literal, as `lit` makes one
/// without a dtype.
pub(super) fn frame_fill_nan(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let value = arguments.get("value").ok_or(BuildError::Missing {
        parameter: "value".into(),
    })?;
    Ok(frame.fill_nan(untyped_literal("value", value)?))
}

pub(super) fn frame_with_row_index(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let name = arguments
        .string("name")?
        .unwrap_or_else(|| "index".to_owned());
    Ok(frame.with_row_index(name, Some(unsigned(arguments, "offset", 0)?)))
}

pub(super) fn select(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.select(positional_and_named(arguments)?))
}

pub(super) fn with_columns(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(frame.with_columns(positional_and_named(arguments)?))
}

pub(super) fn rename(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("mapping").is_none() {
        return Err(BuildError::Missing {
            parameter: "mapping".into(),
        });
    }
    let (mut existing, mut new) = (Vec::new(), Vec::new());
    for (from, to) in arguments.pairs("mapping")? {
        existing.push(name_of("mapping", &from)?);
        new.push(match to {
            Argument::String(name) => name,
            other => return Err(Arguments::wrong("mapping", "a new name", &other)),
        });
    }
    Ok(frame.rename(existing, new, arguments.flag("strict", true)?))
}

pub(super) fn join(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let other = arguments.table("other")?;
    let how = match arguments.choice("how", HOW, "inner")? {
        "left" => JoinType::Left,
        "right" => JoinType::Right,
        "full" => JoinType::Full,
        "semi" => JoinType::Semi,
        "anti" => JoinType::Anti,
        "cross" => JoinType::Cross,
        _ => JoinType::Inner,
    };
    let (on, left_on, right_on) = (
        join_keys(arguments, "on")?,
        join_keys(arguments, "left_on")?,
        join_keys(arguments, "right_on")?,
    );
    let uses_left_right = left_on.is_some() || right_on.is_some();
    if on.is_some() && uses_left_right {
        return Err(refused("cannot use `on` with `left_on` or `right_on`"));
    }
    if left_on.is_some() != right_on.is_some() {
        return Err(refused("`left_on` needs a matching `right_on`"));
    }
    let coalesce = match optional_flag(arguments, "coalesce")? {
        None => JoinCoalesce::JoinSpecific,
        Some(true) => JoinCoalesce::CoalesceColumns,
        Some(false) => JoinCoalesce::KeepColumns,
    };
    let (left_on, right_on, coalesce) = if how == JoinType::Cross {
        if on.is_some() || uses_left_right {
            return Err(refused("a cross join takes no join keys"));
        }
        (Vec::new(), Vec::new(), JoinCoalesce::JoinSpecific)
    } else if let Some(on) = on {
        (on.clone(), on, coalesce)
    } else if let (Some(left_on), Some(right_on)) = (left_on, right_on) {
        (left_on, right_on, coalesce)
    } else {
        return Err(refused("give `on`, or `left_on` and `right_on`"));
    };
    let validate = match arguments.choice("validate", VALIDATE, "m:m")? {
        "m:1" => JoinValidation::ManyToOne,
        "1:m" => JoinValidation::OneToMany,
        "1:1" => JoinValidation::OneToOne,
        _ => JoinValidation::ManyToMany,
    };
    let maintain_order = match arguments.choice("maintain_order", MAINTAIN_ORDER, "none")? {
        "left" => MaintainOrderJoin::Left,
        "right" => MaintainOrderJoin::Right,
        "left_right" => MaintainOrderJoin::LeftRight,
        "right_left" => MaintainOrderJoin::RightLeft,
        _ => MaintainOrderJoin::None,
    };
    let build_side = match arguments.choice("build_side", BUILD_SIDE, "auto")? {
        "prefer_left" => Some(JoinBuildSide::PreferLeft),
        "prefer_right" => Some(JoinBuildSide::PreferRight),
        "force_left" => Some(JoinBuildSide::ForceLeft),
        "force_right" => Some(JoinBuildSide::ForceRight),
        _ => None,
    };
    let suffix = arguments
        .string("suffix")?
        .unwrap_or_else(|| "_right".to_owned());
    frame
        .join_builder()
        .with(other)
        .left_on(left_on)
        .right_on(right_on)
        .allow_parallel(arguments.flag("allow_parallel", true)?)
        .force_parallel(arguments.flag("force_parallel", false)?)
        .join_nulls(arguments.flag("nulls_equal", false)?)
        .how(how)
        .suffix(suffix)
        .validate(validate)
        .coalesce(coalesce)
        .maintain_order(maintain_order)
        .build_side(build_side)
        .finish()
        .map_err(backend_error)
}

pub(super) fn pivot(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    crate::startup::ensure();
    let on = cols(required_columns(arguments, "on")?);
    // The values the new columns are named for, collected from the table given.
    let on_columns = Arc::new(
        arguments
            .table("on_columns")?
            .collect()
            .map_err(backend_error)?,
    );
    let index = arguments.get("index").map(|_| arguments.columns("index"));
    let values = arguments.get("values").map(|_| arguments.columns("values"));
    let (index, values) = match (index.transpose()?, values.transpose()?) {
        (Some(index), Some(values)) => (cols(index), cols(values)),
        (Some(index), None) => {
            let index = cols(index);
            (index.clone(), all() - on.clone() - index)
        }
        (None, Some(values)) => {
            let values = cols(values);
            (all() - on.clone() - values.clone(), values)
        }
        (None, None) => return Err(refused("pivot needs `index` or `values`")),
    };
    let aggregate = match arguments.expression("aggregate_function")? {
        Some(aggregate) => aggregate,
        None => element().item(true),
    };
    let column_naming = match arguments.choice("column_naming", COLUMN_NAMING, "auto")? {
        "combine" => PivotColumnNaming::Combine,
        _ => PivotColumnNaming::Auto,
    };
    let separator = arguments
        .string("separator")?
        .unwrap_or_else(|| "_".to_owned());
    Ok(frame.pivot(
        on,
        on_columns,
        index,
        values,
        aggregate,
        arguments.flag("maintain_order", false)?,
        separator.into(),
        column_naming,
    ))
}

/// The largest value of each column, which Polars plans as a null of the dtype for a column it takes
/// no largest of. Each of the ten aggregates is built as Python's `LazyFrame` method builds it, on
/// the table with its column of height (`_height_preserving`), so that a table of no columns gives
/// the one row Python gives it, where the native method gives it as many rows as it had, or none.
pub(super) fn frame_max(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::max))
}

pub(super) fn frame_min(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::min))
}

pub(super) fn frame_mean(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::mean))
}

pub(super) fn frame_median(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::median))
}

pub(super) fn frame_sum(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::sum))
}

pub(super) fn frame_null_count(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::null_count))
}

pub(super) fn frame_count(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::count))
}

pub(super) fn frame_std(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let ddof = ddof(arguments)?;
    Ok(height_preserving(frame, |frame| frame.std(ddof)))
}

pub(super) fn frame_var(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let ddof = ddof(arguments)?;
    Ok(height_preserving(frame, |frame| frame.var(ddof)))
}

/// The quantile of each column, whose share is one expression, as Python's `quantile` takes a number or an
/// expression.
pub(super) fn frame_quantile(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let share = arguments.required_expression("quantile")?;
    let method = quantile_method(arguments)?;
    Ok(height_preserving(frame, |frame| {
        frame.quantile(share, method)
    }))
}
