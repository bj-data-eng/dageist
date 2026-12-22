//! Every context an expression stands in, as the tables of contexts name them, and the case of a
//! step that holds an expression there.
//!
//! An expression stands at a position of a step, and may stand inside another expression there:
//! what a window groups or orders by, a condition's predicate or value. A nested context is built
//! around the expression by an enclosing expression of the world's columns that fits the position:
//! a Boolean column where the position takes a predicate (a filter, a group's `having`), an integer
//! column elsewhere. The branches of a condition always differ, for Polars drops the predicate of
//! one whose branches are the same without reading it.

use dageist_catalog::allowed::{Context, Nested, Outer};
use dageist_fuzz::grid::Choices;
use polars::prelude::DataFrame;
use serde_json::{Value, json};

use crate::doc::{call, column, column_then, expression_from, many, named};
use crate::judge::{Case, Connections};
use crate::world::World;

/// Every context the tables measure, as an axis named `name`. A right key of a join is left out,
/// for the case of a left key holds the same key on the right too, and a pivot's aggregate is left
/// out, for its root is `element()`, and the root of an expression of the world's columns is not.
#[must_use]
pub fn contexts(name: &'static str) -> Choices<Context> {
    let mut axis = Choices::new(name);
    for context in Context::all() {
        let reason = match context.outer() {
            Outer::JoinRight => Some(
                "a join's key stands on both sides in the case of a left key, which judges it as a \
                 right key too",
            ),
            Outer::PivotAggregate => Some(
                "the root of a pivot's aggregate is element(), and the root of an expression of \
                 the world's columns is not. The grid of the pivot's aggregate in \
                 `named_and_indexed.rs` crosses `name.keep` there, alone and after `first`, with \
                 `element()` and the roots of the tables, and `alias` and `name.prefix` after \
                 `first`",
            ),
            _ => None,
        };
        axis = match reason {
            Some(reason) => axis.leave_out(context.name(), reason),
            None => axis.with(context.name(), context),
        };
    }
    axis
}

/// The contexts of a step only, with no expression around the one judged, as an axis named `name`.
#[must_use]
pub fn step_contexts(name: &'static str) -> Choices<Context> {
    contexts(name).keep_unless(|_, context| {
        context
            .nested()
            .map(|_| "a context inside another expression".to_owned())
    })
}

/// The column of the world an enclosing expression built around a nested context reads: a Boolean
/// column where the position of the step takes a predicate, and an integer column elsewhere.
const fn enclosing_column(outer: Outer) -> &'static str {
    match outer {
        Outer::Filter | Outer::Having => "f",
        _ => "n",
    }
}

/// The other branch of a condition whose predicate is judged: another column of the enclosing
/// column's dtype, so that the branches differ.
fn other_branch(outer: Outer) -> Value {
    match outer {
        Outer::Filter | Outer::Having => column_then("f", vec![call("Expr.not_", json!({}))]),
        _ => column("m"),
    }
}

/// The expression that holds `expression` at the nested context `nested`.
fn enclosing_expression(nested: Nested, outer: Outer, expression: Value) -> Value {
    let enclosing = enclosing_column(outer);
    match nested {
        Nested::PartitionBy => column_then(
            enclosing,
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![expression]) }),
            )],
        ),
        Nested::OrderBy => column_then(
            enclosing,
            vec![call(
                "Expr.over",
                json!({ "order_by": many(vec![expression]) }),
            )],
        ),
        // The branches differ, for Polars drops the predicate of a condition whose branches are
        // one, without reading it.
        Nested::ConditionPredicate => expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![expression]) }),
            ),
            vec![
                call("When.then", json!({ "statement": column(enclosing) })),
                call(
                    "Then.otherwise",
                    json!({ "statement": other_branch(outer) }),
                ),
            ],
        ),
        Nested::ConditionValue => expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": expression })),
                call(
                    "Then.otherwise",
                    json!({ "statement": expression_from(
                        call("polars.lit", json!({ "value": { "boolean": null } })),
                        Vec::new(),
                    ) }),
                ),
            ],
        ),
    }
}

/// The same expression read against the table a join takes, whose columns are the world's under
/// the names [`Column::other_name`](crate::world::Column::other_name) gives them.
#[must_use]
pub fn on_the_other_table(expression: &Value) -> Value {
    match expression {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| {
                    let value = match (key.as_str(), value) {
                        ("columns", Value::Array(names)) => Value::Array(
                            names
                                .iter()
                                .map(|name| match name {
                                    Value::String(name) => Value::String(format!("r{name}")),
                                    other => other.clone(),
                                })
                                .collect(),
                        ),
                        _ => on_the_other_table(value),
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(on_the_other_table).collect()),
        other => other.clone(),
    }
}

/// The case of a step that holds `expression` at `context`, run on `working`, with the world's
/// other table connected for a join.
///
/// # Errors
///
/// When the context is one [`contexts`] leaves out, or the document cannot be read.
pub fn at(context: Context, expression: Value, working: DataFrame) -> Result<Case, String> {
    at_with(context, expression, working, World::get().other().clone())
}

/// The case of a step that holds `expression` at `context`, run on `working`, with `other`
/// connected for a join to take, whose columns are those of `working` under the names
/// [`on_the_other_table`] gives them: an expression whose root reads the table by index reads the
/// same index of each.
///
/// # Errors
///
/// When the context is one [`contexts`] leaves out, or the document cannot be read.
pub fn at_with(
    context: Context,
    expression: Value,
    working: DataFrame,
    other: DataFrame,
) -> Result<Case, String> {
    let outer = context.outer();
    let expression = match context.nested() {
        Some(nested) => enclosing_expression(nested, outer, expression),
        None => expression,
    };
    let (entry, arguments) = match outer {
        Outer::Select => (
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        ),
        Outer::Filter => (
            "LazyFrame.filter",
            json!({ "predicates": many(vec![expression]) }),
        ),
        Outer::Sort => ("LazyFrame.sort", json!({ "by": many(vec![expression]) })),
        Outer::JoinLeft => {
            let right = on_the_other_table(&expression);
            return Case::of_step(
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![expression]),
                    "right_on": many(vec![right]),
                }),
                working,
                Connections::new().table("other", other),
            );
        }
        Outer::GroupKey => {
            return Case::of_grouping(
                json!({ "by": many(vec![expression]) }),
                vec![call("LazyGroupBy.len", json!({}))],
                working,
                Connections::new(),
            );
        }
        Outer::Aggregate => {
            return Case::of_grouping(
                json!({ "by": many(vec![column("k")]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "named_aggs": named(vec![("out", expression)]) }),
                )],
                working,
                Connections::new(),
            );
        }
        Outer::Having => {
            return Case::of_grouping(
                json!({ "by": many(vec![column("k")]) }),
                vec![
                    call(
                        "LazyGroupBy.having",
                        json!({ "predicates": many(vec![expression]) }),
                    ),
                    call("LazyGroupBy.len", json!({})),
                ],
                working,
                Connections::new(),
            );
        }
        Outer::JoinRight | Outer::PivotAggregate => {
            return Err(format!("the context {context} is left out of the grids"));
        }
    };
    Case::of_step(entry, arguments, working, Connections::new())
}
