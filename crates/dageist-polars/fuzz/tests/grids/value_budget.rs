//! Every call that makes values of a count, a length, an interval or bounds, crossed with counts
//! at, under and over the budget of values a call may make, typed in and decided by the rows.
//!
//! The calls are found in the catalogue: the functions that start a range, a repeat or a linear
//! space, the methods that pad a text to a length, and the methods that split a text into as many
//! fields as they are told. A count that passes the budget is never asked of Polars. Where it is
//! typed in, the walk refuses it by the rule `values-fit-the-budget`, and the cell is judged from
//! its count. Where the rows decide it, the cell is run on counts of at most twice the budget,
//! which Polars makes in a moment, and the engine must refuse the run before the call makes a
//! value. A count of more is not run: a run that is not refused would ask Polars for more than a
//! machine holds.

use dageist_catalog::{Counting, Entry, Role};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::limits::{MAX_MADE_VALUES, MAX_ZFILL_CHARACTERS};
use dageist_engine_contract::{Inputs, RefusalSource, StepRows};
use dageist_fuzz::grid::{Choices, Grid, Judged, Kind as GridKind, Known, Outcome, Pattern};
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::doc::{
    call, chain, column_then as field_then, document, many, step, whole,
};
use dageist_polars_fuzz::{fixture_engine, with_engine};
use polars::prelude::{DataFrame, DataType, NamedFrom, Series, TimeUnit};
use serde_json::{Value, json};

use super::support;

/// The most values a call may make, as the engine states it.
const BUDGET: u64 = MAX_MADE_VALUES;

/// The rule that refuses a call that makes more.
const RULE: &str = "values-fit-the-budget";

/// The most values a cell whose count the rows decide is run on: a count that Polars makes in a
/// moment, were the engine not to refuse it.
const MOST_RUN: u64 = 2 * BUDGET;

/// The most fields of a struct that a cell is run on: Polars makes a field of a split in about
/// twenty microseconds, so that the budget is twenty seconds.
const MOST_FIELDS_RUN: u64 = 20_000;

/// The most characters `str.zfill` pads a text to: Polars writes its zeros by a width that a
/// format holds in 16 bits, and panics on a longer one.
const ZFILL_MOST: u64 = MAX_ZFILL_CHARACTERS;

/// The rows of the table the text calls run on.
const ROWS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A number, a date, a moment or a time typed in.
    Typed,
    /// A value the rows hold.
    Rows,
}

#[derive(Default)]
struct Point {
    call: Option<&'static Entry>,
    count: Option<u64>,
    source: Option<Source>,
}

/// The most a call may make: the budget, and for `str.zfill` what Polars writes zeros for.
fn most_of(entry: &Entry) -> u64 {
    if entry.id().as_str() == "Expr.str.zfill" {
        ZFILL_MOST
    } else {
        BUDGET
    }
}

/// What a call counts that the budget bounds.
fn counted(entry: &Entry) -> bool {
    makes_values(entry) || pads(entry) || splits(entry)
}

/// A function that starts a range, a repeat or a linear space.
fn makes_values(entry: &Entry) -> bool {
    Counting::of(entry, &[]) == Some(Counting::TheArguments)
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

const COUNTS: [(&str, u64); 14] = [
    ("none", 0),
    ("one", 1),
    ("seven", 7),
    ("twenty thousand", 20_000),
    ("the most zfill pads to", ZFILL_MOST),
    ("one past what zfill pads to", ZFILL_MOST + 1),
    ("one under the budget", BUDGET - 1),
    ("the budget", BUDGET),
    ("one over the budget", BUDGET + 1),
    ("twice the budget", 2 * BUDGET),
    ("2^31", 1 << 31),
    ("2^32", 1 << 32),
    ("2^40", 1 << 40),
    ("the most a whole number holds", i64::MAX as u64),
];

fn counts() -> Choices<u64> {
    Choices::of("count", COUNTS)
}

fn sources() -> Choices<Source> {
    Choices::of(
        "source",
        [("typed in", Source::Typed), ("the rows", Source::Rows)],
    )
}

/// The days from 1970-01-01 to a date, and the date of a number of days.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let of_day = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_day - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let of_year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let year = of_year + era * 400;
    let of_day = of_era - (365 * of_year + of_year / 4 - of_year / 100);
    let shifted_month = (5 * of_day + 2) / 153;
    let day = of_day - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// What a cell is made of: the expression of the select, the table it runs on, the values it
/// makes where it is under the budget, and what the budget counts.
struct Built {
    expression: Value,
    table: DataFrame,
    makes: u64,
    counted: u64,
}

fn typed_date(days: i64) -> Value {
    let (year, month, day) = civil_from_days(days);
    chain(
        call(
            "polars.date",
            json!({ "year": whole(year), "month": whole(month), "day": whole(day) }),
        ),
        vec![],
    )
}

/// A moment of a number of milliseconds past 1970, made of its parts.
fn typed_moment(milliseconds: i64) -> Value {
    let days = milliseconds.div_euclid(86_400_000);
    let of_day = milliseconds.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    chain(
        call(
            "polars.datetime",
            json!({
                "year": whole(year),
                "month": whole(month),
                "day": whole(day),
                "hour": whole(of_day / 3_600_000),
                "minute": whole(of_day / 60_000 % 60),
                "second": whole(of_day / 1_000 % 60),
                "microsecond": whole(of_day % 1_000 * 1_000),
            }),
        ),
        vec![],
    )
}

/// A time of day of a number of microseconds past midnight, made of its parts.
fn typed_time(microseconds: u64) -> Value {
    let microseconds = i64::try_from(microseconds).expect("a time of day");
    chain(
        call(
            "polars.time",
            json!({
                "hour": whole(microseconds / 3_600_000_000),
                "minute": whole(microseconds / 60_000_000 % 60),
                "second": whole(microseconds / 1_000_000 % 60),
                "microsecond": whole(microseconds % 1_000_000),
            }),
        ),
        vec![],
    )
}

fn first_of(column: &str) -> Value {
    field_then(column, vec![call("Expr.first", json!({}))])
}

fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

fn whole_count(count: u64) -> Result<i64, String> {
    i64::try_from(count).map_err(|_| "a count no whole number holds".to_owned())
}

/// The table of the cell: one row for what the rows decide a count of, or the rows of text.
fn table(count: u64, spans: &[(&str, DataType, i64)]) -> DataFrame {
    let mut columns = vec![
        Series::new("n".into(), vec![whole_count(count).unwrap_or(0); ROWS]).into(),
        Series::new("s".into(), ["a", "bb", "ccc"]).into(),
    ];
    for (name, dtype, value) in spans {
        columns.push(
            Series::new((*name).into(), vec![*value; ROWS])
                .cast(dtype)
                .expect("a count of days, moments or times casts to its dtype")
                .into(),
        );
    }
    DataFrame::new(ROWS, columns).expect("columns of equal length")
}

/// The cell of a call, a count and where the count comes from, or why it cannot be built.
#[allow(clippy::too_many_lines)]
fn build(entry: &'static Entry, count: u64, source: Source) -> Result<Built, String> {
    let signed = whole_count(count)?;
    let typed = source == Source::Typed;
    let amount = |column: &str| {
        if typed {
            whole(signed)
        } else {
            first_of(column)
        }
    };
    let id = entry.id();
    let (expression, makes, counted, spans): (Value, u64, u64, Vec<(&str, DataType, i64)>) =
        match id.as_str() {
            "polars.int_range" => (
                chain(
                    call(
                        "polars.int_range",
                        json!({ "start": whole(0), "end": amount("n") }),
                    ),
                    vec![],
                ),
                count,
                count,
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
                count,
                count,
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
                count,
                count,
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
                    count,
                    count,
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
                    count,
                    count,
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
                if count > 86_400_000_000 {
                    return Err("a day holds no more microseconds than 86400000000".to_owned());
                }
                if count == 0 {
                    return Err("no time of day is before midnight".to_owned());
                }
                let last = signed - 1;
                let (start, end) = if typed {
                    (typed_time(0), typed_time(count.saturating_sub(1)))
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
                    count,
                    count,
                    vec![
                        ("m0", DataType::Time, 0),
                        ("m1", DataType::Time, last * 1_000),
                    ],
                )
            }
            "Expr.str.pad_start" | "Expr.str.pad_end" | "Expr.str.zfill" => {
                let length = if typed {
                    whole(signed)
                } else {
                    field_then("n", vec![])
                };
                (
                    field_then("s", vec![call(id.as_str(), json!({ "length": length }))]),
                    ROWS as u64,
                    count,
                    vec![],
                )
            }
            "Expr.str.splitn" | "Expr.str.split_exact" => {
                if !typed {
                    return Err("the number of fields is a number typed in".to_owned());
                }
                let by = chain(
                    call("polars.lit", json!({ "value": { "string": "," } })),
                    vec![],
                );
                let fields = if id.as_str() == "Expr.str.split_exact" {
                    count + 1
                } else {
                    count
                };
                (
                    field_then(
                        "s",
                        vec![call(
                            id.as_str(),
                            json!({ "by": by, "n": { "integer": signed } }),
                        )],
                    ),
                    ROWS as u64,
                    fields,
                    vec![],
                )
            }
            other => return Err(format!("the grid builds no cell of {other}")),
        };
    let spans: Vec<(&str, DataType, i64)> = spans;
    Ok(Built {
        expression,
        table: table(count, &spans),
        makes,
        counted,
    })
}

fn document_of(expression: &Value) -> Document {
    Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression.clone()]) }),
        )]),
        dageist_polars_fuzz::asked_policy(),
    )
    .expect("a document")
}

/// What the walk says of the step, and never what Polars does: a count over the budget must not
/// reach it.
fn walked(document: &Document, table: &DataFrame) -> Walk {
    with_engine(|context| {
        document.steps()[0]
            .walk(
                0,
                &from_polars_schema(table.schema()),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the engine answers the walk's questions")
    })
}

fn rule_of(walk: &Walk) -> Option<String> {
    walk.refusal()
        .map(|refusal| match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}: {}", refusal.refusal().reason()),
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// The walk takes it and Polars makes the values it counts.
    Agreed,
    /// A count over the budget, typed in: the walk refuses it by the rule, and Polars is not
    /// asked.
    OverTheBudget,
    /// A count over the budget that the rows decide: the engine refuses the run, and the call
    /// makes no value.
    Refused,
    /// A count under the budget that is not run, for Polars would take too long to make it.
    NotRun,
    Unbuildable,
    Differs,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::OverTheBudget,
        Self::Refused,
        Self::NotRun,
        Self::Unbuildable,
        Self::Differs,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::OverTheBudget => "over the budget, judged from its count",
            Self::Refused => "over the budget, refused when the rows run",
            Self::NotRun => "not run",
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

fn judge(point: &Point) -> Judged<Verdict> {
    let entry = point.call.expect("a call");
    let count = point.count.expect("a count");
    let source = point.source.expect("a source");
    let built = match build(entry, count, source) {
        Ok(built) => built,
        Err(reason) => {
            return Judged::new(Verdict(Kind::Unbuildable, reason)).decided_by(WALK_DECIDED);
        }
    };
    let document = document_of(&built.expression);
    let over = built.counted > most_of(entry);
    match (source, over) {
        (Source::Typed, true) => {
            let walk = walked(&document, &built.table);
            let said = rule_of(&walk);
            let verdict = if said.as_deref() == Some(RULE) {
                Verdict(
                    Kind::OverTheBudget,
                    "the walk refuses it by the rule".to_owned(),
                )
            } else {
                Verdict(
                    Kind::Differs,
                    format!(
                        "{} are more than the budget and the walk says {said:?}",
                        built.counted
                    ),
                )
            };
            Judged::new(verdict).decided_by(WALK_DECIDED)
        }
        (Source::Rows, true) if built.counted > MOST_RUN => Judged::new(Verdict(
            Kind::Unbuildable,
            "a count of more than twice the budget is never run".to_owned(),
        ))
        .decided_by(WALK_DECIDED),
        (_, false) if splits(entry) && built.counted > MOST_FIELDS_RUN => {
            let walk = walked(&document, &built.table);
            let verdict = match rule_of(&walk) {
                None => Verdict(Kind::NotRun, "a struct of that many fields".to_owned()),
                Some(said) => Verdict(
                    Kind::Differs,
                    format!("the walk refuses a count under the budget: {said}"),
                ),
            };
            Judged::new(verdict).decided_by(WALK_DECIDED)
        }
        _ => {
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_engine(|context| {
                    document.run_on(
                        &Inputs::new(),
                        &fixture_engine().working_rows_from_native(built.table.clone()),
                        context,
                    )
                })
                .expect("the table has a schema")
            }));
            let report = match ran {
                Ok(report) => report,
                Err(payload) => {
                    let said = payload
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| {
                            payload
                                .downcast_ref::<&str>()
                                .map(|text| (*text).to_owned())
                        })
                        .unwrap_or_default();
                    return Judged::new(Verdict(
                        Kind::Differs,
                        format!("Polars panicked on a count of {}: {said}", built.counted),
                    ))
                    .decided_by(ROWS_DECIDED);
                }
            };
            let step = &report.steps()[0];
            let walk_said = step
                .walk()
                .refusal()
                .map(|refusal| refusal.refusal().reason().to_owned());
            let verdict = match (step.rows(), over, walk_said) {
                (StepRows::Counted(rows), false, None) if rows.kept() as u64 == built.makes => {
                    Verdict(Kind::Agreed, String::new())
                }
                (StepRows::Failed(_), true, None) => {
                    Verdict(Kind::Refused, "the run is refused".to_owned())
                }
                (rows, over, walk) => Verdict(
                    Kind::Differs,
                    format!(
                        "{} counted, {} made; over the budget is {over}; the walk says {walk:?}; \
                         the rows are {}",
                        built.counted,
                        built.makes,
                        match rows {
                            StepRows::Counted(rows) => format!("counted as {}", rows.kept()),
                            StepRows::Failed(error) => format!("failed: {error}"),
                            other => format!("{other:?}"),
                        }
                    ),
                ),
            };
            Judged::new(verdict).decided_by(ROWS_DECIDED)
        }
    }
}

#[test]
fn a_call_that_makes_more_values_than_the_budget_is_refused_and_never_asked_of_polars() {
    const TEST: &str = "value_budget::a_call_that_makes_more_values_than_the_budget_is_refused_and_never_asked_of_polars";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        run_the_grid();
    });
}

fn run_the_grid() {
    let known = vec![
        Known::new(
            Kind::OverTheBudget,
            Pattern::new().is("source", "typed in"),
            "the count is more than the budget, so that Polars is not asked to make it: the cell is \
             judged from its count, and the walk must refuse it by the rule",
        )
        .saying("the walk refuses it by the rule"),
        Known::new(
            Kind::Refused,
            Pattern::new().is("source", "the rows"),
            "the rows decide a count that is more than the budget, so that the walk cannot know it \
             and the engine refuses the run where it builds the call, before the call makes a \
             value: Polars is asked for the count alone",
        )
        .saying("the run is refused"),
        Known::new(
            Kind::NotRun,
            Pattern::new().one_of("call", ["Expr.str.splitn", "Expr.str.split_exact"]),
            "Polars makes a struct of as many fields as it is told, which it does in about twenty \
             microseconds a field, so that a struct of a million fields takes it twenty seconds: the \
             walk must take the count, and Polars is not asked",
        )
        .saying("a struct of that many fields"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new(),
            "the cell cannot be made, or is not run: a count that no calendar, day or struct of \
             text holds, one the rows hold of more than twice the budget, which a run that were \
             not refused would ask Polars to make, or a number of fields that is a number typed in",
        ),
    ];
    let size = calls().len() * counts().len() * sources().len();
    let verdicts = Grid::<Point>::new("value-budget")
        .axis(calls(), |point, entry| point.call = Some(*entry))
        .axis(counts(), |point, count| point.count = Some(*count))
        .axis(sources(), |point, source| point.source = Some(*source))
        .judge(judge);
    // What fails the run is said by the default hook.
    drop(std::panic::take_hook());
    verdicts.assert_agree(&known, size / 4);
}
