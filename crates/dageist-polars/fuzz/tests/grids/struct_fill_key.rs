//! The grid of this file asks about a column filled with a value, as a key of a group by. The key
//! is a `Struct` filled with a numeric value, a string, a Boolean or a null, and every other column
//! beside it.
//!
//! Polars fills a struct with a numeric value as a struct of that value, and its streaming engine
//! panics where the filled struct is a key of the groups, on a thread of its executor, so that the
//! engine that asks it ends its process: where the struct holds a string beside its numerics the
//! cast of the numeric value to `String` is refused, and the refusal and the panic race. The grid
//! crosses the structs and the columns beside them with every fill, as the one key and beside
//! another, in each order the groups keep, and holds the walk to what Polars does with each.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern};
use dageist_polars_fuzz::doc::{
    call, column, column_then, expression_from, float_literal, integer_literal, many, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::{self, Written};

use super::literals_without_dtype;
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
            ("a struct of one numeric field", "one"),
            ("a struct of two numeric fields", "numbers"),
            ("a struct of a numeric field and a string field", "mixed"),
            ("a column of Float64", "f"),
            ("a column of String", "s"),
        ],
    )
}

fn literal_of(class: Representative) -> Value {
    literals::one_of(class)
        .expect("a literal of the class")
        .expression()
}

/// What the column is filled with: a numeric literal whose dtype Polars leaves unresolved, alone
/// and through every method that follows it in the grid of the unresolved literals, a numeric
/// literal with an explicit dtype, a string, a Boolean and a null.
fn fills() -> Choices<Value> {
    let mut axis = Choices::new("fill");
    for (label, number) in [
        ("a dynamic integer", integer_literal(1)),
        ("a dynamic float", float_literal(0.5)),
    ] {
        // A method alone, the expressions of two or more methods reaching other kernels than the
        // fill.
        for (calls, methods) in literals_without_dtype::calls()
            .into_iter()
            .filter(|(label, methods)| methods.len() <= 1 && !label.contains(", "))
        {
            let label = format!("{label}, {calls}");
            if calls.ends_with(" a column") {
                axis = axis.leave_out(
                    label,
                    "its operand is a column of the table of the grid of the unresolved literals, \
                     which this grid's table does not hold",
                );
                continue;
            }
            axis = axis.with(label, then(number.clone(), methods));
        }
    }
    for (label, value) in [
        ("an Int64 literal", literal_of(Representative::Int64)),
        ("a Float64 literal", literal_of(Representative::Float64)),
        ("a string", Written::String("a".to_owned()).expression(None)),
        ("a Boolean", Written::Boolean(true).expression(None)),
        ("a null", Written::Null.expression(None)),
    ] {
        axis = axis.with(label, value);
    }
    let a_struct = || {
        let named = call("Expr.alias", json!({ "name": { "string": "x" } }));
        let field = many(vec![then(integer_literal(1), [named])]);
        expression_from(call("polars.struct", json!({ "exprs": field })), vec![])
    };
    let root = || {
        let always = Written::Boolean(true).expression(None);
        call("polars.when", json!({ "predicates": many(vec![always]) }))
    };
    let value = |value: Value| call("When.then", json!({ "statement": value }));
    let otherwise = |value: Value| call("Then.otherwise", json!({ "statement": value }));
    let null = || Written::Null.expression(None);
    let methods = [
        vec![value(a_struct())],
        vec![value(a_struct()), otherwise(a_struct())],
        vec![value(a_struct()), otherwise(null())],
        vec![value(null()), otherwise(a_struct())],
    ];
    CONDITIONS
        .into_iter()
        .zip(methods)
        .fold(axis, |axis, (label, methods)| {
            axis.with(label, expression_from(root(), methods))
        })
}

/// The fills that are a condition of structs with a literal without an explicit dtype as their one
/// field `x`.
const CONDITIONS: [&str; 4] = [
    "a condition of a struct of a dynamic integer with no otherwise",
    "a condition of two structs of a dynamic integer",
    "a condition of a struct of a dynamic integer and a null",
    "a condition of a null and a struct of a dynamic integer",
];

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
    let mut arguments = json!({ "by": { "list": keys } });
    if let Some(keep) = point.order.ok_or("no order")? {
        arguments["maintain_order"] = json!({ "boolean": keep });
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
        "a struct of one numeric field",
        "a struct of two numeric fields",
        "a struct of a numeric field and a string field",
    ];
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", &structs[1..])
                .one_of("fill", CONDITIONS),
            "the struct that fills has the one field `x`, and Polars refuses at schema resolution \
             to cast a struct to one with another set of fields, for fields with an explicit dtype \
             too. The walk does not compare the fields of a fill",
        )
        .saying("not supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", ["a column of Float64", "a column of String"])
                .one_of("fill", CONDITIONS),
            "the tables measured the fill of a column with a struct of two fields, for which \
             Polars refuses the cast. The struct that fills has one field, and the streaming \
             engine, which Polars picks for this query, accepts the cast. The in-memory engine \
             refuses it for the `Float64` column, which holds a null",
        )
        .saying_one_of(&[
            "must specify one field in the struct",
            "conversion from `struct",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("column", structs),
            "Polars fills a struct with a numeric value whose dtype is resolved, as a literal \
             with an explicit dtype, an aggregation or a method that gives a dtype of its own is, \
             and answers; the tables of the schema refuse the fill for a struct of one numeric \
             field, and for the statistics `std`, `var` and `pct_change` of every struct, with \
             `must specify one field in the struct`: a disagreement of the tables, apart from the \
             panic, which needs a literal whose dtype Polars leaves unresolved",
        )
        .saying("must specify one field in the struct"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "fill",
                [
                    "a dynamic integer, Expr.drop_nans",
                    "a dynamic integer, Expr.drop_nulls",
                    "a dynamic float, Expr.drop_nans",
                    "a dynamic float, Expr.drop_nulls",
                ],
            ),
            "a method that drops values gives a count that the data decide, which the walk does \
             not accept as the scalar a fill takes. Polars fills a column with a result of length \
             `0` or `1`",
        )
        .saying("rule values-meet-in-count"),
    ]
}

#[test]
fn a_filled_column_as_a_key_is_what_polars_says_for_every_fill() {
    let question = Question::any_refusal().at(Depth::Execution);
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
