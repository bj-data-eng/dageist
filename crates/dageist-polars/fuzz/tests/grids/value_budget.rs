//! Every call that makes values of a count, a length, an interval or bounds, crossed with counts
//! at, under and over the budget of values a call may make, typed in and decided by the rows, in
//! every place the call stands, over one row or many.
//!
//! The calls are found in the catalogue: the functions that start a range, a repeat or a linear
//! space, the methods that pad a text to a length, and the methods that split a text into as many
//! fields as they are told. The budget holds each count or length of one value to the most a
//! column holds, and what one call makes in all, across the rows, the groups and the batches of
//! one run, to the bytes of one set of working rows, so a cell is sized by both before it is
//! judged:
//!
//! - a count that one value of it passes is typed in and walked, never run: the walk refuses it by
//!   the rule `values-fit-the-budget`, and the cell is judged from its count;
//! - a total over many rows or groups that passes the bytes, though no one value does, is run
//!   only up to twice the bytes, where the engine must refuse the run with the limit it passed
//!   before the call makes a value;
//! - a total of more is never run: a run that were not refused would ask Polars for more than a
//!   machine holds;
//! - a short padding over the rows a set of working rows holds is run and must be taken, though
//!   the characters it makes in all pass the most a column holds.

use dageist_catalog::{Counting, Entry, Role};
use dageist_engine_contract::Inputs;
use dageist_engine_contract::limits::{
    Limit, MAX_MADE_VALUES, MAX_WORKING_ROWS, MAX_WORKING_ROWS_BYTES, MAX_ZFILL_CHARACTERS,
};
use dageist_fuzz::grid::{Choices, Grid, Judged, Kind as GridKind, Known, Outcome, Pattern};
use dageist_polars_fuzz::doc::{
    call, chain, column, column_then, dtype, fraction, grouping, many, text, whole,
};
use dageist_polars_fuzz::fixture_engine;
use polars::prelude::{DataFrame, DataType, IntoLazy, NamedFrom, Series, TimeUnit, df};
use serde_json::{Value, json};

use super::budget_support::{
    Came, RULE, came, days_from_civil, document_of, document_with, first_of, interval, ran,
    rule_of, typed_date, typed_moment, typed_time, walked, whole_count,
};
use super::support;

/// The most values a call may make, as the engine states it.
const BUDGET: u64 = MAX_MADE_VALUES;

/// The bytes a call may make in all in one run, as the engine states it.
const BYTES: u64 = MAX_WORKING_ROWS_BYTES as u64;

/// The most bytes a cell is run on in all: a total that Polars makes in a moment, were the engine
/// not to refuse it.
const MOST_RUN: u64 = 2 * BYTES;

/// The bytes a value of a range, a repeat or a linear space is counted as, at the least.
const WIDTH: u64 = 8;

/// The bytes of the view of a field of a split, and of the name and header of a field, as the
/// engine counts them.
const VIEW: u64 = 16;
const FIELD_NAME: u64 = 64;

/// The most fields of a struct in all that a cell that the engine takes is run on: Polars makes a
/// field of a split in microseconds, which is seconds in a debug build for a struct of hundreds of
/// thousands, so that a split of more is judged from its count in the walk.
const MOST_FIELDS_RUN: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A number, a date, a moment or a time typed in.
    Typed,
    /// A value the rows hold.
    Rows,
}

/// How many rows the table of a cell has.
const TABLES: [(&str, usize); 3] = [
    ("3 rows", 3),
    ("1000 rows", 1000),
    ("100000 rows", MAX_WORKING_ROWS),
];

/// How a count typed in is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// A whole number typed without a dtype.
    Integer,
    /// A whole number given a dtype.
    Dtyped,
    /// A number with a fraction part of nothing.
    Float,
    /// A text of a number.
    Text,
}

/// The place a call stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Select,
    WithColumns,
    Filter,
    Sort,
    Join,
    Aggregate,
    Window,
}

#[derive(Debug, Clone, Copy)]
struct Shape {
    place: Place,
    form: Form,
}

#[derive(Default)]
struct Point {
    call: Option<&'static Entry>,
    count: Option<Count>,
    source: Option<Source>,
    shape: Option<Shape>,
    table: Option<usize>,
}

/// A count of what a call makes of one value, or of what a budget holds of the rows.
#[derive(Debug, Clone, Copy)]
enum Count {
    /// This many.
    Of(u64),
    /// As many as the budget holds of the rows or the groups, or one more.
    Holds(i64),
}

/// The most a call may make of one value: the budget, and for `str.zfill` what Polars writes zeros
/// for.
fn most_of(entry: &Entry) -> u64 {
    if entry.id().as_str() == "Expr.str.zfill" {
        MAX_ZFILL_CHARACTERS
    } else {
        BUDGET
    }
}

fn counted(entry: &Entry) -> bool {
    makes_values(entry) || pads(entry) || splits(entry)
}

/// A function that starts a range, a repeat or a linear space.
fn makes_values(entry: &Entry) -> bool {
    Counting::of(entry, &[]) == Some(Counting::TheArguments)
}

/// A function of moments, which the grid of the edges of the budget judges.
fn temporal(entry: &Entry) -> bool {
    matches!(
        entry.id().as_str(),
        "polars.date_range" | "polars.datetime_range" | "polars.time_range"
    )
}

/// A method that pads a text to the length it is given.
fn pads(entry: &Entry) -> bool {
    entry.parameters().iter().any(|parameter| {
        parameter.role() == Role::Length
            && parameter.is_needed()
            && entry.family() == dageist_catalog::Family::Text
    })
}

/// A method that splits a text into as many fields as it is told.
fn splits(entry: &Entry) -> bool {
    matches!(
        entry.id().as_str(),
        "Expr.str.splitn" | "Expr.str.split_exact"
    )
}

fn calls() -> Choices<&'static Entry> {
    let mut axis = Choices::new("call");
    for entry in dageist_catalog::entries() {
        if counted(entry) {
            axis = axis.with(entry.id().as_str().to_owned(), entry);
        }
    }
    axis
}

const COUNTS: [(&str, Count); 15] = [
    ("none", Count::Of(0)),
    ("one", Count::Of(1)),
    ("seven", Count::Of(7)),
    ("twenty thousand", Count::Of(20_000)),
    ("the most zfill pads to", Count::Of(MAX_ZFILL_CHARACTERS)),
    (
        "one past what zfill pads to",
        Count::Of(MAX_ZFILL_CHARACTERS + 1),
    ),
    ("what the budget holds of the rows", Count::Holds(0)),
    (
        "one more than the budget holds of the rows",
        Count::Holds(1),
    ),
    ("twice what the budget holds of the rows", Count::Holds(-1)),
    ("the budget", Count::Of(BUDGET)),
    ("one over the budget", Count::Of(BUDGET + 1)),
    ("2^31", Count::Of(1 << 31)),
    ("2^32", Count::Of(1 << 32)),
    ("2^40", Count::Of(1 << 40)),
    ("the most a whole number holds", Count::Of(i64::MAX as u64)),
];

fn counts() -> Choices<Count> {
    Choices::of("count", COUNTS)
}

fn sources() -> Choices<Source> {
    Choices::of(
        "source",
        [("typed in", Source::Typed), ("the rows", Source::Rows)],
    )
}

fn tables() -> Choices<usize> {
    Choices::of("table", TABLES)
}

fn shapes() -> Choices<Shape> {
    let at = |place, form| Shape { place, form };
    Choices::of(
        "shape",
        [
            ("a select", at(Place::Select, Form::Integer)),
            ("a select, with a dtype", at(Place::Select, Form::Dtyped)),
            ("a select, as a float", at(Place::Select, Form::Float)),
            ("a select, as a text", at(Place::Select, Form::Text)),
            ("with_columns", at(Place::WithColumns, Form::Integer)),
            ("a filter", at(Place::Filter, Form::Integer)),
            ("a sort key", at(Place::Sort, Form::Integer)),
            ("a join key", at(Place::Join, Form::Integer)),
            ("an aggregate", at(Place::Aggregate, Form::Integer)),
            ("a window", at(Place::Window, Form::Integer)),
        ],
    )
}

/// What a cell is made of.
struct Built {
    document: Document,
    table: DataFrame,
    /// The rows the step gives where the engine takes it, or none where they are not said.
    rows: Option<u64>,
    /// What one value of the count makes, and the most the call may make of one.
    single: u64,
    most_single: u64,
    /// The bytes the call makes in all, over the rows or the groups, and the limits it passes.
    total: u64,
    single_limit: Limit,
    total_limit: Limit,
    /// The fields the cell makes in all, which Polars makes slowly, or none where it makes none.
    fields: u64,
}

/// The table of a cell: a text, a count the rows hold, a key that holds each row alone, and a list.
fn table(count: u64, rows: usize, spans: &[(&str, DataType, i64)]) -> DataFrame {
    let texts = ["a", "bb", "ccc"];
    let mut columns = vec![
        Series::new(
            "n".into(),
            vec![i64::try_from(count).unwrap_or(i64::MAX); rows],
        )
        .into(),
        Series::new(
            "s".into(),
            (0..rows).map(|at| texts[at % 3]).collect::<Vec<_>>(),
        )
        .into(),
        Series::new("k".into(), (0..rows as i64).collect::<Vec<_>>()).into(),
    ];
    if rows <= 1000 {
        columns.push(
            Series::new(
                "l".into(),
                (0..rows)
                    .map(|at| Series::new("".into(), [at as i64]))
                    .collect::<Vec<_>>(),
            )
            .into(),
        );
    }
    for (name, dtype, value) in spans {
        columns.push(
            Series::new((*name).into(), vec![*value; rows])
                .cast(dtype)
                .expect("a count of days, moments or times casts to its dtype")
                .into(),
        );
    }
    DataFrame::new(rows, columns).expect("columns of equal length")
}

/// A count of a form, as an argument.
fn written(form: Form, signed: i64) -> Value {
    match form {
        Form::Integer => whole(signed),
        Form::Dtyped => chain(
            call(
                "polars.lit",
                json!({ "value": { "integer": signed }, "dtype": dtype("Int64") }),
            ),
            vec![],
        ),
        Form::Float => fraction(signed as f64),
        Form::Text => text(&signed.to_string()),
    }
}

/// The bytes of the texts of `rows` rows, which hold one, two and three bytes in turn.
fn texts_bytes(rows: usize) -> u64 {
    (0..rows).map(|at| 1 + (at % 3) as u64).sum()
}

/// The bytes a text padded to `count` characters with a fill of one byte makes in all over `rows`
/// rows, as the engine counts them: each text, and the fill that is asked for beside it.
fn padded_bytes(count: u64, rows: usize) -> u64 {
    texts_bytes(rows).saturating_add(count.saturating_mul(rows as u64))
}

/// The bytes a split into `fields` fields makes in all over `rows` rows: a view for each field of
/// each row, the texts the pieces are cut from, and the name of each field.
fn split_bytes(fields: u64, rows: usize) -> u64 {
    texts_bytes(rows)
        .saturating_add(fields.saturating_mul(VIEW * rows as u64))
        .saturating_add(fields.saturating_mul(FIELD_NAME))
}

/// The count of one value that the bytes hold of `rows` rows or groups, and `more` past it.
fn holds(entry: &Entry, place: Place, rows: usize, more: i64) -> u64 {
    let most = if pads(entry) {
        (BYTES - texts_bytes(rows)) / rows as u64
    } else if splits(entry) {
        (BYTES - texts_bytes(rows)) / (VIEW * rows as u64 + FIELD_NAME)
    } else {
        // A range or a repeat in a select is made once, and in an aggregate by each group.
        let made = if place == Place::Select {
            1
        } else {
            rows as u64
        };
        BYTES / (WIDTH * made)
    };
    match more {
        0 => most,
        1 => most + 1,
        _ => 2 * most,
    }
}

/// The document of the step that holds the `links` that follow a text, `texts` being the text a
/// place reads, in its place.
fn at_place(place: Place, expression: &Value) -> Result<Document, String> {
    Ok(match place {
        Place::Select => document_of(expression),
        Place::WithColumns => document_with(
            "LazyFrame.with_columns",
            &json!({ "exprs": many(vec![expression.clone()]) }),
        ),
        Place::Filter => document_with(
            "LazyFrame.filter",
            &json!({ "predicates": many(vec![chain(
                expression["expression"]["start"].clone(),
                expression["expression"]["then"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .chain([
                        call("Expr.str.len_chars", json!({})),
                        call("Expr.gt", json!({ "other": whole(0) })),
                    ])
                    .collect(),
            )]) }),
        ),
        Place::Sort => document_with(
            "LazyFrame.sort",
            &json!({ "by": many(vec![expression.clone()]) }),
        ),
        Place::Join => document_with(
            "LazyFrame.join",
            &json!({
                "other": { "table": "other" },
                "left_on": many(vec![expression.clone()]),
                "right_on": many(vec![column("s")]),
            }),
        ),
        Place::Aggregate => dageist_editor::document::Document::read(
            &dageist_polars_fuzz::doc::document(vec![grouping(
                "s",
                json!({ "by": many(vec![column("k")]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "aggs": many(vec![expression.clone()]) }),
                )],
            )]),
            dageist_polars_fuzz::asked_policy(),
        )
        .map_err(|error| error.to_string())?,
        Place::Window => {
            let mut links = expression["expression"]["then"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            links.push(call(
                "Expr.over",
                json!({ "partition_by": many(vec![column("k")]) }),
            ));
            document_of(&chain(expression["expression"]["start"].clone(), links))
        }
    })
}

use dageist_editor::document::Document;

/// The cell of a call, a count, where the count comes from, and the shape it stands in, or why it
/// cannot be built.
#[allow(clippy::too_many_lines)]
fn build(
    entry: &'static Entry,
    count: Count,
    source: Source,
    shape: Shape,
    rows: usize,
) -> Result<Built, String> {
    let id = entry.id().as_str();
    let single = match count {
        Count::Of(count) => count,
        Count::Holds(more) => holds(entry, shape.place, rows, more),
    };
    // A split into `n` pieces makes `n + 1` fields where it keeps the rest, so that what the
    // budget holds is one fewer.
    let single = if id == "Expr.str.split_exact" && matches!(count, Count::Holds(_)) {
        single.saturating_sub(1)
    } else {
        single
    };
    let signed = whole_count(single)?;
    let typed = source == Source::Typed;
    if rows > 1000 && !(pads(entry) && matches!(shape.place, Place::Select | Place::WithColumns)) {
        return Err(
            "the rows a set of working rows holds are held in a select or with_columns of a \
             padding"
                .to_owned(),
        );
    }
    if !typed && shape.form != Form::Integer {
        return Err("the rows hold the count, in no form".to_owned());
    }
    if temporal(entry) && shape.place != Place::Select {
        return Err(
            "a range of moments is judged in the grid of the edges of the budget".to_owned(),
        );
    }
    let amount = |column: &str| {
        if typed {
            written(shape.form, signed)
        } else {
            first_of(column)
        }
    };
    let text_call = |entry: &str, arguments: Value| call(entry, arguments);
    // What the call makes, as an expression where the text it reads is the column of texts.
    let (expression, rows_out, groups_make, spans) = match id {
        "polars.int_range" => (
            chain(
                call(
                    "polars.int_range",
                    json!({ "start": whole(0), "end": amount("n") }),
                ),
                vec![],
            ),
            single,
            true,
            vec![],
        ),
        "polars.repeat" => (
            chain(
                call(
                    "polars.repeat",
                    json!({ "value": whole(1), "n": amount("n") }),
                ),
                vec![],
            ),
            single,
            true,
            vec![],
        ),
        "polars.linear_space" => (
            chain(
                call(
                    "polars.linear_space",
                    json!({ "start": whole(0), "end": whole(1), "num_samples": amount("n") }),
                ),
                vec![],
            ),
            single,
            true,
            vec![],
        ),
        "polars.date_range" => {
            // A day for each value, from the first of January 2000.
            let first = days_from_civil(2000, 1, 1);
            if signed > days_from_civil(262_000, 1, 1) - first {
                return Err("no calendar holds so many days from 2000".to_owned());
            }
            let last = first + signed - 1;
            let (start, end) = if typed {
                (typed_date(first), typed_date(last))
            } else {
                (first_of("d0"), first_of("d1"))
            };
            (
                chain(
                    call(
                        "polars.date_range",
                        json!({ "start": start, "end": end, "interval": interval("1d") }),
                    ),
                    vec![],
                ),
                single,
                false,
                vec![("d0", DataType::Date, first), ("d1", DataType::Date, last)],
            )
        }
        "polars.datetime_range" => {
            // A millisecond for each value, from the first of January 2000.
            let first = days_from_civil(2000, 1, 1) * 86_400_000;
            if signed > 1 << 41 {
                return Err("no calendar holds so many milliseconds from 2000".to_owned());
            }
            let last = first + signed - 1;
            let (start, end) = if typed {
                (typed_moment(first), typed_moment(last))
            } else {
                (first_of("t0"), first_of("t1"))
            };
            (
                chain(
                    call(
                        "polars.datetime_range",
                        json!({ "start": start, "end": end, "interval": interval("1ms") }),
                    ),
                    vec![],
                ),
                single,
                false,
                vec![
                    (
                        "t0",
                        DataType::Datetime(TimeUnit::Milliseconds, None),
                        first,
                    ),
                    ("t1", DataType::Datetime(TimeUnit::Milliseconds, None), last),
                ],
            )
        }
        "polars.time_range" => {
            // A microsecond for each value, from midnight, within the day.
            if single > 86_400_000_000 {
                return Err("a day holds no more microseconds than 86400000000".to_owned());
            }
            if single == 0 {
                return Err("no time of day is before midnight".to_owned());
            }
            let last = signed - 1;
            let (start, end) = if typed {
                (typed_time(0), typed_time(single - 1))
            } else {
                (first_of("m0"), first_of("m1"))
            };
            (
                chain(
                    call(
                        "polars.time_range",
                        json!({ "start": start, "end": end, "interval": interval("1us") }),
                    ),
                    vec![],
                ),
                single,
                false,
                vec![
                    ("m0", DataType::Time, 0),
                    ("m1", DataType::Time, last * 1_000),
                ],
            )
        }
        "Expr.str.pad_start" | "Expr.str.pad_end" | "Expr.str.zfill" => {
            let length = if typed {
                written(shape.form, signed)
            } else {
                column("n")
            };
            let pad = text_call(id, json!({ "length": length }));
            if shape.place == Place::Aggregate {
                (
                    column_then("s", vec![pad, call("Expr.first", json!({}))]),
                    rows as u64,
                    false,
                    vec![],
                )
            } else {
                (column_then("s", vec![pad]), rows as u64, false, vec![])
            }
        }
        "Expr.str.splitn" | "Expr.str.split_exact" => {
            if !typed {
                return Err("the number of fields is a number typed in".to_owned());
            }
            if shape.form != Form::Integer {
                return Err(
                    "the number of fields is a number typed in as a whole number".to_owned(),
                );
            }
            if !matches!(
                shape.place,
                Place::Select | Place::WithColumns | Place::Aggregate
            ) {
                return Err(
                    "a struct stands in a select, with_columns or an aggregate only".to_owned(),
                );
            }
            let by = chain(
                call("polars.lit", json!({ "value": { "string": "," } })),
                vec![],
            );
            let split = text_call(id, json!({ "by": by, "n": { "integer": signed } }));
            let split = if shape.place == Place::Aggregate {
                column_then("s", vec![split, call("Expr.first", json!({}))])
            } else {
                column_then("s", vec![split])
            };
            (split, rows as u64, false, vec![])
        }
        other => return Err(format!("the grid builds no cell of {other}")),
    };
    // Ranges and repeats stand in a select, or in an aggregate, where each group makes its own.
    let ranges = makes_values(entry);
    if ranges && !matches!(shape.place, Place::Select | Place::Aggregate) {
        return Err("a count of values stands in a select or an aggregate only".to_owned());
    }
    if ranges && shape.place == Place::Aggregate && temporal(entry) {
        return Err(
            "a range of moments is judged in the grid of the edges of the budget".to_owned(),
        );
    }
    if !ranges
        && !temporal(entry)
        && shape.place == Place::Select
        && shape.form != Form::Integer
        && !typed
    {
        return Err("the rows hold the count, in no form".to_owned());
    }
    let table = table(single, rows, &spans);
    let fields_per = if id == "Expr.str.split_exact" {
        single.saturating_add(1)
    } else {
        single
    };
    let (total, rows_made) = if pads(entry) {
        (padded_bytes(single, rows), Some(rows as u64))
    } else if splits(entry) {
        (split_bytes(fields_per, rows), Some(rows as u64))
    } else if shape.place == Place::Aggregate && groups_make {
        // A group makes its own range: as many groups as rows.
        (
            single.saturating_mul(rows as u64).saturating_mul(WIDTH),
            Some(rows as u64),
        )
    } else {
        (single.saturating_mul(WIDTH), Some(rows_out))
    };
    let (document, rows_made) = match shape.place {
        Place::Sort | Place::Filter | Place::Join | Place::WithColumns | Place::Window
            if !pads(entry) && !splits(entry) =>
        {
            return Err("a count of values stands in a select or an aggregate only".to_owned());
        }
        Place::Join => (at_place(Place::Join, &expression)?, None),
        place => (at_place(place, &expression)?, rows_made),
    };
    let limits = (
        if id == "Expr.str.zfill" {
            Limit::MadeZeros
        } else if pads(entry) {
            Limit::MadeCharacters
        } else if splits(entry) {
            Limit::MadeFields
        } else {
            Limit::MadeValues
        },
        Limit::MadeBytes,
    );
    Ok(Built {
        document,
        table,
        rows: rows_made,
        single: if splits(entry) { fields_per } else { single },
        most_single: if splits(entry) {
            BUDGET
        } else {
            most_of(entry)
        },
        total,
        single_limit: limits.0,
        total_limit: limits.1,
        fields: if splits(entry) {
            (rows as u64).saturating_mul(fields_per)
        } else {
            0
        },
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// The walk takes it and Polars makes the values it counts.
    Agreed,
    /// A count one value of which passes the budget, typed in: the walk refuses it by the rule, and
    /// Polars is not asked.
    OverTheBudget,
    /// A total that passes the budget: the engine refuses the run with the limit, and the call
    /// makes no value.
    Refused,
    /// A cell under the budget that is not run, for Polars would take too long to make it.
    NotRun,
    /// A count written in a form that Polars or the walk refuses for no reason of the budget.
    Elsewhere,
    Unbuildable,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::OverTheBudget,
        Self::Refused,
        Self::NotRun,
        Self::Elsewhere,
        Self::Unbuildable,
        Self::Differs,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::OverTheBudget => "over the budget, judged from its count",
            Self::Refused => "over the budget, refused when it runs",
            Self::NotRun => "not run",
            Self::Elsewhere => "refused for another reason",
            Self::Unbuildable => "unbuildable",
            Self::Differs => "differs",
        }
    }

    fn is_agreed(self) -> bool {
        self == Self::Agreed
    }

    fn is_judged(self) -> bool {
        matches!(self, Self::Agreed | Self::Differs)
    }
}

#[derive(Clone)]
struct Verdict(Kind, String);

impl Outcome for Verdict {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

const WALK_DECIDED: &str = "the walk's words";
const ROWS_DECIDED: &str = "the rows";

fn other_inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine()
                .frame_from_lazy(df!("s" => ["a", "bb", "ccc"]).expect("a table").lazy()),
        )
        .expect("a first input");
    inputs
}

fn judge(point: &Point) -> Judged<Verdict> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| judged(point))).unwrap_or_else(
        |payload| {
            let said = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    payload
                        .downcast_ref::<&str>()
                        .map(|text| (*text).to_owned())
                })
                .unwrap_or_default();
            Judged::new(Verdict(
                Kind::Differs,
                format!("the judge panicked: {said}"),
            ))
        },
    )
}

fn judged(point: &Point) -> Judged<Verdict> {
    let entry = point.call.expect("a call");
    let count = point.count.expect("a count");
    let source = point.source.expect("a source");
    let shape = point.shape.expect("a shape");
    let rows = point.table.expect("a table");
    let built = match build(entry, count, source, shape, rows) {
        Ok(built) => built,
        Err(reason) => {
            return Judged::new(Verdict(Kind::Unbuildable, reason)).decided_by(WALK_DECIDED);
        }
    };
    let inputs = other_inputs();
    let single_over = built.single > built.most_single;
    let total_over = built.total > BYTES;
    match (source, single_over) {
        (Source::Typed, true) => {
            let walk = walked(&built.document, &built.table, &inputs);
            let said = rule_of(&walk);
            let verdict = if said.as_deref() == Some(RULE) {
                Verdict(
                    Kind::OverTheBudget,
                    "the walk refuses it by the rule".to_owned(),
                )
            } else if shape.form != Form::Integer
                && said
                    .as_deref()
                    .is_some_and(|said| said.starts_with("Polars("))
            {
                Verdict(
                    Kind::Elsewhere,
                    "Polars refuses a count so written".to_owned(),
                )
            } else {
                Verdict(
                    Kind::Differs,
                    format!(
                        "{} are more than one value may make and the walk says {said:?}",
                        built.single
                    ),
                )
            };
            return Judged::new(verdict).decided_by(WALK_DECIDED);
        }
        (Source::Rows, true) if built.total > MOST_RUN => {
            return Judged::new(Verdict(
                Kind::Unbuildable,
                "a total of more than twice the bytes is never run".to_owned(),
            ))
            .decided_by(WALK_DECIDED);
        }
        _ => {}
    }
    if built.total > MOST_RUN {
        return Judged::new(Verdict(
            Kind::Unbuildable,
            "a total of more than twice the bytes is never run".to_owned(),
        ))
        .decided_by(WALK_DECIDED);
    }
    if built.fields > MOST_FIELDS_RUN && total_over {
        return Judged::new(Verdict(
            Kind::Unbuildable,
            "a struct of more fields than a run is asked to make is never run".to_owned(),
        ))
        .decided_by(WALK_DECIDED);
    }
    if built.fields > MOST_FIELDS_RUN {
        let walk = walked(&built.document, &built.table, &inputs);
        let verdict = match rule_of(&walk) {
            None => Verdict(Kind::NotRun, "a struct of that many fields".to_owned()),
            Some(said) => Verdict(
                Kind::Differs,
                format!("the walk refuses a total under the budget: {said}"),
            ),
        };
        return Judged::new(verdict).decided_by(WALK_DECIDED);
    }
    let report = match ran(&built.document, &built.table, &inputs) {
        Ok(report) => report,
        Err(said) => {
            return Judged::new(Verdict(
                Kind::Differs,
                format!("Polars panicked on a total of {}: {said}", built.total),
            ))
            .decided_by(ROWS_DECIDED);
        }
    };
    let came = came(&report);
    let expected_limit = if single_over {
        built.single_limit
    } else {
        built.total_limit
    };
    let verdict = match (&came, single_over || total_over) {
        (Came::Rows(kept), false) if built.rows.is_none_or(|rows| *kept as u64 == rows) => {
            Verdict(Kind::Agreed, String::new())
        }
        (Came::Limit(limit, requested), true) if *limit == expected_limit && *requested > 0 => {
            Verdict(Kind::Refused, "the run is refused by the limit".to_owned())
        }
        (Came::Else(said), _)
            if shape.form != Form::Integer
                && (said.contains("must be numeric")
                    || said.contains("expected expression of dtype")
                    || said.contains("conversion from")) =>
        {
            Verdict(
                Kind::Elsewhere,
                "Polars refuses a count so written".to_owned(),
            )
        }
        (came, over) => Verdict(
            Kind::Differs,
            format!(
                "{} one value and {} in all; over the budget is {over}; the run came to {came:?}",
                built.single, built.total
            ),
        ),
    };
    Judged::new(verdict).decided_by(ROWS_DECIDED)
}

#[test]
fn a_call_that_makes_more_values_than_the_budget_is_refused_and_never_asked_of_polars() {
    const TEST: &str = "value_budget::a_call_that_makes_more_values_than_the_budget_is_refused_and_never_asked_of_polars";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        run_the_grid();
    });
}

/// What the grid says of a padding in a select, over `rows` rows, of `count` characters.
fn padding_cell(id: &str, count: u64, source: Source, rows: usize) -> Kind {
    let point = Point {
        call: Some(dageist_catalog::entry(id).expect("an entry")),
        count: Some(Count::Of(count)),
        source: Some(source),
        shape: Some(Shape {
            place: Place::Select,
            form: Form::Integer,
        }),
        table: Some(rows),
    };
    judge(&point).outcome().0
}

#[test]
fn a_short_padding_over_the_working_rows_agrees_and_a_long_one_over_many_rows_is_refused() {
    // zfill(12) over a hundred thousand rows is 1.2 million characters and 1.3 megabytes: Polars
    // makes it and the engine takes it, whether the length is typed in or held by the rows.
    for source in [Source::Typed, Source::Rows] {
        assert_eq!(
            padding_cell("Expr.str.zfill", 12, source, MAX_WORKING_ROWS),
            Kind::Agreed,
            "{source:?}"
        );
    }
    assert_eq!(
        padding_cell("Expr.str.pad_start", 12, Source::Typed, MAX_WORKING_ROWS),
        Kind::Agreed
    );
    // Two hundred thousand characters over a thousand rows is two hundred million bytes, which no
    // one text passes: the engine refuses the run with the limit of the bytes.
    assert_eq!(
        padding_cell("Expr.str.pad_start", 200_000, Source::Typed, 1000),
        Kind::Refused
    );
    // A million characters over ten thousand rows, or over the working rows, is ten gigabytes or
    // a hundred, which no cell asks Polars for: it is judged from its count.
    for rows in [10_000, MAX_WORKING_ROWS] {
        assert_eq!(
            padding_cell("Expr.str.pad_start", BUDGET, Source::Typed, rows),
            Kind::Unbuildable,
            "{rows}"
        );
    }
}

fn run_the_grid() {
    let known = vec![
        Known::new(
            Kind::OverTheBudget,
            Pattern::new().is("source", "typed in"),
            "one value of the count is more than a call may make, so that Polars is not asked to \
             make it: the cell is judged from its count, and the walk must refuse it by the rule",
        )
        .saying("the walk refuses it by the rule"),
        Known::new(
            Kind::Refused,
            Pattern::new(),
            "the call makes more in all than the budget, over the rows, the groups or the values of \
             one value of the count, which the walk cannot know where it is the rows that multiply \
             it, so that the engine refuses the run with the limit it passed, where it builds the \
             call and before the call makes a value: Polars is asked for the arguments alone",
        )
        .saying("the run is refused by the limit"),
        Known::new(
            Kind::Elsewhere,
            Pattern::new().one_of(
                "shape",
                ["a select, as a float", "a select, as a text"],
            ),
            "Polars takes a count of a repeat, a range or a padding as a whole number, and refuses a \
             float or a text of one: the refusal is not the budget's, and the cell asks nothing of \
             Polars that the refusal does not stop",
        )
        .saying("Polars refuses a count so written"),
        Known::new(
            Kind::NotRun,
            Pattern::new().one_of("call", ["Expr.str.splitn", "Expr.str.split_exact"]),
            "Polars makes a struct of as many fields as it is told, and takes seconds in a debug \
             build to make hundreds of thousands: the walk must take the count, and Polars is not \
             asked",
        )
        .saying("a struct of that many fields"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("call", "polars.date_range"),
            "a date range of a day for each value reaches the end of the calendar before it makes \
             the count, and no day of it is judged here",
        )
        .saying("no calendar holds so many days"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("call", "polars.datetime_range"),
            "a moment range of a millisecond for each value reaches the end of the calendar before \
             it makes the count",
        )
        .saying("no calendar holds so many milliseconds"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("call", "polars.time_range"),
            "a day holds only so many microseconds, and no time of day is before midnight",
        )
        .saying_one_of(&[
            "a day holds no more microseconds",
            "no time of day is before midnight",
        ]),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("call", ["Expr.str.splitn", "Expr.str.split_exact"]),
            "the number of fields is a number typed in, of the one form a whole number is given",
        )
        .saying_one_of(&[
            "the number of fields is a number typed in",
            "the number of fields is a number typed in as a whole number",
        ]),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("source", "the rows"),
            "the rows hold the count as a column, in no form of a number typed in",
        )
        .saying("the rows hold the count, in no form"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("call", ["Expr.str.splitn", "Expr.str.split_exact"]),
            "Polars makes a struct of as many fields as it is told, so that a run of a struct of \
             more than the budget by much is not asked of it, though the engine must refuse it",
        )
        .saying("a struct of more fields than a run is asked to make is never run"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new(),
            "a total of more than twice the bytes is never run, for a run that were not refused \
             would ask Polars to make more than a machine holds",
        )
        .saying("a total of more than twice the bytes is never run"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("table", "100000 rows"),
            "the rows a set of working rows holds are run for a short padding in a select or \
             with_columns, which is what makes the characters in all pass what a column holds \
             and not the bytes; any other call is held by the tables of fewer rows",
        )
        .saying(
            "the rows a set of working rows holds are held in a select or with_columns of a padding",
        ),
        Known::new(
            Kind::Unbuildable,
            Pattern::new(),
            "a range of moments is judged in the grid of the edges of the budget, and a count of \
             values stands only where it gives a count, a select or an aggregate, and a call of \
             text where a list's eval reads a text",
        )
        .saying_one_of(&[
            "a range of moments is judged in the grid of the edges of the budget",
            "a struct stands in a select, with_columns or an aggregate only",
            "a count of values stands in a select or an aggregate only",
            "a list's eval holds a call of text only",
            "the place is built around a text",
        ]),
    ];
    let size = calls().len() * counts().len() * sources().len() * shapes().len() * tables().len();
    let verdicts = Grid::<Point>::new("value-budget")
        .axis(calls(), |point, entry| point.call = Some(*entry))
        .axis(counts(), |point, count| point.count = Some(*count))
        .axis(sources(), |point, source| point.source = Some(*source))
        .axis(shapes(), |point, shape| point.shape = Some(*shape))
        .axis(tables(), |point, rows| point.table = Some(*rows))
        .judge(judge);
    // What fails the run is said by the default hook.
    drop(std::panic::take_hook());
    verdicts.assert_agree(&known, size / 20);
}
