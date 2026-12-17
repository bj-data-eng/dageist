//! Which columns Python's `LazyFrame.fill_null` fills, written once for the walk and the builder.
//!
//! Python picks them by the Python type of `value` (`lazyframe/frame.py`): a numeric or Boolean
//! literal without an explicit dtype fills the columns of the dtypes its type lists and the columns
//! of the dtype Null; any other `value`, a literal given a dtype among them, is an expression, and
//! with every strategy it fills every column.

use dageist_engine_contract::{Call, Expression, Root, Value};

use crate::allowed::Representative;

/// What a numeric or Boolean literal without an explicit dtype is in Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scalar {
    /// An integer, Python's `int`.
    Integer,
    /// A float, Python's `float`.
    Float,
    /// `True` or `False`, Python's `bool`, which Python tells from an `int` first.
    Boolean,
}

/// The Python scalar the `value` of a `fill_null` call is, where it is a bare numeric or Boolean
/// literal, as Python writes it. A literal given a dtype is an expression to Python, whatever its
/// value is, and so is every other expression: they are no scalar.
#[must_use]
pub fn scalar_of(call: &Call) -> Option<Scalar> {
    let Value::Expression(expression) = call.argument("value")? else {
        return None;
    };
    scalar_without_dtype(expression)
}

/// The Python scalar `expression` is where it is `polars.lit` of a numeric or Boolean value alone,
/// without an explicit dtype and with no method after it, which the text form of a document writes
/// bare.
#[must_use]
pub fn scalar_without_dtype(expression: &Expression) -> Option<Scalar> {
    let Root::Call(literal) = expression.root() else {
        return None;
    };
    if !expression.methods().is_empty()
        || literal.entry_id() != "polars.lit"
        || literal.arguments().len() != 1
    {
        return None;
    }
    match literal.argument("value")? {
        Value::Integer(_) => Some(Scalar::Integer),
        Value::Float(_) => Some(Scalar::Float),
        Value::Boolean(Some(_)) => Some(Scalar::Boolean),
        _ => None,
    }
}

/// Whether Python's `fill_null` fills a column of the class `class` where `value` is the Python
/// `scalar` and `matches_supertype` is `supertype`, or fills every column where `scalar` is `None`:
/// the dtypes it lists and the dtype Null.
#[must_use]
pub const fn fills(class: Representative, scalar: Option<Scalar>, supertype: bool) -> bool {
    use Representative as R;
    let Some(scalar) = scalar else {
        return true;
    };
    if matches!(class, R::Null) {
        return true;
    }
    match scalar {
        Scalar::Boolean => matches!(class, R::Boolean),
        _ if supertype => matches!(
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
                | R::Float32
                | R::Float64
                | R::Decimal
        ),
        Scalar::Integer => matches!(class, R::Int64),
        Scalar::Float => matches!(class, R::Float64),
    }
}

/// The classes of the tables that `fills` picks for the Python `scalar`.
#[must_use]
pub fn filled_classes(scalar: Scalar, supertype: bool) -> Vec<Representative> {
    Representative::MEASURED
        .into_iter()
        .filter(|class| fills(*class, Some(scalar), supertype))
        .collect()
}

impl Scalar {
    /// The name of the Python type, as Python's refusals word it.
    #[must_use]
    pub const fn python_type(self) -> &'static str {
        match self {
            Self::Integer => "int",
            Self::Float => "float",
            Self::Boolean => "bool",
        }
    }
}
