//! The zones and units of moments and lengths of time that a chain holds, and what the
//! functions that make them give.

use super::literals::{is_a_number_of_a_dtype, is_a_text_of_a_number};
use super::{Cur, Operand, Standing, Walker, Zone};
use dageist_catalog::allowed::Representative;
use dageist_catalog::{Entry, Kind, Role, reads_text_as_a_time};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    Call, Dtype, EngineError, Start, TimeUnit, TimeZonePolicy, Value, resolve_time_zone,
};
use std::borrow::Cow;

/// The unit a call is given for the parameter `parameter`, one of the three a time unit has, if it
/// is given one.
fn time_unit_word(call: &Call, parameter: &str) -> Option<String> {
    match call.argument(parameter) {
        Some(Value::Choice(word)) => Some(word.clone()),
        _ => None,
    }
}

/// The dtype a function that makes a date, a time, a moment or a length of time gives, where its
/// arguments decide it: the unit and the zone it is given, which Python reads as it builds it,
/// and the unit a count since 1970 is read in. A zone is read under `policy`.
pub(super) fn made_dtype(start: &Call, policy: TimeZonePolicy) -> Option<Dtype> {
    let time_zone = |text: &str| {
        resolve_time_zone(text, policy).map(|zone| zone.map(|zone| zone.as_str().to_owned()))
    };
    let unit = |word: &str| TimeUnit::from_ascii(word).unwrap_or(TimeUnit::Microseconds);
    match start.entry_id() {
        "polars.date" => Some(Dtype::Date),
        "polars.time" => Some(Dtype::Time),
        "polars.datetime" => {
            let unit = unit(&time_unit_word(start, "time_unit").unwrap_or_else(|| "us".to_owned()));
            let zone = match start.argument("time_zone") {
                Some(Value::TimeZone(Some(text))) => time_zone(text).ok()?,
                _ => None,
            };
            Some(Dtype::Datetime(unit, zone))
        }
        "polars.duration" => Some(Dtype::Duration(match time_unit_word(start, "time_unit") {
            Some(word) => unit(&word),
            None if start.argument("nanoseconds").is_some() => TimeUnit::Nanoseconds,
            None => TimeUnit::Microseconds,
        })),
        "polars.int_range" => Some(match start.argument("dtype") {
            Some(Value::Dtype(dtype)) => dtype.as_dtype().clone(),
            _ => Dtype::Int64,
        }),
        "polars.date_range" => Some(Dtype::Date),
        "polars.time_range" => Some(Dtype::Time),
        // The unit and the zone of moments that a range makes are those of its bounds unless it
        // is told: they are known here where the call tells them, and by the bounds otherwise.
        "polars.datetime_range" => {
            let interval = match start.argument("interval") {
                Some(Value::Duration(text)) => text.as_str(),
                _ => "1d",
            };
            let unit = match time_unit_word(start, "time_unit") {
                Some(word) => unit(&word),
                None if interval.contains("ns") => TimeUnit::Nanoseconds,
                None => return None,
            };
            let zone = match start.argument("time_zone") {
                Some(Value::TimeZone(Some(text))) => time_zone(text).ok()?,
                _ => return None,
            };
            Some(Dtype::Datetime(unit, zone))
        }
        "polars.from_epoch" => Some(match time_unit_word(start, "time_unit").as_deref() {
            Some("d") => Dtype::Date,
            Some("ns") => Dtype::Datetime(TimeUnit::Nanoseconds, None),
            _ => Dtype::Datetime(TimeUnit::Microseconds, None),
        }),
        _ => None,
    }
}

/// The parts a moment is made of, which `polars.datetime` folds into a literal where all are.
pub(super) const PARTS_OF_A_MOMENT: [&str; 7] = [
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "second",
    "microsecond",
];

/// The parts a length of time is made of, which `polars.duration` folds into a literal where all
/// are.
pub(super) const PARTS_OF_A_LENGTH: [&str; 8] = [
    "weeks",
    "days",
    "hours",
    "minutes",
    "seconds",
    "milliseconds",
    "microseconds",
    "nanoseconds",
];

/// Checks the typed-in parts in order, stopping where any is a value Polars cannot fold.
pub(super) fn all_parts_fold(
    start: &Call,
    parts: &[&str],
    foldable: impl Fn(&Call) -> Result<bool, EngineError>,
) -> Result<bool, EngineError> {
    for part in parts {
        match start.argument(part) {
            None => {}
            Some(Value::Expression(part)) if part.links().is_empty() => {
                let Start::Call(call) = part.start() else {
                    return Ok(false);
                };
                if call.entry_id() != "polars.lit" || !foldable(call)? {
                    return Ok(false);
                }
            }
            Some(_) => return Ok(false),
        }
    }
    Ok(true)
}

/// Whether Polars folds the call into a literal, which it names by an alias: a moment, with no
/// zone, or a length of time whose every part is a number typed in, given or left to the number 0.
/// The values may stop it, which the document does not decide: a month of 13 is no moment, and
/// Polars then keeps the call and refuses it when the rows run.
pub(super) fn is_folded_into_a_literal(
    start: &Call,
    questions: QuestionContext<'_>,
) -> Result<bool, EngineError> {
    let (parts, zoned): (&[&str], bool) = match start.entry_id() {
        "polars.datetime" => (
            &PARTS_OF_A_MOMENT,
            matches!(start.argument("time_zone"), Some(Value::TimeZone(Some(_)))),
        ),
        "polars.duration" => (&PARTS_OF_A_LENGTH, false),
        _ => return Ok(false),
    };
    if zoned {
        return Ok(false);
    }
    all_parts_fold(start, parts, |call| {
        Ok(matches!(
            call.argument("value"),
            Some(Value::Integer(_) | Value::Float(_))
        ) || is_a_text_of_a_number(call)
            || is_a_number_of_a_dtype(call, questions)?)
    })
}

/// Why the two bounds of a linear space are of dtypes that have none in common, where both are known:
/// numbers meet in a float, and moments, times of day and lengths of time only in their own dtype.
pub(super) fn incompatible_bounds(start: &Call, arguments: &[(String, Operand)]) -> Option<String> {
    use Representative as R;
    if start.entry_id() != "polars.linear_space" {
        return None;
    }
    let class_of = |name: &str| {
        arguments
            .iter()
            .find(|(given, _)| given == name)
            .and_then(|(_, operand)| operand.dtype)
    };
    // A number typed without a dtype takes the dtype of the number beside it, and is no other.
    let loose = |name: &str| {
        arguments
            .iter()
            .any(|(given, operand)| given == name && operand.loose.is_some())
    };
    let (first, last) = match (class_of("start"), class_of("end")) {
        (Some(first), Some(last)) => (first, last),
        (Some(known), None) if loose("end") => (known, R::Int64),
        (None, Some(known)) if loose("start") => (R::Int64, known),
        _ => return None,
    };
    let number = |class: R| {
        matches!(
            class,
            R::Int8
                | R::Int16
                | R::Int32
                | R::Int64
                | R::Int128
                | R::UInt8
                | R::UInt16
                | R::UInt32
                | R::UInt64
                | R::UInt128
                | R::Float16
                | R::Float32
                | R::Float64
        )
    };
    let compatible = (number(first) && number(last))
        || (first == last
            && matches!(
                first,
                R::Date | R::Datetime | R::DatetimeZoned | R::Time | R::Duration
            ));
    (!compatible)
        .then(|| format!("'start' and 'end' have incompatible dtypes, got {first} and {last}"))
}

/// The class of what a range or a repeat gives where it is the arguments that decide it: the dtype
/// a repeat is given or the dtype of its value, the number or the moment a linear space is made of,
/// and the moments of a range of moments, in the zone they are given, read under `policy`, or that
/// their bounds have.
pub(super) fn range_class(
    start: &Call,
    arguments: &[(String, Operand)],
    policy: TimeZonePolicy,
) -> Option<Representative> {
    use Representative as R;
    let class_of = |name: &str| {
        arguments
            .iter()
            .find(|(given, _)| given == name)
            .and_then(|(_, operand)| operand.dtype)
    };
    // A number typed without a dtype takes the one it is met with.
    let is_a_number = |name: &str| {
        arguments.iter().any(|(given, operand)| {
            given == name
                && (operand.loose.is_some()
                    || operand.dtype.is_some_and(|class| {
                        matches!(
                            class,
                            R::Int8
                                | R::Int16
                                | R::Int32
                                | R::Int64
                                | R::Int128
                                | R::UInt8
                                | R::UInt16
                                | R::UInt32
                                | R::UInt64
                                | R::UInt128
                                | R::Float16
                                | R::Float32
                                | R::Float64
                        )
                    }))
        })
    };
    match start.entry_id() {
        "polars.repeat" => match start.argument("dtype") {
            Some(Value::Dtype(dtype)) => Representative::of(dtype.as_dtype()),
            _ => class_of("value"),
        },
        "polars.linear_space" => match (class_of("start"), class_of("end")) {
            (Some(R::Float32), Some(R::Float32)) => Some(R::Float32),
            (Some(R::Float16), Some(R::Float16)) => Some(R::Float16),
            (Some(R::Date), Some(R::Date)) => Some(R::Datetime),
            (Some(first), Some(last))
                if first == last
                    && matches!(
                        first,
                        R::Datetime | R::DatetimeZoned | R::Time | R::Duration
                    ) =>
            {
                Some(first)
            }
            _ if is_a_number("start") && is_a_number("end") => Some(R::Float64),
            _ => None,
        },
        "polars.datetime_range" => {
            let zone_given = matches!(
                start.argument("time_zone"),
                Some(Value::TimeZone(Some(text)))
                    if matches!(resolve_time_zone(text, policy), Ok(Some(_)))
            );
            match (class_of("start"), class_of("end")) {
                _ if zone_given => Some(R::DatetimeZoned),
                (Some(R::DatetimeZoned), _) | (_, Some(R::DatetimeZoned)) => Some(R::DatetimeZoned),
                (Some(R::Date | R::Datetime), Some(R::Date | R::Datetime)) => Some(R::Datetime),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The unit a moment or a length of time of the dtype is counted in.
const fn unit_of(dtype: &Dtype) -> Option<TimeUnit> {
    match dtype {
        Dtype::Datetime(unit, _) | Dtype::Duration(unit) => Some(*unit),
        _ => None,
    }
}

/// The unit the chain is counted in after `link`, which follows a value counted in `before`: what a
/// method that is given a unit says it gives, and the unit it follows for
/// the others, where they give a moment or a length of time.
pub(super) fn unit_after(
    entry: &Entry,
    before: Option<TimeUnit>,
    standing: &Standing,
) -> Option<TimeUnit> {
    let result = standing.verdict()?.allowance()?.result()?;
    if !matches!(
        result.class(),
        Some(Representative::Datetime | Representative::DatetimeZoned | Representative::Duration)
    ) {
        return None;
    }
    // A call that is given a unit, or that reads text as a moment, counts it in a unit of its own.
    if reads_text_as_a_time(entry.id().as_str())
        || entry
            .parameters()
            .iter()
            .any(|parameter| parameter.name() == "time_unit")
    {
        return result.dtype().and_then(unit_of);
    }
    before
}

impl Walker<'_> {
    /// The names of the two zones of the bounds `start` and `end` of a range, where both are moments,
    /// their zones are known and they differ.
    pub(super) fn bounds_clash(&self, arguments: &[(String, Operand)]) -> Option<(String, String)> {
        const NONE: &str = "no time zone";
        let zone_of = |name: &str| {
            arguments
                .iter()
                .find(|(given, _)| given == name)
                .and_then(|(_, operand)| operand.zone)
        };
        let named = |at: usize| self.zones[at].clone();
        match (zone_of("start")?, zone_of("end")?) {
            (Zone::Named(first), Zone::Named(second)) if first != second => {
                Some((named(first), named(second)))
            }
            (Zone::Named(first), Zone::Naive) => Some((named(first), NONE.to_owned())),
            (Zone::Naive, Zone::Named(second)) => Some((NONE.to_owned(), named(second))),
            _ => None,
        }
    }

    /// The zone of the moment a start gives, where its arguments decide it.
    pub(super) fn start_zone(&mut self, start: &Call) -> Option<Zone> {
        let zone = match self.start_dtype(start)? {
            Cow::Owned(Dtype::Datetime(_, zone)) => zone,
            Cow::Borrowed(Dtype::Datetime(_, zone)) => zone.clone(),
            _ => return None,
        };
        Some(match zone {
            None => Zone::Naive,
            Some(name) => self.zone_named(&name),
        })
    }

    /// The names of the two zones of a moment a method follows and an operand it is given as one the
    /// moment is compared with, subtracted by, filled with or bound by, where both are known and
    /// they differ.
    pub(super) fn zone_clash(
        &self,
        entry: &Entry,
        arguments: &[(String, Operand)],
        receiver: Option<Zone>,
    ) -> Option<(String, String)> {
        let zone_of = |name: &str| {
            arguments
                .iter()
                .find(|(given, _)| given == name)
                .and_then(|(_, operand)| operand.zone)
        };
        let differ = |first: Option<Zone>, second: Option<Zone>| match (first, second) {
            (Some(Zone::Named(first)), Some(Zone::Named(second))) if first != second => {
                Some((self.zones[first].clone(), self.zones[second].clone()))
            }
            _ => None,
        };
        entry.parameters().iter().find_map(|parameter| {
            let own = zone_of(parameter.name())?;
            // An operand is met with the value it follows, as a comparison, a difference, a fill and
            // the bounds of an interval are; a parameter that shares a dtype with another is met with
            // that one, as the default of a replacement is with its new values, and the value it
            // follows is no matter.
            if matches!(parameter.role(), Role::Operand | Role::Filler)
                && let Some(clash) = differ(receiver, Some(own))
            {
                return Some(clash);
            }
            let partner = parameter.shares_a_dtype_with()?;
            differ(zone_of(partner), Some(own))
        })
    }

    /// The names of two zones of the values a condition has when this link gives it a value after
    /// the first, where both are known and they differ: Polars finds no dtype that the moments of
    /// two zones have in common, and meets the values where it works out the schema, so a `then` of
    /// a chain is refused as an `otherwise` is, and a condition that has none is refused too.
    pub(super) fn condition_zone_clash(
        &self,
        entry: &Entry,
        cur: &Cur,
        arguments: &[(String, Operand)],
    ) -> Option<(String, String)> {
        if !matches!(
            entry.id().as_str(),
            "ChainedWhen.then" | "Then.otherwise" | "ChainedThen.otherwise"
        ) {
            return None;
        }
        let Cur::Condition { zones, .. } = cur else {
            return None;
        };
        let last = arguments
            .iter()
            .find(|(name, _)| name == "statement")
            .and_then(|(_, operand)| operand.zone);
        let known: Vec<usize> = zones
            .iter()
            .copied()
            .chain(std::iter::once(last))
            .filter_map(|zone| match zone {
                Some(Zone::Named(at)) => Some(at),
                _ => None,
            })
            .collect();
        let first = *known.first()?;
        let other = known.iter().find(|at| **at != first)?;
        Some((self.zones[first].clone(), self.zones[*other].clone()))
    }

    /// The zone the walk holds under `name`.
    fn zone_named(&mut self, name: &str) -> Zone {
        let at = self
            .zones
            .iter()
            .position(|known| known == name)
            .unwrap_or_else(|| {
                self.zones.push(name.to_owned());
                self.zones.len() - 1
            });
        Zone::Named(at)
    }

    /// The zone of the chain after `link`, which follows a moment in `before`: the zone a method that
    /// is given one gives, as the call says it, and the zone it follows for the others, where they
    /// give a moment.
    pub(super) fn zone_after(
        &mut self,
        entry: &Entry,
        before: Option<Zone>,
        standing: &Standing,
    ) -> Option<Zone> {
        let result = standing.verdict()?.allowance()?.result()?;
        match result.class() {
            Some(Representative::Datetime) => Some(Zone::Naive),
            Some(Representative::DatetimeZoned) => {
                if reads_text_as_a_time(entry.id().as_str())
                    || entry
                        .parameters()
                        .iter()
                        .any(|parameter| parameter.kind() == Kind::TimeZone)
                {
                    let Some(Dtype::Datetime(_, Some(zone))) = result.dtype() else {
                        return None;
                    };
                    Some(self.zone_named(zone))
                } else {
                    before.filter(|zone| matches!(zone, Zone::Named(_)))
                }
            }
            _ => None,
        }
    }

    /// The unit the moment or the length of time a start gives is counted in, where its arguments
    /// decide it.
    pub(super) fn start_unit(&self, start: &Call) -> Option<TimeUnit> {
        unit_of(self.start_dtype(start)?.as_ref())
    }
}
