//! Builders of the functions that start an expression.

use super::super::refusals::repeat_count;
use super::super::{Argument, Arguments, BuildError, backend_error};
use super::datetimes::time_unit;
use super::reading::{optional_dtype, refused, required_columns, whole};
use dageist_catalog::choices::{AMBIGUOUS, CLOSED, EPOCH_UNIT, TIME_UNIT};
use dageist_catalog::moment::{Part as MomentPart, Parts as MomentParts, nanosecond_refusal};
use polars::lazy::dsl::{date_range, time_range};
use polars::prelude::{
    AnyValue, ClosedInterval, ClosedWindow, DataType, DatetimeArgs, Duration, DurationArgs, Expr,
    NULL, NamedFrom, Operator, PolarsError, Scalar, Series, TimeUnit, binary_expr, col, cols,
    datetime, datetime_range, duration, element, int_range, linear_space, lit, repeat,
};

pub(super) fn polars_col(arguments: &Arguments) -> Result<Expr, BuildError> {
    let mut names = required_columns(arguments, "name")?;
    let one_name = names.len() == 1;
    let more = arguments.columns("more_names")?;
    if one_name && more.is_empty() {
        return Ok(col(names.remove(0)));
    }
    names.extend(more);
    Ok(cols(names).as_expr())
}

pub(super) fn polars_element(_: &Arguments) -> Result<Expr, BuildError> {
    Ok(element())
}

/// A literal as Python's `lit` makes one of a value it is given without a dtype: a number typed
/// without a dtype stays loose, as in Python, and Polars gives it the dtype its other operand
/// needs, or the narrowest it fits.
pub(super) fn untyped_literal(
    parameter: &'static str,
    value: &Argument,
) -> Result<Expr, BuildError> {
    match value {
        Argument::Integer(value) => Ok(lit(*value)),
        Argument::Float(value) => Ok(lit(*value)),
        Argument::String(value) => Ok(lit(value.as_str())),
        Argument::Flag(Some(value)) => Ok(lit(*value)),
        Argument::Flag(None) => Ok(lit(NULL)),
        other => Err(Arguments::wrong(
            parameter,
            "a number, text or a flag",
            other,
        )),
    }
}

pub(super) fn polars_lit(arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.flag("allow_object", false)? {
        return Err(refused(
            "allow_object is for a Python object, which a step cannot hold",
        ));
    }
    let value = arguments.get("value").ok_or(BuildError::Missing {
        parameter: "value".into(),
    })?;
    let dtype = match arguments.get("dtype") {
        None => None,
        Some(Argument::Dtype(dtype)) => Some(dtype),
        Some(other) => return Err(Arguments::wrong("dtype", "a dtype", other)),
    };
    let Some(dtype) = dtype else {
        return untyped_literal("value", value);
    };
    Ok(lit(typed_literal(value, dtype)?))
}

/// The scalar that `polars.lit` makes of `value` given `dtype`: Python casts a one-value series
/// of the value to the dtype, strictly, and makes a scalar of it. It is the one place a document's
/// literal becomes a typed value of Polars, which the walk asks as the step engine does.
pub(crate) fn typed_literal(value: &Argument, dtype: &DataType) -> Result<Scalar, BuildError> {
    let name = "literal".into();
    let series = match value {
        Argument::Integer(value) => Series::new(name, [*value]),
        Argument::Float(value) => Series::new(name, [*value]),
        Argument::String(value) => Series::new(name, [value.as_str()]),
        Argument::Flag(Some(value)) => Series::new(name, [*value]),
        Argument::Flag(None) => Series::new_null(name, 1),
        other => return Err(Arguments::wrong("value", "a number, text or a flag", other)),
    }
    .strict_cast(dtype)
    .map_err(backend_error)?;
    Ok(Scalar::new(
        series.dtype().clone(),
        series.get(0).map_err(backend_error)?.into_static(),
    ))
}

/// A part of a date or a time that is not given, which Python makes the number 0.
fn part_or_zero(arguments: &Arguments, parameter: &'static str) -> Result<Expr, BuildError> {
    Ok(arguments.expression(parameter)?.unwrap_or_else(|| lit(0)))
}

/// `polars.date`: Python makes a moment of the three parts and keeps its date, named `date`.
pub(super) fn polars_date(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(datetime(DatetimeArgs::new(
        arguments.required_expression("year")?,
        arguments.required_expression("month")?,
        arguments.required_expression("day")?,
    ))
    .cast(DataType::Date)
    .alias("date"))
}

/// `polars.time`: Python makes a moment on the first of January 1970 of the parts and keeps its
/// time, named `time`.
pub(super) fn polars_time(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(datetime(DatetimeArgs {
        hour: part_or_zero(arguments, "hour")?,
        minute: part_or_zero(arguments, "minute")?,
        second: part_or_zero(arguments, "second")?,
        microsecond: part_or_zero(arguments, "microsecond")?,
        ..DatetimeArgs::default()
    })
    .cast(DataType::Time)
    .alias("time"))
}

/// `polars.datetime`: a moment of the parts, in the unit and the zone given, where a clock read
/// twice is resolved by the word `ambiguous`.
pub(super) fn polars_datetime(arguments: &Arguments) -> Result<Expr, BuildError> {
    let time_zone = match arguments.get("time_zone") {
        None => None,
        Some(_) => arguments.time_zone("time_zone", true)?,
    };
    let parts = DatetimeArgs {
        year: arguments.required_expression("year")?,
        month: arguments.required_expression("month")?,
        day: arguments.required_expression("day")?,
        hour: part_or_zero(arguments, "hour")?,
        minute: part_or_zero(arguments, "minute")?,
        second: part_or_zero(arguments, "second")?,
        microsecond: part_or_zero(arguments, "microsecond")?,
        time_unit: time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?,
        time_zone,
        ambiguous: lit(arguments.choice("ambiguous", AMBIGUOUS, "raise")?),
    };
    // Polars unwraps the conversion of a moment that nanoseconds do not hold and panics on it, in
    // every build, when it runs the rows: it is refused here, and so is a part the rows decide.
    if parts.time_unit == TimeUnit::Nanoseconds
        && let Some(refusal) = nanosecond_refusal(&moment_parts(&parts))
    {
        return Err(BuildError::NanosecondMoment(refusal));
    }
    Ok(datetime(parts))
}

/// The parts of a moment, as they are typed in: a number, or what the rows decide.
fn moment_parts(args: &DatetimeArgs) -> MomentParts {
    MomentParts {
        year: moment_part(&args.year),
        month: moment_part(&args.month),
        day: moment_part(&args.day),
        hour: moment_part(&args.hour),
        minute: moment_part(&args.minute),
        second: moment_part(&args.second),
        microsecond: moment_part(&args.microsecond),
    }
}

/// A part of a moment: a number typed in, whole or with a fraction, or what the rows decide.
fn moment_part(expression: &Expr) -> MomentPart {
    let Expr::Literal(value) = expression else {
        return MomentPart::Rows;
    };
    match value.to_any_value() {
        Some(AnyValue::Float32(number)) => MomentPart::Fraction(f64::from(number)),
        Some(AnyValue::Float64(number)) => MomentPart::Fraction(number),
        Some(
            number @ (AnyValue::Int8(_)
            | AnyValue::Int16(_)
            | AnyValue::Int32(_)
            | AnyValue::Int64(_)
            | AnyValue::UInt8(_)
            | AnyValue::UInt16(_)
            | AnyValue::UInt32(_)
            | AnyValue::UInt64(_)),
        ) => number
            .extract::<i64>()
            .map_or(MomentPart::Fraction(f64::INFINITY), MomentPart::Whole),
        _ => MomentPart::Rows,
    }
}

/// `polars.duration`: a length of time of the parts, in the unit given, or in nanoseconds where
/// nanoseconds are given and no unit is, as Python infers it, and in microseconds otherwise.
pub(super) fn polars_duration(arguments: &Arguments) -> Result<Expr, BuildError> {
    let time_unit = if arguments.get("time_unit").is_some() {
        time_unit(arguments, "time_unit", TIME_UNIT, None)?
    } else if arguments.get("nanoseconds").is_some() {
        TimeUnit::Nanoseconds
    } else {
        TimeUnit::Microseconds
    };
    Ok(duration(DurationArgs {
        weeks: part_or_zero(arguments, "weeks")?,
        days: part_or_zero(arguments, "days")?,
        hours: part_or_zero(arguments, "hours")?,
        minutes: part_or_zero(arguments, "minutes")?,
        seconds: part_or_zero(arguments, "seconds")?,
        milliseconds: part_or_zero(arguments, "milliseconds")?,
        microseconds: part_or_zero(arguments, "microseconds")?,
        nanoseconds: part_or_zero(arguments, "nanoseconds")?,
        time_unit,
    }))
}

/// `polars.from_epoch`: a count since the start of 1970 as Python reads it: a date for days, a
/// moment in microseconds for seconds and milliseconds, which it scales by an `Int64`, and a
/// moment in the unit itself for microseconds and nanoseconds.
pub(super) fn polars_from_epoch(arguments: &Arguments) -> Result<Expr, BuildError> {
    let count = arguments.required_expression("column")?;
    let scaled = |scale: i64| {
        binary_expr(
            count.clone(),
            Operator::Multiply,
            lit(Scalar::new(DataType::Int64, AnyValue::Int64(scale))),
        )
        .cast(DataType::Datetime(TimeUnit::Microseconds, None))
    };
    Ok(match arguments.choice("time_unit", EPOCH_UNIT, "s")? {
        "d" => count.cast(DataType::Date),
        "s" => scaled(1_000_000),
        "ms" => scaled(1_000),
        "ns" => count.cast(DataType::Datetime(TimeUnit::Nanoseconds, None)),
        _ => count.cast(DataType::Datetime(TimeUnit::Microseconds, None)),
    })
}

/// `eager` is Python's choice of a series over a plan, which a step never makes.
pub(in crate::catalog) fn lazily(arguments: &Arguments) -> Result<(), BuildError> {
    if arguments.flag("eager", false)? {
        return Err(refused(
            "eager makes a series where a step makes a plan, so a step is always lazy",
        ));
    }
    Ok(())
}

/// How a range treats its two ends, as the word of `closed` says.
fn closed_window(arguments: &Arguments) -> Result<ClosedWindow, BuildError> {
    Ok(match arguments.choice("closed", CLOSED, "both")? {
        "left" => ClosedWindow::Left,
        "right" => ClosedWindow::Right,
        "none" => ClosedWindow::None,
        _ => ClosedWindow::Both,
    })
}

/// The interval a range steps by, which Polars parses from the text and refuses where it is none.
fn interval(
    arguments: &Arguments,
    default: &'static str,
) -> Result<(String, Duration), BuildError> {
    let text = match arguments.get("interval") {
        None => default.to_owned(),
        Some(_) => arguments.duration("interval")?,
    };
    let parsed = Duration::try_parse(&text).map_err(backend_error)?;
    Ok((text, parsed))
}

/// `polars.int_range`: whole numbers from `start` up to but not including `end`, stepping by
/// `step`. Python reads one bound as the end, from 0.
pub(super) fn polars_int_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let start = arguments.expression("start")?.unwrap_or_else(|| lit(0));
    let (start, end) = match arguments.expression("end")? {
        Some(end) => (start, end),
        None => (lit(0), start),
    };
    let dtype = optional_dtype(arguments, "dtype")?.unwrap_or(DataType::Int64);
    Ok(int_range(start, end, whole(arguments, "step", 1)?, dtype))
}

/// `polars.date_range`: the dates from `start` to `end`, an interval apart.
pub(super) fn polars_date_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (_, interval) = interval(arguments, "1d")?;
    date_range(
        Some(arguments.required_expression("start")?),
        Some(arguments.required_expression("end")?),
        Some(interval),
        None,
        closed_window(arguments)?,
    )
    .map_err(backend_error)
}

/// `polars.datetime_range`: the moments from `start` to `end`, an interval apart, in the unit and
/// the zone given. Python counts in nanoseconds where the interval says them and no unit is given.
pub(super) fn polars_datetime_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (text, interval) = interval(arguments, "1d")?;
    let time_unit = match arguments.get("time_unit") {
        None if text.contains("ns") => Some(TimeUnit::Nanoseconds),
        None => None,
        Some(_) => Some(time_unit(arguments, "time_unit", TIME_UNIT, None)?),
    };
    let time_zone = match arguments.get("time_zone") {
        None => None,
        Some(_) => arguments.time_zone("time_zone", true)?,
    };
    datetime_range(
        Some(arguments.required_expression("start")?),
        Some(arguments.required_expression("end")?),
        Some(interval),
        None,
        closed_window(arguments)?,
        time_unit,
        time_zone,
    )
    .map_err(backend_error)
}

/// A time of day, as the nanoseconds since midnight Python's `time` is.
pub(crate) fn time_of_day(hours: i64, minutes: i64, seconds: i64, microseconds: i64) -> Expr {
    let nanoseconds = (((hours * 60 + minutes) * 60 + seconds) * 1_000_000 + microseconds) * 1_000;
    lit(Scalar::new(DataType::Time, AnyValue::Time(nanoseconds)))
}

/// `polars.time_range`: the times of day from `start`, midnight, to `end`, the last microsecond of
/// the day, an interval apart. Python refuses an interval of days, weeks, months and years.
pub(super) fn polars_time_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (text, interval) = interval(arguments, "1h")?;
    for unit in ["y", "mo", "w", "d"] {
        if text.contains(unit) {
            return Err(backend_error(PolarsError::InvalidOperation(
                format!("invalid interval unit for time_range: found '{unit}'").into(),
            )));
        }
    }
    let start = arguments
        .expression("start")?
        .unwrap_or_else(|| time_of_day(0, 0, 0, 0));
    let end = arguments
        .expression("end")?
        .unwrap_or_else(|| time_of_day(23, 59, 59, 999_999));
    Ok(time_range(start, end, interval, closed_window(arguments)?))
}

/// `polars.linear_space`: `num_samples` numbers or moments evenly from `start` to `end`.
pub(super) fn polars_linear_space(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let closed = match arguments.choice("closed", CLOSED, "both")? {
        "left" => ClosedInterval::Left,
        "right" => ClosedInterval::Right,
        "none" => ClosedInterval::None,
        _ => ClosedInterval::Both,
    };
    Ok(linear_space(
        arguments.required_expression("start")?,
        arguments.required_expression("end")?,
        arguments.required_expression("num_samples")?,
        closed,
    ))
}

/// `polars.repeat`: `n` copies of one value, as the dtype given where one is.
pub(super) fn polars_repeat(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let value = arguments.required_expression("value")?;
    let value = match optional_dtype(arguments, "dtype")? {
        Some(dtype) => value.cast(dtype),
        None => value,
    };
    Ok(repeat(
        value,
        repeat_count(arguments.required_expression("n")?),
    ))
}
