//! A text padded with zeros to a width, at and past the most Polars writes, typed in and from the
//! rows, in every place an expression stands, over a table of no rows and of three.
//!
//! Polars writes the zeros of `str.zfill` through a formatting width of 16 bits, and panics where
//! the width less the characters of the text is more than 65,535. The engine refuses a width past
//! 65,535 before Polars pads: the walk by the rule `zfill-width-fits` where the width is typed in,
//! and the run by a typed limit where the rows decide it. Polars is asked of the plan written by
//! hand, with no check in it, wherever the call makes no more than a few hundred thousand
//! characters, which a width of 100,000 over three rows is the most of, and over no rows, which make
//! none; a width past that over rows is judged from its count, which no cell runs.

use dageist_catalog::allowed::Context;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{call, chain, column, column_then, whole};
use dageist_polars_fuzz::places::places;
use dageist_polars_fuzz::world::World;
use polars::prelude::{NamedFrom, Series, col, lit};
use serde_json::json;

use super::panic_support::{Cell, Kind, Made, Verdict, at, polars_says, ran, sort, tables};
use super::support;

/// The most characters a text is padded to that the engine takes.
const MOST: i64 = 65_535;

/// The widest a cell is run on: a width of this over three rows makes about 300,000 characters.
const MOST_RUN: i64 = 100_000;

/// Where the width comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A whole number typed in.
    Typed,
    /// A column of the table.
    Rows,
    /// A sum of two numbers typed in, which reads no column and which the walk does not read.
    Sum,
}

#[derive(Default)]
struct Point {
    place: Option<Context>,
    width: Option<i64>,
    source: Option<Source>,
    rows: Option<usize>,
}

fn widths() -> Choices<i64> {
    Choices::of(
        "width",
        [
            ("none", 0),
            ("one", 1),
            ("under the most", MOST - 1),
            ("the most", MOST),
            ("one past the most", MOST + 1),
            ("two past the most", MOST + 2),
            ("a hundred thousand", 100_000),
            ("2^32", 1 << 32),
            ("the most a whole number holds", i64::MAX),
        ],
    )
}

fn sources() -> Choices<Source> {
    Choices::of(
        "source",
        [
            ("typed in", Source::Typed),
            ("the rows", Source::Rows),
            ("a sum typed in", Source::Sum),
        ],
    )
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

/// The call: the text of the world, padded to the width.
fn made(width: i64, source: Source) -> Made {
    let text = World::get().column("String").name.clone();
    let length = match source {
        Source::Typed => whole(width),
        Source::Rows => column("w"),
        Source::Sum => chain(
            call("polars.lit", json!({ "value": { "integer": width - 1 } })),
            vec![call("Expr.add", json!({ "other": whole(1) }))],
        ),
    };
    let named = text.clone();
    Made {
        json: column_then(
            &text,
            vec![call("Expr.str.zfill", json!({ "length": length }))],
        ),
        native: Box::new(move |prefix| {
            let length = match source {
                Source::Typed => lit(width),
                Source::Rows => col(format!("{prefix}w")),
                Source::Sum => lit(width - 1) + lit(1),
            };
            col(format!("{prefix}{named}")).str().zfill(length)
        }),
        text: true,
    }
}

fn cell(point: &Point) -> Result<Cell, String> {
    let context = point.place.expect("a place");
    let width = point.width.expect("a width");
    let source = point.source.expect("a source");
    let rows = point.rows.expect("a table");
    let label = World::get().column("String").label.clone();
    let (table, other) = tables(
        &[label.as_str()],
        &[Series::new("w".into(), [width; 3])],
        rows,
    );
    at(context, made(width, source), table, other)
}

fn judged(point: &Point) -> Judged<Verdict> {
    let context = point.place.expect("a place");
    let width = point.width.expect("a width");
    let cell = match cell(point) {
        Ok(cell) => cell,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let engine = ran(&cell);
    let rows = point.rows.expect("a table");
    let polars = (rows == 0 || width <= MOST_RUN).then(|| polars_says(&cell.native));
    Judged::new(sort(&cell, context, &engine, polars.as_ref())).decided_by("the rows")
}

fn known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::FromTheCount,
            Pattern::new().one_of("width", ["2^32", "the most a whole number holds"]),
            "a width this far past what Polars writes is not asked of it over rows: the cell is judged \
             from its count, and the engine refuses it in a typed way, by the rule where the width is \
             typed in and by the limit where the rows decide it",
        )
        .saying("the engine refuses it in a typed way"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("width", "one past the most"),
            "Polars panics on the padding, the width less the characters of the text, and every text \
             of the table holds a character at least, so that a width one past the most pads them to \
             65,535 at most, which it writes: the engine refuses by the width, which is stricter by \
             design, for the walk cannot tell the texts the rows hold",
        ),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("source", "typed in")
                .is("table", "no rows")
                .one_of(
                    "width",
                    [
                        "one past the most",
                        "two past the most",
                        "a hundred thousand",
                        "2^32",
                        "the most a whole number holds",
                    ],
                ),
            "a table of no rows pads no text, so that Polars takes any width over it, and a width \
             typed in past the most is refused by the walk, which tells no rows: stricter by design",
        )
        .saying("zfill-width-fits"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("source", "a sum typed in")
                .is("table", "no rows")
                .one_of(
                    "width",
                    [
                        "two past the most",
                        "a hundred thousand",
                        "2^32",
                        "the most a whole number holds",
                    ],
                ),
            "a width made of numbers typed in is one value whatever the rows are, which the check \
             reads where the run builds the call and refuses by the limit, while a table of no rows \
             pads no text, so that Polars takes any width over it: stricter by design",
        )
        .saying("Limit(ZfillCharacters"),
        Known::new(
            Kind::Stricter,
            Pattern::new().starts("place", "having").is("table", "no rows"),
            "a table of no rows has no group to evaluate a having's predicate for, so that Polars \
             takes a predicate that gives a list for each group, and the walk refuses it by the rule \
             having-gives-one-value, whatever it holds: stricter by design, where Polars skips a part",
        )
        .saying("having-gives-one-value"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("place", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, at every width, the call's own or \
             none: Polars takes the condition as a Boolean, and no width is why it is refused",
        )
        .saying("filter-predicate-is-boolean"),
    ]
}

#[test]
fn a_text_padded_with_zeros_past_the_width_polars_writes_is_held_to_polars_in_every_place() {
    const TEST: &str = "zfill_width::a_text_padded_with_zeros_past_the_width_polars_writes_is_held_to_polars_in_every_place";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = Grid::<Point>::new("zfill-width")
            .axis(places("place"), |point, context| {
                point.place = Some(*context)
            })
            .axis(widths(), |point, width| point.width = Some(*width))
            .axis(sources(), |point, source| point.source = Some(*source))
            .axis(rows(), |point, rows| point.rows = Some(*rows))
            .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}
