//! A round by a length that is none in the unit of a moment, in the element of a pivot's
//! aggregate, which is the one place the walk meets a value that no column of the step holds.
//!
//! Polars divides by the length in the unit of the moment and panics where it is none, so the
//! question of a duration is asked of the unit that the value before the call has. Where the walk
//! could not tell the unit and asked of nanoseconds, a round by a length of nanoseconds on a
//! moment counted in microseconds would reach Polars; the grid holds that it does not: the walk
//! refuses exactly the cells Polars refuses, every unit of the moment against every length.

use dageist_fuzz::grid::{Choices, Grid, Verdicts};
use dageist_polars_fuzz::doc::{call, chain, text};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Outcome, Question};
use polars::prelude::{DataFrame, DataType, NamedFrom, Series, TimeUnit, df};
use serde_json::json;

#[derive(Default)]
struct Point {
    unit: Option<TimeUnit>,
    length: Option<&'static str>,
}

fn working(unit: TimeUnit) -> DataFrame {
    let moments = Series::new("v".into(), [Some(1_000_000_000_i64), Some(2_000_000_000)])
        .cast(&DataType::Datetime(unit, None))
        .expect("moments");
    DataFrame::new(
        2,
        vec![
            Series::new("k".into(), ["a", "a"]).into(),
            Series::new("g".into(), ["x", "y"]).into(),
            moments.into(),
        ],
    )
    .expect("a table of two rows")
}

fn case(point: &Point) -> Result<Case, String> {
    let unit = point.unit.expect("a unit");
    let length = point.length.expect("a length");
    Case::of_step(
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["g"] },
            "on_columns": { "table": "on_g" },
            "index": { "columns": ["k"] },
            "values": { "columns": ["v"] },
            "aggregate_function": chain(
                call("polars.element", json!({})),
                vec![
                    call("Expr.first", json!({})),
                    call("Expr.dt.round", json!({ "every": text(length) })),
                ],
            ),
        }),
        working(unit),
        Connections::new().table("on_g", df!("g" => ["x", "y"]).expect("the values")),
    )
}

fn verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal().at(Depth::Rows);
    Grid::<Point>::new("round-in-a-pivot-aggregate")
        .axis(
            Choices::of(
                "unit",
                [
                    ("ns", TimeUnit::Nanoseconds),
                    ("us", TimeUnit::Microseconds),
                    ("ms", TimeUnit::Milliseconds),
                ],
            ),
            |point, unit| point.unit = Some(*unit),
        )
        .axis(
            Choices::of(
                "length",
                ["0d", "1ns", "999ns", "1us", "999us", "1ms", "1d"].map(|length| (length, length)),
            ),
            |point, length| point.length = Some(*length),
        )
        .judge(|point| question.judge(case(point)))
}

#[test]
fn a_round_in_the_element_of_a_pivots_aggregate_is_held_to_polars_in_every_unit() {
    verdicts().assert_agree(&[], 21);
}
