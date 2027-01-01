//! The windows of `Expr.rolling`, which a call of an expression makes: one for each row, and in
//! the receiver of another `rolling`, one for each row in each window of that one.
//!
//! Polars checks the sign and the unit of the `period` where the call stands on a whole table. On
//! groups, which is in a group, a window, a body and the receiver of another `rolling`, it checks
//! neither: a window of a negative period, or of none, can end before it begins, and its length
//! wraps to billions or Polars panics. So each call is read here, from its arguments, and the
//! module doc of [`window_size`](crate::window_size) says which are held back.

use polars::prelude::{DataFrame, Duration, Series};
use serde_json::Value;

use super::{EXPRESSION, NEAR_THE_END, ROLLING, Read, ends, read_duration, space};
use crate::bodies::{self, BodyKind};
use crate::range_size::{self, Tables};

/// The step whose predicates are evaluated on the pairs of rows of two tables, where a column can
/// carry the suffix of the other table.
const PAIRING: &str = "LazyFrame.join_where";

/// Whether Polars expands the `index_column` `name` into the columns that it matches.
fn is_pattern(name: &str) -> bool {
    name == "*" || (name.starts_with('^') && name.ends_with('$'))
}

/// What the calls of `Expr.rolling` of a document come to on its tables.
pub(super) struct Windows {
    /// The windows that the calls make together, a call in a body counted as one outside it.
    pub(super) made: u128,
    /// The rows that each call outside a body makes a window for, which is also the most that a
    /// window of it holds.
    pub(super) rows: u128,
    /// The rows that the windows of the calls hold together at most, a call in a body counted
    /// once for each of its runs ([`bodies`]).
    pub(super) held: u128,
}

/// Whether the call `entry` can make Polars compute the windows of an `Expr.rolling` of its
/// document on groups, where it checks no `period`.
fn computes_on_groups(entry: &str) -> bool {
    // Every step that groups by keys or by windows of an index begins with one of the first two,
    // and a `join_where` is taken as on groups too, which holds more.
    entry.starts_with("LazyFrame.group_by")
        || BodyKind::of(entry).is_some()
        || matches!(
            entry,
            ROLLING
                | PAIRING
                | "LazyFrame.pivot"
                | "Expr.over"
                | "Expr.cumulative_eval"
                | "Expr.struct.eval"
                | "Expr.struct.with_fields"
                | "polars.element"
                | "polars.field"
        )
}

/// Every call of `Expr.rolling` that is a method of an expression in `value`: its arguments, and
/// the number of calls of `Expr.rolling` in whose receiver it is, `outer` of them around `value`.
fn calls_of<'a>(value: &'a Value, outer: u32, found: &mut Vec<(&'a Value, u32)>) {
    let rolls = |method: &Value| method.get("entry").and_then(Value::as_str) == Some(EXPRESSION);
    match value {
        Value::Object(map) => {
            let (Some(root), Some(methods)) = (
                map.get("root"),
                map.get("methods").and_then(Value::as_array),
            ) else {
                map.values().for_each(|item| calls_of(item, outer, found));
                return;
            };
            // The receiver of a `rolling` is the root and every method before it.
            let mut after = methods
                .iter()
                .map(|method| u32::from(rolls(method)))
                .sum::<u32>();
            calls_of(root, outer.saturating_add(after), found);
            for method in methods {
                if rolls(method) {
                    after -= 1;
                    let arguments = method.get("arguments").unwrap_or(&Value::Null);
                    found.push((arguments, outer.saturating_add(after)));
                }
                calls_of(method, outer.saturating_add(after), found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| calls_of(item, outer, found)),
        _ => {}
    }
}

/// Whether a call of `Expr.rolling` makes its windows, or Polars refuses it first.
#[derive(PartialEq, Eq)]
enum Call {
    Refused,
    /// A window for each row, once for each of this many indexes: one for a column, and each
    /// column of a table for a pattern.
    AWindowForEachRow(u128),
}

/// Where a call of `Expr.rolling` stands, which says how its index is read.
#[derive(Clone, Copy)]
struct Stands {
    /// Whether Polars computes its windows on a whole table.
    whole_table: bool,
    /// Whether the document is a `join_where`.
    pairing: bool,
    /// Whether it stands in a body of a list, an array or a cumulative evaluation.
    in_a_body: bool,
}

/// What the call of `Expr.rolling` given `arguments` does on `tables` where it `stands`; `None`
/// where it is held back.
fn checked(arguments: &Value, tables: &[&DataFrame], stands: Stands) -> Option<Call> {
    let Stands {
        whole_table,
        pairing,
        in_a_body,
    } = stands;
    let [Value::String(name)] = arguments
        .get("index_column")?
        .get("columns")?
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    // A pattern is counted as matching every column of a table, so that each column is read as the
    // index. Which columns it matches in a `join_where` or a body is not read.
    let pattern = is_pattern(name);
    if pattern && (pairing || in_a_body) {
        return None;
    }
    // A string that is no duration is refused as the call is built, before any window is made.
    let duration = |argument: &Value| -> Option<Option<Duration>> {
        match read_duration(argument.get("duration")?.as_str()?) {
            Read::Duration(duration) => Some(Some(duration)),
            Read::Refused => Some(None),
            Read::TooLarge => None,
        }
    };
    let Some(period) = duration(arguments.get("period")?)? else {
        return Some(Call::Refused);
    };
    // With no `offset` it is the negated `period`, which reaches as far.
    let offset = match arguments.get("offset") {
        None => period,
        Some(offset) => match duration(offset)? {
            Some(offset) => offset,
            None => return Some(Call::Refused),
        },
    };
    let closed = match arguments.get("closed") {
        None => "right",
        Some(closed) => closed.get("choice")?.as_str()?,
    };
    let mut named = false;
    let mut made = Call::Refused;
    let indexes = tables.iter().flat_map(|table| {
        if pattern {
            table.columns().iter().collect()
        } else {
            table.column(name).ok().into_iter().collect::<Vec<_>>()
        }
    });
    for column in indexes {
        named = true;
        let index = column.as_materialized_series();
        let Some(space) = space(EXPRESSION, index.dtype()) else {
            continue;
        };
        ends(index, space).ok()?;
        // What Polars refuses on a whole table before it makes a window.
        if whole_table
            && (period.negative()
                || period.is_zero()
                || space.refuses(&period)
                || space.refuses(&offset))
        {
            continue;
        }
        let unit = space.unit();
        // A period of no time in the unit of the index: zero, or a part of one unit.
        let empty = period.duration(unit) == 0;
        if !whole_table && (period.negative() || empty) {
            return None;
        }
        // A part of one unit passes the check of a whole table, where windows closed on neither
        // side still end before they begin.
        if empty && !matches!(closed, "left" | "right" | "both") {
            return None;
        }
        let reach = |duration: &Duration| i128::from(duration.nte_duration(unit));
        if reach(&period).saturating_add(reach(&offset)) >= NEAR_THE_END {
            return None;
        }
        let widest = tables.iter().map(|table| table.width() as u128).max();
        let sets = if pattern { widest.unwrap_or(0) } else { 1 };
        made = Call::AWindowForEachRow(sets);
    }
    if !named && pairing {
        return None;
    }
    // In a body, `''` is the element, over whose values Polars makes windows, and what another name
    // that no table holds is there is not read.
    if in_a_body && (name.is_empty() || !named) {
        return None;
    }
    Some(made)
}

/// The windows of the calls of `Expr.rolling` of the document whose fragments are `read` and whose
/// calls are `found`, on `tables`; `None` where the document is held back.
pub(super) fn windows(
    read: &[Value],
    found: &[(&str, &Value)],
    tables: &[&DataFrame],
    lists: &[&Series],
) -> Option<Windows> {
    let named = found
        .iter()
        .filter(|(entry, _)| *entry == EXPRESSION)
        .count();
    let none = Windows {
        made: 0,
        rows: 0,
        held: 0,
    };
    if named == 0 {
        return Some(none);
    }
    // A query that starts elsewhere than on the working table reads rows that are not known.
    if read.iter().any(|parsed| parsed.get("start").is_some()) {
        return None;
    }
    let rows = range_size::pairs_of_rows(found, tables).unwrap_or_else(|| {
        tables
            .iter()
            .map(|table| table.height() as u128)
            .max()
            .unwrap_or(0)
    });
    let sizes = Tables::of(tables, lists).paired(found);
    let placed = bodies::placed(read, sizes);
    // A table of no rows makes no window outside a body, in which a literal list has values.
    if rows == 0 && !placed.iter().any(|call| call.in_a_body) {
        return Some(none);
    }
    let mut calls = Vec::new();
    read.iter()
        .for_each(|parsed| calls_of(parsed, 0, &mut calls));
    // A call that is no method of an expression is one the guard does not read.
    if calls.len() != named {
        return None;
    }
    let on_groups = found.iter().any(|(entry, _)| computes_on_groups(entry));
    let pairing = found.iter().any(|(entry, _)| *entry == PAIRING);
    let mut made = 0_u128;
    let mut held = 0_u128;
    // Polars expands the expression that holds a pattern, the other calls in it too.
    let mut expanded = 1_u128;
    for (arguments, receivers) in calls {
        let call = bodies::of(&placed, arguments)?;
        let stands = Stands {
            whole_table: !on_groups && receivers == 0,
            pairing,
            in_a_body: call.in_a_body,
        };
        let Call::AWindowForEachRow(sets) = checked(arguments, tables, stands)? else {
            continue;
        };
        expanded = expanded.saturating_mul(sets);
        let windows = rows.saturating_pow(receivers.saturating_add(1));
        made = made.saturating_add(windows);
        held = held.saturating_add(if call.in_a_body {
            // One window for each value of a run, of at most as many values, for each element of
            // the tables in each run.
            let runs = call.runs?;
            sizes
                .elements
                .saturating_mul(runs.times)
                .saturating_mul(runs.values.saturating_pow(receivers.saturating_add(1)))
        } else {
            windows.saturating_mul(rows)
        });
    }
    Some(Windows {
        made: made.saturating_mul(expanded),
        rows,
        held: held.saturating_mul(expanded),
    })
}
