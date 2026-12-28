//! The calls Polars panics on, or reads outside a table by, refused where the call is built:
//! because of a size or a count, and, for `struct.json_encode`, because of the dtype it writes.
//!
//! A width given as a literal is refused where the call is built, with a typed [`BuildError`]. A
//! width or a count that is not a literal is wrapped in a check that Polars executes on it before
//! the call it is an argument of. The check reads the widths, or the count, and ends the
//! execution with an error where a width is more than Polars writes or a count is one it panics
//! on. Otherwise it gives them on unchanged.
//!
//! The check is a function of the call's arguments only, so it is executed as they are evaluated,
//! in every mode and engine of Polars, and before the call pads a value. It gives each value on as
//! one value, so that what Polars gives of an empty table, of no group and of a group by is what it
//! gives of the call without the check, which the grids of the width and the count hold.
//!
//! The error of a check of a width is a Polars error whose words begin with a marker and name what
//! the call asked for, which [`engine_error`] reads back where a result is collected, so that the
//! engine answers with the typed limit. The error of a check of a count is in the words of Polars'
//! own in-memory engine, which refuses the count with an error where the streaming engine unwraps
//! it.
//!
//! Each key of `rolling` and of `group_by_dynamic` beside the index is wrapped in a check too.
//! Polars takes the rows of the table in the order of the keys and compares no numbers
//! (`sort_and_groups` of `group_by_rolling.rs` of `polars-mem-engine`): a longer key makes it read
//! outside the table, and a shorter one drops rows. The check is given the key and the number of
//! rows, and ends the execution before Polars takes a row where the two differ. It compares two
//! numbers and reads no value. [`without_checks`] takes the check out of the errors of a key, of
//! its grouping and of the steps after it, so that they name nothing of it. In the plan that Polars
//! writes into an error, a key that is a binary expression can have one more pair of brackets.
//!
//! The receiver of `struct.json_encode` is held to a check of the dtype Polars plans for it
//! ([`without_binary`]): Polars panics on a value that holds `Binary` as it writes it.

use std::sync::{Arc, LazyLock};

use dageist_catalog::allowed::rule_statement;
use dageist_engine_contract::limits::{Limit, LimitExceeded};
use dageist_engine_contract::{BuildError, EngineError, Rule};
use polars::datatypes::extension::get_extension_type_or_generic;
use polars::prelude::{
    AnyValue, ChunkAgg, Column, DataType, Expr, Field, PlSmallStr, PlanCallback, PolarsError,
    PolarsResult, Schema, WindowMapping, len,
};

/// The words every error of a check begins with.
const MARKER: &str = "str.zfill width";

/// The name a plan writes the check of a key of a window grouping under.
#[cfg(feature = "test-util")]
pub const KEY_CHECK: &str = KEY_CHECK_NAME;

/// A name that the document of a step does not write, so that the words of the check are told
/// apart from every word of a document.
const KEY_CHECK_NAME: &str = "__dageist_held_to_the_rows__";

/// The name of the extension dtype that the check of a key declares where the key's planned dtype
/// holds an unknown part.
const PLANNED: &str = "dageist.planned";

/// The check of a key whose planned dtype Polars knows in full, and the check of a key whose
/// planned dtype holds an unknown part. Each is built once, so that every plan holds the same
/// function, and Polars reads two groupings by the same keys as one.
static CHECK: LazyLock<Expr> = LazyLock::new(|| check_of(false));
static CHECK_AS_AN_EXTENSION: LazyLock<Expr> = LazyLock::new(|| check_of(true));

/// Wraps `key`, a key of a window grouping, in the check that ends the execution where it gives
/// another number of values than the table has rows, in the words of
/// `window-key-gives-each-row-a-value`. A key that selects several columns is checked column by
/// column. The key keeps its name, its planned dtype and its values.
///
/// The check is a function of the key and of the number of rows, which Polars evaluates where it
/// evaluates the key, so that it reads the values that the grouping takes, before the grouping
/// takes a row. A function may declare no dtype with an unknown part, such as the `List(Unknown)`
/// that Polars plans for `concat_list` of a `Date` column. For such a key the check declares an
/// extension dtype stored as the planned dtype, gives the key on as that extension, and takes its
/// storage.
pub(super) fn one_value_per_row(key: Expr) -> Expr {
    key.pipe_with_dtype(PlanCallback::new(
        |(mut keys, dtypes): (Vec<Expr>, Vec<DataType>)| {
            let (Some(key), [dtype]) = (keys.pop(), dtypes.as_slice()) else {
                return Err(PolarsError::ComputeError(
                    "the check of a window key reads one key".into(),
                ));
            };
            let known = dtype.clone().materialize_unknown(true)?.is_known();
            let mut checked = if known {
                CHECK.clone()
            } else {
                CHECK_AS_AN_EXTENSION.clone()
            };
            // The function is built over a column of no name, in the place of the key.
            if let Expr::AnonymousFunction { input, .. } = &mut checked {
                input[0] = key;
            }
            Ok(if known {
                checked
            } else {
                checked.ext().storage()
            })
        },
    ))
}

/// The function of [`one_value_per_row`], which declares the planned dtype of its key and gives
/// the key on, or, where `as_an_extension` says so, declares and gives the extension dtype stored
/// as that dtype.
fn check_of(as_an_extension: bool) -> Expr {
    let extension = |storage: &DataType| get_extension_type_or_generic(PLANNED, storage, None);
    let mut check = Expr::Column(PlSmallStr::EMPTY).apply_many(
        move |columns: &mut [Column]| {
            let rows = columns[1].get(0)?.extract::<usize>();
            let given = columns[0].len();
            if rows != Some(given) {
                return Err(key_of_another_length(
                    columns[0].name(),
                    given,
                    rows.unwrap_or_default(),
                ));
            }
            let key = std::mem::take(&mut columns[0]);
            if !as_an_extension {
                return Ok(key);
            }
            let extension = extension(key.dtype());
            Ok(key
                .take_materialized_series()
                .into_extension(extension)
                .into())
        },
        &[len()],
        move |_: &Schema, fields: &[Field]| {
            let planned = fields[0].dtype().clone().materialize_unknown(true)?;
            let declared = if as_an_extension {
                DataType::Extension(extension(&planned), Box::new(planned))
            } else {
                planned
            };
            Ok(Field::new(fields[0].name().clone(), declared))
        },
    );
    if let Expr::AnonymousFunction { fmt_str, .. } = &mut check {
        **fmt_str = KEY_CHECK_NAME.into();
    }
    check
}

/// `error` naming nothing of the checks of [`one_value_per_row`]: without the frame that a check
/// adds to an error of its key, which also wraps the refusal, and without the words of the checks
/// in the rest of its text, such as the plan that Polars writes into a step that it refuses. The
/// brackets that such a plan writes around a binary key, for the call of its check, stay.
pub(crate) fn without_checks(error: PolarsError) -> PolarsError {
    let error = without_check_frames(error);
    if !error.to_string().contains(KEY_CHECK_NAME) {
        return error;
    }
    // The text of an error holds its frames and its plan, which this writes into its message.
    error.context_trace().wrap_msg(without_check_words)
}

/// `text` without the words that Polars writes a check under after its key.
pub(crate) fn without_check_words(text: &str) -> String {
    check_calls()
        .iter()
        .fold(text.to_owned(), |text, call| text.replace(call, ""))
}

/// The words that Polars writes a check under after its key: the call of the function and, before
/// it in this list, that call with the one that takes the storage of the extension of a key with
/// an unknown part, which Polars writes with a second pair of brackets in a plan and in a frame.
fn check_calls() -> [String; 2] {
    let call = format!(".{KEY_CHECK_NAME}([len()])");
    [format!("{call}.ext.storage()()"), call]
}

/// `error` without the frames of the checks: each frame whose expression ends with a check.
fn without_check_frames(error: PolarsError) -> PolarsError {
    let without = |error: Box<PolarsError>| Box::new(without_check_frames(*error));
    match error {
        PolarsError::ExprContext { error, expr }
            if check_calls().iter().any(|call| expr.ends_with(call)) =>
        {
            without_check_frames(*error)
        }
        PolarsError::ExprContext { error, expr } => PolarsError::ExprContext {
            error: without(error),
            expr,
        },
        PolarsError::Context { error, msg } => PolarsError::Context {
            error: without(error),
            msg,
        },
        PolarsError::Attached { error, attachment } => PolarsError::Attached {
            error: without(error),
            attachment,
        },
        error => error,
    }
}

/// The error of [`one_value_per_row`] for the key `name` of `given` values beside `rows` rows.
fn key_of_another_length(name: &str, given: usize, rows: usize) -> PolarsError {
    let counted = |count: usize, noun: &str| {
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} {noun}{plural}")
    };
    PolarsError::ComputeError(
        format!(
            "{} The key `{name}` gives {} where the table has {}.",
            rule_statement(Rule::WindowKeyGivesEachRowAValue),
            counted(given, "value"),
            counted(rows, "row"),
        )
        .into(),
    )
}

/// Wraps `length`, the width `str.zfill` pads to, in a check that ends the execution where a width
/// of it is more than Polars writes, or refuses it where it is a literal.
///
/// # Errors
///
/// A [`BuildError::OverLimit`] that names `length`, for a width given as a literal that Polars
/// cannot write.
pub(super) fn zfill_width(length: Expr) -> Result<Expr, BuildError> {
    if let Some(integer) = integer_literal(&length) {
        // A negative width is Polars' to refuse.
        if let Ok(width) = u64::try_from(integer) {
            Limit::ZfillCharacters
                .within(width)
                .map_err(|exceeded| BuildError::OverLimit {
                    parameter: "length".into(),
                    exceeded,
                })?;
        }
        return Ok(length);
    }
    Ok(length.map(
        |column: Column| {
            if let Some(widest) = widest_of(&column) {
                Limit::ZfillCharacters.within(widest).map_err(error_of)?;
            }
            Ok(column)
        },
        |_, field| passed(field),
    ))
}

/// The words of what a sample with replacement of more values than the tests ask of Polars takes,
/// for the `parameter` that is held and its bound `most`: `n <= 1000` or `fraction <= 3`.
#[cfg(feature = "test-util")]
fn sample_with_replacement_held(parameter: &str, most: f64) -> String {
    format!(
        "`{parameter} <= {most}` where `with_replacement=True`, in a build of the engine for tests"
    )
}

/// The most values a test asks of a sample with replacement in one count.
#[cfg(feature = "test-util")]
const MOST_SAMPLED_COUNT: f64 = 1_000.0;

/// The largest fraction a test asks of a sample with replacement.
#[cfg(feature = "test-util")]
const MOST_SAMPLED_FRACTION: f64 = 3.0;

/// The last backstop of the tests, which only a build with the `test-util` feature has: refuses a
/// sample with replacement whose `n` writes a value above 1,000 or whose `fraction` writes one
/// above 3.0, or one that is not numeric or is not finite, before the sample is built.
/// `with_replacement` is whether the Boolean is set, where one it cannot read is taken as set.
///
/// Polars draws every value of a sample with replacement at once and refuses no size first, so a
/// path to it that the harness's guards do not read fails here, where the document writes the size.
/// It sees what an expression writes: a numeric literal, anywhere inside it, with a column, the
/// length of the table and the first, last, minimum and maximum value of one passed. Any other node
/// holds the call: a cast, because a cast can change a value's time unit (a literal cast to
/// `Datetime("ms")` and then to `Datetime("ns")` is read by Polars as a thousand times as much),
/// arithmetic, a sum, a slice, a closure, and a literal that is a `Series` or that no numeric value
/// reads. A literal with a dtype is built as a literal and has no cast node. The values of a column
/// are the harness's guard to read; the guard holds every size this check holds, and more. A null
/// literal is not numeric and is passed: Polars draws nothing for it. The product, built without
/// the feature, has no such check and refuses no size.
///
/// # Errors
///
/// A [`BuildError::WrongKind`] at the parameter that is held, with fixed words that name its bound
/// and say nothing of the value: `n <= 1000` for `n` and `fraction <= 3` for `fraction`.
#[cfg(feature = "test-util")]
pub(super) fn sample_with_replacement(
    with_replacement: bool,
    n: Option<&Expr>,
    fraction: Option<&Expr>,
) -> Result<(), BuildError> {
    if !with_replacement {
        return Ok(());
    }
    for (parameter, expression, most) in [
        ("n", n, MOST_SAMPLED_COUNT),
        ("fraction", fraction, MOST_SAMPLED_FRACTION),
    ] {
        if expression.is_some_and(|expression| writes_a_size_past(expression, most)) {
            return Err(BuildError::WrongKind {
                parameter: parameter.into(),
                expected: sample_with_replacement_held(parameter, most).into(),
                found: "a larger size, or one written as a cast or arithmetic".into(),
            });
        }
    }
    Ok(())
}

/// Whether `expression` is more than a size of at most `most`: a node that is not a literal,
/// column, length or first or last value, such as a cast, or a literal that is more than `most`,
/// not finite, or not numeric at all.
#[cfg(feature = "test-util")]
fn writes_a_size_past(expression: &Expr, most: f64) -> bool {
    use polars::prelude::AggExpr;

    expression.into_iter().any(|part| match part {
        Expr::Column(_) | Expr::Len => false,
        Expr::Agg(
            AggExpr::First(_)
            | AggExpr::FirstNonNull(_)
            | AggExpr::Last(_)
            | AggExpr::LastNonNull(_)
            | AggExpr::Min { .. }
            | AggExpr::Max { .. },
        ) => false,
        Expr::Literal(value) => match value.to_any_value() {
            Some(AnyValue::Null) => false,
            Some(value) => value
                .extract::<f64>()
                .is_none_or(|value| !value.is_finite() || value > most),
            None => true,
        },
        _ => true,
    })
}

/// `value`, what `struct.json_encode` writes, held to a check that gives an error where the dtype
/// Polars plans for it holds `Binary` at any depth, on which Polars panics as it writes it, and
/// otherwise gives `value` back as it is.
///
/// Polars asks the check as it plans the expression, where the call stands, and plans the
/// expression the check gives, so the plan holds no function and is the one of Polars' own call.
/// The check reads the planned dtype and no value, and Polars can plan a dtype that does not show
/// the `Binary` of a value. The check does not see such a `Binary`, such as one in
///
/// - a value whose planned dtype has an unknown part, as that of a `coalesce` with a condition of a
///   `Date` and an integer literal without a dtype, whose dtype the walk cannot tell either (#227);
/// - the result of a set method of lists, such as `list.set_union`, whose planned dtype is that of
///   the first list, where the `Binary` is in the second. The walk refuses such a set method.
pub(super) fn without_binary(value: Expr) -> Expr {
    value.pipe_with_dtype(PlanCallback::new(
        |(mut values, dtypes): (Vec<Expr>, Vec<DataType>)| {
            let (Some(value), [dtype]) = (values.pop(), dtypes.as_slice()) else {
                return Err(PolarsError::ComputeError(
                    "the check of `struct.json_encode` reads one value".into(),
                ));
            };
            refuse_binary(dtype)?;
            Ok(value)
        },
    ))
}

/// The error of [`without_binary`] where `dtype` holds `Binary`, in the words of its rule.
fn refuse_binary(dtype: &DataType) -> PolarsResult<()> {
    if dtype.contains_dtype_recursive(&DataType::Binary) {
        return Err(PolarsError::InvalidOperation(
            rule_statement(Rule::JsonEncodeTakesNoBinary).into(),
        ));
    }
    Ok(())
}

/// Whether `error` is, or holds, the error of [`without_binary`].
pub(crate) fn is_of_binary_written_as_json(error: &PolarsError) -> bool {
    error
        .to_string()
        .contains(rule_statement(Rule::JsonEncodeTakesNoBinary))
}

/// Wraps `count`, the number of times `repeat` repeats its value, in a check that ends the
/// execution where the first value of the count is one that Polars' streaming engine cannot cast to
/// a size, which it unwraps and panics on, and passes the count on unchanged otherwise. A count
/// given as a literal is left as it is, for Polars reads and refuses a literal before it resolves
/// the repeat.
pub(super) fn repeat_count(count: Expr) -> Expr {
    if matches!(count, Expr::Literal(_)) {
        return count;
    }
    count.map(
        |column: Column| {
            refuse_unreadable_size(&column)?;
            Ok(column)
        },
        |_, field| passed(field),
    )
}

/// Wraps `count`, the number of values `extend_constant` adds, in a check that ends the execution
/// where the first value of the count is one that Polars does not cast to a count of values, which
/// its streaming engine unwraps and panics on and its in-memory engine refuses with an error, and
/// passes the count on unchanged otherwise. A count given as a literal is left as it is: the walk
/// refuses the ones Polars cannot read, whatever the values are.
pub(super) fn extension_count(count: Expr) -> Expr {
    if matches!(count, Expr::Literal(_)) {
        return count;
    }
    count.map(
        |column: Column| {
            refuse_unreadable_extension(&column)?;
            Ok(column)
        },
        |_, field| passed(field),
    )
}

/// Refuses a column of counts whose first value Polars cannot cast to a `UInt64`, which is how it
/// reads the number of values to add: a null, a value below minus one, a float truncated toward
/// zero, and a string that is not an integer. An empty column is left to Polars.
fn refuse_unreadable_extension(column: &Column) -> PolarsResult<()> {
    let Ok(first) = column.get(0) else {
        return Ok(());
    };
    if first.is_null() {
        return Err(PolarsError::ComputeError(
            "n can not be None for extend_constant.".into(),
        ));
    }
    column.head(Some(1)).strict_cast(&DataType::UInt64)?;
    Ok(())
}

/// Refuses a column of counts whose first value is not a size, in the words of the in-memory
/// engine, which reads the count of a repeat from the first value of a column of integers. An empty
/// column, and a first value that casts to a size, are left to Polars, as is a count of a dtype
/// that is not an integer dtype, which the streaming engine reads where it can: nothing it takes is
/// refused.
fn refuse_unreadable_size(column: &Column) -> PolarsResult<()> {
    let Ok(first) = column.get(0) else {
        return Ok(());
    };
    if first.extract::<usize>().is_some() {
        return Ok(());
    }
    Err(if column.dtype().is_integer() {
        PolarsError::ComputeError(format!("could not parse value '{first}' as a size.").into())
    } else {
        PolarsError::SchemaMismatch(
            format!(
                "expected expression of dtype 'integer', got '{}'",
                column.dtype()
            )
            .into(),
        )
    })
}

/// The field of a column that a check passes on, whose dtype Polars needs to know where it is the
/// dtype of a numeric literal that no dtype is chosen for yet.
fn passed(field: &Field) -> PolarsResult<Field> {
    Ok(Field::new(
        field.name().clone(),
        field.dtype().clone().materialize_unknown(true)?,
    ))
}

/// The widest a column of widths holds, as the integer Polars makes of it, where it holds a
/// positive one: Polars truncates a width that is a float to an integer, so that 65,535.5 is
/// 65,535. A width that is null, negative or not numeric is Polars' to refuse, and one past what a
/// `u64` holds is far past the limit.
fn widest_of(column: &Column) -> Option<u64> {
    let floats = column.cast(&DataType::Float64).ok()?;
    let widest = floats.as_materialized_series().f64().ok()?.max()?;
    if widest.is_nan() || widest <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(widest.floor() as u64)
}

/// The key of a group by that counts its groups that Polars' streaming engine panics on the query
/// plan of the groups for, or `None` where it does not: the first key that is not a scalar where no
/// key reads the input, which is Polars' own analysis of the keys.
///
/// Polars plans the groups by sizing them from a column of the table, and where every key is
/// independent of the input and every aggregate reads none either, as the count of the groups does,
/// the projection has pruned the table to no column and the query plan panics. A key that is a
/// scalar, as a literal or the sum of values is, is planned apart, and so is any key that depends
/// on the input. Whether a key is a scalar is what its expression says of its height against
/// `schema`, the table the step reads: `Expr::meta().is_scalar`. Where Polars cannot say it of a
/// key, the key is not a scalar, so that the group by is refused and Polars is not asked.
pub(crate) fn key_that_panics_a_count_of_groups(keys: &[Expr], schema: &Schema) -> Option<usize> {
    if keys.is_empty() || !keys.iter().all(is_input_independent) {
        return None;
    }
    keys.iter().position(|key| !is_scalar(key, schema))
}

/// Whether `key` depends on the input as Polars' streaming engine takes it to: a column, a selector
/// of columns, the length of the table, a window over the table's rows, a rolling window and a
/// field of a struct that no expression of its own makes are in it.
///
/// The streaming engine does not look into the body of an `eval`, and into the body of a struct
/// evaluation only for a column or the length of the table.
fn is_input_independent(key: &Expr) -> bool {
    reads_no_column(key, false)
}

/// Whether `expression` reads no column of the table, as Polars' streaming engine takes it to,
/// where a window over an expression that is not a column counts as reading none where
/// `windows_read_nothing` is given, and as reading the table's rows where it is not.
fn reads_no_column(expression: &Expr, windows_read_nothing: bool) -> bool {
    let stripped = expression.clone().map_expr(|part| match part {
        Expr::Eval { expr, .. } => Arc::unwrap_or_clone(expr),
        Expr::StructEval {
            expr, evaluation, ..
        } => {
            if evaluation.iter().any(|body| {
                body.into_iter()
                    .any(|part| matches!(part, Expr::Column(_) | Expr::Len))
            }) {
                Expr::Len
            } else {
                Arc::unwrap_or_clone(expr)
            }
        }
        other => other,
    });
    stripped.clone().meta().root_names().is_empty()
        && !stripped.into_iter().any(|part| {
            matches!(
                part,
                Expr::Column(_)
                    | Expr::Selector(_)
                    | Expr::Len
                    | Expr::Rolling { .. }
                    | Expr::Field(_)
            ) || (!windows_read_nothing && matches!(part, Expr::Over { .. }))
        })
}

/// Whether a window is in `expression`.
fn holds_a_window(expression: &Expr) -> bool {
    expression
        .into_iter()
        .any(|part| matches!(part, Expr::Over { .. }))
}

/// Whether a window in `key` aggregates what is not a scalar: its function gives a scalar, as the
/// sum, the first or the maximum of values does, from values that are not a scalar, as those of a
/// range are. Polars gives the window of such a key the scalar once and memory that was never
/// written for the rest of the rows. The window of a literal, and of what is made of it value by
/// value, is sized by its own height and written whole, and so is a window that explodes the groups
/// it aggregates, which gives each key the value of its group once.
fn aggregates_a_non_scalar(key: &Expr, schema: &Schema) -> bool {
    key.into_iter().any(|part| {
        matches!(part, Expr::Over { function, mapping, .. }
            if *mapping != WindowMapping::Explode
                && is_scalar(function, schema)
                && function.into_iter().any(|inner| !is_scalar(inner, schema)))
    })
}

/// Where a window is in a group by that Polars plans without a column of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowIn {
    /// The key of this position among the keys, those given by position first.
    Key(usize),
    /// The condition of this position among the conditions of the `having` calls.
    Condition(usize),
    /// The aggregate of this position among the aggregates of the call that finishes the group by.
    Aggregate(usize),
}

/// The window of a group by that Polars' streaming engine plans without a column of the table, or
/// `None` where it plans one: where no key, condition or aggregate reads a column, one key is not a
/// scalar, and a key holds a window that aggregates what is not a scalar, or a condition or an
/// aggregate holds a window.
///
/// The engine has pruned the table to no column, so the rows of a window are sized from no column:
/// a window in an aggregate or a condition reads out of bounds where the keys make more groups than
/// the table has rows, and ends the process, and a key that is such a window is given the value of
/// the window once and memory that was never written for the rest. A window that reads a column, a
/// column read by any other key, aggregate or condition, or keys that are all scalars, which make
/// one group, give the query plan a table to size the rows from. The rows the table has are not
/// known where the group by is built, so the group by is refused whatever they are. Where Polars
/// cannot say that a key is a scalar, it is not.
pub(crate) fn window_resolved_without_a_column(
    keys: &[Expr],
    conditions: &[Expr],
    aggregates: &[Expr],
    schema: &Schema,
) -> Option<WindowIn> {
    let reads_none = |expression: &Expr| reads_no_column(expression, true);
    if keys.is_empty()
        || !keys.iter().all(reads_none)
        || !conditions.iter().all(reads_none)
        || !aggregates.iter().all(reads_none)
        || keys.iter().all(|key| is_scalar(key, schema))
    {
        return None;
    }
    let first = |expressions: &[Expr]| expressions.iter().position(holds_a_window);
    keys.iter()
        .position(|key| aggregates_a_non_scalar(key, schema))
        .map(WindowIn::Key)
        .or_else(|| first(conditions).map(WindowIn::Condition))
        .or_else(|| first(aggregates).map(WindowIn::Aggregate))
}

/// Whether `key` is a scalar to Polars against the table `schema`, which it may fail to say of an
/// expression it cannot resolve: that is not a scalar.
fn is_scalar(key: &Expr, schema: &Schema) -> bool {
    key.clone().meta().is_scalar(Some(schema)).unwrap_or(false)
}

/// The integer of a literal, where the expression is one integer literal.
fn integer_literal(expression: &Expr) -> Option<i128> {
    let Expr::Literal(value) = expression else {
        return None;
    };
    match value.to_any_value()? {
        AnyValue::Int8(integer) => Some(i128::from(integer)),
        AnyValue::Int16(integer) => Some(i128::from(integer)),
        AnyValue::Int32(integer) => Some(i128::from(integer)),
        AnyValue::Int64(integer) => Some(i128::from(integer)),
        AnyValue::UInt8(integer) => Some(i128::from(integer)),
        AnyValue::UInt16(integer) => Some(i128::from(integer)),
        AnyValue::UInt32(integer) => Some(i128::from(integer)),
        AnyValue::UInt64(integer) => Some(i128::from(integer)),
        _ => None,
    }
}

/// The error of a check, whose first words say what [`exceeded_by`] reads back.
fn error_of(exceeded: LimitExceeded) -> PolarsError {
    PolarsError::ComputeError(format!("{MARKER} [{}]: {exceeded}", exceeded.requested()).into())
}

/// What a call asked for, where `error` is the error of a check, which may be wrapped in the
/// context Polars adds to the error of an expression.
fn exceeded_by(error: &PolarsError) -> Option<LimitExceeded> {
    match error {
        PolarsError::ComputeError(message) => {
            let requested = message
                .strip_prefix(MARKER)?
                .strip_prefix(" [")?
                .split_once("]: ")?
                .0;
            Some(LimitExceeded::new(
                Limit::ZfillCharacters,
                requested.parse().ok()?,
            ))
        }
        PolarsError::Context { error, .. }
        | PolarsError::ExprContext { error, .. }
        | PolarsError::Attached { error, .. } => exceeded_by(error),
        _ => None,
    }
}

/// The error an execution is refused with where `error` is the error of a check, and
/// otherwise the diagnostic of Polars, under the context of the operation that planned or
/// collected. It names no check of a key, as [`without_checks`] says.
pub(crate) fn engine_error(context: &'static str, error: PolarsError) -> EngineError {
    let error = without_checks(error);
    match exceeded_by(&error) {
        Some(exceeded) => EngineError::limit_exceeded(exceeded),
        None => EngineError::with_backend(context, error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::{IntoLazy, NamedFrom, Series, col, df, lit, repeat};

    #[test]
    fn the_error_of_a_check_is_read_back_as_what_the_call_asked_through_the_context_polars_adds() {
        let asked = LimitExceeded::new(Limit::ZfillCharacters, 70_000);
        let error = error_of(asked);
        assert_eq!(exceeded_by(&error), Some(asked));
        let wrapped = PolarsError::Context {
            error: Box::new(error),
            msg: "while evaluating".into(),
        };
        assert_eq!(exceeded_by(&wrapped), Some(asked));
        assert_eq!(
            exceeded_by(&PolarsError::ComputeError("something else".into())),
            None
        );
    }

    /// The table of `rows` strings `s` and the width `w` of each, padded by `length`.
    fn padded(rows: usize, width: i64, length: Expr) -> PolarsResult<polars::prelude::DataFrame> {
        df!("s" => vec!["a"; rows], "w" => vec![width; rows])?
            .lazy()
            .select([col("s").str().zfill(zfill_width(length).expect("a width"))])
            .collect()
    }

    #[test]
    fn a_width_in_a_column_past_what_polars_writes_ends_the_execution_as_the_limit_it_exceeded() {
        let error = padded(3, 70_000, col("w")).expect_err("a width Polars panics on");
        assert_eq!(
            exceeded_by(&error),
            Some(LimitExceeded::new(Limit::ZfillCharacters, 70_000))
        );
        let made = padded(3, 65_535, col("w")).expect("the most Polars writes");
        assert_eq!(made.height(), 3);
    }

    #[test]
    fn a_float_width_is_truncated_to_an_integer_before_it_is_held_to_the_maximum() {
        for (width, refused) in [(65_535.5, false), (65_536.0, true), (65_536.5, true)] {
            let widths = df!("s" => ["a"; 3], "w" => [width; 3]).expect("a table");
            let padded = widths
                .lazy()
                .select([col("s")
                    .str()
                    .zfill(zfill_width(col("w")).expect("a width"))])
                .collect();
            assert_eq!(
                padded
                    .as_ref()
                    .is_err_and(|error| exceeded_by(error).is_some()),
                refused,
                "{width}: {padded:?}"
            );
        }
    }

    #[test]
    fn a_literal_width_past_what_polars_writes_is_refused_where_the_call_is_built() {
        for width in [65_536_i64, i64::MAX] {
            let Err(BuildError::OverLimit {
                parameter,
                exceeded,
            }) = zfill_width(lit(width))
            else {
                panic!("{width} is refused");
            };
            assert_eq!(parameter, "length");
            assert_eq!(
                exceeded,
                LimitExceeded::new(Limit::ZfillCharacters, width as u64)
            );
        }
        assert!(zfill_width(lit(65_535_i64)).is_ok());
        assert!(zfill_width(lit(-1_i64)).is_ok());
    }

    #[test]
    fn a_check_gives_what_polars_gives_of_an_empty_table_and_of_no_group() {
        // The same call with and without the check, over rows and over an empty table, in a select
        // and where a group by evaluates it for each group, of which a table of no rows makes
        // none.
        let with = |checked: bool, rows: usize, grouped: bool| {
            let length = if checked {
                zfill_width(lit(2_i64) * lit(3_i64)).expect("a width")
            } else {
                lit(2_i64) * lit(3_i64)
            };
            let table = df!(
                "s" => vec!["a"; rows],
                "k" => vec!["x"; rows]
            )
            .expect("a table")
            .lazy();
            let padded = col("s").str().zfill(length);
            if grouped {
                table.group_by([col("k")]).agg([padded.first()]).collect()
            } else {
                table.select([padded]).collect()
            }
            .expect("Polars takes the call")
        };
        for rows in [0, 3] {
            for grouped in [false, true] {
                let (checked, plain) = (with(true, rows, grouped), with(false, rows, grouped));
                assert!(
                    checked.equals_missing(&plain),
                    "{rows} rows, grouped {grouped}: {checked:?} is not {plain:?}"
                );
            }
        }
    }

    /// The table of `rows` of the counts `counts` holds, repeated by the first of them.
    fn repeated(counts: Series, rows: usize) -> PolarsResult<polars::prelude::DataFrame> {
        let table = polars::prelude::DataFrame::new(rows, vec![counts.head(Some(rows)).into()])?;
        table
            .lazy()
            .select([repeat(lit(1), repeat_count(col("n").first()))])
            .collect()
    }

    #[test]
    fn a_count_in_a_column_that_is_null_or_negative_is_refused_in_the_words_of_polars() {
        let count = |values: Series| Series::new("n".into(), values);
        for (counts, words) in [
            (
                count(Series::new("".into(), [-1_i64; 3])),
                "could not parse value '-1' as a size.",
            ),
            (
                count(Series::new("".into(), [None::<i64>; 3])),
                "could not parse value 'null' as a size.",
            ),
            (
                count(Series::new("".into(), [-1.0_f64; 3])),
                "expected expression of dtype 'integer', got 'f64'",
            ),
        ] {
            let error = repeated(counts, 3).expect_err("a count Polars panics on");
            assert!(error.to_string().contains(words), "{error}");
        }
        // A table of no rows has no first value, which Polars' streaming engine reads as a null.
        let error = repeated(Series::new("n".into(), [3_i64; 3]), 0)
            .expect_err("the first value of no rows is null");
        assert!(error.to_string().contains("'null' as a size"), "{error}");
    }

    #[test]
    fn a_count_polars_takes_is_given_on_to_it_whatever_its_dtype() {
        for (counts, made) in [
            (Series::new("n".into(), [3_i64; 3]), 3),
            (Series::new("n".into(), [0_i64; 3]), 0),
            (Series::new("n".into(), [3.0_f64; 3]), 3),
        ] {
            let rows = repeated(counts, 3).expect("a count Polars takes").height();
            assert_eq!(rows, made);
        }
    }

    #[test]
    fn a_literal_count_is_left_to_polars_as_it_is() {
        assert!(matches!(repeat_count(lit(-1_i64)), Expr::Literal(_)));
        assert!(matches!(repeat_count(lit(3_i64)), Expr::Literal(_)));
    }

    /// The keys written as a document's calls build them, and what Polars' own analysis says of
    /// each.
    fn key_of(shape: &str) -> Expr {
        use polars::prelude::{DataType, Series, int_range, when};
        let range = || int_range(lit(0), lit(3), 1, DataType::Int64);
        let items = || lit(Series::new("items".into(), [1_i64, 2, 3]));
        match shape {
            "lit" => lit(1),
            "range" => range(),
            "a sum of literals" => lit(1) + lit(2),
            "the sum of a range" => range().sum(),
            "a literal looked up in the range imploded" => {
                lit(1).is_in(range().implode(false), false)
            }
            "a literal clipped by a range" => lit(1).clip(lit(0), range()),
            "a literal's head" => lit(1).head(Some(1)),
            "a condition of literals" => when(lit(true)).then(lit(1)).otherwise(lit(2)),
            "the sum of a condition of literals" => {
                when(lit(true)).then(lit(1)).otherwise(lit(2)).sum()
            }
            "a condition of a range" => when(lit(true)).then(range()).otherwise(lit(2)),
            "a cast literal" => lit(1).cast(DataType::String),
            "a column" => col("a"),
            "a column and a range" => col("a") + range(),
            "all the columns" => Expr::from(polars::prelude::all()),
            "the rows" => polars::prelude::len(),
            "a literal over a literal" => lit(1).over([lit(2)]).unwrap(),
            "a literal over a range" => lit(1).over([range()]).unwrap(),
            "the sum of a range over a literal" => range().sum().over([lit(2)]).unwrap(),
            "the running sum of a literal over a literal" => {
                lit(1).cum_sum(false).over([lit(2)]).unwrap()
            }
            "the head of a literal over a literal" => lit(1).head(Some(1)).over([lit(2)]).unwrap(),
            "a literal joined over a literal" => lit(1)
                .over_with_options(Some([lit(2)]), None, polars::prelude::WindowMapping::Join)
                .unwrap(),
            "the value counts of a literal unnested" => lit(1)
                .value_counts(false, false, "count", false)
                .struct_()
                .field_by_name("*"),
            "the value counts of a range unnested" => range()
                .value_counts(false, false, "count", false)
                .struct_()
                .field_by_name("*"),
            "a connected list" => items(),
            "a literal looked up in a connected list" => lit(1).is_in(items().implode(true), false),
            other => panic!("no key {other}"),
        }
    }

    #[test]
    fn the_key_that_makes_polars_panic_a_count_of_groups_is_the_one_that_is_no_scalar() {
        for (shapes, panics) in [
            (vec!["lit"], false),
            (vec!["a sum of literals"], false),
            (vec!["the sum of a range"], false),
            (vec!["a literal looked up in the range imploded"], false),
            (vec!["a cast literal"], false),
            (vec!["a condition of literals"], false),
            (vec!["the sum of a condition of literals"], false),
            (vec!["range"], true),
            (vec!["a literal clipped by a range"], true),
            (vec!["a literal's head"], true),
            (vec!["a condition of a range"], true),
            (vec!["lit", "range"], true),
            // A connected list is read as a literal of its values, a series of three, and looked
            // up as one list.
            (vec!["a connected list"], true),
            (vec!["a literal looked up in a connected list"], false),
            // A window is planned from the table's rows, whatever it holds, so is a key that reads
            // the input; Polars does not plan the groups apart, and does not panic on them.
            (vec!["a literal over a literal"], false),
            (vec!["a literal over a range"], false),
            (vec!["the sum of a range over a literal"], false),
            (vec!["the running sum of a literal over a literal"], false),
            (vec!["the head of a literal over a literal"], false),
            (vec!["a literal joined over a literal"], false),
            // Polars cannot say of a struct it unnests how many values it holds without the table
            // the struct is made against, so such a key is not a scalar.
            (vec!["the value counts of a literal unnested"], true),
            (vec!["the value counts of a range unnested"], true),
            // A key that reads a column, or the rows, is planned from the input.
            (vec!["a column"], false),
            (vec!["a column and a range"], false),
            (vec!["range", "a column"], false),
            (vec!["all the columns"], false),
            (vec!["the rows"], false),
        ] {
            let keys: Vec<Expr> = shapes.iter().map(|shape| key_of(shape)).collect();
            let schema = Schema::from_iter([Field::new("a".into(), DataType::Int64)]);
            assert_eq!(
                key_that_panics_a_count_of_groups(&keys, &schema).is_some(),
                panics,
                "{shapes:?}"
            );
        }
    }

    /// The parameter and the words of what it takes where the check holds a sample with
    /// replacement given `n` and `fraction`, and `None` where it does not.
    fn held_at(n: Option<Expr>, fraction: Option<Expr>) -> Option<(String, String)> {
        match sample_with_replacement(true, n.as_ref(), fraction.as_ref()) {
            Ok(()) => None,
            Err(BuildError::WrongKind {
                parameter,
                expected,
                ..
            }) => Some((parameter.to_string(), expected.to_string())),
            Err(other) => panic!("another refusal: {other:?}"),
        }
    }

    /// Whether the check holds a sample with replacement given `n` and `fraction`.
    fn held(n: Option<Expr>, fraction: Option<Expr>) -> bool {
        held_at(n, fraction).is_some()
    }

    #[test]
    fn the_bound_of_a_sample_with_replacement_names_the_parameter_that_is_held() {
        assert_eq!(
            held_at(Some(lit(1_001_i64)), None),
            Some((
                "n".to_owned(),
                "`n <= 1000` where `with_replacement=True`, in a build of the engine for tests"
                    .to_owned()
            ))
        );
        assert_eq!(
            held_at(None, Some(lit(3.5_f64))),
            Some((
                "fraction".to_owned(),
                "`fraction <= 3` where `with_replacement=True`, in a build of the engine for tests"
                    .to_owned()
            ))
        );
    }

    #[test]
    fn a_sample_with_replacement_of_more_than_a_thousand_values_or_a_fraction_above_3_is_held() {
        assert!(held(Some(lit(1_001_i64)), None));
        assert!(held(None, Some(lit(3.5_f64))));
        assert!(!held(Some(lit(1_000_i64)), None));
        assert!(!held(None, Some(lit(3.0_f64))));
        assert!(!held(Some(lit(1_i64)), Some(lit(0.5_f64))));
        // The words are fixed and say nothing of the value.
        let error = sample_with_replacement(true, Some(&lit(1_001_i64)), None)
            .expect_err("a size past what the tests ask");
        assert!(!error.to_string().contains("1001"), "{error}");
    }

    #[test]
    fn the_same_sizes_without_replacement_are_built() {
        for (n, fraction) in [
            (lit(1_001_i64), lit(3.5_f64)),
            (lit(1_000_i64), lit(3.0_f64)),
        ] {
            assert!(sample_with_replacement(false, Some(&n), Some(&fraction)).is_ok());
        }
        assert!(sample_with_replacement(false, Some(&lit(f64::NAN)), None).is_ok());
    }

    #[test]
    fn a_value_that_is_not_finite_or_is_past_the_bound_inside_a_cast_or_a_sum_is_held() {
        assert!(held(Some(lit(f64::INFINITY)), None));
        assert!(held(None, Some(lit(f64::NAN))));
        assert!(held(Some(lit("1001")), None));
        assert!(!held(Some(lit("1000")), None));
        assert!(held(Some(lit("many")), None));
        assert!(held(
            Some(lit(1_001_i64).cast(polars::prelude::DataType::Int32)),
            None
        ));
        assert!(held(Some(lit(1_001_i64) + lit(1_i64)), None));
        // Each literal is within the bound and what they make is not, so a calculation is held.
        assert!(held(Some(lit(600_i64) + lit(600_i64)), None));
        assert!(held(
            Some(lit(1_000_i64) * lit(1_000_i64) * lit(1_000_i64)),
            None
        ));
        assert!(held(None, Some(lit(2.0_f64) * lit(2.0_f64))));
    }

    #[test]
    fn a_closure_a_sum_a_slice_and_a_series_are_held_and_a_column_a_length_and_ends_are_built() {
        let closure = col("a").map(Ok, |_, field| Ok(field.clone()));
        assert!(held(Some(closure), None));
        assert!(held(Some(col("a").sum()), None));
        assert!(held(Some(col("a").head(Some(1))), None));
        assert!(held(Some(lit(Series::new("s".into(), [1_i64, 2]))), None));
        assert!(!held(Some(col("a")), Some(col("b"))));
        assert!(!held(Some(polars::prelude::len()), None));
        assert!(!held(Some(col("a").first()), None));
        assert!(!held(Some(col("a").last()), None));
        assert!(!held(Some(col("a").min()), None));
        assert!(!held(Some(col("a").max()), None));
    }

    #[test]
    fn a_literal_of_each_dtype_the_guard_reads_is_built_where_its_size_is_within_what_it_reads() {
        use polars::prelude::{DataType, LiteralValue, NamedFrom, Scalar, TimeUnit};
        let dtypes = [
            DataType::Int8,
            DataType::Int16,
            DataType::Int32,
            DataType::Int64,
            DataType::Int128,
            DataType::UInt8,
            DataType::UInt16,
            DataType::UInt32,
            DataType::UInt64,
            DataType::UInt128,
            DataType::Float16,
            DataType::Float32,
            DataType::Float64,
            DataType::Boolean,
            DataType::Date,
            DataType::Time,
            DataType::Datetime(TimeUnit::Milliseconds, None),
            DataType::Datetime(TimeUnit::Nanoseconds, None),
            DataType::Duration(TimeUnit::Microseconds),
        ];
        for dtype in dtypes {
            for integer in [3_i64, 0] {
                let series = Series::new("literal".into(), [integer])
                    .strict_cast(&dtype)
                    .expect("an integer of the dtype");
                let scalar = Scalar::new(
                    series.dtype().clone(),
                    series.get(0).expect("a value").into_static(),
                );
                let size = Expr::Literal(LiteralValue::Scalar(scalar));
                assert!(!held(Some(size.clone()), None), "n {integer} as {dtype}");
                assert!(!held(None, Some(size)), "fraction {integer} as {dtype}");
            }
            // The guard reads an `n` of 16 and a `fraction` of 3 at the most.
            let series = Series::new("literal".into(), [16_i64])
                .strict_cast(&dtype)
                .expect("an integer of the dtype");
            let scalar = Scalar::new(
                series.dtype().clone(),
                series.get(0).expect("a value").into_static(),
            );
            assert!(
                !held(Some(Expr::Literal(LiteralValue::Scalar(scalar))), None),
                "n 16 as {dtype}"
            );
        }
        // A Boolean and a null literal, a float, and the length and the ends of a column.
        assert!(!held(Some(lit(true)), None));
        assert!(!held(Some(lit(polars::prelude::Null {})), None));
        assert!(!held(Some(lit(16.0_f64)), Some(lit(3.0_f64))));
        assert!(!held(Some(polars::prelude::len()), Some(col("a").max())));
        assert!(!held(Some(col("a").min()), Some(col("a").last())));
    }

    #[test]
    fn a_cast_anywhere_in_a_size_is_held() {
        use polars::prelude::{DataType, TimeUnit};
        // A cast of a literal, of a cast, which changes the time unit of a value, and of a column.
        assert!(held(Some(lit(4_i64).cast(DataType::Int32)), None));
        assert!(held(
            Some(
                lit(1_000_i64)
                    .cast(DataType::Datetime(TimeUnit::Milliseconds, None))
                    .cast(DataType::Datetime(TimeUnit::Nanoseconds, None))
            ),
            None
        ));
        assert!(held(Some(col("a").cast(DataType::Float64)), None));
        assert!(held(None, Some(col("a").first().cast(DataType::Float64))));
        assert!(held(None, Some(lit(0.5_f64).cast(DataType::Float32))));
        // A literal with a dtype is a literal and not a cast of one.
        assert!(!held(
            Some(Expr::Literal(polars::prelude::LiteralValue::Scalar(
                polars::prelude::Scalar::new(DataType::Int8, AnyValue::Int8(4))
            ))),
            None
        ));
    }

    #[test]
    fn a_duration_of_1_a_float32_and_a_null_literal_are_built() {
        use polars::prelude::{LiteralValue, Null};
        let one = Expr::Literal(LiteralValue::Scalar(polars::prelude::Scalar::new(
            polars::prelude::DataType::Duration(polars::prelude::TimeUnit::Microseconds),
            AnyValue::Duration(1, polars::prelude::TimeUnit::Microseconds),
        )));
        assert!(!held(Some(one), None));
        assert!(!held(None, Some(lit(0.5_f32))));
        assert!(!held(Some(lit(Null {})), None));
        assert!(!held(None, Some(lit(Null {}))));
    }
}
