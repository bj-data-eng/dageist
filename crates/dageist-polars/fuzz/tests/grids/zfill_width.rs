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
use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{call, chain, column, column_then, fraction, whole};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::places::places;
use dageist_polars_fuzz::world::World;
use polars::prelude::{DataType, Expr, NULL, NamedFrom, Series, col, lit};
use serde_json::{Value, json};

use super::panic_support::{
    Cell, Kind, Made, Verdict, at, polars_of, ran, sort, tables, with_worker,
};
use super::support;

/// The most characters a text is padded to that the engine takes.
const MOST: i64 = 65_535;

/// The widest a cell is run on: a width of this over three rows makes about 300,000 characters.
const MOST_RUN: i64 = 100_000;

/// The characters of the long texts: far more than the texts of the world hold, and few enough that
/// three rows of them padded to the widest width a cell is run on make about 300,000 characters.
const LONG: usize = 5_000;

/// Where the width comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A number typed in.
    Typed,
    /// A column of the table.
    Rows,
    /// A sum of two numbers typed in, which reads no column and which the walk does not read.
    Sum,
}

/// A width, as the cell gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Width {
    /// A whole number.
    Whole(i64),
    /// A number with a fraction, which Polars cuts to a whole number.
    Fraction(f64),
    /// No number.
    Null,
}

impl Width {
    /// The characters a cell is asked of Polars for, where it is asked: the width, if it is one.
    fn asked(self) -> Option<i64> {
        match self {
            Self::Whole(width) => Some(width),
            Self::Fraction(_) | Self::Null => Some(0),
        }
    }
}

/// The texts the width pads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Text {
    /// The texts of the world, of a character each.
    Short,
    /// Texts of 5,000 characters, which a width past the most pads where Polars takes it.
    Long,
}

#[derive(Default)]
struct Point {
    place: Option<Context>,
    width: Option<Width>,
    source: Option<Source>,
    text: Option<Text>,
    rows: Option<usize>,
}

fn widths() -> Choices<Width> {
    Choices::of(
        "width",
        [
            ("below nothing", Width::Whole(-1)),
            ("none", Width::Whole(0)),
            ("one", Width::Whole(1)),
            ("under the most", Width::Whole(MOST - 1)),
            ("the most", Width::Whole(MOST)),
            ("a half past the most", Width::Fraction(65_535.5)),
            ("one past the most", Width::Whole(MOST + 1)),
            ("a half past one past the most", Width::Fraction(65_536.5)),
            ("two past the most", Width::Whole(MOST + 2)),
            ("a hundred thousand", Width::Whole(100_000)),
            ("2^32", Width::Whole(1 << 32)),
            ("the most a whole number holds", Width::Whole(i64::MAX)),
            ("null", Width::Null),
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

fn texts() -> Choices<Text> {
    Choices::of(
        "text",
        [
            ("short texts", Text::Short),
            ("texts of 5,000 characters", Text::Long),
        ],
    )
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

/// The width a document says, typed in or as the sum of two numbers typed in.
fn width_json(width: Width, source: Source) -> Value {
    let null = || {
        literals::null_of(Representative::Int64)
            .expect("a null of a whole dtype")
            .expression()
    };
    match (source, width) {
        (Source::Rows, _) => column("w"),
        (Source::Typed, Width::Whole(width)) => whole(width),
        (Source::Typed, Width::Fraction(width)) => fraction(width),
        (Source::Typed, Width::Null) => null(),
        (Source::Sum, Width::Whole(width)) => chain(
            call("polars.lit", json!({ "value": { "integer": width - 1 } })),
            vec![call("Expr.add", json!({ "other": whole(1) }))],
        ),
        (Source::Sum, Width::Fraction(width)) => chain(
            call("polars.lit", json!({ "value": { "float": width - 1.0 } })),
            vec![call("Expr.add", json!({ "other": whole(1) }))],
        ),
        (Source::Sum, Width::Null) => {
            let first = null();
            chain(
                first["expression"]["start"].clone(),
                vec![call("Expr.add", json!({ "other": whole(1) }))],
            )
        }
    }
}

/// The width written for Polars, which reads the column of widths under the name `prefix` gives it.
fn width_native(width: Width, source: Source, prefix: &str) -> Expr {
    match (source, width) {
        (Source::Rows, _) => col(format!("{prefix}w")),
        (Source::Typed, Width::Whole(width)) => lit(width),
        (Source::Typed, Width::Fraction(width)) => lit(width),
        (Source::Typed, Width::Null) => lit(NULL).cast(DataType::Int64),
        (Source::Sum, Width::Whole(width)) => lit(width - 1) + lit(1),
        (Source::Sum, Width::Fraction(width)) => lit(width - 1.0) + lit(1),
        (Source::Sum, Width::Null) => lit(NULL).cast(DataType::Int64) + lit(1),
    }
}

/// The call: the texts of the cell, padded to the width.
fn made(width: Width, source: Source, text: Text) -> Made {
    let name = match text {
        Text::Short => World::get().column("String").name.clone(),
        Text::Long => "long".to_owned(),
    };
    let length = width_json(width, source);
    let named = name.clone();
    Made {
        json: column_then(
            &name,
            vec![call("Expr.str.zfill", json!({ "length": length }))],
        ),
        native: Box::new(move |prefix| {
            col(format!("{prefix}{named}"))
                .str()
                .zfill(width_native(width, source, prefix))
        }),
        text: true,
    }
}

/// The column of the widths the rows hold, each row the same.
fn widths_held(width: Width) -> Series {
    match width {
        Width::Whole(width) => Series::new("w".into(), [width; 3]),
        Width::Fraction(width) => Series::new("w".into(), [width; 3]),
        Width::Null => Series::new("w".into(), [None::<i64>; 3]),
    }
}

fn cell(point: &Point) -> Result<Cell, String> {
    let context = point.place.expect("a place");
    let width = point.width.expect("a width");
    let source = point.source.expect("a source");
    let text = point.text.expect("a text");
    let rows = point.rows.expect("a table");
    let label = World::get().column("String").label.clone();
    let long = Series::new("long".into(), [&*"x".repeat(LONG); 3]);
    let (table, other) = tables(&[label.as_str()], &[widths_held(width), long], rows);
    at(context, made(width, source, text), table, other)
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
    // What a cell makes is counted before Polars is asked of it: three rows of the wider of the width
    // and the long texts, and none over no rows.
    let polars = (rows == 0 || width.asked().is_some_and(|width| width <= MOST_RUN))
        .then(|| polars_of(&cell));
    let judged = Judged::new(sort(&cell, context, &engine, polars.as_ref())).decided_by("the rows");
    with_worker(&cell, &engine, judged)
}

fn known() -> Vec<Known<Kind>> {
    let mut known = vec![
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
            Pattern::new().one_of(
                "width",
                ["one past the most", "a half past one past the most"],
            ),
            "Polars panics on the padding, the width less the characters of the text, and every text \
             of the table holds a character at least, so that a width one past the most, or a half \
             more, which it cuts to a whole number, pads them to 65,535 at most, which it writes: the \
             engine refuses by the width, which is stricter by design, for the walk cannot tell the \
             texts the rows hold",
        ),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("width", "two past the most")
                .is("text", "texts of 5,000 characters"),
            "a text of 5,000 characters padded to 65,537 has a padding of 60,537, which Polars writes, \
             and the engine refuses by the width, which is stricter by design, for the walk cannot \
             tell the texts the rows hold: the cell holds the width Polars could pad",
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
                .one_of("source", ["typed in", "a sum typed in"])
                .is("table", "no rows")
                .one_of(
                    "width",
                    [
                        "a half past one past the most",
                        "two past the most",
                        "a hundred thousand",
                        "2^32",
                        "the most a whole number holds",
                    ],
                ),
            "a width that is no whole number written out, or is made of numbers typed in, is one value \
             whatever the rows are, which the check reads where the run builds the call and refuses by \
             the limit, while a table of no rows pads no text, so that Polars takes any width over it: \
             stricter by design",
        )
        .saying("Limit(ZfillCharacters"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("width", "below nothing")
                .is("source", "a sum typed in")
                .is("table", "no rows"),
            "the check makes a width of numbers typed in an expression that Polars no longer folds into \
             a literal, so that it converts a width below nothing to a whole number without a sign over \
             a table of no rows too, where it skips the conversion of a literal that no text meets: \
             stricter by design",
        )
        .saying("conversion from"),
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
    ];
    known.extend(known_joins_of_no_rows_in_the_worker());
    known
}

/// A join over tables of no rows, the key of which is a width made of numbers typed in: the
/// engine in process refuses the width, which is stricter by design as the lines above say, and the
/// worker, which reads its tables from Parquet files, joins them to no rows and takes it, as Polars
/// takes any width over a table that pads no text: the scan of a file of no rows is given no key
/// to evaluate, so that the check of the width runs on none.
fn known_joins_of_no_rows_in_the_worker() -> [Known<Kind>; 2] {
    let line = |pattern: Pattern| {
        Known::new(
            Kind::WorkerDiffers,
            pattern
                .one_of("place", ["join_left", "join_left > condition.predicate"])
                .is("table", "no rows"),
            "the engine in process refuses by its limit a width made of numbers typed in as a join's \
             key over tables of no rows, which is stricter by design, and the worker, which reads \
             its tables from Parquet files, gives the join no rows and takes the width, as Polars \
             takes any width over a table that pads no text",
        )
        .saying("what a step's rows say")
        .shared()
    };
    [
        line(Pattern::new().is("source", "a sum typed in").one_of(
            "width",
            [
                "below nothing",
                "one past the most",
                "two past the most",
                "a hundred thousand",
                "2^32",
                "the most a whole number holds",
                "a half past one past the most",
            ],
        )),
        line(
            Pattern::new()
                .is("source", "typed in")
                .is("width", "a half past one past the most"),
        ),
    ]
}

#[test]
fn a_text_padded_with_zeros_past_the_width_polars_writes_is_held_to_polars_in_every_place() {
    const TEST: &str = "zfill_width::a_text_padded_with_zeros_past_the_width_polars_writes_is_held_to_polars_in_every_place";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = super::panic_support::grid_in_a_process_of_its_own::<Point>("zfill-width")
            .axis(places("place"), |point, context| {
                point.place = Some(*context)
            })
            .axis(widths(), |point, width| point.width = Some(*width))
            .axis(sources(), |point, source| point.source = Some(*source))
            .axis(texts(), |point, text| point.text = Some(*text))
            .axis(rows(), |point, rows| point.rows = Some(*rows))
            .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}
