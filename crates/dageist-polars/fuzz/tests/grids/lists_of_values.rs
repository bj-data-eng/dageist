//! The grids of this file hold to Polars what `polars.list` and `Expr.repeat_by` make of a numeric
//! literal without an explicit dtype. Polars keeps such a literal dynamic in the list it makes, so
//! that a value taken out of the list again adapts to the column beside it: `pl.lit(100)` in a
//! list, taken out by `list.first` and added to an `Int8` column, gives `Int8`. The walk keeps that
//! fact or says that it cannot tell, so the grid holds the dtype the walk gives at the end of each
//! expression to the dtype Polars gives, where the walk gives one.
//!
//! The other facts of the two functions are held by the grids of `gathering.rs`, for
//! `polars.list`.
//!
//! What the grid crosses:
//!
//! - the integers and the floats at the edges of the dtypes, each without an explicit dtype;
//! - how the list is made of the literal;
//! - every method of the `list` namespace and `Expr.explode`, given what it needs, some of which
//!   take a value out of the list;
//! - the column that the value taken out is added to, of an integer dtype narrower and wider than
//!   the dtype the literal falls back to, and of a float dtype narrower than it;
//! - each of Polars' engines, on a table with rows and on one with none.
//!
//! What the axes leave out, and why: a literal of a numeric value that no method of the tables
//! reads, such as a string or a Boolean, keeps no dynamic dtype.

use dageist_catalog::{Applies, Entry};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::Engine;
use serde_json::{Map, Value, json};

/// How the list is made of the literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Made {
    /// `polars.list` of the literal alone.
    ListOfTheLiteral,
    /// `polars.list` of the column the value is added to and the literal.
    ListBesideTheColumn,
}

/// One cell of the grid.
#[derive(Default)]
struct Point {
    literal: Option<Written>,
    made: Option<Made>,
    method: Option<&'static Entry>,
    beside: Option<Column>,
    engine: Option<Engine>,
}

/// The column that holds the counts of the rows, which `repeat_by` takes.
const COUNTS: &str = "Int64";

/// The integers and the floats at the edges, without an explicit dtype.
fn numbers() -> Choices<Written> {
    let mut axis = Choices::new("literal");
    for values in [
        literals::of_run(literals::edge_integers(), 8),
        literals::of_run(literals::edge_floats(), 8),
    ] {
        for (label, written) in values.iter() {
            axis = axis.with(label.to_owned(), written.clone());
        }
    }
    axis.leave_out(
        "a value that is no number",
        "a string, a Boolean or a null keeps no dynamic dtype",
    )
}

/// The methods of the `list` namespace and `explode`, which take what the list holds.
fn methods() -> Choices<&'static Entry> {
    axes::entries("method", Applies::Expression).keep_unless(|id, _| {
        (!(id.starts_with("Expr.list.") || id == "Expr.explode"))
            .then(|| "it takes nothing out of a list".to_owned())
    })
}

/// The columns the value taken out is added to.
fn beside() -> Choices<Column> {
    World::get().classes("column").keep_unless(|label, _| {
        (!["Int8", "Int64", "Float32"].contains(&label)).then(|| {
            "the literal falls back to `Int32` or `Float64`, so that a column of `Int8`, `Int64` \
             or `Float32` tells whether it stayed dynamic"
                .to_owned()
        })
    })
}

/// The method that follows the list, given what it needs.
fn method_of(entry: &'static Entry, held: &Column) -> Result<Value, String> {
    let mut arguments = Map::new();
    for parameter in entry.parameters() {
        if parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler_of(entry, parameter, Some(held))?,
            );
        }
    }
    Ok(call(entry.id().as_str(), Value::Object(arguments)))
}

impl Point {
    fn case(&self) -> Result<Case, String> {
        let literal = self.literal.as_ref().ok_or("no literal")?;
        let entry = self.method.ok_or("no method")?;
        let beside = self.beside.as_ref().ok_or("no column")?;
        let literal = literal.expression(None);
        let made = match self.made.ok_or("no way")? {
            Made::ListOfTheLiteral => {
                expression_from(call("polars.list", json!({ "exprs": literal })), Vec::new())
            }
            Made::ListBesideTheColumn => expression_from(
                call(
                    "polars.list",
                    json!({ "exprs": column(&beside.name), "more_exprs": many(vec![literal]) }),
                ),
                Vec::new(),
            ),
        };
        let taken = then(
            made,
            [
                method_of(entry, beside)?,
                call("Expr.add", json!({ "other": column(&beside.name) })),
            ],
        );
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![taken]) }),
            World::get().of(&[beside.label.as_str(), COUNTS]),
            Connections::new(),
        )
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes()
        .cannot_tell(|_| true)
}

fn judged(point: &Point) -> Judged<Outcome> {
    let case = point.case();
    let difference = case.as_ref().ok().and_then(exact_end_dtype_difference);
    let judged = question().on(point.engine.expect("an engine")).judge(case);
    match (judged.outcome(), difference) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn dynamic_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("lists-of-a-literal-without-a-dtype")
        .axis(numbers(), |point, literal| {
            point.literal = Some(literal.clone());
        })
        .axis(
            Choices::of(
                "made by",
                [
                    ("list of the literal", Made::ListOfTheLiteral),
                    (
                        "list of the column and the literal",
                        Made::ListBesideTheColumn,
                    ),
                ],
            ),
            |point, made| point.made = Some(*made),
        )
        .axis(methods(), |point, entry| point.method = Some(entry))
        .axis(beside(), |point, beside| {
            point.beside = Some(beside.clone())
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// What the walk and Polars say apart, each with why.
fn known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().starts("made by", "list "),
            "Polars keeps a numeric literal without an explicit dtype dynamic in the list \
             `polars.list` makes of it, and gives rows of another dtype than the schema says \
             beside a column, so the walk leaves the dtype of the list not known, and cannot tell \
             what the methods after it give (#227)",
        )
        .saying("the dtype of an argument of `polars.list` is not known"),
    ]
}

#[test]
fn a_value_taken_out_of_a_list_of_a_literal_without_a_dtype_is_what_polars_says() {
    dynamic_grid().assert_agree(&known(), 100);
}
