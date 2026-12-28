//! The bins of `bin_intervals`, `bin_quantiles` and `bin_ranks`: what the column that is binned
//! takes of the breakpoints, and the dtypes of what the calls give.
//!
//! Polars casts a list of breakpoints to the dtype of the column, or casts both to their supertype
//! where both are numeric, and then refuses a null and a breakpoint that is smaller than the one
//! before it. It does so at schema resolution, whatever the rows. The tables were measured with no
//! breakpoint and no label, so they say nothing of either.

use std::cmp::Ordering;

use dageist_catalog::allowed::{Representative, is_numeric};
use dageist_catalog::binning::{
    BinSpec, bin_arguments_refused, bin_dtype, bin_labels_refused, bin_spec,
};
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{Call, DocumentDtype, Dtype, EngineError, Rule, ScalarValue, Value};

use super::Walker;
use crate::allowed::Bins;

/// What the walk says of a binning method: what it gives, and why it is refused where it is.
pub(super) struct Binned {
    pub(super) bins: Bins,
    pub(super) refused: Option<(Rule, String)>,
}

/// A breakpoint as Polars orders it once it is cast. Every breakpoint of one list is of one
/// variant.
#[derive(Debug, Clone, PartialEq)]
enum Key {
    Integer(i128),
    Unsigned(u128),
    Float(f64),
    String(String),
    Boolean(bool),
}

impl Key {
    /// The order Polars gives two breakpoints, with a NaN after every float.
    fn order(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Integer(one), Self::Integer(two)) => one.cmp(two),
            (Self::Unsigned(one), Self::Unsigned(two)) => one.cmp(two),
            (Self::Float(one), Self::Float(two)) => one
                .partial_cmp(two)
                .unwrap_or_else(|| one.is_nan().cmp(&two.is_nan())),
            (Self::String(one), Self::String(two)) => one.cmp(two),
            (Self::Boolean(one), Self::Boolean(two)) => one.cmp(two),
            _ => Ordering::Equal,
        }
    }

    fn of_literal(value: &Value) -> Option<Self> {
        Some(match value {
            Value::Integer(value) => Self::Integer(i128::from(*value)),
            Value::Float(value) => Self::Float(*value),
            Value::String(value) => Self::String(value.clone()),
            Value::Boolean(Some(value)) => Self::Boolean(*value),
            _ => return None,
        })
    }

    fn of_scalar(value: &ScalarValue) -> Option<Self> {
        Some(match value {
            ScalarValue::Integer(value) => Self::Integer(*value),
            ScalarValue::Unsigned(value) => Self::Unsigned(*value),
            ScalarValue::Float32(bits) => Self::Float(f64::from(f32::from_bits(*bits))),
            ScalarValue::Float64(bits) => Self::Float(f64::from_bits(*bits)),
            ScalarValue::String(value) => Self::String(value.clone()),
            ScalarValue::Boolean(value) => Self::Boolean(*value),
            ScalarValue::Date(value) => Self::Integer(i128::from(*value)),
            ScalarValue::Time(value)
            | ScalarValue::Datetime(value)
            | ScalarValue::Duration(value) => Self::Integer(i128::from(*value)),
            ScalarValue::Null | ScalarValue::Float16(_) | ScalarValue::List(_) => return None,
        })
    }
}

/// Why a list of breakpoints is refused, or the dtype of the breakpoints that the call gives back
/// where the walk knows it.
type Breakpoints = Result<Option<Dtype>, String>;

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
        // Python makes a `Series` of one dtype of the list, which the arguments are refused for
        // otherwise.
        let Some(first) = breaks.first() else {
            return Ok(Ok(full));
        };
        let numbers = matches!(first, Value::Integer(_) | Value::Float(_));
        let strings = matches!(first, Value::String(_));
        if is_numeric(class) && numbers {
            let keys = breaks.iter().filter_map(Key::of_literal).collect();
            return Ok(rising(Some(keys), supertype(class, first, full)));
        }
        let keys = match class {
            Representative::String | Representative::Binary | Representative::Categorical
                if strings =>
            {
                Some(breaks.iter().filter_map(Key::of_literal).collect())
            }
            Representative::Enum if strings => match &full {
                Some(Dtype::Enum(categories)) => match categories.walked() {
                    Some(listed) => {
                        let mut keys = Vec::with_capacity(breaks.len());
                        for value in breaks {
                            let Value::String(string) = value else {
                                continue;
                            };
                            let Some(at) = listed.iter().position(|held| held == string) else {
                                return Ok(Err(format!(
                                    "`{string:?}` is not a category of the `Enum`"
                                )));
                            };
                            keys.push(Key::Integer(at as i128));
                        }
                        Some(keys)
                    }
                    None => None,
                },
                _ => None,
            },
            Representative::Categorical | Representative::Enum => {
                return Ok(Err(
                    "Polars casts no numeric value and no Boolean to categories".to_owned(),
                ));
            }
            Representative::Decimal if matches!(first, Value::Boolean(_)) => {
                return Ok(Err("Polars casts no Boolean to a `Decimal`".to_owned()));
            }
            class => {
                // The dtypes of one class take the same literals, but for what they keep of
                // them, so the class stands for the column. The engine gives back no scalar of a
                // `Decimal`, so a string beside one is read as a `Float64`, which orders it.
                let target = match class {
                    Representative::String | Representative::Binary => Dtype::String,
                    Representative::Float16 | Representative::Float32 | Representative::Decimal => {
                        Dtype::Float64
                    }
                    class => class.example_dtype(),
                };
                match self.cast_breakpoints(breaks, target)? {
                    Ok(keys) => keys,
                    Err(said) => return Ok(Err(said)),
                }
            }
        };
        Ok(rising(keys, full))
    }

    /// The values of `breaks` cast to `target`, as the engine casts a literal, `None` where the
    /// engine cannot be asked, and Polars' words where it refuses one.
    fn cast_breakpoints(
        &self,
        breaks: &[Value],
        target: Dtype,
    ) -> Result<Result<Option<Vec<Key>>, String>, EngineError> {
        let Ok(target) = DocumentDtype::new(target, self.questions.time_zone_policy()) else {
            return Ok(Ok(None));
        };
        let mut keys = Vec::with_capacity(breaks.len());
        for value in breaks {
            let Some(literal) = value.literal_value() else {
                return Ok(Ok(None));
            };
            match self
                .questions
                .engine
                .cast_literal(self.questions.request, &literal, &target)
            {
                Ok(scalar) => {
                    let Some(key) = Key::of_scalar(scalar.value()) else {
                        return Ok(Ok(None));
                    };
                    keys.push(key);
                }
                Err(QueryError::Rejected(said)) => return Ok(Err(said.reason().to_owned())),
                Err(QueryError::Engine(error)) => return Err(error),
            }
        }
        Ok(Ok(Some(keys)))
    }
}

/// `dtype`, where the breakpoints `keys` do not decrease, as far as they are known.
fn rising(keys: Option<Vec<Key>>, dtype: Option<Dtype>) -> Breakpoints {
    let decreases = keys.is_some_and(|keys| {
        keys.windows(2)
            .any(|pair| pair[1].order(&pair[0]) == Ordering::Less)
    });
    if decreases {
        Err("the breakpoints decrease".to_owned())
    } else {
        Ok(dtype)
    }
}

/// The supertype of a column of the numeric class `class`, whose dtype in full is `full`, and the
/// `Series` of which `first` is a numeric value: a `Float64` or an `Int64`.
fn supertype(class: Representative, first: &Value, full: Option<Dtype>) -> Option<Dtype> {
    if matches!(first, Value::Float(_)) {
        return Some(Dtype::Float64);
    }
    Some(match class {
        Representative::Int8
        | Representative::Int16
        | Representative::Int32
        | Representative::Int64
        | Representative::UInt8
        | Representative::UInt16
        | Representative::UInt32 => Dtype::Int64,
        Representative::Int128 | Representative::UInt64 | Representative::UInt128 => Dtype::Int128,
        Representative::Decimal => match full? {
            Dtype::Decimal(_, scale) => Dtype::Decimal(MAX_DECIMAL_PRECISION, scale),
            _ => return None,
        },
        _ => Dtype::Float64,
    })
}

/// The precision of the supertype of a `Decimal` and an integer.
const MAX_DECIMAL_PRECISION: usize = 38;
