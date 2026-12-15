//! Builders of the functions that start an expression.

use super::super::refusals::repeat_count;
use super::super::{Argument, Arguments, BuildError, backend_error};
use super::datetimes::time_unit;
use super::reading::{optional_dtype, refused, required_columns, whole};
use crate::polars_types::python_dtype_name;
use dageist_catalog::KindName;
use dageist_catalog::choices::{AMBIGUOUS, CLOSED, EPOCH_UNIT, TIME_UNIT};
use dageist_catalog::moment::{Part as MomentPart, Parts as MomentParts, nanosecond_refusal};
use polars::chunked_array::temporal::string::StringMethods;
use polars::lazy::dsl::{date_range, time_range};
use polars::prelude::{
    AnyValue, ClosedInterval, ClosedWindow, DataType, DatetimeArgs, Duration, DurationArgs, Expr,
    IntoSeries, NULL, NamedFrom, Operator, PlSmallStr, PolarsError, PolarsResult, Scalar, Series,
    StringChunked, TimeUnit, binary_expr, col, cols, datetime, datetime_range, duration, element,
    int_range, linear_space, lit, repeat,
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
        other => Err(Arguments::wrong(parameter, KindName::Literal.name(), other)),
    }
}

pub(super) fn polars_lit(arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.flag("allow_object", false)? {
        return Err(refused(
            "`allow_object=True` lets Python Polars make an `Object` literal of a Python object, which a step document cannot hold; set `allow_object=False`",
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
        return Ok(lit(typed_list(items, dtype)?));
    }
    let Some(dtype) = dtype else {
        return untyped_literal("value", value);
    };
    Ok(lit(typed_literal(value, dtype)?))
}

/// The value of a list's element as Polars reads a Python one: a whole number, a number, text, a
/// flag or a null.
fn element_value(value: &Argument) -> Result<AnyValue<'static>, BuildError> {
    match value {
        Argument::Integer(value) => Ok(AnyValue::Int64(*value)),
        Argument::Float(value) => Ok(AnyValue::Float64(*value)),
        Argument::String(value) => Ok(AnyValue::StringOwned(value.as_str().into())),
        Argument::Flag(Some(value)) => Ok(AnyValue::Boolean(*value)),
        Argument::Flag(None) => Ok(AnyValue::Null),
        other => Err(Arguments::wrong("value", KindName::Literal.name(), other)),
    }
}

/// What the elements of a list typed in are made of, as Python's constructor of a series reads
/// them: the kinds of value among those that are not null, and whether one is null.
#[derive(Debug, Clone, Copy, Default)]
struct Kinds {
    whole: bool,
    float: bool,
    text: bool,
    flag: bool,
    null: bool,
}

impl Kinds {
    fn of(values: &[AnyValue<'static>]) -> Self {
        let mut kinds = Self::default();
        for value in values {
            match value {
                AnyValue::Int64(_) => kinds.whole = true,
                AnyValue::Float64(_) => kinds.float = true,
                AnyValue::StringOwned(_) => kinds.text = true,
                AnyValue::Boolean(_) => kinds.flag = true,
                _ => kinds.null = true,
            }
        }
        kinds
    }

    /// How many kinds of value that are not null the elements hold.
    fn count(self) -> usize {
        [self.whole, self.float, self.text, self.flag]
            .into_iter()
            .filter(|held| *held)
            .count()
    }
}

/// The dtype of the elements of a list given none: the first element that is not null types it, a
/// later whole number or flag is read as the number or the whole number it follows, and a null
/// among the elements leaves each one to be of the kind of the first. What no value of that dtype
/// is made of is refused by the strict constructor of a series as the list is built, as Python's
/// is; the one thing it does not refuse is a null beside elements of more than one kind.
fn typed_by_elements(values: &[AnyValue<'static>], kinds: Kinds) -> Result<DataType, PolarsError> {
    let Some(first) = values.iter().find_map(|value| match value {
        AnyValue::Int64(_) => Some(DataType::Int64),
        AnyValue::Float64(_) => Some(DataType::Float64),
        AnyValue::StringOwned(_) => Some(DataType::String),
        AnyValue::Boolean(_) => Some(DataType::Boolean),
        _ => None,
    }) else {
        return Ok(DataType::Null);
    };
    if kinds.null && kinds.count() > 1 {
        // Python gives such a list the first of `String`, `Float64` and `Int64` that one of its
        // values has, and names the first value of another dtype.
        let dtype = if kinds.text {
            DataType::String
        } else if kinds.float {
            DataType::Float64
        } else {
            DataType::Int64
        };
        let other = values
            .iter()
            .find(|value| !value.is_null() && value.dtype() != dtype);
        return Err(PolarsError::InvalidOperation(
            match other {
                Some(value) => format!(
                    "unexpected value while building Series of type {dtype:?}; found value of \
                     type {:?}: {value}",
                    value.dtype()
                ),
                None => format!("unexpected value while building Series of type {dtype:?}"),
            }
            .into(),
        ));
    }
    Ok(first)
}

/// The scalar that `polars.lit` makes of a list typed in: Python makes a series of one row of it,
/// as the constructor of a series makes one, strictly, and takes the row as a scalar. Without a
/// dtype the elements type the list by the first that is not null; given the dtype of a list, they
/// are read as its elements, a text as the date, the moment or the time of day it names where the
/// elements are of one; a dtype of one value is refused, as Python's constructor refuses a list
/// given it.
pub(crate) fn typed_list(
    items: &[Argument],
    dtype: Option<&DataType>,
) -> Result<Scalar, BuildError> {
    let values = items
        .iter()
        .map(element_value)
        .collect::<Result<Vec<_>, _>>()?;
    let name = "literal".into();
    let kinds = Kinds::of(&values);
    let inner = match dtype {
        None => typed_by_elements(&values, kinds)
            .and_then(|element| list_elements(name, &values, &element, kinds)),
        Some(DataType::List(element)) => list_elements(name, &values, element, kinds),
        // A list given nothing is the null of it, as Python makes it.
        Some(DataType::Null) => return Ok(Scalar::new(DataType::Null, AnyValue::Null)),
        Some(_) => {
            return Err(refused(
                "Python Polars makes a list literal a `List` or an `Array`, or a null given `Null`; set `dtype` to a `List` dtype, or remove it",
            ));
        }
    }
    .map_err(backend_error)?;
    Ok(Scalar::new(
        DataType::List(Box::new(inner.dtype().clone())),
        AnyValue::List(inner),
    ))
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
        other => return Err(Arguments::wrong("value", KindName::Literal.name(), other)),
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
            "`eager=True` makes a Python Polars `Series`, which a step cannot hold; set `eager=False`",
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

/// The elements of a list typed in, read as `element`, as Python's constructor of a series reads
/// them. A whole number or a flag is read as a number of any dtype of numbers, a number with a
/// fraction as a float only, and a text as the date, the moment or the time of day it names, which
/// no whole number or flag stands beside in one list. The elements that no value of the dtype is
/// made of are refused by the strict constructor of a series, as Python's is.
fn list_elements(
    name: PlSmallStr,
    values: &[AnyValue<'static>],
    element: &DataType,
    kinds: Kinds,
) -> PolarsResult<Series> {
    match element {
        DataType::Float16 | DataType::Float32 | DataType::Float64 => {
            let numbers: Vec<AnyValue<'static>> = values.iter().map(as_float).collect();
            Series::from_any_values_and_dtype(name, &numbers, &DataType::Float64, true)?
                .strict_cast(element)
        }
        DataType::Date | DataType::Datetime(..) | DataType::Time | DataType::Duration(_) => {
            moment_elements(name, values, element, kinds)
        }
        DataType::Boolean | DataType::String => {
            Series::from_any_values_and_dtype(name, values, element, true)
        }
        _ => {
            let whole: Vec<AnyValue<'static>> = values.iter().map(as_whole).collect();
            Series::from_any_values_and_dtype(name, &whole, element, true)
        }
    }
}

/// A flag as the whole number it counts as, which Python's constructor reads it as where the
/// elements are of numbers.
fn as_whole(value: &AnyValue<'static>) -> AnyValue<'static> {
    match value {
        AnyValue::Boolean(flag) => AnyValue::Int64(i64::from(*flag)),
        other => other.clone(),
    }
}

/// A whole number or a flag as the number with a fraction it counts as, where the elements are read
/// as numbers with a fraction.
fn as_float(value: &AnyValue<'static>) -> AnyValue<'static> {
    match value {
        AnyValue::Boolean(flag) => AnyValue::Float64(f64::from(u8::from(*flag))),
        #[allow(clippy::cast_precision_loss)]
        AnyValue::Int64(number) => AnyValue::Float64(*number as f64),
        other => other.clone(),
    }
}

/// The elements of a list read as dates, moments, times of day or lengths of time: a text is the
/// one it names, and a whole number or a flag is the number of days, of the unit or of nanoseconds
/// it counts, which Polars casts a whole number to.
fn moment_elements(
    name: PlSmallStr,
    values: &[AnyValue<'static>],
    element: &DataType,
    kinds: Kinds,
) -> PolarsResult<Series> {
    if !kinds.text {
        let numbers: Vec<AnyValue<'static>> = values.iter().map(as_whole).collect();
        return Series::from_any_values_and_dtype(name, &numbers, &DataType::Int64, true)?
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
                // A text with an offset is read as the moment it names in UTC, and a naive
                // dtype keeps the wall clock of that moment, as Python reads it. The zone is
                // what lets Polars read the offset; the flag for a text that holds one is read
                // only where a format is given, and none is, so it stays false.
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
        other => {
            return Err(PolarsError::InvalidOperation(
                format!(
                    "a list literal of `{}` takes integers; Python Polars reads a string as null \
                     in it",
                    python_dtype_name(other)
                )
                .into(),
            ));
        }
    };
    // Python casts the texts strictly: a text that the dtype does not read, as one that follows
    // another pattern than the first does, is refused, not made a null.
    if read.null_count() > strings.null_count() {
        return Err(PolarsError::InvalidOperation(
            format!(
                "Python Polars casts the strings of a list literal to `{name}` strictly: each \
                 must be a valid `{name}` in the format of the first",
                name = python_dtype_name(element)
            )
            .into(),
        ));
    }
    Ok(read)
}
