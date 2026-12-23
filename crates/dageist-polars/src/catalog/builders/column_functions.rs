//! Builders of the functions that name the column they give or select columns, as Python
//! Polars 2.2.0 builds them (`functions/lazy.py`, `functions/repeat.py` and `selectors.py` of the
//! release).
//!
//! - `row_index(name)` is `int_range(len(), dtype=<the index dtype>)` under the name it is given;
//! - `ones(n, dtype)` and `zeros(n, dtype)` are `repeat` of the one or the zero that Python makes
//!   for the dtype, under the name `ones` or `zeros`; Python has no such value for a dtype that is
//!   not an integer, a float, `Boolean`, `String`, a decimal, or a list or an array of them, and
//!   refuses it with a `TypeError` before it asks Polars;
//! - `first()` and `last()` are the selectors of the first and the last column, and given names
//!   they are `col(*names).first()` and `col(*names).last()`;
//! - `nth(*indices, strict)` is the selector of the columns at those indices, in the order written;
//! - `all()` is `col("*")`, and given names it is `col(*names).all(ignore_nulls)`;
//! - `exclude` is the selector of what it follows, `col("*")` for `polars.exclude`, without the
//!   selector `by_name` of the names it is given.

use super::super::refusals::repeat_count;
use super::super::{Argument, Arguments, BuildError, backend_error};
use super::functions::lazily;
use super::reading::{optional_dtype, required_columns};
use crate::polars_types::python_dtype_name;
use dageist_catalog::KindName;
use polars::prelude::{
    AnyValue, DataType, Expr, NamedFrom, PolarsError, PolarsResult, Scalar, Selector, Series,
    by_name, col, cols, int_range, len, lit, repeat,
};

/// The dtype of the index Python Polars 2.2.0 gives a row: `get_index_type()` of a build with
/// 32-bit lengths, as the engine's own count of rows is.
const INDEX: DataType = DataType::UInt32;

/// `polars.row_index`: the index of each row from 0, as the index dtype, under the name given,
/// `index` where there is none. Python makes `int_range(len(), dtype=<the index dtype>)` of it,
/// which counts from 0 to the length of the table.
pub(super) fn polars_row_index(arguments: &Arguments) -> Result<Expr, BuildError> {
    let name = arguments
        .string("name")?
        .unwrap_or_else(|| "index".to_owned());
    Ok(int_range(lit(0), len(), 1, INDEX).alias(name.as_str()))
}

/// What Python's `_one_or_zero_by_dtype` makes of `value` for `dtype`, as the one row that
/// `Series("literal", [value], dtype)` holds, or `None` where it has no value for the dtype.
///
/// An integer, a `Decimal` or a float is the numeric value, `Boolean` is whether it is not zero,
/// `String`
/// is its digit, and a `List` or an `Array` holds the value of its inner dtype, once or as many
/// times as the array is wide, which is a null where the inner dtype has no value of its own.
fn one_or_zero(value: i64, dtype: &DataType) -> PolarsResult<Option<Series>> {
    let name = "literal".into();
    let series = match dtype {
        DataType::Int8
        | DataType::Int16
        | DataType::Int32
        | DataType::Int64
        | DataType::Int128
        | DataType::UInt8
        | DataType::UInt16
        | DataType::UInt32
        | DataType::UInt64
        | DataType::UInt128
        | DataType::Decimal(..) => Series::new(name, [value]).strict_cast(dtype)?,
        #[allow(clippy::cast_precision_loss)]
        DataType::Float16 | DataType::Float32 | DataType::Float64 => {
            Series::new(name, [value as f64]).strict_cast(dtype)?
        }
        DataType::Boolean => Series::new(name, [value != 0]),
        DataType::String => Series::new(name, [value.to_string().as_str()]),
        DataType::List(element) => {
            let inner = match one_or_zero(value, element)? {
                Some(inner) => inner,
                None => Series::full_null("literal".into(), 1, element),
            };
            let held = AnyValue::List(inner);
            Series::from_any_values_and_dtype(name, &[held], dtype, true)?
        }
        DataType::Array(element, width) => {
            let one = match one_or_zero(value, element)? {
                Some(inner) => inner,
                None => Series::full_null("literal".into(), 1, element),
            };
            let mut inner = one.clone();
            for _ in 1..*width {
                inner.append(&one)?;
            }
            if *width == 0 {
                inner = one.clear();
            }
            let held = AnyValue::Array(inner, *width);
            Series::from_any_values_and_dtype(name, &[held], dtype, true)?
        }
        _ => return Ok(None),
    };
    Ok(Some(series))
}

/// `polars.ones` and `polars.zeros`: `n` copies of `value` made a `dtype`, named `name`.
fn repeated(arguments: &Arguments, value: i64, name: &'static str) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let dtype = optional_dtype(arguments, "dtype")?.unwrap_or(DataType::Float64);
    let Some(held) = one_or_zero(value, &dtype).map_err(backend_error)? else {
        return Err(backend_error(PolarsError::InvalidOperation(
            format!(
                "invalid dtype for `{name}`; found {}",
                python_dtype_name(&dtype)
            )
            .into(),
        )));
    };
    let held = Scalar::new(
        held.dtype().clone(),
        held.get(0).map_err(backend_error)?.into_static(),
    );
    let count = repeat_count(arguments.required_expression("n")?);
    Ok(repeat(lit(held).cast(dtype), count).alias(name))
}

/// `polars.ones`: `n` ones, named `ones`, `Float64` unless a dtype is given.
pub(super) fn polars_ones(arguments: &Arguments) -> Result<Expr, BuildError> {
    repeated(arguments, 1, "ones")
}

/// `polars.zeros`: `n` zeros, named `zeros`, `Float64` unless a dtype is given.
pub(super) fn polars_zeros(arguments: &Arguments) -> Result<Expr, BuildError> {
    repeated(arguments, 0, "zeros")
}

/// The columns Python's `col(*names)` makes: one name is the column, several are the columns.
fn named(names: Vec<String>) -> Expr {
    match <[String; 1]>::try_from(names) {
        Ok([name]) => col(name),
        Err(names) => cols(names).as_expr(),
    }
}

/// `polars.all`: every column of the table, which Python writes `col("*")`. Given names, it is
/// `col(*names).all(ignore_nulls=ignore_nulls)`, and `ignore_nulls` is read only then.
pub(super) fn polars_all(arguments: &Arguments) -> Result<Expr, BuildError> {
    let names = arguments.columns("names")?;
    if names.is_empty() {
        return Ok(col("*"));
    }
    Ok(named(names).all(arguments.boolean("ignore_nulls", true)?))
}

/// `polars.exclude`: every column of the table but the ones named, which Python writes
/// `col("*").exclude(columns, *more_columns)`.
pub(super) fn polars_exclude(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(without(Selector::Wildcard, excluded_names(arguments)?))
}

/// `Expr.exclude`: the columns of the selection it follows but the ones named, which Python writes
/// `self.meta.as_selector().exclude(columns, *more_columns).as_expr()`. It refuses an expression
/// that is no selection as it is built.
pub(super) fn expr_exclude(receiver: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let excluded = excluded_names(arguments)?;
    let written = receiver.to_string();
    let Some(selector) = receiver.into_selector() else {
        return Err(backend_error(PolarsError::InvalidOperation(
            format!("expr `{written}` is not a selector").into(),
        )));
    };
    Ok(without(selector, excluded))
}

/// The names that `columns` and `more_columns` of `exclude` give.
fn excluded_names(arguments: &Arguments) -> Result<Vec<String>, BuildError> {
    let mut names = required_columns(arguments, "columns")?;
    names.extend(arguments.columns("more_columns")?);
    Ok(names)
}

/// `selector` without the columns of `names`, as Python's `Selector.exclude` takes it from the
/// selection `by_name(names, strict=False, expand_patterns=True)`: a name the table lacks is
/// ignored, a `^...$` name is a pattern and `*` is every column.
fn without(selector: Selector, names: Vec<String>) -> Expr {
    (selector - by_name(names, false, true)).as_expr()
}

/// `polars.first` and `polars.last`: given no name, the selector of the first or the last column of
/// the table; given names, the first or the last value of the columns they name.
fn of_the_table(
    arguments: &Arguments,
    index: i64,
    of_names: fn(Expr) -> Expr,
) -> Result<Expr, BuildError> {
    let names = arguments.columns("columns")?;
    if names.is_empty() {
        return Ok(Selector::ByIndex {
            indices: [index].into(),
            strict: true,
        }
        .as_expr());
    }
    Ok(of_names(named(names)))
}

/// `polars.first`.
pub(super) fn polars_first(arguments: &Arguments) -> Result<Expr, BuildError> {
    of_the_table(arguments, 0, Expr::first)
}

/// `polars.last`.
pub(super) fn polars_last(arguments: &Arguments) -> Result<Expr, BuildError> {
    of_the_table(arguments, -1, Expr::last)
}

/// `polars.nth`: the columns at the indices written, in that order, counted from the end where
/// an index is negative. An index out of bounds is refused where `strict` is set, and left out
/// where it is not.
pub(super) fn polars_nth(arguments: &Arguments) -> Result<Expr, BuildError> {
    let indices = match arguments.get("indices") {
        None => Vec::new(),
        Some(Argument::Many(items)) => items
            .iter()
            .map(|item| match item {
                Argument::Integer(index) => Ok(*index),
                other => Err(Arguments::wrong("indices", KindName::Integer.name(), other)),
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(other) => {
            return Err(Arguments::wrong(
                "indices",
                KindName::ListOfIntegers.name(),
                other,
            ));
        }
    };
    Ok(Selector::ByIndex {
        indices: indices.into(),
        strict: arguments.boolean("strict", true)?,
    }
    .as_expr())
}
