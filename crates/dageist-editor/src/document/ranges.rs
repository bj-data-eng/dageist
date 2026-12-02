//! Projects the authored arguments that can settle a range's count.

use dageist_catalog::allowed::Count;
use dageist_catalog::{Counting, Entry};
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::{
    DateParts, QueryError, QuestionContext, RangeAmbiguity, RangeBound, RangeClosed, RangeCount,
    RangeError, RangeRequest, TemporalConstant, TemporalRange, TimeParts,
};

use dageist_engine_contract::TimeUnit;
use dageist_engine_contract::{Call, Start, Value};

/// What the arguments of a range or a repeat say of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Made {
    /// The arguments that are typed in fix the number of values.
    Counts(Count),
    /// No arguments make it: Polars refuses it whatever the rows are, for this reason.
    Refused(String),
    /// A moment made in nanoseconds that nanoseconds do not hold, or of a part the rows decide,
    /// which Polars panics on: the rule of such a moment says it.
    NanosecondMomentNotHeld(String),
    /// A range or a repeat that makes more values than the budget of one call: the rule of the
    /// budget says it, in these words.
    OverBudget(String),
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
    let bound = |parameter| project_bound(call.argument(parameter), typed_whole);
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
        "polars.repeat" => RangeRequest::Repeat { count: bound("n") },
        "polars.date_range" => RangeRequest::Date(temporal_range(call)),
        "polars.datetime_range" => RangeRequest::Datetime {
            range: temporal_range(call),
            time_unit: time_unit(call),
            time_zone: time_zone(call),
        },
        "polars.time_range" => RangeRequest::Time(temporal_range(call)),
        _ => return Ok(None),
    };
    let made = match questions.engine.range_count(questions.request, &request) {
        Ok(RangeCount::Exact(count)) => Made::Counts(Count::Exactly(count)),
        Ok(RangeCount::Unknown) => Made::Counts(Count::NotKnown),
        Err(QueryError::Rejected(RangeError::NanosecondMoment(said))) => {
            Made::NanosecondMomentNotHeld(said)
        }
        Err(QueryError::Rejected(RangeError::OverBudget(exceeded))) => {
            Made::OverBudget(format!("{} {exceeded}", call.entry_id()))
        }
        Err(QueryError::Rejected(error)) => Made::Refused(error.to_string()),
        Err(QueryError::Engine(error)) => return Err(error),
    };
    Ok(Some(made))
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

/// The whole number an expression is where it is one typed in, of whatever dtype, and nothing after it.
fn typed_whole(value: &Value) -> Option<i64> {
    let Value::Expression(expression) = value else {
        return None;
    };
    let Start::Call(start) = expression.start() else {
        return None;
    };
    // A whole number is the number it is of whatever dtype it is given, which the range casts.
    if !expression.links().is_empty() || start.entry_id() != "polars.lit" {
        return None;
    }
    match start.argument("value")? {
        Value::Integer(number) => Some(*number),
        // A number with no fraction, or a text of a whole number, is the number it says where
        // Polars casts it: a count so written is held to the budget as one written plainly is.
        Value::Float(number) if number.is_finite() && number.fract() == 0.0 => Some(*number as i64),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn temporal_range(call: &Call) -> TemporalRange {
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
        eager: flag(call, "eager"),
    }
}

fn boxed_constant(value: &Value) -> Option<Box<TemporalConstant>> {
    let Value::Expression(expression) = value else {
        return None;
    };
    if !expression.links().is_empty() {
        return None;
    }
    let Start::Call(start) = expression.start() else {
        return None;
    };
    let constant = match start.entry_id() {
        "polars.lit" => {
            let value = start.argument("value")?.literal_value()?;
            TemporalConstant::Literal {
                value,
                dtype: match start.argument("dtype") {
                    Some(Value::Dtype(dtype)) => Some(dtype.as_dtype().clone()),
                    _ => None,
                },
                allow_object: flag(start, "allow_object"),
            }
        }
        "polars.date" => TemporalConstant::Date(date_parts(start)?),
        "polars.datetime" => TemporalConstant::Datetime {
            date: date_parts(start)?,
            time: time_parts(start)?,
            time_unit: time_unit(start),
            time_zone: time_zone(start),
            ambiguous: match choice(start, "ambiguous") {
                Some("raise") => Some(RangeAmbiguity::Raise),
                Some("earliest") => Some(RangeAmbiguity::Earliest),
                Some("latest") => Some(RangeAmbiguity::Latest),
                Some("null") => Some(RangeAmbiguity::Null),
                _ => None,
            },
        },
        "polars.time" => TemporalConstant::Time(time_parts(start)?),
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

fn flag(call: &Call, parameter: &str) -> bool {
    matches!(call.argument(parameter), Some(Value::Flag(Some(true))))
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
