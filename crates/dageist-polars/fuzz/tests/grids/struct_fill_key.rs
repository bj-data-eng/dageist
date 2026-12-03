//! A column filled with a value, as a key of a group by: a struct filled with a number, a text, a
//! flag or a null, and every other column beside it.
//!
//! Polars fills a struct with a number as a struct of the number, and its streaming engine panics
//! where the filled struct is a key of the groups, on a thread of its own, so that the engine that asks
//! it ends its process: where the struct holds a text beside its numbers the cast of the number to the
//! text is refused, and the refusal and the panic race. The grid crosses the structs and the columns
//! beside them with every fill, as the one key and beside another, in each order the groups keep, and
//! holds the walk to what Polars does with each.

use dageist_fuzz::grid::{Choices, Grid, Known};
use dageist_polars_fuzz::doc::{call, column, column_then, fraction, whole};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::Written;
use polars::prelude::{DataFrame, IntoSeries, NamedFrom, Series, StructChunked};
use serde_json::{Value, json};

#[derive(Default)]
struct Point {
    held: Option<&'static str>,
    fill: Option<Value>,
    beside: Option<bool>,
    order: Option<Option<bool>>,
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
            Series::new("f".into(), [Some(1.5_f64), None, Some(3.5)]).into(),
            Series::new("s".into(), [Some("a"), None, Some("c")]).into(),
        ],
    )
    .expect("a table of three rows")
}

fn columns() -> Choices<&'static str> {
    Choices::of(
        "column",
        [
            ("a struct of one number", "one"),
            ("a struct of two numbers", "numbers"),
            ("a struct of a number and a text", "mixed"),
            ("a column of Float64", "f"),
            ("a column of String", "s"),
        ],
    )
}

/// What the column is filled with.
fn fills() -> Choices<Value> {
    Choices::of(
        "fill",
        [
            ("an open whole number", whole(1)),
            ("an open number with a fraction", fraction(0.5)),
            ("a text", Written::Text("a".to_owned()).expression(None)),
            ("a flag", Written::Flag(true).expression(None)),
            ("a null", Written::Null.expression(None)),
        ],
    )
    .leave_out(
        "an Int64 or a Float64 typed in",
        "a typed number fills a struct as a cast of the number to each of its fields, which the \
         tables of the schema read otherwise for a struct of one field, which they refuse and \
         Polars takes: a disagreement of the tables, and no cell of the panic",
    )
}

fn case(point: &Point) -> Result<Case, String> {
    let held = point.held.ok_or("no column")?;
    let filled = column_then(
        held,
        vec![call(
            "Expr.fill_null",
            json!({ "value": point.fill.clone().ok_or("no fill")? }),
        )],
    );
    let keys = if point.beside.ok_or("no key")? {
        vec![filled, column("n")]
    } else {
        vec![filled]
    };
    let mut arguments = json!({ "by": { "many": keys } });
    if let Some(keep) = point.order.ok_or("no order")? {
        arguments["maintain_order"] = json!({ "flag": keep });
    }
    Case::of_grouping(
        arguments,
        vec![call("LazyGroupBy.len", json!({}))],
        working(),
        Connections::new(),
    )
}

fn known() -> Vec<Known<Kind>> {
    Vec::new()
}

#[test]
fn a_filled_column_as_a_key_is_what_polars_says_for_every_fill() {
    let question = Question::any_refusal().at(Depth::Rows);
    Grid::<Point>::new("struct-fill-key")
        .axis(columns(), |point, held| point.held = Some(*held))
        .axis(fills(), |point, fill| point.fill = Some(fill.clone()))
        .axis(
            Choices::of("keys", [("one key", false), ("a key beside n", true)]),
            |point, beside| point.beside = Some(*beside),
        )
        .axis(
            Choices::of(
                "maintain_order",
                [
                    ("default", None),
                    ("true", Some(true)),
                    ("false", Some(false)),
                ],
            ),
            |point, order| point.order = Some(*order),
        )
        .judge(|point| question.judge(case(point)))
        .assert_agree(&known(), 150);
}
