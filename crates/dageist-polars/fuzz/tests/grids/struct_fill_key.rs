//! A column filled with a value, as a key of a group by: a struct filled with a number, a text, a
//! flag or a null, and every other column beside it.
//!
//! Polars fills a struct with a number as a struct of the number, and its streaming engine
//! panics where the filled struct is a key of the groups, on a thread of its executor, so that
//! the engine that asks it ends its process: where the struct holds a text beside its numbers
//! the cast of the number to the text is refused, and the refusal and the panic race. The grid
//! crosses the structs and the columns beside them with every fill, as the one key and beside
//! another, in each order the groups keep, and holds the walk to what Polars does with each.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern};
use dageist_polars_fuzz::doc::{call, column, column_then, fraction, then, whole};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::{self, Written};

use super::open;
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

fn typed(class: Representative) -> Value {
    literals::one_of(class)
        .expect("a literal of the class")
        .expression()
}

/// What the column is filled with: a number that Polars keeps open, alone and through every call
/// that follows it in the grid of the open numbers, a number of a dtype of its own, a text, a flag
/// and a null.
fn fills() -> Choices<Value> {
    let mut axis = Choices::new("fill");
    for (label, number) in [
        ("an open whole number", whole(1)),
        ("an open number with a fraction", fraction(0.5)),
    ] {
        // A call alone, the chains of two or more reaching other kernels than the fill.
        for (calls, links) in open::calls()
            .into_iter()
            .filter(|(label, links)| links.len() <= 1 && !label.contains(", "))
        {
            let label = format!("{label}, {calls}");
            if calls.ends_with(" a column") {
                axis = axis.leave_out(
                    label,
                    "its operand is a column of the table of the grid of the open numbers, which \
                     this grid's table does not hold",
                );
                continue;
            }
            axis = axis.with(label, then(number.clone(), links));
        }
    }
    for (label, value) in [
        ("an Int64 typed in", typed(Representative::Int64)),
        ("a Float64 typed in", typed(Representative::Float64)),
        ("a text", Written::Text("a".to_owned()).expression(None)),
        ("a flag", Written::Flag(true).expression(None)),
        ("a null", Written::Null.expression(None)),
    ] {
        axis = axis.with(label, value);
    }
    axis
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
    let structs = [
        "a struct of one number",
        "a struct of two numbers",
        "a struct of a number and a text",
    ];
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("column", structs),
            "Polars fills a struct with a number that is settled, as a typed number, an aggregate or \
             a call that gives a dtype of its own is, and answers; the tables of the schema \
             refuse the fill for a struct of one number, and for the statistics `std`, `var` and \
             `pct_change` of every struct, with `must specify one field in the struct`: a \
             disagreement of the tables, and no cell of the panic, which only a number Polars \
             keeps open gives",
        )
        .saying("must specify one field in the struct"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "fill",
                [
                    "an open whole number, Expr.drop_nans",
                    "an open whole number, Expr.drop_nulls",
                    "an open number with a fraction, Expr.drop_nans",
                    "an open number with a fraction, Expr.drop_nulls",
                ],
            ),
            "a call that drops values gives a count that the data decide, which the walk does not \
             take as the one value a fill is, where Polars fills a column with the one value or \
             none",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "fill",
                [
                    "an open whole number, Expr.log",
                    "an open whole number, fill_null with an open number",
                    "an open number with a fraction, fill_null with an open number",
                ],
            ),
            "Polars refuses to fill a struct of more than one field with the logarithm of a whole \
             number or with the `fill_null` of an open number, and says it cannot tell which \
             field to fill; the tables of the schema take them: a disagreement of the tables, and \
             no cell of the panic",
        )
        .saying("must specify one field in the struct"),
        // A crash the walk does not refuse yet: it does not follow a number with a fraction that
        // Polars keeps open through a logarithm, so that the rule of the filled key does not see
        // the fill. The grid of the open numbers names the same gap.
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("fill", "an open number with a fraction, Expr.log"),
            "Polars keeps a number with a fraction open through a logarithm and fills a struct \
             with it as the key of a group by, which panics its streaming engine, or refuses where \
             the struct holds a text, and the refusal and the panic race; the walk does not follow \
             an open number through a logarithm (the grid of the open numbers names it), so that \
             the rule struct-key-is-not-filled-with-a-number does not see the fill: a call that \
             ends the worker, not yet refused",
        )
        .saying_one_of(&["Polars panicked", "conversion from `struct"]),
    ]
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
