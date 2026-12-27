//! A numeric literal without an explicit dtype, and the dtype Polars gives it beside another
//! operand.
//!
//! Such a literal is a dyn literal. Alone it is an `Int32`, an `Int64` where it is
//! too large for one, or a `Float64`, but beside a column it adapts to the dtype
//! of the column where it fits it, so `u8 - 1` is a `UInt8`. The tables are measured
//! with columns of a dtype, so they say what a call gives only for an operand of a dtype,
//! and this module says which dtype that is for such a literal.

use crate::{Entry, Parameter, Role};

use super::dtype::Representative;

/// A numeric literal without an explicit dtype.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiteralWithoutDtype(Numeric);

/// What a numeric literal without an explicit dtype is, apart from its dtype.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Numeric {
    /// An integer, by its value.
    Integer(i64),
    /// A float.
    Float,
}

impl LiteralWithoutDtype {
    /// An integer literal without an explicit dtype.
    #[must_use]
    pub const fn integer(value: i64) -> Self {
        Self(Numeric::Integer(value))
    }

    /// A float literal without an explicit dtype.
    #[must_use]
    pub const fn float() -> Self {
        Self(Numeric::Float)
    }

    /// Whether it is an integer.
    pub const fn is_integer(self) -> bool {
        matches!(self.0, Numeric::Integer(_))
    }

    /// Whether it is a negative integer.
    pub const fn is_negative(self) -> bool {
        matches!(self.0, Numeric::Integer(value) if value < 0)
    }

    /// The dtype Polars gives the literal where nothing beside it has one: an `Int32`, an `Int64`
    /// for an integer that an `Int32` cannot hold, and a `Float64` for a float.
    pub fn alone(self) -> Representative {
        match self.0 {
            Numeric::Integer(value) if i32::try_from(value).is_ok() => Representative::Int32,
            Numeric::Integer(_) => Representative::Int64,
            Numeric::Float => Representative::Float64,
        }
    }

    /// The literal without an explicit dtype that Polars gives as the supertype of two: a float
    /// where one of them is a float, and otherwise an integer that needs the smallest dtype that
    /// holds both. A negative integer `-n - 1` fits the same signed dtypes as `n`, so it stands for
    /// a positive one beside a negative one.
    #[must_use]
    pub fn joined(self, other: Self) -> Self {
        match (self.0, other.0) {
            (Numeric::Integer(first), Numeric::Integer(second)) => {
                Self(Numeric::Integer(match (first < 0, second < 0) {
                    (false, false) => first.max(second),
                    (true, true) => first.min(second),
                    (true, false) => first.min(-second - 1),
                    (false, true) => second.min(-first - 1),
                }))
            }
            _ => Self(Numeric::Float),
        }
    }

    /// Whether the literal fits `class`, as Polars adapts a literal without an explicit
    /// dtype to a column of it: an integer to an integer dtype it fits, and to a float,
    /// and a float to a float.
    pub fn fits(self, class: Representative) -> bool {
        match self.0 {
            Numeric::Integer(value) => integer_fits(value, class),
            Numeric::Float => is_float(class),
        }
    }

    /// The dtype the literal has beside an operand of the class `other`, when the
    /// tables can say it: the class itself where the literal fits it, and for a
    /// float beside integers the `Float64` it is alone, which Polars gives such a
    /// pair. Polars widens the column for an integer that does not fit it, to a
    /// dtype that depends on the value, and beside a non-numeric operand the
    /// literal takes no numeric dtype of it, so there the dtype is not known.
    pub fn beside(self, other: Representative) -> Option<Representative> {
        if self.fits(other) {
            return Some(other);
        }
        match self.0 {
            Numeric::Float if is_integer(other) => Some(Representative::Float64),
            _ => None,
        }
    }

    /// The dtype the literal has as a bound of a value of the class `other`, which is cast to it:
    /// the class itself where the literal fits it, and for a float beside integers, which Polars
    /// truncates to an integer, that class too. An integer the class cannot hold is refused at
    /// execution, where an operand's would widen the dtype, so the tables cannot say what it
    /// gives, and neither can they beside a non-numeric value.
    pub fn as_bound_of(self, other: Representative) -> Option<Representative> {
        let truncates = matches!(self.0, Numeric::Float) && is_integer(other);
        (self.fits(other) || truncates).then_some(other)
    }
}

/// Whether the integer `value` fits the class, as Polars adapts a literal
/// without an explicit dtype to a column of it.
fn integer_fits(value: i64, class: Representative) -> bool {
    match class {
        Representative::Int8 => i8::try_from(value).is_ok(),
        Representative::Int16 => i16::try_from(value).is_ok(),
        Representative::Int32 => i32::try_from(value).is_ok(),
        Representative::Int64 | Representative::Int128 => true,
        Representative::UInt8 => u8::try_from(value).is_ok(),
        Representative::UInt16 => u16::try_from(value).is_ok(),
        Representative::UInt32 => u32::try_from(value).is_ok(),
        Representative::UInt64 | Representative::UInt128 => value >= 0,
        Representative::Float16 => value.unsigned_abs() <= 65_504,
        Representative::Float32 | Representative::Float64 => true,
        _ => false,
    }
}

/// Whether the class is a float dtype.
const fn is_float(class: Representative) -> bool {
    matches!(
        class,
        Representative::Float16 | Representative::Float32 | Representative::Float64
    )
}

/// Whether the class is an integer dtype.
const fn is_integer(class: Representative) -> bool {
    matches!(
        class,
        Representative::Int8
            | Representative::Int16
            | Representative::Int32
            | Representative::Int64
            | Representative::Int128
            | Representative::UInt8
            | Representative::UInt16
            | Representative::UInt32
            | Representative::UInt64
            | Representative::UInt128
    )
}

/// Whether a numeric literal without an explicit dtype could be a column of this class: an
/// integer or float dtype, or a `Decimal`, which it adapts to.
pub const fn is_numeric(class: Representative) -> bool {
    is_integer(class) || is_float(class) || matches!(class, Representative::Decimal)
}

/// The role of the parameter `name` of `entry` beside the receiver, as the catalogue declares
/// it.
fn role(entry: &Entry, name: &str) -> Option<Role> {
    entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .map(Parameter::role)
}

/// Whether a numeric literal without an explicit dtype that is the parameter `name` of `entry`
/// adapts only to the dtype of a numeric expression that the method follows: beside another
/// dtype Polars refuses it as ambiguous, which the tables, measured with numeric columns of a
/// dtype, do not say.
pub fn adapts_to_numeric_only(entry: &Entry, name: &str) -> bool {
    entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .is_some_and(Parameter::adapts_to_numeric_only)
}

/// Whether Polars broadcasts a scalar receiver to the many values of the parameter
/// `name` of `entry`, so that the call gives as many: a fact about the method, whatever the role
/// of the parameter says of how a numeric literal without an explicit dtype adapts.
pub fn broadcasts(entry: &Entry, name: &str) -> bool {
    entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .is_some_and(Parameter::broadcasts)
}

/// Whether the parameter `name` of `entry` is a count or an index, which is an
/// integer whatever it adapts to: `shift`'s rows.
pub fn is_count(entry: &Entry, name: &str) -> bool {
    role(entry, name).is_some_and(Role::is_a_count)
}

/// Whether a numeric literal without an explicit dtype that is the parameter `name` of `entry`
/// keeps the dtype it has alone, whatever the method follows: `quantile` and `fraction` keep it,
/// and so does the `item` of `list.contains` and `arr.contains`, the `by` of `repeat_by`, which
/// Polars casts to a `UInt32`, truncating a float toward zero, and the `bins` of `hist`, which it
/// casts to a `Float64`.
pub fn keeps_its_dtype(entry: &Entry, name: &str) -> bool {
    matches!(role(entry, name), Some(Role::Share | Role::Member))
        || matches!(
            (entry.id().as_str(), name),
            ("Expr.repeat_by", "by") | ("Expr.hist", "bins")
        )
}

/// Whether the integer literal without an explicit dtype `number`, given as the parameter `name`
/// of `entry`, is a count that Polars refuses: a length is cast to an unsigned integer, so a
/// negative value is refused at schema resolution, which the tables, measured with the sample's
/// columns, do not say.
pub fn is_refused_as_a_count(entry: &Entry, name: &str, number: LiteralWithoutDtype) -> bool {
    role(entry, name) == Some(Role::Length) && number.is_negative()
}

/// Whether Polars adapts a numeric literal without an explicit dtype that is the parameter
/// `name` of the method `entry` to what the method follows, as it does the operand
/// of arithmetic and of a comparison, the value `shift` fills with, an exponent, what a value
/// is divided by and a bound. A method also takes expressions that are not operands of what
/// it follows: a key to group or order by, or the duration to
/// offset a date by.
pub fn operand_adapts(entry: &Entry, name: &str) -> bool {
    matches!(
        role(entry, name),
        Some(
            Role::Operand
                | Role::Filler
                | Role::Exponent
                | Role::Divisor
                | Role::RoundedDivisor
                | Role::Base
                | Role::Bound
                | Role::Element
        )
    )
}

/// Whether the numeric literal without an explicit dtype that is the parameter `name` of `entry`
/// leaves what the method gives unresolved: an integer raised to a float is the unresolved float
/// the literal is. A select resolves it to a `Float64` where it ends, a sort key or a join's
/// key does not, and an operand beside it adapts it as it does the literal, so `f32 / (i8 ** 1.5)`
/// is a `Float32`: what it gives is not a dtype the tables can say. The same holds for a
/// logarithm of an integer, a `Boolean` or a `Decimal` to such a base.
pub fn is_left_unresolved(
    entry: &Entry,
    name: &str,
    number: LiteralWithoutDtype,
    receiver: Representative,
) -> bool {
    match role(entry, name) {
        Some(Role::Exponent) => !number.is_integer() && is_integer(receiver),
        Some(Role::Base) => !number.is_integer() && !is_float(receiver),
        _ => false,
    }
}

/// The dtype of the numeric literal without an explicit dtype that is the parameter `name` of
/// the method `entry`, beside a receiver of the dtype `receiver`, where the tables can say it:
/// that of the receiver where it fits it, a Boolean for a float that a Boolean is floor divided
/// by, which Polars adapts it to and so refuses the call, the receiver for a bound that it is
/// cast to, and otherwise `None`.
pub fn adapted_dtype(
    entry: &Entry,
    name: &str,
    number: LiteralWithoutDtype,
    receiver: Representative,
) -> Option<Representative> {
    if role(entry, name) == Some(Role::RoundedDivisor)
        && !number.is_integer()
        && receiver == Representative::Boolean
    {
        return Some(Representative::Boolean);
    }
    if role(entry, name) == Some(Role::Bound) {
        return number.as_bound_of(receiver);
    }
    // The element counted in a `List` or an `Array` is a literal beside the inner dtype.
    if role(entry, name) == Some(Role::Element) {
        return receiver
            .element()
            .and_then(|element| number.beside(element.class()));
    }
    number.beside(receiver)
}

/// What a numeric literal without an explicit dtype that the method `entry` follows becomes
/// beside the operand `name` it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receiver {
    /// It adapts to the dtype of the operand where it fits it, as the other side of
    /// arithmetic and of a comparison does.
    Adapts,
    /// It keeps the dtype it has alone: the base of a power, and a float that is
    /// divided.
    Keeps,
}

/// How the numeric literal without an explicit dtype that the method `entry` follows adapts beside
/// the operand `name`, where the operand says. `None` where Polars does not adapt it as an operand,
/// or keep its dtype as one, that is, where the tables cannot say what it becomes: the value
/// `shift` fills with, the rows it counts, or an expression that is no operand.
pub fn receiver_beside(entry: &Entry, name: &str, number: LiteralWithoutDtype) -> Option<Receiver> {
    match role(entry, name)? {
        Role::Operand | Role::RoundedDivisor => Some(Receiver::Adapts),
        Role::Exponent | Role::Base | Role::Bound => Some(Receiver::Keeps),
        Role::Divisor if number.is_integer() => Some(Receiver::Adapts),
        Role::Divisor => Some(Receiver::Keeps),
        Role::Plain
        | Role::Filler
        | Role::Count
        | Role::Length
        | Role::Share
        | Role::Element
        | Role::Member
        | Role::Peer => None,
    }
}

/// Whether the parameter `name` of `entry` must be given.
pub fn is_required(entry: &Entry, name: &str) -> bool {
    entry
        .parameters()
        .iter()
        .any(|parameter| parameter.name() == name && parameter.is_needed())
}

#[cfg(test)]
mod tests {
    use super::{LiteralWithoutDtype, Representative};

    /// The integer dtypes a value of a literal adapts to, of those of up to 32 bits.
    fn held_by(literal: LiteralWithoutDtype) -> Vec<Representative> {
        [
            Representative::Int8,
            Representative::Int16,
            Representative::Int32,
            Representative::UInt8,
            Representative::UInt16,
            Representative::UInt32,
        ]
        .into_iter()
        .filter(|class| literal.fits(*class))
        .collect()
    }

    #[test]
    fn two_integers_join_into_one_that_the_dtypes_that_hold_both_hold() {
        let edges = [
            0_i64,
            1,
            127,
            128,
            255,
            256,
            32_767,
            32_768,
            65_535,
            65_536,
            i64::from(i32::MAX),
            i64::from(i32::MAX) + 1,
            i64::from(u32::MAX),
            i64::from(u32::MAX) + 1,
            i64::MAX,
        ];
        let integers: Vec<i64> = edges
            .iter()
            .flat_map(|value| [*value, -*value, -*value - 1])
            .collect();
        for &first in &integers {
            for &second in &integers {
                let [one, other] = [first, second].map(LiteralWithoutDtype::integer);
                let both: Vec<Representative> = held_by(one)
                    .into_iter()
                    .filter(|class| other.fits(*class))
                    .collect();
                assert_eq!(held_by(one.joined(other)), both, "{first} and {second}");
            }
        }
    }

    #[test]
    fn a_float_joins_any_literal_into_a_float() {
        let (float, integer) = (
            LiteralWithoutDtype::float(),
            LiteralWithoutDtype::integer(1),
        );
        for joined in [
            float.joined(integer),
            integer.joined(float),
            float.joined(float),
        ] {
            assert_eq!(joined, float);
            assert_eq!(joined.alone(), Representative::Float64);
        }
    }

    #[test]
    fn an_integer_alone_is_an_int32_or_an_int64() {
        for (value, class) in [
            (i64::from(i32::MIN), Representative::Int32),
            (i64::from(i32::MAX), Representative::Int32),
            (i64::from(i32::MAX) + 1, Representative::Int64),
            (i64::MIN, Representative::Int64),
        ] {
            assert_eq!(LiteralWithoutDtype::integer(value).alone(), class);
        }
    }
}
