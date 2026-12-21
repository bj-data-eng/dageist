//! The grid of this file asks about a shift of a column, filled with a value of a dtype other than
//! that of the column. The fills are a numeric literal without an explicit dtype, whose dtype
//! Polars keeps dynamic, and every other fill beside it.
//!
//! Polars resolves the shift of a `Date`, a `Datetime`, a `Duration` or a `Time` filled with an
//! unresolved literal as the dtype of the column at schema resolution and builds the fill as
//! another, and panics at execution, so that the engine that asks it ends its process. The same
//! shift of every other column, and of a temporal column given a fill that Polars casts, gives a
//! column. The grid crosses every column of a class with every fill in a select and in the
//! aggregates of a group by, and holds the walk to what Polars does with each.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern};
use dageist_polars_fuzz::doc::{
    call, column, column_call, expression_from, float_literal, integer_literal, named, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::DataType;
use serde_json::{Value, json};

use super::literals_without_dtype;

/// Where the shift is evaluated.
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
    column: Option<Column>,
    fill: Option<Value>,
    count: Option<Option<i64>>,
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

/// The columns the shift is asked of: every `Date`, `Datetime`, `Duration` and `Time` of the world,
/// and an integer, a float and a string for the shifts that answer.
pub(super) fn columns() -> Choices<Column> {
    World::get().classes("column").keep_unless(|label, column| {
        let temporal = matches!(
            column.dtype,
            DataType::Date | DataType::Datetime(..) | DataType::Duration(..) | DataType::Time
        );
        (!temporal && !matches!(label, "Int64" | "Float64" | "String")).then(|| {
            "its shift is not the shift of a temporal column, and the three beside the temporal \
             columns hold the shifts that answer"
                .to_owned()
        })
    })
}

pub(super) fn literal_of(class: Representative) -> Value {
    literals::one_of(class)
        .expect("a literal of the class")
        .expression()
}

/// What fills the rows the shift leaves: literals whose dtype Polars leaves unresolved, alone and
/// through the methods of the grid of the unresolved literals, and values of a dtype of their own.
pub(super) fn fills() -> Choices<Value> {
    let mut axis = Choices::new("fill");
    for (label, number) in [
        ("an open integer", integer_literal(1)),
        ("an open number with a fraction", float_literal(0.5)),
    ] {
        for (calls, methods) in literals_without_dtype::calls()
            .into_iter()
            .filter(|(label, methods)| methods.len() <= 1 && !label.contains(", "))
        {
            let label = format!("{label}, {calls}");
            if label.starts_with("an open number with a fraction")
                && matches!(calls.as_str(), "Expr.product" | "Expr.cum_prod")
            {
                axis = axis.leave_out(
                    label,
                    "Polars resolves the product of a float literal without an explicit dtype as \
                     Int64 at schema resolution and executes it as Float64, and panics where a \
                     kernel reads the resolved dtype: every group by or window that holds it, \
                     whatever it fills. The shift of a select answers it. It is a panic of its \
                     own, not a cell of the shift's fill, and the walk does not refuse it yet",
                );
                continue;
            }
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
        ("an Int32 literal", literal_of(Representative::Int32)),
        ("an Int64 literal", literal_of(Representative::Int64)),
        ("a Float32 literal", literal_of(Representative::Float32)),
        ("a Float64 literal", literal_of(Representative::Float64)),
    ] {
        axis = axis.with(label, value);
    }
    axis.leave_out(
        "a null typed without a dtype, or of the dtype Null",
        "the table of the schema refuses the cast of an integer to the dtype Null for a shift's \
         fill, where Polars folds the null: a line of the grids of the literals names it",
    )
}

/// How many rows the shift moves by: the default of one, and counts that keep some of the three
/// rows of the table and fill the rest, none of them or all of them.
pub(super) fn counts() -> Choices<Option<i64>> {
    Choices::of(
        "count",
        [
            ("the default of one", None),
            ("1", Some(1)),
            ("-1", Some(-1)),
            ("2", Some(2)),
            ("0", Some(0)),
            ("3", Some(3)),
            ("-3", Some(-3)),
            ("100", Some(100)),
        ],
    )
}

fn case(point: &Point) -> Result<Case, String> {
    let context = point.context.ok_or("no context")?;
    let held = point.column.as_ref().ok_or("no column")?;
    let mut arguments = json!({ "fill_value": point.fill.clone().ok_or("no fill")? });
    if let Some(count) = point.count.ok_or("no count")? {
        arguments["n"] = integer_literal(count);
    }
    let shifted = expression_from(column_call(&held.name), vec![call("Expr.shift", arguments)]);
    let working = World::get().of(&[&held.label]);
    match context {
        Context::Select => Case::of_step(
            "LazyFrame.select",
            json!({ "named_exprs": named(vec![("out", shifted)]) }),
            working,
            Connections::new(),
        ),
        Context::Aggregate => Case::of_grouping(
            json!({ "by": json!({ "list": [column("n")] }) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", shifted)]) }),
            )],
            working,
            Connections::new(),
        ),
    }
}

fn known() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("count", ["0", "3", "-3", "100"]),
            "Polars panics where a shift keeps some of the rows of a Datetime and fills the others \
             with a literal without an explicit dtype, and gives a column where the count keeps \
             none of the three rows, or all of them, which the rows decide and the walk does not \
             read: it refuses every such shift, stricter by design where the count keeps none, or \
             all, of the rows",
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "an aggregate of a group")
                .one_of("count", ["the default of one", "1", "-1", "2"]),
            "Polars answers a shift of a Datetime filled with a literal without an explicit dtype \
             in the aggregates of a group by, where it evaluates the shift of the values of a \
             group and fills as it casts, and panics in other contexts: the walk requires a fill \
             with an explicit dtype for the shift of a temporal column in every context, by \
             design, since following every context and every method that reads the values was not \
             tractable",
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
    ];
    known.push(super::samples::known_a_sample_given_a_column(
        Pattern::new().contains_one_of("fill", ["Expr.sample"]),
    ));
    known
}

#[test]
fn a_shift_filled_with_an_unresolved_literal_is_what_polars_says_for_every_column() {
    let question = Question::any_refusal().at(Depth::Execution);
    Grid::<Point>::new("shift-fill")
        .axis(contexts(), |point, context| point.context = Some(*context))
        .axis(columns(), |point, held| point.column = Some(held.clone()))
        .axis(fills(), |point, fill| point.fill = Some(fill.clone()))
        .axis(counts(), |point, count| point.count = Some(*count))
        .judge(|point| question.judge(case(point)))
        .assert_agree(&known(), 200);
}
