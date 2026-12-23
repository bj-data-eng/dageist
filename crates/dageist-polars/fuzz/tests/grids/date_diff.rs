//! The grids of this file hold `polars.date_diff` to Polars: they check that the walk and Polars
//! both allow or both refuse the step of each cell, and that the walk gives the dtype that Polars
//! gives.
//!
//! `date_diff` counts the `unit` boundaries from `start` to `end`. Python reads each value as an
//! expression, and a string as a column, and asks Polars for every pair of dtypes at schema
//! resolution; Polars refuses a pair at execution.
//!
//! What the grids cross:
//!
//! - the pairs of the temporal dtypes, each of every time unit, naive, in `UTC` and in zones other
//!   than `UTC`, beside `Time`, a column of nulls, a `Duration`, an integer and a string, each
//!   unit;
//! - every column of the world as `start` and as `end`, beside a `Date`, a `Time`, a `Datetime` and
//!   a null, in the units `day` and `hour`;
//! - the forms of each value: a column, a scalar of it, its first row, its first two rows, a
//!   literal, a null with an explicit dtype and a literal without one;
//! - every context.
//!
//! Each cell asks Polars on a table with rows and on a table with none, in each of its engines.
//!
//! What the axes leave out, and why:
//!
//! - the pairs of every column beside every column: the walk judges each value on its own by the
//!   tables, which the second grid holds for every column, and the pair by the rule, whose branches
//!   the first grid holds;
//! - the units are crossed with every pair of temporal dtypes in the first grid; the other grids
//!   cross `day`, `year` and `hour`, one unit of each branch of the rule.

use dageist_catalog::allowed::{Context, Representative};
use dageist_catalog::choices::DATE_DIFF_UNIT;
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::World;
use polars::prelude::{Column, DataFrame, DataType, Engine, NamedFrom, Series, TimeUnit, TimeZone};
use serde_json::{Value, json};

use dageist_polars_fuzz::axes;

/// The columns of the grid of pairs: each temporal dtype of every time unit, naive, in `UTC` and
/// in zones other than `UTC`, and a null, a `Duration`, an integer and a string.
pub(super) fn pair_columns() -> Vec<(&'static str, DataType)> {
    let zone = |name: &str| {
        Some(
            TimeZone::opt_try_new(Some(name))
                .expect("a zone")
                .expect("a zone"),
        )
    };
    vec![
        ("date", DataType::Date),
        ("time", DataType::Time),
        ("null", DataType::Null),
        ("ms", DataType::Datetime(TimeUnit::Milliseconds, None)),
        ("us", DataType::Datetime(TimeUnit::Microseconds, None)),
        ("ns", DataType::Datetime(TimeUnit::Nanoseconds, None)),
        (
            "ms_utc",
            DataType::Datetime(TimeUnit::Milliseconds, zone("UTC")),
        ),
        (
            "us_utc",
            DataType::Datetime(TimeUnit::Microseconds, zone("UTC")),
        ),
        (
            "ns_utc",
            DataType::Datetime(TimeUnit::Nanoseconds, zone("UTC")),
        ),
        (
            "us_london",
            DataType::Datetime(TimeUnit::Microseconds, zone("Europe/London")),
        ),
        (
            "ns_kathmandu",
            DataType::Datetime(TimeUnit::Nanoseconds, zone("Asia/Kathmandu")),
        ),
        ("duration", DataType::Duration(TimeUnit::Microseconds)),
        ("integer", DataType::Int64),
        ("string", DataType::String),
    ]
}

/// A table of each column of [`pair_columns`]: 1, a null and 3 of its dtype.
pub(super) fn pair_table() -> DataFrame {
    let columns: Vec<Column> = pair_columns()
        .into_iter()
        .map(|(name, dtype)| {
            let made = match dtype {
                DataType::Null => Series::new_null(name.into(), 3),
                _ => Series::new(name.into(), [Some(1_i64), None, Some(3)])
                    .cast(&dtype)
                    .unwrap_or_else(|error| panic!("a column of {dtype}: {error}")),
            };
            made.into()
        })
        .collect();
    DataFrame::new(3, columns).expect("columns of three rows")
}

/// The call of `date_diff` of `start` and `end` in `unit`.
fn date_diff(start: Value, end: Value, unit: &str) -> Value {
    expression_from(
        call(
            "polars.date_diff",
            json!({ "start": start, "end": end, "unit": doc::choice(unit) }),
        ),
        Vec::new(),
    )
}

/// The case of a `select` of `expression` run on `table`.
fn selected(expression: Value, table: DataFrame) -> Result<Case, String> {
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
        table,
        Connections::new(),
    )
}

fn question(engine: Engine) -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_the_empty_table()
        .on(engine)
}

fn units(names: &[&'static str]) -> Choices<&'static str> {
    Choices::of("unit", names.iter().map(|unit| (*unit, *unit)))
}

/// The units that reach each branch of the rule: a calendar unit of a day, one longer, and a unit
/// shorter than a day.
fn units_of_each_branch() -> Choices<&'static str> {
    units(&["day", "year", "hour"])
}

#[derive(Default)]
struct Point {
    start: Value,
    end: Value,
    unit: &'static str,
    engine: Option<Engine>,
    context: Option<Context>,
}

impl Point {
    fn call(&self) -> Value {
        date_diff(self.start.clone(), self.end.clone(), self.unit)
    }

    fn engine(&self) -> Engine {
        self.engine.expect("an engine")
    }
}

fn pair_axis(name: &'static str) -> Choices<&'static str> {
    Choices::of(
        name,
        pair_columns()
            .into_iter()
            .map(|(column, _)| (column, column)),
    )
}

#[test]
fn date_diff_counts_between_the_pairs_of_temporal_dtypes_that_polars_takes() {
    Grid::<Point>::new("date-diff-pairs")
        .axis(pair_axis("start"), |point, name| point.start = column(name))
        .axis(pair_axis("end"), |point, name| point.end = column(name))
        .axis(units(DATE_DIFF_UNIT), |point, unit| point.unit = unit)
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| question(point.engine()).judge(selected(point.call(), pair_table())))
        .assert_agree(&known(), 4_000);
}

/// The column of the world of `class`.
fn column_of(class: Representative) -> Value {
    let label = class.name();
    column(
        &World::get()
            .columns("class")
            .get(label)
            .unwrap_or_else(|| panic!("the world holds {label}"))
            .name,
    )
}

/// The other value of the grid of every column, as a column of the world.
fn others() -> Choices<Value> {
    use Representative as R;
    Choices::of(
        "other",
        [
            ("a Date", column_of(R::Date)),
            ("a Time", column_of(R::Time)),
            ("a Datetime", column_of(R::Datetime)),
            ("a null", column_of(R::Null)),
        ],
    )
}

#[test]
fn every_column_of_the_world_is_a_start_and_an_end_as_polars_takes_it() {
    Grid::<(Value, Value, bool, &'static str, Option<Engine>)>::new("date-diff-columns")
        .axis(
            World::get()
                .columns("column")
                .map(|held| (held.name.clone(), held.label)),
            |point, (name, _)| point.0 = column(name),
        )
        .axis(others(), |point, other| point.1 = other.clone())
        .axis(
            Choices::of("position", [("start", false), ("end", true)]),
            |point, swapped| point.2 = *swapped,
        )
        .axis(units(&["day", "hour"]), |point, unit| point.3 = unit)
        .axis(axes::engines(), |point, engine| point.4 = Some(*engine))
        .judge(|(held, other, swapped, unit, engine)| {
            let (start, end) = if *swapped {
                (other.clone(), held.clone())
            } else {
                (held.clone(), other.clone())
            };
            question(engine.expect("an engine")).judge(selected(
                date_diff(start, end, unit),
                World::get().frame().clone(),
            ))
        })
        .assert_agree(&known(), 1_000);
}

/// The forms of a value of each temporal class, and the literals without an explicit dtype.
fn forms(name: &'static str) -> Choices<Value> {
    let mut axis = Choices::new(name);
    for class in [
        Representative::Date,
        Representative::Datetime,
        Representative::Time,
    ] {
        let label = class.name();
        let held = column_of(class);
        let first = then(held.clone(), [call("Expr.first", json!({}))]);
        let row = then(
            held.clone(),
            [call("Expr.head", json!({ "n": doc::integer_literal(1) }))],
        );
        let literal = literals::one_of(class).expect("a literal of a temporal class");
        let null = literals::null_of(class).expect("a null of a temporal class");
        axis = axis
            .with(format!("{label} a column"), held)
            .with(format!("{label} a scalar"), first)
            .with(format!("{label} the first row"), row)
            .with(
                format!("{label} two values"),
                then(
                    column_of(class),
                    [call("Expr.head", json!({ "n": doc::integer_literal(2) }))],
                ),
            )
            .with(format!("{label} a literal"), literal.expression())
            .with(format!("{label} a null with its dtype"), null.expression());
    }
    axis.with("an integer without a dtype", doc::integer_literal(1))
        .with(
            "a null without a dtype",
            expression_from(
                call("polars.lit", json!({ "value": { "boolean": null } })),
                Vec::new(),
            ),
        )
}

#[test]
fn date_diff_takes_each_form_of_its_values_as_polars_does() {
    Grid::<Point>::new("date-diff-forms")
        .axis(forms("start"), |point, start| point.start = start.clone())
        .axis(forms("end"), |point, end| point.end = end.clone())
        .axis(units_of_each_branch(), |point, unit| point.unit = unit)
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            question(point.engine())
                .with_names()
                .judge(selected(point.call(), World::get().frame().clone()))
        })
        .assert_agree(&known(), 1_500);
}

/// Pairs of columns of the world, each of a branch of the walk: two of one dtype, of each temporal
/// class, a `Date` beside a `Time`, and a naive `Datetime` beside a time-zone-aware one.
fn context_pairs() -> Choices<(Value, Value)> {
    use Representative as R;
    let of = column_of;
    Choices::of(
        "pair",
        [
            ("two dates", (of(R::Date), of(R::Date))),
            ("two datetimes", (of(R::Datetime), of(R::Datetime))),
            ("two times", (of(R::Time), of(R::Time))),
            ("a date beside a time", (of(R::Date), of(R::Time))),
            (
                "a naive beside a zoned datetime",
                (of(R::Datetime), of(R::DatetimeZoned)),
            ),
        ],
    )
}

#[test]
fn date_diff_stands_in_each_context_as_polars_takes_it() {
    Grid::<Point>::new("date-diff-contexts")
        .axis(contexts::contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(context_pairs(), |point, (start, end)| {
            point.start = start.clone();
            point.end = end.clone();
        })
        .axis(units_of_each_branch(), |point, unit| point.unit = unit)
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            question(point.engine()).with_names().judge(contexts::at(
                point.context.expect("a context"),
                point.call(),
                World::get().frame().clone(),
            ))
        })
        .assert_agree(&known(), 300);
}

/// The first row of a column of each temporal class, as a form of the grid of the forms.
fn first_rows() -> Vec<String> {
    [
        Representative::Date,
        Representative::Datetime,
        Representative::Time,
    ]
    .map(|class| format!("{} the first row", class.name()))
    .into()
}

/// The cells of the grids of `date_diff` that are known to differ.
fn known() -> Vec<Known<Kind>> {
    let classless = Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().one_of("column", ["Binary", "Categorical", "Enum"]),
        "Polars refuses Binary, Categorical and Enum, which the tables have no class for, so the \
         walk does not tell what `date_diff` takes of one (#237)",
    )
    .saying_one_of(&[
        "expects Date, Datetime or Time",
        "failed to determine supertype",
    ])
    .shared();
    ["start", "end"]
        .into_iter()
        .map(|value| {
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of(value, first_rows()),
                "the first row is a scalar on every table that has a row, which Polars broadcasts \
                 to the rows of the other value, and the walk reads it as a count the data decide, \
                 which is neither a scalar nor the table's rows: stricter by design (#232)",
            )
            .saying("rule values-meet-in-count")
            .shared()
        })
        .chain([classless])
        .collect()
}
