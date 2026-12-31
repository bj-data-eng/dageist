//! The size of a range for each row, and of what `cumulative_eval` reads, read before Polars is
//! asked of a case that holds one.
//!
//! `date_ranges`, `datetime_ranges`, `time_ranges`, `int_ranges` and `linear_spaces` give a list
//! for each row, and Polars makes every list from the values of its row and refuses no size first:
//! `int_ranges` of an end of billions, a `datetime_ranges` of days by `1ns` or a `linear_spaces` of
//! a `Datetime` as its `num_samples`, which Polars reads as its physical value, fills the memory of
//! the machine. So the size of each such call is worked out here, from the document and the tables
//! it runs on, and the case is held back where it cannot be bounded.
//!
//! # The rule
//!
//! The guard counts the ranges for each row, and, where they stand in a body, the ranges and the
//! repeats of one value too: `int_range`, `date_range`, `datetime_range`, `time_range`,
//! `linear_space`, `repeat`, `ones` and `zeros`, which make their values once for each evaluation.
//! A body evaluates a call once for each of its runs ([`bodies`](crate::bodies)), which multiply
//! the evaluations below, and the aggregate of a `pivot` is a body whose groups the evaluations
//! count.
//!
//! A call makes at most as many values for one row as its operands say: for `int_ranges` the
//! distance from `start` to `end` over `step`, for a temporal range the span from `start` to `end`
//! over the shortest step of its `interval`, for `linear_spaces` its `num_samples`. Polars
//! truncates each bound of `date_ranges` to its day, and each bound and the interval of
//! `datetime_ranges` to the time unit of the range, so the span and the step are taken after that
//! truncation. Where the range takes its time unit from its bounds, and the tables hold a column's
//! name in different time units, the start and the interval are truncated to the coarsest unit and
//! the end to the finest, which can only raise the count. `polars.datetime` truncates what it makes
//! to its time unit, and a bound of one is read after that. A `Time` is in one day, so a range of
//! `Time` values is bounded by the day whatever its bounds are. The call
//! evaluates at most once for each element of the tables and connected lists, or, in a
//! `join_where`, for each pair of a row of each of its two tables, once for each pair of
//! them where the document holds a window or a pivot, and once more for each column where the
//! document holds a root that reads several columns, which Polars expands the call over, or a step
//! that runs an argument on each column, such as the value of `fill_null` ([`EACH_COLUMN`]). A join
//! evaluates the expression of a key given by `on` on both its tables, so that a document whose
//! join gives `on` counts twice as many; a key of `left_on` and `right_on` is a call of its own for
//! each table. A `group_by_dynamic` and the calls of `Expr.rolling` multiply each product by their
//! windows, as [`window_size`](crate::window_size) counts them. The sum of these products over the
//! calls of the document is held to [`doc::MOST_RANGE_VALUES`].
//!
//! Where `datetime_ranges` is given a `time_zone` or a time-zone-aware bound, Polars casts both
//! bounds to that time zone, so the span is widened by a day at each end. `date_ranges` casts its
//! bounds to `Date`, which gives a time-zone-aware one its UTC day. Its span beside such a bound is
//! widened in the same way, which covers a `polars.datetime` bound with a `time_zone`, read in
//! local time. `time_ranges` reads such a bound in UTC and is not widened. `linear_spaces` reads a
//! `polars.datetime` with a `time_zone` in UTC too, and that value is taken as up to a day after
//! the local time.
//!
//! An operand is read only as one of these forms, and every other expression is one the guard
//! cannot read, as is a column that no table holds and a value of a dtype that the guard does not
//! know:
//!
//! - `polars.lit` with a `value` and at most a `dtype`, followed by nothing or by calls that keep a
//!   subset of its values (`first`, `last`, `min`, `max`, `head`, `tail`, `limit` and `slice`),
//!   which is read as the value cast to the `dtype`;
//! - `polars.col` of exactly one name, followed by nothing or by those calls, which is read as the
//!   values that the tables hold in the column;
//! - `polars.len()`, read as the elements of the tables;
//! - `polars.field` of one name, followed by nothing or by those calls, in an item of a
//!   `struct.eval` or `struct.with_fields` that follows one column by its name or a subset of it,
//!   read as the values of that field in the column;
//! - `polars.element`, followed by nothing or by those calls, in the body of a `list.eval`,
//!   `list.agg`, `list.filter`, `arr.eval` or `arr.agg` that follows one column by its name or a
//!   subset of it, read as the elements of the lists or arrays that the tables hold in the column;
//! - `polars.date`, `polars.datetime` and `polars.time` whose parts are numeric literals without an
//!   explicit dtype;
//! - as a `num_samples` alone, an integer literal without a dtype cast to integer dtypes.
//!
//! An operand that Polars refuses before it makes a value, such as a `String` bound, an interval
//! that is no duration or one of `date_ranges` that is not of whole days, makes no value. The
//! `interval` is read as Python normalizes it: lowercase, with no spaces. A document of more than
//! one step that names such a call is held back, because a step before it can make any number of
//! rows. A string that cannot be read and may name such a call is held back. A case that is held
//! back is no cell to run, and `Case` makes it unbuildable.
//!
//! `cumulative_eval` evaluates its body on each prefix of the values that it follows, so it reads
//! up to `n (n + 1) / 2` elements of `n` values, and a body that keeps them, such as
//! `element().implode()`, makes as many. Its receiver is counted as the values of the tables and
//! connected lists, grown by the calls in it, its body in a body multiplies ([`bodies`]), and the
//! evaluations of the call multiply as above. The sum of these elements is held to the same bound,
//! with the ranges. A receiver that the guard cannot count holds the case back.
//!
//! The guard asks Polars only to read the connected tables of a step.

use std::panic::{AssertUnwindSafe, catch_unwind};

use dageist_editor::document::{Document, Step};
use dageist_engine_contract::DocumentDtype;
use dageist_polars::polars_types::try_to_polars_dtype;
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{DataFrame, DataType, NamedFrom, Series, TimeUnit};
use serde_json::Value;

use crate::ask::{Connected, Named};
use crate::asked_policy;
use crate::bodies::{self, Placed};
use crate::doc::MOST_RANGE_VALUES;
use crate::judge::{Case, Connections};
use crate::sample::{connected_names, fragments, is_one_step, reads_one_column};
use crate::shape_size;
use crate::window_size;

/// The entry that evaluates its body on each prefix of the values it follows.
const CUMULATIVE: &str = "Expr.cumulative_eval";

/// The entries that give a range for each row.
pub(crate) const RANGES: [&str; 5] = [
    "polars.date_ranges",
    "polars.datetime_ranges",
    "polars.int_ranges",
    "polars.linear_spaces",
    "polars.time_ranges",
];

/// The entries that make the values of one range or repeat for each evaluation. No guard counts
/// one outside a body: the cells of their grids bound them there.
pub(crate) const OF_ONE_VALUE: [&str; 8] = [
    "polars.date_range",
    "polars.datetime_range",
    "polars.int_range",
    "polars.linear_space",
    "polars.ones",
    "polars.repeat",
    "polars.time_range",
    "polars.zeros",
];

/// The steps that evaluate the expression of a key given by `on` on each of two tables.
pub(crate) const JOINS: [&str; 2] = ["LazyFrame.join", "LazyFrame.join_asof"];

/// The steps that run an argument on each column of their table, and that argument: `fill_null` and
/// `shift` over every column, `quantile` over each column it takes a quantile of, and `pivot` over
/// each column of values.
const EACH_COLUMN: [(&str, &str); 5] = [
    ("LazyFrame.fill_null", "value"),
    ("LazyFrame.pivot", "aggregate_function"),
    ("LazyFrame.quantile", "quantile"),
    ("LazyFrame.shift", "fill_value"),
    ("LazyFrame.shift", "n"),
];

/// The step that evaluates its expressions on every pair of a row of each of two tables.
const PAIRING: &str = "LazyFrame.join_where";

/// The pairs of a row of the first of `tables` and a row of the largest of the others, which a
/// predicate of a `join_where` of `found` is evaluated on, whatever it reads; `None` where `found`
/// holds no `join_where`. A table of no rows counts as one.
pub(crate) fn pairs_of_rows(found: &[(&str, &Value)], tables: &[&DataFrame]) -> Option<u128> {
    found.iter().any(|(entry, _)| *entry == PAIRING).then(|| {
        let first = tables.first().map_or(1, |table| table.height().max(1));
        let second = tables.iter().skip(1).map(|table| table.height()).max();
        (first as u128).saturating_mul(second.unwrap_or(1).max(1) as u128)
    })
}

/// The calls after a column that keep a subset of its values.
pub(crate) const SUBSETS: [&str; 8] = [
    "Expr.first",
    "Expr.head",
    "Expr.last",
    "Expr.limit",
    "Expr.max",
    "Expr.min",
    "Expr.slice",
    "Expr.tail",
];

/// The calls under which an expression is evaluated more than once for an element of its table.
pub(crate) const MANY_EVALUATIONS: [&str; 4] = [
    "Expr.over",
    "Expr.rolling",
    "LazyFrame.pivot",
    "LazyFrame.rolling",
];

/// The step that evaluates an expression on the rows of each dynamic group: the guards of
/// `repeat_by` and of the shapes count an expression under one once for each pair of elements,
/// as they do one under [`MANY_EVALUATIONS`].
pub(crate) const DYNAMIC_GROUPS: [&str; 1] = ["LazyFrame.group_by_dynamic"];

/// The most times an expression of a document whose calls are `found` is evaluated on `tables`:
/// once for each element of the tables and lists, once for each pair of them where `found` holds
/// one of `more`, once more for each column where it holds a root that reads several columns, which
/// Polars expands the calls over, or a step of [`EACH_COLUMN`], and twice where it holds a join
/// given `on`, which evaluates the
/// expression of that key on both its tables. A key of `left_on` and `right_on` is a call of its
/// own in `found` for each table, which a guard that adds its calls counts by that. The guard of
/// `repeat_by` multiplies the counts of its calls, and doubles such a join itself.
pub(crate) fn evaluations(found: &[(&str, &Value)], tables: &Tables<'_>, more: &[&[&str]]) -> u128 {
    let mut evaluations = tables.elements;
    if found
        .iter()
        .any(|(entry, _)| more.iter().any(|calls| calls.contains(entry)))
    {
        evaluations = evaluations.saturating_mul(tables.elements);
    }
    if found.iter().any(|(entry, arguments)| {
        matches!(
            *entry,
            "polars.nth" | "polars.all" | "polars.exclude" | "Expr.exclude" | "Expr.struct.field"
        ) || (*entry == "polars.col" && !reads_one_column(arguments))
            || (matches!(*entry, "polars.first" | "polars.last")
                && bodies::names_several(arguments))
            || EACH_COLUMN
                .iter()
                .any(|(step, argument)| step == entry && arguments.get(argument).is_some())
    }) {
        evaluations = evaluations.saturating_mul(tables.columns);
    }
    if found
        .iter()
        .any(|(entry, arguments)| JOINS.contains(entry) && arguments.get("on").is_some())
    {
        evaluations = evaluations.saturating_mul(2);
    }
    evaluations
}

const SECOND: i128 = 1_000_000_000;
const HOUR: i128 = 3_600 * SECOND;
const DAY: i128 = 24 * HOUR;

/// The least and the greatest value of what an operand holds, in one of the ways it is read.
pub(crate) type Span = Option<(i128, i128)>;

fn widen(span: &mut Span, value: i128) {
    *span = Some(span.map_or((value, value), |(low, high)| {
        (low.min(value), high.max(value))
    }));
}

fn joined(first: Span, second: Span) -> Span {
    let mut all = first;
    if let Some((low, high)) = second {
        widen(&mut all, low);
        widen(&mut all, high);
    }
    all
}

/// What an operand holds, in each way an entry reads it. A way with no span is one in which Polars
/// makes no value of the operand: it is null, or Polars refuses it first.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Operand {
    /// The values of a numeric operand, as `int_ranges` reads them.
    numbers: Span,
    /// The nanoseconds since the Unix epoch of a `Date` or a `Datetime`.
    datetimes: Span,
    /// The nanoseconds in a tick of the coarsest time unit of its `Datetime` values, or 0 where it
    /// holds none.
    tick: i128,
    /// The same of the finest time unit of its `Date` and `Datetime` values, where a `Date` has 0,
    /// or `None` where it holds neither.
    finest: Option<i128>,
    /// The nanoseconds since midnight, as `time_ranges` reads the operand.
    of_day: Span,
    /// The physical values, as `linear_spaces` reads a `num_samples`, and as `repeat_by` reads a
    /// count.
    pub(crate) physical: Span,
    /// Whether a value has a time zone.
    zoned: bool,
    /// Whether it holds a value that the guard cannot read, which holds the case.
    unread: bool,
}

impl Operand {
    fn number(value: i128) -> Self {
        Self {
            numbers: Some((value, value)),
            of_day: (0..DAY).contains(&value).then_some((value, value)),
            physical: Some((value, value)),
            ..Self::default()
        }
    }

    /// A Boolean, which `time_ranges` reads as 0 or 1 nanoseconds since midnight and
    /// `linear_spaces` as that many samples. `int_ranges` and the ranges of dates take none.
    fn boolean(least: i128, most: i128) -> Self {
        Self {
            of_day: Some((least, most)),
            physical: Some((least, most)),
            ..Self::default()
        }
    }

    fn add(&mut self, other: Self) {
        self.numbers = joined(self.numbers, other.numbers);
        self.datetimes = joined(self.datetimes, other.datetimes);
        self.tick = self.tick.max(other.tick);
        self.finest = self.finest.into_iter().chain(other.finest).min();
        self.of_day = joined(self.of_day, other.of_day);
        self.physical = joined(self.physical, other.physical);
        self.zoned |= other.zoned;
        self.unread |= other.unread;
    }
}

/// The nanoseconds in a tick of `unit`.
const fn tick(unit: TimeUnit) -> i128 {
    match unit {
        TimeUnit::Nanoseconds => 1,
        TimeUnit::Microseconds => 1_000,
        TimeUnit::Milliseconds => 1_000_000,
    }
}

/// The nanoseconds in a tick of the time unit that a document writes as `word`: a word it cannot
/// read is taken as the coarsest, which truncates the most.
fn tick_of(word: Option<&str>) -> i128 {
    tick(match word {
        Some("ns") => TimeUnit::Nanoseconds,
        Some("us") => TimeUnit::Microseconds,
        _ => TimeUnit::Milliseconds,
    })
}

/// What the values of `series` are, as an operand. A dtype that Polars refuses in one of the ways
/// leaves that way with no span, and a value that the guard cannot read makes the operand unread.
fn read_series(series: &Series) -> Operand {
    let dtype = series.dtype().clone();
    let mut read = Operand::default();
    match &dtype {
        DataType::List(_) | DataType::Array(..) => {
            // Polars refuses a `List` and an `Array` as a bound; their elements are read for the
            // greatest number one can hold.
            for value in series.iter() {
                if let polars::prelude::AnyValue::List(inner)
                | polars::prelude::AnyValue::Array(inner, _) = value
                {
                    read.physical = joined(read.physical, read_series(&inner).physical);
                }
            }
        }
        DataType::Struct(_) => {
            if let Ok(held) = series.struct_() {
                for field in held.fields_as_series() {
                    read.physical = joined(read.physical, read_series(&field).physical);
                }
            }
        }
        DataType::String | DataType::Categorical(..) | DataType::Enum(..) => {
            match series.cast(&DataType::String) {
                Ok(strings) => {
                    for text in strings
                        .str()
                        .into_iter()
                        .flat_map(|text| text.iter().flatten())
                    {
                        widen(&mut read.physical, number_in(text));
                    }
                }
                Err(_) => read.unread = true,
            }
        }
        // Polars refuses a `Binary` in each way.
        DataType::Null | DataType::Binary | DataType::BinaryOffset => {}
        dtype if dtype.is_float() => {
            match series.cast_with_options(&DataType::Float64, CastOptions::NonStrict) {
                Ok(floats) => {
                    // An infinite value or a NaN is one that no cast to an integer takes.
                    for float in floats
                        .f64()
                        .into_iter()
                        .flat_map(|floats| floats.iter().flatten())
                    {
                        if float.is_finite() {
                            read.add(float_operand(float));
                        }
                    }
                }
                Err(_) => read.unread = true,
            }
        }
        dtype
            if dtype.is_integer()
                || dtype.is_temporal()
                || dtype.is_bool()
                || dtype.is_decimal() =>
        {
            // A decimal is read by its value, not by its scaled integer.
            let held = if dtype.is_decimal() {
                series.clone()
            } else {
                series.to_physical_repr().into_owned()
            };
            let Ok(integers) = held.cast_with_options(&DataType::Int128, CastOptions::NonStrict)
            else {
                read.unread = true;
                return read;
            };
            // A value past the greatest `Int128` casts to a null.
            read.unread = integers.null_count() > held.null_count();
            let Ok(integers) = integers.i128() else {
                read.unread = true;
                return read;
            };
            for value in integers.iter().flatten() {
                match dtype {
                    DataType::Date => {
                        widen(&mut read.datetimes, value.saturating_mul(DAY));
                        read.finest = Some(0);
                        widen(&mut read.physical, value);
                    }
                    DataType::Datetime(unit, zone) => {
                        let nanoseconds = value.saturating_mul(tick(*unit));
                        widen(&mut read.datetimes, nanoseconds);
                        read.tick = read.tick.max(tick(*unit));
                        read.finest = Some(tick(*unit));
                        widen(&mut read.of_day, nanoseconds.rem_euclid(DAY));
                        widen(&mut read.physical, value);
                        read.zoned |= zone.is_some();
                    }
                    DataType::Time => {
                        widen(&mut read.of_day, value);
                        widen(&mut read.physical, value);
                    }
                    DataType::Duration(_) => widen(&mut read.physical, value),
                    DataType::Boolean => read.add(Operand::boolean(value, value)),
                    _ => read.add(Operand::number(value)),
                }
            }
        }
        _ => read.unread = series.null_count() < series.len(),
    }
    read
}

/// The greatest value that a cast of `text` to a numeric dtype can give: the value it parses as,
/// and otherwise one of as many digits as it has characters.
fn number_in(text: &str) -> i128 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }
    if let Ok(number) = trimmed.parse::<i128>() {
        return number;
    }
    if let Ok(number) = trimmed.parse::<f64>()
        && number.is_finite()
    {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a cast of a float saturates"
        )]
        return number as i128;
    }
    10_i128.saturating_pow(u32::try_from(trimmed.chars().count()).unwrap_or(u32::MAX))
}

/// What a finite float is, as an operand: each integer about it.
fn float_operand(float: f64) -> Operand {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a cast of a float saturates"
    )]
    let (below, above) = (float.floor() as i128, float.ceil() as i128);
    let mut read = Operand::number(below);
    read.add(Operand::number(above));
    read
}

/// What the literal `polars.lit` given `arguments` is, or `None` where it cannot be read. A literal
/// with a dtype is read as the value that the cast gives, which the builder makes by the same
/// strict cast of one value: a `Float32` rounds an integer, and a `Decimal` or a `Date` changes it
/// too. A cast that Polars refuses gives no value.
fn read_literal(arguments: &Value) -> Option<Operand> {
    let map = arguments.as_object()?;
    if !map.keys().all(|key| key == "value" || key == "dtype") {
        return None;
    }
    let value = map.get("value")?.as_object()?;
    let mut fields = value.iter();
    let (Some((kind, inner)), None) = (fields.next(), fields.next()) else {
        return None;
    };
    let name = "literal".into();
    let series = match (kind.as_str(), inner) {
        ("integer", Value::Number(number)) => Series::new(name, [number.as_i64()?]),
        ("float", Value::Number(number)) => Series::new(name, [number.as_f64()?]),
        // A float that JSON has no number of is written as its name.
        ("float", Value::String(text)) => Series::new(name, [text.parse::<f64>().ok()?]),
        ("boolean", Value::Bool(boolean)) => Series::new(name, [*boolean]),
        ("boolean", Value::Null) => Series::new_null(name, 1),
        ("string", Value::String(text)) => Series::new(name, [text.as_str()]),
        // A list is one value of a `List` dtype, which Polars refuses in each way.
        ("list", _) => return Some(Operand::default()),
        _ => return None,
    };
    let Some(dtype) = map.get("dtype") else {
        return Some(read_series(&series));
    };
    let word = dtype.as_object()?.get("dtype")?.as_str()?;
    let dtype = DocumentDtype::parse(word, asked_policy()).ok()?;
    let dtype = try_to_polars_dtype(dtype.as_dtype()).ok()?;
    match catch_unwind(AssertUnwindSafe(|| series.strict_cast(&dtype))) {
        Ok(Ok(cast)) => Some(read_series(&cast)),
        Ok(Err(_)) => Some(Operand::default()),
        Err(_) => None,
    }
}

/// The days from the Unix epoch to the day `day` of the month `month` of the year `year`.
fn days_from_civil(year: i128, month: i128, day: i128) -> i128 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = (month + 9).rem_euclid(12);
    let day_of_year = (153 * month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// What `polars.date`, `polars.datetime` or `polars.time` of numeric literals is, or `None` where a
/// part is no such literal.
fn read_made(entry: &str, arguments: &Value) -> Option<Operand> {
    let map = arguments.as_object()?;
    let part = |name: &str| -> Option<Option<i128>> {
        let Some(argument) = map.get(name) else {
            return Some(None);
        };
        let expression = argument.get("expression")?;
        let root = expression.get("root")?;
        if root.get("entry")?.as_str()? != "polars.lit"
            || !expression.get("methods")?.as_array()?.is_empty()
            || root.get("arguments")?.get("dtype").is_some()
        {
            return None;
        }
        let value = root.get("arguments")?.get("value")?;
        let number = value.get("integer").or_else(|| value.get("float"))?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a cast of a float saturates"
        )]
        let number = match number.as_i64() {
            Some(integer) => i128::from(integer),
            None => number.as_f64()? as i128,
        };
        // A part past any calendar makes no value, and is bounded so that the sums below hold.
        Some(Some(number.clamp(-1_000_000_000_000, 1_000_000_000_000)))
    };
    let clock = |name: &str| part(name).map(Option::unwrap_or_default);
    let time = if entry == "polars.date" {
        0
    } else {
        clock("hour")? * HOUR
            + clock("minute")? * 60 * SECOND
            + clock("second")? * SECOND
            + clock("microsecond")? * 1_000
    };
    let zoned = map
        .get("time_zone")
        .is_some_and(|zone| zone.get("time_zone").is_some_and(Value::is_string));
    let mut read = Operand {
        zoned,
        ..Operand::default()
    };
    if entry == "polars.time" {
        read.of_day = (0..DAY).contains(&time).then_some((time, time));
        read.physical = Some((time, time));
        return Some(read);
    }
    let days = days_from_civil(part("year")??, part("month")??, part("day")??);
    let written = days.saturating_mul(DAY).saturating_add(time);
    if entry == "polars.date" {
        read.datetimes = Some((written, written));
        read.finest = Some(0);
        read.physical = Some((days, days));
        return Some(read);
    }
    // `polars.datetime` counts in microseconds where it is given no time unit, and truncates what
    // it makes to its unit.
    read.tick = map.get("time_unit").map_or_else(
        || tick(TimeUnit::Microseconds),
        |unit| tick_of(unit.get("choice").and_then(Value::as_str)),
    );
    read.finest = Some(read.tick);
    let truncated = written.div_euclid(read.tick).saturating_mul(read.tick);
    read.datetimes = Some((truncated, truncated));
    // `time_ranges` reads a time in a zone in UTC, which can be any time of the day.
    read.of_day = Some(if zoned {
        (0, DAY - 1)
    } else {
        (truncated.rem_euclid(DAY), truncated.rem_euclid(DAY))
    });
    // `linear_spaces` reads the value in UTC, which the offset of a zone moves from the local time
    // by less than a day.
    let offset = if zoned { DAY } else { 0 };
    read.physical = Some((written, written.saturating_add(offset)));
    Some(read)
}

/// What the tables and lists a case runs on say of a size.
#[derive(Clone, Copy)]
pub(crate) struct Tables<'a> {
    pub(crate) frames: &'a [&'a DataFrame],
    /// The most elements a table, a list or a sub-list of a column holds, and at least 1.
    pub(crate) elements: u128,
    /// The most columns a table holds, and at least 1.
    pub(crate) columns: u128,
    /// The column of lists whose elements `element()` stands for, in a body that follows one.
    pub(crate) element: Option<&'a str>,
    /// The column of structs whose fields `field` reads, in a body of the fields of one.
    pub(crate) fields: Option<&'a str>,
}

fn elements_of(series: &Series) -> usize {
    let mut most = series.len();
    if let Ok(held) = series.struct_() {
        for field in held.fields_as_series() {
            most = most.max(elements_of(&field));
        }
    } else if matches!(series.dtype(), DataType::List(_) | DataType::Array(..)) {
        for value in series.iter() {
            if let polars::prelude::AnyValue::List(inner)
            | polars::prelude::AnyValue::Array(inner, _) = value
            {
                most = most.max(elements_of(&inner));
            }
        }
    }
    most
}

impl<'a> Tables<'a> {
    pub(crate) fn of(frames: &'a [&'a DataFrame], lists: &[&Series]) -> Self {
        let mut elements = 1;
        let mut columns = 1;
        for table in frames {
            elements = elements.max(table.height());
            columns = columns.max(table.width());
            for column in table.columns() {
                elements = elements.max(elements_of(column.as_materialized_series()));
            }
        }
        for list in lists {
            elements = elements.max(elements_of(list));
        }
        Self {
            frames,
            elements: elements as u128,
            columns: columns as u128,
            element: None,
            fields: None,
        }
    }

    /// The same tables, of which a call of a document can make `rows` rows.
    pub(crate) fn widened(mut self, rows: u128) -> Self {
        self.elements = self.elements.max(rows);
        self
    }

    /// The same tables, on whose pairs of rows a `join_where` of `found` evaluates its
    /// predicates, as [`pairs_of_rows`] counts them.
    pub(crate) fn paired(self, found: &[(&str, &Value)]) -> Self {
        let pairs = pairs_of_rows(found, self.frames);
        self.widened(pairs.unwrap_or(0))
    }

    /// What the columns of the name `name` hold.
    fn column(&self, name: &str) -> Operand {
        let mut read = Operand::default();
        let mut found = false;
        for table in self.frames {
            if let Ok(column) = table.column(name) {
                read.add(read_series(column.as_materialized_series()));
                found = true;
            }
        }
        read.unread |= !found;
        read
    }

    /// What the lists and the arrays of the columns of the name `name` hold, value by value,
    /// which is unread where a column of the name holds neither.
    fn elements_of_lists(&self, name: &str) -> Operand {
        let mut read = Operand::default();
        let mut found = false;
        for table in self.frames {
            let Ok(column) = table.column(name) else {
                continue;
            };
            let lists = column.as_materialized_series();
            if !matches!(lists.dtype(), DataType::List(_) | DataType::Array(..)) {
                read.unread = true;
            }
            for value in lists.iter() {
                if let polars::prelude::AnyValue::List(inner)
                | polars::prelude::AnyValue::Array(inner, _) = value
                {
                    read.add(read_series(&inner));
                }
            }
            found = true;
        }
        read.unread |= !found;
        read
    }

    /// What the field `field` of the columns of structs of the name `name` holds, which is unread
    /// where a column of the name is no struct with that field.
    fn field_of_structs(&self, name: &str, field: &str) -> Operand {
        let mut read = Operand::default();
        let mut found = false;
        for table in self.frames {
            let Ok(column) = table.column(name) else {
                continue;
            };
            let held = column.as_materialized_series().struct_();
            match held.and_then(|held| held.field_by_name(field)) {
                Ok(values) => read.add(read_series(&values)),
                Err(_) => read.unread = true,
            }
            found = true;
        }
        read.unread |= !found;
        read
    }

    /// What the argument `argument` is, or `None` where it is none of the forms the guard reads.
    pub(crate) fn read(&self, argument: &Value) -> Option<Operand> {
        let expression = argument.get("expression")?;
        let root = expression.get("root")?;
        let methods = expression.get("methods")?.as_array()?;
        let arguments = root.get("arguments")?;
        let subset = methods.iter().all(|method| {
            method
                .get("entry")
                .and_then(Value::as_str)
                .is_some_and(|entry| SUBSETS.contains(&entry))
        });
        let held = match root.get("entry")?.as_str()? {
            "polars.lit" if subset => read_literal(arguments),
            "polars.col" if subset && reads_one_column(arguments) => {
                let name = arguments["name"]["columns"][0].as_str().unwrap_or_default();
                Some(self.column(name))
            }
            "polars.element" if subset => self.element.map(|name| self.elements_of_lists(name)),
            "polars.field" if subset => self
                .fields
                .zip(bodies::one_field_read(arguments))
                .map(|(column, field)| self.field_of_structs(column, field)),
            "polars.len" if methods.is_empty() => {
                let mut read = Operand::number(0);
                read.add(Operand::number(self.elements as i128));
                Some(read)
            }
            entry @ ("polars.date" | "polars.datetime" | "polars.time") if methods.is_empty() => {
                read_made(entry, arguments)
            }
            _ => None,
        };
        held.filter(|held| !held.unread)
    }
}

/// The values a range makes of a `span` in steps of `step`, with both ends.
fn steps(span: i128, step: i128) -> u128 {
    if span < 0 {
        return 0;
    }
    u128::try_from(span / step.max(1)).map_or(u128::MAX, |whole| whole.saturating_add(1))
}

/// The most values one row of `int_ranges` given `arguments` makes, or `None` where it cannot be
/// read.
fn integers(arguments: &Value, tables: &Tables<'_>) -> Option<u128> {
    let read = |name: &str| arguments.get(name).map(|argument| tables.read(argument));
    let zero = Some((0, 0));
    let (start, end) = match (read("start"), read("end")) {
        (start, Some(end)) => (
            start.map_or(Some(zero), |held| held.map(|h| h.numbers))?,
            end?.numbers,
        ),
        (Some(start), None) => (zero, start?.numbers),
        (None, None) => (zero, zero),
    };
    let (Some((start_low, start_high)), Some((end_low, end_high))) = (start, end) else {
        return Some(0);
    };
    // A step that the guard cannot read is taken as 1 and as -1, which make the most values.
    let step = match read("step") {
        None => Some((1, 1)),
        Some(held) => match held {
            Some(held) => match held.numbers {
                Some(numbers) => Some(numbers),
                None => return Some(0),
            },
            None => None,
        },
    };
    let up = end_high.saturating_sub(start_low);
    let down = start_high.saturating_sub(end_low);
    let (distance, shortest) = match step {
        Some((low, high)) if low > 0 => (up, low.min(high)),
        Some((low, high)) if high < 0 => (down, -high.max(low)),
        _ => (up.max(down), 1),
    };
    // The end is no value of the range.
    Some(if distance > 0 {
        steps(distance - 1, shortest)
    } else {
        0
    })
}

/// The shortest step of an interval.
enum Interval {
    /// The fewest nanoseconds one step is, and whether it is of whole days.
    Step { length: i128, full_days: bool },
    /// Polars refuses it before it makes a value.
    Refused,
    /// It is past what the guard adds up.
    Unread,
}

/// The shortest step of the interval `text`, as Python normalizes it, lowercase and with no
/// spaces, and Polars parses it.
fn interval_of(text: &str) -> Interval {
    let normalized = text.replace(' ', "").to_lowercase();
    if normalized.starts_with('-') {
        return Interval::Refused;
    }
    let mut rest = normalized.strip_prefix('+').unwrap_or(&normalized);
    let mut total = 0_i128;
    let mut full_days = true;
    while !rest.is_empty() {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 {
            return Interval::Refused;
        }
        let Ok(amount) = rest[..digits].parse::<i64>() else {
            return Interval::Unread;
        };
        rest = &rest[digits..];
        let letters = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                .len();
        let (unit, after) = rest.split_at(letters);
        rest = after;
        // A month is taken as 27 days, a week as 6 days and a day as 23 hours, which no calendar
        // and no DST transition make shorter.
        let length: i128 = match unit {
            "ns" | "i" => 1,
            "us" => 1_000,
            "ms" => 1_000_000,
            "s" => SECOND,
            "m" => 60 * SECOND,
            "h" => HOUR,
            "d" => 23 * HOUR,
            "w" => 6 * DAY,
            "mo" => 27 * DAY,
            "q" => 3 * 27 * DAY,
            "y" => 12 * 27 * DAY,
            _ => return Interval::Refused,
        };
        full_days &= amount == 0 || matches!(unit, "d" | "w" | "mo" | "q" | "y");
        total = total.saturating_add(i128::from(amount).saturating_mul(length));
        if total > i128::from(i64::MAX) {
            return Interval::Unread;
        }
    }
    if total == 0 {
        Interval::Refused
    } else {
        Interval::Step {
            length: total,
            full_days,
        }
    }
}

/// The most values one row of the temporal range `entry` given `arguments` makes, or `None` where
/// it cannot be read.
fn temporal(entry: &str, arguments: &Value, tables: &Tables<'_>) -> Option<u128> {
    let of_time = entry == "polars.time_ranges";
    let text = match arguments.get("interval") {
        None => Some(if of_time { "1h" } else { "1d" }),
        Some(interval) => interval.get("duration").and_then(Value::as_str),
    };
    let text = text?;
    let step = match interval_of(text) {
        // Polars refuses an interval of `date_ranges` that is not of whole days where the call is
        // built.
        Interval::Step {
            full_days: false, ..
        } if entry == "polars.date_ranges" => return Some(0),
        Interval::Step { length, .. } => length,
        Interval::Refused => return Some(0),
        Interval::Unread => return None,
    };
    let zone_given = arguments
        .get("time_zone")
        .is_some_and(|zone| zone.get("time_zone").is_some_and(Value::is_string));
    let read = |name: &str| arguments.get(name).map(|argument| tables.read(argument));
    if of_time {
        // A `Time` is in one day: a bound that cannot be read is one of its ends.
        let bound = |name: &str, default: i128, otherwise: i128| match read(name) {
            None => Some((default, default)),
            Some(None) => Some((otherwise, otherwise)),
            Some(Some(held)) => held.of_day,
        };
        let (Some((start, _)), Some((_, end))) =
            (bound("start", 0, 0), bound("end", DAY - 1_000, DAY - 1))
        else {
            return Some(0);
        };
        return Some(steps(end.saturating_sub(start), step));
    }
    let (start, end) = (read("start")??, read("end")??);
    let zoned = zone_given || start.zoned || end.zoned;
    // Polars truncates each bound to what the range counts in: a day for `date_ranges`, and for
    // `datetime_ranges` the time unit of the range, to which it truncates the interval too. A step
    // shorter than the time unit, which Polars refuses, is kept as it is.
    let (unit, end_unit, step) = if entry == "polars.date_ranges" {
        (DAY, DAY, step)
    } else {
        // The `time_unit` given, else nanoseconds where the interval says them, as Python picks,
        // else the coarsest time unit of the bounds. Tables that hold a column's name in different
        // time units leave that unit between the coarsest, which makes the start the earliest and
        // the step the shortest, and the finest, which makes the end the latest.
        let (unit, end_unit) = match arguments.get("time_unit") {
            Some(given) => {
                let given = tick_of(given.get("choice").and_then(Value::as_str));
                (given, given)
            }
            None if text.replace(' ', "").to_lowercase().contains("ns") => (1, 1),
            None => (
                start.tick.max(end.tick).max(1),
                start.finest.max(end.finest).unwrap_or(0).max(1),
            ),
        };
        let truncated = if step < unit {
            step
        } else {
            step / unit * unit
        };
        (unit, end_unit, truncated)
    };
    let truncate = |datetime: i128, unit: i128| datetime.div_euclid(unit).saturating_mul(unit);
    // `datetime_ranges` casts both bounds to the time zone, which moves a `Date` or a naive
    // `Datetime`, read here in UTC, by the offset of the zone. `date_ranges` casts them to `Date`,
    // which gives a time-zone-aware one its UTC day: there the margin covers a `polars.datetime`
    // bound with a `time_zone`, which is read here in local time. An offset is less than a day, so
    // each bound is widened by one.
    let margin = if zoned { DAY } else { 0 };
    let (Some((low, _)), Some((_, high))) = (start.datetimes, end.datetimes) else {
        return Some(0);
    };
    let span = truncate(high, end_unit)
        .saturating_sub(truncate(low, unit))
        .saturating_add(2 * margin);
    Some(steps(span, step))
}

/// What an integer literal without a dtype cast to integer dtypes is, as `num_samples`: a
/// cast to an integer dtype keeps the value or refuses it, and changes no unit.
fn cast_literal(argument: &Value) -> Option<Operand> {
    let expression = argument.get("expression")?;
    let root = expression.get("root")?;
    let arguments = root.get("arguments")?;
    if root.get("entry")?.as_str()? != "polars.lit" || arguments.get("dtype").is_some() {
        return None;
    }
    let to_an_integer = |method: &Value| {
        method.get("entry").and_then(Value::as_str) == Some("Expr.cast")
            && method
                .get("arguments")
                .and_then(|given| given.get("dtype"))
                .and_then(|dtype| dtype.get("dtype"))
                .and_then(Value::as_str)
                .is_some_and(|word| word.starts_with("Int") || word.starts_with("UInt"))
    };
    let methods = expression.get("methods")?.as_array()?;
    if !methods.iter().all(to_an_integer) {
        return None;
    }
    let number = arguments.get("value")?.get("integer")?.as_i64()?;
    Some(Operand::number(i128::from(number)))
}

/// The most values one row of `linear_spaces` given `arguments` makes, or `None` where it cannot
/// be read.
fn samples(arguments: &Value, tables: &Tables<'_>) -> Option<u128> {
    let argument = arguments.get("num_samples")?;
    // Given as an array, the number of samples must be a literal: Polars refuses an expression of a
    // column or of the length before it makes a value.
    let as_array = arguments
        .get("as_array")
        .and_then(|given| given.get("boolean"))
        == Some(&Value::Bool(true));
    let root = argument
        .get("expression")
        .and_then(|expression| expression.get("root"))
        .and_then(|root| root.get("entry"))
        .and_then(Value::as_str);
    if as_array && matches!(root, Some("polars.col" | "polars.len")) {
        return Some(0);
    }
    let held = match tables.read(argument) {
        Some(held) => held,
        None => cast_literal(argument)?,
    };
    Some(
        held.physical
            .map_or(0, |(_, high)| u128::try_from(high).unwrap_or(0)),
    )
}

/// The greatest number that `argument` gives a count, where 0 is no value, or `None` where it
/// cannot be read.
pub(crate) fn count(argument: &Value, tables: &Tables<'_>) -> Option<u128> {
    let held = tables.read(argument)?;
    Some(
        held.physical
            .map_or(0, |(_, high)| u128::try_from(high).unwrap_or(0)),
    )
}

/// Whether `entry` is a range or a repeat, of one row or of one evaluation.
pub(crate) fn makes_values(entry: &str) -> bool {
    RANGES.contains(&entry) || OF_ONE_VALUE.contains(&entry)
}

/// The most values that the range or the repeat `entry` given `arguments` makes for one row, or
/// for one evaluation, or `None` where it cannot be read.
pub(crate) fn values_made(entry: &str, arguments: &Value, tables: &Tables<'_>) -> Option<u128> {
    match entry {
        "polars.int_range" | "polars.int_ranges" => integers(arguments, tables),
        "polars.linear_space" | "polars.linear_spaces" => samples(arguments, tables),
        "polars.date_range" | "polars.date_ranges" => {
            temporal("polars.date_ranges", arguments, tables)
        }
        "polars.datetime_range" | "polars.datetime_ranges" => {
            temporal("polars.datetime_ranges", arguments, tables)
        }
        "polars.time_range" | "polars.time_ranges" => {
            temporal("polars.time_ranges", arguments, tables)
        }
        "polars.ones" | "polars.repeat" | "polars.zeros" => count(arguments.get("n")?, tables),
        _ => None,
    }
}

/// Every call of the document that `value` holds, as its entry and its arguments.
pub(crate) fn calls<'a>(value: &'a Value, found: &mut Vec<(&'a str, &'a Value)>) {
    match value {
        Value::Object(map) => {
            map.values().for_each(|item| calls(item, found));
            if let Some(entry) = map.get("entry").and_then(Value::as_str) {
                found.push((entry, map.get("arguments").unwrap_or(&Value::Null)));
            }
        }
        Value::Array(items) => items.iter().for_each(|item| calls(item, found)),
        _ => {}
    }
}

/// Whether `text` may name a range for each row, a range or a repeat of one value, or
/// `cumulative_eval`, which a string that cannot be read is held back for: it holds a part of one
/// of their names, or a backslash followed by `u`, with which the document reader decodes the name
/// of an entry that this scan cannot.
fn may_name_a_range(text: &str) -> bool {
    [
        "_range",
        "cumulative_eval",
        "linear_space",
        "polars.ones",
        "polars.repeat",
        "polars.zeros",
        "\\u",
    ]
    .iter()
    .any(|word| text.contains(word))
}

/// Whether the document `text`, run on `tables` and with `lists` connected, holds ranges for each
/// row that can make more values than the grids and the campaigns ask of Polars. It asks no
/// Polars.
#[must_use]
pub fn past_what_is_asked(text: &str, tables: &[&DataFrame], lists: &[&Series]) -> bool {
    let (read, unread) = fragments(text);
    if unread && may_name_a_range(text) {
        return true;
    }
    let mut found = Vec::new();
    read.iter().for_each(|parsed| calls(parsed, &mut found));
    if !found
        .iter()
        .any(|(entry, _)| RANGES.contains(entry) || *entry == CUMULATIVE)
        && !makes_values_in_a_body(&read)
    {
        return false;
    }
    if !is_one_step(text) {
        return true;
    }
    // A reshape or a histogram can give more rows than the tables hold.
    let Some(rows) = shape_size::rows_made(&found) else {
        return true;
    };
    // A dynamic grouping and an `Expr.rolling` evaluate their expressions once for each window.
    let Some(windows) = window_size::evaluation_windows(&read, tables) else {
        return true;
    };
    let tables = Tables::of(tables, lists).paired(&found).widened(rows);
    let evaluations = evaluations(&found, &tables, &[&MANY_EVALUATIONS]).saturating_mul(windows);
    let mut total = 0_u128;
    for call in bodies::placed(&read, tables) {
        if call.entry == CUMULATIVE {
            let Some(elements) = call.body_runs else {
                return true;
            };
            total = total.saturating_add(elements.saturating_mul(evaluations));
        }
        let counted = RANGES.contains(&call.entry)
            || (OF_ONE_VALUE.contains(&call.entry) && stands_in_a_body(&call));
        if !counted {
            continue;
        }
        let (Some(runs), Some(made)) = (
            call.runs,
            values_made(call.entry, call.arguments, &call.tables(tables)),
        ) else {
            return true;
        };
        total = total.saturating_add(made.saturating_mul(evaluations).saturating_mul(runs.times));
    }
    total > MOST_RANGE_VALUES
}

/// Whether `call` stands in a body, that of the aggregate of a `pivot` among them.
fn stands_in_a_body(call: &Placed<'_>) -> bool {
    call.in_a_body || call.in_an_aggregate_of_a_pivot
}

/// Whether a range or a repeat of one value in the fragments `read` stands in a body.
fn makes_values_in_a_body(read: &[Value]) -> bool {
    bodies::any_stands(
        read,
        |entry| OF_ONE_VALUE.contains(&entry),
        stands_in_a_body,
    )
}

/// The same for the document `text` of a case: the tables are the working one and each connected
/// one, and the lists those connected.
#[must_use]
pub fn of_connections(text: &str, working: &DataFrame, connections: &Connections) -> bool {
    on_connections(text, working, connections, past_what_is_asked)
}

/// What `past` says of the document `text` of a case, on the working table and each connected one,
/// with the lists that are connected.
pub(crate) fn on_connections(
    text: &str,
    working: &DataFrame,
    connections: &Connections,
    past: fn(&str, &[&DataFrame], &[&Series]) -> bool,
) -> bool {
    let tables: Vec<&DataFrame> = std::iter::once(working)
        .chain(connections.tables().map(|(_, table)| table))
        .collect();
    let lists: Vec<&Series> = connections.lists().map(|(_, list)| list).collect();
    past(text, &tables, &lists)
}

/// The same for the document of `case`.
#[must_use]
pub fn of_case(case: &Case) -> bool {
    of_connections(&case.document.write(), &case.working, &case.connections)
}

/// Whether `step` names a range for each row, a range or a repeat of one value in a body, or
/// `cumulative_eval`. The plan of several steps holds every such step back, because a step before
/// it can make any number of rows.
#[must_use]
pub fn names_a_range(step: &Step) -> bool {
    names(step, &RANGES, may_name_a_range)
        || names(step, &[CUMULATIVE], may_name_a_range)
        || Document::new(vec![step.clone()])
            .is_ok_and(|document| makes_values_in_a_body(&fragments(&document.write()).0))
}

/// Whether `step` names one of `entries`, where its document can be written and read, and whether
/// `may_name` says that it may, where not.
pub(crate) fn names(step: &Step, entries: &[&str], may_name: fn(&str) -> bool) -> bool {
    match Document::new(vec![step.clone()]) {
        Ok(document) => {
            let (read, unread) = fragments(&document.write());
            let mut found = Vec::new();
            read.iter().for_each(|parsed| calls(parsed, &mut found));
            unread || found.iter().any(|(entry, _)| entries.contains(entry))
        }
        Err(_) => may_name(&format!("{step:?}")),
    }
}

/// The same for the one step `step`, run on `working` with `connected` as what it names. What the
/// step names that `connected` cannot give, or that cannot be read, holds it.
#[must_use]
pub fn past_what_is_asked_of_step(
    step: &Step,
    working: &DataFrame,
    connected: Connected<'_>,
) -> bool {
    names_a_range(step) && on_step(step, working, connected, past_what_is_asked)
}

/// What `past` says of the one step `step`, run on `working` with `connected` as what it names.
/// What the step names that `connected` cannot give, or that cannot be read, holds it.
pub(crate) fn on_step(
    step: &Step,
    working: &DataFrame,
    connected: Connected<'_>,
    past: fn(&str, &[&DataFrame], &[&Series]) -> bool,
) -> bool {
    let Ok(document) = Document::new(vec![step.clone()]) else {
        return true;
    };
    let text = document.write();
    let mut tables = vec![working.clone()];
    let mut lists = Vec::new();
    for name in connected_names(&text) {
        let read = catch_unwind(AssertUnwindSafe(|| connected.named(&name)));
        match read {
            Ok(Some(Named::Table(table))) => tables.push(table),
            Ok(Some(Named::List(list))) => lists.push(list),
            _ => return true,
        }
    }
    let tables: Vec<&DataFrame> = tables.iter().collect();
    let lists: Vec<&Series> = lists.iter().collect();
    past(&text, &tables, &lists)
}

#[cfg(test)]
#[path = "range_size/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "range_size/polars_counts.rs"]
mod polars_counts;
