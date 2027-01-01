//! The grid of this file asks about `clip` with a numeric literal and a `Struct` column. Each is
//! the receiver once, with the other as its bound. Every other column stands beside them.
//!
//! Polars casts the bound of a clip to the dtype of what it clips. It reads a struct as the bound
//! of a numeric value through a kernel that borrows a series of the numeric dtype from the struct.
//! The kernel panics there, in the in-memory and the streaming engine, so that the engine that asks
//! it ends its process. The grid crosses every column the table holds, a struct of numerics, of
//! numerics and a string, and numerics and strings beside them, with every literal, as the receiver
//! and as the bound, in a select and in the aggregates of a group by, and holds the walk to what
//! Polars does with each. A second grid gives a struct column as either bound of a column of
//! numerics or of strings.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Known};
use dageist_polars_fuzz::doc::{
    call, column, column_call, expression_from, float_literal, integer_literal, named,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::{self, Written};
use polars::prelude::{DataFrame, IntoSeries, NamedFrom, Series, StructChunked};
use serde_json::{Value, json};

/// Where the clip is evaluated.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    /// A select.
    Select,
    /// The aggregates of a group by whose key is a column.
    Aggregate,
}

#[derive(Default)]
struct Point {
    context: Option<Context>,
    held: Option<&'static str>,
    literal: Option<Value>,
    bound: Option<&'static str>,
    literal_first: Option<bool>,
}

/// The columns, each given its own name: the structs the grid asks, and what stands beside them.
fn working() -> DataFrame {
    let struct_of = |name: &str, fields: Vec<Series>| {
        StructChunked::from_series(name.into(), 3, fields.iter())
            .expect("a struct of three rows")
            .into_series()
    };
    DataFrame::new(
        3,
        vec![
            struct_of(
                "one",
                vec![Series::new("x".into(), [Some(1_i64), None, Some(3)])],
            )
            .into(),
            struct_of(
                "numbers",
                vec![
                    Series::new("x".into(), [Some(1_i64), None, Some(3)]),
                    Series::new("y".into(), [Some(2_i64), None, Some(1)]),
                ],
            )
            .into(),
            struct_of(
                "mixed",
                vec![
                    Series::new("x".into(), [Some(1_i64), None, Some(3)]),
                    Series::new("y".into(), [Some("a"), None, Some("c")]),
                ],
            )
            .into(),
            Series::new("n".into(), [1_i64, 2, 3]).into(),
            Series::new("f".into(), [1.5_f64, 2.5, 3.5]).into(),
            Series::new("s".into(), ["a", "b", "c"]).into(),
        ],
    )
    .expect("a table of three rows")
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

fn literal_of(class: Representative) -> Value {
    literals::one_of(class)
        .expect("a literal of the class")
        .expression()
}

/// What the literal is: numeric literals without an explicit dtype and with one, a string, a
/// Boolean and a null.
fn literal_values() -> Choices<Value> {
    Choices::of(
        "literal",
        [
            (
                "an integer literal without an explicit dtype",
                integer_literal(5),
            ),
            (
                "a fractional float literal without an explicit dtype",
                float_literal(0.5),
            ),
            ("an Int32 literal", literal_of(Representative::Int32)),
            ("an Int64 literal", literal_of(Representative::Int64)),
            ("a Float64 literal", literal_of(Representative::Float64)),
            ("a UInt8 literal", literal_of(Representative::UInt8)),
            ("a string", Written::String("a".to_owned()).expression(None)),
            ("a Boolean", Written::Boolean(true).expression(None)),
            ("a null", Written::Null.expression(None)),
        ],
    )
}

/// The columns that hold the other side of the clip.
fn columns() -> Choices<&'static str> {
    Choices::of(
        "column",
        [
            ("a struct of one integer", "one"),
            ("a struct of two integers", "numbers"),
            ("a struct of an integer and a string", "mixed"),
            ("a column of Int64", "n"),
            ("a column of Float64", "f"),
            ("a column of String", "s"),
        ],
    )
}

fn clip(point: &Point) -> Result<Value, String> {
    let held = point.held.ok_or("no column")?;
    let literal = point.literal.clone().ok_or("no literal")?;
    let bound = point.bound.ok_or("no bound")?;
    let by = column(held);
    Ok(if point.literal_first.ok_or("no order")? {
        expression_from(
            literal["expression"]["root"].clone(),
            vec![call("Expr.clip", json!({ bound: by }))],
        )
    } else {
        expression_from(
            column_call(held),
            vec![call("Expr.clip", json!({ bound: literal }))],
        )
    })
}

fn case(point: &Point) -> Result<Case, String> {
    asked(point.context.ok_or("no context")?, clip(point)?)
}

/// The case of `item` in `context`.
fn asked(context: Context, item: Value) -> Result<Case, String> {
    match context {
        Context::Select => Case::of_step(
            "LazyFrame.select",
            json!({ "named_exprs": named(vec![("out", item)]) }),
            working(),
            Connections::new(),
        ),
        Context::Aggregate => Case::of_grouping(
            json!({ "by": json!({ "list": [column("n")] }) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", item)]) }),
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
fn a_clip_by_a_struct_and_of_one_is_what_polars_says_for_every_literal() {
    let question = Question::any_refusal().at(Depth::Execution);
    Grid::<Point>::new("struct-clip")
        .axis(contexts(), |point, context| point.context = Some(*context))
        .axis(columns(), |point, held| point.held = Some(*held))
        .axis(literal_values(), |point, literal| {
            point.literal = Some(literal.clone());
        })
        .axis(
            Choices::of(
                "bound",
                [
                    ("lower_bound", "lower_bound"),
                    ("upper_bound", "upper_bound"),
                ],
            ),
            |point, bound| point.bound = Some(*bound),
        )
        .axis(
            Choices::of(
                "order",
                [("the literal first", true), ("the column first", false)],
            ),
            |point, first| point.literal_first = Some(*first),
        )
        .judge(|point| question.judge(case(point)))
        .assert_agree(&known(), 200);
}

/// Where a column of structs is the bound of a column that is no struct.
#[derive(Default)]
struct ColumnBound {
    context: Option<Context>,
    receiver: Option<&'static str>,
    held: Option<&'static str>,
    bound: Option<&'static str>,
}

#[test]
fn a_clip_of_a_column_by_a_struct_bound_is_what_polars_says() {
    let question = Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|words| words.contains("not known"));
    Grid::<ColumnBound>::new("struct-clip-column-bound")
        .axis(contexts(), |point, context| point.context = Some(*context))
        .axis(
            Choices::of(
                "receiver",
                [
                    ("a column of Int64", "n"),
                    ("a column of Float64", "f"),
                    ("a column of String", "s"),
                ],
            ),
            |point, receiver| point.receiver = Some(*receiver),
        )
        .axis(
            Choices::of(
                "struct",
                [
                    ("a struct of one integer", "one"),
                    ("a struct of two integers", "numbers"),
                    ("a struct of an integer and a string", "mixed"),
                ],
            ),
            |point, held| point.held = Some(*held),
        )
        .axis(
            Choices::of(
                "bound",
                [
                    ("lower_bound", "lower_bound"),
                    ("upper_bound", "upper_bound"),
                ],
            ),
            |point, bound| point.bound = Some(*bound),
        )
        .judge(|point| {
            question.judge((|| {
                let item = expression_from(
                    column_call(point.receiver.ok_or("no receiver")?),
                    vec![call(
                        "Expr.clip",
                        json!({ point.bound.ok_or("no bound")?: column(point.held.ok_or("no struct")?) }),
                    )],
                );
                asked(point.context.ok_or("no context")?, item)
            })())
        })
        .assert_agree(&[], 1);
}
