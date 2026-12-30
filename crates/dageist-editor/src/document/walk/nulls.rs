//! Where a null reaches an expression, and the comparisons and aggregates that Polars
//! folds or evaluates.

use super::counts::{
    is_an_aggregation, is_counting, operands, reads_a_column_in_its_body, wholly_scalar,
};
use super::integers::{holds_a_replacement_of_columns, is_a_negative_integer};
use super::selection::is_a_selection;
use super::windows::is_rolling;
use crate::document::model::{admitted_entry, checked_call, checked_expression};
use dageist_catalog::Comparison;
use dageist_catalog::binning::bins_by_the_data;
use dageist_engine_contract::{Call, Dtype, Expression, Root, Schema, Value};

/// Whether `method` is a comparison, which with a null literal gives a null. `is_between` is two:
/// the value compared with each of its bounds, so a bound that is a null literal with no dtype is a
/// comparison with one. A null bound of a dtype is one Polars folds for some dtypes of what it
/// bounds and not for others, which the document does not decide, so it is left to a limit.
/// `eq_missing` and `ne_missing` are not comparisons: they take a null as a value.
fn is_a_comparison(method: &Call) -> bool {
    is_a_comparison_of_its_receiver(method)
        || (method.entry_id() == "Expr.is_between"
            && operands(method)
                .into_iter()
                .any(is_a_null_literal_without_dtype))
}

/// Whether an expression is a null literal and no more, which is given no dtype.
pub(super) fn is_a_null_literal_without_dtype(expression: &Expression) -> bool {
    is_a_null(expression)
        && matches!(expression.root(), Root::Call(root) if root.argument("dtype").is_none())
}

/// Whether `method` compares what it follows with what it is given, so that a null literal it
/// follows, and not only one it is given, gives a null: the six comparisons do, and `is_between`,
/// which compares each of its bounds with what it follows, does not.
fn is_a_comparison_of_its_receiver(method: &Call) -> bool {
    Comparison::of_entry(method.entry_id()).is_some()
}

/// Whether `method` is the expression it follows, as `and_` and `or_` are where they are given no
/// operand: Polars does not make a node of the call, so what comes after it meets what comes
/// before it.
fn is_the_expression_it_follows(method: &Call) -> bool {
    matches!(method.entry_id(), "Expr.and_" | "Expr.or_")
        && match method.argument("others") {
            None => true,
            Some(Value::List(items)) => items.is_empty(),
            Some(_) => false,
        }
}

/// Whether the calls of `expression` before the method `at` leave its root as it was, for
/// Polars does not make a node of a call that is the expression it follows, and simplifies a not of
/// a not away: the method `at` is then the first it meets after the root.
pub(super) fn follows_the_root(expression: &Expression, at: usize) -> bool {
    let mut nots = 0_usize;
    for method in &expression.methods()[..at] {
        if method.entry_id() == "Expr.not_" {
            nots += 1;
        } else if !is_the_expression_it_follows(method) {
            return false;
        }
    }
    nots.is_multiple_of(2)
}

/// The calls of an expression: its root call, then its methods.
fn calls_of(expression: &Expression) -> impl Iterator<Item = &Call> {
    std::iter::once(expression.root())
        .filter_map(|root| match root {
            Root::Call(call) => Some(call),
            Root::Input(_) | Root::Hole => None,
        })
        .chain(expression.methods())
}

/// Whether an expression holds, at any depth, a comparison with a null literal:
/// one given to it, or one at the root that it follows. Polars folds it into a null.
fn folds_a_null(expression: &Expression) -> bool {
    let from_a_null = root_is_a_null(expression);
    expression.methods().iter().enumerate().any(|(at, method)| {
        (is_a_comparison_of_its_receiver(method) && from_a_null && follows_the_root(expression, at))
            || (is_a_comparison(method) && operands(method).into_iter().any(is_a_null))
    }) || calls_of(expression).any(|call| operands(call).into_iter().any(folds_a_null))
}

/// Whether a null fold is in the first `upto` calls of an expression, or in what
/// they are given.
fn folds_a_null_before(expression: &Expression, upto: usize) -> bool {
    let from_a_null = root_is_a_null(expression);
    let methods = &expression.methods()[..upto];
    methods.iter().enumerate().any(|(at, method)| {
        (is_a_comparison_of_its_receiver(method) && from_a_null && follows_the_root(expression, at))
            || (is_a_comparison(method) && operands(method).into_iter().any(is_a_null))
    }) || calls_of(expression)
        .take(upto + 1)
        .any(|call| operands(call).into_iter().any(folds_a_null))
}

/// Whether the comparison `at` of an expression is one that a null reaches:
/// Polars folds it into a null. It is reached where it is given a null or what
/// folds into one, follows a fold, or has a null literal as its root. What Polars folds
/// depends on dtypes, so any fold that can reach a comparison counts.
fn is_reached_by_a_null(expression: &Expression, at: usize) -> bool {
    is_a_comparison(&expression.methods()[at])
        && (operands(&expression.methods()[at])
            .into_iter()
            .any(|operand| is_a_null(operand) || folds_a_null(operand))
            || (is_a_comparison_of_its_receiver(&expression.methods()[at])
                && root_is_a_null(expression)
                && follows_the_root(expression, at))
            || folds_a_null_before(expression, at))
}

/// Whether `method` gives the least or the greatest value a dtype holds, which Polars resolves to a
/// literal of that dtype at schema resolution: the value it follows is read for its dtype alone.
fn is_a_bound(method: &Call) -> bool {
    matches!(method.entry_id(), "Expr.lower_bound" | "Expr.upper_bound")
}

/// Whether an expression holds an aggregate that Polars evaluates. See
/// [`holds_what_polars_evaluates`]. Where a join's key is judged elementwise a subtraction with a
/// null drops no aggregate: the key `k != f.len() - null` is not elementwise.
fn holds_an_aggregate(expression: &Expression) -> bool {
    holds_what_polars_evaluates(expression, &is_an_aggregation)
}

/// Whether an expression holds a call that `is_held` says yes to and that Polars evaluates, at any
/// depth. A comparison that a null reaches is a null. The first of them drops what it follows and
/// is given where that is a scalar or literals alone, and the comparisons after it compare a
/// null, so they drop only what they are given where it is a scalar or literals alone, except
/// one that is given a null, which drops what it follows too where that is a scalar or literals
/// alone: what comes before the last that does is not evaluated. Any other side is evaluated,
/// and what it holds counts.
pub(super) fn holds_what_polars_evaluates(
    expression: &Expression,
    is_held: &dyn Fn(&Call) -> bool,
) -> bool {
    // Polars folds a literal gathered into a list into a literal, which is no aggregate of the key
    // where it stands: `a.is_in(lit(1).implode())` is elementwise, as is a literal gathered again
    // and one that is cast first. It does not fold what another method made of the literal first,
    // as `lit(1).abs().implode()`, which is one.
    let folded: Vec<&Call> = match expression.root() {
        Root::Call(root) if root.entry_id() == "polars.lit" => {
            let leading: Vec<&Call> = expression
                .methods()
                .iter()
                .take_while(|method| matches!(method.entry_id(), "Expr.cast" | "Expr.implode"))
                .collect();
            if leading
                .iter()
                .any(|method| method.entry_id() == "Expr.implode")
            {
                leading
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    let evaluated = |call: &Call| {
        (is_held(call) && !folded.iter().any(|gathered| std::ptr::eq(*gathered, call)))
            || operands(call)
                .into_iter()
                .any(|operand| holds_what_polars_evaluates(operand, is_held))
    };
    let root = match expression.root() {
        Root::Call(call) => Some(call),
        Root::Input(_) | Root::Hole => None,
    };
    let methods = expression.methods();
    let Some(first) = (0..methods.len()).find(|at| is_reached_by_a_null(expression, *at)) else {
        // What gives the least or the greatest value of a dtype is a literal at schema resolution,
        // and drops what it follows: it is no aggregate, and no call before it is evaluated.
        return match methods.iter().rposition(is_a_bound) {
            Some(bound) => methods[bound + 1..].iter().any(evaluated),
            None => root.into_iter().chain(methods).any(evaluated),
        };
    };
    // A comparison that is given a null drops what it follows where that is a
    // scalar or literals alone, as the first fold does, so what a later one drops
    // is not evaluated either: the last of them that does is where the key is
    // judged from.
    let first = (first..methods.len())
        .rev()
        .find(|at| {
            is_a_comparison(&methods[*at])
                && operands(&methods[*at]).into_iter().any(is_a_null)
                && wholly_scalar(expression, *at, true)
        })
        .unwrap_or(first);
    // What the first comparison follows is the root and the methods before it,
    // dropped as a whole where they are a scalar or literals alone.
    let followed = !wholly_scalar(expression, first, true)
        && root.into_iter().chain(&methods[..first]).any(evaluated);
    // What a comparison that a null reaches is given is dropped where it is a
    // scalar or literals alone, and what is not reached is evaluated.
    let after = methods[first..].iter().enumerate().any(|(at, method)| {
        if is_reached_by_a_null(expression, first + at) {
            // An interval with a null bound is folded whole, so what its other bound holds is
            // not met. A comparison evaluates an operand that is not a scalar.
            method.entry_id() != "Expr.is_between"
                && operands(method).into_iter().any(|operand| {
                    !wholly_scalar(operand, operand.methods().len(), true)
                        && holds_what_polars_evaluates(operand, is_held)
                })
        } else {
            evaluated(method)
        }
    });
    followed || after
}

/// Whether an expression reads a column: its root is one, or a call in it is
/// given an expression that does.
pub(super) fn reads_a_column(expression: &Expression) -> bool {
    let calls = std::iter::once(expression.root())
        .filter_map(|root| match root {
            Root::Call(call) => Some(call),
            Root::Input(_) | Root::Hole => None,
        })
        .chain(expression.methods());
    matches!(
        expression.root(),
        Root::Call(root) if is_a_selection(root)
    ) || calls.into_iter().any(|call| {
        reads_a_column_in_its_body(call) || operands(call).into_iter().any(reads_a_column)
    })
}

/// Whether an expression is a null literal and no more, as it is where only calls that leave it
/// as it was come after it: calls that are the expression they follow, and nots that undo each
/// other.
pub(super) fn is_a_null(expression: &Expression) -> bool {
    follows_the_root(expression, expression.methods().len()) && root_is_a_null(expression)
}

/// Whether a call gives a null where it follows one: it takes one of the values, or all of them in
/// order.
pub(super) fn keeps_a_null(method: &Call) -> bool {
    matches!(
        method.entry_id(),
        "Expr.first"
            | "Expr.item"
            | "Expr.last"
            | "Expr.max"
            | "Expr.min"
            | "Expr.mean"
            | "Expr.median"
            | "Expr.quantile"
            | "Expr.approx_quantile"
            | "Expr.std"
            | "Expr.var"
            | "Expr.skew"
            | "Expr.kurtosis"
            | "Expr.nan_min"
            | "Expr.nan_max"
            | "Expr.sort"
            | "Expr.reverse"
            | "Expr.diff"
    )
}

/// Whether the root of an expression is a function that makes a `Date`, a `Datetime` or a `Time`
/// of parts, one of which is a null literal: the value is a null.
pub(super) fn root_is_a_temporal_with_a_null_part(expression: &Expression) -> bool {
    matches!(
        expression.root(),
        Root::Call(root)
            if matches!(root.entry_id(), "polars.date" | "polars.datetime" | "polars.time")
                && operands(root).into_iter().any(is_a_null)
    )
}

/// Whether the root of an expression is a null literal.
pub(super) fn root_is_a_null(expression: &Expression) -> bool {
    matches!(
        expression.root(),
        Root::Call(root)
            if root.entry_id() == "polars.lit"
                && matches!(root.argument("value"), Some(Value::Boolean(None)))
    )
}

/// Whether an expression holds, at any depth, a comparison of a null literal
/// with what reads a column and is not a scalar. Polars decides the comparison
/// while it coerces the types, and leaves a null repeated to the length of what is compared, which
/// is not elementwise, where that is many values, and the null alone where it is a scalar. A
/// comparison with what an earlier one decided is left to a limit: what Polars does with it
/// depends on dtypes that the document does not decide.
fn holds_a_null_comparison(expression: &Expression) -> bool {
    let root = match expression.root() {
        Root::Call(call) => Some(call),
        Root::Input(_) | Root::Hole => None,
    };
    let mut reads = matches!(
        root,
        Some(root) if is_a_selection(root)
    ) || root.is_some_and(|root| operands(root).into_iter().any(reads_a_column));
    // A comparison with a null that follows a scalar or literals alone folds into a null and
    // drops what it follows, the calls before it and what they are given, unevaluated: a
    // comparison of a column with a null among them is not one Polars meets.
    let dropped = expression
        .methods()
        .iter()
        .enumerate()
        .filter(|(at, method)| {
            is_a_comparison(method)
                && (operands(method).into_iter().any(is_a_null)
                    || (is_a_comparison_of_its_receiver(method)
                        && root_is_a_null(expression)
                        && follows_the_root(expression, *at)))
                && wholly_scalar(expression, *at, true)
        })
        .map(|(at, _)| at + usize::from(root.is_some()))
        .max()
        .unwrap_or(0);
    for (at, method) in expression.methods().iter().enumerate() {
        // What a later fold drops is not met, so the comparisons before the last of them, which
        // are among the calls it drops, are not asked about.
        if at + usize::from(root.is_some()) < dropped {
            reads |= operands(method).into_iter().any(reads_a_column);
            continue;
        }
        if is_a_comparison(method) {
            let given = operands(method);
            let null_given = given.iter().any(|operand| is_a_null(operand));
            let column_given = given.iter().any(|operand| {
                reads_a_column(operand) && !wholly_scalar(operand, operand.methods().len(), true)
            });
            let column_before = reads && !wholly_scalar(expression, at, true);
            let null_root = is_a_comparison_of_its_receiver(method)
                && follows_the_root(expression, at)
                && root_is_a_null(expression);
            if (null_given && column_before) || (null_root && column_given) {
                return true;
            }
        }
        reads |= operands(method).into_iter().any(reads_a_column);
    }
    // A comparison with a null is a null whatever it is given, so what it is given that is a
    // scalar or literals alone is not evaluated either, and a comparison of a column with a null
    // in it is not one Polars meets.
    let folds = |at: usize, method: &Call| {
        is_a_comparison(method)
            && (operands(method).into_iter().any(is_a_null)
                || (is_a_comparison_of_its_receiver(method)
                    && root_is_a_null(expression)
                    && follows_the_root(expression, at)))
    };
    root.into_iter()
        .map(|call| (call, false))
        .chain(
            expression
                .methods()
                .iter()
                .enumerate()
                .map(|(at, method)| (method, folds(at, method))),
        )
        .skip(dropped)
        .any(|(call, folded)| {
            operands(call)
                .into_iter()
                .filter(|operand| {
                    !(folded && wholly_scalar(operand, operand.methods().len(), true))
                })
                .any(holds_a_null_comparison)
        })
}

/// What the walk found of the comparisons of missing values with a numeric literal that a key
/// holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Comparisons {
    /// Each is one the walk could judge, by the dtype of what is compared, or there is none.
    AllJudged,
    /// Some is one Polars may decide by a dtype that the walk does not follow: Polars may have
    /// replaced it by a constant that hides what it is given, so the rest of the key is not judged
    /// as it would be.
    SomeUndecided,
}

/// Whether a key is not elementwise, as Polars takes it: it holds an aggregate
/// beside what is not a scalar, or a column compared with a null. A key that is
/// wholly a scalar is the whole key, which the tables measured, and Polars
/// allows it. It takes the null literal beside a column as elementwise, and an
/// aggregate as not. The second expression is the key with each column of the dtype Null made the
/// null literal, which only the comparison with a null reads.
pub(super) fn is_not_elementwise(
    key: &Expression,
    with_nulls_for_null_columns: &Expression,
    comparisons: Comparisons,
) -> bool {
    !wholly_scalar(key, key.methods().len(), true)
        && !holds_a_comparison_that_polars_may_fold(key)
        && comparisons == Comparisons::AllJudged
        && (holds_an_aggregate(key)
            || holds_what_polars_evaluates(key, &is_counting)
            || holds_what_polars_evaluates(key, &is_rolling)
            || holds_what_polars_evaluates(key, &is_cumulative)
            || holds_what_polars_evaluates(key, &bins_by_the_data)
            || holds_a_null_comparison(with_nulls_for_null_columns)
            || holds_a_replacement_of_columns(key))
}

/// Whether the call is `cumulative_eval`, which reads the values before each of its rows.
fn is_cumulative(call: &Call) -> bool {
    call.entry_id() == "Expr.cumulative_eval"
}

/// `expression` with each column of the dtype Null made a literal, which reads no column, in the
/// calls it holds and what they are given: every value of such a column is a null, so what Polars
/// compares it with a null or with a column leaves no value of it to be replaced. `None` when
/// there is no such column in it, or an expression cannot be rebuilt.
pub(super) fn with_null_columns_as_literals(
    expression: &Expression,
    schema: &Schema,
) -> Option<Expression> {
    fn value_of(value: &Value, schema: &Schema, changed: &mut bool) -> Option<Value> {
        Some(match value {
            Value::Expression(inside) => Value::Expression(expression_of(inside, schema, changed)?),
            Value::List(items) => Value::List(
                items
                    .iter()
                    .map(|item| value_of(item, schema, changed))
                    .collect::<Option<Vec<_>>>()?,
            ),
            Value::Pairs(pairs) => Value::Pairs(
                pairs
                    .iter()
                    .map(|(key, entry)| {
                        Some((
                            value_of(key, schema, changed)?,
                            value_of(entry, schema, changed)?,
                        ))
                    })
                    .collect::<Option<Vec<_>>>()?,
            ),
            other => other.clone(),
        })
    }
    fn call_of(call: &Call, schema: &Schema, changed: &mut bool) -> Option<Call> {
        if call.entry_id() == "polars.col"
            && let Some(Value::Columns(names)) = call.argument("name")
            && let [name] = names.as_slice()
            && schema
                .get(name)
                .is_some_and(|dtype| matches!(dtype, Dtype::Null))
        {
            *changed = true;
            return checked_call(
                dageist_catalog::entry("polars.lit")?,
                [("value", Value::Integer(1))],
            )
            .ok();
        }
        let given = call
            .arguments()
            .iter()
            .map(|given| Some((given.parameter(), value_of(given.value(), schema, changed)?)))
            .collect::<Option<Vec<_>>>()?;
        checked_call(admitted_entry(call), given).ok()
    }
    fn expression_of(
        expression: &Expression,
        schema: &Schema,
        changed: &mut bool,
    ) -> Option<Expression> {
        let root = match expression.root() {
            Root::Call(call) => Root::Call(call_of(call, schema, changed)?),
            other => other.clone(),
        };
        let methods = expression
            .methods()
            .iter()
            .map(|method| call_of(method, schema, changed))
            .collect::<Option<Vec<_>>>()?;
        checked_expression(root, methods).ok()
    }
    let mut changed = false;
    let rebuilt = expression_of(expression, schema, &mut changed)?;
    changed.then_some(rebuilt)
}

/// Whether an expression holds, at any depth, an interval that Polars may decide while it coerces
/// the types: one with a null bound of a dtype, which it decides for some dtypes of what it bounds
/// and not for others, or with a negative integer as a bound, which it decides at once where
/// what it bounds is unsigned, as a count is, and keeps where it is not. What it leaves of a
/// decided interval is a constant, which is a scalar where what is bounded is, and a constant
/// repeated to the length of what is bounded where that is many values. The document does not
/// decide which dtype it is, so the key that holds one is judged to be a scalar that is taken
/// whole, and a limit of the fuzz tests holds the rest. A comparison of missing values with a
/// numeric literal that some dtype cannot hold is found as the walk follows the expression, which
/// knows what is compared.
fn holds_a_comparison_that_polars_may_fold(expression: &Expression) -> bool {
    calls_of(expression).any(|call| {
        (call.entry_id() == "Expr.is_between" && operands(call).into_iter().any(|operand| {
            (is_a_null(operand)
                && matches!(operand.root(), Root::Call(root) if root.argument("dtype").is_some()))
                || is_a_negative_integer(operand)
        })) || operands(call)
            .into_iter()
            .any(holds_a_comparison_that_polars_may_fold)
    })
}

/// Whether `method` is an `eq_missing` or an `ne_missing`, which compare a missing value as a
/// value.
pub(super) fn is_a_comparison_of_missing_values(method: &Call) -> bool {
    matches!(method.entry_id(), "Expr.eq_missing" | "Expr.ne_missing")
}
