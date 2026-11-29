//! Pins the populated and empty fixtures for comparisons of a selected expression.

use dageist_catalog::allowed::Representative;
use polars::prelude::{DataType, Expr};

use super::sample::Frames;

#[path = "../tables/oracle.rs"]
mod raw;

pub(super) use raw::{Seen, see};

/// `expr` selected on a table whose column `a` has the dtype `receiver` and
/// whose column `b` has the dtype `argument`.
pub(super) fn selected(receiver: Representative, argument: Representative, expr: Expr) -> Seen {
    let frames = Frames::new(receiver, argument, &DataType::Int64);
    see(&frames.rows, &frames.empty, |frame| {
        frame.select([expr.clone()])
    })
}
