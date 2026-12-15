//! The methods of the `list` and the `arr` namespaces that take a value, an index, a count or a
//! separator, built as Python Polars 2.2.0 builds them: `head` and `tail` are a slice that starts
//! at the front or as many values before the end as the count is, which Polars' own methods write
//! the same way, and `arr.slice`, `head` and `tail` give a list unless `as_array` asks for an
//! array.

use polars::lazy::dsl::concat_list;
use polars::prelude::{DataType, Expr, NULL, Operator, PolarsResult, lit};
use polars::series::ops::NullBehavior;

use dageist_catalog::KindName;
use dageist_catalog::choices::NULL_BEHAVIOR;
use dageist_engine_contract::BuildError;

use super::{
    Argument, Arguments, backend_error,
    builders::reading::{Size, index, sampling},
};

type Built = Result<Expr, BuildError>;

/// The count of elements `head` and `tail` take, 5 where it is not given.
fn count(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments.expression("n")?.unwrap_or_else(|| lit(5)))
}

/// Whether Polars can read the integer the expression is without executing it: an integer literal,
/// a cast of one to an integer dtype, and the difference of such integers. Where `as_array` is set
/// Polars reads the offset and the length this way and panics on any other operator, so the
/// expression is held to what it reads before it is asked.
fn is_a_number_typed_in(expression: &Expr) -> bool {
    match expression {
        Expr::Literal(_) => true,
        Expr::Cast { expr, dtype, .. } => {
            dtype.as_literal().is_some_and(DataType::is_integer) && is_a_number_typed_in(expr)
        }
        Expr::BinaryExpr {
            left,
            op: Operator::Minus,
            right,
        } => is_a_number_typed_in(left) && is_a_number_typed_in(right),
        _ => false,
    }
}

/// A slice of an array, as a list or, where `as_array` is set, as an array, which Polars takes
/// the offset and the length of from the expressions as they are written.
fn cut(
    arguments: &Arguments,
    offset: &Expr,
    length: &Expr,
    parameters: (&'static str, &'static str),
    cut: impl FnOnce(bool) -> PolarsResult<Expr>,
) -> Built {
    let as_array = arguments.flag("as_array", false)?;
    if as_array {
        for (expression, parameter) in [(offset, parameters.0), (length, parameters.1)] {
            if !is_a_number_typed_in(expression) {
                return Err(BuildError::WrongKind {
                    parameter: parameter.into(),
                    expected: format!("{} literal where `as_array=True`", KindName::Integer).into(),
                    found: KindName::Expression.name().into(),
                });
            }
        }
    }
    cut(as_array).map_err(|error| BuildError::WrongKind {
        parameter: parameters.0.into(),
        expected: format!("{} that Polars slices the `Array` by", KindName::Integer).into(),
        found: error.to_string().into(),
    })
}

/// `concat`, which Python builds as `concat_list([self, *other])`.
pub(super) fn list_concat(expr: Expr, arguments: &Arguments) -> Built {
    if arguments.get("other").is_none() {
        return Err(BuildError::Missing {
            parameter: "other".into(),
        });
    }
    let mut exprs = vec![expr];
    exprs.extend(arguments.expressions("other")?);
    concat_list(exprs).map_err(backend_error)
}

/// `dot`, the sum of the products of the elements of two arrays at the same indices.
pub(super) fn arr_dot(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().dot(arguments.required_expression("other")?))
}

pub(super) fn list_gather(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().gather(
        arguments.required_expression("indices")?,
        arguments.flag("null_on_oob", false)?,
    ))
}

pub(super) fn list_set_union(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().union(arguments.required_expression("other")?))
}

pub(super) fn list_set_difference(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .set_difference(arguments.required_expression("other")?))
}

pub(super) fn list_set_intersection(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .set_intersection(arguments.required_expression("other")?))
}

pub(super) fn list_set_symmetric_difference(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .set_symmetric_difference(arguments.required_expression("other")?))
}

pub(super) fn list_contains(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().contains(
        arguments.required_expression("item")?,
        arguments.flag("nulls_equal", true)?,
    ))
}

pub(super) fn list_count_matches(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .count_matches(arguments.required_expression("element")?))
}

pub(super) fn list_diff(expr: Expr, arguments: &Arguments) -> Built {
    let n = match arguments.get("n") {
        None => 1,
        Some(Argument::Integer(value)) => *value,
        Some(other) => return Err(Arguments::wrong("n", KindName::Integer.name(), other)),
    };
    let null_behavior = match arguments.choice("null_behavior", NULL_BEHAVIOR, "ignore")? {
        "drop" => NullBehavior::Drop,
        _ => NullBehavior::Ignore,
    };
    Ok(expr.list().diff(n, null_behavior))
}

pub(super) fn list_gather_every(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().gather_every(
        arguments.required_expression("n")?,
        arguments.expression("offset")?.unwrap_or_else(|| lit(0)),
    ))
}

pub(super) fn list_get(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().get(
        arguments.required_expression("index")?,
        arguments.flag("null_on_oob", false)?,
    ))
}

pub(super) fn list_head(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().head(count(arguments)?))
}

/// The sample of each list: some of its values, a count of them or a fraction, at random, which a
/// seed fixes, as Python's `Expr.list.sample` takes them.
pub(super) fn list_sample(expr: Expr, arguments: &Arguments) -> Built {
    // The last backstop of the tests, which holds a sample with replacement to what they ask.
    #[cfg(feature = "test-util")]
    super::refusals::sample_with_replacement(
        !matches!(
            arguments.get("with_replacement"),
            None | Some(Argument::Flag(None | Some(false)))
        ),
        arguments.get("n").and_then(|argument| match argument {
            Argument::Expression(held) => Some(held),
            _ => None,
        }),
        arguments
            .get("fraction")
            .and_then(|argument| match argument {
                Argument::Expression(held) => Some(held),
                _ => None,
            }),
    )?;
    let drawn = sampling(arguments)?;
    Ok(match drawn.size {
        Size::Count(n) => {
            expr.list()
                .sample_n(n, drawn.with_replacement, drawn.shuffle, drawn.seed)
        }
        Size::Fraction(fraction) => {
            expr.list()
                .sample_fraction(fraction, drawn.with_replacement, drawn.shuffle, drawn.seed)
        }
    })
}

pub(super) fn list_join(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().join(
        arguments.required_expression("separator")?,
        arguments.flag("ignore_nulls", true)?,
    ))
}

pub(super) fn list_shift(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .shift(arguments.expression("n")?.unwrap_or_else(|| lit(1))))
}

pub(super) fn list_slice(expr: Expr, arguments: &Arguments) -> Built {
    // A null length, as Python's wrapper of `Expr.list.slice` passes where none is given: the
    // rest of the list.
    Ok(expr.list().slice(
        arguments.required_expression("offset")?,
        arguments.expression("length")?.unwrap_or_else(|| lit(NULL)),
    ))
}

pub(super) fn list_tail(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.list().tail(count(arguments)?))
}

pub(super) fn list_to_array(expr: Expr, arguments: &Arguments) -> Built {
    if arguments.get("width").is_none() {
        return Err(BuildError::Missing {
            parameter: "width".into(),
        });
    }
    Ok(expr.list().to_array(index(arguments, "width", 0)?))
}

pub(super) fn arr_contains(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().contains(
        arguments.required_expression("item")?,
        arguments.flag("nulls_equal", true)?,
    ))
}

pub(super) fn arr_count_matches(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .arr()
        .count_matches(arguments.required_expression("element")?))
}

pub(super) fn arr_get(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().get(
        arguments.required_expression("index")?,
        arguments.flag("null_on_oob", false)?,
    ))
}

pub(super) fn arr_head(expr: Expr, arguments: &Arguments) -> Built {
    let n = count(arguments)?;
    cut(arguments, &lit(0), &n, ("n", "n"), |as_array| {
        expr.arr().head(n.clone(), as_array)
    })
}

pub(super) fn arr_join(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.arr().join(
        arguments.required_expression("separator")?,
        arguments.flag("ignore_nulls", true)?,
    ))
}

pub(super) fn arr_shift(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .arr()
        .shift(arguments.expression("n")?.unwrap_or_else(|| lit(1))))
}

pub(super) fn arr_slice(expr: Expr, arguments: &Arguments) -> Built {
    let offset = arguments.required_expression("offset")?;
    // The largest integer where the length is not given, as Python's binding writes it: a
    // length that is not a constant is refused as the slice is built where `as_array` is set.
    let length = arguments
        .expression("length")?
        .unwrap_or_else(|| lit(i64::MAX));
    cut(
        arguments,
        &offset,
        &length,
        ("offset", "length"),
        |as_array| expr.arr().slice(offset.clone(), length.clone(), as_array),
    )
}

pub(super) fn arr_tail(expr: Expr, arguments: &Arguments) -> Built {
    let n = count(arguments)?;
    let start = lit(0_i64) - n.clone().cast(DataType::Int64);
    cut(arguments, &start, &n, ("n", "n"), |as_array| {
        // Polars subtracts the count from zero unchecked to find where the slice starts, which
        // overflows, and panics in a build that checks, for the smallest integer; the slice it
        // makes where the build does not check is the one from that integer as the start.
        if as_array && n.extract_i64().is_ok_and(|count| count == i64::MIN) {
            return expr.arr().slice(lit(i64::MIN), n.clone(), true);
        }
        expr.arr().tail(n.clone(), as_array)
    })
}
