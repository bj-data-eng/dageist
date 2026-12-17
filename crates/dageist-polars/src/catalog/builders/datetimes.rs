//! Builders of the methods of the `dt` namespace.

use super::super::{Arguments, BuildError};
use dageist_catalog::choices::{AMBIGUOUS, EPOCH_UNIT, NON_EXISTENT, TIME_UNIT};
use polars::prelude::{DataType, Expr, NULL, NonExistent, TimeUnit, TimeZone, lit};

pub(super) fn dt_date(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().date())
}

pub(super) fn dt_time(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().time())
}

pub(super) fn dt_offset_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().offset_by(arguments.required_expression("by")?))
}

pub(super) fn dt_truncate(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().truncate(arguments.required_expression("every")?))
}

pub(super) fn dt_round(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().round(arguments.required_expression("every")?))
}

pub(super) fn dt_month_start(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().month_start())
}

pub(super) fn dt_total_days(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_days(arguments.boolean("fractional", false)?))
}

pub(super) fn dt_century(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().century())
}

pub(super) fn dt_day(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().day())
}

pub(super) fn dt_days_in_month(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().days_in_month())
}

pub(super) fn dt_iso_year(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().iso_year())
}

pub(super) fn dt_millennium(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().millennium())
}

pub(super) fn dt_month(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().month())
}

pub(super) fn dt_month_end(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().month_end())
}

pub(super) fn dt_ordinal_day(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().ordinal_day())
}

pub(super) fn dt_quarter(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().quarter())
}

pub(super) fn dt_week(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().week())
}

pub(super) fn dt_weekday(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().weekday())
}

pub(super) fn dt_year(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().year())
}

pub(super) fn dt_is_leap_year(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().is_leap_year())
}

pub(super) fn dt_hour(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().hour())
}

pub(super) fn dt_minute(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().minute())
}

pub(super) fn dt_millisecond(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().millisecond())
}

pub(super) fn dt_microsecond(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().microsecond())
}

pub(super) fn dt_nanosecond(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().nanosecond())
}

/// The second of the minute, with its fractional seconds as Python writes it: the integer
/// second and its nanoseconds over a billion.
pub(super) fn dt_second(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.boolean("fractional", false)? {
        expr.clone().dt().second() + expr.dt().nanosecond() / lit(1_000_000_000.0)
    } else {
        expr.dt().second()
    })
}

pub(super) fn dt_total_hours(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_hours(arguments.boolean("fractional", false)?))
}

pub(super) fn dt_total_minutes(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_minutes(arguments.boolean("fractional", false)?))
}

pub(super) fn dt_total_seconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_seconds(arguments.boolean("fractional", false)?))
}

pub(super) fn dt_total_milliseconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_milliseconds(arguments.boolean("fractional", false)?))
}

pub(super) fn dt_total_microseconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_microseconds(arguments.boolean("fractional", false)?))
}

pub(super) fn dt_total_nanoseconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_nanoseconds(arguments.boolean("fractional", false)?))
}

/// The time unit given for `parameter`, which is one of `words`.
pub(super) fn time_unit(
    arguments: &Arguments,
    parameter: &'static str,
    words: &[&'static str],
    default: Option<&'static str>,
) -> Result<TimeUnit, BuildError> {
    let word = match (arguments.get(parameter), default) {
        (None, None) => {
            return Err(BuildError::Missing {
                parameter: parameter.into(),
            });
        }
        (_, default) => arguments.choice(parameter, words, default.unwrap_or(words[0]))?,
    };
    Ok(match word {
        "ns" => TimeUnit::Nanoseconds,
        "ms" => TimeUnit::Milliseconds,
        _ => TimeUnit::Microseconds,
    })
}

pub(super) fn dt_base_utc_offset(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().base_utc_offset())
}

pub(super) fn dt_dst_offset(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().dst_offset())
}

/// A `Datetime` converted to the time zone, which keeps its instant and changes its local time.
/// Python takes a zone only, so `None` is refused.
pub(super) fn dt_convert_time_zone(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let zone = arguments
        .time_zone("time_zone", false)?
        .unwrap_or(TimeZone::UTC);
    Ok(expr.dt().convert_time_zone(zone))
}

/// A `Datetime` replaced in the time zone, which keeps its local time and changes its instant, or
/// made naive where the zone is `None`. An ambiguous or a nonexistent local time is resolved by
/// the words given.
pub(super) fn dt_replace_time_zone(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let zone = arguments.time_zone("time_zone", true)?;
    let ambiguous = arguments.choice("ambiguous", AMBIGUOUS, "raise")?;
    let non_existent = match arguments.choice("non_existent", NON_EXISTENT, "raise")? {
        "null" => NonExistent::Null,
        _ => NonExistent::Raise,
    };
    Ok(expr
        .dt()
        .replace_time_zone(zone, lit(ambiguous), non_existent))
}

pub(super) fn dt_combine(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().combine(
        arguments.required_expression("time")?,
        time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?,
    ))
}

/// A component of a `Datetime` that is left as it is where it is not given: Python gives each a
/// null.
pub(super) fn dt_replace(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let part = |name: &'static str| -> Result<Expr, BuildError> {
        Ok(arguments.expression(name)?.unwrap_or_else(|| lit(NULL)))
    };
    let ambiguous = arguments.choice("ambiguous", AMBIGUOUS, "raise")?;
    Ok(expr.dt().replace(
        part("year")?,
        part("month")?,
        part("day")?,
        part("hour")?,
        part("minute")?,
        part("second")?,
        part("microsecond")?,
        lit(ambiguous),
    ))
}

pub(super) fn dt_strftime(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let format = arguments.string("format")?.ok_or(BuildError::Missing {
        parameter: "format".into(),
    })?;
    Ok(expr.dt().strftime(&format))
}

/// A temporal value as a string, in ISO form where Python's `to_string` is given no format.
pub(super) fn dt_to_string(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let format = arguments
        .string("format")?
        .unwrap_or_else(|| "iso".to_owned());
    Ok(expr.dt().to_string(&format))
}

pub(super) fn dt_cast_time_unit(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .cast_time_unit(time_unit(arguments, "time_unit", TIME_UNIT, None)?))
}

pub(super) fn dt_timestamp(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .timestamp(time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?))
}

/// The time since the Unix epoch in the unit asked for, as Python computes it: a timestamp in
/// the three units of a time unit, an integer number of seconds from one in milliseconds, and
/// an integer number of days from the date.
pub(super) fn dt_epoch(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(match arguments.choice("time_unit", EPOCH_UNIT, "us")? {
        "s" => expr
            .dt()
            .timestamp(TimeUnit::Milliseconds)
            .floor_div(lit(1000_i64)),
        "d" => expr.cast(DataType::Date).cast(DataType::Int32),
        _ => expr
            .dt()
            .timestamp(time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?),
    })
}
