//! Builders of the steps that put several tables together, as Python Polars builds `concat`.

use super::super::{Arguments, BuildError, backend_error};
use super::reading::{optional_boolean, refused};
use crate::execution::own_plan;
use dageist_catalog::choices::CONCAT_HOW;
use polars::prelude::{
    HConcatOptions, LazyFrame, UnionArgs, concat, concat_lf_diagonal, concat_lf_horizontal,
};

/// The table of the step and the tables of `items` put together, as Python builds `concat` of a
/// list whose first item is that table. A list of one table is that table as it is, whatever the
/// options. Python refuses `strict=False` for `horizontal` and any `strict` for
/// `horizontal_extend`, and warns of the others.
pub(super) fn concat_tables(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let others = arguments.tables("items")?;
    if others.is_empty() {
        return Ok(frame);
    }
    let how = arguments.choice("how", CONCAT_HOW, "vertical")?;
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
    // Polars gives the result the cached arenas of its first table, which a schema resolution that
    // fails leaves unusable, so that the table of the step gets a plan of its own.
    let mut tables = Vec::with_capacity(others.len() + 1);
    tables.push(own_plan(frame));
    tables.extend(others);
    let parallel = arguments.boolean("parallel", true)?;
    let union = |to_supertypes| {
        Ok::<_, BuildError>(UnionArgs {
            rechunk: arguments.boolean("rechunk", false)?,
            parallel,
            to_supertypes,
            maintain_order: true,
            ..Default::default()
        })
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
        "vertical" => concat(&tables, union(false)?),
        "vertical_relaxed" => concat(&tables, union(true)?),
        "diagonal" => concat_lf_diagonal(&tables, union(false)?),
        "diagonal_relaxed" => concat_lf_diagonal(&tables, union(true)?),
        "horizontal" => horizontal(true),
        _ => horizontal(false),
    }
    .map_err(backend_error)
}
