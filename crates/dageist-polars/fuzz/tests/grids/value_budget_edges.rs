//! The edges of the budget of values for ranges of moments and of whole numbers: the interval that
//! Polars cuts to the unit its range is made in, an interval of months, of weeks and of days, a
//! day in a time zone, a step other than one, and a range that runs backwards, each sized to make
//! a count of values at, under and over the budget.
//!
//! Polars truncates the nanoseconds of an interval to the unit of its range, so an interval of
//! 1500 nanoseconds in microseconds steps a microsecond and makes more values than the interval
//! says. The cell's count is worked out here from what Polars does, and Polars is asked only of a
//! count that the budget holds: a range that may make more is refused by the engine, from the most
//! it can make, and judged from its count.

use dageist_engine_contract::Inputs;
use dageist_engine_contract::limits::{Limit, MAX_MADE_VALUES};
use dageist_fuzz::grid::{Choices, Grid, Judged, Kind as GridKind, Known, Outcome, Pattern};
use dageist_polars_fuzz::doc::{call, chain, whole};
use polars::prelude::{DataFrame, DataType, NamedFrom, Series, TimeUnit};
use serde_json::{Value, json};

use super::budget_support::{
    Came, RULE, came, days_from_civil, document_of, first_of, interval, ran, rule_of,
    typed_moment_us, walked,
};
use super::support;

const BUDGET: u64 = MAX_MADE_VALUES;

/// The microseconds from 1970 to the first of January 2000.
const START: i64 = 10_957 * 86_400_000_000;

/// What a range is made in.
#[derive(Clone, Copy)]
enum Made {
    /// Moments counted in this unit, a step apart.
    Moments {
        unit: TimeUnit,
        interval: &'static str,
        /// What Polars steps, in microseconds, which is the interval cut to the unit.
        step_us: i64,
    },
    /// Months, a month being of any length.
    Months,
    /// Weeks of seven days, in no time zone.
    Weeks,
    /// Days in no time zone.
    Days,
    /// Days in a time zone, which may be of 23 hours or of 25.
    ZonedDays,
    /// Whole numbers, stepping by this.
    Whole(i64),
    /// Moments that run backwards.
    Backwards,
    /// Moments made in milliseconds whose bounds are finer than that: Polars cuts both to the
    /// millisecond before it counts, so that a bound 900 microseconds past a millisecond is the
    /// millisecond, and one 100 microseconds past is too.
    FinerThanTheUnit,
}

#[derive(Default)]
struct Point {
    made: Option<(&'static str, Made)>,
    count: Option<u64>,
    source: Option<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Typed,
    Rows,
}

fn shapes() -> Choices<(&'static str, Made)> {
    let moments = |label: &'static str, unit, interval, step_us| {
        (
            label,
            (
                label,
                Made::Moments {
                    unit,
                    interval,
                    step_us,
                },
            ),
        )
    };
    Choices::of(
        "range",
        [
            moments("1us, in us", TimeUnit::Microseconds, "1us", 1),
            moments("1500ns, in us", TimeUnit::Microseconds, "1500ns", 1),
            moments("1999ns, in us", TimeUnit::Microseconds, "1999ns", 1),
            moments("2500ns, in us", TimeUnit::Microseconds, "2500ns", 2),
            moments("1ms, in ms", TimeUnit::Milliseconds, "1ms", 1_000),
            moments("1500us, in ms", TimeUnit::Milliseconds, "1500us", 1_000),
            moments("1999us, in ms", TimeUnit::Milliseconds, "1999us", 1_000),
            moments("2500us, in ms", TimeUnit::Milliseconds, "2500us", 2_000),
            ("1mo", ("1mo", Made::Months)),
            ("1w", ("1w", Made::Weeks)),
            ("1d", ("1d", Made::Days)),
            (
                "1d in Europe/Berlin",
                ("1d in Europe/Berlin", Made::ZonedDays),
            ),
            ("int_range by 3", ("int_range by 3", Made::Whole(3))),
            ("int_range by -2", ("int_range by -2", Made::Whole(-2))),
            ("backwards", ("backwards", Made::Backwards)),
            (
                "bounds finer than the unit",
                ("bounds finer than the unit", Made::FinerThanTheUnit),
            ),
        ],
    )
}

fn counts() -> Choices<u64> {
    Choices::of(
        "count",
        [
            ("nine tenths of the budget", BUDGET / 10 * 9),
            ("one under the budget", BUDGET - 1),
            ("the budget", BUDGET),
            ("one over the budget", BUDGET + 1),
            ("twice the budget", 2 * BUDGET),
        ],
    )
}

fn sources() -> Choices<Source> {
    Choices::of(
        "source",
        [("typed in", Source::Typed), ("the rows", Source::Rows)],
    )
}

/// What a cell holds.
struct Edge {
    document: dageist_editor::document::Document,
    table: DataFrame,
    /// How many values Polars makes.
    makes: u64,
    /// The most the engine can find the range to make, as its bounds and its shortest step say:
    /// a month at least 28 days, a day in a zone at least 23 hours.
    most: u128,
    /// Whether Polars is not asked of the range, which makes it only where its debug builds do not
    /// assert on the clocks of a zone.
    never_run: bool,
}

fn moment_column(name: &str, ticks: i64, unit: TimeUnit, rows: usize) -> polars::prelude::Column {
    Series::new(name.into(), vec![ticks; rows])
        .cast(&DataType::Datetime(unit, None))
        .expect("ticks cast to a moment")
        .into()
}

fn build(made: Made, count: u64, source: Source) -> Result<Edge, String> {
    let typed = source == Source::Typed;
    if !typed && matches!(made, Made::Moments { interval, .. } if interval.contains("ns")) {
        return Err("the interval says nanoseconds, which Polars counts in".to_owned());
    }
    if !typed && matches!(made, Made::FinerThanTheUnit) {
        return Err("the unit the bounds are cut to is given only by a range typed in".to_owned());
    }
    let width = i64::try_from(count - 1).map_err(|_| "a count no moment holds".to_owned())?;
    const DAY_US: i64 = 86_400_000_000;
    let (expression, columns, makes, most): (Value, Vec<polars::prelude::Column>, u64, u128) =
        match made {
            Made::Moments {
                unit,
                interval: text,
                step_us,
            } => {
                let end = START + width * step_us;
                let tick = if unit == TimeUnit::Milliseconds {
                    1_000
                } else {
                    1
                };
                let (start_value, end_value) = if typed {
                    (typed_moment_us(START), typed_moment_us(end))
                } else {
                    (first_of("t0"), first_of("t1"))
                };
                let mut arguments = json!({
                    "start": start_value,
                    "end": end_value,
                    "interval": interval(text),
                });
                if typed {
                    arguments["time_unit"] = json!({
                        "choice": if unit == TimeUnit::Milliseconds { "ms" } else { "us" }
                    });
                }
                (
                    chain(call("polars.datetime_range", arguments), vec![]),
                    vec![
                        moment_column("t0", START / tick, unit, 1),
                        moment_column("t1", end / tick, unit, 1),
                    ],
                    count,
                    u128::from(count),
                )
            }
            Made::Months | Made::Weeks | Made::Days | Made::ZonedDays => {
                let (text, end, most) = match made {
                    Made::Months => {
                        let months = width;
                        let (year, month) = (2000 + months / 12, 1 + months % 12);
                        let end = days_from_civil(year, month, 1) * DAY_US;
                        // A month is at least 28 days.
                        (
                            "1mo",
                            end,
                            u128::try_from((end - START) / (28 * DAY_US) + 1).unwrap_or(0),
                        )
                    }
                    Made::Weeks => ("1w", START + width * 7 * DAY_US, u128::from(count)),
                    Made::Days => ("1d", START + width * DAY_US, u128::from(count)),
                    _ => (
                        "1d",
                        START + width * DAY_US,
                        // A day in a zone is at least 23 hours.
                        u128::try_from((width * DAY_US) / (23 * 3_600_000_000) + 1).unwrap_or(0),
                    ),
                };
                if end > days_from_civil(262_000, 1, 1) * DAY_US {
                    return Err("no calendar holds so many steps from 2000".to_owned());
                }
                let (start_value, end_value) = if typed {
                    (typed_moment_us(START), typed_moment_us(end))
                } else {
                    (first_of("t0"), first_of("t1"))
                };
                let mut arguments = json!({
                    "start": start_value,
                    "end": end_value,
                    "interval": interval(text),
                });
                if matches!(made, Made::ZonedDays) {
                    arguments["time_zone"] = json!({ "time_zone": "Europe/Berlin" });
                }
                (
                    chain(call("polars.datetime_range", arguments), vec![]),
                    vec![
                        moment_column("t0", START, TimeUnit::Microseconds, 1),
                        moment_column("t1", end, TimeUnit::Microseconds, 1),
                    ],
                    count,
                    most,
                )
            }
            Made::Whole(step) => {
                let (start, end) = if step > 0 {
                    (0, step * width + 1)
                } else {
                    (-step * width, -1)
                };
                let (start_value, end_value) = if typed {
                    (whole(start), whole(end))
                } else {
                    (first_of("a"), first_of("b"))
                };
                (
                    chain(
                        call(
                            "polars.int_range",
                            json!({ "start": start_value, "end": end_value, "step": { "integer": step } }),
                        ),
                        vec![],
                    ),
                    vec![
                        Series::new("a".into(), vec![start]).into(),
                        Series::new("b".into(), vec![end]).into(),
                    ],
                    count,
                    u128::from(count),
                )
            }
            Made::FinerThanTheUnit => {
                // 900 microseconds past a millisecond to 100 past another: Polars makes the
                // milliseconds from the first to the last, one more than the width says.
                let (start, end) = (START + 900, START + width * 1_000 + 100);
                (
                    chain(
                        call(
                            "polars.datetime_range",
                            json!({
                                "start": typed_moment_us(start),
                                "end": typed_moment_us(end),
                                "interval": interval("1ms"),
                                "time_unit": { "choice": "ms" },
                            }),
                        ),
                        vec![],
                    ),
                    vec![
                        moment_column("t0", start, TimeUnit::Microseconds, 1),
                        moment_column("t1", end, TimeUnit::Microseconds, 1),
                    ],
                    count,
                    u128::from(count),
                )
            }
            Made::Backwards => {
                // From later than it ends, a span of as many ticks as the count: none are made.
                let end = START;
                let start = START + width * 1_000;
                let (start_value, end_value) = if typed {
                    (typed_moment_us(start), typed_moment_us(end))
                } else {
                    (first_of("t0"), first_of("t1"))
                };
                (
                    chain(
                        call(
                            "polars.datetime_range",
                            json!({ "start": start_value, "end": end_value, "interval": interval("1us") }),
                        ),
                        vec![],
                    ),
                    vec![
                        moment_column("t0", start, TimeUnit::Microseconds, 1),
                        moment_column("t1", end, TimeUnit::Microseconds, 1),
                    ],
                    0,
                    0,
                )
            }
        };
    let table = DataFrame::new(1, columns).map_err(|error| error.to_string())?;
    Ok(Edge {
        document: document_of(&expression),
        table,
        makes,
        most,
        never_run: matches!(made, Made::ZonedDays),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Agreed,
    /// A range that may make more than the budget, which the engine refuses from its bounds and
    /// its shortest step, and Polars is not asked of.
    OverTheBudget,
    /// The engine refuses a range that Polars makes within the budget, because its shortest step
    /// is shorter than the steps it takes.
    Stricter,
    /// Over the budget by the rows: the engine refuses the run with the limit.
    Refused,
    NotRun,
    Unbuildable,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::OverTheBudget,
        Self::Stricter,
        Self::Refused,
        Self::NotRun,
        Self::Unbuildable,
        Self::Differs,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::OverTheBudget => "over the budget, judged from its count",
            Self::Stricter => "engine stricter",
            Self::Refused => "over the budget, refused when it runs",
            Self::NotRun => "not run",
            Self::Unbuildable => "unbuildable",
            Self::Differs => "differs",
        }
    }

    fn is_agreed(self) -> bool {
        self == Self::Agreed
    }

    fn is_judged(self) -> bool {
        matches!(self, Self::Agreed | Self::Differs | Self::Stricter)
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
    let (_, made) = point.made.expect("a range");
    let count = point.count.expect("a count");
    let source = point.source.expect("a source");
    let edge = match build(made, count, source) {
        Ok(edge) => edge,
        Err(reason) => {
            return Judged::new(Verdict(Kind::Unbuildable, reason)).decided_by("the walk's words");
        }
    };
    let inputs = Inputs::new();
    let over = edge.most > u128::from(BUDGET);
    let stricter = over && edge.makes <= BUDGET;
    let verdict = match (source, over) {
        (Source::Typed, true) => {
            let said = rule_of(&walked(&edge.document, &edge.table, &inputs));
            if said.as_deref() == Some(RULE) {
                if stricter {
                    Verdict(
                        Kind::Stricter,
                        "the engine refuses a range its shortest step allows more values of"
                            .to_owned(),
                    )
                } else {
                    Verdict(
                        Kind::OverTheBudget,
                        "the walk refuses it by the rule".to_owned(),
                    )
                }
            } else {
                Verdict(
                    Kind::Differs,
                    format!(
                        "the range makes {} and can make {}; the walk says {said:?}",
                        edge.makes, edge.most
                    ),
                )
            }
        }
        (_, _) if edge.never_run && !over => {
            let said = rule_of(&walked(&edge.document, &edge.table, &inputs));
            match said {
                None => Verdict(Kind::NotRun, "a day in a zone is not made here".to_owned()),
                Some(said) => Verdict(
                    Kind::Differs,
                    format!("the walk refuses a range under the budget: {said}"),
                ),
            }
        }
        (Source::Rows, true) if edge.never_run => Verdict(
            Kind::Unbuildable,
            "a day in a zone is judged typed in only".to_owned(),
        ),
        _ => match ran(&edge.document, &edge.table, &inputs) {
            Err(said) => Verdict(Kind::Differs, format!("Polars panicked: {said}")),
            Ok(report) => match (came(&report), over) {
                (Came::Rows(kept), false) if kept as u64 == edge.makes => {
                    Verdict(Kind::Agreed, String::new())
                }
                (Came::Limit(Limit::MadeValues, requested), true)
                    if u128::from(requested) > u128::from(BUDGET) =>
                {
                    if stricter {
                        Verdict(
                            Kind::Stricter,
                            "the engine refuses a range its shortest step allows more values of"
                                .to_owned(),
                        )
                    } else {
                        Verdict(Kind::Refused, "the run is refused by the limit".to_owned())
                    }
                }
                (came, over) => Verdict(
                    Kind::Differs,
                    format!(
                        "the range makes {} and can make {}; over the budget is {over}; the run \
                         came to {came:?}",
                        edge.makes, edge.most
                    ),
                ),
            },
        },
    };
    Judged::new(verdict).decided_by("the rows")
}

#[test]
fn a_range_is_held_to_the_budget_by_what_polars_steps_and_never_asked_over_it() {
    const TEST: &str = "value_budget_edges::a_range_is_held_to_the_budget_by_what_polars_steps_and_never_asked_over_it";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let known = vec![
            Known::new(
                Kind::OverTheBudget,
                Pattern::new().is("source", "typed in"),
                "the range makes or can make more than the budget, so that Polars is not asked of \
                 it: the cell is judged from its count, and the walk must refuse it by the rule",
            )
            .saying("the walk refuses it by the rule"),
            Known::new(
                Kind::Refused,
                Pattern::new().is("source", "the rows"),
                "the rows decide a range that makes more than the budget, so that the engine \
                 refuses the run with the limit before the call makes a value",
            )
            .saying("the run is refused by the limit"),
            Known::new(
                Kind::Stricter,
                Pattern::new().one_of("range", ["1mo", "1d in Europe/Berlin"]),
                "a month is at least 28 days and a day in a time zone at least 23 hours, which is \
                 the shortest step the engine can count by without asking Polars, so that it \
                 refuses a range that makes the budget or a little less where the steps are longer, \
                 which is stricter by design",
            )
            .saying("the engine refuses a range its shortest step allows more values of"),
            Known::new(
                Kind::NotRun,
                Pattern::new().is("range", "1d in Europe/Berlin"),
                "a build of Polars with debug assertions asserts that every day of a zone has 24 \
                 hours where it steps by days, which it does not across a clock going forward, so \
                 that a range of days in a zone is judged by the walk only",
            )
            .saying("a day in a zone is not made here"),
            Known::new(
                Kind::Unbuildable,
                Pattern::new().is("range", "1d in Europe/Berlin"),
                "a range of days in a zone is judged typed in only",
            )
            .saying("a day in a zone is judged typed in only"),
            Known::new(
                Kind::Unbuildable,
                Pattern::new().is("range", "bounds finer than the unit"),
                "a range is cut to the unit it is given, which only a range typed in gives, and \
                 not to that of the bounds the rows hold",
            )
            .saying("the unit the bounds are cut to is given only by a range typed in"),
            Known::new(
                Kind::Unbuildable,
                Pattern::new().is("source", "the rows"),
                "Polars counts a range of an interval that says nanoseconds in them, whatever the \
                 bounds are, so that the cut of an interval to a unit is shown by a unit given, \
                 which only a range typed in gives",
            )
            .saying("the interval says nanoseconds"),
        ];
        let size = shapes().len() * counts().len() * sources().len();
        let verdicts = Grid::<Point>::new("value-budget-edges")
            .axis(shapes(), |point, made| point.made = Some(*made))
            .axis(counts(), |point, count| point.count = Some(*count))
            .axis(sources(), |point, source| point.source = Some(*source))
            .judge(judge);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known, size / 3);
    });
}
