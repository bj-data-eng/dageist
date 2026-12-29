//! The size of what `reshape` and `hist` make, read before Polars is asked of a case that holds
//! one.
//!
//! Each of them can make rows that no table holds, and Polars makes them before it refuses
//! anything. `hist` allocates its bins, `bin_count` of them, whatever the rows are. `reshape` of no
//! values gives the rows of its first dimension where a later dimension is zero, and as many
//! sub-arrays at each depth as the dimensions before the zero multiply to. A count or a dimension
//! of billions asks for memory the machine does not have. So the size of each such call is worked
//! out here, from the document and the tables it runs on, and the case is held back where it cannot
//! be bounded.
//!
//! # The rule
//!
//! A `reshape` makes values only where its dimensions hold a zero, are two or more and begin with
//! one that is not negative: the sum of the products of each leading part of the dimensions before
//! the zero, saturating. Without a zero Polars gives the values it is given, or refuses the call,
//! or panics before it makes an array, and a negative first dimension is read as the values divided
//! by the rest, which is none where there are none.
//!
//! A `hist` makes its `bin_count` bins, ten where it is given neither `bin_count` nor `bins`, and
//! one bin fewer than the items of a list of edges. Edges that are an expression give as many bins
//! as it has values less one, which the tables bound, unless the expression calls what makes a
//! value longer than its input, which is one the guard cannot bound.
//!
//! What the calls of a document make together, each evaluated once for each element of the tables
//! and connected lists, or for each pair of rows of a `join_where`, and more as
//! [`range_size::evaluations`] counts it, and times the windows that
//! [`window_size`](crate::window_size) adds for a dynamic grouping and for `Expr.rolling`, is held
//! to [`doc::MOST_SHAPED_VALUES`]. A call in a body is evaluated once for each of its runs too
//! ([`bodies`](crate::bodies)), and there a `hist` whose edges are an expression makes as many
//! bins as a list of the receiver holds values. A document of more than one step that holds a call
//! that makes values is held back, because a step before it can make any number of rows. A
//! dimension or a count that cannot be read is held back, as is a string that may name one of the
//! calls and cannot be read. A case that is held back is no cell to run, and `Case` makes it
//! unbuildable.
//!
//! The guards of the ranges for each row and of `repeat_by` count the rows that these calls make
//! beside those of the tables ([`rows_made`]).
//!
//! The guard asks Polars only to read the connected tables of a step.

use dageist_editor::document::{Document, Step};
use polars::prelude::{DataFrame, Series};
use serde_json::Value;

use crate::ask::Connected;
use crate::bodies;
use crate::doc::MOST_SHAPED_VALUES;
use crate::judge::{Case, Connections};
use crate::range_size::{self, DYNAMIC_GROUPS, MANY_EVALUATIONS, RANGES, Tables};
use crate::repeat_size::MAKES_LONGER;
use crate::sample::{fragments, is_one_step};
use crate::window_size;

/// The entry that gives values another shape.
const RESHAPE: &str = "Expr.reshape";

/// The entry that counts values in bins.
const HIST: &str = "Expr.hist";

/// The bins that `hist` makes where it is given neither `bin_count` nor `bins`.
const DEFAULT_BINS: u128 = 10;

/// The values a `reshape` given `arguments` makes beyond those it is given, or `None` where its
/// dimensions cannot be read. A call with no dimensions is one the builder refuses.
pub(crate) fn reshaped(arguments: &Value) -> Option<u128> {
    let Some(given) = arguments.get("dimensions") else {
        return Some(0);
    };
    let dimensions = given
        .get("list")?
        .as_array()?
        .iter()
        .map(|dimension| dimension.get("integer")?.as_i64())
        .collect::<Option<Vec<i64>>>()?;
    // A negative dimension after the first is refused at schema resolution, and a negative first
    // one is inferred, which of no values is zero.
    if dimensions.len() < 2 || dimensions[0] < 0 || !dimensions.contains(&0) {
        return Some(0);
    }
    let mut product = 1_u128;
    let mut made = 0_u128;
    for dimension in &dimensions[..dimensions.len() - 1] {
        product = product.saturating_mul(u128::from(dimension.unsigned_abs()));
        made = made.saturating_add(product);
    }
    Some(made)
}

/// Whether `value` holds a call that can make a value longer than what it is given.
fn may_be_longer(value: &Value) -> bool {
    let mut found = Vec::new();
    range_size::calls(value, &mut found);
    found.iter().any(|(entry, _)| {
        MAKES_LONGER.contains(entry) || RANGES.contains(entry) || *entry == "Expr.repeat_by"
    })
}

/// The bins a `hist` given `arguments` makes, or `None` where they cannot be read.
pub(crate) fn binned(arguments: &Value) -> Option<u128> {
    let edges = match arguments.get("bins") {
        None => None,
        Some(bins) => match bins.get("list") {
            Some(items) => Some((items.as_array()?.len() as u128).saturating_sub(1)),
            None if may_be_longer(bins) => return None,
            None => Some(0),
        },
    };
    let counted = match arguments.get("bin_count") {
        // A negative count is refused where the call is built.
        Some(count) => Some(u128::try_from(count.get("integer")?.as_i64()?).unwrap_or(0)),
        None => None,
    };
    Some(match (counted, edges) {
        (Some(count), Some(edges)) => count.max(edges),
        (Some(bins), None) | (None, Some(bins)) => bins,
        (None, None) => DEFAULT_BINS,
    })
}

/// The values each call of `reshape` and `hist` of `found` makes, or `None` where one cannot be
/// read.
fn made_by(found: &[(&str, &Value)]) -> Option<Vec<u128>> {
    found
        .iter()
        .filter_map(|(entry, arguments)| match *entry {
            RESHAPE => Some(reshaped(arguments)),
            HIST => Some(binned(arguments)),
            _ => None,
        })
        .collect()
}

/// The most rows, or elements of one value, that a call of `found` makes of its own, beyond what
/// the tables hold; `None` where a size cannot be read.
pub(crate) fn rows_made(found: &[(&str, &Value)]) -> Option<u128> {
    Some(made_by(found)?.into_iter().max().unwrap_or(0))
}

/// Whether `text` may name `reshape` or `hist`, which a string that cannot be read is held back
/// for: it holds one of their names, or a backslash followed by `u`, with which the document reader
/// decodes the name of an entry that this scan cannot.
fn may_name_a_shape(text: &str) -> bool {
    text.contains("reshape") || text.contains("hist") || text.contains("\\u")
}

/// Whether the document `text`, run on `tables` and with `lists` connected, calls `reshape` or
/// `hist` in a way that can make more values than the grids and the campaigns ask of Polars. It
/// asks no Polars.
#[must_use]
pub fn past_what_is_asked(text: &str, tables: &[&DataFrame], lists: &[&Series]) -> bool {
    let (read, unread) = fragments(text);
    if unread && may_name_a_shape(text) {
        return true;
    }
    let mut found = Vec::new();
    read.iter()
        .for_each(|parsed| range_size::calls(parsed, &mut found));
    let Some(made) = made_by(&found) else {
        return true;
    };
    if made.iter().all(|values| *values == 0) && !bins_in_a_body(&read) {
        return false;
    }
    if !is_one_step(text) {
        return true;
    }
    // A dynamic grouping and an `Expr.rolling` evaluate their expressions once for each window.
    let Some(windows) = window_size::evaluation_windows(&read, tables) else {
        return true;
    };
    let tables = Tables::of(tables, lists).paired(&found);
    let evaluations =
        range_size::evaluations(&found, &tables, &[&MANY_EVALUATIONS, &DYNAMIC_GROUPS])
            .saturating_mul(windows);
    let mut total = 0_u128;
    for call in bodies::placed(&read, tables) {
        let made = match call.entry {
            RESHAPE => reshaped(call.arguments),
            HIST => binned(call.arguments),
            _ => continue,
        };
        let (Some(mut made), Some(runs)) = (made, call.runs) else {
            return true;
        };
        // In a body, edges that are an expression are as many as a list of its receiver holds.
        if call.in_a_body && call.entry == HIST && is_binned_by_an_expression(call.arguments) {
            made = made.max(runs.values);
        }
        total = total.saturating_add(made.saturating_mul(runs.times));
    }
    total.saturating_mul(evaluations) > MOST_SHAPED_VALUES
}

/// Whether the edges of a `hist` given `arguments` are an expression.
fn is_binned_by_an_expression(arguments: &Value) -> bool {
    arguments
        .get("bins")
        .is_some_and(|bins| bins.get("list").is_none())
}

/// Whether a `hist` whose edges are an expression stands in a body in the fragments `read`.
fn bins_in_a_body(read: &[Value]) -> bool {
    bodies::placed(read, Tables::of(&[], &[]))
        .iter()
        .any(|call| {
            call.in_a_body && call.entry == HIST && is_binned_by_an_expression(call.arguments)
        })
}

/// The same for the document `text` of a case: the tables are the working one and each connected
/// one, and the lists those connected.
#[must_use]
pub fn of_connections(text: &str, working: &DataFrame, connections: &Connections) -> bool {
    range_size::on_connections(text, working, connections, past_what_is_asked)
}

/// The same for the document of `case`.
#[must_use]
pub fn of_case(case: &Case) -> bool {
    of_connections(&case.document.write(), &case.working, &case.connections)
}

/// Whether `step` holds a call of `reshape` or `hist` that makes values of its own, one in a body
/// whose edges are an expression, or one whose size cannot be read. The plan of several steps holds
/// every such step back, because a step before it can make any number of rows.
#[must_use]
pub fn makes_a_shape(step: &Step) -> bool {
    match Document::new(vec![step.clone()]) {
        Ok(document) => {
            let (read, unread) = fragments(&document.write());
            unread || holds_a_shape(&read)
        }
        Err(_) => may_name_a_shape(&format!("{step:?}")),
    }
}

/// Whether the fragments `read` of a document hold such a call, as [`makes_a_shape`] says.
fn holds_a_shape(read: &[Value]) -> bool {
    let mut found = Vec::new();
    read.iter()
        .for_each(|parsed| range_size::calls(parsed, &mut found));
    rows_made(&found).is_none_or(|rows| rows > 0) || bins_in_a_body(read)
}

/// The same for the one step `step`, run on `working` with `connected` as what it names. What the
/// step names that `connected` cannot give, or that cannot be read, holds it.
#[must_use]
pub fn past_what_is_asked_of_step(
    step: &Step,
    working: &DataFrame,
    connected: Connected<'_>,
) -> bool {
    makes_a_shape(step) && range_size::on_step(step, working, connected, past_what_is_asked)
}

#[cfg(test)]
#[path = "shape_size/tests.rs"]
mod tests;
