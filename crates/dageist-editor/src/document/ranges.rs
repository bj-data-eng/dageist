//! Projects the authored arguments that can settle a range's count.

use dageist_catalog::allowed::Count;
use dageist_catalog::{Counting, Entry};
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::{
    DateParts, QueryError, QuestionContext, RangeAmbiguity, RangeBound, RangeClosed, RangeCount,
    RangeError, RangeRequest, TemporalConstant, TemporalRange, TimeParts,
};

use dageist_engine_contract::{Call, Dtype, Root, TimeUnit, Value};

/// What the arguments of a range or a repeat say of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Made {
    /// The literal arguments fix the number of values.
    Counts(Count),
    /// No arguments make it: Polars refuses it whatever the rows are, for this reason.
    Refused(String),
    /// A `Datetime` made in nanoseconds that nanoseconds do not hold, or of a component the rows
    /// decide, which Polars panics on: the rule of such a `Datetime` says it.
    NanosecondDatetimeNotHeld(String),
}

/// The count a call's authored arguments fix, or the refusal they cause.
pub(super) fn made_by(
    call: &Call,
    entry: &Entry,
    questions: QuestionContext<'_>,
) -> Result<Option<Made>, EngineError> {
    if Counting::of(entry, &[]) != Some(Counting::TheArguments) {
        return Ok(None);
    }
    let bound = |parameter| project_bound(call.argument(parameter), integer_literal);
    let request = match call.entry_id() {
        "polars.int_range" => RangeRequest::Integer {
            start: bound("start"),
            end: bound("end"),
            step: match call.argument("step") {
                Some(Value::Integer(step)) => Some(*step),
                _ => None,
            },
            dtype: match call.argument("dtype") {
                Some(Value::Dtype(dtype)) => Some(dtype.as_dtype().clone()),
                _ => None,
            },
        },
        "polars.linear_space" => RangeRequest::LinearSpace {
            samples: bound("num_samples"),
        },
        "polars.repeat" | "polars.ones" | "polars.zeros" => {
            RangeRequest::Repeat { count: bound("n") }
        }
        "polars.date_range" => RangeRequest::Date(temporal_range(call, false)),
        "polars.datetime_range" => RangeRequest::Datetime {
            range: temporal_range(call, false),
            time_unit: time_unit(call),
            time_zone: time_zone(call),
        },
        "polars.time_range" => RangeRequest::Time(temporal_range(call, false)),
        _ => return Ok(None),
    };
    asked(&request, questions).map(Some)
}

/// What the literal arguments of a range for each row are refused for, whatever its rows: what
/// Polars refuses of the arguments of the function of one range, where the range for each row takes
/// no more. The count of each row is not asked for, since the rows decide it, and a null bound, or
/// a `Time` outside one day, is the null row that it gives.
pub(super) fn refused_for_each_row(
    call: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<Made>, EngineError> {
    let request = match call.entry_id() {
        // The bounds are the rows': only a step of zero and a dtype that is no integer are refused.
        "polars.int_ranges" => RangeRequest::Integer {
            start: RangeBound::Dynamic,
            end: RangeBound::Dynamic,
            step: call.argument("step").and_then(truncated_literal),
            dtype: match call.argument("dtype") {
                Some(Value::Dtype(dtype)) => Some(dtype.as_dtype().clone()),
                _ => None,
            },
        },
        "polars.linear_spaces" => RangeRequest::LinearSpace {
            samples: project_bound(call.argument("num_samples"), integer_literal),
        },
        "polars.date_ranges" => RangeRequest::Date(temporal_range(call, true)),
        "polars.datetime_ranges" => RangeRequest::Datetime {
            range: temporal_range(call, true),
            time_unit: time_unit(call),
            time_zone: time_zone(call),
        },
        "polars.time_ranges" => RangeRequest::Time(temporal_range(call, true)),
        _ => return Ok(None),
    };
    Ok(match asked(&request, questions)? {
        Made::Counts(_) => None,
        refused => Some(refused),
    })
}

/// The answer to `request`, as what a range is made of.
fn asked(request: &RangeRequest, questions: QuestionContext<'_>) -> Result<Made, EngineError> {
    let made = match questions.engine.range_count(questions.request, request) {
        Ok(RangeCount::Exact(count)) => Made::Counts(Count::Exactly(count)),
        Ok(RangeCount::Unknown) => Made::Counts(Count::NotKnown),
        Err(QueryError::Rejected(RangeError::NanosecondDatetime(said))) => {
            Made::NanosecondDatetimeNotHeld(said)
        }
        Err(QueryError::Rejected(error)) => Made::Refused(error.to_string()),
        Err(QueryError::Engine(error)) => return Err(error),
    };
    Ok(made)
}

fn project_bound<T>(
    value: Option<&Value>,
    constant: impl FnOnce(&Value) -> Option<T>,
) -> RangeBound<T> {
    match value {
        Some(value) => constant(value).map_or(RangeBound::Dynamic, RangeBound::Constant),
        None => RangeBound::Omitted,
    }
}

/// The integer that Polars casts a numeric literal to, where the expression is a literal with no
/// method after it: a float is truncated toward zero.
fn truncated_literal(value: &Value) -> Option<i64> {
    let Value::Expression(expression) = value else {
        return None;
    };
    let Root::Call(root) = expression.root() else {
        return None;
    };
    if !expression.methods().is_empty() || root.entry_id() != "polars.lit" {
        return None;
    }
    let numeric = match root.argument("dtype") {
        None => true,
        Some(Value::Dtype(dtype)) => matches!(
            dtype.as_dtype(),
            Dtype::Int8
                | Dtype::Int16
                | Dtype::Int32
                | Dtype::Int64
                | Dtype::Int128
                | Dtype::UInt8
                | Dtype::UInt16
                | Dtype::UInt32
                | Dtype::UInt64
                | Dtype::UInt128
                | Dtype::Float16
                | Dtype::Float32
                | Dtype::Float64
        ),
        Some(_) => false,
    };
    if !numeric {
        return None;
    }
    match root.argument("value")? {
        Value::Integer(integer) => Some(*integer),
        // A float below one in size is a step of zero; a larger one is no zero, whatever it is.
        Value::Float(float) if float.abs() < 1.0 => Some(0),
        _ => None,
    }
}

/// The integer an expression is where it is an integer literal without an explicit dtype and
/// no method after it.
fn integer_literal(value: &Value) -> Option<i64> {
    let Value::Expression(expression) = value else {
        return None;
    };
    let Root::Call(root) = expression.root() else {
        return None;
    };
    if !expression.methods().is_empty()
        || root.entry_id() != "polars.lit"
        || root.argument("dtype").is_some()
    {
        return None;
    }
    match root.argument("value")? {
        Value::Integer(integer) => Some(*integer),
        _ => None,
    }
}

fn temporal_range(call: &Call, for_each_row: bool) -> TemporalRange {
    TemporalRange {
        start: project_bound(call.argument("start"), boxed_constant),
        end: project_bound(call.argument("end"), boxed_constant),
        interval: match call.argument("interval") {
            Some(Value::Duration(interval)) => Some(interval.clone()),
            _ => None,
        },
        closed: match choice(call, "closed") {
            Some("both") => Some(RangeClosed::Both),
            Some("left") => Some(RangeClosed::Left),
            Some("right") => Some(RangeClosed::Right),
            Some("none") => Some(RangeClosed::None),
            _ => None,
        },
        eager: boolean(call, "eager"),
        for_each_row,
    }
}

fn boxed_constant(value: &Value) -> Option<Box<TemporalConstant>> {
    let Value::Expression(expression) = value else {
        return None;
    };
    if !expression.methods().is_empty() {
        return None;
    }
    let Root::Call(root) = expression.root() else {
        return None;
    };
    let constant = match root.entry_id() {
        "polars.lit" => {
            let value = root.argument("value")?.literal_value()?;
            TemporalConstant::Literal {
                value,
                dtype: match root.argument("dtype") {
                    Some(Value::Dtype(dtype)) => Some(dtype.as_dtype().clone()),
                    _ => None,
                },
                allow_object: boolean(root, "allow_object"),
            }
        }
        "polars.date" => TemporalConstant::Date(date_parts(root)?),
        "polars.datetime" => TemporalConstant::Datetime {
            date: date_parts(root)?,
            time: time_parts(root)?,
            time_unit: time_unit(root),
            time_zone: time_zone(root),
            ambiguous: match choice(root, "ambiguous") {
                Some("raise") => Some(RangeAmbiguity::Raise),
                Some("earliest") => Some(RangeAmbiguity::Earliest),
                Some("latest") => Some(RangeAmbiguity::Latest),
                Some("null") => Some(RangeAmbiguity::Null),
                _ => None,
            },
        },
        "polars.time" => TemporalConstant::Time(time_parts(root)?),
        _ => return None,
    };
    Some(Box::new(constant))
}

fn date_parts(call: &Call) -> Option<DateParts> {
    Some(DateParts {
        year: boxed_constant(call.argument("year")?)?,
        month: boxed_constant(call.argument("month")?)?,
        day: boxed_constant(call.argument("day")?)?,
    })
}

fn time_parts(call: &Call) -> Option<TimeParts> {
    let part = |name| match call.argument(name) {
        Some(value) => Some(Some(boxed_constant(value)?)),
        None => Some(None),
    };
    Some(TimeParts {
        hour: part("hour")?,
        minute: part("minute")?,
        second: part("second")?,
        microsecond: part("microsecond")?,
    })
}

fn choice<'a>(call: &'a Call, parameter: &str) -> Option<&'a str> {
    match call.argument(parameter) {
        Some(Value::Choice(word)) => Some(word),
        _ => None,
    }
}

fn boolean(call: &Call, parameter: &str) -> bool {
    matches!(call.argument(parameter), Some(Value::Boolean(Some(true))))
}

fn time_unit(call: &Call) -> Option<TimeUnit> {
    match choice(call, "time_unit") {
        Some("ns") => Some(TimeUnit::Nanoseconds),
        Some("us") => Some(TimeUnit::Microseconds),
        Some("ms") => Some(TimeUnit::Milliseconds),
        _ => None,
    }
}

fn time_zone(call: &Call) -> Option<String> {
    match call.argument("time_zone") {
        Some(Value::TimeZone(zone)) => zone.clone(),
        _ => None,
    }
}
