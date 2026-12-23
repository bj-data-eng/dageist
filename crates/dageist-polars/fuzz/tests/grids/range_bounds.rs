//! The grids of this file hold to Polars the two bounds of a range whose dtypes decide what it
//! gives: each temporal dtype of every time unit, naive, in `UTC` and in zones other than `UTC`,
//! beside each other, and a null, a `Duration`, an integer and a string.
//!
//! What the grid of `linear_space` crosses: each pair of those columns, each bound the first value
//! of its column, in each of Polars' engines, with three samples.
//!
//! What the grid of `datetime_range` crosses: the same pairs and engines, with the interval of a
//! day. It holds the dtype that the walk claims in full, with its time unit and time zone, to the
//! one that Polars gives. The first values are at most a day apart, so a range is at most two
//! values.
//!
//! What it leaves out: a table with no rows, where the first value of a column is a null, which
//! Polars refuses at execution as a bound, whatever its dtype.

use dageist_fuzz::grid::{Choices, Grid, Judged};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Outcome, Question, exact_root_dtype_difference,
};
use polars::prelude::Engine;
use serde_json::{Value, json};

use super::date_diff::{pair_columns, pair_table};

/// The columns of [`pair_columns`], as an axis named `name`.
fn pair_axis(name: &'static str) -> Choices<&'static str> {
    Choices::of(
        name,
        pair_columns()
            .into_iter()
            .map(|(column, _)| (column, column)),
    )
}

/// The first value of the column `name`.
fn first(name: &str) -> Value {
    then(column(name), [call("Expr.first", json!({}))])
}

/// The question of the grids, which reads no table with no rows: see the module doc.
fn question(engine: Engine) -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .on(engine)
}

#[test]
fn linear_space_takes_the_bounds_of_the_dtypes_polars_takes() {
    Grid::<(&'static str, &'static str, Option<Engine>)>::new("range-bounds-linear-space")
        .axis(pair_axis("start"), |point, name| point.0 = name)
        .axis(pair_axis("end"), |point, name| point.1 = name)
        .axis(axes::engines(), |point, engine| point.2 = Some(*engine))
        .judge(|(start, end, engine)| {
            let range = expression_from(
                call(
                    "polars.linear_space",
                    json!({
                        "start": first(start),
                        "end": first(end),
                        "num_samples": doc::integer_literal(3),
                    }),
                ),
                Vec::new(),
            );
            question(engine.expect("an engine")).judge(Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![range]) }),
                pair_table(),
                Connections::new(),
            ))
        })
        .assert_agree(&[], 500);
}

#[test]
fn datetime_range_claims_the_dtype_that_polars_gives_of_the_bounds_of_each_dtype() {
    Grid::<(&'static str, &'static str, Option<Engine>)>::new("range-bounds-datetime-range")
        .axis(pair_axis("start"), |point, name| point.0 = name)
        .axis(pair_axis("end"), |point, name| point.1 = name)
        .axis(axes::engines(), |point, engine| point.2 = Some(*engine))
        .judge(|(start, end, engine)| {
            let range = expression_from(
                call(
                    "polars.datetime_range",
                    json!({ "start": first(start), "end": first(end) }),
                ),
                Vec::new(),
            );
            let case = Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![range]) }),
                pair_table(),
                Connections::new(),
            );
            let difference = case.as_ref().ok().and_then(exact_root_dtype_difference);
            let judged = question(engine.expect("an engine")).judge(case);
            match (judged.outcome(), difference) {
                (Outcome::BothAllow, Some(difference)) => {
                    Judged::new(Outcome::DtypeDiffers(difference))
                }
                _ => judged,
            }
        })
        .assert_agree(&[], 500);
}
