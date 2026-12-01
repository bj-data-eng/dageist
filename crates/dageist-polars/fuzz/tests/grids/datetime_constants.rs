//! A moment typed in with `polars.datetime`, alone and as the bounds of a range, in every time unit.
//!
//! Polars converts the parts to a count of the unit with chrono, and in nanoseconds unwraps a
//! conversion that fails for a moment outside the 1677 to 2262 that an `i64` of nanoseconds
//! holds, so it panics in every build. The constants are at and past both edges of the nanoseconds
//! and of the dates chrono holds, in the finest steps the parts give, and Polars, asked to run
//! the step, is the oracle. A year read from a column cannot be told apart before the rows run.
//!
//! The grid runs in a process of its own, with no panic hook, for Polars panics on some cells.

use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Verdicts};
use dageist_polars_fuzz::doc::{call, chain, column, many, whole};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use polars::prelude::{DataFrame, NamedFrom, Series};
use serde_json::{Value, json};

use super::support;

/// The parts of a moment: a year, a month, a day, an hour, a minute, a second and a microsecond.
type Parts = [i64; 7];

/// What the moment is made of: constants, or a year read from a column of two rows, 2024 and 9999.
#[derive(Clone, Copy)]
enum Moment {
    Constants(Parts),
    YearFromAColumn,
}

/// Where the moment stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Alone,
    BothBoundsOfARange,
}

#[derive(Default)]
struct Point {
    moment: Option<Moment>,
    unit: Option<&'static str>,
    zone: Option<&'static str>,
    place: Option<Place>,
}

/// The moments, each with its label: the edges of the nanoseconds, the edges of the dates chrono
/// holds, and others between and beyond them. The nanoseconds go from 1677-09-21 00:12:43.145224192
/// to 2262-04-11 23:47:16.854775807, which a microsecond reads as from `.145225` to `.854775`.
fn moments() -> Choices<Moment> {
    let constants: [(&str, Parts); 17] = [
        ("2024-01-01", [2024, 1, 1, 0, 0, 0, 0]),
        ("1970-01-01", [1970, 1, 1, 0, 0, 0, 0]),
        ("1677-01-01", [1677, 1, 1, 0, 0, 0, 0]),
        (
            "1677-09-21 00:12:43.145224",
            [1677, 9, 21, 0, 12, 43, 145_224],
        ),
        (
            "1677-09-21 00:12:43.145225",
            [1677, 9, 21, 0, 12, 43, 145_225],
        ),
        ("1678-01-01", [1678, 1, 1, 0, 0, 0, 0]),
        (
            "2262-04-11 23:47:16.854775",
            [2262, 4, 11, 23, 47, 16, 854_775],
        ),
        (
            "2262-04-11 23:47:16.854776",
            [2262, 4, 11, 23, 47, 16, 854_776],
        ),
        ("2263-01-01", [2263, 1, 1, 0, 0, 0, 0]),
        ("0001-01-01", [1, 1, 1, 0, 0, 0, 0]),
        ("9999-12-31", [9999, 12, 31, 23, 59, 59, 999_999]),
        ("262142-12-31", [262_142, 12, 31, 0, 0, 0, 0]),
        ("262143-01-01", [262_143, 1, 1, 0, 0, 0, 0]),
        ("-262143-01-01", [-262_143, 1, 1, 0, 0, 0, 0]),
        ("-262144-01-01", [-262_144, 1, 1, 0, 0, 0, 0]),
        ("2024-02-30", [2024, 2, 30, 0, 0, 0, 0]),
        ("9999-13-01", [9999, 13, 1, 0, 0, 0, 0]),
    ];
    Choices::of(
        "moment",
        constants
            .into_iter()
            .map(|(label, parts)| (label, Moment::Constants(parts)))
            .chain([("a year from a column", Moment::YearFromAColumn)]),
    )
}

fn units() -> Choices<&'static str> {
    Choices::of(
        "unit",
        [("omitted", ""), ("ms", "ms"), ("us", "us"), ("ns", "ns")],
    )
}

fn zones() -> Choices<&'static str> {
    Choices::of("zone", [("no zone", ""), ("UTC", "UTC")])
}

fn places_of() -> Choices<Place> {
    Choices::of(
        "place",
        [
            ("alone", Place::Alone),
            ("both bounds of a range", Place::BothBoundsOfARange),
        ],
    )
}

/// The call that makes the moment.
fn datetime(point: &Point) -> Value {
    let part = |value: i64| whole(value);
    let (year, rest) = match point.moment.expect("a moment") {
        Moment::Constants(parts) => (part(parts[0]), parts),
        Moment::YearFromAColumn => (column("y"), [0, 1, 1, 0, 0, 0, 0]),
    };
    let mut arguments = json!({
        "year": year,
        "month": part(rest[1]),
        "day": part(rest[2]),
        "hour": part(rest[3]),
        "minute": part(rest[4]),
        "second": part(rest[5]),
        "microsecond": part(rest[6]),
    });
    let map = arguments.as_object_mut().expect("arguments");
    if let Some(unit) = point.unit.filter(|unit| !unit.is_empty()) {
        map.insert("time_unit".to_owned(), json!({ "choice": unit }));
    }
    if let Some(zone) = point.zone.filter(|zone| !zone.is_empty()) {
        map.insert("time_zone".to_owned(), json!({ "time_zone": zone }));
    }
    chain(call("polars.datetime", arguments), Vec::new())
}

fn working() -> DataFrame {
    DataFrame::new(2, vec![Series::new("y".into(), [2024_i64, 9999]).into()])
        .expect("a column of two years")
}

fn case(point: &Point) -> Result<Case, String> {
    let made = datetime(point);
    let expression = match point.place.expect("a place") {
        Place::Alone => made,
        Place::BothBoundsOfARange => chain(
            call(
                "polars.datetime_range",
                json!({ "start": made, "end": made, "interval": { "duration": "1d" } }),
            ),
            Vec::new(),
        ),
    };
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
        working(),
        Connections::new(),
    )
}

fn verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal().at(Depth::Rows);
    Grid::<Point>::new("datetime-constants")
        .axis(moments(), |point, moment| point.moment = Some(*moment))
        .axis(units(), |point, unit| point.unit = Some(*unit))
        .axis(zones(), |point, zone| point.zone = Some(*zone))
        .axis(places_of(), |point, place| point.place = Some(*place))
        .judge(|point| question.judge(case(point)))
}

/// The moments of dates chrono holds that nanoseconds do hold.
const WITHIN_NANOSECONDS: [&str; 5] = [
    "2024-01-01",
    "1970-01-01",
    "1677-09-21 00:12:43.145225",
    "1678-01-01",
    "2262-04-11 23:47:16.854775",
];

/// The moments that are no date or time, which Polars refuses in its own words when it runs the
/// rows.
const NO_MOMENT: [&str; 4] = ["-262144-01-01", "262143-01-01", "2024-02-30", "9999-13-01"];

fn known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("moment", WITHIN_NANOSECONDS)
                .is("unit", "ns"),
            "the options table of the catalogue measured `polars.datetime` in nanoseconds with a \
             moment that nanoseconds do not hold, which Polars panics on, and records a panic for \
             every class and every choice of it, so that the walk refuses every call of it in \
             nanoseconds, those of a moment they hold too: stricter by design, as the walk is \
             where Polars panics",
        )
        .saying("Polars panicked"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("moment", NO_MOMENT)
                .one_of("unit", ["omitted", "ms", "us"]),
            "a date or a time that does not exist is refused by Polars with an error when it runs \
             the rows, and the walk reads no constant of the parts of a moment",
        )
        .saying("Invalid date components"),
    ]
}

#[test]
fn a_moment_typed_in_is_refused_before_polars_converts_it_where_nanoseconds_cannot_hold_it() {
    const TEST: &str = "datetime_constants::a_moment_typed_in_is_refused_before_polars_converts_it_where_nanoseconds_cannot_hold_it";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = verdicts();
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}
