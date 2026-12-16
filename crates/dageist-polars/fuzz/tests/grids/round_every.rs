//! A round by a length that is not typed in, of a moment with no zone or in UTC.
//!
//! Polars divides by the length in the unit of the moment where it rounds one of those, and
//! panics where it is none, in every build. A length that is a column, or a text made of another,
//! is read when the rows run, so that no length the document can tell is nothing: the walk refuses
//! a round of such a moment by such a length, and holds one by a length typed in to Polars as the
//! question of a duration does. The moments are every unit of a `Datetime`, with and without a
//! zone, and a `Date`; the lengths are typed in, read from a column and made of a text.

use dageist_fuzz::grid::{Choices, Known, Pattern, Verdicts};
use dageist_polars_fuzz::doc::{call, column, column_then, many, text};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataType, IntoColumn, NamedFrom, Series};
use serde_json::{Value, json};

use super::support;

/// How the length of the round is given.
#[derive(Clone, Copy)]
enum Every {
    Typed(&'static str),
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
            ("typed 1ns", Every::Typed("1ns")),
            ("typed 1ms", Every::Typed("1ms")),
            ("typed 1d", Every::Typed("1d")),
            ("a column of 1ns", Every::Column("e_nanosecond")),
            ("a column of 1d", Every::Column("e_day")),
            ("a column of 0d", Every::Column("e_nothing")),
            ("a text of 1NS lowercased", Every::Made("1NS")),
            ("a text of 1D lowercased", Every::Made("1D")),
        ],
    )
}

fn every_of(every: Every) -> Value {
    match every {
        Every::Typed(length) => text(length),
        Every::Column(name) => column(name),
        Every::Made(length) => dageist_polars_fuzz::doc::chain(
            call("polars.lit", json!({ "value": { "string": length } })),
            vec![call("Expr.str.to_lowercase", json!({}))],
        ),
    }
}

fn case(point: &Point) -> Result<Case, String> {
    let receiver = point.receiver.as_ref().expect("a receiver");
    let every = point.every.expect("a length");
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
    let question = Question::any_refusal().at(Depth::Rows);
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
                    "a text of 1NS lowercased",
                    "a text of 1D lowercased",
                ],
            ),
            "the length of a round that is no text typed in is read when the rows run, and Polars \
         divides by it in the unit of a moment with no zone or in UTC, so the walk refuses every \
         round of one by such a length, those that Polars runs too: stricter by design, as the \
         walk is where Polars panics",
        )
        .saying("`every` is not a literal"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "Date")
                .is("every", "a column of 0d"),
            "a length of nothing read from a column is refused by Polars with an error where it \
             rounds a date, when it runs the rows, and the walk reads no length that is not typed in",
        )
        .saying("duration cannot be zero"),
    ]
}

#[test]
fn a_round_by_a_length_that_is_not_typed_in_is_held_to_polars_on_every_moment() {
    const TEST: &str =
        "round_every::a_round_by_a_length_that_is_not_typed_in_is_held_to_polars_on_every_moment";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = verdicts();
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 40);
    });
}
