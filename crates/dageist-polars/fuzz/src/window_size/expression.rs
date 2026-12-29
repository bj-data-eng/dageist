//! The windows of `Expr.rolling`, which a call of an expression makes: one for each row, and in
//! the receiver of another `rolling`, one for each row in each window of that one.
//!
//! Polars checks the sign and the unit of the `period` where the call stands on a whole table. On
//! groups, which is in a group, a window, a body and the receiver of another `rolling`, it checks
//! neither: a window of a negative period, or of none, can end before it begins, and its length
//! wraps to billions or Polars panics. So each call is read here, from its arguments, and the
//! module doc of [`window_size`](crate::window_size) says which are held back.

use polars::prelude::{DataFrame, Duration};
use serde_json::Value;

use super::{EXPRESSION, NEAR_THE_END, ROLLING, Read, ends, read_duration, space};
use crate::range_size::{self, EVALUATES_ELEMENTS};

/// The step whose predicates are evaluated on the pairs of rows of two tables, where a column can
/// carry the suffix of the other table.
const PAIRING: &str = "LazyFrame.join_where";

/// What the calls of `Expr.rolling` of a document come to on its tables.
pub(super) struct Windows {
    /// The windows that the calls make together.
    pub(super) made: u128,
    /// The rows that each call makes a window for, which is also the most that a window holds.
    pub(super) rows: u128,
}

/// Whether the call `entry` can make Polars compute the windows of an `Expr.rolling` of its
/// document on groups, where it checks no `period`.
fn computes_on_groups(entry: &str) -> bool {
    // Every step that groups by keys or by windows of an index begins with one of the first two,
    // and a `join_where` is taken as on groups too, which holds more.
    entry.starts_with("LazyFrame.group_by")
        || EVALUATES_ELEMENTS.contains(&entry)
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
    AWindowForEachRow,
}

/// What the call of `Expr.rolling` given `arguments` does on `tables`, where `whole_table` says
/// that Polars computes its windows on a whole table and `pairing` that the document is a
/// `join_where`; `None` where it is held back.
fn checked(
    arguments: &Value,
    tables: &[&DataFrame],
    whole_table: bool,
    pairing: bool,
) -> Option<Call> {
    let [Value::String(name)] = arguments
        .get("index_column")?
        .get("columns")?
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    // A selector reads columns that no table holds by its name.
    if name == "*" || (name.starts_with('^') && name.ends_with('$')) {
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
    for column in tables.iter().filter_map(|table| table.column(name).ok()) {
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
        made = Call::AWindowForEachRow;
    }
    if !named && pairing {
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
) -> Option<Windows> {
    let named = found
        .iter()
        .filter(|(entry, _)| *entry == EXPRESSION)
        .count();
    let none = Windows { made: 0, rows: 0 };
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
    if rows == 0 {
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
    for (arguments, receivers) in calls {
        let whole_table = !on_groups && receivers == 0;
        if checked(arguments, tables, whole_table, pairing)? == Call::AWindowForEachRow {
            made = made.saturating_add(rows.saturating_pow(receivers.saturating_add(1)));
        }
    }
    Some(Windows { made, rows })
}
