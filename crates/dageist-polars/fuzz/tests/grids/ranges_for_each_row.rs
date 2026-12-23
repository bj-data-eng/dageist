//! The grids of this file hold to Polars the five functions that give a range for each row:
//! `polars.date_ranges`, `datetime_ranges`, `time_ranges`, `int_ranges` and `linear_spaces`. They
//! check that the walk and Polars both allow or both refuse the step of each cell, and that the
//! walk gives the dtype that Polars gives.
//!
//! Each gives a `List` for each row of the values from the row's `start` to its `end`, or an
//! `Array` for `linear_spaces` with `as_array`, and broadcasts its arguments as `concat_list` does.
//! Polars makes every list it is told to and refuses no size first, so each cell is asked only
//! where the guard of the harness bounds its values: `dageist_polars_fuzz::range_size`.
//!
//! What the grids cross:
//!
//! - every column of the world as `start` beside every column as `end`, one of each dtype group in
//!   a quick run;
//! - the pairs of the temporal dtypes, of every time unit, naive, in `UTC` and in zones other than
//!   `UTC`, beside a `Time`, a null, a `Duration`, an integer and a string;
//! - `datetime_ranges` over those pairs with each `time_unit`, a `time_zone` and intervals of whole
//!   days, one that says `ns`;
//! - each form of each bound beside each form of the other: a column, a scalar of it, its first
//!   row, its first two rows, a literal, a null with an explicit dtype, a null without one and an
//!   integer literal without a dtype, and for `time_ranges` a literal outside one day and no bound;
//! - the intervals that Polars refuses and takes, also beside a null bound, and `closed`;
//! - the `step` and the `dtype` of `int_ranges`;
//! - the `num_samples` of `linear_spaces`, a column of every class and dtype among them, `closed`
//!   and `as_array`;
//! - every context.
//!
//! Each cell asks Polars on a table with rows and on a table with none, in each of its engines.
//!
//! What the axes leave out, and why: a literal `num_samples` or bound that makes a list past what
//! the harness asks, such as a `Datetime` given as `num_samples`, which Polars reads as its
//! physical value. The guard's own tests hold those sizes.

use dageist_catalog::allowed::{Context, Representative};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_root_dtype_difference,
};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, Engine};
use serde_json::{Map, Value, json};

use super::date_diff::{pair_columns, pair_table};

/// A function of a range for each row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ranges {
    Date,
    Datetime,
    Time,
    Int,
    Linear,
}

impl Ranges {
    const ALL: [Self; 5] = [
        Self::Date,
        Self::Datetime,
        Self::Time,
        Self::Int,
        Self::Linear,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Date => "polars.date_ranges",
            Self::Datetime => "polars.datetime_ranges",
            Self::Time => "polars.time_ranges",
            Self::Int => "polars.int_ranges",
            Self::Linear => "polars.linear_spaces",
        }
    }

    /// The class of the bounds that the grids of the forms and of the contexts give it.
    const fn bounds(self) -> Representative {
        match self {
            Self::Date => Representative::Date,
            Self::Datetime => Representative::Datetime,
            Self::Time => Representative::Time,
            Self::Int => Representative::Int64,
            Self::Linear => Representative::Float64,
        }
    }

    /// The call of the range from `start` to `end`, with `more` arguments beside them;
    /// `linear_spaces` is given three samples where `more` gives no number of them.
    fn call(self, start: Option<Value>, end: Option<Value>, more: &[(&str, Value)]) -> Value {
        let mut arguments = Map::new();
        for (name, value) in [("start", start), ("end", end)] {
            if let Some(value) = value {
                arguments.insert(name.to_owned(), value);
            }
        }
        for (name, value) in more {
            arguments.insert((*name).to_owned(), value.clone());
        }
        if self == Self::Linear && !arguments.contains_key("num_samples") {
            arguments.insert("num_samples".to_owned(), doc::integer_literal(3));
        }
        expression_from(call(self.id(), Value::Object(arguments)), Vec::new())
    }
}

fn ranges(name: &'static str, keep: &[Ranges]) -> Choices<Ranges> {
    let mut axis = Choices::new(name);
    for range in Ranges::ALL {
        axis = if keep.contains(&range) {
            axis.with(range.id(), range)
        } else {
            axis.leave_out(
                range.id(),
                "the grid crosses what the function takes; the other grids of the file hold it",
            )
        };
    }
    axis
}

fn question(engine: Engine) -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_the_empty_table()
        .on(engine)
}

/// Judges the case as `question` says, and holds a dtype that the walk claims in full, with its
/// time unit, time zone and width, to the dtype that Polars gives.
fn judged(question: Question, case: Result<Case, String>) -> Judged<Outcome> {
    let difference = case.as_ref().ok().and_then(exact_root_dtype_difference);
    let judged = question.judge(case);
    match (judged.outcome(), difference) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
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

#[derive(Default)]
struct Point {
    range: Option<Ranges>,
    start: Option<Value>,
    end: Option<Value>,
    more: Vec<(&'static str, Value)>,
    engine: Option<Engine>,
    context: Option<Context>,
}

impl Point {
    fn range(&self) -> Ranges {
        self.range.expect("a range")
    }

    fn call(&self) -> Value {
        self.range()
            .call(self.start.clone(), self.end.clone(), &self.more)
    }

    fn engine(&self) -> Engine {
        self.engine.expect("an engine")
    }

    fn give(&mut self, name: &'static str, value: Option<Value>) {
        if let Some(value) = value {
            self.more.push((name, value));
        }
    }
}

/// The column of the world that a bound reads.
fn world_column(name: &'static str) -> Choices<Column> {
    World::get().columns_of_run(name)
}

#[test]
fn a_range_for_each_row_takes_the_dtypes_of_its_bounds_as_polars_does() {
    Grid::<Point>::new("row-ranges-columns")
        .axis(ranges("range", &Ranges::ALL), |point, range| {
            point.range = Some(*range);
        })
        .axis(world_column("start"), |point, held| {
            point.start = Some(column(&held.name));
        })
        .axis(world_column("end"), |point, held| {
            point.end = Some(column(&held.name));
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            judged(
                question(point.engine()),
                selected(point.call(), World::get().frame().clone()),
            )
        })
        .assert_agree(&known(), 4_000);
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
fn a_range_for_each_row_takes_the_temporal_bounds_of_two_dtypes_as_polars_does() {
    Grid::<Point>::new("row-ranges-pairs")
        .axis(
            ranges(
                "range",
                &[Ranges::Date, Ranges::Datetime, Ranges::Time, Ranges::Linear],
            ),
            |point, range| point.range = Some(*range),
        )
        .axis(pair_axis("start"), |point, name| {
            point.start = Some(column(name));
        })
        .axis(pair_axis("end"), |point, name| {
            point.end = Some(column(name));
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            judged(
                question(point.engine()),
                selected(point.call(), pair_table()),
            )
        })
        .assert_agree(&known(), 2_000);
}

/// An argument given or left out, as a choice of an axis.
fn given(
    name: &'static str,
    values: impl IntoIterator<Item = (&'static str, Option<Value>)>,
) -> Choices<Option<Value>> {
    Choices::of(name, values)
}

#[test]
fn datetime_ranges_gives_the_time_unit_and_the_time_zone_that_polars_gives() {
    Grid::<Point>::new("row-ranges-datetime-options")
        .axis(pair_axis("start"), |point, name| {
            point.range = Some(Ranges::Datetime);
            point.start = Some(column(name));
        })
        .axis(pair_axis("end"), |point, name| {
            point.end = Some(column(name));
        })
        .axis(
            given(
                "time_unit",
                [
                    ("no time unit", None),
                    ("ns", Some(doc::choice("ns"))),
                    ("us", Some(doc::choice("us"))),
                    ("ms", Some(doc::choice("ms"))),
                ],
            ),
            |point, unit| point.give("time_unit", unit.clone()),
        )
        .axis(
            given(
                "time_zone",
                [
                    ("no time zone", None),
                    ("UTC", Some(json!({ "time_zone": "UTC" }))),
                    ("London", Some(json!({ "time_zone": "Europe/London" }))),
                ],
            ),
            |point, zone| point.give("time_zone", zone.clone()),
        )
        .axis(
            given(
                "interval",
                [
                    ("no interval", None),
                    ("1mo", Some(json!({ "duration": "1mo" }))),
                    (
                        "a day of ns",
                        Some(json!({ "duration": "86400000000000ns" })),
                    ),
                ],
            ),
            |point, interval| point.give("interval", interval.clone()),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            judged(
                question(point.engine()),
                selected(point.call(), pair_table()),
            )
        })
        .assert_agree(&known(), 4_000);
}

/// The forms of a bound of `class`: from a column, from a literal and none.
fn forms(point: &Point, form: Form) -> Option<Value> {
    let class = point.range().bounds();
    let held = column_of(class);
    let literal = || {
        literals::one_of(class)
            .expect("a literal of the class")
            .expression()
    };
    match form {
        Form::Column => Some(held),
        Form::Scalar => Some(then(held, [call("Expr.first", json!({}))])),
        Form::FirstRow => Some(then(
            held,
            [call("Expr.head", json!({ "n": doc::integer_literal(1) }))],
        )),
        Form::Literal => Some(literal()),
        Form::NullWithDtype => Some(
            literals::null_of(class)
                .expect("a null of the class")
                .expression(),
        ),
        Form::Null => Some(expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            Vec::new(),
        )),
        Form::TwoValues => Some(then(
            column_of(class),
            [call("Expr.head", json!({ "n": doc::integer_literal(2) }))],
        )),
        Form::Integer => Some(doc::integer_literal(1)),
        Form::OutsideOneDay => Some(doc::integer_literal(-1)),
        Form::None => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Column,
    Scalar,
    FirstRow,
    TwoValues,
    Literal,
    NullWithDtype,
    Null,
    Integer,
    OutsideOneDay,
    None,
}

/// The forms of a bound that every range takes.
fn common_forms() -> Vec<(&'static str, Form)> {
    vec![
        ("a column", Form::Column),
        ("a scalar", Form::Scalar),
        ("the first row", Form::FirstRow),
        ("two values", Form::TwoValues),
        ("a literal", Form::Literal),
        ("a null with an explicit dtype", Form::NullWithDtype),
        ("a null without a dtype", Form::Null),
        ("an integer without a dtype", Form::Integer),
    ]
}

/// The grid named `name` of each form of each bound of the ranges `kept`, with the forms of a
/// bound that `forms_of_it` adds to the common ones, which judges at least `least` cells.
fn forms_grid(
    name: &'static str,
    kept: &[Ranges],
    forms_of_it: &[(&'static str, Form)],
    least: usize,
) {
    let mut listed = common_forms();
    listed.extend_from_slice(forms_of_it);
    Grid::<(Point, Option<Form>, Option<Form>)>::new(name)
        .axis(ranges("range", kept), |point, range| {
            point.0.range = Some(*range);
        })
        .axis(Choices::of("start", listed.clone()), |point, form| {
            point.1 = Some(*form);
        })
        .axis(Choices::of("end", listed), |point, form| {
            point.2 = Some(*form);
        })
        .axis(axes::engines(), |point, engine| {
            point.0.engine = Some(*engine)
        })
        .judge(|(point, start, end)| {
            let start = forms(point, start.expect("a form"));
            let end = forms(point, end.expect("a form"));
            judged(
                question(point.engine()).with_names(),
                selected(
                    point.range().call(start, end, &[]),
                    World::get().frame().clone(),
                ),
            )
        })
        .assert_agree(&known(), least);
}

#[test]
fn a_range_for_each_row_takes_each_form_of_its_bounds_as_polars_does() {
    forms_grid(
        "row-ranges-forms",
        &[Ranges::Date, Ranges::Datetime, Ranges::Int, Ranges::Linear],
        &[],
        500,
    );
}

#[test]
fn time_ranges_takes_each_form_of_its_bounds_as_polars_does() {
    forms_grid(
        "row-ranges-time-forms",
        &[Ranges::Time],
        &[
            ("outside one day", Form::OutsideOneDay),
            ("no bound", Form::None),
        ],
        200,
    );
}

/// The intervals of the grid of the intervals: each that Polars refuses a way, and each unit that
/// it takes.
const INTERVALS: [&str; 18] = [
    "1d", "1w", "1mo", "1q", "1y", "1h", "90m", "1s", "1ms", "1us", "1ns", "0d", "-1d", "0ns",
    "-1h", "1x", "", "1d1h",
];

/// Where the two bounds of a cell of the grid of the intervals come from.
#[derive(Debug, Clone, Copy, Default)]
enum Bounds {
    #[default]
    Columns,
    Literals,
    /// A null with the dtype of the bounds, beside a literal.
    NullStart,
    NullEnd,
}

/// The dtype of the bounds of `range`, as a literal's `dtype` writes it.
fn bound_dtype(range: Ranges) -> &'static str {
    match range {
        Ranges::Date => "Date",
        Ranges::Datetime => "Datetime(time_unit='us', time_zone=None)",
        _ => "Time",
    }
}

/// The bounds of `range` as `bounds` says.
fn interval_bounds(range: Ranges, bounds: Bounds) -> (Value, Value) {
    let null = lit(json!({ "boolean": null }), Some(bound_dtype(range)));
    match bounds {
        Bounds::Columns => tight_bounds(range, false),
        Bounds::Literals => tight_bounds(range, true),
        Bounds::NullStart => (null, tight_bounds(range, true).1),
        Bounds::NullEnd => (tight_bounds(range, true).0, null),
    }
}

/// The bounds of the grid of the intervals: literals a few microseconds apart and columns.
fn tight_bounds(range: Ranges, literal: bool) -> (Value, Value) {
    if !literal {
        let held = column_of(range.bounds());
        return (held.clone(), held);
    }
    let made = |entry: &str, parts: &[(&str, i64)]| {
        let arguments: Map<String, Value> = parts
            .iter()
            .map(|(name, number)| ((*name).to_owned(), doc::integer_literal(*number)))
            .collect();
        expression_from(call(entry, Value::Object(arguments)), Vec::new())
    };
    let day = |day| [("year", 2024), ("month", 1), ("day", day)];
    match range {
        Ranges::Date => (made("polars.date", &day(1)), made("polars.date", &day(3))),
        Ranges::Datetime => {
            let mut last = day(1).to_vec();
            last.push(("microsecond", 3));
            (
                made("polars.datetime", &day(1)),
                made("polars.datetime", &last),
            )
        }
        _ => (
            made("polars.time", &[("microsecond", 0)]),
            made("polars.time", &[("microsecond", 3)]),
        ),
    }
}

#[test]
fn a_temporal_range_for_each_row_takes_the_intervals_polars_takes() {
    Grid::<(
        Option<Ranges>,
        Bounds,
        &'static str,
        &'static str,
        Option<Engine>,
    )>::new("row-ranges-intervals")
    .axis(
        ranges("range", &[Ranges::Date, Ranges::Datetime, Ranges::Time]),
        |point, range| point.0 = Some(*range),
    )
    .axis(
        Choices::of(
            "bounds",
            [
                ("columns", Bounds::Columns),
                ("literals", Bounds::Literals),
                ("a null start", Bounds::NullStart),
                ("a null end", Bounds::NullEnd),
            ],
        ),
        |point, bounds| point.1 = *bounds,
    )
    .axis(
        Choices::of(
            "interval",
            INTERVALS.map(|interval| (format!("{interval:?}"), interval)),
        ),
        |point, interval| point.2 = interval,
    )
    .axis(
        Choices::of(
            "closed",
            ["both", "left", "right", "none"].map(|closed| (closed, closed)),
        ),
        |point, closed| point.3 = closed,
    )
    .axis(axes::engines(), |point, engine| point.4 = Some(*engine))
    .judge(|(range, bounds, interval, closed, engine)| {
        let range = range.expect("a range");
        let (start, end) = interval_bounds(range, *bounds);
        judged(
            question(engine.expect("an engine")),
            selected(
                range.call(
                    Some(start),
                    Some(end),
                    &[
                        ("interval", json!({ "duration": interval })),
                        ("closed", doc::choice(closed)),
                    ],
                ),
                World::get().frame().clone(),
            ),
        )
    })
    .assert_agree(&known(), 1_000);
}

#[test]
fn a_datetime_range_takes_an_interval_finer_than_a_column_s_time_unit_as_polars_does() {
    Grid::<(
        Option<Ranges>,
        &'static str,
        &'static str,
        &'static str,
        Option<Engine>,
    )>::new("row-ranges-ticks")
    .axis(ranges("range", &[Ranges::Datetime]), |point, range| {
        point.0 = Some(*range)
    })
    .axis(
        Choices::of(
            "bounds",
            ["ms", "us", "ns", "a null start", "a null end"].map(|bounds| (bounds, bounds)),
        ),
        |point, bounds| point.1 = bounds,
    )
    .axis(
        Choices::of("time_unit", [("no time unit", ""), ("ms", "ms")]),
        |point, unit| point.2 = unit,
    )
    .axis(
        Choices::of(
            "interval",
            ["1ms", "1us"].map(|interval| (interval, interval)),
        ),
        |point, interval| point.3 = interval,
    )
    .axis(axes::engines(), |point, engine| point.4 = Some(*engine))
    .judge(|(range, bounds, unit, interval, engine)| {
        let range = range.expect("a range");
        let null = lit(
            json!({ "boolean": null }),
            Some(bound_dtype(Ranges::Datetime)),
        );
        let (first, last) = match *bounds {
            "a null start" => (null, column("us")),
            "a null end" => (column("us"), null),
            name => (column(name), column(name)),
        };
        let mut given = vec![("interval", json!({ "duration": interval }))];
        if !unit.is_empty() {
            given.push(("time_unit", doc::choice(unit)));
        }
        judged(
            question(engine.expect("an engine")),
            selected(range.call(Some(first), Some(last), &given), pair_table()),
        )
    })
    .assert_agree(&known(), 50);
}

/// The literal `polars.lit` of `value`, with `dtype` where it has one.
fn lit(value: Value, dtype: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(dtype) = dtype {
        arguments["dtype"] = doc::dtype(dtype);
    }
    expression_from(call("polars.lit", arguments), Vec::new())
}

/// The columns of the world of the integers that the arguments of `int_ranges` read.
fn integers() -> Value {
    column("m")
}

#[test]
fn int_ranges_takes_each_step_and_dtype_as_polars_does() {
    let steps: Vec<(&str, Option<Value>)> = vec![
        ("no step", None),
        ("1", Some(doc::integer_literal(1))),
        ("2", Some(doc::integer_literal(2))),
        ("-1", Some(doc::integer_literal(-1))),
        ("0", Some(doc::integer_literal(0))),
        (
            "0 as Int8",
            Some(lit(json!({ "integer": 0 }), Some("Int8"))),
        ),
        ("0.5", Some(doc::float_literal(0.5))),
        ("1.5", Some(doc::float_literal(1.5))),
        (
            "a null",
            Some(lit(json!({ "boolean": null }), Some("Int64"))),
        ),
        ("a Boolean", Some(lit(json!({ "boolean": true }), None))),
        ("a string", Some(doc::string_literal("1"))),
        ("a column", Some(column("n"))),
        (
            "a scalar",
            Some(then(column("n"), [call("Expr.first", json!({}))])),
        ),
    ];
    let bounds: Vec<(&str, Option<Value>, Option<Value>)> = vec![
        (
            "0 to 3",
            Some(doc::integer_literal(0)),
            Some(doc::integer_literal(3)),
        ),
        (
            "3 to 0",
            Some(doc::integer_literal(3)),
            Some(doc::integer_literal(0)),
        ),
        (
            "125 to 130",
            Some(doc::integer_literal(125)),
            Some(doc::integer_literal(130)),
        ),
        (
            "a null to 3",
            Some(lit(json!({ "boolean": null }), Some("Int64"))),
            Some(doc::integer_literal(3)),
        ),
        ("an end alone", None, Some(doc::integer_literal(3))),
        ("a start alone", Some(doc::integer_literal(3)), None),
        ("columns", Some(integers()), Some(column("n"))),
    ];
    let words = literals::dtype_words_of_run();
    Grid::<Point>::new("row-ranges-int")
        .axis(Choices::of("step", steps), |point, step| {
            point.range = Some(Ranges::Int);
            point.give("step", step.clone());
        })
        .axis(
            Choices::of(
                "bounds",
                bounds
                    .into_iter()
                    .map(|(label, start, end)| (label, (start, end))),
            ),
            |point, (start, end)| {
                point.start.clone_from(start);
                point.end.clone_from(end);
            },
        )
        .axis(words, |point, word| {
            point.give("dtype", word.as_ref().map(|word| doc::dtype(word)));
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            judged(
                question(point.engine()).with_names(),
                selected(point.call(), World::get().frame().clone()),
            )
        })
        .assert_agree(&known(), 1_000);
}

/// The forms of the `num_samples` of the grid of the samples.
fn sample_forms() -> Vec<(&'static str, Value)> {
    vec![
        ("0", doc::integer_literal(0)),
        ("1", doc::integer_literal(1)),
        ("3", doc::integer_literal(3)),
        ("-1", doc::integer_literal(-1)),
        ("2 as Int8", lit(json!({ "integer": 2 }), Some("Int8"))),
        ("2 as Int16", lit(json!({ "integer": 2 }), Some("Int16"))),
        ("2 as Int32", lit(json!({ "integer": 2 }), Some("Int32"))),
        ("2 as Int64", lit(json!({ "integer": 2 }), Some("Int64"))),
        ("2 as Int128", lit(json!({ "integer": 2 }), Some("Int128"))),
        ("2 as UInt8", lit(json!({ "integer": 2 }), Some("UInt8"))),
        ("2 as UInt16", lit(json!({ "integer": 2 }), Some("UInt16"))),
        ("2 as UInt32", lit(json!({ "integer": 2 }), Some("UInt32"))),
        ("2 as UInt64", lit(json!({ "integer": 2 }), Some("UInt64"))),
        (
            "2 as UInt128",
            lit(json!({ "integer": 2 }), Some("UInt128")),
        ),
        (
            "2 cast",
            then(
                doc::integer_literal(2),
                [call("Expr.cast", json!({ "dtype": doc::dtype("Int32") }))],
            ),
        ),
        ("2.5", doc::float_literal(2.5)),
        ("-0.5", doc::float_literal(-0.5)),
        ("a string of 2", doc::string_literal("2")),
        ("a string of no number", doc::string_literal("x")),
        ("a Boolean", lit(json!({ "boolean": true }), None)),
        (
            "a null with a dtype",
            lit(json!({ "boolean": null }), Some("Int64")),
        ),
        ("a null", lit(json!({ "boolean": null }), None)),
        ("a Date literal", lit(json!({ "integer": 3 }), Some("Date"))),
        ("a column", column("n")),
        (
            "a scalar",
            then(column("n"), [call("Expr.first", json!({}))]),
        ),
        (
            "the first row",
            then(
                column("n"),
                [call("Expr.head", json!({ "n": doc::integer_literal(1) }))],
            ),
        ),
    ]
}

/// The bounds of the grid of the samples.
fn sample_bounds() -> Vec<(&'static str, (Value, Value))> {
    vec![
        (
            "integers",
            (doc::integer_literal(0), doc::integer_literal(1)),
        ),
        ("floats", (doc::float_literal(0.0), doc::float_literal(1.0))),
        (
            "dates",
            (
                column_of(Representative::Date),
                column_of(Representative::Date),
            ),
        ),
        ("columns", (integers(), column("n"))),
    ]
}

#[test]
fn linear_spaces_takes_each_number_of_samples_as_polars_does() {
    Grid::<Point>::new("row-ranges-samples")
        .axis(
            Choices::of("num_samples", sample_forms()),
            |point, samples| {
                point.range = Some(Ranges::Linear);
                point.give("num_samples", Some(samples.clone()));
            },
        )
        .axis(
            Choices::of("bounds", sample_bounds()),
            |point, (start, end)| {
                point.start = Some(start.clone());
                point.end = Some(end.clone());
            },
        )
        .axis(
            Choices::of(
                "closed",
                ["both", "left", "right", "none"].map(|closed| (closed, closed)),
            ),
            |point, closed| point.give("closed", Some(doc::choice(closed))),
        )
        .axis(
            Choices::of("as_array", [("a list", false), ("an array", true)]),
            |point, as_array| point.give("as_array", Some(doc::boolean(*as_array))),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            judged(
                question(point.engine()).with_names(),
                selected(point.call(), World::get().frame().clone()),
            )
        })
        .assert_agree(&known(), 1_000);
}

#[test]
fn linear_spaces_takes_the_number_of_samples_of_each_dtype_as_polars_does() {
    Grid::<Point>::new("row-ranges-sample-columns")
        .axis(world_column("num_samples"), |point, held| {
            point.range = Some(Ranges::Linear);
            point.start = Some(doc::integer_literal(0));
            point.end = Some(doc::integer_literal(1));
            point.give("num_samples", Some(column(&held.name)));
        })
        .axis(
            Choices::of("as_array", [("a list", false), ("an array", true)]),
            |point, as_array| point.give("as_array", Some(doc::boolean(*as_array))),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            judged(
                question(point.engine()),
                selected(point.call(), World::get().frame().clone()),
            )
        })
        .assert_agree(&known(), 100);
}

/// The bounds of each function in each context: the columns of its class, and literals.
fn context_bounds(range: Ranges, literal: bool) -> (Value, Value) {
    if literal {
        return match range {
            Ranges::Int => (doc::integer_literal(0), doc::integer_literal(3)),
            Ranges::Linear => (doc::float_literal(0.0), doc::float_literal(1.0)),
            _ => tight_bounds(range, true),
        };
    }
    (column_of(range.bounds()), column_of(range.bounds()))
}

#[test]
fn a_range_for_each_row_stands_in_each_context_as_polars_takes_it() {
    Grid::<(Point, bool, bool)>::new("row-ranges-contexts")
        .axis(contexts::contexts("context"), |point, context| {
            point.0.context = Some(*context);
        })
        .axis(ranges("range", &Ranges::ALL), |point, range| {
            point.0.range = Some(*range);
        })
        .axis(
            Choices::of("bounds", [("columns", false), ("literals", true)]),
            |point, literal| point.1 = *literal,
        )
        .axis(
            Choices::of(
                "ending",
                [("alone", false), ("the `list.len` of each row", true)],
            ),
            |point, length| point.2 = *length,
        )
        .axis(axes::engines(), |point, engine| {
            point.0.engine = Some(*engine);
        })
        .judge(|(point, literal, length)| {
            let range = point.range();
            let (start, end) = context_bounds(range, *literal);
            let mut expression = range.call(Some(start), Some(end), &[]);
            if *length {
                expression = then(expression, [call("Expr.list.len", json!({}))]);
            }
            judged(
                question(point.engine()).with_names(),
                contexts::at(
                    point.context.expect("a context"),
                    expression,
                    World::get().frame().clone(),
                ),
            )
        })
        .assert_agree(&known(), 1_000);
}

/// The dtypes of the world that the tables have no class of.
const NO_CLASS: [&str; 3] = ["Binary", "Categorical", "Enum"];

/// The cells of the grids of the ranges for each row that are known to differ.
fn known() -> Vec<Known<Kind>> {
    let mut known: Vec<Known<Kind>> = ["start", "end", "num_samples"]
        .into_iter()
        .map(|axis| {
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is(axis, "the first row"),
                "the first row is a scalar on every table that has a row, which Polars broadcasts \
                 to the rows of the other values, and the walk reads it as a count the data \
                 decide, which is neither a scalar nor the table's rows: stricter by design (#232)",
            )
            .saying("rule values-meet-in-count")
            .shared()
        })
        .collect();
    known.extend(["start", "end", "num_samples"].into_iter().map(|axis| {
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(axis, NO_CLASS),
            "Polars refuses Binary, Categorical and Enum, which the tables have no class for, so \
             the walk does not tell what a range for each row takes of one (#237)",
        )
        .saying_one_of(&[
            "cannot cast categorical types",
            "casting from BinaryView",
            "must be Date or Datetime",
            "failed to determine supertype",
            "incompatible dtypes",
            "must be numeric for `int_ranges`",
        ])
        .shared()
    }));
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("bounds", "a null to 3")
                .one_of("step", ["0", "0 as Int8", "0.5"]),
            "Polars refuses a zero step, which a float below 1 is cast to, only in a row with both \
             bounds, and every row's `start` here is null; the walk refuses the step whatever the \
             rows hold, as it does for `int_range`: stricter by design",
        )
        .saying("rule range-is-valid")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("num_samples", "2 cast")
                .is("as_array", "an array"),
            "Polars reads a cast of an integer literal as the constant width of the `Array`, and \
             the walk takes an integer literal alone there: stricter by design",
        )
        .saying("rule array-width-is-a-literal")
        .shared(),
    ]);
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("bounds", "ms")
                .is("time_unit", "no time unit")
                .is("interval", "1us"),
            "an interval finer than the time unit of column bounds rounds down to zero, which \
             Polars refuses at execution; the walk refuses it only where `time_unit` is given, as \
             it does for `datetime_range` (#129)",
        )
        .saying("is too small for time unit")
        .shared(),
    );
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("bounds", ["a null start", "a null end"])
                .one_of(
                    "interval",
                    [r#""""#, r#""0d""#, r#""-1d""#, r#""0ns""#, r#""-1h""#],
                ),
            "Polars gives a null row where a bound is null, whatever a zero or negative interval; \
             the walk refuses such an interval whatever the bounds, as it does for a single range: \
             stricter by design",
        )
        .saying("`interval` must be positive")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("bounds", ["a null start", "a null end"])
                .is("time_unit", "ms")
                .is("interval", "1us"),
            "Polars gives a null row where a bound is null, whatever the interval; the walk \
             refuses an interval finer than the `time_unit` given whatever the bounds: stricter by \
             design",
        )
        .saying("is too small for time unit")
        .shared(),
    ]);
    known.extend(["a string of 2", "String"].into_iter().map(|samples| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("num_samples", samples),
            "Polars parses the digits of a `String` as the number of samples; the tables measured \
             `num_samples` with strings that are no numbers, so the walk refuses every `String`, \
             as it does the `n` of `repeat` (#129)",
        )
        .saying("conversion from `str` to `u64` failed")
        .shared()
    }));
    known.extend(["start", "end"].into_iter().map(|bound| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("range", "polars.linear_spaces")
                .is(bound, "Float16"),
            "the tables measure each bound beside one of its own dtype, where the schema of two \
             `Float16` bounds says `Float16` and the rows give `Float64` (a Polars bug candidate, \
             #292), so the walk refuses a `Float16` bound beside another numeric dtype, of which \
             Polars gives `Float64`, too",
        )
        .saying("the schema says")
        .shared()
    }));
    known
}
