//! The grids of this file ask about a floor division and a division that rounds toward zero, each
//! by what Polars casts to no number beside a numeric literal without an explicit dtype. The first
//! grid divides by a null. The receivers are a numeric literal without an explicit dtype, whose
//! dtype Polars keeps dynamic, and every other receiver beside it.
//!
//! Polars divides a dynamic literal by a null through a kernel that borrows the null as a series
//! of the dtype the dynamic literal falls back to, and panics where there is no such dtype, in the
//! in-memory and the streaming engine, so that the engine that asks it ends its process. A literal
//! that a call settles or that has an explicit dtype, a column and an aggregate are divided by the
//! same null and give a null. The grid crosses every receiver with every divisor, for `floordiv`
//! and for `truncdiv`, in a select and in the aggregates of a group by, and holds the walk to what
//! Polars does with each.
//!
//! The second grid divides by a column of each dtype of the world, and by a literal, a null and the
//! first value of the dtypes at the edges of what Polars casts. The third asks the other operators
//! of a dynamic literal, and the floor division in the other order, by the dtypes that the second
//! grid refuses.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern};
use dageist_polars_fuzz::doc::{
    call, column, column_then, float_literal, integer_literal, named, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::World;

use super::literals_without_dtype;
use polars::prelude::{DataFrame, DataType, NamedFrom, Series};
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

/// The classes of which the second grid also divides by a literal, a null and the first value of a
/// column: those that the walk refuses, and those beside them that Polars casts or refuses with an
/// error.
const EDGE_CLASSES: [Representative; 8] = [
    Representative::Boolean,
    Representative::Categorical,
    Representative::Enum,
    Representative::Binary,
    Representative::Null,
    Representative::Int64,
    Representative::String,
    Representative::Date,
];

/// A divisor, and the label of the column of the world that its table holds.
#[derive(Clone)]
struct Divisor {
    expression: Value,
    column: String,
}

fn divisors_of_each_dtype() -> Choices<Divisor> {
    let world = World::get();
    let mut axis = Choices::new("divisor");
    let edge = EDGE_CLASSES.map(Representative::name);
    // A quick run keeps one column of each dtype group, which drops the columns of some of the
    // edge classes: each of them is added below at every scale.
    for (label, found) in world
        .columns_of_run("divisor")
        .iter()
        .filter(|(label, _)| !edge.contains(label))
    {
        axis = axis.with(
            format!("a column of {label}"),
            Divisor {
                expression: column(&found.name),
                column: found.label.clone(),
            },
        );
    }
    for class in EDGE_CLASSES {
        let found = world.column(class.name());
        let of = |expression| Divisor {
            expression,
            column: found.label.clone(),
        };
        axis = axis
            .with(
                format!("a column of {}", class.name()),
                of(column(&found.name)),
            )
            .with(
                format!("the first value of a column of {}", class.name()),
                of(column_then(
                    &found.name,
                    vec![call("Expr.first", json!({}))],
                )),
            )
            .with(
                format!("a null of {}", class.name()),
                of(null_with_dtype(class)),
            );
        if class != Representative::Null {
            axis = axis.with(
                format!("a literal of {}", class.name()),
                of(literal_with_dtype(class)),
            );
        }
    }
    axis
}

/// What stands before the division in the second grid: a dynamic literal, alone, through every call
/// that follows it in the grid of the literals without an explicit dtype and in the expressions of
/// two of them, and beside them what has a dtype.
fn receivers_of_each_kind() -> Choices<Value> {
    let mut axis = Choices::new("receiver");
    for (label, number) in [
        ("a dynamic integer", integer_literal(1)),
        ("a dynamic float", float_literal(2.5)),
    ] {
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
                     kernel reads the resolved dtype: a panic of its own, which the walk does not \
                     refuse yet",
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
    let condition = |value: Value, other: Value| {
        then(
            json!({ "expression": { "root": call("polars.when", json!({
                "predicates": { "list": [column("f")] },
            })), "methods": [] } }),
            [
                call("When.then", json!({ "statement": value })),
                call("Then.otherwise", json!({ "statement": other })),
            ],
        )
    };
    for (label, value) in [
        (
            "a dynamic integer added to a dynamic float",
            then(
                integer_literal(1),
                [call("Expr.add", json!({ "other": float_literal(2.5) }))],
            ),
        ),
        (
            "a condition of dynamic floats",
            condition(float_literal(1.5), float_literal(2.5)),
        ),
        (
            "a condition of dynamic integers",
            condition(integer_literal(1), integer_literal(2)),
        ),
        (
            "an Int64 literal",
            literal_with_dtype(Representative::Int64),
        ),
        (
            "a Float64 literal",
            literal_with_dtype(Representative::Float64),
        ),
        ("a column of Int64", column("m")),
        (
            "an aggregate of a column",
            column_then("m", vec![call("Expr.sum", json!({}))]),
        ),
    ] {
        axis = axis.with(label, value);
    }
    axis
}

#[derive(Default)]
struct OfDtype {
    division: Option<Division>,
    context: Option<Context>,
    receiver: Option<Value>,
    divisor: Option<Divisor>,
}

/// The case of the division `by` of `receiver` by `divisor` in `context`, on the table of the
/// column of `held` and the helpers.
fn case_of_dtype(
    by: &str,
    context: Context,
    receiver: Value,
    divisor: Value,
    held: &str,
) -> Result<Case, String> {
    let table = World::get().of(&[held]);
    let division = then(receiver, [call(by, json!({ "other": divisor }))]);
    match context {
        Context::Select => Case::of_step(
            "LazyFrame.select",
            json!({ "named_exprs": named(vec![("out", division)]) }),
            table,
            Connections::new(),
        ),
        Context::Aggregate => Case::of_grouping(
            json!({ "by": json!({ "list": [column("k")] }) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", division)]) }),
            )],
            table,
            Connections::new(),
        ),
    }
}

/// The divisors of the second grid beside which the walk cannot tell a dynamic literal, and which
/// Polars refuses with an error: the `String` in each form, and each column of a `Struct`, or of a
/// `List` or an `Array` of a dtype other than an integer, a float, `Boolean` or `Null`.
fn divisors_the_walk_cannot_tell() -> Vec<String> {
    let of_strings = [
        "a literal of String",
        "a null of String",
        "the first value of a column of String",
    ];
    let columns = World::get().columns("divisor");
    let refused = columns.iter().filter(|(_, found)| match &found.dtype {
        DataType::String | DataType::Struct(_) => true,
        DataType::List(inner) | DataType::Array(inner, _) => {
            !(inner.is_primitive_numeric() || inner.is_bool() || inner.is_null())
        }
        _ => false,
    });
    of_strings
        .map(str::to_owned)
        .into_iter()
        .chain(refused.map(|(label, _)| format!("a column of {label}")))
        .collect()
}

fn known_of_each_dtype() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "receiver",
                    ["a dynamic integer, no call", "a dynamic float, no call"],
                )
                .one_of("divisor", divisors_the_walk_cannot_tell()),
            "the walk cannot tell the dtype of a dynamic literal beside a `String`, a `Struct`, or \
             a `List` or an `Array` of a dtype other than an integer, a float, `Boolean` or \
             `Null`, and Polars refuses `floordiv` and `truncdiv` by each with an error, at schema \
             resolution or at execution (#227)",
        )
        .saying_one_of(&[
            "arithmetic on dtypes",
            "failed to determine supertype",
            "cannot // a struct",
            "cannot floor_div",
            "cannot trunc_div",
            "operation not supported for dtypes",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "divisor",
                [
                    "a column of List(Float16)",
                    "a column of List(Null)",
                    "a column of List(UInt8)",
                    "a column of Array(Float16, 2)",
                    "a column of Array(Null, 2)",
                    "a column of Array(UInt8, 2)",
                ],
            ),
            "the walk refuses a `List` or an `Array` of `Float16`, `UInt8` or `Null`, inner dtypes \
             that the tables measure no division on, which Polars divides by: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
    ]
}

#[test]
fn a_floor_division_by_each_dtype_is_what_polars_says_for_every_receiver() {
    // A cell that the walk cannot tell is taken as allowed, so that a panic of Polars there is a
    // cell of its own.
    let question = Question::any_refusal().at(Depth::Execution);
    Grid::<OfDtype>::new("floor-division-by-each-dtype")
        .axis(divisions(), |point, division| {
            point.division = Some(*division)
        })
        .axis(contexts(), |point, context| point.context = Some(*context))
        .axis(receivers_of_each_kind(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(divisors_of_each_dtype(), |point, divisor| {
            point.divisor = Some(divisor.clone());
        })
        .judge(|point| {
            let divisor = point.divisor.as_ref().expect("a divisor");
            question.judge(case_of_dtype(
                point.division.expect("a division").id(),
                point.context.expect("a context"),
                point.receiver.clone().expect("a receiver"),
                divisor.expression.clone(),
                &divisor.column,
            ))
        })
        .assert_agree(&known_of_each_dtype(), 10_000);
}

/// The columns by which the third grid divides, and which it divides by a dynamic literal: those of
/// the dtypes that the walk refuses as divisors of a dynamic literal.
const REFUSED_CLASSES: [Representative; 5] = [
    Representative::Boolean,
    Representative::Categorical,
    Representative::Enum,
    Representative::Binary,
    Representative::Null,
];

/// An operator of a dynamic literal and a column, in one order.
#[derive(Clone, Copy)]
struct Operation {
    id: &'static str,
    parameter: &'static str,
    literal_first: bool,
}

fn operations() -> Choices<Operation> {
    let mut axis = Choices::new("operation");
    for (id, parameter) in [
        ("Expr.add", "other"),
        ("Expr.sub", "other"),
        ("Expr.mul", "other"),
        ("Expr.truediv", "other"),
        ("Expr.mod", "other"),
        ("Expr.pow", "exponent"),
    ] {
        axis = axis.with(
            format!("{id}, the literal first"),
            Operation {
                id,
                parameter,
                literal_first: true,
            },
        );
    }
    for id in ["Expr.floordiv", "Expr.truncdiv"] {
        axis = axis.with(
            format!("{id}, the column first"),
            Operation {
                id,
                parameter: "other",
                literal_first: false,
            },
        );
    }
    axis
}

#[derive(Default)]
struct OfOperator {
    operation: Option<Operation>,
    literal: Option<Value>,
    class: Option<Representative>,
}

fn known_of_the_other_operators() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "operation",
                    [
                        "Expr.add, the literal first",
                        "Expr.sub, the literal first",
                        "Expr.mul, the literal first",
                        "Expr.truediv, the literal first",
                        "Expr.mod, the literal first",
                    ],
                )
                .one_of("column", ["Categorical", "Enum", "Binary"]),
            "the walk cannot tell the dtype of a dynamic literal beside a `Categorical`, an `Enum` \
             or a `Binary`, and Polars refuses the operator with an error, with no panic (#227)",
        )
        .saying_one_of(&[
            "failed to determine supertype",
            "cannot cast categorical types",
            "casting from BinaryView",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("column", "Null").one_of(
                "operation",
                [
                    "Expr.floordiv, the column first",
                    "Expr.truncdiv, the column first",
                ],
            ),
            "the walk cannot tell the floor division of a `Null` column by a dynamic literal, \
             which Polars refuses at execution (#370)",
        )
        .saying("operation not supported for dtype `null`"),
    ]
}

#[test]
fn the_other_operators_of_a_dynamic_literal_are_what_polars_says() {
    // A cell that the walk cannot tell is taken as allowed, so that a panic of Polars there is a
    // cell of its own.
    let question = Question::any_refusal().at(Depth::Execution);
    Grid::<OfOperator>::new("operators-of-a-dynamic-literal")
        .axis(operations(), |point, operation| {
            point.operation = Some(*operation)
        })
        .axis(
            Choices::of(
                "literal",
                [
                    ("a dynamic integer", integer_literal(2)),
                    ("a dynamic float", float_literal(2.5)),
                ],
            ),
            |point, literal| point.literal = Some(literal.clone()),
        )
        .axis(
            Choices::of("column", REFUSED_CLASSES.map(|class| (class.name(), class))),
            |point, class| point.class = Some(*class),
        )
        .judge(|point| {
            let operation = point.operation.expect("an operation");
            let found = World::get().column(point.class.expect("a column").name());
            let literal = point.literal.clone().expect("a literal");
            let (first, second) = if operation.literal_first {
                (literal, column(&found.name))
            } else {
                (column(&found.name), literal)
            };
            let item = then(
                first,
                [call(operation.id, json!({ operation.parameter: second }))],
            );
            question.judge(Case::of_step(
                "LazyFrame.select",
                json!({ "named_exprs": named(vec![("out", item)]) }),
                World::get().of(&[&found.label]),
                Connections::new(),
            ))
        })
        .assert_agree(&known_of_the_other_operators(), 80);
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
