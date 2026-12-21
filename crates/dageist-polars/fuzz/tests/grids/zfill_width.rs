//! The grid of this file asks about a string padded with zeros to a width. The widths are at and
//! past the largest that Polars writes, and each is a literal or a value read from the table. The
//! grid asks in every context, with zero rows and with three rows.
//!
//! Polars writes the zeros of `str.zfill` through a formatting width of 16 bits, and panics where
//! the width less the characters of the string is more than 65,535. The engine refuses a width past
//! 65,535 before Polars pads: the walk by the rule `zfill-width-fits` where the width is a literal,
//! and the execution by a typed limit where the rows decide it. Polars is asked of the query
//! written by hand, with no check in it, wherever the call makes no more than a few hundred
//! thousand characters, which a width of 100,000 over three rows is the most of, and over zero
//! rows, which make none; a width past that over rows is judged from its count, which no cell
//! executes.

use dageist_catalog::allowed::Context;
use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::contexts::contexts;
use dageist_polars_fuzz::doc::{
    call, column, column_then, expression_from, float_literal, integer_literal,
};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::World;
use polars::prelude::{DataType, Expr, NULL, NamedFrom, Series, col, lit};
use serde_json::{Value, json};

use super::panic_support::{
    Cell, Kind, Made, Verdict, at, polars_of, ran, sort, tables, with_worker,
};
use super::support;

/// The most characters a string is padded to that the engine accepts.
const MOST: i64 = 65_535;

/// The widest a cell is executed on: a width of this over three rows makes about 300,000
/// characters.
const MOST_RUN: i64 = 100_000;

/// The characters of the long strings: far more than the strings of the world hold, and few enough
/// that three rows of them padded to the widest width a cell is executed on make about 300,000
/// characters.
const LONG: usize = 5_000;

/// Where the width comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A numeric literal.
    Literal,
    /// A column of the table.
    Rows,
    /// A sum of two numeric literals, which reads no column and which the walk does not read.
    Sum,
}

/// A width, as the cell gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Width {
    /// An integer.
    Integer(i64),
    /// A float, which Polars truncates to an integer.
    Float(f64),
    /// A null.
    Null,
}

impl Width {
    /// The characters a cell is asked of Polars for, where it is asked: the width, if it is one.
    fn asked(self) -> Option<i64> {
        match self {
            Self::Integer(width) => Some(width),
            Self::Float(_) | Self::Null => Some(0),
        }
    }
}

/// The strings the width pads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaddedString {
    /// The strings of the world, of a character each.
    Short,
    /// Strings of 5,000 characters, which a width past the most pads where Polars accepts it.
    Long,
}

#[derive(Default)]
struct Point {
    context: Option<Context>,
    width: Option<Width>,
    source: Option<Source>,
    string: Option<PaddedString>,
    rows: Option<usize>,
}

fn widths() -> Choices<Width> {
    Choices::of(
        "width",
        [
            ("below nothing", Width::Integer(-1)),
            ("none", Width::Integer(0)),
            ("one", Width::Integer(1)),
            ("under the most", Width::Integer(MOST - 1)),
            ("the most", Width::Integer(MOST)),
            ("a half past the most", Width::Float(65_535.5)),
            ("one past the most", Width::Integer(MOST + 1)),
            ("a half past one past the most", Width::Float(65_536.5)),
            ("two past the most", Width::Integer(MOST + 2)),
            ("a hundred thousand", Width::Integer(100_000)),
            ("2^32", Width::Integer(1 << 32)),
            ("the most an integer holds", Width::Integer(i64::MAX)),
            ("null", Width::Null),
        ],
    )
}

fn sources() -> Choices<Source> {
    Choices::of(
        "source",
        [
            ("a literal", Source::Literal),
            ("the rows", Source::Rows),
            ("a sum literal", Source::Sum),
        ],
    )
}

fn strings() -> Choices<PaddedString> {
    Choices::of(
        "text",
        [
            ("short strings", PaddedString::Short),
            ("strings of 5,000 characters", PaddedString::Long),
        ],
    )
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

/// The width a document says, a literal or the sum of two numeric literals.
fn width_json(width: Width, source: Source) -> Value {
    let null = || {
        literals::null_of(Representative::Int64)
            .expect("a null of a whole dtype")
            .expression()
    };
    match (source, width) {
        (Source::Rows, _) => column("w"),
        (Source::Literal, Width::Integer(width)) => integer_literal(width),
        (Source::Literal, Width::Float(width)) => float_literal(width),
        (Source::Literal, Width::Null) => null(),
        (Source::Sum, Width::Integer(width)) => expression_from(
            call("polars.lit", json!({ "value": { "integer": width - 1 } })),
            vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
        ),
        (Source::Sum, Width::Float(width)) => expression_from(
            call("polars.lit", json!({ "value": { "float": width - 1.0 } })),
            vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
        ),
        (Source::Sum, Width::Null) => {
            let first = null();
            expression_from(
                first["expression"]["root"].clone(),
                vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
            )
        }
    }
}

/// The width written for Polars, which reads the column of widths under the name `prefix` gives it.
fn width_native(width: Width, source: Source, prefix: &str) -> Expr {
    match (source, width) {
        (Source::Rows, _) => col(format!("{prefix}w")),
        (Source::Literal, Width::Integer(width)) => lit(width),
        (Source::Literal, Width::Float(width)) => lit(width),
        (Source::Literal, Width::Null) => lit(NULL).cast(DataType::Int64),
        (Source::Sum, Width::Integer(width)) => lit(width - 1) + lit(1),
        (Source::Sum, Width::Float(width)) => lit(width - 1.0) + lit(1),
        (Source::Sum, Width::Null) => lit(NULL).cast(DataType::Int64) + lit(1),
    }
}

/// The call: the strings of the cell, padded to the width.
fn made(width: Width, source: Source, string: PaddedString) -> Made {
    let name = match string {
        PaddedString::Short => World::get().column("String").name.clone(),
        PaddedString::Long => "long".to_owned(),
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
        is_string: true,
    }
}

/// The column of the widths the rows hold, each row the same.
fn widths_held(width: Width) -> Series {
    match width {
        Width::Integer(width) => Series::new("w".into(), [width; 3]),
        Width::Float(width) => Series::new("w".into(), [width; 3]),
        Width::Null => Series::new("w".into(), [None::<i64>; 3]),
    }
}

fn cell(point: &Point) -> Result<Cell, String> {
    let context = point.context.expect("a context");
    let width = point.width.expect("a width");
    let source = point.source.expect("a source");
    let string = point.string.expect("a string");
    let rows = point.rows.expect("a table");
    let label = World::get().column("String").label.clone();
    let long = Series::new("long".into(), [&*"x".repeat(LONG); 3]);
    let (table, other) = tables(&[label.as_str()], &[widths_held(width), long], rows);
    at(context, made(width, source, string), table, other)
}

fn judged(point: &Point) -> Judged<Verdict> {
    let context = point.context.expect("a context");
    let width = point.width.expect("a width");
    let cell = match cell(point) {
        Ok(cell) => cell,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let engine = ran(&cell);
    let rows = point.rows.expect("a table");
    // What a cell makes is counted before Polars is asked of it: three rows of the wider of the
    // width and the long strings, and none over zero rows.
    let polars = (rows == 0 || width.asked().is_some_and(|width| width <= MOST_RUN))
        .then(|| polars_of(&cell));
    let judged = Judged::new(sort(&cell, context, &engine, polars.as_ref())).decided_by("the rows");
    with_worker(&cell, &engine, judged)
}

fn known() -> Vec<Known<Kind>> {
    let mut known =
        vec![
        Known::new(
            Kind::FromTheCount,
            Pattern::new().one_of("width", ["2^32", "the most an integer holds"]),
            "a width this far past what Polars writes is not asked of it over rows: the cell is \
             judged from its count, and the engine refuses it in a typed way, by the rule where \
             the width is a literal and by the limit where the rows decide it",
        )
        .saying("the engine refuses it in a typed way"),
        Known::new(
            Kind::Stricter,
            Pattern::new().one_of(
                "width",
                ["one past the most", "a half past one past the most"],
            ),
            "Polars panics on the padding, the width less the characters of the string, and every \
             string of the table holds a character at least, so that a width one past the most, or \
             a half more, which it truncates to an integer, pads them to 65,535 at most, which it \
             writes: the engine refuses by the width, which is stricter by design, for the walk \
             cannot tell the strings the rows hold",
        ),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("width", "two past the most")
                .is("text", "strings of 5,000 characters"),
            "a string of 5,000 characters padded to 65,537 has a padding of 60,537, which Polars \
             writes, and the engine refuses by the width, which is stricter by design, for the \
             walk cannot tell the strings the rows hold: the cell holds the width Polars could pad",
        ),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("source", "a literal")
                .is("table", "no rows")
                .one_of(
                    "width",
                    [
                        "one past the most",
                        "two past the most",
                        "a hundred thousand",
                        "2^32",
                        "the most an integer holds",
                    ],
                ),
            "a table of zero rows pads no string, so that Polars accepts any width over it, and a \
             width literal past the most is refused by the walk, which does not read the rows: \
             stricter by design",
        )
        .saying("zfill-width-fits"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("source", ["a literal", "a sum literal"])
                .is("table", "no rows")
                .one_of(
                    "width",
                    [
                        "a half past one past the most",
                        "two past the most",
                        "a hundred thousand",
                        "2^32",
                        "the most an integer holds",
                    ],
                ),
            "a width that is no integer written out, or is made of numeric literals, is a scalar \
             whatever the rows are, which the check reads where the execution builds the call and \
             refuses by the limit, while a table of zero rows pads no string, so that Polars \
             accepts any width over it: stricter by design",
        )
        .saying("Limit(ZfillCharacters"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("width", "below nothing")
                .is("source", "a sum literal")
                .is("table", "no rows"),
            "the check makes a width of numeric literals an expression that Polars no longer folds \
             into a literal, so that it casts a negative width to an unsigned integer over a table \
             of zero rows too, where it skips the cast of a literal that no string meets: stricter \
             by design",
        )
        .saying("conversion from"),
        Known::new(
            Kind::Stricter,
            Pattern::new().starts("context", "having").is("table", "no rows"),
            "a table of zero rows has no group to evaluate a having's predicate for, so that \
             Polars accepts a predicate that gives a list for each group, and the walk refuses it \
             by the rule having-gives-one-value, whatever it holds: stricter by design, where \
             Polars skips a part",
        )
        .saying("having-gives-one-value"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, at every width, the call's own or \
             none: Polars accepts the condition as a Boolean, and no width is why it is refused",
        )
        .saying("filter-predicate-is-boolean"),
    ];
    known.extend(known_joins_of_no_rows_in_the_worker());
    known
}

/// A join over tables of zero rows, the key of which is a width made of numeric literals: the
/// engine in process refuses the width, which is stricter by design as the lines above say, and the
/// worker, which reads its tables from Parquet files, joins them to zero rows and accepts it, as
/// Polars accepts any width over a table that pads no string: the scan of a file of zero rows is
/// given no key to evaluate, so that the check of the width executes on none.
fn known_joins_of_no_rows_in_the_worker() -> [Known<Kind>; 2] {
    let line = |pattern: Pattern| {
        Known::new(
            Kind::WorkerDiffers,
            pattern
                .one_of("context", ["join_left", "join_left > condition.predicate"])
                .is("table", "no rows"),
            "the engine in process refuses by its limit a width made of numeric literals as a \
             join's key over tables of zero rows, which is stricter by design, and the worker, \
             which reads its tables from Parquet files, gives the join zero rows and accepts the \
             width, as Polars accepts any width over a table that pads no string",
        )
        .saying("what a step's rows say")
        .shared()
    };
    [
        line(Pattern::new().is("source", "a sum literal").one_of(
            "width",
            [
                "below nothing",
                "one past the most",
                "two past the most",
                "a hundred thousand",
                "2^32",
                "the most an integer holds",
                "a half past one past the most",
            ],
        )),
        line(
            Pattern::new()
                .is("source", "a literal")
                .is("width", "a half past one past the most"),
        ),
    ]
}

#[test]
fn a_string_padded_with_zeros_past_the_width_polars_writes_is_held_to_polars_in_every_context() {
    const TEST: &str = "zfill_width::a_string_padded_with_zeros_past_the_width_polars_writes_is_held_to_polars_in_every_context";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = super::panic_support::grid_in_a_process_of_its_own::<Point>("zfill-width")
            .axis(contexts("context"), |point, context| {
                point.context = Some(*context)
            })
            .axis(widths(), |point, width| point.width = Some(*width))
            .axis(sources(), |point, source| point.source = Some(*source))
            .axis(strings(), |point, string| point.string = Some(*string))
            .axis(rows(), |point, rows| point.rows = Some(*rows))
            .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}
