//! What Polars' error loses where a refusal is read from the tables.
//!
//! The tables record what Polars said on a small frame of its own: a column `a` of the receiver and
//! a column `b` of the argument, three rows, the strings `1d` and `2d`. Where a refusal is read
//! from them, its error is shown as the refusal of the person's own step, so it keeps no name of a
//! column or a series of that frame, no count of the frame's values and none of its sample values.
//!
//! [`without_the_measuring_frame`] is the one place that says so. Each shape of error that names
//! the frame has a rewrite of its own, which trims a suffix where the frame's words are one and
//! removes only the words where they stand inside, and changes nothing else of Polars' words. An
//! error that names nothing of the frame is read as it was recorded. The dtypes of the frame inside
//! Polars' words, such as the fields of a struct, are Polars' own spelling of a dtype and stay.

use std::borrow::Cow;

/// A rewrite of one shape of error: the error without the frame's words, or `None` where the error
/// is not of that shape.
type Rewrite = fn(&str) -> Option<String>;

/// The rewrites, one for each shape of error that names the frame. The shapes do not overlap, so
/// the first that reads an error is the only one that would.
const REWRITES: [Rewrite; 11] = [
    the_name_of_a_series_at_the_end,
    the_names_of_two_series_compared,
    the_column_and_values_of_a_failed_conversion,
    the_column_of_a_function_that_expects_numeric_expressions,
    the_names_of_the_columns_concat_arr_joins,
    the_operands_of_an_arithmetic_refused,
    the_name_of_a_duplicate,
    the_names_of_two_join_keys,
    the_lengths_of_an_order_by,
    the_value_of_a_parameter_refused,
    the_categories_of_an_enum,
];

/// `error`, the error Polars gave on the measuring frame, without the names of the frame's columns
/// and series, the counts of its values and its sample values. `error` as it is where it names none
/// of them. An error read once more is read as it was, so it is read the same whether it was
/// recorded in the tables or given by Polars on the same frame.
#[must_use]
pub fn without_the_measuring_frame(error: &str) -> Cow<'_, str> {
    REWRITES
        .iter()
        .find_map(|rewrite| rewrite(error))
        .map_or(Cow::Borrowed(error), Cow::Owned)
}

/// Whether `digits` is made of digits only, as the count of a message is.
fn is_a_count(digits: &str) -> bool {
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// ``invalid series dtype: expected `String`, got `i128` for series with name `a` ``: the series is
/// the tail, and the two dtypes before it stay.
fn the_name_of_a_series_at_the_end(error: &str) -> Option<String> {
    const FOR_A_SERIES: &str = " for series with name `";
    let (said, name) = error.split_once(FOR_A_SERIES)?;
    said.starts_with("invalid series dtype: ").then_some(())?;
    let name = name.strip_suffix('`')?;
    (!name.contains('`')).then(|| said.to_owned())
}

/// `could not evaluate comparison between series 'a' of dtype: X and series 'b' of dtype: Y`, with
/// the operator Polars writes before `comparison` where it does, and `cannot perform` for the same
/// of an operator Polars cannot evaluate: the two names go, the two dtypes stay.
fn the_names_of_two_series_compared(error: &str) -> Option<String> {
    let (said, rest) = error.split_once(" comparison between series '")?;
    (said.starts_with("could not evaluate") || said.starts_with("cannot perform")).then_some(())?;
    let (first, rest) = rest.split_once("' of dtype: ")?;
    let (first_dtype, rest) = rest.split_once(" and series '")?;
    let (second, second_dtype) = rest.split_once("' of dtype: ")?;
    (!first.contains('\'') && !second.contains('\'')).then(|| {
        format!(
            "{said} comparison between series of dtype: {first_dtype} and series of dtype: {second_dtype}"
        )
    })
}

/// ``conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: ["1d", "2d"]``: the
/// column, the count of values and the values are the tail, and the two dtypes before it stay.
fn the_column_and_values_of_a_failed_conversion(error: &str) -> Option<String> {
    let (said, rest) = error.split_once(" failed in column '")?;
    said.starts_with("conversion from `").then_some(())?;
    let (name, rest) = rest.split_once("' for ")?;
    let (failed, rest) = rest.split_once(" out of ")?;
    let (total, values) = rest.split_once(" values: [")?;
    values.strip_suffix(']')?;
    (!name.contains('\'') && is_a_count(failed) && is_a_count(total))
        .then(|| format!("{said} failed"))
}

/// `'horizontal_mean' expects numeric expressions, found "a" (dtype=X)`: the name goes, and the
/// dtype after it stays.
fn the_column_of_a_function_that_expects_numeric_expressions(error: &str) -> Option<String> {
    let (said, rest) = error.split_once(" expects numeric expressions, found \"")?;
    said.starts_with('\'').then_some(())?;
    let (name, dtype) = rest.split_once("\" (dtype=")?;
    (!name.contains('"'))
        .then(|| format!("{said} expects numeric expressions, found (dtype={dtype}"))
}

/// `concat_arr dtype mismatch: expected X or Y dtype to match dtype of first input column (name: a,
/// dtype: Z), got W instead for column b`: the name of the first column inside the parenthesis and
/// the name of the column at the end go, and the dtypes stay.
fn the_names_of_the_columns_concat_arr_joins(error: &str) -> Option<String> {
    let rest = error.strip_prefix("concat_arr dtype mismatch: ")?;
    let (expected, rest) = rest.split_once(" first input column (name: ")?;
    let (name, rest) = rest.split_once(", dtype: ")?;
    let (first_dtype, rest) = rest.split_once("), got ")?;
    let (got, last) = rest.split_once(" instead for column ")?;
    (!name.contains(' ') && !last.contains(' ')).then(|| {
        format!(
            "concat_arr dtype mismatch: {expected} first input column (dtype: {first_dtype}), got {got} instead"
        )
    })
}

/// `arithmetic on dtypes X and Y is not allowed (lhs: column 'a', rhs: column 'b'); try an explicit
/// cast first`: the parenthesis that names the two operands goes, with the expressions it may hold.
fn the_operands_of_an_arithmetic_refused(error: &str) -> Option<String> {
    let (said, operands) = error.split_once(" is not allowed (lhs: ")?;
    said.starts_with("arithmetic on dtypes ").then_some(())?;
    let operands = operands.strip_suffix("); try an explicit cast first")?;
    operands
        .contains(", rhs: ")
        .then(|| format!("{said} is not allowed; try an explicit cast first"))
}

/// `duplicate: column with name 'literal' has more than one occurrence`, and `duplicate:
/// projections contained duplicate output name 'f'. It's possible that …`: the name goes, and what
/// Polars says after it stays.
fn the_name_of_a_duplicate(error: &str) -> Option<String> {
    if let Some(rest) = error.strip_prefix("duplicate: column with name '") {
        let name = rest.strip_suffix("' has more than one occurrence")?;
        return (!name.contains('\''))
            .then(|| "duplicate: column has more than one occurrence".to_owned());
    }
    let (said, rest) = error.split_once(" duplicate output name '")?;
    said.starts_with("duplicate: ").then_some(())?;
    let (name, advice) = rest.split_once("'. ")?;
    (!name.contains('\'')).then(|| format!("{said} duplicate output name. {advice}"))
}

/// ``datatypes of join keys don't match - `a`: i32 on left does not match `b`: i64 on right (and no
/// other type was available to cast to)``: the two names of the keys go, and the two dtypes stay.
fn the_names_of_two_join_keys(error: &str) -> Option<String> {
    let rest = error.strip_prefix("datatypes of join keys don't match - `")?;
    let (left, rest) = rest.split_once("`: ")?;
    let (left_dtype, rest) = rest.split_once(" on left does not match `")?;
    let (right, right_dtype) = rest.split_once("`: ")?;
    (!left.contains('`') && !right.contains('`')).then(|| {
        format!(
            "datatypes of join keys don't match - {left_dtype} on left does not match {right_dtype}"
        )
    })
}

/// `invalid value of 'k' in top_k: BinaryOwned([49])`: the value, a sample value written as Polars
/// debugs it, goes. The name is that of Polars' parameter, and no name of the frame. Polars debugs
/// a `Categorical` or an `Enum` value as its code and the mapping of the process, whose size other
/// columns decide.
fn the_value_of_a_parameter_refused(error: &str) -> Option<String> {
    error.strip_prefix("invalid value of '")?;
    let said = [": BinaryOwned(", ": CategoricalOwned(", ": EnumOwned("]
        .iter()
        .find_map(|value| Some(error.split_once(value)?.0))?;
    error.ends_with(')').then(|| said.to_owned())
}

/// ``invalid dtype for `ones`; found Enum(categories=['1d', 'a'])``: the categories, which are the
/// measured `Enum`'s and no category of the person's column, go, and the dtype is written as Polars
/// writes it elsewhere, `Enum([...])`.
fn the_categories_of_an_enum(error: &str) -> Option<String> {
    const OPEN: &str = "Enum(categories=[";
    let mut said = String::new();
    let mut rest = error;
    while let Some((before, listed)) = rest.split_once(OPEN) {
        let (_, after) = listed.split_once("])")?;
        said.push_str(before);
        said.push_str("Enum([...])");
        rest = after;
    }
    (rest != error).then(|| said + rest)
}

/// `lengths don't match: the order by expression evaluated to a length: 2 that doesn't match the
/// input DataFrame: 3`: the two lengths, which count the frame's values, go.
fn the_lengths_of_an_order_by(error: &str) -> Option<String> {
    let rest = error
        .strip_prefix("lengths don't match: the order by expression evaluated to a length: ")?;
    let (evaluated, height) = rest.split_once(" that doesn't match the input DataFrame: ")?;
    (is_a_count(evaluated) && is_a_count(height)).then(|| {
        "lengths don't match: the order by expression evaluated to a length that doesn't match the input DataFrame"
            .to_owned()
    })
}
