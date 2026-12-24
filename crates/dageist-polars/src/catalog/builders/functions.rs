//! Builders of the root functions of expressions.

use super::super::refusals::repeat_count;
use super::super::{Argument, Arguments, BuildError, backend_error};
use super::datetimes::time_unit;
use super::reading::{integer, optional_dtype, refused, required_columns};
use crate::polars_types::python_dtype_name;
use dageist_catalog::KindName;
use dageist_catalog::choices::{AMBIGUOUS, CLOSED, DATE_DIFF_UNIT, EPOCH_UNIT, TIME_UNIT};
use dageist_catalog::datetime::{Part as DatetimePart, Parts as DatetimeParts, nanosecond_refusal};
use dageist_catalog::interval::range_interval;
use polars::chunked_array::temporal::string::StringMethods;
use polars::lazy::dsl::{
    date_diff, date_range, date_ranges, datetime_ranges, int_ranges, linear_spaces, time_range,
    time_ranges,
};
use polars::lazy::prelude::DateDiffUnit;
use polars::prelude::{
    AnyValue, ClosedInterval, ClosedWindow, DataType, DatetimeArgs, Duration, DurationArgs, Expr,
    IntoSeries, NULL, NamedFrom, Operator, PlSmallStr, PolarsError, PolarsResult, Scalar, Series,
    StringChunked, TimeUnit, TimeZone, binary_expr, col, cols, datetime, datetime_range, duration,
    element, int_range, linear_space, lit, repeat,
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

/// A literal as Python's `lit` makes one of a value it is given without a dtype: a numeric
/// literal without an explicit dtype stays dynamic, as in Python, and Polars gives it the dtype
/// its other operand needs, or the narrowest it fits.
pub(super) fn literal_without_dtype(
    parameter: &'static str,
    value: &Argument,
) -> Result<Expr, BuildError> {
    match value {
        Argument::Integer(value) => Ok(lit(*value)),
        Argument::Float(value) => Ok(lit(*value)),
        Argument::String(value) => Ok(lit(value.as_str())),
        Argument::Boolean(Some(value)) => Ok(lit(*value)),
        Argument::Boolean(None) => Ok(lit(NULL)),
        other => Err(Arguments::wrong(parameter, KindName::Literal.name(), other)),
    }
}

pub(super) fn polars_lit(arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.boolean("allow_object", false)? {
        return Err(refused(
            "`polars.lit` takes `allow_object=False` only, as a step document holds no `Object` literal. Set `allow_object=False`.",
        ));
    }
    let value = arguments.get("value").ok_or(BuildError::Missing {
        parameter: "value".into(),
    })?;
    let dtype = match arguments.get("dtype") {
        None => None,
        Some(Argument::Dtype(dtype)) => Some(dtype),
        Some(other) => return Err(Arguments::wrong("dtype", KindName::Dtype.name(), other)),
    };
    if let Argument::Many(items) = value {
        return Ok(lit(list_literal(items, dtype)?));
    }
    let Some(dtype) = dtype else {
        return literal_without_dtype("value", value);
    };
    Ok(lit(cast_literal(value, dtype)?))
}

/// The value of a list's element as Polars reads a Python one: an integer, a float, a string, a
/// Boolean or a null.
fn element_value(value: &Argument) -> Result<AnyValue<'static>, BuildError> {
    match value {
        Argument::Integer(value) => Ok(AnyValue::Int64(*value)),
        Argument::Float(value) => Ok(AnyValue::Float64(*value)),
        Argument::String(value) => Ok(AnyValue::StringOwned(value.as_str().into())),
        Argument::Boolean(Some(value)) => Ok(AnyValue::Boolean(*value)),
        Argument::Boolean(None) => Ok(AnyValue::Null),
        other => Err(Arguments::wrong("value", KindName::Literal.name(), other)),
    }
}

/// What the elements of a list literal are made of that the builders ask: whether one is a string
/// and whether one is null. An integer, a float and a Boolean are neither.
#[derive(Debug, Clone, Copy, Default)]
struct ElementDtypes {
    string: bool,
    null: bool,
}

impl ElementDtypes {
    fn of(values: &[AnyValue<'static>]) -> Self {
        let mut kinds = Self::default();
        for value in values {
            match value {
                AnyValue::Int64(_) | AnyValue::Float64(_) | AnyValue::Boolean(_) => {}
                AnyValue::StringOwned(_) => kinds.string = true,
                _ => kinds.null = true,
            }
        }
        kinds
    }
}

/// The first of `String`, `Float64` and `Int64` that one of the elements has, and the first element
/// that is not null of another dtype, which Python names where it refuses a null beside elements of
/// more than one dtype. None where the elements that are not null are of one dtype.
fn first_that_differs<'a>(
    values: &'a [AnyValue<'static>],
) -> Option<(DataType, &'a AnyValue<'static>)> {
    [DataType::String, DataType::Float64, DataType::Int64]
        .into_iter()
        .find(|dtype| values.iter().any(|value| value.dtype() == *dtype))
        .and_then(|dtype| {
            values
                .iter()
                .find(|value| !value.is_null() && value.dtype() != dtype)
                .map(|value| (dtype, value))
        })
}

/// The inner dtype of a list given no dtype: the first element that is not null sets it, a later
/// integer or Boolean is read as the float or the integer it follows, and a null among the
/// elements leaves each one to be of the type of the first. What no value of that dtype is made
/// of is refused by the strict constructor of a `Series` as the list is built, as Python's is;
/// the one thing it does not refuse is a null beside elements of more than one dtype, which is
/// refused here with the words and the variant of the error Polars raises of an unexpected value.
fn dtype_inferred_from_elements(
    values: &[AnyValue<'static>],
    kinds: ElementDtypes,
) -> Result<DataType, PolarsError> {
    let Some(first) = values.iter().find_map(|value| match value {
        AnyValue::Int64(_) => Some(DataType::Int64),
        AnyValue::Float64(_) => Some(DataType::Float64),
        AnyValue::StringOwned(_) => Some(DataType::String),
        AnyValue::Boolean(_) => Some(DataType::Boolean),
        _ => None,
    }) else {
        return Ok(DataType::Null);
    };
    if kinds.null
        && let Some((dtype, value)) = first_that_differs(values)
    {
        return Err(PolarsError::SchemaMismatch(
            format!(
                "unexpected value while building Series of type {dtype:?}; found value of type \
                 {:?}: {value}",
                value.dtype()
            )
            .into(),
        ));
    }
    Ok(first)
}

/// The `Series` that Python's constructor makes of a list of values that is given no dtype, as
/// `hist` makes of a list of edges.
pub(super) fn series_of(items: &[Argument]) -> Result<Series, BuildError> {
    let values = items
        .iter()
        .map(element_value)
        .collect::<Result<Vec<_>, _>>()?;
    let kinds = ElementDtypes::of(&values);
    dtype_inferred_from_elements(&values, kinds)
        .and_then(|element| list_elements("".into(), &values, &element, kinds))
        .map_err(backend_error)
}

/// The scalar that `polars.lit` makes of a list literal: Python makes a `Series` of one row of it,
/// as the constructor of a `Series` makes one, strictly, and takes the row as a scalar. Without a
/// dtype the first element that is not null sets the inner dtype; given a `List` dtype, the
/// elements are read as its inner dtype, a string as the `Date`, the `Datetime` or the `Time` it
/// names where the inner dtype is one; given `Null`, it is a null; any other dtype is refused:
/// Python's constructor refuses a dtype that is not nested, and an `Array` or `Struct` dtype is
/// not read here.
pub(crate) fn list_literal(
    items: &[Argument],
    dtype: Option<&DataType>,
) -> Result<Scalar, BuildError> {
    let values = items
        .iter()
        .map(element_value)
        .collect::<Result<Vec<_>, _>>()?;
    let name = "literal".into();
    let kinds = ElementDtypes::of(&values);
    let inner = match dtype {
        None => dtype_inferred_from_elements(&values, kinds)
            .and_then(|element| list_elements(name, &values, &element, kinds)),
        Some(DataType::List(element)) => list_elements(name, &values, element, kinds),
        // A list given the dtype `Null` is a null, as Python makes it.
        Some(DataType::Null) => return Ok(Scalar::new(DataType::Null, AnyValue::Null)),
        Some(_) => {
            return Err(refused(
                "A list literal has a `List` or `Array` dtype, or is a null given `Null`. Set `dtype` to a `List` dtype, or remove it.",
            ));
        }
    }
    .map_err(backend_error)?;
    Ok(Scalar::new(
        DataType::List(Box::new(inner.dtype().clone())),
        AnyValue::List(inner),
    ))
}

/// The scalar that `polars.lit` makes of `value` given `dtype`: Python casts a one-value `Series`
/// of the value to the dtype, strictly, and makes a scalar of it. It is the one location where a
/// document's literal becomes a Polars value with an explicit dtype, which the walk asks as the
/// step engine does.
pub(crate) fn cast_literal(value: &Argument, dtype: &DataType) -> Result<Scalar, BuildError> {
    let name = "literal".into();
    let series = match value {
        Argument::Integer(value) => Series::new(name, [*value]),
        Argument::Float(value) => Series::new(name, [*value]),
        Argument::String(value) => Series::new(name, [value.as_str()]),
        Argument::Boolean(Some(value)) => Series::new(name, [*value]),
        Argument::Boolean(None) => Series::new_null(name, 1),
        other => return Err(Arguments::wrong("value", KindName::Literal.name(), other)),
    }
    .strict_cast(dtype)
    .map_err(backend_error)?;
    Ok(Scalar::new(
        series.dtype().clone(),
        series.get(0).map_err(backend_error)?.into_static(),
    ))
}

/// A component of a date or a time that is not given, which Python makes the integer 0.
fn part_or_zero(arguments: &Arguments, parameter: &'static str) -> Result<Expr, BuildError> {
    Ok(arguments.expression(parameter)?.unwrap_or_else(|| lit(0)))
}

/// `polars.date`: Python makes a `Datetime` of the three components and keeps its date, named
/// `date`.
pub(super) fn polars_date(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(datetime(DatetimeArgs::new(
        arguments.required_expression("year")?,
        arguments.required_expression("month")?,
        arguments.required_expression("day")?,
    ))
    .cast(DataType::Date)
    .alias("date"))
}

/// `polars.time`: Python makes a `Datetime` on the first of January 1970 of the components and
/// keeps its time, named `time`.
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

/// `polars.datetime`: a `Datetime` of the components, in the time unit and the time zone given,
/// where an ambiguous local time is resolved by the word `ambiguous`.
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
    // Polars unwraps the conversion of a `Datetime` that is out of range for nanoseconds and
    // panics on it, in every build, at execution: it is refused here, and so is a component that
    // is not a literal.
    if parts.time_unit == TimeUnit::Nanoseconds
        && let Some(refusal) = nanosecond_refusal(&datetime_parts(&parts))
    {
        return Err(BuildError::NanosecondDatetime(refusal));
    }
    Ok(datetime(parts))
}

/// The components of a `Datetime`, as they are written: a numeric literal, or an expression.
fn datetime_parts(args: &DatetimeArgs) -> DatetimeParts {
    DatetimeParts {
        year: datetime_part(&args.year),
        month: datetime_part(&args.month),
        day: datetime_part(&args.day),
        hour: datetime_part(&args.hour),
        minute: datetime_part(&args.minute),
        second: datetime_part(&args.second),
        microsecond: datetime_part(&args.microsecond),
    }
}

/// A component of a `Datetime`: an integer or a float literal, or an expression whose values the
/// rows decide.
fn datetime_part(expression: &Expr) -> DatetimePart {
    let Expr::Literal(value) = expression else {
        return DatetimePart::Rows;
    };
    match value.to_any_value() {
        Some(AnyValue::Float32(float)) => DatetimePart::Float(f64::from(float)),
        Some(AnyValue::Float64(float)) => DatetimePart::Float(float),
        Some(
            value @ (AnyValue::Int8(_)
            | AnyValue::Int16(_)
            | AnyValue::Int32(_)
            | AnyValue::Int64(_)
            | AnyValue::UInt8(_)
            | AnyValue::UInt16(_)
            | AnyValue::UInt32(_)
            | AnyValue::UInt64(_)),
        ) => value
            .extract::<i64>()
            .map_or(DatetimePart::Float(f64::INFINITY), DatetimePart::Integer),
        _ => DatetimePart::Rows,
    }
}

/// `polars.duration`: a `Duration` of the components, in the time unit given, or in nanoseconds
/// where nanoseconds are given and no time unit is, as Python infers it, and in microseconds
/// otherwise.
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

/// `polars.from_epoch`: a count since the Unix epoch as Python reads it: a `Date` for days, a
/// `Datetime` in microseconds for seconds and milliseconds, which it scales by an `Int64`, and
/// a `Datetime` in the time unit itself for microseconds and nanoseconds.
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

/// `eager` is Python's choice of a `Series` over an expression, which a step never makes.
pub(in crate::catalog) fn lazily(arguments: &Arguments) -> Result<(), BuildError> {
    if arguments.boolean("eager", false)? {
        return Err(refused(
            "`eager=True` gives a `Series`, which a step cannot hold. Set `eager=False`.",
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

/// The interval a range steps by, as Python passes it on, which Polars parses from the string and
/// refuses where it is not a duration string.
fn interval(
    arguments: &Arguments,
    default: &'static str,
) -> Result<(String, Duration), BuildError> {
    let duration = match arguments.get("interval") {
        None => default.to_owned(),
        Some(_) => range_interval(&arguments.duration("interval")?),
    };
    let parsed = Duration::try_parse(&duration).map_err(backend_error)?;
    Ok((duration, parsed))
}

/// `polars.int_range`: integers from `start` up to but not including `end`, stepping by
/// `step`. Python reads one bound as the end, from 0.
pub(super) fn polars_int_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let start = arguments.expression("start")?.unwrap_or_else(|| lit(0));
    let (start, end) = match arguments.expression("end")? {
        Some(end) => (start, end),
        None => (lit(0), start),
    };
    let dtype = optional_dtype(arguments, "dtype")?.unwrap_or(DataType::Int64);
    Ok(int_range(start, end, integer(arguments, "step", 1)?, dtype))
}

/// `polars.date_diff`: the `unit` boundaries crossed from `start` to `end`.
pub(super) fn polars_date_diff(arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.get("unit").is_none() {
        return Err(BuildError::Missing {
            parameter: "unit".into(),
        });
    }
    let unit = match arguments.choice("unit", DATE_DIFF_UNIT, "day")? {
        "year" => DateDiffUnit::Year,
        "quarter" => DateDiffUnit::Quarter,
        "month" => DateDiffUnit::Month,
        "week" => DateDiffUnit::Week,
        "hour" => DateDiffUnit::Hour,
        "minute" => DateDiffUnit::Minute,
        "second" => DateDiffUnit::Second,
        "millisecond" => DateDiffUnit::Millisecond,
        "microsecond" => DateDiffUnit::Microsecond,
        "nanosecond" => DateDiffUnit::Nanosecond,
        _ => DateDiffUnit::Day,
    };
    Ok(date_diff(
        arguments.required_expression("start")?,
        arguments.required_expression("end")?,
        unit,
    ))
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

/// What Python passes on of a range of `Datetime` values besides its bounds: the interval, the time
/// unit and the time zone. Python counts in nanoseconds where the interval says them and no time
/// unit is given.
fn datetime_step(
    arguments: &Arguments,
) -> Result<(Duration, Option<TimeUnit>, Option<TimeZone>), BuildError> {
    let (duration, interval) = interval(arguments, "1d")?;
    let time_unit = match arguments.get("time_unit") {
        None if duration.contains("ns") => Some(TimeUnit::Nanoseconds),
        None => None,
        Some(_) => Some(time_unit(arguments, "time_unit", TIME_UNIT, None)?),
    };
    let time_zone = match arguments.get("time_zone") {
        None => None,
        Some(_) => arguments.time_zone("time_zone", true)?,
    };
    Ok((interval, time_unit, time_zone))
}

/// `polars.datetime_range`: the `Datetime` values from `start` to `end`, an interval apart, in the
/// time unit and the time zone given.
pub(super) fn polars_datetime_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (interval, time_unit, time_zone) = datetime_step(arguments)?;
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

/// `polars.datetime_ranges`: the list of each row, of the `Datetime` values from its `start` to
/// its `end`.
pub(super) fn polars_datetime_ranges(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (interval, time_unit, time_zone) = datetime_step(arguments)?;
    datetime_ranges(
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

/// `polars.date_ranges`: the list of each row, of the dates from its `start` to its `end`.
pub(super) fn polars_date_ranges(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (_, interval) = interval(arguments, "1d")?;
    date_ranges(
        Some(arguments.required_expression("start")?),
        Some(arguments.required_expression("end")?),
        Some(interval),
        None,
        closed_window(arguments)?,
    )
    .map_err(backend_error)
}

/// A `Time`, as the nanoseconds since midnight Python's `time` is.
pub(crate) fn time_literal(hours: i64, minutes: i64, seconds: i64, microseconds: i64) -> Expr {
    let nanoseconds = (((hours * 60 + minutes) * 60 + seconds) * 1_000_000 + microseconds) * 1_000;
    lit(Scalar::new(DataType::Time, AnyValue::Time(nanoseconds)))
}

/// The bounds and the interval of a range of `Time` values: `start` midnight and `end` the last
/// microsecond of the day where they are not given. Python refuses an interval of days, weeks,
/// months and years.
fn time_bounds(arguments: &Arguments) -> Result<(Expr, Expr, Duration), BuildError> {
    let (duration, interval) = interval(arguments, "1h")?;
    for unit in ["y", "mo", "w", "d"] {
        if duration.contains(unit) {
            return Err(backend_error(PolarsError::InvalidOperation(
                format!("invalid interval unit for time_range: found '{unit}'").into(),
            )));
        }
    }
    let start = arguments
        .expression("start")?
        .unwrap_or_else(|| time_literal(0, 0, 0, 0));
    let end = arguments
        .expression("end")?
        .unwrap_or_else(|| time_literal(23, 59, 59, 999_999));
    Ok((start, end, interval))
}

/// `polars.time_range`: the `Time` values from `start` to `end`, an interval apart.
pub(super) fn polars_time_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (start, end, interval) = time_bounds(arguments)?;
    Ok(time_range(start, end, interval, closed_window(arguments)?))
}

/// `polars.time_ranges`: the list of each row, of the `Time` values from its `start` to its `end`.
pub(super) fn polars_time_ranges(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (start, end, interval) = time_bounds(arguments)?;
    Ok(time_ranges(start, end, interval, closed_window(arguments)?))
}

/// Which ends of a linear space are in, as the word of `closed` says.
fn closed_interval(arguments: &Arguments) -> Result<ClosedInterval, BuildError> {
    Ok(match arguments.choice("closed", CLOSED, "both")? {
        "left" => ClosedInterval::Left,
        "right" => ClosedInterval::Right,
        "none" => ClosedInterval::None,
        _ => ClosedInterval::Both,
    })
}

/// `polars.linear_space`: `num_samples` numeric or temporal values evenly from `start` to `end`.
pub(super) fn polars_linear_space(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    Ok(linear_space(
        arguments.required_expression("start")?,
        arguments.required_expression("end")?,
        arguments.required_expression("num_samples")?,
        closed_interval(arguments)?,
    ))
}

/// `polars.linear_spaces`: the list of each row, of `num_samples` values evenly from its `start` to
/// its `end`, or an array of that width where `as_array` is set, which Polars takes only of a
/// constant `num_samples`.
pub(super) fn polars_linear_spaces(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    linear_spaces(
        arguments.required_expression("start")?,
        arguments.required_expression("end")?,
        arguments.required_expression("num_samples")?,
        closed_interval(arguments)?,
        arguments.boolean("as_array", false)?,
    )
    .map_err(backend_error)
}

/// `polars.int_ranges`: the list of each row, of the integers from its `start` up to but not
/// including its `end`, by its `step`. Python reads one bound as the end, from 0.
pub(super) fn polars_int_ranges(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let start = arguments.expression("start")?.unwrap_or_else(|| lit(0));
    let (start, end) = match arguments.expression("end")? {
        Some(end) => (start, end),
        None => (lit(0), start),
    };
    let step = arguments.expression("step")?.unwrap_or_else(|| lit(1));
    let dtype = optional_dtype(arguments, "dtype")?.unwrap_or(DataType::Int64);
    Ok(int_ranges(start, end, step, dtype))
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

/// The elements of a list literal, read as `element`, as Python's constructor of a `Series` reads
/// them. An integer or a Boolean is read as a value of any numeric dtype, a float as a float dtype
/// only, and a string as the `Date`, the `Datetime` or the `Time` it names, which no integer or
/// Boolean stands beside in one list. The elements that no value of the dtype is made of are
/// refused by the strict constructor of a `Series`, as Python's is.
fn list_elements(
    name: PlSmallStr,
    values: &[AnyValue<'static>],
    element: &DataType,
    kinds: ElementDtypes,
) -> PolarsResult<Series> {
    match element {
        DataType::Float16 | DataType::Float32 | DataType::Float64 => {
            let floats: Vec<AnyValue<'static>> = values.iter().map(as_float).collect();
            Series::from_any_values_and_dtype(name, &floats, &DataType::Float64, true)?
                .strict_cast(element)
        }
        DataType::Date | DataType::Datetime(..) | DataType::Time | DataType::Duration(_) => {
            temporal_elements(name, values, element, kinds)
        }
        DataType::Boolean | DataType::String => {
            Series::from_any_values_and_dtype(name, values, element, true)
        }
        _ => {
            let integer: Vec<AnyValue<'static>> = values.iter().map(as_integer).collect();
            Series::from_any_values_and_dtype(name, &integer, element, true)
        }
    }
}

/// A Boolean as the integer it counts as, which Python's constructor reads it as where the
/// inner dtype is numeric.
fn as_integer(value: &AnyValue<'static>) -> AnyValue<'static> {
    match value {
        AnyValue::Boolean(boolean) => AnyValue::Int64(i64::from(*boolean)),
        other => other.clone(),
    }
}

/// An integer or a Boolean as the float it counts as, where the elements are read as floats.
fn as_float(value: &AnyValue<'static>) -> AnyValue<'static> {
    match value {
        AnyValue::Boolean(boolean) => AnyValue::Float64(f64::from(u8::from(*boolean))),
        #[allow(clippy::cast_precision_loss)]
        AnyValue::Int64(int) => AnyValue::Float64(*int as f64),
        other => other.clone(),
    }
}

/// The elements of a list read as `Date`, `Datetime`, `Time` or `Duration` values: a string is the
/// one it names, and an integer or a Boolean is the number of days, of the time unit or of
/// nanoseconds it counts, which Polars casts an integer to.
fn temporal_elements(
    name: PlSmallStr,
    values: &[AnyValue<'static>],
    element: &DataType,
    kinds: ElementDtypes,
) -> PolarsResult<Series> {
    if !kinds.string {
        let integers: Vec<AnyValue<'static>> = values.iter().map(as_integer).collect();
        return Series::from_any_values_and_dtype(name, &integers, &DataType::Int64, true)?
            .strict_cast(element);
    }
    let strings = Series::from_any_values_and_dtype(name, values, &DataType::String, true)?;
    let strings = strings.str()?;
    let read = match element {
        DataType::Date => strings.as_date(None, false)?.into_series(),
        DataType::Time => strings.as_time(None, false)?.into_series(),
        DataType::Datetime(unit, zone) => {
            let ambiguous = StringChunked::new("ambiguous".into(), ["raise"]);
            match zone {
                // A string with an offset is parsed as the `Datetime` it names in UTC, and a
                // naive dtype keeps the local time of that instant, as Python reads it. The
                // time zone is what lets Polars parse the offset; the Boolean for a string
                // that holds one is read only where a format is given, and none is, so it
                // stays false.
                None => strings
                    .as_datetime(
                        None,
                        *unit,
                        false,
                        false,
                        Some(&polars::datatypes::TimeZone::UTC),
                        &ambiguous,
                    )?
                    .into_series()
                    .cast(&DataType::Datetime(*unit, None))?,
                Some(_) => strings
                    .as_datetime(None, *unit, false, false, zone.as_ref(), &ambiguous)?
                    .into_series(),
            }
        }
        // `Duration` is the one inner dtype with no reader of a string. Python Polars 2.2.0 makes a
        // null of a string in a list literal of it, where a list literal of another dtype reads a
        // string it can read (`Date`, `Time`, `Datetime`, `Decimal`, `String`) and refuses one it
        // cannot. Polars is not meant to give that null, so the engine stays strict, as the walk
        // is by the rule `typed-list-elements-fit-their-dtype`, and the grid of the list literals
        // holds both refusals.
        other => {
            return Err(PolarsError::InvalidOperation(
                format!(
                    "a list literal with the inner dtype `{}` takes integers, not strings",
                    python_dtype_name(other)
                )
                .into(),
            ));
        }
    };
    // Python casts the strings strictly: a string that the dtype does not parse, as one that
    // follows another pattern than the first does, is refused, not made a null.
    if read.null_count() > strings.null_count() {
        return Err(PolarsError::InvalidOperation(
            format!(
                "The strings of a list literal are cast to `{name}` strictly: each \
                 must be a valid `{name}` in the format of the first.",
                name = python_dtype_name(element)
            )
            .into(),
        ));
    }
    Ok(read)
}
