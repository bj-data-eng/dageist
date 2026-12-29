//! The size of the lists of `repeat_by`, read before Polars is asked of a case that holds one.
//!
//! `repeat_by` gives each row a list of its value, as long as the count that row holds, and Polars
//! makes every list from the counts and refuses no size first: a count of billions asks for memory
//! the machine does not have. So the size of each such call is worked out here, from the document
//! and the tables it runs on, and the case is held back where it cannot be bounded. It shares the
//! reading of an operand with the guard of the ranges for each row
//! ([`range_size`](crate::range_size)).
//!
//! # The rule
//!
//! A call makes at most its greatest count, times the size of one value of what it follows, for
//! each row that evaluates it. It evaluates at most once for each element of the tables and
//! connected lists, their sub-lists and sub-arrays included, once for each pair of them where the
//! document holds a window, a pivot, or a rolling or dynamic group, and once more for each column
//! where the document holds a root that reads several columns, which Polars expands the call over,
//! or a step that runs an argument on each column, such as the value of `fill_null`. A join
//! evaluates its keys on both its tables, and a document that holds one counts twice as many, also
//! where `left_on` and `right_on` give the keys: the counts of the calls are multiplied here and
//! not added. A count of one call can be the values that another repeated, so the greatest counts
//! of the calls of a document are multiplied, and the product of the evaluations, those counts and
//! the largest size of one value is held to [`doc::MOST_REPEATED_VALUES`]. A `group_by_dynamic` and
//! the calls of `Expr.rolling` multiply the evaluations by their windows, as
//! [`window_size`](crate::window_size) counts them. A call in a body is evaluated once for each
//! of its runs ([`bodies`](crate::bodies)): the evaluations are multiplied by the most runs that
//! a call of `repeat_by` of the document has.
//!
//! A count is read only as one of these forms, and every other expression is one the guard cannot
//! read, as is a column that no table holds:
//!
//! - `polars.lit` with a `value` and at most a `dtype`, followed by nothing or by calls that keep a
//!   subset of its values;
//! - `polars.col` of exactly one name, followed by nothing or by those calls;
//! - `polars.len()`, `polars.date` and `polars.time`, as the guard of the ranges reads them;
//! - `sum` of one of the above, read as its greatest magnitude once for each element.
//!
//! A count that no `UInt32` holds, a negative one and a null make no value, for Polars refuses
//! the first two before it makes a value and gives a null list for the last. A count that no call
//! makes above zero makes no case held, whatever it follows.
//!
//! The size of one value is its characters for a string or a binary, the values of its elements for
//! a list or an array, those of its fields for a struct, and 1 for any other. It is read of a
//! literal and of a column named alone, followed by nothing, by calls that keep a subset of its
//! values or by `repeat_by`, whose count is multiplied. What another expression gives is taken to
//! be no larger than every element of the tables made of the largest value of them, once for each
//! call of the document, with the text of the document besides. A document that calls what can make
//! a value longer than its input, such as a padding, a replacement, a gather, a range or a repeat,
//! has no such bound.
//!
//! A document of more than one step that names `repeat_by` is held back, because a step before it
//! can make any number of rows. A string that cannot be read and may name it is held back. A case
//! that is held back is no cell to run, and `Case` makes it unbuildable.
//!
//! The guard asks Polars only to read the connected tables of a step.

use dageist_editor::document::Step;
use polars::prelude::{AnyValue, DataFrame, DataType, Series};
use serde_json::Value;

use crate::ask::Connected;
use crate::bodies;
use crate::doc::MOST_REPEATED_VALUES;
use crate::judge::{Case, Connections};
use crate::range_size::{self, DYNAMIC_GROUPS, JOINS, MANY_EVALUATIONS, RANGES, SUBSETS, Tables};
use crate::sample::{fragments, is_one_step, reads_one_column};
use crate::{shape_size, window_size};

/// The entry that repeats a value by a count.
const REPEAT: &str = "Expr.repeat_by";

/// The roots that a count is read of.
const READ_COUNTS: [&str; 5] = [
    "polars.col",
    "polars.date",
    "polars.len",
    "polars.lit",
    "polars.time",
];

/// The calls that can make a value longer than what they are given, besides the ranges for each
/// row and `repeat_by` itself, whose counts are multiplied.
pub(crate) const MAKES_LONGER: [&str; 19] = [
    "Expr.extend_constant",
    "Expr.gather",
    "Expr.list.gather",
    "Expr.list.sample",
    "Expr.sample",
    "Expr.str.pad_end",
    "Expr.str.pad_start",
    "Expr.str.replace",
    "Expr.str.replace_all",
    "Expr.str.replace_many",
    "Expr.str.zfill",
    "polars.date_range",
    "polars.datetime_range",
    "polars.int_range",
    "polars.linear_space",
    "polars.ones",
    "polars.repeat",
    "polars.time_range",
    "polars.zeros",
];

/// The characters that a numeric or temporal value has at most where it is read as a string.
const WRITTEN: u128 = 64;

/// The size of the largest value of `series`: its characters for a string or a binary, the values
/// of its elements for a list or an array, those of its fields for a struct, and 1 for any other.
fn size_of_one(series: &Series) -> u128 {
    let size = match series.dtype() {
        DataType::String => series.str().ok().map_or(WRITTEN, |strings| {
            strings.iter().flatten().map(str::len).max().unwrap_or(0) as u128
        }),
        DataType::Categorical(..) | DataType::Enum(..) => series
            .cast(&DataType::String)
            .map_or(WRITTEN, |strings| size_of_one(&strings)),
        DataType::Binary => series.binary().ok().map_or(WRITTEN, |bytes| {
            bytes.iter().flatten().map(<[u8]>::len).max().unwrap_or(0) as u128
        }),
        DataType::List(_) | DataType::Array(..) => series
            .iter()
            .filter_map(|value| match value {
                AnyValue::List(inner) | AnyValue::Array(inner, _) => {
                    Some((inner.len() as u128).saturating_mul(size_of_one(&inner)))
                }
                _ => None,
            })
            .max()
            .unwrap_or(0),
        DataType::Struct(_) => series.struct_().map_or(WRITTEN, |held| {
            held.fields_as_series()
                .iter()
                .fold(0_u128, |sum, field| sum.saturating_add(size_of_one(field)))
        }),
        _ => 1,
    };
    size.max(1)
}

/// The size of the value of the literal `polars.lit` given `arguments`, or `None` where it cannot
/// be read.
fn size_of_a_literal(arguments: &Value) -> Option<u128> {
    let value = arguments.get("value")?.as_object()?;
    let (kind, inner) = value.iter().next()?;
    let as_string = arguments
        .get("dtype")
        .and_then(|dtype| dtype.get("dtype"))
        .and_then(Value::as_str)
        .is_some_and(|word| word.contains("String"));
    Some(match (kind.as_str(), inner) {
        ("string", Value::String(text)) => (text.len() as u128).max(1),
        ("integer" | "float" | "boolean", _) if as_string => WRITTEN,
        ("integer" | "float" | "boolean", _) => 1,
        // The text of the list is no shorter than the values it holds are many.
        ("list", _) => (arguments.to_string().len() as u128).saturating_mul(WRITTEN),
        _ => return None,
    })
}

/// A call of `repeat_by` in a document: the root of its expression, the methods it follows and its
/// arguments.
struct Repeat<'a> {
    root: &'a Value,
    before: &'a [Value],
    arguments: &'a Value,
}

/// Every call of `repeat_by` that is a method of an expression in `value`.
fn repeats<'a>(value: &'a Value, found: &mut Vec<Repeat<'a>>) {
    match value {
        Value::Object(map) => {
            map.values().for_each(|item| repeats(item, found));
            let (Some(root), Some(methods)) = (
                map.get("root"),
                map.get("methods").and_then(Value::as_array),
            ) else {
                return;
            };
            for (at, method) in methods.iter().enumerate() {
                if method.get("entry").and_then(Value::as_str) == Some(REPEAT) {
                    found.push(Repeat {
                        root,
                        before: &methods[..at],
                        arguments: method.get("arguments").unwrap_or(&Value::Null),
                    });
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| repeats(item, found)),
        _ => {}
    }
}

/// The greatest number of values a call of `repeat_by` given `arguments` can give one row, or
/// `None` where its count cannot be read.
pub(crate) fn count_of(arguments: &Value, tables: &Tables<'_>) -> Option<u128> {
    let by = arguments.get("by")?;
    // A count that no `UInt32` holds is one Polars refuses before it makes a value.
    let most = i128::from(u32::MAX) + 1;
    let root = by.get("expression")?.get("root")?.get("entry")?.as_str()?;
    if !READ_COUNTS.contains(&root) {
        return None;
    }
    // A sum of what is read is read as its greatest magnitude, once for each element.
    let mut read = by.clone();
    let summed = read
        .get_mut("expression")
        .and_then(|expression| expression.get_mut("methods"))
        .and_then(Value::as_array_mut)
        .is_some_and(|methods| {
            let sum = methods
                .last()
                .and_then(|method| method.get("entry"))
                .and_then(Value::as_str)
                == Some("Expr.sum");
            if sum {
                methods.pop();
            }
            sum
        });
    let held = tables.read(&read)?;
    Some(match held.physical {
        None => 0,
        Some((low, high)) if summed => low
            .unsigned_abs()
            .max(high.unsigned_abs())
            .saturating_mul(tables.elements)
            .min(most.unsigned_abs()),
        Some((low, high)) if high < 0 || low >= most => 0,
        Some((_, high)) => high.min(most).unsigned_abs(),
    })
}

/// The largest size of one value that the call `repeat` follows, or `None` where it has no bound.
/// `gathered` is the bound of a value that is no literal and no column.
fn size_followed(repeat: &Repeat<'_>, tables: &Tables<'_>, gathered: Option<u128>) -> Option<u128> {
    // A `repeat_by` before this one repeats what it follows, which its count multiplies.
    let keeps_a_subset = repeat.before.iter().all(|method| {
        method
            .get("entry")
            .and_then(Value::as_str)
            .is_some_and(|entry| entry == REPEAT || SUBSETS.contains(&entry))
    });
    let entry = repeat.root.get("entry").and_then(Value::as_str);
    let arguments = repeat.root.get("arguments");
    match (entry, arguments) {
        (Some("polars.lit"), Some(arguments)) if keeps_a_subset => {
            size_of_a_literal(arguments).or(gathered)
        }
        (Some("polars.col"), Some(arguments)) if keeps_a_subset && reads_one_column(arguments) => {
            let name = arguments["name"]["columns"][0].as_str().unwrap_or_default();
            tables
                .frames
                .iter()
                .filter_map(|table| table.column(name).ok())
                .map(|column| size_of_one(column.as_materialized_series()))
                .max()
                .or(gathered)
        }
        _ => gathered,
    }
}

/// Whether `text` may name `repeat_by`, which a string that cannot be read is held back for: it
/// holds its name, or a backslash followed by `u`, with which the document reader decodes the name
/// of an entry that this scan cannot.
fn may_name_a_repeat(text: &str) -> bool {
    text.contains("repeat_by") || text.contains("\\u")
}

/// Whether the document `text`, run on `tables` and with `lists` connected, calls `repeat_by` in a
/// way that can make more values than the grids and the campaigns ask of Polars. It asks no
/// Polars.
#[must_use]
pub fn past_what_is_asked(text: &str, tables: &[&DataFrame], lists: &[&Series]) -> bool {
    let (read, unread) = fragments(text);
    if unread && may_name_a_repeat(text) {
        return true;
    }
    let mut found = Vec::new();
    read.iter()
        .for_each(|parsed| range_size::calls(parsed, &mut found));
    let named = found.iter().filter(|(entry, _)| *entry == REPEAT).count();
    if named == 0 {
        return false;
    }
    if !is_one_step(text) {
        return true;
    }
    let mut calls = Vec::new();
    read.iter().for_each(|parsed| repeats(parsed, &mut calls));
    // A call of `repeat_by` that is no method of an expression is one the guard does not read.
    if calls.len() != named {
        return true;
    }
    // A reshape or a histogram can give more rows, and more elements in one value, than the tables
    // hold.
    let Some(rows) = shape_size::rows_made(&found) else {
        return true;
    };
    // A dynamic grouping and an `Expr.rolling` evaluate their expressions once for each window.
    let Some(windows) = window_size::evaluation_windows(&read, tables) else {
        return true;
    };
    let tables = Tables::of(tables, lists).paired(&found).widened(rows);
    let mut evaluations =
        range_size::evaluations(&found, &tables, &[&MANY_EVALUATIONS, &DYNAMIC_GROUPS])
            .saturating_mul(windows);
    // `evaluations` doubles a join given `on`. A join by `left_on` and `right_on` has calls of its
    // own for each table, whose counts are multiplied below, so it is doubled here.
    if found
        .iter()
        .any(|(entry, arguments)| JOINS.contains(entry) && arguments.get("on").is_none())
    {
        evaluations = evaluations.saturating_mul(2);
    }
    let cell = tables
        .frames
        .iter()
        .flat_map(|table| table.columns())
        .map(|column| size_of_one(column.as_materialized_series()))
        .chain(lists.iter().map(|list| size_of_one(list)))
        .max()
        .unwrap_or(1);
    let gathered = (!found
        .iter()
        .any(|(entry, _)| MAKES_LONGER.contains(entry) || RANGES.contains(entry)))
    .then(|| {
        tables.elements.saturating_mul(
            cell.saturating_mul(found.len() as u128)
                .saturating_add(text.len() as u128),
        )
    });
    let placed = bodies::placed(&read, tables);
    let mut counts = 1_u128;
    let mut size = 0_u128;
    let mut times = 1_u128;
    for repeat in &calls {
        let Some(call) = bodies::of(&placed, repeat.arguments) else {
            return true;
        };
        let (Some(runs), Some(count)) =
            (call.runs, count_of(repeat.arguments, &call.tables(tables)))
        else {
            return true;
        };
        times = times.max(runs.times);
        if count == 0 {
            continue;
        }
        let Some(followed) = size_followed(repeat, &tables, gathered) else {
            return true;
        };
        counts = counts.saturating_mul(count);
        size = size.max(followed);
    }
    evaluations
        .saturating_mul(times)
        .saturating_mul(counts)
        .saturating_mul(size)
        > MOST_REPEATED_VALUES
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

/// Whether `step` names `repeat_by`. The plan of several steps holds every such step back, because
/// a step before it can make any number of rows.
#[must_use]
pub fn names_a_repeat(step: &Step) -> bool {
    range_size::names(step, &[REPEAT], may_name_a_repeat)
}

/// The same for the one step `step`, run on `working` with `connected` as what it names. What the
/// step names that `connected` cannot give, or that cannot be read, holds it.
#[must_use]
pub fn past_what_is_asked_of_step(
    step: &Step,
    working: &DataFrame,
    connected: Connected<'_>,
) -> bool {
    names_a_repeat(step) && range_size::on_step(step, working, connected, past_what_is_asked)
}

#[cfg(test)]
#[path = "repeat_size/tests.rs"]
mod tests;
