//! The grid of this file holds the `interval` of a temporal range to Python: a `date_range`, a
//! `datetime_range`, a `time_range` and their forms for each row take each spelling of an interval
//! as Python does, which makes it lowercase and removes its spaces before it asks Polars.
//!
//! Each cell asks four things of one spelling: whether the walk refuses the step, the table the
//! step gives, the table that Polars gives of the spelling as Python would pass it on, and, where
//! the walk claims the dtype in full, whether that is the dtype of the table. The walk and
//! dageist's builder must refuse what Python's Polars refuses, and give what it gives.
//!
//! What the grid crosses: every temporal range, every spelling of the axis and each of Polars'
//! engines. The bounds are literals that are so near one another that no spelling asks for more
//! than 1,001 values: two days apart for a `date_range`, and a microsecond apart for a
//! `datetime_range` and a `time_range`.
//!
//! What the axes leave out: the other arguments of a range, which the grids of the ranges cross.

use dageist_editor::document::Document;
use dageist_engine_contract::Inputs;
use dageist_fuzz::grid::{Choices, Grid, Judged, Kind as GridKind, Outcome as GridOutcome};
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{call, document, expression_from, integer_literal, many, step};
use dageist_polars_fuzz::judge::{Case, Connections, exact_root_dtype_difference};
use dageist_polars_fuzz::{axes, parity, with_engine};
use polars::prelude::{DataFrame, Engine, df};
use serde_json::{Map, Value, json};

/// The table a cell runs on: one row, which a range of literals does not read.
fn table() -> DataFrame {
    df!("a" => [1_i64]).expect("a table")
}

/// A call that makes a `Date`, a `Datetime` or a `Time` of integer parts.
fn made(entry: &str, parts: &[(&str, i64)]) -> Value {
    let arguments: Map<String, Value> = parts
        .iter()
        .map(|(name, number)| ((*name).to_owned(), integer_literal(*number)))
        .collect();
    expression_from(call(entry, Value::Object(arguments)), Vec::new())
}

/// A temporal range and its two bounds, with the spellings of the axis as its interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ranged {
    Date,
    Datetime,
    Time,
    Dates,
    Datetimes,
    Times,
}

impl Ranged {
    const fn id(self) -> &'static str {
        match self {
            Self::Date => "polars.date_range",
            Self::Datetime => "polars.datetime_range",
            Self::Time => "polars.time_range",
            Self::Dates => "polars.date_ranges",
            Self::Datetimes => "polars.datetime_ranges",
            Self::Times => "polars.time_ranges",
        }
    }

    fn bounds(self) -> (Value, Value) {
        let date = |day| made("polars.date", &[("year", 2024), ("month", 1), ("day", day)]);
        let datetime = |microsecond| {
            made(
                "polars.datetime",
                &[
                    ("year", 2024),
                    ("month", 1),
                    ("day", 1),
                    ("microsecond", microsecond),
                ],
            )
        };
        let time = |microsecond| made("polars.time", &[("microsecond", microsecond)]);
        match self {
            Self::Date | Self::Dates => (date(1), date(3)),
            Self::Datetime | Self::Datetimes => (datetime(0), datetime(1)),
            Self::Time | Self::Times => (time(0), time(1)),
        }
    }
}

/// The interval as Python's `parse_interval_argument` passes it on.
fn as_python(interval: &str) -> String {
    interval.replace(' ', "").to_lowercase()
}

/// The range of `ranged` with `interval` as written.
fn range_of(ranged: Ranged, interval: &str) -> Value {
    let (start, end) = ranged.bounds();
    expression_from(
        call(
            ranged.id(),
            json!({ "start": start, "end": end, "interval": { "duration": interval } }),
        ),
        Vec::new(),
    )
}

/// The document of a `select` of the range with `interval` as written.
fn selecting(ranged: Ranged, interval: &str) -> Document {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![range_of(ranged, interval)]) }),
    )]);
    Document::read(&text, dageist_polars_fuzz::asked_policy()).expect("a document")
}

/// The spellings of an interval, each as written.
const SPELLINGS: [&str; 26] = [
    "1d", "1D", "1 d", " 1 D ", "1W", "1 MO", "1Mo", "1Q", "1Y", "1H", "1 h", "2H30M", "1M", "1S",
    "1MS", "1US", "1 U S", "1NS", "1Ns", "1 1d", "1X", "D", "", "-1D", "0D", "1\td",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Agreed,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[Self::Agreed, Self::Differs];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::Differs => "differs",
        }
    }

    fn is_agreed(self) -> bool {
        self == Self::Agreed
    }

    fn is_judged(self) -> bool {
        true
    }
}

#[derive(Clone)]
enum Verdict {
    Agreed,
    Differs(String),
}

impl GridOutcome for Verdict {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        match self {
            Self::Agreed => Kind::Agreed,
            Self::Differs(_) => Kind::Differs,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::Agreed => String::new(),
            Self::Differs(said) => said.clone(),
        }
    }
}

#[derive(Default)]
struct Point {
    ranged: Option<Ranged>,
    interval: &'static str,
    engine: Option<Engine>,
}

fn judge(point: &Point) -> Judged<Verdict> {
    let ranged = point.ranged.expect("a range");
    let engine = point.engine.expect("an engine");
    let written = selecting(ranged, point.interval);
    let passed = selecting(ranged, &as_python(point.interval));
    let table = table();
    let connected = Connected::tables(&|_| None);
    let walked = with_engine(|context| {
        written.steps()[0].walk(
            0,
            &from_polars_schema(table.schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
    })
    .expect("a walk");
    let collected = |document: &Document| {
        ask::collect_on(engine, &document.steps()[0], 0, &table, connected, 2_000)
    };
    let (ours, python) = (collected(&written), collected(&passed));
    let same = match (&ours, &python) {
        (Ok(ours), Ok(python)) => ours.schema() == python.schema() && ours.equals_missing(python),
        (Err(_), Err(_)) => true,
        _ => false,
    };
    // The dtype that the walk claims in full, with its time unit, held to the one Polars plans.
    let selected = json!({ "exprs": many(vec![range_of(ranged, point.interval)]) });
    let held = Case::of_step(
        "LazyFrame.select",
        selected,
        table.clone(),
        Connections::new(),
    )
    .ok()
    .and_then(|case| exact_root_dtype_difference(&case));
    let verdict = if walked.refusal().is_some() == python.is_err() && same && held.is_none() {
        Verdict::Agreed
    } else {
        Verdict::Differs(format!(
            "{held:?}; the walk refuses: {:?}; dageist: {}; Python: {}",
            walked.refusal().map(|refused| refused.refusal().reason()),
            said(&ours),
            said(&python),
        ))
    };
    Judged::new(verdict).decided_by("the rows")
}

fn said(collected: &Result<DataFrame, String>) -> String {
    match collected {
        Ok(frame) => format!("{} rows of {:?}", frame.height(), frame.schema()),
        Err(reason) => reason.clone(),
    }
}

#[test]
fn a_temporal_range_takes_each_spelling_of_an_interval_as_python_does() {
    Grid::<Point>::new("range-intervals")
        .axis(
            Choices::of(
                "range",
                [
                    Ranged::Date,
                    Ranged::Datetime,
                    Ranged::Time,
                    Ranged::Dates,
                    Ranged::Datetimes,
                    Ranged::Times,
                ]
                .map(|ranged| (ranged.id(), ranged)),
            ),
            |point, ranged| point.ranged = Some(*ranged),
        )
        .axis(
            Choices::of(
                "interval",
                SPELLINGS.map(|interval| (format!("{interval:?}"), interval)),
            ),
            |point, interval| point.interval = interval,
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| judge(point).second_judge(parity::unwired()))
        .assert_agree(&[], 400);
}
