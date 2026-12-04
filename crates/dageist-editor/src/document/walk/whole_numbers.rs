//! Comparisons of missing values with whole numbers, which Polars decides from the dtype
//! of the column.

use super::counts::operands;
use super::literals::cast_literal;
use super::nulls::{
    follows_the_start, holds_what_polars_evaluates, is_a_comparison_of_missing_values,
    reads_a_column,
};
use super::{Cur, Operand};
use dageist_catalog::allowed::{Representative, Shape};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Call, Dtype, EngineError, Expression, ScalarValue, Start, Value};

/// The whole-number dtypes a column may have, which a comparison of missing values with a literal
/// is decided for or kept by their own bounds.
const WHOLE_NUMBERS: [Representative; 10] = [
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

/// Whether a dtype of whole numbers holds `number`: it casts to the dtype and keeps its value.
/// `Int128` holds every whole number that fits 128 signed bits, and `UInt128` every one from zero
/// up to that, the ones above it being [`Typed::AboveSigned`], which a text or a float given the
/// dtype of `UInt128` can be.
const fn holds_strictly(dtype: Representative, number: i128) -> bool {
    match dtype {
        Representative::Int8 => number >= i8::MIN as i128 && number <= i8::MAX as i128,
        Representative::Int16 => number >= i16::MIN as i128 && number <= i16::MAX as i128,
        Representative::Int32 => number >= i32::MIN as i128 && number <= i32::MAX as i128,
        Representative::Int64 => number >= i64::MIN as i128 && number <= i64::MAX as i128,
        Representative::UInt8 => number >= 0 && number <= u8::MAX as i128,
        Representative::UInt16 => number >= 0 && number <= u16::MAX as i128,
        Representative::UInt32 => number >= 0 && number <= u32::MAX as i128,
        Representative::UInt64 => number >= 0 && number <= u64::MAX as i128,
        Representative::UInt128 => number >= 0,
        _ => true,
    }
}

/// A literal of a comparison of missing values, as the step engine makes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Typed {
    /// A whole number given no dtype, which adapts to what it meets.
    UntypedWhole(i64),
    /// A float given no dtype: a 64 bit float.
    UntypedFloat(f64),
    /// A 32 or 64 bit float, which is 32 bit where `narrow`.
    Float { value: f64, narrow: bool },
    /// A whole number of a dtype of its own.
    Whole { dtype: Representative, value: i128 },
    /// A whole number of `UInt128` above what `Int128` holds, which no signed dtype holds.
    AboveSigned,
    /// Any other: 16 bit floats, `Boolean`, text, or a value that does not cast to its dtype.
    Other,
}

/// The literal that `call` makes, if it is `lit`. Given a dtype it is what the step engine makes,
/// which is `typed_literal`: the value cast strictly to the dtype, so a float given a dtype of
/// whole numbers is a whole number, and a text given a number's dtype is that number.
fn literal_of(call: &Call, questions: QuestionContext<'_>) -> Result<Option<Typed>, EngineError> {
    if call.entry_id() != "polars.lit" {
        return Ok(None);
    }
    let Some(value) = call.argument("value") else {
        return Ok(None);
    };
    Ok(match call.argument("dtype") {
        None => Some(match value {
            Value::Integer(number) => Typed::UntypedWhole(*number),
            Value::Float(number) => Typed::UntypedFloat(*number),
            _ => Typed::Other,
        }),
        Some(Value::Dtype(dtype)) => {
            let Some(scalar) = cast_literal(value, dtype, questions)? else {
                return Ok(Some(Typed::Other));
            };
            Some(match (scalar.dtype(), scalar.value()) {
                (Dtype::Float64, ScalarValue::Float64(bits)) => Typed::Float {
                    value: f64::from_bits(*bits),
                    narrow: false,
                },
                (Dtype::Float32, ScalarValue::Float32(bits)) => Typed::Float {
                    value: f64::from(f32::from_bits(*bits)),
                    narrow: true,
                },
                (Dtype::UInt128, ScalarValue::Unsigned(value))
                    if i128::try_from(*value).is_err() =>
                {
                    Typed::AboveSigned
                }
                (dtype, value) => match (Representative::of(dtype), whole_value(value)) {
                    (Some(dtype), Some(value)) if is_a_whole_number(dtype) => {
                        Typed::Whole { dtype, value }
                    }
                    _ => Typed::Other,
                },
            })
        }
        Some(_) => Some(Typed::Other),
    })
}

/// The whole number a cast scalar holds, where it fits in a signed 128-bit integer.
pub(super) fn whole_value(value: &ScalarValue) -> Option<i128> {
    match *value {
        ScalarValue::Integer(value) => Some(value),
        ScalarValue::Unsigned(value) => i128::try_from(value).ok(),
        _ => None,
    }
}

/// Whether Polars decides a comparison of missing values of a column of `column`, a dtype of whole
/// numbers, with `literal`, while it coerces the types, for no value of the column is the
/// literal. It follows `coerce_comparison_literal` of Polars 2.2.0:
///
/// - A literal of 32 or 64 bit floats is read as the number it is, where that number casts to the
///   float exactly: below 2^24 for 32 bit floats where the column meets them as 32 bit floats, which
///   the 8 and 16 bit whole numbers do, and below 2^53 otherwise. A number with a fraction, or a
///   whole number the column cannot hold, is decided. A number that casts inexactly is kept.
/// - A literal of 16 bit floats or of `Boolean`, or of any dtype that is not a number, is kept.
/// - A literal of whole numbers is decided where the column cannot hold it. It is never for a
///   column of `UInt128`, which no signed literal meets, and not where it has the dtype of the
///   column.
/// - A literal that is no dtype of its own is the number it is: a whole number of a dtype that
///   adapts to the column, or a float that is a 64 bit float.
///
/// A comparison with `UInt128` of a whole number typed as a float is decided where the number is
/// below zero, as it is not where the number is typed as a whole number.
pub(super) fn decides(column: Representative, literal: Typed) -> bool {
    if !is_a_whole_number(column) {
        return false;
    }
    // The floats that Polars rounds to whole numbers: the value as the float holds it, and the
    // number below which a whole number casts to the float exactly.
    let rounded = |value: f64, exact_below: f64| {
        if value.is_nan() || value.abs() >= exact_below {
            return false;
        }
        let floor = value.floor();
        floor != value || !holds_strictly(column, floor as i128)
    };
    match literal {
        // `UInt128` holds every number a document can write, even one below zero.
        Typed::UntypedWhole(number) => {
            column != Representative::UInt128 && !holds_strictly(column, i128::from(number))
        }
        Typed::UntypedFloat(value) => rounded(value, 2f64.powi(53)),
        Typed::Float { value, narrow } => {
            let meets_as_float32 = matches!(
                column,
                Representative::Int8
                    | Representative::Int16
                    | Representative::UInt8
                    | Representative::UInt16
            );
            rounded(
                value,
                if narrow && meets_as_float32 {
                    2f64.powi(24)
                } else {
                    2f64.powi(53)
                },
            )
        }
        Typed::Whole { dtype, value } => {
            dtype != column && column != Representative::UInt128 && !holds_strictly(column, value)
        }
        // Polars decides it for the unsigned columns of 8 to 64 bits, which the rest of the whole
        // numbers meet in a dtype that holds it or in none.
        Typed::AboveSigned => matches!(
            column,
            Representative::UInt8
                | Representative::UInt16
                | Representative::UInt32
                | Representative::UInt64
        ),
        Typed::Other => false,
    }
}

/// What the walk makes of a comparison of missing values with a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fold {
    /// Polars keeps the comparison, or it holds no number that Polars decides it for.
    Kept,
    /// Polars decides the comparison for a value in each row of a column of whole numbers, none of
    /// which is the number: the number has a fraction, or the dtype of the column cannot hold it.
    Repeats,
    /// A whole number that some dtype cannot hold, or a number with a fraction, where what is
    /// compared is not a value for each row of a dtype that is known: if it is one value, the dtype
    /// of the value decides whether Polars keeps the comparison or leaves a plain constant, which the
    /// walk does not follow, and a limit of the fuzz tests covers it.
    Undecided,
}

/// What Polars makes of the comparison of missing values that is the link `at` of `expression`,
/// where `receiver` is what the chain gives before it and `arguments` are what the link is given.
/// The number is the operand of the link or, where the chain starts from the number, the start, and
/// what is compared with it is the other of the two.
pub(super) fn fold_of_a_missing_comparison(
    expression: &Expression,
    at: usize,
    receiver: &Cur,
    arguments: &[(String, Operand)],
    questions: QuestionContext<'_>,
) -> Result<Fold, EngineError> {
    let link = &expression.links()[at];
    if !is_a_comparison_of_missing_values(link) {
        return Ok(Fold::Kept);
    }
    // What is compared, and the literals it is compared with: the value the chain has come to with
    // the operands of the link, and, where the chain starts from a literal, the operand it is given
    // with the start.
    let mut compared: Vec<(Option<Representative>, Shape, Vec<Typed>)> = Vec::new();
    if let Cur::Value { dtype, shape, .. } = receiver {
        let literals = operands(link)
            .into_iter()
            .filter(|operand| operand.links().is_empty())
            .filter_map(|operand| match operand.start() {
                Start::Call(call) => literal_of(call, questions).transpose(),
                Start::Input(_) | Start::Hole => None,
            })
            .collect::<Result<Vec<_>, _>>()?;
        compared.push((*dtype, *shape, literals));
    }
    if at == 0
        && let Start::Call(start) = expression.start()
        && let Some(literal) = literal_of(start, questions)?
        && let Some((_, other)) = arguments.iter().find(|(name, _)| name == "other")
    {
        compared.push((other.dtype, other.shape, vec![literal]));
    }
    // A literal that some dtype of whole numbers is decided for.
    let is_decided_for_some_dtype =
        |literal: Typed| WHOLE_NUMBERS.iter().any(|dtype| decides(*dtype, literal));
    let mut fold = Fold::Kept;
    for (dtype, shape, literals) in compared {
        for literal in literals {
            match (dtype, shape) {
                (Some(dtype), Shape::Many) => {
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
    // A literal that leads a chain which calls that leave it as it was follow: what is compared
    // with it is not the first operand, and the dtype of it is not asked.
    if fold == Fold::Kept
        && at > 0
        && matches!(expression.start(), Start::Call(start)
            if literal_of(start, questions)?.is_some_and(is_decided_for_some_dtype))
        && follows_the_start(expression, at)
    {
        fold = Fold::Undecided;
    }
    Ok(fold)
}

/// Whether the value a chain has is a whole number of a dtype other than `Int32`, the dtype that
/// numbers typed in without one fall back to.
pub(super) fn reads_another_whole_number(cur: &Cur) -> bool {
    matches!(
        cur,
        Cur::Value { dtype: Some(dtype), .. }
            if is_a_whole_number(*dtype) && *dtype != Representative::Int32
    )
}

/// Whether a dtype holds whole numbers only.
const fn is_a_whole_number(dtype: Representative) -> bool {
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

/// Whether an expression is a whole number below zero and no more.
pub(super) fn is_a_negative_whole_number(expression: &Expression) -> bool {
    expression.links().is_empty()
        && matches!(expression.start(), Start::Call(start)
            if start.entry_id() == "polars.lit"
                && matches!(start.argument("value"), Some(Value::Integer(number)) if *number < 0))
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
/// that is one value, as it does an aggregate, so a replacement there is never met.
pub(super) fn holds_a_replacement_of_columns(expression: &Expression) -> bool {
    holds_what_polars_evaluates(expression, &|call| {
        is_a_replacement(call)
            && ["old", "new"].iter().any(|name| {
                matches!(call.argument(name), Some(Value::Expression(value)) if reads_a_column(value))
            })
    })
}
