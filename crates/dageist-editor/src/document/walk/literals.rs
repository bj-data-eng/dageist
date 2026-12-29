//! Literals and the numeric literals without an explicit dtype, which take the dtype of the
//! expression beside them.

use super::{Cur, Operand, WalkedCall};
use crate::allowed;
use crate::allowed::{After, Chosen, Ending, InsertionPoint, Literal, Unknown, Verdict};
use dageist_catalog::allowed::{
    Context, ListElement, LiteralWithoutDtype, Outer, Receiver, Representative, ResultDtype,
    ResultLength, is_numeric, list_literal_dtype, operand_adapts, receiver_beside,
};
use dageist_catalog::{Applies, EXPR_ROLLING, Entry, Kind, Role};
use dageist_engine_contract::polars::{QueryError, QuestionContext};
use dageist_engine_contract::{Call, DocumentDtype, Dtype, EngineError, Scalar, Value};

/// Whether the literal is a numeric string without an explicit dtype, which Polars reads as the
/// numeric value it holds where a part of a `Datetime` is given one.
pub(super) fn is_a_numeric_string(call: &Call) -> bool {
    call.argument("dtype").is_none()
        && matches!(call.argument("value"), Some(Value::String(string))
            if string.trim().parse::<f64>().is_ok_and(f64::is_finite))
}

/// Whether `call` is a cast literal of an integer or float dtype, as the step engine makes it: the
/// value cast strictly to the dtype, so a float or a numeric string given an integer dtype is
/// the integer it casts to, which Polars folds as it does a numeric literal.
pub(super) fn is_an_integer_or_float_cast_literal(
    call: &Call,
    questions: QuestionContext<'_>,
) -> Result<bool, EngineError> {
    let (Some(value), Some(Value::Dtype(dtype))) = (call.argument("value"), call.argument("dtype"))
    else {
        return Ok(false);
    };
    Ok(matches!(
        dtype.as_dtype(),
        Dtype::Int8
            | Dtype::Int16
            | Dtype::Int32
            | Dtype::Int64
            | Dtype::Int128
            | Dtype::UInt8
            | Dtype::UInt16
            | Dtype::UInt32
            | Dtype::UInt64
            | Dtype::UInt128
            | Dtype::Float16
            | Dtype::Float32
            | Dtype::Float64
    ) && cast_literal(value, dtype, questions)?.is_some_and(|scalar| !scalar.is_null()))
}

/// Casts an authored literal with the execution builder and retains its neutral value.
pub(super) fn cast_literal(
    value: &Value,
    dtype: &DocumentDtype,
    questions: QuestionContext<'_>,
) -> Result<Option<Scalar>, EngineError> {
    let Some(value) = value.literal_value() else {
        return Ok(None);
    };
    match questions
        .engine
        .cast_literal(questions.request, &value, dtype)
    {
        Ok(scalar) => Ok(Some(scalar)),
        Err(QueryError::Rejected(_)) => Ok(None),
        Err(QueryError::Engine(error)) => Err(error),
    }
}

/// Whether the expression has a value that a part widened after `entry`: the method broadcast a
/// scalar receiver to the many values a part gives, where the part is not broadcast so in a
/// window, or the value was widened before and is still many.
pub(super) fn widens(
    entry: &Entry,
    arguments: &[(String, Operand)],
    receiver: Option<ResultLength>,
    next: &Cur,
    before: bool,
) -> bool {
    let widens_here = receiver == Some(ResultLength::Scalar)
        && arguments.iter().any(|(name, operand)| {
            operand.result_length == ResultLength::FrameLength
                && entry.parameters().iter().any(|parameter| {
                    parameter.name() == name && !parameter.broadcasts_in_a_window()
                })
        });
    let many = matches!(
        next,
        Cur::Value {
            result_length: ResultLength::FrameLength,
            ..
        }
    );
    // `Expr.rolling` gives a value for each row of its own.
    widens_here || (before && many && entry.id().as_str() != EXPR_ROLLING)
}

/// The dtype of a list literal, `polars.lit` of a list, or the rule that refuses it with Python's
/// words, where `call` is one: the dtype it is given, or the one its elements type it with.
pub(super) fn list_literal_of(
    call: &Call,
) -> Option<Result<Dtype, (dageist_engine_contract::Rule, String)>> {
    if call.entry_id() != "polars.lit" {
        return None;
    }
    let Some(Value::List(items)) = call.argument("value") else {
        return None;
    };
    let elements: Vec<ListElement> = items
        .iter()
        .map(|item| match item {
            Value::Integer(_) => Some(ListElement::Integer),
            Value::Float(_) => Some(ListElement::Float),
            Value::String(_) => Some(ListElement::String),
            Value::Boolean(Some(_)) => Some(ListElement::Boolean),
            Value::Boolean(None) => Some(ListElement::Null),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let given = match call.argument("dtype") {
        Some(Value::Dtype(dtype)) => Some(dtype.as_dtype()),
        _ => None,
    };
    Some(list_literal_dtype(&elements, given))
}

/// The class a literal has, when its dtype is known without another operand:
/// one it was given, or a string, a Boolean, or a null, which have one.
pub(super) fn literal_class(
    call: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<Representative>, EngineError> {
    if let Some(list) = list_literal_of(call) {
        return Ok(list.ok().as_ref().and_then(Representative::of));
    }
    if let Some(Value::Dtype(dtype)) = call.argument("dtype") {
        return Ok(Representative::of(dtype.as_dtype()));
    }
    Ok(match call.argument("value") {
        Some(Value::String(_)) => Some(Representative::String),
        Some(Value::Boolean(Some(_))) => Some(Representative::Boolean),
        Some(Value::Boolean(None)) => Some(Representative::Null),
        // A numeric literal without an explicit dtype has the one Polars gives it by itself.
        Some(Value::Integer(integer)) => Literal::Integer(*integer).class(questions)?,
        Some(Value::Float(float)) => Literal::Float(*float).class(questions)?,
        _ => None,
    })
}

/// What `call` is when it is a numeric literal without an explicit dtype.
pub(super) fn literal_without_dtype(call: &Call) -> Option<LiteralWithoutDtype> {
    if call.entry_id() != "polars.lit" || call.argument("dtype").is_some() {
        return None;
    }
    match call.argument("value") {
        Some(Value::Integer(integer)) => Some(LiteralWithoutDtype::integer(*integer)),
        Some(Value::Float(_)) => Some(LiteralWithoutDtype::float()),
        _ => None,
    }
}

/// The numeric literals without an explicit dtype that `entry` is given beside the value it
/// follows, by the names of their parameters, where each argument that adapts to that value is one.
/// `None` where one of them has a dtype, or where none adapts.
pub(super) fn literals_beside(
    entry: &Entry,
    arguments: &[(String, Operand)],
) -> Option<Vec<(String, LiteralWithoutDtype)>> {
    let beside: Vec<(String, LiteralWithoutDtype)> = arguments
        .iter()
        .filter(|(name, _)| operand_adapts(entry, name))
        .map(|(name, operand)| Some((name.clone(), operand.adapts_as?)))
        .collect::<Option<_>>()?;
    (!beside.is_empty()).then_some(beside)
}

/// Whether Polars takes `operand` beside the value `entry` follows for its count of values: it is
/// one value that Polars reads as a scalar, not one that a method such as `head` took of a scalar,
/// or the parameter needs none.
fn is_taken_for_its_count(entry: &Entry, operand: &Operand) -> bool {
    let needs_a_scalar = matches!(
        entry.id().as_str(),
        "Expr.shift" | "Expr.extend_constant" | "Expr.index_of"
    );
    !needs_a_scalar || operand.result_length == ResultLength::Scalar && !operand.taken.scalar
}

/// Whether a numeric literal without an explicit dtype has none beside a value of the class
/// `class` as the parameter `name` of `entry`, or before it, where `entry` casts the two to a
/// supertype: beside a `Date`, a `Datetime`, a `Duration` or a `Time` that it puts in one column
/// with it or compares it with, for which Polars finds none.
fn has_no_supertype_with(entry: &Entry, name: &str, class: Representative) -> bool {
    matches!(
        (entry.id().as_str(), name),
        ("Expr.fill_null", "value")
            | ("Expr.append" | "Expr.is_close", "other")
            | ("Expr.shift", "fill_value")
            | ("Expr.search_sorted", "element")
    ) && matches!(
        class,
        Representative::Date
            | Representative::Time
            | Representative::Datetime
            | Representative::DatetimeZoned
            | Representative::Duration
    )
}

/// Whether `operand`, which a call gives of a numeric literal without an explicit dtype, adapts as
/// the parameter `name` of `entry` to a value of the class `receiver`, as the literal does. As a
/// key or a count, beside a value that is not numeric, and where Polars takes a scalar and is given
/// something else, it has the dtype that the call gives. Beside a temporal value with which it has
/// no supertype it has none.
pub(super) fn adapts_after_a_call(
    entry: &Entry,
    name: &str,
    operand: &Operand,
    receiver: Option<Representative>,
) -> bool {
    is_taken_for_its_count(entry, operand)
        && (receiver.is_some_and(|class| has_no_supertype_with(entry, name, class))
            || operand_adapts(entry, name) && receiver.is_none_or(is_numeric))
}

/// Whether `literal`, filled by `fill_nan` with a value of the class `class`, may give a dtype of
/// another class than a value of the dtype that it has alone does: each literal beside a `Float16`
/// or a `Float32`, an integer also beside an unsigned integer, and an integer that an `Int32` holds
/// also beside an `Int8` or an `Int16`. Some integers keep their own dtype there, as a negative one
/// beside a `UInt16` does, and the walk does not tell those either.
fn takes_the_dtype_of_a_fill(literal: LiteralWithoutDtype, class: Representative) -> bool {
    match class {
        Representative::Float16 | Representative::Float32 => true,
        Representative::Int8 | Representative::Int16 => literal.alone() == Representative::Int32,
        Representative::UInt8
        | Representative::UInt16
        | Representative::UInt32
        | Representative::UInt64
        | Representative::UInt128 => literal.is_integer(),
        _ => false,
    }
}

/// Whether `literal`, which a call gives, adapts as the value `entry` follows to the `arguments`,
/// as the literal at the root of an expression does. The arguments that adapt to that value are all
/// such literals. Otherwise each is a numeric value that the literal adapts to or keeps its dtype
/// beside, or that `entry` puts in one column with it, or a temporal value with which it has no
/// supertype. A fill of NaN is one only where the literal may take its dtype, and a value that
/// Polars takes as a scalar only where it is one. Beside anything else it has the dtype that the
/// call gives.
pub(super) fn is_followed_as_a_literal(
    entry: &Entry,
    literal: LiteralWithoutDtype,
    arguments: &[(String, Operand)],
) -> bool {
    let joins = matches!(
        entry.id().as_str(),
        "Expr.fill_null" | "Expr.append" | "Expr.shift" | "Expr.index_of"
    );
    let fills_nan = entry.id().as_str() == "Expr.fill_nan";
    let has_none = |name: &str, operand: &Operand| {
        (operand.dtype).is_some_and(|class| has_no_supertype_with(entry, name, class))
    };
    let mut beside = arguments
        .iter()
        .filter(|(name, operand)| operand_adapts(entry, name) || has_none(name, operand))
        .peekable();
    beside.peek().is_some()
        && (literals_beside(entry, arguments).is_some()
            || beside.all(|(name, operand)| {
                operand.adapts_as.is_none()
                    && is_taken_for_its_count(entry, operand)
                    && operand.dtype.is_some_and(|class| {
                        has_none(name, operand)
                            || is_numeric(class)
                                && (joins
                                    || fills_nan && takes_the_dtype_of_a_fill(literal, class)
                                    || receiver_beside(entry, name, literal).is_some())
                    })
            }))
}

/// Whether `entry` finds no supertype of the value it follows and the value it is given, so that
/// two numeric literals without an explicit dtype each keep the dtype they have alone: a column is
/// extended by a constant cast to its dtype, and an element is looked up in a column.
pub(super) fn keeps_both_dtypes(entry: &Entry) -> bool {
    matches!(
        entry.id().as_str(),
        "Expr.extend_constant" | "Expr.index_of"
    )
}

/// Whether `literal`, which `entry` follows, keeps the dtype it has alone beside the literals
/// `beside`, as the base of a power and a value that is clipped do.
fn keeps_its_own(
    entry: &Entry,
    literal: LiteralWithoutDtype,
    beside: &[(String, LiteralWithoutDtype)],
) -> bool {
    keeps_both_dtypes(entry)
        || (beside.iter())
            .any(|(name, _)| receiver_beside(entry, name, literal) == Some(Receiver::Keeps))
}

/// The literal that `literal` is beside the literals `beside` that `entry` is given: the supertype
/// of them all, or itself where it keeps the dtype it has alone.
fn joined_with(
    entry: &Entry,
    literal: LiteralWithoutDtype,
    beside: &[(String, LiteralWithoutDtype)],
) -> LiteralWithoutDtype {
    if keeps_its_own(entry, literal, beside) {
        literal
    } else {
        joined(literal, beside)
    }
}

/// The supertype of `literal` and the literals `beside`.
fn joined(
    literal: LiteralWithoutDtype,
    beside: &[(String, LiteralWithoutDtype)],
) -> LiteralWithoutDtype {
    beside
        .iter()
        .fold(literal, |joined, (_, other)| joined.joined(*other))
}

/// The dtype that `literal` has as the value `entry` follows, where what the call is given beside
/// it are the literals `beside`.
pub(super) fn dtype_beside_literals(
    entry: &Entry,
    literal: LiteralWithoutDtype,
    beside: &[(String, LiteralWithoutDtype)],
) -> Representative {
    joined_with(entry, literal, beside).alone()
}

/// Whether `entry` settles the numeric literals without an explicit dtype that it is given: a
/// division, a fill of nulls, an append and the logarithm `x_log_y`, which are made on the dtypes
/// the literals have alone, and a strict replacement, which gives the dtype of its new value.
fn settles(entry: &Entry) -> bool {
    matches!(
        entry.id().as_str(),
        "Expr.fill_null" | "Expr.append" | "Expr.x_log_y" | "Expr.replace_strict"
    ) || (entry.parameters().iter()).any(|parameter| parameter.role() == Role::Divisor)
}

/// Whether a value of the class `class` has no dtype for a numeric literal without an explicit
/// dtype to take beside it, so that `entry` gives the literal again, a `float` or an integer: a
/// null, and a Boolean beside a float. Beside a Boolean an integer is settled.
fn gives_no_dtype(entry: &Entry, class: Representative, float: bool) -> bool {
    !settles(entry) && (class == Representative::Null || class == Representative::Boolean && float)
}

/// The numeric literal without an explicit dtype that `entry` gives where one side is such a
/// literal and the other has no dtype for it, as a null: `literal` where that is what it follows,
/// and otherwise the literals it is given after a value of the class `receiver`. `given` is the
/// class of what it gives.
pub(super) fn literal_beside_none_with_a_dtype(
    entry: &Entry,
    arguments: &[(String, Operand)],
    literal: Option<LiteralWithoutDtype>,
    receiver: Representative,
    given: Representative,
) -> Option<LiteralWithoutDtype> {
    let (literal, others) = if let Some(literal) = literal {
        let others = arguments
            .iter()
            .filter(|(name, _)| operand_adapts(entry, name))
            .map(|(_, operand)| operand.dtype)
            .collect::<Option<Vec<_>>>()?;
        (literal, others)
    } else {
        let given = literals_beside(entry, arguments)?;
        let literal = given
            .into_iter()
            .map(|(_, literal)| literal)
            .reduce(LiteralWithoutDtype::joined)?;
        (literal, vec![receiver])
    };
    let float = !literal.is_integer();
    (given == literal.alone()
        && !others.is_empty()
        && others
            .into_iter()
            .all(|class| gives_no_dtype(entry, class, float)))
    .then_some(literal)
}

/// The numeric literal without an explicit dtype that `entry` gives after `literal` beside the
/// literals `beside`, where `given` is the class of what it gives. A call that gives back the dtype
/// it follows gives such a literal again, and so does one that gives the supertype of them all, as
/// a power of an integer by a float does. A call that gives another dtype settles it.
pub(super) fn literal_after(
    entry: &Entry,
    literal: LiteralWithoutDtype,
    beside: &[(String, LiteralWithoutDtype)],
    given: Option<Representative>,
) -> Option<LiteralWithoutDtype> {
    if settles(entry) {
        return None;
    }
    [joined_with(entry, literal, beside), joined(literal, beside)]
        .into_iter()
        .find(|kept| given == Some(kept.alone()))
}

/// Whether the value after `entry` is a dynamic literal, given whether the value it
/// follows was, the class that value has, what the method was given and what the tables said of it.
///
/// A call keeps the literal dynamic where the tables give back the dtype it follows: Polars keeps
/// the dynamic literal through a call as it keeps its dtype, and a call that turns an integer into
/// a float settles it, as one that turns it into a string does. An operand the
/// literal adapts to settles it where that is typed, and leaves it open where it is open too. The
/// last value of a condition is open where every value of the condition is. A field read from a
/// struct that holds a dynamic literal is dynamic, which the call's own words say where it stands
/// in a key; what else follows such a struct, as the string it is encoded as does, is not. A
/// condition of literals and nulls alone is such a literal whatever this says, as
/// [`literal_of_all`](super::conditions::literal_of_all) finds.
pub(super) fn dynamic_after(
    entry: &'static Entry,
    arguments: &[(String, Operand)],
    follows_dynamic: bool,
    receiver: Option<Representative>,
    walked_call: &WalkedCall,
    values_dynamic: &[bool],
    questions: QuestionContext<'_>,
) -> Result<bool, EngineError> {
    let allowance = walked_call.verdict().and_then(Verdict::allowance);
    if matches!(
        entry.id().as_str(),
        "Expr.struct.field" | "Expr.struct.__getitem__"
    ) && matches!(
        allowance.map(allowed::Allowance::can_end),
        Some(Ending::NotKnown(Unknown::ALiteralWithoutDtypeInAKey))
    ) {
        return Ok(true);
    }
    match entry.id().as_str() {
        "Then.otherwise" | "ChainedThen.otherwise" => {
            return Ok(!values_dynamic.is_empty() && values_dynamic.iter().all(|dynamic| *dynamic));
        }
        _ if entry.applies() == Applies::Condition => return Ok(false),
        _ => {}
    }
    if !follows_dynamic {
        return Ok(false);
    }
    // A literal stays dynamic through a `reshape`, in a column as in an array.
    if entry.id().as_str() == "Expr.reshape" {
        return Ok(true);
    }
    let result = allowance
        .and_then(allowed::Allowance::result)
        .and_then(ResultDtype::class);
    // `Expr.rolling` keeps a literal dynamic where it gives the literal and no `List` of it, which
    // the tables, measured on columns, do not say.
    if entry.id().as_str() == EXPR_ROLLING {
        return Ok(keeps_the_class(result, receiver));
    }
    // Where the walk cannot ask the call, because the dtype of what it follows or of what it gives
    // is not known, as it does not know that of a condition of a dynamic literal and another value
    // or of a field read from a struct that holds one, what the tables say of the call for every
    // dtype that a numeric literal without an explicit dtype may fall back to says whether it
    // keeps the literal dynamic. The tables say what a power gives only for the dtype of its
    // exponent, and Polars gives the literal that is the base again where that is the dtype the
    // base has.
    let keeps_the_dtype = keeps_the_class(result, receiver)
        && (entry.id().as_str() == "Expr.pow"
            || gives_back_every_fallback_dtype(entry, questions)?);
    // A logarithm gives a float for an integer, which settles it, and gives back the float a
    // float literal is, which Polars keeps dynamic, whatever its base is: the tables say it
    // for every dtype that such a literal may fall back to, so they cannot say it for this one.
    let keeps_a_float_dynamic = matches!(entry.id().as_str(), "Expr.log" | "Expr.log10")
        && matches!(
            receiver,
            Some(Representative::Float16 | Representative::Float32 | Representative::Float64)
        );
    // The base of a power and of a logarithm and a value that is clipped, replaced or extended keep
    // the dtype they have beside an operand, so none of these operands settles it.
    let keeps_its_dtype_beside = |name: &str| {
        entry.id().as_str() == "Expr.extend_constant"
            || !settles(entry)
                && entry.parameters().iter().any(|parameter| {
                    parameter.name() == name
                        && matches!(parameter.role(), Role::Exponent | Role::Base | Role::Bound)
                })
    };
    let settled_by_an_operand_with_dtype = arguments.iter().any(|(name, operand)| {
        operand_adapts(entry, name)
            && !keeps_its_dtype_beside(name)
            && !(operand.dynamic || operand.adapts_as.is_some())
    });
    Ok((keeps_the_dtype || keeps_a_float_dynamic) && !settled_by_an_operand_with_dtype)
}

/// What an expression is to a lookup in a set that is made of it, as its methods go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ForLookup {
    /// A typed value, or one that Polars settles: a set made of it is typed.
    Concrete,
    /// A dynamic literal, through the calls that keep it open and through a call that finds the
    /// supertype of dynamic literals, also where the walk does not know their values, which
    /// [`literal_after`] needs. A cumulative sum settles it, for it is made on the dtype the
    /// literal falls back to, and so does `fill_null`, which gives the supertype of the literal and
    /// what it fills with.
    Dynamic,
    /// The values of such literals gathered into a list, kept through the calls that give a list
    /// back: `is_in` looks a value up in it as a set of the dynamic dtype, which Polars cannot
    /// make.
    Gathered,
}

/// Whether the class a call gives is the class it follows, where the walk knows both; where it
/// cannot ask the call, because the dtype of what it follows or of what it gives is not known, the
/// call is taken to keep it.
pub(super) fn keeps_the_class(
    given: Option<Representative>,
    followed: Option<Representative>,
) -> bool {
    match (given, followed) {
        (Some(given), Some(followed)) => given == followed,
        _ => true,
    }
}

/// Whether the tables say that `entry`, given no argument, gives back each numeric dtype that a
/// numeric literal without an explicit dtype may fall back to and that it allows, and allows one: a
/// call that does keeps the dynamic literal dynamic, as the absolute value and the largest do, and
/// one that gives a float for an integer, or for any, as a square root and the mean do, settles it
/// to the dtype it gives.
fn gives_back_every_fallback_dtype(
    entry: &'static Entry,
    questions: QuestionContext<'_>,
) -> Result<bool, EngineError> {
    let mut allowed_for_one = false;
    for class in [
        Representative::Int32,
        Representative::Int64,
        Representative::Float64,
    ] {
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: class,
                result_length: ResultLength::FrameLength,
            },
        );
        if let Verdict::Allowed(allowance) =
            allowed::offer(entry, &insertion_point, &Chosen::default(), questions)?
        {
            if allowance.result().and_then(ResultDtype::class) != Some(class) {
                return Ok(false);
            }
            allowed_for_one = true;
        }
    }
    Ok(allowed_for_one)
}

/// Whether a method takes an operand besides what it follows, which a numeric
/// literal without an explicit dtype adapts to or keeps its dtype beside: arithmetic,
/// comparisons, a fill value, an exponent.
pub(super) fn takes_an_operand(entry: &Entry) -> bool {
    entry.applies() == Applies::Expression
        && entry.parameters().iter().any(|parameter| {
            matches!(parameter.kind(), Kind::Expression(_)) && !parameter.role().is_a_count()
        })
}

/// Whether the argument `name` of `entry` is cast to a supertype with the value the method follows,
/// as an operand, a value that fills it or the collection it is looked up in is, and not as a key
/// that groups or orders it.
pub(super) fn is_an_operand_of_the_receiver(entry: &Entry, name: &str) -> bool {
    entry.id().as_str() == "Expr.is_in"
        || entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == name)
            .is_some_and(|parameter| parameter.role() != Role::Plain)
}
