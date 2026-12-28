//! The bins of `bin_intervals`, `bin_quantiles` and `bin_ranks`: what the column that is binned
//! takes of the breakpoints, and the dtypes of what the calls give.
//!
//! A list of breakpoints is judged in the steps in which Polars takes it, each on the result of
//! the one before:
//!
//! 1. Python makes one `Series` of the list, of the dtype of its first item.
//! 2. Polars casts it to the supertype of its dtype and that of the column, where both are numeric,
//!    and to the dtype of the column otherwise. The breakpoints that the call gives back are of
//!    that dtype.
//! 3. Each value is one that the dtype holds, or the list is refused.
//! 4. No value, as that dtype holds it, is smaller than the one before it.
//!
//! Polars does all of it at schema resolution, whatever the rows. The tables were measured with
//! no breakpoint and no label, so they say nothing of either.

use std::cmp::Ordering;

use dageist_catalog::allowed::{Representative, is_numeric, supertype};
use dageist_catalog::binning::{
    BinSpec, bin_arguments_refused, bin_dtype, bin_labels_refused, bin_spec,
};
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, EngineError, LiteralValue, Rule, ScalarValue, Value,
};

use super::Walker;
use crate::allowed::Bins;

/// What the walk says of a binning method: what it gives, and why it is refused where it is.
pub(super) struct Binned {
    pub(super) bins: Bins,
    pub(super) refused: Option<(Rule, String)>,
}

/// The values of the `Series` that Python makes of a list of breakpoints, which are of one dtype.
#[derive(Debug, Clone, PartialEq)]
enum Series<'a> {
    Integers(Vec<i64>),
    Floats(Vec<f64>),
    Strings(Vec<&'a str>),
    Booleans(Vec<bool>),
    Empty,
}

impl<'a> Series<'a> {
    /// The `Series` of `breaks`, of the dtype of its first item: the integers and Booleans after a
    /// float are floats in it, and the Booleans after an integer are integers. `None` where Python
    /// makes none, which the arguments are refused for.
    fn of(breaks: &'a [Value]) -> Option<Self> {
        let integer = |value: &Value| match value {
            Value::Integer(value) => Some(*value),
            Value::Boolean(Some(value)) => Some(i64::from(*value)),
            _ => None,
        };
        #[allow(clippy::cast_precision_loss)]
        let float = |value: &Value| match value {
            Value::Float(value) => Some(*value),
            other => integer(other).map(|value| value as f64),
        };
        Some(match breaks.first() {
            None => Self::Empty,
            Some(Value::Integer(_)) => {
                Self::Integers(breaks.iter().map(integer).collect::<Option<_>>()?)
            }
            Some(Value::Float(_)) => Self::Floats(breaks.iter().map(float).collect::<Option<_>>()?),
            Some(Value::String(_)) => Self::Strings(
                breaks
                    .iter()
                    .map(|value| match value {
                        Value::String(value) => Some(value.as_str()),
                        _ => None,
                    })
                    .collect::<Option<_>>()?,
            ),
            Some(Value::Boolean(_)) => Self::Booleans(
                breaks
                    .iter()
                    .map(|value| match value {
                        Value::Boolean(value) => *value,
                        _ => None,
                    })
                    .collect::<Option<_>>()?,
            ),
            Some(_) => return None,
        })
    }

    /// The dtype of the `Series`.
    const fn dtype(&self) -> Dtype {
        match self {
            Self::Integers(_) => Dtype::Int64,
            Self::Floats(_) => Dtype::Float64,
            Self::Strings(_) => Dtype::String,
            Self::Booleans(_) => Dtype::Boolean,
            Self::Empty => Dtype::Null,
        }
    }

    /// The values as literals, which the engine casts.
    fn literals(&self) -> Option<Vec<LiteralValue>> {
        Some(match self {
            Self::Integers(values) => values.iter().copied().map(LiteralValue::Integer).collect(),
            Self::Floats(values) => values
                .iter()
                .map(|value| LiteralValue::float(*value).ok())
                .collect::<Option<_>>()?,
            Self::Strings(values) => values
                .iter()
                .map(|value| LiteralValue::String((*value).to_owned()))
                .collect(),
            Self::Booleans(values) => values.iter().copied().map(LiteralValue::Boolean).collect(),
            Self::Empty => Vec::new(),
        })
    }
}

/// The breakpoints as the dtype they are cast to holds them, in which Polars orders them.
#[derive(Debug, Clone, PartialEq)]
enum Keys {
    /// Integers, and what Polars holds as one: a `Boolean`, a temporal value, the place of a
    /// category of an `Enum` and the units of a `Decimal`.
    Exact(Vec<i128>),
    Floats(Vec<f64>),
    Strings(Vec<String>),
}

impl Keys {
    /// The keys of the values that the engine casts the breakpoints to, which are of one dtype.
    fn of_scalars(values: &[ScalarValue]) -> Option<Self> {
        let float = |value: &ScalarValue| match value {
            ScalarValue::Float16(bits) => Some(float16(*bits)),
            ScalarValue::Float32(bits) => Some(f64::from(f32::from_bits(*bits))),
            ScalarValue::Float64(bits) => Some(f64::from_bits(*bits)),
            _ => None,
        };
        let string = |value: &ScalarValue| match value {
            ScalarValue::String(value) => Some(value.clone()),
            _ => None,
        };
        let exact = |value: &ScalarValue| match value {
            ScalarValue::Integer(value) => Some(*value),
            ScalarValue::Unsigned(value) => i128::try_from(*value).ok(),
            ScalarValue::Boolean(value) => Some(i128::from(*value)),
            ScalarValue::Date(value) => Some(i128::from(*value)),
            ScalarValue::Time(value)
            | ScalarValue::Datetime(value)
            | ScalarValue::Duration(value) => Some(i128::from(*value)),
            _ => None,
        };
        match values.first() {
            Some(first) if float(first).is_some() => values
                .iter()
                .map(float)
                .collect::<Option<_>>()
                .map(Self::Floats),
            Some(ScalarValue::String(_)) => values
                .iter()
                .map(string)
                .collect::<Option<_>>()
                .map(Self::Strings),
            _ => values
                .iter()
                .map(exact)
                .collect::<Option<_>>()
                .map(Self::Exact),
        }
    }

    /// Whether a value is smaller than the one before it, with a NaN after every float.
    fn decrease(&self) -> bool {
        match self {
            Self::Exact(keys) => keys.windows(2).any(|pair| pair[1] < pair[0]),
            Self::Floats(keys) => keys.windows(2).any(|pair| {
                pair[1]
                    .partial_cmp(&pair[0])
                    .unwrap_or_else(|| pair[1].is_nan().cmp(&pair[0].is_nan()))
                    == Ordering::Less
            }),
            Self::Strings(keys) => keys.windows(2).any(|pair| pair[1] < pair[0]),
        }
    }
}

/// Why a list of breakpoints is refused, or the dtype of the breakpoints that the call gives back
/// where the walk knows it.
type Breakpoints = Result<Option<Dtype>, String>;

/// The values of a list of breakpoints as the dtype they are cast to holds them, `None` where the
/// walk cannot tell them, or why that dtype holds one of them not.
type Held = Result<Option<Keys>, String>;

impl Walker<'_> {
    /// What the walk says of the binning method `method` that follows a value of the class
    /// `class`, whose dtype in full is `full` where the walk knows it.
    pub(super) fn binned(
        &self,
        method: &Call,
        class: Option<Representative>,
        full: Option<Dtype>,
    ) -> Result<Binned, EngineError> {
        let entry = method.entry_id();
        let mut refused = bin_arguments_refused(method);
        let mut breakpoint = full.clone();
        if refused.is_none() {
            match bin_spec(method) {
                // The count of `bin_quantiles` of a column that is not numeric is the tables' to
                // refuse, as a list of its quantiles is.
                Some(BinSpec::Count(_))
                    if entry == "Expr.bin_intervals"
                        && class.is_some_and(|class| !is_numeric(class)) =>
                {
                    refused = Some((
                        Rule::BinCountTakesNumeric,
                        "`intervals` is a count".to_owned(),
                    ));
                }
                Some(BinSpec::Breaks(breaks)) => match self.breakpoints(breaks, class, full)? {
                    Ok(dtype) => breakpoint = dtype,
                    Err(said) => refused = Some((Rule::BinBreaksAreValid, said)),
                },
                _ => {}
            }
        }
        let refused = refused.or_else(|| bin_labels_refused(method));
        Ok(Binned {
            bins: Bins {
                dtype: bin_dtype(method),
                with_intervals: matches!(
                    method.argument("include_intervals"),
                    Some(Value::Boolean(Some(true)))
                ),
                breakpoint,
            },
            refused,
        })
    }

    /// What Polars makes of the list of breakpoints `breaks` beside a column of the class `class`,
    /// whose dtype in full is `full`.
    fn breakpoints(
        &self,
        breaks: &[Value],
        class: Option<Representative>,
        full: Option<Dtype>,
    ) -> Result<Breakpoints, EngineError> {
        if breaks
            .iter()
            .any(|value| matches!(value, Value::Boolean(None)))
        {
            return Ok(Err("`intervals` holds a null".to_owned()));
        }
        // A column that is not orderable is refused by the tables, whatever the breakpoints are.
        let Some(class) = class.filter(|class| {
            !class.is_nested() && !matches!(class, Representative::Struct | Representative::Null)
        }) else {
            return Ok(Ok(None));
        };
        let Some(series) = Series::of(breaks) else {
            return Ok(Ok(None));
        };
        if is_numeric(class) && matches!(series, Series::Integers(_) | Series::Floats(_)) {
            return Ok(numbers(series, class, full));
        }
        let held = self.cast_to_the_column(&series, class, full.as_ref())?;
        Ok(held.and_then(|keys| rising(keys, full)))
    }

    /// The values of `series` as the dtype of a column of the class `class`, whose dtype in full
    /// is `full`, holds them, as Polars casts them where it does not cast both to a supertype.
    fn cast_to_the_column(
        &self,
        series: &Series<'_>,
        class: Representative,
        full: Option<&Dtype>,
    ) -> Result<Held, EngineError> {
        Ok(match (class, series) {
            (
                Representative::Categorical | Representative::String | Representative::Binary,
                Series::Strings(values),
            ) => Ok(Some(Keys::Strings(
                values.iter().map(|value| (*value).to_owned()).collect(),
            ))),
            (Representative::Enum, Series::Strings(values)) => places(values, full),
            (
                Representative::Categorical | Representative::Enum,
                Series::Integers(_) | Series::Floats(_) | Series::Booleans(_),
            ) => Err("Polars casts no numeric value and no Boolean to categories".to_owned()),
            (Representative::Decimal, Series::Booleans(_)) => {
                Err("Polars casts no Boolean to a `Decimal`".to_owned())
            }
            // The engine gives back no scalar of a `Decimal`, so the walk reads each string as
            // Polars does.
            (Representative::Decimal, Series::Strings(values)) => match full {
                Some(Dtype::Decimal(precision, scale)) => values
                    .iter()
                    .map(|value| {
                        decimal_units(value, *precision, *scale)
                            .ok_or_else(|| format!("`{value:?}` is no value of the `Decimal`"))
                    })
                    .collect::<Result<_, _>>()
                    .map(|units| Some(Keys::Exact(units))),
                _ => Ok(None),
            },
            // The dtypes of one class take the same literals, but for what they keep of them, so
            // the class stands for the column.
            (class, series) => {
                let target = match class {
                    Representative::String | Representative::Binary => Dtype::String,
                    class => class.example_dtype(),
                };
                return self.cast_breakpoints(series, target);
            }
        })
    }

    /// The values of `series` cast to `target`, as the engine casts a literal, `None` where the
    /// engine cannot be asked, and Polars' words where it refuses one.
    fn cast_breakpoints(&self, series: &Series<'_>, target: Dtype) -> Result<Held, EngineError> {
        let (Ok(target), Some(literals)) = (
            DocumentDtype::new(target, self.questions.time_zone_policy()),
            series.literals(),
        ) else {
            return Ok(Ok(None));
        };
        let mut values = Vec::with_capacity(literals.len());
        for literal in &literals {
            match self
                .questions
                .engine
                .cast_literal(self.questions.request, literal, &target)
            {
                Ok(scalar) => values.push(scalar.value().clone()),
                Err(QueryError::Rejected(said)) => return Ok(Err(said.reason().to_owned())),
                Err(QueryError::Engine(error)) => return Err(error),
            }
        }
        Ok(Ok(Keys::of_scalars(&values)))
    }
}

/// What Polars makes of the numbers of `series` beside a column of the numeric class `class`,
/// whose dtype in full is `full`: it casts both to their supertype.
fn numbers(series: Series<'_>, class: Representative, full: Option<Dtype>) -> Breakpoints {
    // A class of numbers stands for its dtype, but for a `Decimal`, whose precision and scale the
    // walk may not know. Beside floats its supertype is a `Float64` whatever they are.
    let column = full.or_else(|| {
        (class != Representative::Decimal || matches!(series, Series::Floats(_)))
            .then(|| class.example_dtype())
    });
    let target = column.and_then(|column| supertype(&column, &series.dtype()));
    let keys = match series {
        Series::Floats(values) => Keys::Floats(values),
        Series::Integers(values) => match target {
            #[allow(clippy::cast_precision_loss)]
            Some(Dtype::Float64) => {
                Keys::Floats(values.into_iter().map(|value| value as f64).collect())
            }
            Some(Dtype::Decimal(precision, scale))
                if values
                    .iter()
                    .any(|value| !holds_integer(precision, scale, *value)) =>
            {
                return Err("an integer is past what the `Decimal` holds".to_owned());
            }
            _ => Keys::Exact(values.into_iter().map(i128::from).collect()),
        },
        Series::Strings(_) | Series::Booleans(_) | Series::Empty => return Ok(target),
    };
    rising(Some(keys), target)
}

/// Whether a `Decimal` of `precision` digits, `scale` of them after the point, holds the integer
/// `value`: Polars makes a null of one it does not hold, and refuses the breakpoints for it.
fn holds_integer(precision: usize, scale: usize, value: i64) -> bool {
    precision
        .checked_sub(scale)
        .and_then(|digits| u32::try_from(digits).ok())
        .and_then(|digits| 10_u128.checked_pow(digits))
        .is_none_or(|bound| u128::from(value.unsigned_abs()) < bound)
}

/// The places of `values` in the categories of the `Enum` `full`, where the walk holds them.
fn places(values: &[&str], full: Option<&Dtype>) -> Held {
    let Some(Dtype::Enum(categories)) = full else {
        return Ok(None);
    };
    let Some(listed) = categories.walked() else {
        return Ok(None);
    };
    values
        .iter()
        .map(|value| {
            listed
                .iter()
                .position(|held| held == value)
                .and_then(|at| i128::try_from(at).ok())
                .ok_or_else(|| format!("`{value:?}` is not a category of the `Enum`"))
        })
        .collect::<Result<_, _>>()
        .map(|places| Some(Keys::Exact(places)))
}

/// `dtype`, where the breakpoints `keys` do not decrease, as far as they are known.
fn rising(keys: Option<Keys>, dtype: Option<Dtype>) -> Breakpoints {
    if keys.is_some_and(|keys| keys.decrease()) {
        Err("the breakpoints decrease".to_owned())
    } else {
        Ok(dtype)
    }
}

/// The value of the `Float16` of the bits `bits`.
fn float16(bits: u16) -> f64 {
    let sign = if bits >> 15 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((bits >> 10) & 0x1F);
    let fraction = f64::from(bits & 0x3FF);
    sign * match exponent {
        0 => fraction * 2f64.powi(-24),
        0x1F if fraction == 0.0 => f64::INFINITY,
        0x1F => f64::NAN,
        _ => (1024.0 + fraction) * 2f64.powi(exponent - 25),
    }
}

/// The value that Polars casts the string `text` to in a `Decimal` of `precision` digits, `scale`
/// of them after the point, as a count of the last of those places, and `None` where it casts it
/// to none. As `str_to_dec128` of `polars-compute` reads it: a sign, digits with one point and an
/// exponent, rounded to the last place with a half to the even digit.
fn decimal_units(text: &str, precision: usize, scale: usize) -> Option<i128> {
    let (number, exponent) = match text.split_once(['e', 'E']) {
        Some((number, exponent)) => (number, exponent.parse::<i32>().ok()?),
        None => (text, 0),
    };
    let (negative, number) = match number.strip_prefix('-') {
        Some(number) => (true, number),
        None => (false, number.strip_prefix('+').unwrap_or(number)),
    };
    let (whole, places) = number.split_once('.').unwrap_or((number, ""));
    let digits: Vec<u8> = whole.bytes().chain(places.bytes()).collect();
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    // How many of the digits stand at or above the last place the column keeps: fewer than none
    // where the number is far below it, and more than there are where zeros follow them.
    let kept =
        i64::try_from(whole.len()).ok()? + i64::from(exponent) + i64::try_from(scale).ok()?;
    let digit = |at: i64| {
        usize::try_from(at)
            .ok()
            .and_then(|at| digits.get(at))
            .map_or(0, |byte| i128::from(byte - b'0'))
    };
    let first = digits.iter().position(|byte| *byte != b'0');
    let Some(first) = first.and_then(|first| i64::try_from(first).ok()) else {
        return Some(0);
    };
    // A number of more digits than the column holds is none of its values.
    let bound = 10_i128.checked_pow(u32::try_from(precision).ok()?)?;
    if kept - first > i64::try_from(precision).ok()? {
        return None;
    }
    let mut units: i128 = 0;
    for at in first..kept {
        units = units.checked_mul(10)?.checked_add(digit(at))?;
    }
    let next = digit(kept);
    let more = (0_i64..)
        .zip(&digits)
        .any(|(at, byte)| at > kept && *byte != b'0');
    if next > 5 || next == 5 && (more || units % 2 == 1) {
        units += 1;
    }
    (units < bound).then_some(if negative { -units } else { units })
}
