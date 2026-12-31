//! The size of what `rolling` and `group_by_dynamic` of a table and `Expr.rolling` make, read
//! before Polars is asked of a case that holds one.
//!
//! `rolling` makes one window for each row, so its windows hold at most the rows times the rows.
//! `group_by_dynamic` makes the windows that the span of the index, `every`, `period` and `offset`
//! say, however many rows there are. Its in-memory engine reserves memory for
//! `(span + period) / every` windows of a group before it makes the first, so that one row with a
//! long `period` and a short `every` asks for memory the machine does not have. Its streaming
//! engine does not return where `every` is zero, or zero in the time unit of the index, or where
//! the index is near the ends of `Int64`. So the size is worked out here, from the document and the
//! table it runs on, and the case is held back where it cannot be bounded.
//!
//! # The rule
//!
//! Where Polars refuses the step before it makes a window, the case is asked: an `index_column`
//! that is no column of the table, or of a dtype that the method does not take, a duration that is
//! no duration string, a duration of time units beside an integer index or of `i` beside a
//! temporal one, and a negative `every`. A table of no rows makes no window.
//!
//! Otherwise the case is held back where any of these holds:
//!
//! - the index holds a value whose `i64` in the space of the windows is above [`NEAR_THE_END`] in
//!   either direction: a `Date` is read in microseconds, a `Datetime` in its time unit and an
//!   integer as it is;
//! - for `rolling`, the rows times the rows are more than [`MOST_ROWS_IN_WINDOWS`];
//! - for `rolling`, the `period` is below one time unit of the index, or its amounts or those of
//!   the `offset` are ones an `i64` does not hold, and `closed` is neither `left`, `right` nor
//!   `both`: Polars takes such a `period`, and a window closed on neither side can then end before
//!   it begins, so that its length wraps;
//! - for `group_by_dynamic`, `every` is zero, or zero in the time unit of the index;
//! - for `group_by_dynamic`, the windows of a group, `(span + period + |offset|) / every + 2`, are
//!   more than [`MOST_WINDOWS`], or the rows times the windows that hold one row, at most `period /
//!   every + 2`, are more than [`MOST_ROWS_IN_WINDOWS`];
//! - for `group_by_dynamic`, a duration whose amounts an `i64` does not hold;
//! - a document of more than one step, because a step before the grouping can make any table.
//!
//! # `Expr.rolling`
//!
//! `Expr.rolling` makes a window for each row, once for each window of each `rolling` in whose
//! receiver it stands. Its case is held back where the windows of its calls, each of at most the
//! rows and counted in each window of a grouping, hold more than [`MOST_ROWS_IN_WINDOWS`] rows
//! together. Polars expands a pattern as the index, `*` or `^...$`, into the columns that it
//! matches, so that a pattern is counted as one set of windows for each column of a table, and each
//! column is read as the index. A call in a body makes a window for each value of each run of the
//! body, as [`bodies`](crate::bodies) counts them. It is also held back where any of these holds:
//!
//! - on groups, the `period` is zero, negative or below one time unit of the index, as Polars
//!   computes it there, whatever the receiver is. A time unit beside an integer index and `i`
//!   beside a temporal one are computed, not refused. The calls are on groups in a document that
//!   groups, has a window, a `pivot`, a `join_where` or a body of a list, an array or a struct, and
//!   in the receiver of another `rolling`;
//! - on a whole table, the `period` is below one time unit of the index and `closed` is neither
//!   `left`, `right` nor `both`. What Polars refuses there before it makes a window is asked;
//! - the index holds a value near the end of `Int64`, as for the steps, or the `period` and the
//!   `offset` reach [`NEAR_THE_END`] together;
//! - a duration whose amounts an `i64` does not hold, or an argument that the guard cannot read, an
//!   `index_column` that is not one name among them;
//! - in a `join_where`, an index column that no table holds by its name, and a pattern;
//! - in a body, an index column that no table holds by its name, `''`, which is the element there,
//!   or a pattern;
//! - a call in a body behind a receiver that the guards cannot count;
//! - a document of more than one step, or of a query that starts elsewhere than on its table.
//!
//! The guards of the ranges for each row, of `repeat_by`, of the shapes, of the samples and of
//! `extend_constant` count an expression once for each window too ([`windows`] and
//! [`evaluation_windows`]).
//!
//! Polars skips the windows that hold no row, so the start that a weekday of `start_by` gives,
//! which can be many windows before the first row beside an integer index, makes nothing of its
//! own.
//!
//! The guard asks Polars only to parse a duration string and to read the index column.

use dageist_editor::document::Step;
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{DataFrame, DataType, Duration, Series, TimeUnit};
use serde_json::Value;

use crate::ask::Connected;
use crate::doc::{MOST_ROWS_IN_WINDOWS, MOST_WINDOWS};
use crate::judge::{Case, Connections};
use crate::range_size;
use crate::sample::{fragments, is_one_step};

mod expression;

/// The step that makes a window for each row.
const ROLLING: &str = "LazyFrame.rolling";

/// The step that makes windows at each `every` of the index.
const DYNAMIC: &str = "LazyFrame.group_by_dynamic";

/// The method that makes a window for each row of an expression.
const EXPRESSION: &str = "Expr.rolling";

/// The entries that group a table by windows over an index.
const WINDOW_GROUPINGS: [&str; 2] = [ROLLING, DYNAMIC];

/// The calls that make windows over an index.
const WINDOWED: [&str; 3] = [ROLLING, DYNAMIC, EXPRESSION];

/// The largest magnitude of an index value, in the `i64` space of the windows, that the guard asks:
/// past it, the bounds of a window leave `Int64`.
const NEAR_THE_END: i128 = 1 << 62;

/// Whether `text` may name a call that makes windows, which a string that cannot be read is held
/// back for: it holds the name of a window grouping or `Expr.rolling` and its closing quote, which
/// tells it from the methods such as `Expr.rolling_sum`, or a backslash followed by `u`, with which
/// the document reader decodes the name of an entry that this scan cannot.
fn may_name_a_window(text: &str) -> bool {
    WINDOW_GROUPINGS.iter().any(|entry| text.contains(entry))
        || text.contains("Expr.rolling\"")
        || text.contains("\\u")
}

/// What a duration string is to the guard.
enum Read {
    /// A duration string that Polars parses.
    Duration(Duration),
    /// A string that Polars refuses as it builds the step.
    Refused,
    /// Amounts that an `i64` does not hold, which Polars adds up unchecked.
    TooLarge,
}

/// The most nanoseconds the amounts of `text` can come to, each unit at its longest, or `None`
/// where one amount is past `i64`. A part that is no amount and unit adds nothing: Polars refuses
/// such a string.
fn longest_nanoseconds(text: &str) -> Option<i128> {
    const SECOND: i128 = 1_000_000_000;
    const DAY: i128 = 25 * 3_600 * SECOND;
    let mut total = 0_i128;
    let mut rest = text;
    while let Some(at) = rest.find(|character: char| character.is_ascii_digit()) {
        rest = &rest[at..];
        let digits = rest
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(rest.len());
        let amount = i128::from(rest[..digits].parse::<i64>().ok()?);
        rest = &rest[digits..];
        let letters = rest
            .find(|character: char| !character.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let unit = match &rest[..letters] {
            "us" => 1_000,
            "ms" => 1_000_000,
            "s" => SECOND,
            "m" => 60 * SECOND,
            "h" => 3_600 * SECOND,
            "d" => DAY,
            "w" => 7 * DAY,
            "mo" => 32 * DAY,
            "q" => 3 * 32 * DAY,
            "y" => 12 * 32 * DAY,
            _ => 1,
        };
        rest = &rest[letters..];
        total = total.saturating_add(amount.saturating_mul(unit));
    }
    Some(total)
}

/// What `text` is as a duration string.
fn read_duration(text: &str) -> Read {
    if longest_nanoseconds(text).is_none_or(|longest| longest > i128::from(i64::MAX)) {
        return Read::TooLarge;
    }
    match Duration::try_parse(text) {
        Ok(duration) => Read::Duration(duration),
        Err(_) => Read::Refused,
    }
}

/// The `i64` space of the windows of an index of `dtype`, as the time unit its durations are
/// measured in, and `None` for a dtype that the method `entry` refuses.
fn space(entry: &str, dtype: &DataType) -> Option<Space> {
    match dtype {
        DataType::Date => Some(Space::Temporal(TimeUnit::Microseconds)),
        DataType::Datetime(unit, _) => Some(Space::Temporal(*unit)),
        DataType::Int32 | DataType::Int64 => Some(Space::Counted),
        DataType::UInt32 | DataType::UInt64 if entry == ROLLING || entry == EXPRESSION => {
            Some(Space::Counted)
        }
        _ => None,
    }
}

/// The space the windows of an index are computed in.
#[derive(Clone, Copy)]
enum Space {
    /// A `Date` or a `Datetime`, in this time unit.
    Temporal(TimeUnit),
    /// An integer, whose `i` counts Polars holds as nanoseconds.
    Counted,
}

impl Space {
    const fn unit(self) -> TimeUnit {
        match self {
            Self::Temporal(unit) => unit,
            Self::Counted => TimeUnit::Nanoseconds,
        }
    }

    /// Whether Polars refuses `duration` beside an index of this space: time units beside an
    /// integer, and `i` beside a temporal index.
    fn refuses(self, duration: &Duration) -> bool {
        match self {
            Self::Temporal(_) => duration.parsed_int,
            Self::Counted => !duration.parsed_int && !duration.is_zero(),
        }
    }
}

/// The least and the greatest value of the index, in the space of the windows: `Ok(None)` where it
/// holds no value, and `Err` where one is near the end of `Int64`.
fn ends(index: &Series, space: Space) -> Result<Option<(i128, i128)>, ()> {
    let scale: i128 = match (index.dtype(), space) {
        (DataType::Date, _) => 86_400_000_000,
        _ => 1,
    };
    let physical = index.to_physical_repr();
    let values = physical
        .cast_with_options(&DataType::Int128, CastOptions::NonStrict)
        .map_err(drop)?;
    let values = values.i128().map_err(drop)?;
    let mut ends: Option<(i128, i128)> = None;
    for value in values.iter().flatten() {
        let value = value.saturating_mul(scale);
        if value.unsigned_abs() > NEAR_THE_END.unsigned_abs() {
            return Err(());
        }
        ends = Some(ends.map_or((value, value), |(low, high)| {
            (low.min(value), high.max(value))
        }));
    }
    Ok(ends)
}

/// The duration string the document gives the parameter `parameter`.
fn given<'a>(arguments: &'a Value, parameter: &str) -> Option<&'a str> {
    arguments.get(parameter)?.get("duration")?.as_str()
}

/// Whether a window of `rolling` of a table given `arguments`, beside an index of `space`, can end
/// before it begins: the `period` is below one time unit of the index, which Polars takes, and
/// `closed` is neither `left`, `right` nor `both`.
fn windows_can_end_before_they_begin(arguments: &Value, space: Space) -> bool {
    let closed = arguments.get("closed").map_or(Some("right"), |closed| {
        closed.get("choice").and_then(Value::as_str)
    });
    if matches!(closed, Some("left" | "right" | "both")) {
        return false;
    }
    // A step with no `period` is one that Polars is not asked to build.
    let Some(period) = given(arguments, "period") else {
        return false;
    };
    // With no `offset` it is the negated `period`, which Polars refuses or takes as it does that.
    let offset = given(arguments, "offset").unwrap_or(period);
    match (read_duration(period), read_duration(offset)) {
        (Read::Refused, _) | (_, Read::Refused) => false,
        (Read::Duration(period), Read::Duration(offset)) => {
            let refused = period.negative()
                || period.is_zero()
                || space.refuses(&period)
                || space.refuses(&offset);
            !refused && period.duration(space.unit()) == 0
        }
        _ => true,
    }
}

/// The windows that the grouping `entry` given `arguments` makes of `table` in one group, at most,
/// or `None` where they cannot be bounded. A step that Polars refuses before it makes a window
/// makes one.
fn counted(entry: &str, arguments: &Value, table: &DataFrame) -> Option<u128> {
    let rows = table.height() as u128;
    if rows == 0 {
        return Some(1);
    }
    let Some(index) = arguments
        .get("index_column")
        .and_then(|index| index.get("columns"))
        .and_then(|names| names.get(0))
        .and_then(Value::as_str)
        .and_then(|name| table.column(name).ok())
    else {
        return Some(1);
    };
    let index = index.as_materialized_series();
    let Some(space) = space(entry, index.dtype()) else {
        return Some(1);
    };
    let ends = ends(index, space).ok()?;
    if entry == ROLLING {
        if windows_can_end_before_they_begin(arguments, space) {
            return None;
        }
        return (rows.saturating_mul(rows) <= MOST_ROWS_IN_WINDOWS).then_some(rows);
    }
    // A duration that is not given takes what Python gives it: `every` must be given, `period` is
    // `every`, and `offset` is zero.
    let Some(every) = given(arguments, "every") else {
        return Some(1);
    };
    let mut read = Vec::new();
    for text in [
        every,
        given(arguments, "period").unwrap_or(every),
        given(arguments, "offset").unwrap_or("0ns"),
    ] {
        match read_duration(text) {
            Read::Duration(duration) => read.push(duration),
            Read::Refused => return Some(1),
            Read::TooLarge => return None,
        }
    }
    let [every, period, offset] = read.as_slice() else {
        return None;
    };
    if read.iter().any(|duration| space.refuses(duration)) || every.negative() {
        return Some(1);
    }
    let unit = space.unit();
    let every = u128::try_from(every.duration(unit)).ok()?;
    if every == 0 {
        return None;
    }
    let magnitude = |duration: &Duration| u128::try_from(duration.nte_duration(unit)).ok();
    let period = magnitude(period)?;
    let (low, high) = ends.unwrap_or((0, 0));
    let span = u128::try_from(high - low).ok()?;
    let windows = span
        .saturating_add(period)
        .saturating_add(magnitude(offset)?)
        / every
        + 2;
    if windows > MOST_WINDOWS {
        return None;
    }
    let holding_a_row = windows.min(period / every + 2);
    (rows.saturating_mul(holding_a_row) <= MOST_ROWS_IN_WINDOWS).then_some(windows)
}

/// The windows that the window grouping among the calls `found` makes in one group of the first of
/// `tables`, at most: 1 where there is none. `None` where they cannot be bounded, as where there is
/// more than one window grouping.
fn grouping_windows(found: &[(&str, &Value)], tables: &[&DataFrame]) -> Option<u128> {
    let mut groupings = found
        .iter()
        .filter(|(entry, _)| WINDOW_GROUPINGS.contains(entry));
    let Some((entry, arguments)) = groupings.next() else {
        return Some(1);
    };
    if groupings.next().is_some() {
        return None;
    }
    let table = tables.first()?;
    Some(counted(entry, arguments, table)?.max(1))
}

/// Every call of the fragments `read`.
fn calls_in(read: &[Value]) -> Vec<(&str, &Value)> {
    let mut found = Vec::new();
    read.iter()
        .for_each(|parsed| range_size::calls(parsed, &mut found));
    found
}

/// The windows in which the document whose fragments are `read` can evaluate a call, at most: those
/// of its window grouping on `tables`, each with those of its calls of `Expr.rolling`, and 1 where
/// it has none. `None` where they cannot be bounded.
pub(crate) fn windows(read: &[Value], tables: &[&DataFrame]) -> Option<u128> {
    let found = calls_in(read);
    let grouping = grouping_windows(&found, tables)?;
    let expression = expression::windows(read, &found, tables, &[])?;
    Some(grouping.saturating_mul(expression.made.max(1)))
}

/// The factor that the windows of the document whose fragments are `read` put on the evaluations
/// that [`range_size::evaluations`] counts on `tables`, or `None` where they cannot be bounded.
/// Those evaluations hold one level of the windows of `rolling`, of the table or of an expression,
/// and none of `group_by_dynamic`: so the factor is the windows of a `group_by_dynamic`, and the
/// windows of the calls of `Expr.rolling` beyond the first level.
pub(crate) fn evaluation_windows(read: &[Value], tables: &[&DataFrame]) -> Option<u128> {
    let found = calls_in(read);
    let holds = |entry: &str| found.iter().any(|(called, _)| *called == entry);
    let dynamic = if holds(DYNAMIC) {
        grouping_windows(&found, tables)?
    } else {
        1
    };
    let expression = expression::windows(read, &found, tables, &[])?;
    let further = if expression.made == 0 {
        1
    } else if holds(ROLLING) {
        expression.made
    } else {
        (expression.made / expression.rows).max(1)
    };
    Some(dynamic.saturating_mul(further))
}

/// Whether the document `text`, run on `tables` and with `lists` connected, holds windows that can
/// wrap, or can be more than the grids and the campaigns ask of Polars. It asks no Polars of the
/// step.
#[must_use]
pub fn past_what_is_asked(text: &str, tables: &[&DataFrame], lists: &[&Series]) -> bool {
    let (read, unread) = fragments(text);
    if unread && may_name_a_window(text) {
        return true;
    }
    let found = calls_in(&read);
    if !found.iter().any(|(entry, _)| WINDOWED.contains(entry)) {
        return false;
    }
    if !is_one_step(text) {
        return true;
    }
    let (Some(grouping), Some(expression)) = (
        grouping_windows(&found, tables),
        expression::windows(&read, &found, tables, lists),
    ) else {
        return true;
    };
    grouping.saturating_mul(expression.held) > MOST_ROWS_IN_WINDOWS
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

/// Whether `step` makes windows over an index: it groups by windows, or it calls `Expr.rolling`.
#[must_use]
pub fn groups_by_windows(step: &Step) -> bool {
    range_size::names(step, &WINDOWED, may_name_a_window)
}

/// The same for the one step `step`, run on `working` with `connected` as what it names. What the
/// step names that `connected` cannot give, or that cannot be read, holds it.
#[must_use]
pub fn past_what_is_asked_of_step(
    step: &Step,
    working: &DataFrame,
    connected: Connected<'_>,
) -> bool {
    groups_by_windows(step) && range_size::on_step(step, working, connected, past_what_is_asked)
}

#[cfg(test)]
#[path = "window_size/tests.rs"]
mod tests;
