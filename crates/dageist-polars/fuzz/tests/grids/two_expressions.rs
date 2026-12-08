//! Five functions of two expressions held to Polars over grids, both ways.
//!
//! The functions are `polars.corr` and `polars.cov`, which give the correlation and the covariance
//! of two expressions as one value, `polars.rolling_corr` and `polars.rolling_cov`, which give them
//! over a window that slides along the rows, a value for each row, and `polars.arctan2`, which gives
//! the angle of each pair of values.
//!
//! Python parses each argument as an expression, and a string as a column, so a document holds the
//! two as expressions. `corr` takes `method`, `pearson` or `spearman`, and `propagate_nans`, which
//! Python passes on under `spearman` only; `cov` and `rolling_cov` take `ddof`, which Python passes
//! on as an unsigned 8-bit number; the rolling functions take `window_size`, a count they need, and
//! `min_samples`, as the rolling methods of a column do. `rolling_corr` has no `ddof` in Python's
//! signature.
//!
//! What the grids cross:
//!
//! - every class beside every class, each a column, so that each class the tables hold meets each
//!   class as the first and as the second expression;
//! - the forms of the second expression beside a first of a few classes in every form: a column of
//!   every class in every form, a number typed in at the edges of the whole numbers and of the numbers
//!   with a fraction given each dtype or none, and a null given each dtype or none;
//! - every unit, zone and precision a moment, a length of time and a decimal have, each beside each;
//! - the counts the two expressions have: a column, one value, the first row, a call that gives two
//!   values and one that gives one, a literal, a typed null and a number typed in, each beside each,
//!   since Polars takes two operands that are as many as one another or one of them one value;
//! - every setting: the method of `corr` and `propagate_nans` in every combination, `ddof` at the edges
//!   of the unsigned 8-bit numbers and past them, the window and the least number of samples at the
//!   numbers that sit either side of one another, and `min_samples` at every edge of the whole
//!   numbers, each beside a first expression of every class and a second of the classes that decide
//!   what a call gives;
//! - the name each call gives, by a select that holds a field read under a name beside it;
//! - every place an expression stands: those of the tables, a window that does not join and one that
//!   does, and a pivot's aggregate.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of none, as the tables
//! count a combination. A cell is agreed on where the walk and Polars both allow it with the dtype
//! Polars gives, the full name of it where both allow the call in a select, or both refuse it, and
//! the dtype of the schema is compared even where the rows then fail.
//!
//! What the axes leave out, and why:
//!
//! - `eager` of `corr` and `cov` is in Python's signature and is not offered: it takes Series, which
//!   a step does not hold;
//! - a window of more than 70,000 values: Polars reserves a buffer of the width of the window for
//!   some of the kernels, so a width of millions asks it for memory, which the worker's settings
//!   bound and no grid asks;
//! - the settings are crossed in a select only, with the receivers that the code of each reads: a
//!   place does not read a setting differently, and the grid of every place crosses each function with
//!   the settings it is given where a cell varies nothing;
//! - the edges of `min_samples` past the few that sit either side of the window are crossed beside a
//!   first and a second expression of floats only: a count reads no dtype, which the grid of the
//!   pairs holds.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::doc::{self, call, chain, column, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataType, df};
use serde_json::{Map, Value, json};

use super::rolling::{Form, NO_CLASS, Stand, given, known_unbuildable, select};
use super::value_methods::{Operand, operand_forms, operands};

/// The window the rolling functions are given where a cell varies nothing: two values.
const WINDOW: i64 = 2;
/// The most values a window is given: Polars reserves a buffer of this many for some kernels, so a
/// width of millions asks it for memory.
const MOST_WINDOW: i64 = 70_000;
/// The numbers that sit either side of one another, for the window and the least number of samples.
const PAIRS: [i64; 5] = [0, 1, 2, 3, 5];

/// A function of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Corr,
    Cov,
    RollingCorr,
    RollingCov,
    Arctan2,
}

impl Which {
    const ALL: [Self; 5] = [
        Self::Corr,
        Self::Cov,
        Self::RollingCorr,
        Self::RollingCov,
        Self::Arctan2,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Corr => "polars.corr",
            Self::Cov => "polars.cov",
            Self::RollingCorr => "polars.rolling_corr",
            Self::RollingCov => "polars.rolling_cov",
            Self::Arctan2 => "polars.arctan2",
        }
    }

    /// What Python calls the two expressions.
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Arctan2 => ("y", "x"),
            _ => ("a", "b"),
        }
    }

    /// Whether the function follows a window of the rows.
    const fn rolls(self) -> bool {
        matches!(self, Self::RollingCorr | Self::RollingCov)
    }
}

/// Every function as an axis named `name`.
fn every_function(name: &'static str) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = axis.with(which.id(), which);
    }
    axis
}

/// What a call is given besides its two expressions.
#[derive(Debug, Clone, Default)]
struct Settings {
    method: Option<&'static str>,
    propagate_nans: Option<bool>,
    ddof: Option<i64>,
    window_size: Option<i64>,
    min_samples: Option<i64>,
}

/// What a cell asks: one call of a function, at a place.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    settings: Settings,
    /// The two expressions the function is given.
    given: Vec<Operand>,
    /// What follows each of the two expressions, which a cell of the grid of the counts gives.
    after: [Vec<Value>; 2],
    stand: Stand,
    /// The time zone the first expression is converted to, where it is.
    first_zone: Option<&'static str>,
    /// The time zone the second expression is converted to, where it is.
    second_zone: Option<&'static str>,
}

/// The expression an operand is, as an argument of the call at `stand`.
fn operand_expression(operand: &Operand, stand: Stand) -> Result<Value, String> {
    match operand {
        Operand::Column(column, form) => {
            let (start, links) = given(column, *form, stand, "as an expression")?;
            Ok(chain(start, links))
        }
        Operand::Literal(written, word) => Ok(written.expression(word.as_deref())),
    }
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let mut held = Vec::new();
    for (at, operand) in spec.given.iter().enumerate() {
        let mut expression = operand_expression(operand, spec.stand)?;
        if !spec.after[at].is_empty() {
            expression = then(expression, spec.after[at].clone());
        }
        held.push(expression);
    }
    for (zone, at) in [(spec.first_zone, 0), (spec.second_zone, 1)] {
        if let (Some(zone), Some(held)) = (zone, held.get_mut(at)) {
            *held = then(
                held.clone(),
                [call(
                    "Expr.dt.convert_time_zone",
                    json!({ "time_zone": { "time_zone": zone } }),
                )],
            );
        }
    }
    let (first, second) = spec.which.names();
    let mut held = held.into_iter();
    let mut arguments = Map::new();
    arguments.insert(first.to_owned(), held.next().ok_or("no first expression")?);
    arguments.insert(
        second.to_owned(),
        held.next().ok_or("no second expression")?,
    );
    let settings = &spec.settings;
    if let Some(method) = settings.method {
        arguments.insert("method".to_owned(), doc::choice(method));
    }
    if let Some(set) = settings.propagate_nans {
        arguments.insert("propagate_nans".to_owned(), doc::flag(set));
    }
    if let Some(ddof) = settings.ddof {
        arguments.insert("ddof".to_owned(), doc::integer(ddof));
    }
    if spec.which.rolls() {
        arguments.insert(
            "window_size".to_owned(),
            doc::integer(settings.window_size.unwrap_or(WINDOW)),
        );
    }
    if let Some(samples) = settings.min_samples {
        arguments.insert("min_samples".to_owned(), doc::integer(samples));
    }
    Ok(chain(
        call(spec.which.id(), Value::Object(arguments)),
        Vec::new(),
    ))
}

/// The case of the cell: the expression at its place, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels: Vec<&str> = Vec::new();
    for operand in &spec.given {
        if let Operand::Column(column, _) = operand {
            labels.push(column.label.as_str());
        }
    }
    let values = labels
        .first()
        .map_or("n", |label| World::get().column(label).name.as_str());
    let working = World::get().of(&labels);
    match spec.stand {
        Stand::Context(context) => places::at(context, held, working),
        Stand::Window | Stand::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.stand == Stand::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                working,
                Connections::new(),
            )
        }
        Stand::PivotAggregate => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": [values] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

pub(super) fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Rows)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    which: Option<Which>,
    settings: Settings,
    given: Vec<Operand>,
    after: [Vec<Value>; 2],
    stand: Option<Stand>,
    first_zone: Option<&'static str>,
    second_zone: Option<&'static str>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no function")?,
            settings: self.settings.clone(),
            given: self.given.clone(),
            after: self.after.clone(),
            stand: self.stand.unwrap_or_else(select),
            first_zone: self.first_zone,
            second_zone: self.second_zone,
        })
    }

    /// The expression at `at` is `operand`, in place of what it was, and the one before it is
    /// the column of whole numbers of 64 bits where there is none.
    fn give(&mut self, at: usize, operand: Operand) {
        while self.given.len() <= at {
            self.given.push(base_operand());
        }
        self.given[at] = operand;
    }
}

/// What an expression is where a cell varies nothing: a column of numbers with a fraction.
pub(super) fn base_operand() -> Operand {
    Operand::Column(World::get().column("Float64").clone(), Form::Column)
}

/// The places that run in Polars' in-memory engine, or evaluate nothing of a call of one value.
const IN_MEMORY_PLACES: [&str; 12] = [
    "aggregate",
    "aggregate > condition.value",
    "aggregate > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
    "having",
    "pivot aggregate",
    "select > over.order_by",
    "sort",
    "sort > over.order_by",
    "window",
    "window that joins",
];

/// The functions that take a whole number the catalogue holds to a range.
const SETTING_FUNCTIONS: [&str; 3] = ["polars.cov", "polars.rolling_corr", "polars.rolling_cov"];

/// The words of a cell that is not asked of Polars in a grid of this process: `arctan2` of a
/// struct overflows the stack of Polars, which ends the process the grid is asked in.
const ARCTAN2_OF_A_STRUCT: &str = "arctan2 of a struct ends the process Polars is asked in";

/// Whether the cell asks `arctan2` of a struct, which no grid asks in its own process.
fn is_arctan2_of_a_struct(spec: &Spec) -> bool {
    spec.which == Which::Arctan2
        && spec.given.iter().any(|operand| {
            matches!(operand, Operand::Column(column, _) if matches!(column.dtype, DataType::Struct(_)))
        })
}

/// The `Known` line of the cells that are not asked: they are asked in a child process, in
/// the grid of `arctan2` of a struct.
pub(super) fn known_arctan2_of_a_struct() -> Known<Kind> {
    Known::new(
        Kind::Unbuildable,
        Pattern::new(),
        "Polars overflows its stack on `arctan2` of a struct as the `y` and panics on one as the `x`, \
         whatever the rows are, which ends the process a grid is asked in, so the cell is not asked \
         here: the walk refuses it by the rule angle-is-not-of-a-struct, and the grid of `arctan2` of \
         a struct asks Polars of each in a child process of its own",
    )
    .saying(ARCTAN2_OF_A_STRUCT)
    .shared()
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let spec = point.spec();
    if let Ok(spec) = &spec
        && is_arctan2_of_a_struct(spec)
    {
        return Judged::new(Outcome::Unbuildable(ARCTAN2_OF_A_STRUCT.to_owned()));
    }
    let held = spec.as_ref().is_ok_and(|spec| spec.stand == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .map(dageist_polars_fuzz::judge::exact_start_dtype_difference);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// Why the grids that cross an argument stand in a select only.
pub(super) const SELECT_ONLY_ARGUMENTS: &str = "every argument is crossed in a select only: a place does not \
     read an argument differently, except that Polars may not evaluate a call at a place, and the \
     refusals of the classes, the forms and the counts are Polars', whatever the place; the grid of \
     every place crosses each function with the arguments it is given where a cell varies nothing";

pub(super) fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The columns that stand as the first expression where a grid crosses what follows it: a whole
/// number, a float, text, a flag, a date and a moment, so that the classes the functions give a
/// number for, refuse or cast are each met. The grid of the pairs crosses every class.
pub(super) fn own_receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for label in [
        "Int64",
        "Float64",
        "String",
        "Boolean",
        "Date",
        "Datetime(us)",
    ] {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid crosses what follows the first expression with a whole number, a float, text, a \
         flag, a date and a moment: the grid of the pairs crosses every class",
    )
}

/// The grid of two expressions: every class beside every class, each a column.
fn pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-pairs")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(receivers(), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
        })
        .axis(World::get().columns_of_run("operand"), |point, second| {
            point.give(1, Operand::Column(second.clone(), Form::Column));
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the forms of the second expression, beside a first of a few classes in every form.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-forms")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(own_receivers(), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Operand::Column(_, held)) = point.given.first_mut() {
                *held = *form;
            }
        })
        .axis(operands("operand"), |point, second| {
            point.give(1, second.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of two moments in a time zone each: the zones a call meets two expressions of.
fn zones_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-zones")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(
            Choices::new("zones")
                .with("one zone", (None, None))
                .with("two zones", (None, Some("Europe/Berlin")))
                .with(
                    "one other zone",
                    (Some("Europe/Berlin"), Some("Europe/Berlin")),
                )
                .with(
                    "two other zones",
                    (Some("Asia/Tokyo"), Some("Europe/Berlin")),
                ),
            |point, (first, second)| {
                let moment = World::get().column("Datetime(us, UTC)").clone();
                point.give(0, Operand::Column(moment.clone(), Form::Column));
                point.give(1, Operand::Column(moment, Form::Column));
                point.first_zone = *first;
                point.second_zone = *second;
            },
        )
        .judge(|point| judged(point, &question))
}

/// The moments, the lengths of time, the dates and the decimals the functions give a dtype of that
/// differs with the unit, the zone or the precision of what they are given: each unit of a moment
/// with and without a zone, each unit of a length of time, a date, a decimal of two precisions, and
/// a whole number and a float, beside which a moment or a decimal is met.
pub(super) const OF_EVERY_UNIT: [&str; 14] = [
    "Datetime(ms)",
    "Datetime(us)",
    "Datetime(ns)",
    "Datetime(ms, UTC)",
    "Datetime(us, UTC)",
    "Datetime(ns, UTC)",
    "Duration(ms)",
    "Duration(us)",
    "Duration(ns)",
    "Date",
    "Decimal(10, 2)",
    "Decimal(38, 10)",
    "Int64",
    "Float64",
];

/// The columns of every unit, zone and precision, each as the first expression.
pub(super) fn of_every_unit(name: &'static str) -> Choices<Column> {
    let mut axis = Choices::new(name);
    for label in OF_EVERY_UNIT {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid crosses the units, the zones and the precisions a dtype of a call differs with: \
         the grid of the pairs crosses every class beside every class, one of each unit",
    )
}

/// The second expression of the grid of the units: a column of every unit, zone and precision, and
/// the values typed in with a dtype: a whole number, a number with a fraction and a null.
pub(super) fn second_of_every_unit() -> Choices<Operand> {
    let mut axis = Choices::new("operand");
    for label in OF_EVERY_UNIT {
        axis = axis.with(
            label,
            Operand::Column(World::get().column(label).clone(), Form::Column),
        );
    }
    for (label, written, word) in [
        ("2 as Int64", literals::Written::Integer(2), "Int64"),
        ("1.5 as Float64", literals::Written::Float(1.5), "Float64"),
        ("null as Int64", literals::Written::Null, "Int64"),
    ] {
        axis = axis.with(label, Operand::Literal(written, Some(word.to_owned())));
    }
    axis.leave_out(
        "a value typed in without a dtype",
        "the walk gives such a number no class to meet a unit, a zone or a precision with, so it \
         cannot tell what the call gives (#227): the grid of the forms of the second expression \
         crosses it beside a column",
    )
}

/// The grid of two expressions of every unit, zone and precision, the second also a value typed in.
fn units_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-units")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(of_every_unit("receiver"), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
        })
        .axis(second_of_every_unit(), |point, second| {
            point.give(1, second.clone());
        })
        .judge(|point| judged(point, &question))
}

/// How many values an expression is: a column of three rows, one value of it, its first row, a
/// call that gives two values, a call that gives one value of the column, a literal, a null of the
/// dtype and a number typed in without a dtype.
pub(super) fn counts(name: &'static str) -> Choices<(Operand, Vec<Value>)> {
    let float = || World::get().column("Float64").clone();
    let column = |form: Form| Operand::Column(float(), form);
    Choices::new(name)
        .with("a column", (column(Form::Column), Vec::new()))
        .with("one value", (column(Form::OneValue), Vec::new()))
        .with("the first row", (column(Form::FirstRow), Vec::new()))
        .with(
            "two values",
            (
                column(Form::Column),
                vec![call("Expr.head", json!({ "n": doc::whole(2) }))],
            ),
        )
        .with(
            "a sum",
            (column(Form::Column), vec![call("Expr.sum", json!({}))]),
        )
        .with("a literal", (column(Form::Literal), Vec::new()))
        .with("a typed null", (column(Form::TypedNull), Vec::new()))
        .with("an open number", (column(Form::OpenNumber), Vec::new()))
}

/// The grid of the counts: each of the two expressions is as many values as the rows, one value, or
/// two, beside the other.
fn counts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-counts")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(counts("first"), |point, (operand, links)| {
            point.give(0, operand.clone());
            point.after[0] = links.clone();
        })
        .axis(counts("second"), |point, (operand, links)| {
            point.give(1, operand.clone());
            point.after[1] = links.clone();
        })
        .judge(|point| judged(point, &question))
}

/// The calls of every function with each setting it takes, as an axis named `name`: the method of
/// `corr` and `propagate_nans` in every combination, `ddof` at the edges of the unsigned numbers of
/// 8 bits and past them, and the window and the least number of samples in pairs, besides each one
/// at a time.
fn calls(name: &'static str) -> Choices<(Which, Settings)> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = axis.with(
            format!("{} with its defaults", which.id()),
            (which, Settings::default()),
        );
    }
    for method in [None, Some("pearson"), Some("spearman")] {
        for propagate_nans in [None, Some(true), Some(false)] {
            if method.is_none() && propagate_nans.is_none() {
                continue;
            }
            let label = format!(
                "polars.corr method {}, propagate_nans {}",
                method.unwrap_or("not set"),
                propagate_nans.map_or("not set".to_owned(), |set| set.to_string()),
            );
            axis = axis.with(
                label,
                (
                    Which::Corr,
                    Settings {
                        method,
                        propagate_nans,
                        ..Settings::default()
                    },
                ),
            );
        }
    }
    for which in [Which::Cov, Which::RollingCov] {
        for ddof in [-1, 0, 1, 2, 127, 128, 255, 256, 300] {
            axis = axis.with(
                format!("{} ddof {ddof}", which.id()),
                (
                    which,
                    Settings {
                        ddof: Some(ddof),
                        ..Settings::default()
                    },
                ),
            );
        }
    }
    for which in [Which::RollingCorr, Which::RollingCov] {
        for window in PAIRS {
            for samples in PAIRS {
                axis = axis.with(
                    format!("{} window_size {window}, min_samples {samples}", which.id()),
                    (
                        which,
                        Settings {
                            window_size: Some(window),
                            min_samples: Some(samples),
                            ..Settings::default()
                        },
                    ),
                );
            }
        }
        for window in [-1, 4, MOST_WINDOW] {
            axis = axis.with(
                format!("{} window_size {window}", which.id()),
                (
                    which,
                    Settings {
                        window_size: Some(window),
                        ..Settings::default()
                    },
                ),
            );
        }
        axis = axis.leave_out(
            format!("{} window_size past 70,000", which.id()),
            "a window of more than 70,000 values reserves a buffer of that many for some kernels, \
             which asks Polars for memory that the worker's settings bound",
        );
    }
    axis
}

/// The grid of the settings, each beside a first expression and a second of every column of the
/// world, not thinned by a quick run: a setting changes what a call takes of a pair (the `method` of
/// `corr` ranks the values, so it takes dtypes that `pearson` does not), so each is crossed with every
/// class beside every class.
fn settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-settings")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(calls("call"), |point, (which, settings)| {
            point.which = Some(*which);
            point.settings = settings.clone();
        })
        .axis(World::get().columns("receiver"), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
        })
        .axis(World::get().columns("operand"), |point, second| {
            point.give(1, Operand::Column(second.clone(), Form::Column));
        })
        .judge(|point| judged(point, &question))
}

/// The least number of samples at every edge of the whole numbers, for each rolling function, beside
/// a window of two values and two columns of floats.
fn samples_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut samples = Choices::new("min_samples");
    for (label, written) in literals::edge_integers().iter() {
        let literals::Written::Integer(number) = written else {
            panic!("an edge of the whole numbers is a whole number");
        };
        samples = samples.with(label.to_owned(), *number);
    }
    Grid::<Point>::new("two-expressions-samples")
        .axis(Stand::select_only(SELECT_ONLY_ARGUMENTS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(
            {
                let mut axis = Choices::new("function");
                for which in Which::ALL {
                    axis = if which.rolls() {
                        axis.with(which.id(), which)
                    } else {
                        axis.leave_out(which.id(), "it takes no least number of samples")
                    };
                }
                axis
            },
            |point, which| point.which = Some(*which),
        )
        .axis(
            Choices::of("expressions", [("two columns of floats", ())]),
            |point, ()| {
                point.give(0, base_operand());
                point.give(1, base_operand());
            },
        )
        .axis(samples, |point, number| {
            point.settings.min_samples = Some(*number);
        })
        .judge(|point| judged(point, &question))
}

/// One cell of the grid of the names: a call, the expressions it is given, and the item that stands
/// beside it in a select.
#[derive(Default)]
struct Named {
    which: Option<Which>,
    /// Whether the field is the first expression of the call, and a column the second, or the
    /// other way about.
    field_first: bool,
    /// Whether the field is read under the name of the column of floats.
    renamed: bool,
    /// Whether an item stands beside the call: the field `x`.
    beside: bool,
}

impl Named {
    /// The case: a select of the call and, where a cell has one, the field `x` beside it.
    ///
    /// The expressions are the field `x` of a struct and a column of floats, so that the call is
    /// named after the field where it is named after its first expression, and after the column
    /// where it is the other. Polars refuses two items that write one name.
    fn case(&self) -> Result<Case, String> {
        let which = self.which.ok_or("no function")?;
        let structs = World::get().column("Struct(x: Int64, y: String)");
        let floats = World::get().column("Float64");
        let field = |name: &str| {
            then(
                column(&structs.name),
                [call(
                    "Expr.struct.field",
                    json!({ "name": { "field": name } }),
                )],
            )
        };
        // The field `x` of the struct, read under the name of the column of floats.
        let renamed = |name: &str| {
            then(
                column(&structs.name),
                [
                    call(
                        "Expr.struct.rename_fields",
                        json!({ "names": many(vec![json!({ "string": name }), json!({ "string": "y" })]) }),
                    ),
                    call("Expr.struct.field", json!({ "name": { "field": name } })),
                ],
            )
        };
        let (first, second) = if self.field_first {
            (field("x"), column(&floats.name))
        } else {
            (column(&floats.name), field("x"))
        };
        let (first_name, second_name) = which.names();
        let mut arguments = Map::new();
        arguments.insert(first_name.to_owned(), first);
        arguments.insert(second_name.to_owned(), second);
        if which.rolls() {
            arguments.insert("window_size".to_owned(), doc::integer(WINDOW));
        }
        let held = chain(call(which.id(), Value::Object(arguments)), Vec::new());
        let mut selected = vec![held];
        if self.beside {
            selected.push(if self.renamed {
                renamed(&floats.name)
            } else {
                field("x")
            });
        }
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(selected) }),
            World::get().of(&[structs.label.as_str(), floats.label.as_str()]),
            Connections::new(),
        )
    }
}

/// The grid of the name each call gives, which Polars writes after the first of its expressions: a
/// select that holds the call and an item beside it, read under the name of the first expression or
/// of the other, and the field given first or second. Polars refuses two items of a select that are
/// named alike, and the walk says it of the items that name a field.
fn names_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Named>::new("two-expressions-names")
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(
            Choices::of(
                "order",
                [("the field first", true), ("the field second", false)],
            ),
            |point, field_first| point.field_first = *field_first,
        )
        .axis(
            Choices::of(
                "beside",
                [
                    ("no item", (false, false)),
                    ("the field x", (true, false)),
                    ("a field named as the floats are", (true, true)),
                ],
            ),
            |point, (beside, renamed)| {
                point.beside = *beside;
                point.renamed = *renamed;
            },
        )
        .judge(|point| question.judge(point.case()))
}

/// The grid of every place, for each function with its defaults, a first expression of a few
/// classes in every form and a second of floats.
fn places_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-places")
        .axis(Stand::axis("place"), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(own_receivers(), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
            point.give(1, base_operand());
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Operand::Column(_, held)) = point.given.first_mut() {
                *held = *form;
            }
        })
        .judge(|point| judged(point, &question))
}

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(known_arctan2_of_a_struct());
    known.extend(
        [
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("receiver", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one or whether it takes it, and does not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().contains_one_of("operand", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one beside another expression or whether it takes it, and does \
                 not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", ["polars.corr", "polars.cov"])
                    .one_of("place", IN_MEMORY_PLACES),
                "Polars' in-memory engine, which a pivot runs its aggregate in and a plan falls back \
                 to for a window, the aggregate of a group by and the condition of a having, takes \
                 what `corr` and `cov` are given of a flag, a date, a moment or text, as floats of 64 \
                 bits, where its streaming engine, which the tables measure and a step runs on, \
                 refuses the dtype; a sort by one value evaluates nothing in either: stricter by \
                 design, where Polars skips a part or runs another engine",
            )
            .saying("operation not supported for dtype"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", ["polars.corr", "polars.cov"])
                    .one_of("form", ["a literal", "a typed null"])
                    .contains_one_of(
                        "operand",
                        [" as ", "null as ", " a literal", " a typed null"],
                    ),
                "Polars evaluates a call of two literals, which no column of the table feeds, as one \
                 value of the plan, and does not run the kernel of its streaming engine that refuses \
                 a flag, a date, a moment or text, where the tables measure the call on columns: \
                 stricter by design, where Polars skips a part",
            )
            .saying("operation not supported for dtype"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", Which::ALL.map(Which::id))
                    .is("form", "the first row"),
                "the first row is one value on every table that has a row, which Polars meets with \
                 each of the rows of the others or takes as one value, and the walk reads it as a \
                 count the data decide, which is neither one value nor the table's rows: stricter by \
                 design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", Which::ALL.map(Which::id))
                    .one_of("first", ["the first row"]),
                "the first row is one value on every table that has a row, which Polars meets with \
                 each of the rows of the others or takes as one value, and the walk reads it as a \
                 count the data decide, which is neither one value nor the table's rows: stricter by \
                 design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", Which::ALL.map(Which::id))
                    .one_of("second", ["the first row"]),
                "the first row is one value on every table that has a row, which Polars meets with \
                 each of the rows of the others or takes as one value, and the walk reads it as a \
                 count the data decide, which is neither one value nor the table's rows: stricter by \
                 design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().is("first", "an open number"),
                "a number typed in without a dtype is a first expression whose dtype the walk leaves \
                 not known beside another, where Polars settles it beside the other expression (#227)",
            )
            .saying("is not known"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().is("second", "an open number"),
                "a number typed in without a dtype is a second expression whose dtype the walk leaves \
                 not known beside another, where Polars settles it beside the other expression (#227)",
            )
            .saying("is not known"),
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().one_of("function", SETTING_FUNCTIONS),
                "the catalogue holds a whole number typed in to the range the parameter of Python's \
                 binding takes, a divisor of the unsigned number of 8 bits, a window of the unsigned \
                 number of 32 bits and the least number of samples of the same, and refuses one outside \
                 it when it builds the step, as Python does; the walk reads no value typed in (#259)",
            )
            .saying("takes a whole number from"),
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().contains_one_of("call", SETTING_FUNCTIONS),
                "the catalogue holds a whole number typed in to the range the parameter of Python's \
                 binding takes, a divisor of the unsigned number of 8 bits, a window of the unsigned \
                 number of 32 bits and the least number of samples of the same, and refuses one outside \
                 it when it builds the step, as Python does; the walk reads no value typed in (#259)",
            )
            .saying("takes a whole number from"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "a typed null"),
                "Polars converts a typed null without casting any value, to a flag, to text or to \
                 the dtype of the expression beside it, where the tables measure the unsupported \
                 conversion of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of("operand", ["a typed null", "null as "]),
                "Polars converts a typed null without casting any value, to a flag, to text or to \
                 the dtype of the expression beside it, where the tables measure the unsupported \
                 conversion of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("place", "pivot aggregate"),
                "Polars lets an aggregate that gives a value for each row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("place", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for the \
                 other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
                 takes the condition as a Boolean, and the call is not why it is refused",
            )
            .saying("rule filter-predicate-is-boolean"),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().contains_one_of("operand", [" as Date", " as Datetime("]),
                "Polars panics where a date typed in is past the dates it holds, or a moment at the \
                 edge of the whole numbers of 64 bits is formatted, when it makes the value to meet \
                 what is beside it (#292)",
            )
            .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
        ]
        .map(Known::shared),
    );
    known.extend(super::value_methods::known_operands());
    known
}

#[test]
fn every_pair_of_classes_is_what_polars_says() {
    pairs_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_form_of_a_second_expression_is_what_polars_says() {
    forms_grid().assert_agree(&known(), 1_000);
}

#[test]
fn moments_of_two_zones_are_what_polars_says() {
    zones_grid().assert_agree(&known(), 10);
}

#[test]
fn every_unit_zone_and_precision_is_what_polars_says() {
    units_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_count_of_two_expressions_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 300);
}

#[test]
fn every_setting_is_what_polars_says() {
    settings_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_least_number_of_samples_is_what_polars_says() {
    samples_grid().assert_agree(&known(), 50);
}

#[test]
fn the_name_each_call_gives_is_what_polars_says() {
    names_grid().assert_agree(&known(), 30);
}

#[test]
fn a_function_of_two_expressions_is_what_polars_says_in_every_place() {
    places_grid().assert_agree(&known(), 1_000);
}
