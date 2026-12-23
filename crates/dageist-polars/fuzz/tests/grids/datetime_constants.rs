//! The grids of this file ask about a `Datetime` literal that `polars.datetime` makes, in every
//! time unit. The literal stands alone and as the bounds of a range.
//!
//! Polars computes from the parts a count of the unit with chrono, and in nanoseconds unwraps a
//! cast that fails for a datetime outside the 1677 to 2262 that an `i64` of nanoseconds
//! holds, so it panics in every build. The constants are at and past both edges of the nanoseconds
//! and of the dates chrono holds, in the finest steps the parts give, and Polars, asked to execute
//! the step, is the oracle. A year read from a column cannot be told apart before execution.
//!
//! The grid runs in a process of its own, with no panic hook, for Polars panics on some cells.

use dageist_engine_contract::polars::{
    DateParts, LocalPolarsQuestions, QueryError, RangeBound, RangeError, RangeRequest,
    TemporalConstant, TemporalRange, TimeParts,
};
use dageist_engine_contract::{LiteralValue, RequestContext, TimeUnit};
use dageist_fuzz::grid::{
    Choices, Judged, Kind as GridKind, Known, Outcome as GridOutcome, Pattern, Verdicts,
};
use dageist_polars_fuzz::doc::{
    call, column, expression_from, float_literal, integer_literal, many,
};
use dageist_polars_fuzz::fixture_engine;
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::parity;
use polars::prelude::{
    DataFrame, DatetimeArgs, IntoLazy, NamedFrom, Series, TimeUnit as NativeUnit, lit,
};
use serde_json::{Value, json};

use super::support;

/// A part of a `Datetime` literal: an integer, or a float.
#[derive(Clone, Copy)]
enum Num {
    Integer(i64),
    Float(f64),
}

/// The parts of a datetime: a year, a month, a day, an hour, a minute, a second and a microsecond.
type Parts = [Num; 7];

fn integer_parts(parts: [i64; 7]) -> Parts {
    parts.map(Num::Integer)
}

/// The first of January, midnight, of a year given as a literal.
fn with_year(year: Num) -> Parts {
    let mut parts = integer_parts([0, 1, 1, 0, 0, 0, 0]);
    parts[0] = year;
    parts
}

/// What the datetime is made of: constants, or a year read from a column of two rows, 2024 and
/// 9999, or from a column of two strings, "1500" and "2024".
#[derive(Clone, Copy)]
enum DatetimeArguments {
    Constants(Parts),
    YearFromAColumn,
    YearFromAStringColumn,
}

/// Where the datetime stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Usage {
    Alone,
    BothBoundsOfARange,
}

#[derive(Default)]
struct Point {
    datetime: Option<DatetimeArguments>,
    unit: Option<&'static str>,
    zone: Option<&'static str>,
    usage: Option<Usage>,
}

/// The datetimes, each with its label: the edges of the nanoseconds, the edges of the dates chrono
/// holds, and others between and beyond them. The nanoseconds go from 1677-09-21 00:12:43.145224192
/// to 2262-04-11 23:47:16.854775807, which a microsecond reads as from `.145225` to `.854775`.
fn datetimes() -> Choices<DatetimeArguments> {
    let constants: [(&str, [i64; 7]); 17] = [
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
    // The forms the parts take that are not the plain integers of a date and a clock: a second of
    // 59 and microseconds of a second or more, which chrono reads as a leap second; the
    // microseconds Polars multiplies by 1000 in an `i32`, which wraps; and a float, which Polars
    // casts to an integer by truncating it.
    let forms: [(&str, Parts); 8] = [
        (
            "2262-04-11 23:47:59 and 1000000 microseconds",
            integer_parts([2262, 4, 11, 23, 47, 59, 1_000_000]),
        ),
        (
            "2300-01-01 00:00:59 and 1500000 microseconds",
            integer_parts([2300, 1, 1, 0, 0, 59, 1_500_000]),
        ),
        (
            "2300-01-01 and 4294968 microseconds",
            integer_parts([2300, 1, 1, 0, 0, 0, 4_294_968]),
        ),
        (
            "1970-01-01 00:00:59 and 1000000 microseconds",
            integer_parts([1970, 1, 1, 0, 0, 59, 1_000_000]),
        ),
        (
            "1970-01-01 and 4294968 microseconds",
            integer_parts([1970, 1, 1, 0, 0, 0, 4_294_968]),
        ),
        ("year 2300.0", with_year(Num::Float(2300.0))),
        ("year 2262.9", with_year(Num::Float(2262.9))),
        ("year 1676.5", with_year(Num::Float(1676.5))),
    ];
    Choices::of(
        "datetime",
        constants
            .into_iter()
            .map(|(label, parts)| (label, DatetimeArguments::Constants(integer_parts(parts))))
            .chain(
                forms
                    .into_iter()
                    .map(|(label, parts)| (label, DatetimeArguments::Constants(parts))),
            )
            .chain([
                ("a year from a column", DatetimeArguments::YearFromAColumn),
                (
                    "a year from a string column",
                    DatetimeArguments::YearFromAStringColumn,
                ),
            ]),
    )
}

fn units() -> Choices<&'static str> {
    Choices::of(
        "unit",
        [("omitted", ""), ("ms", "ms"), ("us", "us"), ("ns", "ns")],
    )
}

fn zones() -> Choices<&'static str> {
    Choices::of("zone", [("no zone", ""), ("UTC", "UTC")]).leave_out(
        "a zone with an offset",
        "a datetime of the extreme years made in a time zone is computed through the offset of the \
         zone by chrono in every unit, which the grid of range counts holds where it panics; and \
         in nanoseconds Polars makes the datetime as it makes a naive one and then moves it by the \
         offset, which wraps without a word where the datetime is at an edge of what nanoseconds \
         hold, as 2262-04-11 23:47:16 in New York comes out as 1677: a difference in what Polars \
         gives that the walk does not judge, and no panic",
    )
}

fn usages() -> Choices<Usage> {
    Choices::of(
        "context",
        [
            ("alone", Usage::Alone),
            ("both bounds of a range", Usage::BothBoundsOfARange),
        ],
    )
}

/// The call that makes the datetime.
fn made_datetime(point: &Point) -> Value {
    let part = |value: Num| match value {
        Num::Integer(number) => integer_literal(number),
        Num::Float(number) => float_literal(number),
    };
    let (year, rest) = match point.datetime.expect("a datetime") {
        DatetimeArguments::Constants(parts) => (part(parts[0]), parts),
        DatetimeArguments::YearFromAColumn => (column("y"), integer_parts([0, 1, 1, 0, 0, 0, 0])),
        DatetimeArguments::YearFromAStringColumn => {
            (column("t"), integer_parts([0, 1, 1, 0, 0, 0, 0]))
        }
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
    expression_from(call("polars.datetime", arguments), Vec::new())
}

fn working() -> DataFrame {
    DataFrame::new(
        2,
        vec![
            Series::new("y".into(), [2024_i64, 9999]).into(),
            Series::new("t".into(), ["1500", "2024"]).into(),
        ],
    )
    .expect("two columns of two years")
}

fn case(point: &Point) -> Result<Case, String> {
    let made = made_datetime(point);
    let expression = match point.usage.expect("a context") {
        Usage::Alone => made,
        Usage::BothBoundsOfARange => expression_from(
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
    let question = Question::any_refusal().at(Depth::Execution);
    super::panic_support::grid_in_a_process_of_its_own::<Point>("datetime-constants")
        .axis(datetimes(), |point, datetime| {
            point.datetime = Some(*datetime)
        })
        .axis(units(), |point, unit| point.unit = Some(*unit))
        .axis(zones(), |point, zone| point.zone = Some(*zone))
        .axis(usages(), |point, usage| point.usage = Some(*usage))
        .judge(|point| question.judge(case(point)))
}

/// The datetimes that are no valid date or time, which Polars refuses in its own words at
/// execution.
const NOT_A_DATETIME: [&str; 4] = ["-262144-01-01", "262143-01-01", "2024-02-30", "9999-13-01"];

/// The datetimes whose microseconds are more than an `i32` of nanoseconds, which Polars multiplies
/// by 1000 in an `i32`.
const WRAPPING: [&str; 2] = [
    "2300-01-01 and 4294968 microseconds",
    "1970-01-01 and 4294968 microseconds",
];

fn known() -> Vec<Known<Kind>> {
    let mut known = Vec::new();
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().one_of("datetime", WRAPPING),
                "a debug build of Polars panics where it multiplies the microseconds by 1000 in an \
                 `i32` and the product wraps, which the release wraps around to the nanoseconds \
                 the engine counts: a difference only a debug build makes",
            )
            .saying("attempt to multiply with overflow"),
        );
        known.push(
            Known::new(
                Kind::WalkPanicked,
                Pattern::new()
                    .one_of("datetime", WRAPPING)
                    .is("context", "both bounds of a range"),
                "the range question runs the constants of its bounds in Polars, which a debug \
                 build panics on where the microseconds times 1000 wrap in an `i32`, as the release \
                 does not",
            )
            .saying("attempt to multiply with overflow"),
        );
    }
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("datetime", NOT_A_DATETIME)
                .one_of("unit", ["omitted", "ms", "us", "ns"]),
            "a date or a time that does not exist is refused by Polars with an error at execution, \
             and the walk reads no constant of the parts of a datetime",
        )
        .saying("Invalid date components"),
    );
    known
}

#[test]
fn a_datetime_literal_is_refused_before_polars_converts_it_where_nanoseconds_cannot_hold_it() {
    const TEST: &str = "datetime_constants::a_datetime_literal_is_refused_before_polars_converts_it_where_nanoseconds_cannot_hold_it";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = verdicts();
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}

fn polars_part(part: Num) -> polars::prelude::Expr {
    match part {
        Num::Integer(number) => lit(number),
        Num::Float(number) => lit(number),
    }
}

/// Whether Polars panics when it makes the datetime in nanoseconds, from its parts as constants.
fn polars_panics(parts: Parts) -> bool {
    std::panic::catch_unwind(|| {
        let made = polars::prelude::datetime(DatetimeArgs {
            year: polars_part(parts[0]),
            month: polars_part(parts[1]),
            day: polars_part(parts[2]),
            hour: polars_part(parts[3]),
            minute: polars_part(parts[4]),
            second: polars_part(parts[5]),
            microsecond: polars_part(parts[6]),
            time_unit: NativeUnit::Nanoseconds,
            time_zone: None,
            ambiguous: lit("raise"),
        });
        // A column is worked on by the cast that panics, where constants may be folded.
        DataFrame::new(1, vec![Series::new("row".into(), [0_i64]).into()])
            .expect("a table")
            .lazy()
            .select([made.alias("datetime")])
            .collect()
            .is_ok()
    })
    .is_err()
}

#[derive(Default)]
struct Edge {
    datetime: Option<Parts>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum EdgeKind {
    /// Polars panics and the engine refuses the datetime in its own words, or Polars does not panic
    /// and the engine does not say the datetime is beyond nanoseconds.
    Agreed,
    Differs,
}

impl GridKind for EdgeKind {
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
struct Edged(EdgeKind, String);

impl GridOutcome for Edged {
    type Kind = EdgeKind;

    fn kind(&self) -> EdgeKind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

fn nanosecond_range(parts: Parts) -> RangeRequest {
    let literal = |value: Num| {
        Box::new(TemporalConstant::Literal {
            value: match value {
                Num::Integer(number) => LiteralValue::Integer(number),
                Num::Float(number) => LiteralValue::float(number).expect("a finite float"),
            },
            dtype: None,
            allow_object: false,
        })
    };
    let datetime = || {
        RangeBound::Constant(Box::new(TemporalConstant::Datetime {
            date: DateParts {
                year: literal(parts[0]),
                month: literal(parts[1]),
                day: literal(parts[2]),
            },
            time: TimeParts {
                hour: Some(literal(parts[3])),
                minute: Some(literal(parts[4])),
                second: Some(literal(parts[5])),
                microsecond: Some(literal(parts[6])),
            },
            time_unit: Some(TimeUnit::Nanoseconds),
            time_zone: None,
            ambiguous: None,
        }))
    };
    RangeRequest::Datetime {
        range: TemporalRange {
            start: datetime(),
            end: datetime(),
            interval: Some("1d".to_owned()),
            closed: None,
            eager: false,
            for_each_row: false,
        },
        time_unit: Some(TimeUnit::Nanoseconds),
        time_zone: None,
    }
}

fn judge_edge(edge: &Edge) -> Judged<Edged> {
    let parts = edge.datetime.expect("a datetime");
    let panics = polars_panics(parts);
    let answer = fixture_engine().range_count(
        &RequestContext::within(std::time::Duration::from_secs(3600)),
        &nanosecond_range(parts),
    );
    let refuses = matches!(
        &answer,
        Err(QueryError::Rejected(RangeError::NanosecondDatetime(_)))
    );
    let verdict = if panics == refuses {
        Edged(EdgeKind::Agreed, String::new())
    } else {
        Edged(
            EdgeKind::Differs,
            format!("Polars panics: {panics}; the engine answers {answer:?}"),
        )
    };
    Judged::new(verdict).decided_by("the rows")
}

#[test]
fn the_datetimes_the_range_question_refuses_in_nanoseconds_are_those_polars_panics_on() {
    const TEST: &str = "datetime_constants::the_datetimes_the_range_question_refuses_in_nanoseconds_are_those_polars_panics_on";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let edges = Choices::of(
            "datetime",
            datetimes()
                .iter()
                .filter_map(|(label, datetime)| match datetime {
                    // A debug build of Polars panics on the multiplication that wraps, which the
                    // release does not, so that it says nothing of the datetime it makes.
                    DatetimeArguments::Constants(_)
                        if cfg!(debug_assertions)
                            && label == "1970-01-01 and 4294968 microseconds" =>
                    {
                        None
                    }
                    DatetimeArguments::Constants(parts) => Some((label.to_owned(), *parts)),
                    DatetimeArguments::YearFromAColumn
                    | DatetimeArguments::YearFromAStringColumn => None,
                })
                .chain((0..40).map(|step| {
                    // The finest steps either side of each edge: microseconds, seconds, days.
                    let (label, parts): (String, Parts) = match step % 4 {
                        0 => (
                            format!("lower edge by {step} microseconds"),
                            integer_parts([1677, 9, 21, 0, 12, 43, 145_200 + step / 4 * 5]),
                        ),
                        1 => (
                            format!("upper edge by {step} microseconds"),
                            integer_parts([2262, 4, 11, 23, 47, 16, 854_750 + step / 4 * 5]),
                        ),
                        2 => (
                            format!("lower edge by {step} seconds"),
                            integer_parts([1677, 9, 21, 0, 12, 40 + step / 4, 145_224]),
                        ),
                        _ => (
                            format!("upper edge by {step} seconds"),
                            integer_parts([2262, 4, 11, 23, 47, 13 + step / 4, 854_776]),
                        ),
                    };
                    (label, parts)
                })),
        );
        let count = edges.len();
        let verdicts = super::panic_support::grid_in_a_process_of_its_own::<Edge>("datetime-edges")
            .axis(edges, |edge, parts| edge.datetime = Some(*parts))
            .judge(|point| judge_edge(point).second_judge(parity::unwired()));
        drop(std::panic::take_hook());
        verdicts.assert_agree(&[], count);
    });
}
