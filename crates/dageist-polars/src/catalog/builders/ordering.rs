//! Builders of the methods that order, slice, gather and look up the values of an expression.

#[cfg(feature = "test-util")]
use super::super::Argument;
use super::super::{Arguments, BuildError, backend_error};
use super::reading::{
    Size, index, optional_seed, per_item_booleans, predicates_and_constraints, sampling,
};
use dageist_catalog::choices::{MAPPING_STRATEGY, NULL_BEHAVIOR, RANK_METHOD, SEARCH_SIDE};
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{
    DataType, Expr, NULL, RankMethod, RankOptions, SearchSortedSide, SortMultipleOptions,
    SortOptions, WindowMapping, all_horizontal, lit,
};
use polars::series::ops::NullBehavior;
use polars_plan::plans::AExprSorted;

pub(super) fn shift(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = arguments.expression("n")?.unwrap_or_else(|| lit(1));
    Ok(match arguments.expression("fill_value")? {
        Some(fill_value) => expr.shift_and_fill(n, fill_value),
        None => expr.shift(n),
    })
}

/// Python's `Expr.set_sorted`, which passes both Booleans to Polars as the bools it is given and
/// sets no more than a claim that Polars does not check: the values, their dtype and their count
/// are those of what it follows.
pub(super) fn set_sorted(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let claim = AExprSorted::default()
        .with_desc(Some(arguments.boolean("descending", false)?))
        .with_nulls_last(Some(arguments.boolean("nulls_last", false)?));
    Ok(expr.set_sorted_flag(claim))
}

/// Python's `Expr.shuffle`, which passes its seed on as a `u64`, or `None`: the values of what it
/// follows in another order, which a seed fixes.
pub(super) fn shuffle(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.shuffle(optional_seed(arguments)?))
}

/// Python's `Expr.sample`: some of the values it follows, a count of them or a fraction, at random,
/// which a seed fixes. A call given neither takes one value, and one given both is refused in
/// Python's words.
pub(super) fn sample(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    // The last backstop of the tests, which holds a sample with replacement to what they ask.
    #[cfg(feature = "test-util")]
    super::super::refusals::sample_with_replacement(
        !matches!(
            arguments.get("with_replacement"),
            None | Some(Argument::Boolean(None | Some(false)))
        ),
        arguments.get("n").and_then(|argument| match argument {
            Argument::Expression(held) => Some(held),
            _ => None,
        }),
        arguments
            .get("fraction")
            .and_then(|argument| match argument {
                Argument::Expression(held) => Some(held),
                _ => None,
            }),
    )?;
    let drawn = sampling(arguments)?;
    Ok(match drawn.size {
        Size::Count(n) => expr.sample_n(n, drawn.with_replacement, drawn.shuffle, drawn.seed),
        Size::Float(fraction) => {
            expr.sample_frac(fraction, drawn.with_replacement, drawn.shuffle, drawn.seed)
        }
    })
}

pub(super) fn sort_values(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.sort(SortOptions {
        descending: arguments.boolean("descending", false)?,
        nulls_last: arguments.boolean("nulls_last", false)?,
        multithreaded: true,
        maintain_order: false,
        limit: None,
    }))
}

pub(super) fn arg_sort(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.arg_sort(
        arguments.boolean("descending", false)?,
        arguments.boolean("nulls_last", false)?,
    ))
}

pub(super) fn sort_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.get("by").is_none() {
        return Err(BuildError::Missing {
            parameter: "by".into(),
        });
    }
    let mut by = arguments.expressions("by")?;
    by.extend(arguments.expressions("more_by")?);
    let options = SortMultipleOptions {
        descending: per_item_booleans(arguments, "descending", by.len(), false)?,
        nulls_last: per_item_booleans(arguments, "nulls_last", by.len(), false)?,
        maintain_order: arguments.boolean("maintain_order", false)?,
        multithreaded: arguments.boolean("multithreaded", true)?,
        limit: None,
    };
    Ok(expr.sort_by(by, options))
}

pub(super) fn diff(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = arguments.expression("n")?.unwrap_or_else(|| lit(1));
    let null_behavior = match arguments.choice("null_behavior", NULL_BEHAVIOR, "ignore")? {
        "drop" => NullBehavior::Drop,
        _ => NullBehavior::Ignore,
    };
    Ok(expr.diff(n, null_behavior))
}

pub(super) fn pct_change(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = arguments.expression("n")?.unwrap_or_else(|| lit(1));
    Ok(expr.pct_change(n))
}

pub(super) fn rank(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let method = match arguments.choice("method", RANK_METHOD, "average")? {
        "min" => RankMethod::Min,
        "max" => RankMethod::Max,
        "dense" => RankMethod::Dense,
        "ordinal" => RankMethod::Ordinal,
        "random" => RankMethod::Random,
        _ => RankMethod::Average,
    };
    let seed = optional_seed(arguments)?;
    let options = RankOptions {
        method,
        descending: arguments.boolean("descending", false)?,
    };
    Ok(expr.rank(options, seed))
}

/// The count of values a method that slices a column takes, as Python passes it on: an
/// expression that is an integer literal or another one, and 10 where it is not given.
fn count_or_default(
    arguments: &Arguments,
    parameter: &'static str,
    default: i32,
) -> Result<Expr, BuildError> {
    Ok(arguments
        .expression(parameter)?
        .unwrap_or_else(|| lit(default)))
}

pub(super) fn head(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.slice(lit(0), count_or_default(arguments, "n", 10)?))
}

/// Python takes `tail` of an expression as a slice that starts as many values before the end as
/// the count is, which it makes an unsigned count signed to negate.
pub(super) fn tail(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = count_or_default(arguments, "n", 10)?;
    let offset = -n
        .clone()
        .cast_with_options(DataType::Int64, CastOptions::Overflowing);
    Ok(expr.slice(offset, n))
}

pub(super) fn slice(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(offset) = arguments.expression("offset")? else {
        return Err(BuildError::Missing {
            parameter: "offset".into(),
        });
    };
    let length = arguments.expression("length")?.unwrap_or_else(|| lit(NULL));
    Ok(expr.slice(offset, length))
}

pub(super) fn top_k(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.top_k(count_or_default(arguments, "k", 5)?))
}

pub(super) fn bottom_k(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.bottom_k(count_or_default(arguments, "k", 5)?))
}

/// The keys `top_k_by`, `bottom_k_by` and the steps `top_k` and `bottom_k` rank by, and whether
/// each ranks the other way: one Boolean is the Boolean of every key, as Python's `extend_bool`
/// makes it.
pub(super) fn ranked_by(arguments: &Arguments) -> Result<(Vec<Expr>, Vec<bool>), BuildError> {
    if arguments.get("by").is_none() {
        return Err(BuildError::Missing {
            parameter: "by".into(),
        });
    }
    let by = arguments.expressions("by")?;
    let reverse = per_item_booleans(arguments, "reverse", by.len(), false)?;
    Ok((by, reverse))
}

pub(super) fn top_k_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (by, reverse) = ranked_by(arguments)?;
    Ok(expr.top_k_by(count_or_default(arguments, "k", 5)?, by, reverse))
}

pub(super) fn bottom_k_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (by, reverse) = ranked_by(arguments)?;
    Ok(expr.bottom_k_by(count_or_default(arguments, "k", 5)?, by, reverse))
}

/// The row of the first value that is the element, which is one value.
pub(super) fn index_of(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.index_of(arguments.required_expression("element")?))
}

pub(super) fn gather_every(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.get("n").is_none() {
        return Err(BuildError::Missing {
            parameter: "n".into(),
        });
    }
    Ok(expr.gather_every(index(arguments, "n", 0)?, index(arguments, "offset", 0)?))
}

pub(super) fn gather(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(indices) = arguments.expression("indices")? else {
        return Err(BuildError::Missing {
            parameter: "indices".into(),
        });
    };
    Ok(expr.gather(indices, arguments.boolean("null_on_oob", false)?))
}

/// The value at one index, as `Expr.get` of Python builds it: its index is read as an expression, a
/// numeric literal written alone as a literal, and `null_on_oob` is passed on as it is.
pub(super) fn get(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(index) = arguments.expression("index")? else {
        return Err(BuildError::Missing {
            parameter: "index".into(),
        });
    };
    Ok(expr.get(index, arguments.boolean("null_on_oob", false)?))
}

pub(super) fn arg_unique(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.arg_unique())
}

pub(super) fn unique(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.boolean("maintain_order", false)? {
        expr.unique_stable()
    } else {
        expr.unique()
    })
}

pub(super) fn mode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.mode(arguments.boolean("maintain_order", false)?))
}

pub(super) fn unique_counts(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.unique_counts())
}

pub(super) fn implode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.implode(arguments.boolean("maintain_order", true)?))
}

/// Python makes one predicate of the several it is given, which hold all together, and of each
/// constraint a comparison of the column with the value.
pub(super) fn expr_filter(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    match predicates.len() {
        0 => Err(BuildError::Missing {
            parameter: "predicates".into(),
        }),
        1 => Ok(expr.filter(predicates.remove(0))),
        _ => Ok(expr.filter(all_horizontal(&predicates).map_err(backend_error)?)),
    }
}

pub(super) fn is_in(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(other) = arguments.expression("other")? else {
        return Err(BuildError::Missing {
            parameter: "other".into(),
        });
    };
    Ok(expr.is_in(other, arguments.boolean("nulls_equal", false)?))
}

pub(super) fn search_sorted(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(element) = arguments.expression("element")? else {
        return Err(BuildError::Missing {
            parameter: "element".into(),
        });
    };
    let side = match arguments.choice("side", SEARCH_SIDE, "any")? {
        "left" => SearchSortedSide::Left,
        "right" => SearchSortedSide::Right,
        _ => SearchSortedSide::Any,
    };
    Ok(expr.search_sorted(element, side, arguments.boolean("descending", false)?))
}

pub(super) fn over(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    // As in Python, `*more_exprs` extends `partition_by` and has no effect without it.
    let partition_by = match arguments.get("partition_by") {
        None => None,
        Some(_) => {
            let mut partition_by = arguments.expressions("partition_by")?;
            partition_by.extend(arguments.expressions("more_exprs")?);
            Some(partition_by)
        }
    };
    let order_by = match arguments.get("order_by") {
        None => None,
        Some(_) => Some((
            arguments.expressions("order_by")?,
            SortOptions {
                descending: arguments.boolean("descending", false)?,
                nulls_last: arguments.boolean("nulls_last", false)?,
                maintain_order: true,
                ..SortOptions::default()
            },
        )),
    };
    let mapping = match arguments.choice("mapping_strategy", MAPPING_STRATEGY, "group_to_rows")? {
        "join" => WindowMapping::Join,
        "explode" => WindowMapping::Explode,
        _ => WindowMapping::GroupsToRows,
    };
    expr.over_with_options(partition_by, order_by, mapping)
        .map_err(backend_error)
}
