//! The grid of this file asks about a round by a duration that is zero in the time unit of a
//! `Datetime`. The round stands in the element of the aggregate of a pivot. That is the one context
//! where the walk meets a value that no column of the step holds.
//!
//! Polars divides by the duration in the time unit of the `Datetime` and panics where it is zero,
//! so the question of a duration is asked of the time unit that the value before the call has.
//! Where the walk could not tell the time unit and asked of nanoseconds, a round by a duration of
//! nanoseconds on a `Datetime` in microseconds would reach Polars; the grid holds that it does not:
//! the walk refuses exactly the cells Polars refuses, every time unit of the `Datetime` against
//! every duration.

use dageist_fuzz::grid::{Choices, Grid, Verdicts};
use dageist_polars_fuzz::doc::{call, expression_from, string_literal};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Outcome, Question};
use polars::prelude::{DataFrame, DataType, NamedFrom, Series, TimeUnit, df};
use serde_json::json;

#[derive(Default)]
struct Point {
    unit: Option<TimeUnit>,
    length: Option<&'static str>,
}

fn working(unit: TimeUnit) -> DataFrame {
    let datetimes = Series::new("v".into(), [Some(1_000_000_000_i64), Some(2_000_000_000)])
        .cast(&DataType::Datetime(unit, None))
        .expect("datetimes");
    DataFrame::new(
        2,
        vec![
            Series::new("k".into(), ["a", "a"]).into(),
            Series::new("g".into(), ["x", "y"]).into(),
            datetimes.into(),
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
            "aggregate_function": expression_from(
                call("polars.element", json!({})),
                vec![
                    call("Expr.first", json!({})),
                    call("Expr.dt.round", json!({ "every": string_literal(length) })),
                ],
            ),
        }),
        working(unit),
        Connections::new().table("on_g", df!("g" => ["x", "y"]).expect("the values")),
    )
}

fn verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal().at(Depth::Execution);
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
