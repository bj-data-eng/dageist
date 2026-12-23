//! Builders of the steps that take a second table, but `join`, which is built beside the other
//! steps of a frame.

use super::super::{Arguments, BuildError, backend_error};
use super::reading::required_columns;
use polars::prelude::LazyFrame;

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
