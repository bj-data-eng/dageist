//! The methods of the `list` and the `arr` namespaces that take no expression argument apart from
//! a body, built as Python Polars 2.2.0 builds them: the ones that Python gives to Rust directly
//! are the namespace's own, and the rest are an evaluation of a method of one list's elements, over
//! `element()`: `item`, `n_unique`, `any`, `all`, `reverse` of a list and `unique`; `first` and
//! `last` are the value at the first and the last index, which is a null where a list is empty.
//! `explode` of each namespace is the native explode, with the two Booleans Python passes on.

use polars::prelude::{ExplodeOptions, Expr, PlSmallStr, SortOptions, element, lit};

use super::{Arguments, BuildError, builders::aggregates::ddof};

type Built = Result<Expr, BuildError>;

fn sorted(arguments: &Arguments) -> Result<SortOptions, BuildError> {
    Ok(SortOptions {
        descending: arguments.boolean("descending", false)?,
        nulls_last: arguments.boolean("nulls_last", false)?,
        multithreaded: true,
        maintain_order: false,
        limit: None,
    })
}

/// The elements of one list, each different one once, as `unique` is built.
fn unique_elements(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.boolean("maintain_order", false)? {
        element().unique_stable()
    } else {
        element().unique()
    })
}

pub(super) fn list_len(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().len())
}

pub(super) fn list_sum(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().sum())
}

pub(super) fn list_mean(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().mean())
}

pub(super) fn list_median(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().median())
}

pub(super) fn list_min(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().min())
}

pub(super) fn list_max(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().max())
}

pub(super) fn list_arg_max(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().arg_max())
}

pub(super) fn list_arg_min(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().arg_min())
}

pub(super) fn list_std(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().std(ddof(arguments)?))
}

pub(super) fn list_var(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().var(ddof(arguments)?))
}

pub(super) fn list_sort(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().sort(sorted(arguments)?))
}

pub(super) fn list_first(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().first())
}

pub(super) fn list_last(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().last())
}

/// Python's `Expr.list.item` is the evaluation of `element().item()` over each sub-list.
pub(super) fn list_item(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .agg(element().item(arguments.boolean("allow_empty", false)?)))
}

pub(super) fn list_n_unique(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().agg(element().n_unique()))
}

pub(super) fn list_any(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .agg(element().any(arguments.boolean("ignore_nulls", true)?)))
}

pub(super) fn list_all(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .agg(element().all(arguments.boolean("ignore_nulls", true)?)))
}

/// Python's `Expr.arr.eval` gives Polars the body it is given and `as_list`.
pub(super) fn arr_eval(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().eval(
        arguments.required_expression("expr")?,
        arguments.boolean("as_list", false)?,
    ))
}

/// Python's `Expr.arr.agg` gives Polars the body it is given.
pub(super) fn arr_agg(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().agg(arguments.required_expression("expr")?))
}

/// Python's `Expr.list.eval` gives Polars the body it is given. `parallel` is read by no engine of
/// Polars, so the step engine takes it as Python does and does nothing with it.
pub(super) fn list_eval(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().eval(arguments.required_expression("expr")?))
}

/// Python's `Expr.list.agg` gives Polars the body it is given.
pub(super) fn list_agg(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().agg(arguments.required_expression("expr")?))
}

/// Python's `Expr.list.filter` is the evaluation over each sub-list of `col("")`, the elements,
/// filtered by the predicate. Polars does not find that column in a predicate of `join_where`.
pub(super) fn list_filter(expr: Expr, arguments: &Arguments) -> Built {
    let elements = Expr::Column(PlSmallStr::EMPTY);
    Ok(expr
        .list()
        .eval(elements.filter(arguments.required_expression("predicate")?)))
}

pub(super) fn list_reverse(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().eval(element().reverse()))
}

pub(super) fn list_unique(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().eval(unique_elements(arguments)?))
}

pub(super) fn list_drop_nulls(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.list().drop_nulls())
}

/// Python's `Expr.arr.reverse` is the evaluation of `element().reverse()` over each array, which is
/// built as an array of the same width and not as a reversal of the column's own.
pub(super) fn arr_reverse(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().eval(element().reverse(), false))
}

/// What `empty_as_null` and `keep_nulls` say, as Python passes them to the native explode: an empty
/// list gives no value unless told to give a null, and a null list gives one null unless told not
/// to.
fn explode_options(arguments: &Arguments) -> Result<ExplodeOptions, BuildError> {
    Ok(ExplodeOptions {
        empty_as_null: arguments.boolean("empty_as_null", false)?,
        keep_nulls: arguments.boolean("keep_nulls", true)?,
    })
}

/// Python's `Expr.explode` and `Expr.list.explode` are one native call: the explode of the
/// expression, which Polars reads of a list, of an array and of a column that is neither alike.
pub(super) fn explode(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.explode(explode_options(arguments)?))
}

/// Python's `Expr.arr.explode` is the native explode of an array, a function of its own namespace
/// that refuses what is not an `Array`.
pub(super) fn arr_explode(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().explode(explode_options(arguments)?))
}

pub(super) fn arr_len(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().len())
}

pub(super) fn arr_sum(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().sum())
}

pub(super) fn arr_mean(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().mean())
}

pub(super) fn arr_median(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().median())
}

pub(super) fn arr_min(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().min())
}

pub(super) fn arr_max(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().max())
}

pub(super) fn arr_arg_max(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().arg_max())
}

pub(super) fn arr_arg_min(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().arg_min())
}

pub(super) fn arr_std(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().std(ddof(arguments)?))
}

pub(super) fn arr_var(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().var(ddof(arguments)?))
}

pub(super) fn arr_sort(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().sort(sorted(arguments)?))
}

pub(super) fn arr_first(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().get(lit(0_i64), true))
}

pub(super) fn arr_last(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().get(lit(-1_i64), true))
}

pub(super) fn arr_n_unique(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().agg(element().n_unique()))
}

pub(super) fn arr_any(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .arr()
        .agg(element().any(arguments.boolean("ignore_nulls", true)?)))
}

pub(super) fn arr_all(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .arr()
        .agg(element().all(arguments.boolean("ignore_nulls", true)?)))
}

pub(super) fn arr_unique(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().eval(unique_elements(arguments)?, true))
}

pub(super) fn arr_to_list(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.arr().to_list())
}
