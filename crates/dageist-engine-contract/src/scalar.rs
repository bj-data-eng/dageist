//! Authored literals and the resolved scalar values exchanged with the engine.

use std::fmt;

use super::types::Dtype;

/// A finite authored float, with its original IEEE 754 bits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FiniteFloat(u64);

impl FiniteFloat {
    /// Preserves the bits of a finite float.
    ///
    /// # Errors
    ///
    /// When the value is an infinity or a NaN.
    pub const fn new(value: f64) -> Result<Self, NonFiniteFloat> {
        if value.is_finite() {
            Ok(Self(value.to_bits()))
        } else {
            Err(NonFiniteFloat)
        }
    }

    /// The authored value, including the sign of zero.
    #[must_use]
    pub const fn get(self) -> f64 {
        f64::from_bits(self.0)
    }

    /// The exact IEEE 754 binary64 bits.
    #[must_use]
    pub const fn to_bits(self) -> u64 {
        self.0
    }
}

impl fmt::Debug for FiniteFloat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.get(), formatter)
    }
}

/// An infinity or a NaN supplied as an authored float.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonFiniteFloat;

impl fmt::Display for NonFiniteFloat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an authored float must be finite")
    }
}

impl std::error::Error for NonFiniteFloat {}

/// An authored literal before a dtype is resolved. Floats compare by their bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiteralValue {
    /// An integer as written in a document.
    Integer(i64),
    /// A float as written in a document.
    Float(FiniteFloat),
    /// The contents of a string.
    String(String),
    /// A Boolean.
    Boolean(bool),
    /// A null without an attached dtype.
    Null,
}

impl LiteralValue {
    /// Makes a float literal from a finite value.
    ///
    /// # Errors
    ///
    /// When the value is an infinity or a NaN.
    pub fn float(value: f64) -> Result<Self, NonFiniteFloat> {
        FiniteFloat::new(value).map(Self::Float)
    }

    /// The literal in the editor's canonical notation. Strings are shown without quotes.
    #[must_use]
    pub fn shown(&self) -> String {
        match self {
            Self::Integer(value) => value.to_string(),
            Self::Float(value) => crate::format_float(value.get()),
            Self::String(string) => string.clone(),
            Self::Boolean(true) => "True".to_owned(),
            Self::Boolean(false) => "False".to_owned(),
            Self::Null => "None".to_owned(),
        }
    }
}

/// The payload of a resolved scalar. The constructor checks it against the scalar's dtype.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScalarValue {
    /// A null, whose dtype belongs to the scalar.
    Null,
    /// A signed integer. The scalar's dtype determines its width.
    Integer(i128),
    /// An unsigned integer. The scalar's dtype determines its width.
    Unsigned(u128),
    /// The exact IEEE 754 binary16 bits.
    Float16(u16),
    /// The exact IEEE 754 binary32 bits.
    Float32(u32),
    /// The exact IEEE 754 binary64 bits.
    Float64(u64),
    /// The contents of a string.
    String(String),
    /// A Boolean.
    Boolean(bool),
    /// Days since the Unix epoch.
    Date(i32),
    /// Nanoseconds since midnight, from zero to one nanosecond before the next day.
    Time(i64),
    /// Ticks since the Unix epoch. The dtype carries the time unit and, if there is one, the time
    /// zone.
    Datetime(i64),
    /// Signed elapsed ticks. The dtype carries the unit.
    Duration(i64),
    /// Ordered elements, each of the inner dtype of the scalar's list dtype.
    List(Vec<Scalar>),
}

/// A resolved dtype and its checked value. Floating-point equality compares bits, including
/// the sign of zero and NaN payloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scalar {
    dtype: Dtype,
    value: ScalarValue,
}

/// Why a resolved value cannot be represented as a scalar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScalarError {
    /// The dtype, or the inner dtype of a list, belongs to the backend.
    UnsupportedDtype(Dtype),
    /// The payload is of another variant than the dtype requires.
    MismatchedValue(Dtype),
    /// An integer exceeds its dtype's width, or a time lies outside one day.
    OutOfRange(Dtype),
    /// An element has a different dtype from the one the list requires.
    ListInnerDtype {
        /// The zero-based element index.
        index: usize,
        /// The declared inner dtype.
        expected: Dtype,
        /// The dtype carried by the element.
        found: Dtype,
    },
}

impl fmt::Display for ScalarError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedDtype(dtype) => {
                write!(formatter, "{dtype:?} is outside scalar exchange")
            }
            Self::MismatchedValue(dtype) => {
                write!(formatter, "the scalar value does not match {dtype:?}")
            }
            Self::OutOfRange(dtype) => write!(formatter, "the value is out of range for {dtype:?}"),
            Self::ListInnerDtype {
                index,
                expected,
                found,
            } => write!(
                formatter,
                "list element {index} has dtype {found:?}, expected {expected:?}"
            ),
        }
    }
}

impl std::error::Error for ScalarError {}

const NANOS_PER_DAY: i64 = 86_400_000_000_000;

impl Scalar {
    /// Couples the resolved value with its dtype. A null can carry any dtype in scalar exchange,
    /// including a list dtype whose elements are themselves lists.
    ///
    /// # Errors
    ///
    /// For a dtype outside scalar exchange, a mismatched payload, an integer or time out of
    /// range, or a list element of another dtype.
    pub fn new(dtype: Dtype, value: ScalarValue) -> Result<Self, ScalarError> {
        check_value(&dtype, &value)?;
        Ok(Self { dtype, value })
    }

    /// The dtype, including for a null.
    #[must_use]
    pub const fn dtype(&self) -> &Dtype {
        &self.dtype
    }

    /// The checked payload.
    #[must_use]
    pub const fn value(&self) -> &ScalarValue {
        &self.value
    }

    /// Whether the scalar itself is null.
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self.value, ScalarValue::Null)
    }

    /// Takes the checked dtype and payload.
    #[must_use]
    pub fn into_parts(self) -> (Dtype, ScalarValue) {
        (self.dtype, self.value)
    }
}

fn check_value(dtype: &Dtype, value: &ScalarValue) -> Result<(), ScalarError> {
    let mut leaf = dtype;
    while let Dtype::List(inner) = leaf {
        leaf = inner;
    }
    if matches!(
        leaf,
        Dtype::Binary
            | Dtype::Categorical(_)
            | Dtype::Enum(_)
            | Dtype::Decimal(..)
            | Dtype::Array(..)
            | Dtype::Struct(_)
            | Dtype::Unclassified { .. }
    ) {
        return Err(ScalarError::UnsupportedDtype(dtype.clone()));
    }

    let fits = match (dtype, value) {
        (_, ScalarValue::Null)
        | (Dtype::Boolean, ScalarValue::Boolean(_))
        | (Dtype::String, ScalarValue::String(_))
        | (Dtype::Int128, ScalarValue::Integer(_))
        | (Dtype::UInt128, ScalarValue::Unsigned(_))
        | (Dtype::Float16, ScalarValue::Float16(_))
        | (Dtype::Float32, ScalarValue::Float32(_))
        | (Dtype::Float64, ScalarValue::Float64(_))
        | (Dtype::Date, ScalarValue::Date(_))
        | (Dtype::Datetime(..), ScalarValue::Datetime(_))
        | (Dtype::Duration(_), ScalarValue::Duration(_)) => true,
        (Dtype::Int8, ScalarValue::Integer(value)) => i8::try_from(*value).is_ok(),
        (Dtype::Int16, ScalarValue::Integer(value)) => i16::try_from(*value).is_ok(),
        (Dtype::Int32, ScalarValue::Integer(value)) => i32::try_from(*value).is_ok(),
        (Dtype::Int64, ScalarValue::Integer(value)) => i64::try_from(*value).is_ok(),
        (Dtype::UInt8, ScalarValue::Unsigned(value)) => u8::try_from(*value).is_ok(),
        (Dtype::UInt16, ScalarValue::Unsigned(value)) => u16::try_from(*value).is_ok(),
        (Dtype::UInt32, ScalarValue::Unsigned(value)) => u32::try_from(*value).is_ok(),
        (Dtype::UInt64, ScalarValue::Unsigned(value)) => u64::try_from(*value).is_ok(),
        (Dtype::Time, ScalarValue::Time(value)) => (0..NANOS_PER_DAY).contains(value),
        (Dtype::List(expected), ScalarValue::List(elements)) => {
            for (index, element) in elements.iter().enumerate() {
                if element.dtype() != expected.as_ref() {
                    return Err(ScalarError::ListInnerDtype {
                        index,
                        expected: expected.as_ref().clone(),
                        found: element.dtype().clone(),
                    });
                }
            }
            true
        }
        _ => return Err(ScalarError::MismatchedValue(dtype.clone())),
    };
    if fits {
        Ok(())
    } else {
        Err(ScalarError::OutOfRange(dtype.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TimeUnit;

    #[test]
    fn authored_floats_are_finite_and_keep_their_canonical_spelling() {
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(LiteralValue::float(invalid), Err(NonFiniteFloat));
        }
        let negative_zero = LiteralValue::float(-0.0).unwrap();
        let LiteralValue::Float(value) = negative_zero else {
            panic!("a float literal");
        };
        assert_eq!(value.to_bits(), 1_u64 << 63);
        assert_eq!(negative_zero.shown(), "-0.0");
        assert_ne!(negative_zero, LiteralValue::float(0.0).unwrap());
        assert_eq!(LiteralValue::Integer(1).shown(), "1");
        assert_eq!(LiteralValue::float(1.0).unwrap().shown(), "1.0");
        assert_eq!(LiteralValue::float(1e-7).unwrap().shown(), "1e-07");
        assert_eq!(LiteralValue::String("1.0".to_owned()).shown(), "1.0");
        assert_eq!(LiteralValue::Boolean(false).shown(), "False");
        assert_eq!(LiteralValue::Null.shown(), "None");
    }

    #[test]
    fn integer_payloads_check_sign_and_every_width() {
        for (dtype, minimum, maximum) in [
            (Dtype::Int8, -128, 127),
            (Dtype::Int16, -32_768, 32_767),
            (Dtype::Int32, -2_147_483_648, 2_147_483_647),
            (
                Dtype::Int64,
                -9_223_372_036_854_775_808,
                9_223_372_036_854_775_807,
            ),
        ] {
            for value in [minimum, maximum] {
                assert!(Scalar::new(dtype.clone(), ScalarValue::Integer(value)).is_ok());
            }
            for value in [minimum - 1, maximum + 1] {
                assert_eq!(
                    Scalar::new(dtype.clone(), ScalarValue::Integer(value)),
                    Err(ScalarError::OutOfRange(dtype.clone()))
                );
            }
        }
        for (dtype, maximum) in [
            (Dtype::UInt8, 255),
            (Dtype::UInt16, 65_535),
            (Dtype::UInt32, 4_294_967_295),
            (Dtype::UInt64, 18_446_744_073_709_551_615),
        ] {
            assert!(Scalar::new(dtype.clone(), ScalarValue::Unsigned(maximum)).is_ok());
            assert_eq!(
                Scalar::new(dtype.clone(), ScalarValue::Unsigned(maximum + 1)),
                Err(ScalarError::OutOfRange(dtype.clone()))
            );
            assert_eq!(
                Scalar::new(dtype.clone(), ScalarValue::Integer(0)),
                Err(ScalarError::MismatchedValue(dtype))
            );
        }
        let signed = Scalar::new(Dtype::Int128, ScalarValue::Integer(i128::MIN)).unwrap();
        let unsigned = Scalar::new(Dtype::UInt128, ScalarValue::Unsigned(u128::MAX)).unwrap();
        assert_eq!(
            signed.into_parts(),
            (Dtype::Int128, ScalarValue::Integer(i128::MIN))
        );
        assert_eq!(
            unsigned.into_parts(),
            (Dtype::UInt128, ScalarValue::Unsigned(u128::MAX))
        );
    }

    #[test]
    fn resolved_floats_keep_zero_sign_and_distinct_nan_payloads_at_each_width() {
        for (dtype, positive, negative, nan, other_nan) in [
            (
                Dtype::Float16,
                ScalarValue::Float16(0),
                ScalarValue::Float16(0x8000),
                ScalarValue::Float16(0x7e01),
                ScalarValue::Float16(0x7e02),
            ),
            (
                Dtype::Float32,
                ScalarValue::Float32(0),
                ScalarValue::Float32(0x8000_0000),
                ScalarValue::Float32(0x7fc0_0001),
                ScalarValue::Float32(0x7fc0_0002),
            ),
            (
                Dtype::Float64,
                ScalarValue::Float64(0),
                ScalarValue::Float64(0x8000_0000_0000_0000),
                ScalarValue::Float64(0x7ff8_0000_0000_0001),
                ScalarValue::Float64(0x7ff8_0000_0000_0002),
            ),
        ] {
            let resolved = |value| Scalar::new(dtype.clone(), value).unwrap();
            assert_ne!(resolved(positive), resolved(negative));
            let resolved_nan = resolved(nan.clone());
            assert_eq!(resolved_nan.value(), &nan);
            assert_eq!(resolved_nan, resolved(nan));
            assert_ne!(resolved_nan, resolved(other_nan));
        }
        assert_eq!(
            Scalar::new(Dtype::Float16, ScalarValue::Float32(0)),
            Err(ScalarError::MismatchedValue(Dtype::Float16))
        );
    }

    #[test]
    fn temporal_values_preserve_ticks_unit_and_zone() {
        let just_before_midnight = 86_399_999_999_999;
        let time = Scalar::new(Dtype::Time, ScalarValue::Time(just_before_midnight)).unwrap();
        assert_eq!(time.value(), &ScalarValue::Time(just_before_midnight));
        assert!(Scalar::new(Dtype::Time, ScalarValue::Time(0)).is_ok());
        for outside_day in [-1, 86_400_000_000_000] {
            assert_eq!(
                Scalar::new(Dtype::Time, ScalarValue::Time(outside_day)),
                Err(ScalarError::OutOfRange(Dtype::Time))
            );
        }

        let micros = TimeUnit::Microseconds;
        let millis = TimeUnit::Milliseconds;
        let utc = Dtype::Datetime(micros, Some("UTC".to_owned()));
        let zoned = Scalar::new(utc.clone(), ScalarValue::Datetime(i64::MIN)).unwrap();
        let other_unit = Scalar::new(
            Dtype::Datetime(millis, Some("UTC".to_owned())),
            ScalarValue::Datetime(i64::MIN),
        )
        .unwrap();
        let unzoned = Scalar::new(
            Dtype::Datetime(micros, None),
            ScalarValue::Datetime(i64::MIN),
        )
        .unwrap();
        assert_ne!(zoned, other_unit);
        assert_ne!(zoned, unzoned);
        assert_eq!(zoned.into_parts(), (utc, ScalarValue::Datetime(i64::MIN)));
        let duration =
            Scalar::new(Dtype::Duration(millis), ScalarValue::Duration(i64::MAX)).unwrap();
        assert_eq!(duration.value(), &ScalarValue::Duration(i64::MAX));
        let date = Scalar::new(Dtype::Date, ScalarValue::Date(i32::MIN)).unwrap();
        assert_eq!(date.value(), &ScalarValue::Date(i32::MIN));
    }

    #[test]
    fn lists_require_the_declared_inner_dtype_including_for_nulls() {
        let booleans = Dtype::List(Box::new(Dtype::Boolean));
        let missing_element = Scalar::new(Dtype::Boolean, ScalarValue::Null).unwrap();
        let boolean = Scalar::new(Dtype::Boolean, ScalarValue::Boolean(true)).unwrap();
        let missing_list = Scalar::new(booleans.clone(), ScalarValue::Null).unwrap();
        let list = Scalar::new(
            booleans.clone(),
            ScalarValue::List(vec![boolean, missing_element]),
        )
        .unwrap();
        let list_of_lists = Dtype::List(Box::new(booleans.clone()));
        let nested = Scalar::new(
            list_of_lists.clone(),
            ScalarValue::List(vec![list.clone(), missing_list.clone()]),
        )
        .unwrap();

        assert_eq!(nested.dtype(), &list_of_lists);
        assert!(missing_list.is_null());
        assert!(!list.is_null());
        assert_ne!(list, missing_list);
        let empty = Scalar::new(booleans.clone(), ScalarValue::List(Vec::new())).unwrap();
        assert_ne!(empty, missing_list);
        let null_of_dtype_null = Scalar::new(Dtype::Null, ScalarValue::Null).unwrap();
        assert_eq!(
            Scalar::new(booleans, ScalarValue::List(vec![null_of_dtype_null])),
            Err(ScalarError::ListInnerDtype {
                index: 0,
                expected: Dtype::Boolean,
                found: Dtype::Null,
            })
        );
    }

    #[test]
    fn scalar_exchange_rejects_backend_only_dtypes_even_for_nulls_and_empty_lists() {
        for dtype in [
            Dtype::Decimal(10, 2),
            Dtype::Array(Box::new(Dtype::Int64), 2),
            Dtype::Struct(Vec::new()),
            Dtype::Binary,
            Dtype::Unclassified {
                name: "Object".to_owned(),
                display: "object".to_owned(),
            },
        ] {
            assert_eq!(
                Scalar::new(dtype.clone(), ScalarValue::Null),
                Err(ScalarError::UnsupportedDtype(dtype.clone()))
            );
            let list = Dtype::List(Box::new(dtype));
            assert_eq!(
                Scalar::new(list.clone(), ScalarValue::List(Vec::new())),
                Err(ScalarError::UnsupportedDtype(list))
            );
        }
    }

    #[test]
    fn nulls_with_dtype_keep_their_dtype() {
        let datetime = Dtype::Datetime(TimeUnit::Nanoseconds, Some("UTC".to_owned()));
        let null_datetime = Scalar::new(datetime.clone(), ScalarValue::Null).unwrap();
        let null_time = Scalar::new(Dtype::Time, ScalarValue::Null).unwrap();
        assert!(null_datetime.is_null());
        assert!(null_time.is_null());
        assert_eq!(null_datetime.dtype(), &datetime);
        assert_ne!(null_datetime, null_time);
    }
}
