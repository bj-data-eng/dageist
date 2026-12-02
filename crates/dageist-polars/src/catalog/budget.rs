//! How a call is kept to the budget of values one call may make.
//!
//! Polars builds a range, a repeat, a padded text or a split text at once and refuses no size
//! first, so the builders of those calls hold the budget themselves. A count typed in is refused
//! where the call is built, with a typed [`BuildError`]. A count the rows decide is wrapped in a
//! check that Polars runs before the call it is an argument of: the check reads the count, and
//! ends the run with an error that says the budget where the count passes it, so that the call
//! never makes a value. The check is a function of the arguments only, so it runs as the arguments
//! are evaluated, in every mode and engine of Polars, and it passes the values on unchanged.
//!
//! The error of a check is a Polars error whose words begin with a marker and name what the call
//! made, which [`over_budget_of`] reads back where a run is collected, so that the engine answers
//! with the typed refusal and not with Polars' words.

use dageist_engine_contract::limits::{Limit, LimitExceeded};
use dageist_engine_contract::{BuildError, EngineError};
use polars::prelude::{
    AnyValue, ChunkAgg, Column, DataType, Duration, Expr, Field, PolarsError, PolarsResult,
    TimeUnit, TimeZone,
};

/// The words every error of a check begins with.
const MARKER: &str = "value budget";

/// Wraps `count`, a count or a length the rows decide, in a check that ends the run with the error
/// of the budget where a value of it, with `extra` for what the call adds to it, is more than
/// `limit` allows; or refuses it where it is typed in.
///
/// # Errors
///
/// A [`BuildError::OverBudget`] that names `parameter`, for a count typed in that passes the
/// budget.
pub(super) fn counted(
    parameter: &'static str,
    limit: Limit,
    extra: u64,
    count: Expr,
) -> Result<Expr, BuildError> {
    if let Some(number) = typed_whole(&count) {
        // A count below nothing is Polars' to refuse.
        if let Ok(number) = u64::try_from(number) {
            refuse_typed(parameter, limit, number.saturating_add(extra))?;
        }
        return Ok(count);
    }
    Ok(count.map(
        move |column: Column| {
            if let Some(most) = most_of(&column) {
                limit
                    .check_made(most.saturating_add(extra))
                    .map_err(error_of)?;
            }
            Ok(column)
        },
        |_, field| passed(field),
    ))
}

/// Refuses a count that is typed in where it passes the budget.
///
/// # Errors
///
/// A [`BuildError::OverBudget`] that names `parameter`.
pub(super) fn refuse_typed(
    parameter: &'static str,
    limit: Limit,
    count: u64,
) -> Result<(), BuildError> {
    limit
        .check_made(count)
        .map_err(|exceeded| BuildError::OverBudget {
            parameter: parameter.into(),
            exceeded,
        })
}

/// How far apart the values of a range are, at the least.
#[derive(Clone, Copy)]
pub(super) enum Step {
    /// A whole number a step of an `int_range` counts by.
    Whole(i64),
    /// An interval, whether the range is made in a time zone other than UTC, where a day and a
    /// week are shorter where the clocks go forward (a bound made in such a zone makes it so too),
    /// and the unit the range is made in where it is given, and otherwise that of its bounds.
    Interval {
        interval: Interval,
        zoned: bool,
        unit: Option<TimeUnit>,
    },
}

/// The amounts of an interval: its months, weeks, days and nanoseconds.
#[derive(Clone, Copy)]
pub(crate) struct Interval {
    months: i64,
    weeks: i64,
    days: i64,
    nanoseconds: i64,
}

impl Interval {
    pub(crate) fn of(interval: &Duration) -> Self {
        Self {
            months: interval.months(),
            weeks: interval.weeks(),
            days: interval.days(),
            nanoseconds: interval.nanoseconds(),
        }
    }

    /// The shortest step this interval makes in a range counted in ticks of `tick` nanoseconds, in
    /// nanoseconds: a month is 28 days, and a day is 23 hours in a time zone other than UTC, where
    /// the clocks may go forward, and 24 otherwise. Polars cuts the nanoseconds of an interval to
    /// the unit its range is made in, by whole division, so that 1500 nanoseconds in microseconds
    /// is one microsecond, and one that is less than a tick steps by nothing, which it refuses.
    pub(crate) fn shortest(self, zoned: bool, tick: i128) -> i128 {
        const HOUR: i128 = 3_600_000_000_000;
        let day = if zoned { 23 } else { 24 } * HOUR;
        let tick = tick.max(1);
        i128::from(self.months) * 28 * 24 * HOUR
            + i128::from(self.weeks) * 7 * day
            + i128::from(self.days) * day
            + i128::from(self.nanoseconds) / tick * tick
    }
}

/// Whether a range is made in a time zone other than UTC, where a day may be shorter: the zone it
/// is given, or where it is given none, a zone its bounds are made in.
pub(crate) fn is_zoned<'a>(
    given: Option<&TimeZone>,
    bounds: impl IntoIterator<Item = &'a DataType>,
) -> bool {
    match given {
        Some(zone) => *zone != TimeZone::UTC,
        None => bounds.into_iter().any(
            |dtype| matches!(dtype, DataType::Datetime(_, Some(zone)) if *zone != TimeZone::UTC),
        ),
    }
}

/// The nanoseconds of a tick of a range made in `unit`, or where none is given in the finest unit
/// of its `bounds`, and otherwise in microseconds, as Polars makes it.
pub(crate) fn tick_of<'a>(
    unit: Option<TimeUnit>,
    bounds: impl IntoIterator<Item = &'a DataType>,
) -> i128 {
    let finest = bounds
        .into_iter()
        .filter_map(|dtype| match dtype {
            DataType::Datetime(unit, _) => Some(*unit),
            _ => None,
        })
        .min_by_key(|unit| match unit {
            TimeUnit::Nanoseconds => 0,
            TimeUnit::Microseconds => 1,
            TimeUnit::Milliseconds => 2,
        });
    match unit.or(finest) {
        Some(TimeUnit::Nanoseconds) => 1,
        Some(TimeUnit::Milliseconds) => 1_000_000,
        Some(TimeUnit::Microseconds) | None => 1_000,
    }
}

/// The field of a column that a check passes on, whose dtype Polars needs to know where it is the
/// dtype of a number typed in that no dtype is chosen for yet.
fn passed(field: &Field) -> PolarsResult<Field> {
    Ok(Field::new(
        field.name().clone(),
        field.dtype().clone().materialize_unknown(true)?,
    ))
}

/// Wraps the bound of a range that is not a number typed in, or `start` where both are, in a check
/// that reads both bounds and ends the run with the error of the budget where the range would make
/// more values than one call may, and passes the bound on unchanged. A range of whole numbers whose
/// bounds are both typed in is refused where it is built.
///
/// # Errors
///
/// A [`BuildError::OverBudget`] for a range of whole numbers typed in that passes the budget.
pub(super) fn ranged(start: Expr, end: Expr, step: Step) -> Result<(Expr, Expr), BuildError> {
    let (first, last) = (typed_whole(&start), typed_whole(&end));
    if let (Step::Whole(by), Some(first), Some(last)) = (step, first, last) {
        let count = whole_values(first, last, i128::from(by));
        refuse_typed(
            "end",
            Limit::MadeValues,
            u64::try_from(count).unwrap_or(u64::MAX),
        )?;
        return Ok((start, end));
    }
    // A number typed in has no dtype yet, and is left as it is: the bound that the rows decide is
    // the one that is wrapped, and the other is read beside it.
    let wrap_end = first.is_some();
    let (wrapped, beside) = if wrap_end { (end, start) } else { (start, end) };
    let checked = wrapped.map_many(
        move |columns: &mut [Column]| {
            if let [wrapped, beside] = columns {
                let (start, end) = if wrap_end {
                    (&*beside, &*wrapped)
                } else {
                    (&*wrapped, &*beside)
                };
                if let Some(count) = values_between(start, end, step) {
                    Limit::MadeValues.check_made(count).map_err(error_of)?;
                }
            }
            Ok(std::mem::take(&mut columns[0]))
        },
        std::slice::from_ref(&beside),
        |_, fields| passed(&fields[0]),
    );
    Ok(if wrap_end {
        (beside, checked)
    } else {
        (checked, beside)
    })
}

/// The most values a range of whole numbers from `first` up to but not including `last` makes
/// stepping by `by`.
pub(crate) fn whole_values(first: i128, last: i128, by: i128) -> u128 {
    let (distance, by) = if by > 0 {
        (last - first, by)
    } else {
        (first - last, -by)
    };
    if distance > 0 && by > 0 {
        ((distance + by - 1) / by).unsigned_abs()
    } else {
        0
    }
}

/// The most values a range of moments from `first` to `last` makes where no step is shorter than
/// `step`, both counted in the same unit, or none where the range runs backwards.
pub(crate) fn most_values(first: i128, last: i128, step: i128) -> Option<u128> {
    (first <= last).then(|| last.abs_diff(first) / step.unsigned_abs().max(1) + 1)
}

/// What a range of the two bounds makes, as far as their values say, or nothing where they do not
/// say it: a bound that holds no value, or that no range counts.
fn values_between(start: &Column, end: &Column, step: Step) -> Option<u64> {
    let count = match step {
        Step::Whole(by) => whole_values(whole_of(start)?, whole_of(end)?, i128::from(by)),
        Step::Interval {
            interval,
            zoned,
            unit,
        } => {
            let bounds = [start.dtype(), end.dtype()];
            let zoned = zoned || is_zoned(None, bounds);
            // An interval cut to nothing is Polars' to refuse, before it makes a value.
            let step = interval.shortest(zoned, tick_of(unit, bounds));
            if step <= 0 {
                return None;
            }
            most_values(nanoseconds_of(start)?, nanoseconds_of(end)?, step)?
        }
    };
    Some(u64::try_from(count).unwrap_or(u64::MAX))
}

fn first_value(column: &Column, dtype: &DataType) -> Option<AnyValue<'static>> {
    let cast = column.to_physical_repr().cast(dtype).ok()?;
    if cast.is_empty() {
        return None;
    }
    cast.get(0).ok().map(AnyValue::into_static)
}

fn whole_of(column: &Column) -> Option<i128> {
    match first_value(column, &DataType::Int128)? {
        AnyValue::Int128(value) => Some(value),
        _ => None,
    }
}

/// The nanoseconds a moment, a date or a time of day is from its origin.
fn nanoseconds_of(column: &Column) -> Option<i128> {
    let scale: i128 = match column.dtype() {
        DataType::Date => 86_400_000_000_000,
        DataType::Datetime(unit, _) => match unit {
            polars::prelude::TimeUnit::Nanoseconds => 1,
            polars::prelude::TimeUnit::Microseconds => 1_000,
            polars::prelude::TimeUnit::Milliseconds => 1_000_000,
        },
        DataType::Time => 1,
        _ => return None,
    };
    match first_value(column, &DataType::Int64)? {
        AnyValue::Int64(value) => Some(i128::from(value) * scale),
        _ => None,
    }
}

/// The most a column of counts holds, as a whole number, where it holds one.
fn most_of(column: &Column) -> Option<u64> {
    let floats = column.cast(&DataType::Float64).ok()?;
    let most = floats.as_materialized_series().f64().ok()?.max()?;
    if most.is_nan() || most <= 0.0 {
        return None;
    }
    // A count beyond what a `u64` holds is far past the budget.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(most.ceil() as u64)
}

/// The number a literal is, where the expression is one whole number typed in.
fn typed_whole(expression: &Expr) -> Option<i128> {
    let Expr::Literal(value) = expression else {
        return None;
    };
    match value.to_any_value()? {
        AnyValue::Int8(number) => Some(i128::from(number)),
        AnyValue::Int16(number) => Some(i128::from(number)),
        AnyValue::Int32(number) => Some(i128::from(number)),
        AnyValue::Int64(number) => Some(i128::from(number)),
        AnyValue::UInt8(number) => Some(i128::from(number)),
        AnyValue::UInt16(number) => Some(i128::from(number)),
        AnyValue::UInt32(number) => Some(i128::from(number)),
        AnyValue::UInt64(number) => Some(i128::from(number)),
        _ => None,
    }
}

fn limit_word(limit: Limit) -> Option<&'static str> {
    match limit {
        Limit::MadeValues => Some("values"),
        Limit::MadeCharacters => Some("characters"),
        Limit::MadeZeros => Some("zeros"),
        Limit::MadeFields => Some("fields"),
        _ => None,
    }
}

/// The error of a check, whose first words say what [`over_budget_of`] reads back.
fn error_of(exceeded: LimitExceeded) -> PolarsError {
    PolarsError::ComputeError(
        format!(
            "{MARKER} [{} {}]: {exceeded}",
            limit_word(exceeded.limit()).unwrap_or("values"),
            exceeded.requested()
        )
        .into(),
    )
}

/// What a call was refused for, where `error` is the error of a check, which may be wrapped in the
/// context Polars adds to the error of an expression.
#[must_use]
pub(crate) fn over_budget_of(error: &PolarsError) -> Option<LimitExceeded> {
    match error {
        PolarsError::ComputeError(message) => read(message.as_ref()),
        PolarsError::Context { error, .. }
        | PolarsError::ExprContext { error, .. }
        | PolarsError::Attached { error, .. } => over_budget_of(error),
        _ => None,
    }
}

fn read(message: &str) -> Option<LimitExceeded> {
    let inside = message
        .strip_prefix(MARKER)?
        .strip_prefix(" [")?
        .split_once("]: ")?
        .0;
    let (word, count) = inside.split_once(' ')?;
    let limit = match word {
        "values" => Limit::MadeValues,
        "characters" => Limit::MadeCharacters,
        "zeros" => Limit::MadeZeros,
        "fields" => Limit::MadeFields,
        _ => return None,
    };
    Some(LimitExceeded::new(limit, count.parse().ok()?))
}

/// The error a run is refused with where `error` is the error of a check, and otherwise the
/// diagnostic of Polars, under the context of the operation that collected.
pub(crate) fn engine_error(context: &'static str, error: PolarsError) -> EngineError {
    match over_budget_of(&error) {
        Some(exceeded) => EngineError::limit_exceeded(exceeded),
        None => EngineError::with_backend(context, error),
    }
}

#[cfg(test)]
mod tests {
    fn interval(text: &str) -> Interval {
        Interval::of(&Duration::try_parse(text).expect("a duration"))
    }

    const US: i128 = 1_000;
    const MS: i128 = 1_000_000;

    #[test]
    fn the_nanoseconds_of_an_interval_are_cut_to_the_unit_the_range_is_made_in() {
        // 1500 nanoseconds in microseconds is one microsecond: Polars divides whole.
        assert_eq!(interval("1500ns").shortest(false, US), US);
        assert_eq!(interval("1999ns").shortest(false, US), US);
        assert_eq!(interval("2500ns").shortest(false, US), 2 * US);
        assert_eq!(interval("1500us").shortest(false, MS), MS);
        assert_eq!(interval("2999us").shortest(false, MS), 2 * MS);
        // Where the unit is nanoseconds nothing is cut.
        assert_eq!(interval("1500ns").shortest(false, 1), 1_500);
        // An interval below a tick steps by nothing, which Polars refuses.
        assert_eq!(interval("999ns").shortest(false, US), 0);
        assert_eq!(interval("500us").shortest(false, MS), 0);
    }

    #[test]
    fn a_month_is_twenty_eight_days_and_a_day_in_a_zone_twenty_three_hours() {
        const HOUR: i128 = 3_600_000_000_000;
        assert_eq!(interval("1mo").shortest(false, US), 28 * 24 * HOUR);
        assert_eq!(interval("1d").shortest(false, US), 24 * HOUR);
        assert_eq!(interval("1d").shortest(true, US), 23 * HOUR);
        assert_eq!(interval("1w").shortest(false, US), 7 * 24 * HOUR);
        assert_eq!(interval("1w").shortest(true, US), 7 * 23 * HOUR);
        // The parts that are no whole tick are cut, and the rest stays.
        assert_eq!(interval("1d1500ns").shortest(false, US), 24 * HOUR + US);
    }

    #[test]
    fn the_unit_of_a_range_is_the_one_given_or_the_finest_of_its_bounds() {
        let ms = DataType::Datetime(TimeUnit::Milliseconds, None);
        let us = DataType::Datetime(TimeUnit::Microseconds, None);
        assert_eq!(tick_of(Some(TimeUnit::Nanoseconds), [&ms]), 1);
        assert_eq!(tick_of(None, [&ms]), MS);
        assert_eq!(tick_of(None, [&ms, &us]), US);
        // Dates are made in microseconds.
        assert_eq!(tick_of(None, [&DataType::Date, &DataType::Date]), US);
    }

    use super::*;

    #[test]
    fn the_error_of_a_check_is_read_back_as_what_the_call_made_through_the_context_polars_adds() {
        for over in [
            LimitExceeded::new(Limit::MadeValues, 5_000_000),
            LimitExceeded::new(Limit::MadeZeros, 70_000),
            LimitExceeded::new(Limit::MadeFields, 2_000_001),
            LimitExceeded::new(Limit::MadeCharacters, 1_000_001),
        ] {
            let error = error_of(over);
            assert_eq!(over_budget_of(&error), Some(over));
            let wrapped = PolarsError::Context {
                error: Box::new(error),
                msg: "while evaluating".into(),
            };
            assert_eq!(over_budget_of(&wrapped), Some(over));
        }
        assert_eq!(
            over_budget_of(&PolarsError::ComputeError("something else".into())),
            None
        );
    }

    #[test]
    fn a_range_of_whole_numbers_counts_its_steps_up_and_down_and_none_the_wrong_way() {
        assert_eq!(whole_values(0, 10, 2), 5);
        assert_eq!(whole_values(10, 0, -3), 4);
        assert_eq!(whole_values(10, 0, 1), 0);
        assert_eq!(whole_values(0, 10, -1), 0);
        assert_eq!(
            whole_values(i128::from(i64::MIN), i128::from(i64::MAX), 1),
            (1 << 64) - 1
        );
    }

    #[test]
    fn a_range_of_moments_makes_at_most_one_more_than_its_width_in_the_shortest_step() {
        assert_eq!(most_values(0, 999_998, 1), Some(999_999));
        assert_eq!(most_values(0, 999_999, 1), Some(1_000_000));
        assert_eq!(most_values(0, 1_000_000, 1), Some(1_000_001));
        assert_eq!(most_values(5, 5, 7), Some(1));
        assert_eq!(most_values(5, 4, 1), None);
        assert!(most_values(i128::from(i64::MIN), i128::from(i64::MAX), 1).is_some());
    }
}
