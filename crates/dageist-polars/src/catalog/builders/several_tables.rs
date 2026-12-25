//! Builders of the steps that put several tables together, as Python Polars builds `concat` and
//! `union`.

use super::super::{Arguments, BuildError, backend_error};
use super::reading::{optional_boolean, refused};
use crate::execution::own_plan;
use dageist_catalog::choices::CONCAT_HOW;
use polars::error::PolarsError;
use polars::prelude::{
    Expr, HConcatOptions, JoinCoalesce, JoinType, LazyFrame, MaintainOrderJoin, PlSmallStr,
    SortMultipleOptions, UnionArgs, col, concat, concat_lf_diagonal, concat_lf_horizontal,
};

/// Which function puts the tables together: `concat` keeps the order of the rows, and takes
/// `rechunk` and `parallel`; `union` asks no order of Polars.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Puts {
    Concat,
    Union,
}

/// The table of the step and the tables of `items` put together, as Python builds `concat` of a
/// list whose first item is that table.
pub(super) fn concat_tables(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    put_together(frame, arguments, Puts::Concat)
}

/// The table of the step and the tables of `items` put together, as Python builds `union` of a
/// list whose first item is that table: as `concat`, with no order of the rows asked of Polars, no
/// rechunk and the tables computed in parallel.
pub(super) fn union_tables(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    put_together(frame, arguments, Puts::Union)
}

/// A list of one table is that table as it is, whatever the options. An `align` word reads no
/// other option. Python refuses `strict=False` for `horizontal` and any `strict` for
/// `horizontal_extend`, and warns of the others.
fn put_together(
    frame: LazyFrame,
    arguments: &Arguments,
    puts: Puts,
) -> Result<LazyFrame, BuildError> {
    let others = arguments.tables("items")?;
    if others.is_empty() {
        return Ok(frame);
    }
    let how = arguments.choice("how", CONCAT_HOW, "vertical")?;
    // Polars gives the result the cached arenas of its first table, which a schema resolution that
    // fails leaves unusable, so that the table of the step gets a plan of its own.
    let mut tables = Vec::with_capacity(others.len() + 1);
    tables.push(own_plan(frame));
    tables.extend(others);
    if how.starts_with("align") {
        return aligned(tables, how, puts == Puts::Concat);
    }
    match (how, optional_boolean(arguments, "strict")?) {
        ("horizontal", Some(false)) => {
            return Err(refused(
                "`strict=False` is no longer supported for `how='horizontal'`. Use `how='horizontal_extend'` to pad shorter frames with `null`.",
            ));
        }
        ("horizontal_extend", Some(_)) => {
            return Err(refused(
                "`strict` cannot be used with `how='horizontal_extend'`",
            ));
        }
        _ => {}
    }
    let (rechunk, parallel) = match puts {
        Puts::Concat => (
            arguments.boolean("rechunk", false)?,
            arguments.boolean("parallel", true)?,
        ),
        Puts::Union => (false, true),
    };
    let union = |to_supertypes| UnionArgs {
        rechunk,
        parallel,
        to_supertypes,
        maintain_order: puts == Puts::Concat,
        ..Default::default()
    };
    let horizontal = |strict| {
        concat_lf_horizontal(
            &tables,
            HConcatOptions {
                parallel,
                strict,
                ..Default::default()
            },
        )
    };
    match how {
        "vertical" => concat(&tables, union(false)),
        "vertical_relaxed" => concat(&tables, union(true)),
        "diagonal" => concat_lf_diagonal(&tables, union(false)),
        "diagonal_relaxed" => concat_lf_diagonal(&tables, union(true)),
        "horizontal" => horizontal(true),
        _ => horizontal(false),
    }
    .map_err(backend_error)
}

/// The rows of `tables` aligned by the columns every table has, as Python builds `concat` with an
/// `align` word. Each table is joined with the next on those columns, which the join coalesces:
/// `full` and `inner` as a balanced tree, `left` and `right` as a chain. The rows are sorted by
/// those columns, and every column is selected in the order of its first appearance. A name is
/// read as `col` reads it, as Python's join and select read it. `ordered`, which `concat` is,
/// joins in the order of the right table and then the left and sorts stably, and `union` asks for
/// neither.
fn aligned(tables: Vec<LazyFrame>, how: &str, ordered: bool) -> Result<LazyFrame, BuildError> {
    let mut schemas = Vec::with_capacity(tables.len());
    let mut names: Vec<PlSmallStr> = Vec::new();
    for table in &tables {
        let schema = table.clone().collect_schema().map_err(backend_error)?;
        for name in schema.iter_names() {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        schemas.push(schema);
    }
    let common: Vec<Expr> = names
        .iter()
        .filter(|name| schemas.iter().all(|schema| schema.contains(name)))
        .map(|name| col(name.clone()))
        .collect();
    if common.is_empty() {
        return Err(backend_error(PolarsError::InvalidOperation(
            format!("'{how}' strategy requires at least one common column").into(),
        )));
    }
    let join_type = match how {
        "align_inner" => JoinType::Inner,
        "align_left" => JoinType::Left,
        "align_right" => JoinType::Right,
        _ => JoinType::Full,
    };
    let join = |first: LazyFrame, second: LazyFrame| {
        first
            .join_builder()
            .with(second)
            .on(&common)
            .how(join_type.clone())
            .coalesce(JoinCoalesce::CoalesceColumns)
            .maintain_order(if ordered {
                MaintainOrderJoin::RightLeft
            } else {
                MaintainOrderJoin::None
            })
            .finish()
            .map_err(backend_error)
    };
    let joined = if matches!(join_type, JoinType::Full | JoinType::Inner) {
        balanced(tables, &join)?
    } else {
        let mut tables = tables.into_iter();
        let first = tables.next().ok_or_else(no_table)?;
        tables.try_fold(first, join)?
    };
    let selected: Vec<Expr> = names.into_iter().map(col).collect();
    Ok(joined
        .sort_by_exprs(
            common,
            SortMultipleOptions::default().with_maintain_order(ordered),
        )
        .select(selected))
}

/// `tables` joined by `join` in a balanced tree, as Python's `reduce_balanced` pairs them: the
/// first half, rounded up, and then the rest.
fn balanced(
    mut tables: Vec<LazyFrame>,
    join: &impl Fn(LazyFrame, LazyFrame) -> Result<LazyFrame, BuildError>,
) -> Result<LazyFrame, BuildError> {
    if tables.len() == 1 {
        return tables.pop().ok_or_else(no_table);
    }
    let rest = tables.split_off(tables.len().div_ceil(2));
    join(balanced(tables, join)?, balanced(rest, join)?)
}

/// The refusal of Python for no table, which a `concat` of the table of the step never gives.
fn no_table() -> BuildError {
    refused("cannot concat empty list")
}
