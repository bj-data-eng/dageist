//! The zones and units of `Datetime` values and `Duration` values that an expression holds, and
//! what the functions that make them give.

use super::literals::{is_a_numeric_string, is_an_integer_or_float_cast_literal};
use super::{Cur, Operand, WalkedCall, Walker, Zone};
use dageist_catalog::allowed::{Inner, Representative, ResultDtype, dtype_name};
use dageist_catalog::interval::range_interval;
use dageist_catalog::{Entry, Kind, Role, parses_strings_to_temporal};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    Call, Dtype, EngineError, Field, Root, TimeUnit, TimeZonePolicy, Value, resolve_time_zone,
};
use std::borrow::Cow;

/// What a function that finds the supertype of its expressions gives: the class of their supertype,
/// and the unit, the zone and the width that class has where the expressions that are of it agree
/// on one, which the pairs of the dtype table do not say, as they hold one example of a class.
pub(super) struct Supertype {
    /// The class of their supertype.
    pub(super) class: Representative,
    /// The unit of a `Datetime` or a `Duration`: the coarsest of the expressions that are of the
    /// class, as Polars finds their supertype, where all of them have one that is known.
    pub(super) unit: Option<TimeUnit>,
    /// The zone of a `Datetime`, where it is naive or the `Datetime` values among them are in one
    /// zone.
    pub(super) zone: Option<Zone>,
    /// The width of an array, where the arrays among them share one.
    pub(super) width: Option<usize>,
}

/// How coarse a unit is: the coarser a unit, the fewer of its ticks make a second.
const fn coarseness(unit: TimeUnit) -> u8 {
    match unit {
        TimeUnit::Milliseconds => 0,
        TimeUnit::Microseconds => 1,
        TimeUnit::Nanoseconds => 2,
    }
}

/// The coarsest of the units, where every one of them is known; none for none.
fn coarsest(units: impl Iterator<Item = Option<TimeUnit>>) -> Option<TimeUnit> {
    let mut found: Option<TimeUnit> = None;
    for unit in units {
        let unit = unit?;
        found = Some(match found {
            Some(held) if coarseness(held) <= coarseness(unit) => held,
            _ => unit,
        });
    }
    found
}

/// How a function that gathers expressions wraps their supertype.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wrapped {
    /// It gives their supertype.
    Not,
    /// It gives a list whose inner dtype is their supertype.
    InAList,
    /// It gives an array whose inner dtype is their supertype.
    InAnArray,
}

impl Supertype {
    /// The supertype of `arguments`, where the table says it as `result`.
    pub(super) fn of(
        function: &str,
        result: Option<&ResultDtype>,
        arguments: &[(String, Operand)],
    ) -> Option<Self> {
        let class = result?.class()?;
        fn common<T: PartialEq + Copy>(mut values: impl Iterator<Item = Option<T>>) -> Option<T> {
            let first = values.next()??;
            values.all(|value| value == Some(first)).then_some(first)
        }
        let (wrapped, basis) = Self::wrapping(function, class);
        let temporal = matches!(
            basis,
            Representative::Datetime | Representative::DatetimeZoned | Representative::Duration
        );
        // The inner dtype of what is gathered into a list or an array is the supertype of the
        // dtypes of its values, which the walk follows where every one of them is the inner dtype:
        // a value that is itself a list or an array has a unit, a zone and a precision it does not
        // carry.
        let followed = wrapped == Wrapped::Not
            || arguments
                .iter()
                .all(|(_, operand)| operand.dtype == Some(basis));
        let of_the_class = || Self::of_the_class(basis, arguments);
        Some(Self {
            class,
            unit: (temporal && followed)
                .then(|| coarsest(of_the_class().map(|operand| operand.unit)))
                .flatten(),
            zone: match basis {
                Representative::Datetime if followed => Some(Zone::Naive),
                Representative::DatetimeZoned if followed => {
                    common(of_the_class().map(|operand| operand.zone))
                }
                _ => None,
            },
            width: match (function, class) {
                // The values gathered into an array make one as wide as all of them together: an
                // array is as wide as it is, and any other value is one.
                ("polars.concat_arr", Representative::Array(_)) => Self::gathered_width(arguments),
                (_, Representative::Array(_)) if wrapped == Wrapped::Not => {
                    common(of_the_class().map(|operand| operand.width))
                }
                _ => None,
            },
        })
    }

    /// How `function` wraps the supertype of its expressions, and the class that its unit, zone and
    /// precision are read of: the inner dtype of a list or an array that is gathered, and the class
    /// itself otherwise.
    fn wrapping(function: &str, class: Representative) -> (Wrapped, Representative) {
        match (function, class) {
            ("polars.concat_list" | "polars.list", Representative::List(inner)) => {
                (Wrapped::InAList, inner.class())
            }
            ("polars.concat_arr", Representative::Array(inner)) => {
                (Wrapped::InAnArray, inner.class())
            }
            _ => (Wrapped::Not, class),
        }
    }

    /// The width of the array that the expressions of `arguments` are gathered into: the sum of the
    /// widths of the arrays among them, and 1 for each that is not an array, where the width of
    /// each array is known.
    fn gathered_width(arguments: &[(String, Operand)]) -> Option<usize> {
        let mut width = 0_usize;
        for (_, operand) in arguments {
            width += match operand.dtype? {
                Representative::Array(_) => operand.width?,
                _ => 1,
            };
        }
        Some(width)
    }

    /// The expressions among `arguments` that are of `class`.
    fn of_the_class(
        class: Representative,
        arguments: &[(String, Operand)],
    ) -> impl Iterator<Item = &Operand> {
        arguments
            .iter()
            .map(|(_, operand)| operand)
            .filter(move |operand| operand.dtype == Some(class))
    }

    /// What the function `function` gives of `arguments` where the tables measured it on one
    /// dtype of a class and the unit, the zone or the precision of what it is given decides the
    /// dtype in full: the dtype where they decide it, and the class alone where the walk does not
    /// follow them; none where the class is not one that has such a part. `zones` are the names of
    /// the zones the walk holds.
    pub(super) fn dtype(
        &self,
        function: &str,
        arguments: &[(String, Operand)],
        zones: &[String],
    ) -> Option<ResultDtype> {
        let (wrapped, basis) = Self::wrapping(function, self.class);
        let timed = matches!(
            basis,
            Representative::Datetime
                | Representative::DatetimeZoned
                | Representative::Duration
                | Representative::Decimal
        );
        let element = match basis {
            Representative::Datetime => self.unit.map(|unit| Dtype::Datetime(unit, None)),
            Representative::DatetimeZoned => match (self.unit, self.zone) {
                (Some(unit), Some(Zone::Named(at))) => {
                    Some(Dtype::Datetime(unit, Some(zones[at].clone())))
                }
                _ => None,
            },
            Representative::Duration => self.unit.map(Dtype::Duration),
            Representative::Decimal if wrapped == Wrapped::Not => {
                Self::decimal(function, arguments)
            }
            Representative::Decimal => Self::decimal_of_a_list(function, arguments),
            _ => None,
        };
        match wrapped {
            Wrapped::Not if !timed => None,
            Wrapped::Not => Some(element.map_or_else(
                || ResultDtype::of_class_alone(self.class),
                ResultDtype::of_dtype,
            )),
            Wrapped::InAList if !timed => None,
            Wrapped::InAList => Some(element.map_or_else(
                || ResultDtype::of_class_alone(self.class),
                |element| ResultDtype::of_dtype(Dtype::List(Box::new(element))),
            )),
            Wrapped::InAnArray => Some(match (element, self.width) {
                (Some(element), Some(width)) => {
                    ResultDtype::of_dtype(Dtype::Array(Box::new(element), width))
                }
                _ => ResultDtype::of_class_alone(self.class),
            }),
        }
    }

    /// What the table says `function` gives of what it gathers, where the elements it gathers have
    /// no unit, zone or precision to follow and the width of the arrays decides the dtype: an array
    /// as wide as all the values gathered into it, and a list of the arrays of one width that are
    /// gathered into it. The table measured one width, which this takes the place of.
    pub(super) fn of_a_width(
        function: &str,
        arguments: &[(String, Operand)],
        table: Option<&ResultDtype>,
    ) -> Option<ResultDtype> {
        let has_a_part = super::gathered::has_a_part;
        let table = table?;
        match (function, table.shape()?) {
            ("polars.concat_arr", Dtype::Array(element, _)) if !has_a_part(element) => {
                Self::gathered_width(arguments)
                    .map(|width| table.of_shape(Dtype::Array(element.clone(), width)))
            }
            ("polars.concat_list", Dtype::List(inner)) => match &**inner {
                Dtype::Array(element, _) if !has_a_part(element) => {
                    let mut widths = arguments
                        .iter()
                        .map(|(_, operand)| operand)
                        .filter(|operand| matches!(operand.dtype, Some(Representative::Array(_))))
                        .map(|operand| operand.width);
                    let first = widths.next()??;
                    widths.all(|width| width == Some(first)).then(|| {
                        table.of_shape(Dtype::List(Box::new(Dtype::Array(element.clone(), first))))
                    })
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The decimal of the inner dtype of a list or an array of decimals, which Polars gathers of
    /// the decimal they all are, or, of a list, finds as it finds the supertype of decimals.
    fn decimal_of_a_list(function: &str, arguments: &[(String, Operand)]) -> Option<Dtype> {
        if matches!(function, "polars.concat_list" | "polars.list") {
            return Self::decimal("polars.coalesce", arguments);
        }
        let mut held = arguments.iter().map(|(_, operand)| operand.decimal);
        let first = held.next()??;
        held.all(|decimal| decimal == Some(first))
            .then_some(Dtype::Decimal(first.0, first.1))
    }

    /// The decimal Polars gives of decimals: the scale of the one that has the most, and as many
    /// digits before the point as the one that has the most, to the 38 digits a decimal holds; a
    /// sum has all of them. Where one of the expressions is no decimal whose precision is known,
    /// none.
    fn decimal(function: &str, arguments: &[(String, Operand)]) -> Option<Dtype> {
        let mut held = Vec::new();
        for (_, operand) in arguments
            .iter()
            .filter(|(_, operand)| operand.dtype.is_some())
        {
            if operand.dtype != Some(Representative::Decimal) {
                return None;
            }
            held.push(operand.decimal?);
        }
        let scale = held.iter().map(|(_, scale)| *scale).max()?;
        let whole = held
            .iter()
            .map(|(precision, scale)| precision.saturating_sub(*scale))
            .max()?;
        match function {
            "polars.min_horizontal" | "polars.max_horizontal" | "polars.coalesce" => {
                Some(Dtype::Decimal((whole + scale).min(38), scale))
            }
            "polars.sum_horizontal" => Some(Dtype::Decimal(38, scale)),
            _ => None,
        }
    }
}

/// The unit a call is given for the parameter `parameter`, one of the three a time unit has, if it
/// is given one.
fn time_unit_word(call: &Call, parameter: &str) -> Option<String> {
    match call.argument(parameter) {
        Some(Value::Choice(word)) => Some(word.clone()),
        _ => None,
    }
}

/// The dtype a function that makes a date, a time, a `Datetime` or a `Duration` gives, where its
/// arguments decide it: the unit and the zone it is given, which Python reads as it builds it,
/// and the unit a count since 1970 is read in. A zone is read under `policy`.
pub(super) fn made_dtype(root: &Call, policy: TimeZonePolicy) -> Option<Dtype> {
    let time_zone = |text: &str| {
        resolve_time_zone(text, policy).map(|zone| zone.map(|zone| zone.as_str().to_owned()))
    };
    let unit = |word: &str| TimeUnit::from_ascii(word).unwrap_or(TimeUnit::Microseconds);
    match root.entry_id() {
        "polars.date" => Some(Dtype::Date),
        // The count of the table's rows is a count of one dtype, and so is the index of each row.
        "polars.len" | "polars.row_index" => Some(Dtype::UInt32),
        // `repeat` casts its value to the dtype it is given, and `struct` casts its `Struct` to the
        // schema it is given: the dtype named decides, whatever the values are.
        "polars.repeat" => match root.argument("dtype") {
            Some(Value::Dtype(dtype)) => Some(dtype.as_dtype().clone()),
            _ => None,
        },
        "polars.struct" => struct_of_schema(root),
        // The one or the zero is made the dtype given, `Float64` where there is none.
        "polars.ones" | "polars.zeros" => Some(match root.argument("dtype") {
            Some(Value::Dtype(dtype)) => dtype.as_dtype().clone(),
            _ => Dtype::Float64,
        }),
        "polars.time" => Some(Dtype::Time),
        "polars.datetime" => {
            let unit = unit(&time_unit_word(root, "time_unit").unwrap_or_else(|| "us".to_owned()));
            let zone = match root.argument("time_zone") {
                Some(Value::TimeZone(Some(text))) => time_zone(text).ok()?,
                _ => None,
            };
            Some(Dtype::Datetime(unit, zone))
        }
        "polars.duration" => Some(Dtype::Duration(match time_unit_word(root, "time_unit") {
            Some(word) => unit(&word),
            None if root.argument("nanoseconds").is_some() => TimeUnit::Nanoseconds,
            None => TimeUnit::Microseconds,
        })),
        "polars.int_range" => Some(match root.argument("dtype") {
            Some(Value::Dtype(dtype)) => dtype.as_dtype().clone(),
            _ => Dtype::Int64,
        }),
        "polars.date_range" => Some(Dtype::Date),
        "polars.time_range" => Some(Dtype::Time),
        "polars.int_ranges" => Some(Dtype::List(Box::new(match root.argument("dtype") {
            Some(Value::Dtype(dtype)) => dtype.as_dtype().clone(),
            _ => Dtype::Int64,
        }))),
        "polars.date_ranges" => Some(Dtype::List(Box::new(Dtype::Date))),
        "polars.time_ranges" => Some(Dtype::List(Box::new(Dtype::Time))),
        // The unit and the zone of `Datetime` values that a range makes are those of its bounds
        // unless it is told: they are known here where the call tells them, and by the bounds
        // otherwise.
        "polars.datetime_range" => {
            let interval = match root.argument("interval") {
                Some(Value::Duration(duration)) => range_interval(duration),
                _ => "1d".to_owned(),
            };
            let unit = match time_unit_word(root, "time_unit") {
                Some(word) => unit(&word),
                None if interval.contains("ns") => TimeUnit::Nanoseconds,
                None => return None,
            };
            let zone = match root.argument("time_zone") {
                Some(Value::TimeZone(Some(text))) => time_zone(text).ok()?,
                _ => return None,
            };
            Some(Dtype::Datetime(unit, zone))
        }
        "polars.from_epoch" => Some(match time_unit_word(root, "time_unit").as_deref() {
            Some("d") => Dtype::Date,
            Some("ns") => Dtype::Datetime(TimeUnit::Nanoseconds, None),
            _ => Dtype::Datetime(TimeUnit::Microseconds, None),
        }),
        _ => None,
    }
}

/// The `Struct` of the fields that `schema` of `polars.struct` names, in its order, a name given
/// twice by the later dtype, as a Python `dict` holds it. None where `schema` is left out or
/// names no field, which Python reads as no `schema`.
fn struct_of_schema(root: &Call) -> Option<Dtype> {
    let Some(Value::Pairs(pairs)) = root.argument("schema") else {
        return None;
    };
    let mut fields: Vec<(&str, &Dtype)> = Vec::new();
    for (key, value) in pairs {
        let (Value::Columns(names), Value::Dtype(dtype)) = (key, value) else {
            continue;
        };
        for name in names {
            match fields.iter_mut().find(|(held, _)| held == name) {
                Some(field) => field.1 = dtype.as_dtype(),
                None => fields.push((name, dtype.as_dtype())),
            }
        }
    }
    (!fields.is_empty()).then(|| {
        Dtype::Struct(
            fields
                .into_iter()
                .map(|(name, dtype)| Field::new(name, dtype.clone()))
                .collect(),
        )
    })
}

/// The parts a `Datetime` is made of, which `polars.datetime` folds into a literal where all are.
pub(super) const DATETIME_PARTS: [&str; 7] = [
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "second",
    "microsecond",
];

/// The parts a `Duration` is made of, which `polars.duration` folds into a literal where all
/// are.
pub(super) const DURATION_PARTS: [&str; 8] = [
    "weeks",
    "days",
    "hours",
    "minutes",
    "seconds",
    "milliseconds",
    "microseconds",
    "nanoseconds",
];

/// Checks the parts given as literals in order, stopping where any is a value Polars cannot fold.
pub(super) fn all_parts_fold(
    root: &Call,
    parts: &[&str],
    foldable: impl Fn(&Call) -> Result<bool, EngineError>,
) -> Result<bool, EngineError> {
    for part in parts {
        match root.argument(part) {
            None => {}
            Some(Value::Expression(part)) if part.methods().is_empty() => {
                let Root::Call(call) = part.root() else {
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

/// Whether Polars folds the call into a literal, which it names by an alias: a `Datetime`, with no
/// zone, or a `Duration` whose every part is a numeric literal, given or left to `0`.
/// The values may stop it, which the document does not decide: a month of 13 is no `Datetime`, and
/// Polars then keeps the call and refuses it at execution.
pub(super) fn is_folded_into_a_literal(
    root: &Call,
    questions: QuestionContext<'_>,
) -> Result<bool, EngineError> {
    let (parts, zoned): (&[&str], bool) = match root.entry_id() {
        "polars.datetime" => (
            &DATETIME_PARTS,
            matches!(root.argument("time_zone"), Some(Value::TimeZone(Some(_)))),
        ),
        "polars.duration" => (&DURATION_PARTS, false),
        _ => return Ok(false),
    };
    if zoned {
        return Ok(false);
    }
    all_parts_fold(root, parts, |call| {
        Ok(matches!(
            call.argument("value"),
            Some(Value::Integer(_) | Value::Float(_))
        ) || is_a_numeric_string(call)
            || is_an_integer_or_float_cast_literal(call, questions)?)
    })
}

/// Why the two bounds of a linear space are of dtypes that have none in common, where both are
/// known: two integer or float bounds make floats, and a `Datetime`, a `Time` or a `Duration` has a
/// supertype only with its own dtype, its time unit and time zone included. Each bound is named as
/// the dtype `given` of it,
/// where the walk holds it, and as its class where it does not; a literal without an explicit dtype
/// is named so, which is no dtype.
pub(super) fn incompatible_bounds(
    root: &Call,
    arguments: &[(String, Operand)],
    given: &dyn Fn(&Operand) -> Option<Dtype>,
) -> Option<String> {
    use Representative as R;
    if !matches!(
        root.entry_id(),
        "polars.linear_space" | "polars.linear_spaces"
    ) {
        return None;
    }
    let operand = |name: &str| {
        arguments
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, operand)| operand)
    };
    let class_of = |name: &str| operand(name).and_then(|operand| operand.dtype);
    // A numeric literal without an explicit dtype takes the dtype of the numeric value beside it,
    // and is no other.
    let is_literal_without_dtype =
        |name: &str| operand(name).is_some_and(|operand| operand.literal_without_dtype.is_some());
    let (first, last) = match (class_of("start"), class_of("end")) {
        (Some(first), Some(last)) => (first, last),
        (Some(known), None) if is_literal_without_dtype("end") => (known, R::Int64),
        (None, Some(known)) if is_literal_without_dtype("start") => (R::Int64, known),
        _ => return None,
    };
    let integer_or_float = |class: R| {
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
    // Two `Datetime` values of one class may be of two time units, and two `Duration` values too.
    let of_one_dtype = || match (
        operand("start").and_then(given),
        operand("end").and_then(given),
    ) {
        (Some(first), Some(last)) => first == last,
        _ => true,
    };
    let compatible = (integer_or_float(first) && integer_or_float(last))
        || (first == last
            && matches!(
                first,
                R::Date | R::Datetime | R::DatetimeZoned | R::Time | R::Duration
            )
            && of_one_dtype());
    let named = |name: &str, class: R| match operand(name) {
        Some(operand) if operand.literal_without_dtype.is_some() => {
            "a literal without an explicit dtype".to_owned()
        }
        Some(operand) => {
            given(operand).map_or_else(|| class.class_name(), |dtype| dtype_name(&dtype))
        }
        None => class.class_name(),
    };
    (!compatible).then(|| {
        format!(
            "'start' and 'end' have incompatible dtypes, got {} and {}",
            named("start", first),
            named("end", last)
        )
    })
}

/// Why `date_diff` is given values that it does not count between, where the walk knows them: a
/// `Time` beside a `Date` or a `Datetime`, and a unit of a day or longer of `Time` values. A value
/// of another dtype is refused by the tables.
pub(super) fn date_diff_refused(root: &Call, arguments: &[(String, Operand)]) -> Option<String> {
    use Representative as R;
    if root.entry_id() != "polars.date_diff" {
        return None;
    }
    let class_of = |name: &str| {
        arguments
            .iter()
            .find(|(given, _)| given == name)
            .and_then(|(_, operand)| operand.dtype)
    };
    let (start, end) = (class_of("start"), class_of("end"));
    let is_date_or_datetime =
        |class: Option<R>| matches!(class, Some(R::Date | R::Datetime | R::DatetimeZoned));
    if (start == Some(R::Time) && is_date_or_datetime(end))
        || (end == Some(R::Time) && is_date_or_datetime(start))
    {
        let named = |class: Option<R>| class.map_or_else(String::new, |class| class.class_name());
        return Some(format!(
            "`start` is {} and `end` is {}",
            named(start),
            named(end)
        ));
    }
    let of_time = start == Some(R::Time) || end == Some(R::Time);
    match root.argument("unit") {
        Some(Value::Choice(unit))
            if of_time
                && matches!(unit.as_str(), "year" | "quarter" | "month" | "week" | "day") =>
        {
            Some(format!("`unit` is '{unit}', and the values are Time"))
        }
        _ => None,
    }
}

/// The class of what a range or a repeat gives where it is the arguments that decide it: the dtype
/// a repeat is given or the dtype of its value, the integer, float or `Datetime` values a linear
/// space is made of, and the `Datetime` values of a range of `Datetime` values, in the zone they
/// are given, read under `policy`, or that their bounds have.
pub(super) fn range_class(
    root: &Call,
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
    // A numeric literal without an explicit dtype takes the dtype of the expression beside it.
    let is_integer_or_float_argument = |name: &str| {
        arguments.iter().any(|(given, operand)| {
            given == name
                && (operand.literal_without_dtype.is_some()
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
    // The class of the values of a linear space.
    let of_samples = || match (class_of("start"), class_of("end")) {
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
        _ if is_integer_or_float_argument("start") && is_integer_or_float_argument("end") => {
            Some(R::Float64)
        }
        _ => None,
    };
    // The class of the values of a range of `Datetime` values.
    let of_datetimes = || {
        let zone_given = matches!(
            root.argument("time_zone"),
            Some(Value::TimeZone(Some(text)))
                if matches!(resolve_time_zone(text, policy), Ok(Some(_)))
        );
        match (class_of("start"), class_of("end")) {
            _ if zone_given => Some(R::DatetimeZoned),
            (Some(R::DatetimeZoned), _) | (_, Some(R::DatetimeZoned)) => Some(R::DatetimeZoned),
            (Some(R::Date | R::Datetime), Some(R::Date | R::Datetime)) => Some(R::Datetime),
            _ => None,
        }
    };
    match root.entry_id() {
        "polars.repeat" => match root.argument("dtype") {
            Some(Value::Dtype(dtype)) => Representative::of(dtype.as_dtype()),
            _ => class_of("value"),
        },
        "polars.linear_space" => of_samples(),
        "polars.linear_spaces" => {
            let inner = Inner::of_class(of_samples()?)?;
            Some(if is_given_as_an_array(root) {
                R::Array(inner)
            } else {
                R::List(inner)
            })
        }
        "polars.datetime_range" => of_datetimes(),
        "polars.datetime_ranges" => Inner::of_class(of_datetimes()?).map(R::List),
        _ => None,
    }
}

/// Whether `linear_spaces` is told to give an array of each row's values.
fn is_given_as_an_array(root: &Call) -> bool {
    matches!(root.argument("as_array"), Some(Value::Boolean(Some(true))))
}

/// The integer that `num_samples` of `linear_spaces` writes where it is an integer literal, with an
/// integer dtype or none, and no method after it, and the dtype it is written with.
fn literal_samples(root: &Call) -> Option<(i64, Option<&Dtype>)> {
    let Some(Value::Expression(expression)) = root.argument("num_samples") else {
        return None;
    };
    let Root::Call(literal) = expression.root() else {
        return None;
    };
    if !expression.methods().is_empty() || literal.entry_id() != "polars.lit" {
        return None;
    }
    let dtype = match literal.argument("dtype") {
        None => None,
        Some(Value::Dtype(dtype)) => match dtype.as_dtype() {
            dtype @ (Dtype::Int8
            | Dtype::Int16
            | Dtype::Int32
            | Dtype::Int64
            | Dtype::Int128
            | Dtype::UInt8
            | Dtype::UInt16
            | Dtype::UInt32
            | Dtype::UInt64
            | Dtype::UInt128) => Some(dtype),
            _ => return None,
        },
        Some(_) => return None,
    };
    match literal.argument("value") {
        Some(Value::Integer(value)) => Some((*value, dtype)),
        _ => None,
    }
}

/// The width of the array that `linear_spaces` gives where `as_array` is set: the number that
/// `num_samples` writes, where Polars reads it as a width, which it does of each integer dtype but
/// `UInt128`.
fn constant_samples(root: &Call) -> Option<usize> {
    match literal_samples(root)? {
        (_, Some(Dtype::UInt128)) => None,
        (value, _) => usize::try_from(value).ok(),
    }
}

/// Why the `num_samples` of `linear_spaces` with `as_array` is not the width of the array it gives,
/// where that is so. A negative literal without a dtype is refused as a negative count instead.
pub(super) fn array_width_refused(root: &Call) -> Option<&'static str> {
    if root.entry_id() != "polars.linear_spaces"
        || !is_given_as_an_array(root)
        || constant_samples(root).is_some()
    {
        return None;
    }
    match literal_samples(root) {
        Some((value, None)) if value < 0 => None,
        Some((_, Some(Dtype::UInt128))) => {
            Some("`num_samples` is a `UInt128` literal, which Polars does not read as the width")
        }
        _ => Some("`num_samples` is no integer literal"),
    }
}

impl Walker<'_> {
    /// The dtype of what a range whose class is `class` gives, where the walk follows it past the
    /// tables: in full where it follows the time unit, the time zone and the width that its
    /// arguments decide, and the class alone otherwise, since the tables measured one of each.
    pub(super) fn dtype_of_range(
        &self,
        root: &Call,
        arguments: &[(String, Operand)],
        class: Option<Representative>,
    ) -> Option<ResultDtype> {
        let element = match root.entry_id() {
            "polars.datetime_range" => {
                return match self.datetime_of_range(root, arguments) {
                    Some(full) => Some(ResultDtype::of_dtype(full)),
                    None => class.map(ResultDtype::of_class_alone),
                };
            }
            // The dtype of the integers is the one the call is given, whatever bounds it is given,
            // and the tables measure it only beside a bound.
            "polars.int_ranges" => {
                return made_dtype(root, self.questions.time_zone_policy())
                    .map(ResultDtype::of_dtype);
            }
            "polars.datetime_ranges" => self.datetime_of_range(root, arguments),
            "polars.linear_spaces" => self.sample_of_each_row(arguments),
            _ => return None,
        };
        let full = element.and_then(|element| match class? {
            Representative::List(_) => Some(Dtype::List(Box::new(element))),
            Representative::Array(_) => {
                Some(Dtype::Array(Box::new(element), constant_samples(root)?))
            }
            _ => None,
        });
        match full {
            Some(full) => Some(ResultDtype::of_dtype(full)),
            None => class.map(ResultDtype::of_class_alone),
        }
    }

    /// The dtype of the values of a range of `Datetime` values, as Polars finds it: the time unit
    /// it is given, or `ns` where its interval says `ns`, or the coarsest of its `Datetime`
    /// bounds', or `us` of two dates, and the time zone it is given, or that of a `Datetime`
    /// bound.
    fn datetime_of_range(&self, root: &Call, arguments: &[(String, Operand)]) -> Option<Dtype> {
        use Representative as R;
        let bounds: Vec<&Operand> = arguments
            .iter()
            .filter(|(name, _)| name == "start" || name == "end")
            .map(|(_, operand)| operand)
            .collect();
        if bounds
            .iter()
            .any(|held| !matches!(held.dtype, Some(R::Date | R::Datetime | R::DatetimeZoned)))
        {
            return None;
        }
        let datetimes = || {
            bounds
                .iter()
                .filter(|held| matches!(held.dtype, Some(R::Datetime | R::DatetimeZoned)))
        };
        let interval = match root.argument("interval") {
            Some(Value::Duration(duration)) => range_interval(duration),
            _ => "1d".to_owned(),
        };
        let unit = match time_unit_word(root, "time_unit") {
            Some(word) => TimeUnit::from_ascii(&word)?,
            None if interval.contains("ns") => TimeUnit::Nanoseconds,
            None if datetimes().next().is_none() => TimeUnit::Microseconds,
            None => coarsest(datetimes().map(|held| held.unit))?,
        };
        let given = match root.argument("time_zone") {
            Some(Value::TimeZone(Some(text))) => {
                resolve_time_zone(text, self.questions.time_zone_policy())
                    .ok()?
                    .map(|zone| zone.as_str().to_owned())
            }
            _ => None,
        };
        let zone = match given {
            Some(zone) => Some(zone),
            None => match datetimes().find(|held| held.dtype == Some(R::DatetimeZoned)) {
                Some(held) => match held.zone {
                    Some(Zone::Named(at)) => Some(self.zones[at].clone()),
                    _ => return None,
                },
                None => None,
            },
        };
        Some(Dtype::Datetime(unit, zone))
    }

    /// The inner dtype of `linear_spaces`: that of two bounds of one temporal dtype, a `Datetime`
    /// of `us` of two dates, `Float32` or `Float16` of two bounds of it, and `Float64` of other
    /// numeric bounds.
    fn sample_of_each_row(&self, arguments: &[(String, Operand)]) -> Option<Dtype> {
        use Representative as R;
        let bound = |name: &str| {
            arguments
                .iter()
                .find(|(given, _)| given == name)
                .map(|(_, operand)| operand)
        };
        let (start, end) = (bound("start")?, bound("end")?);
        match (start.dtype, end.dtype) {
            (Some(R::Date), Some(R::Date)) => Some(Dtype::Datetime(TimeUnit::Microseconds, None)),
            (Some(R::Float32), Some(R::Float32)) => Some(Dtype::Float32),
            (Some(R::Float16), Some(R::Float16)) => Some(Dtype::Float16),
            (Some(first), Some(last))
                if first == last
                    && matches!(
                        first,
                        R::Datetime | R::DatetimeZoned | R::Time | R::Duration
                    ) =>
            {
                self.dtype_given(start)
            }
            _ => Some(Dtype::Float64),
        }
    }
}

/// The unit a `Datetime` or a `Duration` of the dtype is counted in.
pub(super) const fn unit_of(dtype: &Dtype) -> Option<TimeUnit> {
    match dtype {
        Dtype::Datetime(unit, _) | Dtype::Duration(unit) => Some(*unit),
        _ => None,
    }
}

/// Whether the time unit and the time zone of what `entry` gives are those of the dtype the call
/// makes: a method that parses a string as a temporal value, and `cast`, `json_decode` and
/// `bin.reinterpret`, which are given the dtype they cast to, decode or read the bytes as.
fn sets_its_temporal_dtype(entry: &Entry) -> bool {
    let id = entry.id().as_str();
    parses_strings_to_temporal(id)
        || matches!(
            id,
            "Expr.cast" | "Expr.str.json_decode" | "Expr.bin.reinterpret"
        )
}

/// The unit the expression is counted in after `entry`, which follows a value counted in `before`:
/// what a method that is given a unit says it gives, and the unit it follows for the others, where
/// they give a `Datetime` or a `Duration`.
pub(super) fn unit_after(
    entry: &Entry,
    before: Option<TimeUnit>,
    walked_call: &WalkedCall,
) -> Option<TimeUnit> {
    let result = walked_call.verdict()?.allowance()?.result()?;
    if !matches!(
        result.class(),
        Some(Representative::Datetime | Representative::DatetimeZoned | Representative::Duration)
    ) {
        return None;
    }
    // A call that is given a unit, that parses a string as a `Datetime` or that decodes one, counts
    // it in a unit of its own.
    if sets_its_temporal_dtype(entry)
        // A call with a body gives what its body does.
        || entry.body_parameter().is_some()
        // A `reshape` gives the inner dtype of a list or an array, whose unit the class of what
        // it follows does not say.
        || entry.id().as_str() == "Expr.reshape"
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
    /// The names of the zones of two of the `Datetime` values that a function casts to their
    /// supertype, where both are known and they differ: Polars finds no supertype of the `Datetime`
    /// values of two zones.
    pub(super) fn supertype_zone_clash(
        &self,
        arguments: &[(String, Operand)],
    ) -> Option<(String, String)> {
        let zones: Vec<usize> = arguments
            .iter()
            .filter_map(|(_, operand)| match operand.zone {
                Some(Zone::Named(at)) => Some(at),
                _ => None,
            })
            .collect();
        let first = *zones.first()?;
        let other = zones.iter().find(|other| **other != first)?;
        Some((self.zones[first].clone(), self.zones[*other].clone()))
    }

    /// The names of the two zones of the bounds `start` and `end` of a range, where both are
    /// `Datetime` values, their zones are known and they differ.
    pub(super) fn bounds_clash(&self, arguments: &[(String, Operand)]) -> Option<(String, String)> {
        const NAIVE: &str = "no time zone";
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
            (Zone::Named(first), Zone::Naive) => Some((named(first), NAIVE.to_owned())),
            (Zone::Naive, Zone::Named(second)) => Some((NAIVE.to_owned(), named(second))),
            _ => None,
        }
    }

    /// The zone of the `Datetime` a root gives, where its arguments decide it.
    pub(super) fn root_time_zone(&mut self, root: &Call) -> Option<Zone> {
        let zone = match self.root_dtype(root)? {
            Cow::Owned(Dtype::Datetime(_, zone)) => zone,
            Cow::Borrowed(Dtype::Datetime(_, zone)) => zone.clone(),
            _ => return None,
        };
        Some(match zone {
            None => Zone::Naive,
            Some(name) => self.zone_named(&name),
        })
    }

    /// The names of the two zones of a `Datetime` a method follows and an operand it is given as
    /// one the `Datetime` is compared with, subtracted by, filled with or bound by, where both are
    /// known and they differ.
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
            // An operand is cast to a supertype with the value it follows, as a comparison, a
            // difference, a fill and the bounds of an interval are; a parameter that shares a dtype
            // with another is cast to a supertype with that one, as the default of a replacement is
            // with its new values, and the value it follows is no matter.
            if matches!(parameter.role(), Role::Operand | Role::Filler)
                && let Some(clash) = differ(receiver, Some(own))
            {
                return Some(clash);
            }
            let partner = parameter.shares_a_dtype_with()?;
            differ(zone_of(partner), Some(own))
        })
    }

    /// The names of two zones of the values a condition has when this method gives it a value after
    /// the first, where both are known and they differ: Polars finds no supertype of `Datetime`
    /// values of two zones, and looks for one at schema resolution, so a `then` of an expression
    /// is refused as an `otherwise` is, and a condition that has none is refused too.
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

    /// The zone of `dtype`, where it is a `Datetime`: naive, or the one the walk holds its name
    /// under.
    pub(super) fn zone_of_dtype(&mut self, dtype: &Dtype) -> Option<Zone> {
        match dtype {
            Dtype::Datetime(_, None) => Some(Zone::Naive),
            Dtype::Datetime(_, Some(name)) => Some(self.zone_named(name)),
            _ => None,
        }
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

    /// The zone of the expression after `entry`, which follows a `Datetime` in `before`: the zone a
    /// method that is given one gives, as the call says it, and the zone it follows for the others,
    /// where they give a `Datetime`.
    pub(super) fn zone_after(
        &mut self,
        entry: &Entry,
        before: Option<Zone>,
        walked_call: &WalkedCall,
    ) -> Option<Zone> {
        let result = walked_call.verdict()?.allowance()?.result()?;
        match result.class() {
            Some(Representative::Datetime) => Some(Zone::Naive),
            Some(Representative::DatetimeZoned) => {
                if sets_its_temporal_dtype(entry)
                    || entry.body_parameter().is_some()
                    || entry.id().as_str() == "Expr.reshape"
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

    /// The unit the `Datetime` or the `Duration` a root gives is counted in, where its
    /// arguments decide it.
    pub(super) fn root_time_unit(&self, root: &Call) -> Option<TimeUnit> {
        unit_of(self.root_dtype(root)?.as_ref())
    }
}
