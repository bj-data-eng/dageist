//! The grid of this file asks about a round by a duration that is not a literal. The receiver is a
//! naive `Datetime`, or one in UTC.
//!
//! Polars divides by the duration in the time unit of the `Datetime` where it rounds one of those,
//! and panics where it is zero, in every build. A duration that is a column, or a string made of
//! another, is read at execution, so that no duration the document can tell is zero: the walk
//! refuses a round of such a `Datetime` by such a duration, and holds one by a literal duration to
//! Polars as the question of a duration does. The values are every time unit of a `Datetime`, naive
//! and time-zone-aware, and a `Date`; the durations are literals, read from a column and made of a
//! string.

use dageist_fuzz::grid::{Choices, Known, Pattern, Verdicts};
use dageist_polars_fuzz::doc::{call, column, column_then, many, string_literal};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataType, IntoColumn, NamedFrom, Series};
use serde_json::{Value, json};

use super::support;

/// How `every`, the duration of the round, is given.
#[derive(Clone, Copy)]
enum Every {
    Literal(&'static str),
    Column(&'static str),
    Made(&'static str),
}

#[derive(Default)]
struct Point {
    receiver: Option<Column>,
    every: Option<Every>,
}

fn receivers() -> Choices<Column> {
    let world = World::get().columns("receiver");
    Choices::of(
        "receiver",
        world
            .iter()
            .filter(|(_, column)| matches!(column.dtype, DataType::Date | DataType::Datetime(..)))
            .map(|(label, column)| (label.to_owned(), column.clone())),
    )
    .leave_out(
        "every other dtype of the world",
        "a round is of a date or a datetime",
    )
}

fn lengths() -> Choices<Every> {
    Choices::of(
        "every",
        [
            ("the literal 1ns", Every::Literal("1ns")),
            ("the literal 1ms", Every::Literal("1ms")),
            ("the literal 1d", Every::Literal("1d")),
            ("a column of 1ns", Every::Column("e_nanosecond")),
            ("a column of 1d", Every::Column("e_day")),
            ("a column of 0d", Every::Column("e_nothing")),
            ("a string of 1NS lowercased", Every::Made("1NS")),
            ("a string of 1D lowercased", Every::Made("1D")),
        ],
    )
}

fn every_of(every: Every) -> Value {
    match every {
        Every::Literal(length) => string_literal(length),
        Every::Column(name) => column(name),
        Every::Made(length) => dageist_polars_fuzz::doc::expression_from(
            call("polars.lit", json!({ "value": { "string": length } })),
            vec![call("Expr.str.to_lowercase", json!({}))],
        ),
    }
}

fn case(point: &Point) -> Result<Case, String> {
    let receiver = point.receiver.as_ref().expect("a receiver");
    let every = point.every.expect("a duration");
    let mut working = World::get().of(&[&receiver.label]);
    for (name, length) in [
        ("e_nanosecond", "1ns"),
        ("e_day", "1d"),
        ("e_nothing", "0d"),
    ] {
        working
            .with_column(Series::new(name.into(), [length; 3]).into_column())
            .map_err(|error| error.to_string())?;
    }
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_then(
            &receiver.name,
            vec![call("Expr.dt.round", json!({ "every": every_of(every) }))],
        )]) }),
        working,
        Connections::new(),
    )
}

fn verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal().at(Depth::Execution);
    super::panic_support::grid_in_a_process_of_its_own::<Point>("round-every")
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(lengths(), |point, every| point.every = Some(*every))
        .judge(|point| question.judge(case(point)))
}

fn known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("receiver", "Datetime").one_of(
                "every",
                [
                    "a column of 1ns",
                    "a column of 1d",
                    "a string of 1NS lowercased",
                    "a string of 1D lowercased",
                ],
            ),
            "the duration of a round that is not a string literal is read at execution, and Polars \
             divides by it in the time unit of a naive Datetime or one in UTC, so the walk refuses \
             every round of one by such a duration, those that Polars executes too: stricter by \
             design, as the walk is where Polars panics",
        )
        .saying("`every` is not a literal"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "Date")
                .is("every", "a column of 0d"),
            "a zero duration read from a column is refused by Polars with an error where it rounds \
             a date, at execution, and the walk reads no duration that is not a literal",
        )
        .saying("duration cannot be zero"),
    ]
}

#[test]
fn a_round_by_a_duration_that_is_not_a_literal_is_held_to_polars_on_every_datetime() {
    const TEST: &str = "round_every::a_round_by_a_duration_that_is_not_a_literal_is_held_to_polars_on_every_datetime";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = verdicts();
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 40);
    });
}
