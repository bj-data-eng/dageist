//! The grid of this file asks about a floor division and a division that rounds toward zero, each
//! by a null. The receivers are a numeric literal without an explicit dtype, whose dtype Polars
//! keeps dynamic, and every other receiver beside it.
//!
//! Polars divides a dynamic literal by a null through a kernel that borrows the null as a series
//! of the dtype the dynamic literal falls back to, and panics where there is no such dtype, in the
//! in-memory and the streaming engine, so that the engine that asks it ends its process. A literal
//! that a call settles or that has an explicit dtype, a column and an aggregate are divided by the
//! same null and give a null. The grid crosses every receiver with every divisor, for `floordiv`
//! and for `truncdiv`, in a select and in the aggregates of a group by, and holds the walk to what
//! Polars does with each.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Known};
use dageist_polars_fuzz::doc::{
    call, column, column_then, float_literal, integer_literal, named, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::{self, Written};

use super::literals_without_dtype;
use polars::prelude::{DataFrame, NamedFrom, Series};
use serde_json::{Value, json};

/// Where the division is evaluated.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    /// A select.
    Select,
    /// The aggregates of a group by whose key is a column.
    Aggregate,
}

/// The two divisions: the one that rounds toward minus infinity and the one that rounds toward
/// zero.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Division {
    Floor,
    Truncate,
}

impl Division {
    const fn id(self) -> &'static str {
        match self {
            Self::Floor => "Expr.floordiv",
            Self::Truncate => "Expr.truncdiv",
        }
    }
}

fn divisions() -> Choices<Division> {
    Choices::of(
        "division",
        [
            ("Expr.floordiv", Division::Floor),
            ("Expr.truncdiv", Division::Truncate),
        ],
    )
}

#[derive(Default)]
struct Point {
    division: Option<Division>,
    context: Option<Context>,
    receiver: Option<Value>,
    divisor: Option<Value>,
}

fn working() -> DataFrame {
    DataFrame::new(
        3,
        vec![
            Series::new("n".into(), [1_i64, 2, 3]).into(),
            Series::new("f".into(), [1.5_f64, 2.5, 3.5]).into(),
        ],
    )
    .expect("a table of three rows")
}

fn literal_with_dtype(class: Representative) -> Value {
    literals::one_of(class)
        .expect("a literal of the class")
        .expression()
}

fn null_with_dtype(class: Representative) -> Value {
    literals::null_of(class)
        .expect("a null of the class")
        .expression()
}

fn contexts() -> Choices<Context> {
    Choices::of(
        "context",
        [
            ("a select", Context::Select),
            ("an aggregate of a group", Context::Aggregate),
        ],
    )
}

/// What stands before the floor division: a dynamic literal, alone and through every call that
/// follows it in the grid of the literals without an explicit dtype, a numeric literal with an
/// explicit dtype, a column and an aggregate.
fn receivers() -> Choices<Value> {
    let mut axis = Choices::new("receiver");
    for (label, number) in [
        ("a dynamic integer", integer_literal(1)),
        ("a dynamic float", float_literal(2.5)),
    ] {
        // A call alone, the expressions of two or more methods reaching other kernels than the
        // division.
        for (calls, methods) in literals_without_dtype::calls()
            .into_iter()
            .filter(|(label, methods)| methods.len() <= 1 && !label.contains(", "))
        {
            let label = format!("{label}, {calls}");
            if label.starts_with("a dynamic float")
                && matches!(calls.as_str(), "Expr.product" | "Expr.cum_prod")
            {
                axis = axis.leave_out(
                    label,
                    "Polars resolves the product of a float literal without an explicit dtype to \
                     Int64 at schema resolution and executes it as Float64, and panics where a \
                     kernel reads the resolved dtype: a floor division in a select, as the \
                     receiver or as the divisor, by any expression resolved to an integer, and \
                     every group by or window that holds it, whatever it is divided by. It is a \
                     panic of its own, not a cell of the division by a null that this grid holds, \
                     and the walk does not refuse it yet",
                );
                continue;
            }
            if calls.ends_with(" a column") {
                axis = axis.leave_out(
                    label,
                    "its operand is a column of the table of the grid of the literals without an \
                     explicit dtype, which this grid's table does not hold",
                );
                continue;
            }
            axis = axis.with(label, then(number.clone(), methods));
        }
    }
    for (label, value) in [
        (
            "an Int32 literal",
            literal_with_dtype(Representative::Int32),
        ),
        (
            "an Int64 literal",
            literal_with_dtype(Representative::Int64),
        ),
        ("a UInt8 literal", literal_with_dtype(Representative::UInt8)),
        (
            "a Float32 literal",
            literal_with_dtype(Representative::Float32),
        ),
        (
            "a Float64 literal",
            literal_with_dtype(Representative::Float64),
        ),
        ("a column of Int64", column("n")),
        ("a column of Float64", column("f")),
        (
            "an aggregate of a column",
            column_then("n", vec![call("Expr.sum", json!({}))]),
        ),
    ] {
        axis = axis.with(label, value);
    }
    axis
}

/// What stands after it: nulls of every dtype and integers beside them.
fn divisors() -> Choices<Value> {
    Choices::of(
        "divisor",
        [
            (
                "a null without an explicit dtype",
                Written::Null.expression(None),
            ),
            (
                "a null of the dtype Null",
                null_with_dtype(Representative::Null),
            ),
            ("a null of Int32", null_with_dtype(Representative::Int32)),
            ("a null of Int64", null_with_dtype(Representative::Int64)),
            (
                "a null of Float64",
                null_with_dtype(Representative::Float64),
            ),
            (
                "a null cast to Int64",
                then(
                    Written::Null.expression(None),
                    [call("Expr.cast", json!({ "dtype": { "dtype": "Int64" } }))],
                ),
            ),
            (
                "a null added to a null",
                then(
                    Written::Null.expression(None),
                    [call(
                        "Expr.add",
                        json!({ "other": Written::Null.expression(None) }),
                    )],
                ),
            ),
            ("a dynamic integer", integer_literal(2)),
            ("a dynamic zero", integer_literal(0)),
            ("a column of Int64", column("n")),
        ],
    )
}

fn case(point: &Point) -> Result<Case, String> {
    let context = point.context.ok_or("no context")?;
    let by = point.division.ok_or("no division")?;
    let division = then(
        point.receiver.clone().ok_or("no receiver")?,
        [call(
            by.id(),
            json!({ "other": point.divisor.clone().ok_or("no divisor")? }),
        )],
    );
    match context {
        Context::Select => Case::of_step(
            "LazyFrame.select",
            json!({ "named_exprs": named(vec![("out", division)]) }),
            working(),
            Connections::new(),
        ),
        Context::Aggregate => Case::of_grouping(
            json!({ "by": json!({ "list": [column("n")] }) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", division)]) }),
            )],
            working(),
            Connections::new(),
        ),
    }
}

fn known() -> Vec<Known<Kind>> {
    Vec::new()
}

#[test]
fn a_floor_division_by_a_null_is_what_polars_says_for_every_receiver() {
    let question = Question::any_refusal().at(Depth::Execution);
    Grid::<Point>::new("floor-division-by-a-null")
        .axis(divisions(), |point, division| {
            point.division = Some(*division)
        })
        .axis(contexts(), |point, context| point.context = Some(*context))
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(divisors(), |point, divisor| {
            point.divisor = Some(divisor.clone());
        })
        .judge(|point| question.judge(case(point)))
        .assert_agree(&known(), 6_000);
}
