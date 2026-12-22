//! Comparisons of missing values with integers, which Polars decides from the dtype
//! of the column.

use super::counts::operands;
use super::literals::cast_literal;
use super::nulls::{
    follows_the_root, holds_what_polars_evaluates, is_a_comparison_of_missing_values,
    reads_a_column,
};
use super::{Cur, Operand};
use dageist_catalog::allowed::{Representative, ResultLength};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Call, Dtype, EngineError, Expression, Root, ScalarValue, Value};

/// The integer dtypes a column may have, which a comparison of missing values with a literal
/// is decided for or kept by their own bounds.
const INTEGERS: [Representative; 10] = [
    Representative::Int8,
    Representative::Int16,
    Representative::Int32,
    Representative::Int64,
    Representative::Int128,
    Representative::UInt8,
    Representative::UInt16,
    Representative::UInt32,
    Representative::UInt64,
    Representative::UInt128,
];

/// Whether a dtype of integers holds `integer`: it casts to the dtype and keeps its value.
/// `Int128` holds every integer that fits 128 signed bits, and `UInt128` every one from zero
/// up to that, the ones above it being [`ComparedLiteral::AboveSigned`], which a string or a float
/// given the dtype of `UInt128` can be.
const fn holds_strictly(dtype: Representative, integer: i128) -> bool {
    match dtype {
        Representative::Int8 => integer >= i8::MIN as i128 && integer <= i8::MAX as i128,
        Representative::Int16 => integer >= i16::MIN as i128 && integer <= i16::MAX as i128,
        Representative::Int32 => integer >= i32::MIN as i128 && integer <= i32::MAX as i128,
        Representative::Int64 => integer >= i64::MIN as i128 && integer <= i64::MAX as i128,
        Representative::UInt8 => integer >= 0 && integer <= u8::MAX as i128,
        Representative::UInt16 => integer >= 0 && integer <= u16::MAX as i128,
        Representative::UInt32 => integer >= 0 && integer <= u32::MAX as i128,
        Representative::UInt64 => integer >= 0 && integer <= u64::MAX as i128,
        Representative::UInt128 => integer >= 0,
        _ => true,
    }
}

/// A literal of a comparison of missing values, as the step engine makes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ComparedLiteral {
    /// An integer literal without an explicit dtype, which takes the dtype of the expression beside
    /// it.
    IntegerWithoutDtype(i64),
    /// A float given no dtype: a 64 bit float.
    FloatWithoutDtype(f64),
    /// A 32 or 64 bit float, which is 32 bit where `narrow`.
    Float { value: f64, narrow: bool },
    /// An integer of a dtype of its own.
    Integer { dtype: Representative, value: i128 },
    /// An integer of `UInt128` above what `Int128` holds, which no signed dtype holds.
    AboveSigned,
    /// Any other: 16 bit floats, `Boolean`, a string, or a value that does not cast to its dtype.
    Other,
}

/// The literal that `call` makes, if it is `lit`. Given a dtype it is what the step engine makes,
/// which is `cast_literal`: the value cast strictly to the dtype, so a float given a dtype of
/// integers is an integer, and a string given a numeric dtype is the numeric value it casts to.
fn literal_of(
    call: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<ComparedLiteral>, EngineError> {
    if call.entry_id() != "polars.lit" {
        return Ok(None);
    }
    let Some(value) = call.argument("value") else {
        return Ok(None);
    };
    Ok(match call.argument("dtype") {
        None => Some(match value {
            Value::Integer(integer) => ComparedLiteral::IntegerWithoutDtype(*integer),
            Value::Float(float) => ComparedLiteral::FloatWithoutDtype(*float),
            _ => ComparedLiteral::Other,
        }),
        Some(Value::Dtype(dtype)) => {
            let Some(scalar) = cast_literal(value, dtype, questions)? else {
                return Ok(Some(ComparedLiteral::Other));
            };
            Some(match (scalar.dtype(), scalar.value()) {
                (Dtype::Float64, ScalarValue::Float64(bits)) => ComparedLiteral::Float {
                    value: f64::from_bits(*bits),
                    narrow: false,
                },
                (Dtype::Float32, ScalarValue::Float32(bits)) => ComparedLiteral::Float {
                    value: f64::from(f32::from_bits(*bits)),
                    narrow: true,
                },
                (Dtype::UInt128, ScalarValue::Unsigned(value))
                    if i128::try_from(*value).is_err() =>
                {
                    ComparedLiteral::AboveSigned
                }
                (dtype, value) => match (Representative::of(dtype), integer_value(value)) {
                    (Some(dtype), Some(value)) if is_an_integer(dtype) => {
                        ComparedLiteral::Integer { dtype, value }
                    }
                    _ => ComparedLiteral::Other,
                },
            })
        }
        Some(_) => Some(ComparedLiteral::Other),
    })
}

/// The integer a cast scalar holds, where it fits in a signed 128-bit integer.
pub(super) fn integer_value(value: &ScalarValue) -> Option<i128> {
    match *value {
        ScalarValue::Integer(value) => Some(value),
        ScalarValue::Unsigned(value) => i128::try_from(value).ok(),
        _ => None,
    }
}

/// Whether Polars decides a comparison of missing values of a column of `column`, an integer dtype,
/// with `literal`, while it coerces the types, for no value of the column is the literal. It
/// follows `coerce_comparison_literal` of Polars 2.2.0:
///
/// - A literal of 32 or 64 bit floats is read as the value it is, where that value casts to the
///   float exactly: below 2^24 for 32 bit floats where the supertype of the column and the literal
///   is a 32 bit float, as it is for the 8 and 16 bit integers, and below 2^53 otherwise. A float
///   with a non-zero fractional part, or an integer the column cannot hold, is decided. A value
///   that casts inexactly is kept.
/// - A literal of 16 bit floats or of `Boolean`, or of any non-numeric dtype, is kept.
/// - A literal of integers is decided where the column cannot hold it. It is never for a column of
///   `UInt128`, which has no supertype with a signed literal, and not where it has the dtype of the
///   column.
/// - A literal without an explicit dtype is the numeric value it is: an integer of a dtype that
///   adapts to the column, or a float that is a 64 bit float.
///
/// A comparison with `UInt128` of an integer given as a float literal is decided where it is
/// negative, as it is not where it is given as an integer literal.
pub(super) fn decides(column: Representative, literal: ComparedLiteral) -> bool {
    if !is_an_integer(column) {
        return false;
    }
    // The floats that Polars rounds to integers: the value as the float holds it, and the
    // bound below which an integer casts to the float exactly.
    let rounded = |value: f64, exact_below: f64| {
        if value.is_nan() || value.abs() >= exact_below {
            return false;
        }
        let floor = value.floor();
        floor != value || !holds_strictly(column, floor as i128)
    };
    match literal {
        // `UInt128` holds every integer a document can write, even a negative one.
        ComparedLiteral::IntegerWithoutDtype(integer) => {
            column != Representative::UInt128 && !holds_strictly(column, i128::from(integer))
        }
        ComparedLiteral::FloatWithoutDtype(value) => rounded(value, 2f64.powi(53)),
        ComparedLiteral::Float { value, narrow } => {
            let coerces_as_float32 = matches!(
                column,
                Representative::Int8
                    | Representative::Int16
                    | Representative::UInt8
                    | Representative::UInt16
            );
            rounded(
                value,
                if narrow && coerces_as_float32 {
                    2f64.powi(24)
                } else {
                    2f64.powi(53)
                },
            )
        }
        ComparedLiteral::Integer { dtype, value } => {
            dtype != column && column != Representative::UInt128 && !holds_strictly(column, value)
        }
        // Polars decides it for the unsigned columns of 8 to 64 bits; with the rest of the integer
        // dtypes it has a supertype that holds it or none.
        ComparedLiteral::AboveSigned => matches!(
            column,
            Representative::UInt8
                | Representative::UInt16
                | Representative::UInt32
                | Representative::UInt64
        ),
        ComparedLiteral::Other => false,
    }
}

/// What the walk makes of a comparison of missing values with a numeric literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fold {
    /// Polars keeps the comparison, or it holds no numeric literal that Polars decides it for.
    Kept,
    /// Polars decides the comparison for a value in each row of a column of integers, none of which
    /// is the literal: the literal has a non-zero fractional part, or the dtype of the column
    /// cannot hold it.
    Repeats,
    /// An integer that some dtype cannot hold, or a float with a non-zero fractional part, where
    /// what is compared is not a value for each row of a dtype that is known: if it is a scalar,
    /// the dtype of the value decides whether Polars keeps the comparison or leaves a plain
    /// constant, which the walk does not follow, and a limit of the fuzz tests covers it.
    Undecided,
}

/// What Polars makes of the comparison of missing values that is the method `at` of `expression`,
/// where `receiver` is what the expression gives before it and `arguments` are what the method is
/// given. The numeric literal is the operand of the method or the root of the expression, and what
/// is compared with it is the other of the two.
pub(super) fn fold_of_a_missing_comparison(
    expression: &Expression,
    at: usize,
    receiver: &Cur,
    arguments: &[(String, Operand)],
    questions: QuestionContext<'_>,
) -> Result<Fold, EngineError> {
    let method = &expression.methods()[at];
    if !is_a_comparison_of_missing_values(method) {
        return Ok(Fold::Kept);
    }
    // What is compared, and the literals it is compared with: the value the expression has come to
    // with the operands of the method, and, where the root of the expression is a literal, the
    // operand that literal is compared with.
    let mut compared: Vec<(Option<Representative>, ResultLength, Vec<ComparedLiteral>)> =
        Vec::new();
    if let Cur::Value {
        dtype,
        result_length,
        ..
    } = receiver
    {
        let literals = operands(method)
            .into_iter()
            .filter(|operand| operand.methods().is_empty())
            .filter_map(|operand| match operand.root() {
                Root::Call(call) => literal_of(call, questions).transpose(),
                Root::Input(_) | Root::Hole => None,
            })
            .collect::<Result<Vec<_>, _>>()?;
        compared.push((*dtype, *result_length, literals));
    }
    if at == 0
        && let Root::Call(root) = expression.root()
        && let Some(literal) = literal_of(root, questions)?
        && let Some((_, other)) = arguments.iter().find(|(name, _)| name == "other")
    {
        compared.push((other.dtype, other.result_length, vec![literal]));
    }
    // A literal that some dtype of integers is decided for.
    let is_decided_for_some_dtype =
        |literal: ComparedLiteral| INTEGERS.iter().any(|dtype| decides(*dtype, literal));
    let mut fold = Fold::Kept;
    for (dtype, result_length, literals) in compared {
        for literal in literals {
            match (dtype, result_length) {
                (Some(dtype), ResultLength::FrameLength) => {
                    if decides(dtype, literal) {
                        return Ok(Fold::Repeats);
                    }
                }
                _ => {
                    if is_decided_for_some_dtype(literal) {
                        fold = Fold::Undecided;
                    }
                }
            }
        }
    }
    // A literal that leads an expression which calls that leave it as it was follow: what is
    // compared with it is not the first operand, and the dtype of it is not asked.
    if fold == Fold::Kept
        && at > 0
        && matches!(expression.root(), Root::Call(root)
            if literal_of(root, questions)?.is_some_and(is_decided_for_some_dtype))
        && follows_the_root(expression, at)
    {
        fold = Fold::Undecided;
    }
    Ok(fold)
}

/// Whether the value an expression has is an integer of a dtype other than `Int32`, the dtype that
/// numeric literals without one fall back to.
pub(super) fn reads_another_integer(cur: &Cur) -> bool {
    matches!(
        cur,
        Cur::Value { dtype: Some(dtype), .. }
            if is_an_integer(*dtype) && *dtype != Representative::Int32
    )
}

/// Whether a dtype holds integers only.
const fn is_an_integer(dtype: Representative) -> bool {
    matches!(
        dtype,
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

/// Whether an expression is a negative integer and no more.
pub(super) fn is_a_negative_integer(expression: &Expression) -> bool {
    expression.methods().is_empty()
        && matches!(expression.root(), Root::Call(root)
            if root.entry_id() == "polars.lit"
                && matches!(root.argument("value"), Some(Value::Integer(integer)) if *integer < 0))
}

/// Whether `call` is a replacement of values.
pub(super) fn is_a_replacement(call: &Call) -> bool {
    matches!(call.entry_id(), "Expr.replace" | "Expr.replace_strict")
}

/// Whether an expression holds, at any depth, a replacement given what it replaces, or what
/// replaces it, that reads a column, and that Polars evaluates. Polars calls a replacement
/// elementwise only where they are literals, which is how one is written, and refuses a join's
/// key that is given a column. Its default may be a column, which it takes a value of for each
/// row. A comparison with a null that Polars folds drops what it follows and is given where
/// that is a scalar, as it does an aggregate, so a replacement there is never met.
pub(super) fn holds_a_replacement_of_columns(expression: &Expression) -> bool {
    holds_what_polars_evaluates(expression, &|call| {
        is_a_replacement(call)
            && ["old", "new"].iter().any(|name| {
                matches!(call.argument(name), Some(Value::Expression(value)) if reads_a_column(value))
            })
    })
}
