//! The grids of this file hold to Polars five functions of two expressions. They check that the
//! walk and Polars both allow or both refuse the step of each cell.
//!
//! The functions are `polars.corr` and `polars.cov`, which give the correlation and the covariance
//! of two expressions as a scalar, `polars.rolling_corr` and `polars.rolling_cov`, which give them
//! over a window that slides along the rows, one value per row, and `polars.arctan2`, which
//! gives the angle of each pair of values.
//!
//! Python parses each argument as an expression, and a string as a column, so a document holds the
//! two as expressions. `corr` takes `method`, `pearson` or `spearman`, and `propagate_nans`, which
//! Python passes on under `spearman` only; `cov` and `rolling_cov` take `ddof`, which Python passes
//! on as a `UInt8`; the rolling functions take `window_size`, a count they need, and `min_samples`,
//! as the rolling methods of a column do. `rolling_corr` has no `ddof` in Python's
//! signature.
//!
//! What the grids cross:
//!
//! - every class beside every class, each a column, so that each class the tables hold is paired
//!   with each class, as the first and as the second expression;
//! - the forms of the second expression beside a first of a few classes in every form: a column of
//!   every class in every form, a numeric literal at the edges of the integers and of the floats
//!   given each dtype or none, and a null given each dtype or none;
//! - every time unit, time zone and precision a `Datetime`, a `Duration` and a `Decimal` have, each
//!   beside each;
//! - the counts the two expressions have: a column, a scalar, the first row, a call that gives two
//!   values and one that gives a scalar, a literal, a null literal with an explicit dtype and a
//!   numeric literal without one, each beside each, since Polars accepts two operands of the same
//!   length, or a scalar beside any operand;
//! - every setting: the method of `corr` and `propagate_nans` in every combination, `ddof` at the
//!   edges of `UInt8` and past them, the window and `min_samples` at the integers that sit either
//!   side of one another, and `min_samples` at every edge of the integers, each beside a first
//!   expression of every class and a second of the classes that decide what a call gives;
//! - the name each call gives, by a select that holds a field read under a name beside it;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of zero rows, as the
//! tables count a combination. A cell is agreed on where the walk and Polars both allow it with the
//! dtype Polars gives, the full name of it where both allow the call in a select, or both refuse
//! it, and the dtype of schema resolution is compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - `eager` of `corr` and `cov` is in Python's signature and is not offered: it takes Series,
//!   which a step does not hold;
//! - a window of more than 70,000 values: Polars reserves a buffer of the width of the window for
//!   some of the kernels, so a width of millions asks it for memory, which the worker's settings
//!   bound and no grid asks;
//! - the settings are crossed in a select only, with the receivers that the code of each reads: a
//!   context does not read a setting differently, and the grid of every context crosses each
//!   function with the settings it is given where a cell varies nothing;
//! - the edges of `min_samples` past the few that sit either side of the window are crossed beside
//!   a first and a second expression of floats only: a count reads no dtype, which the grid of the
//!   pairs holds.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataType, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, given, known_unbuildable, select};
use super::shared_lines::no_value_to_cast;
use super::value_methods::{Operand, operand_forms, operands};

/// The window the rolling functions are given where a cell varies nothing: two values.
const WINDOW: i64 = 2;
/// The most values a window is given: Polars reserves a buffer of this many for some kernels, so a
/// width of millions asks it for memory.
const MOST_WINDOW: i64 = 70_000;
/// The integers that sit either side of one another, for the window and `min_samples`.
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

/// What a cell asks: one call of a function, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    settings: Settings,
    /// The two expressions the function is given.
    given: Vec<Operand>,
    /// What follows each of the two expressions, which a cell of the grid of the counts gives.
    after: [Vec<Value>; 2],
    expression_context: ExpressionContext,
    /// The time zone the first expression is converted to, where it is.
    first_zone: Option<&'static str>,
    /// The time zone the second expression is converted to, where it is.
    second_zone: Option<&'static str>,
}

/// The expression an operand is, as an argument of the call at `expression_context`.
fn operand_expression(
    operand: &Operand,
    expression_context: ExpressionContext,
) -> Result<Value, String> {
    match operand {
        Operand::Column(column, form) => {
            let (root, methods) = given(column, *form, expression_context, "as an expression")?;
            Ok(expression_from(root, methods))
        }
        Operand::Literal(written, word) => Ok(written.expression(word.as_deref())),
    }
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let mut held = Vec::new();
    for (at, operand) in spec.given.iter().enumerate() {
        let mut expression = operand_expression(operand, spec.expression_context)?;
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
        arguments.insert("propagate_nans".to_owned(), doc::boolean(set));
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
    Ok(expression_from(
        call(spec.which.id(), Value::Object(arguments)),
        Vec::new(),
    ))
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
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
    match spec.expression_context {
        ExpressionContext::Context(context) => contexts::at(context, held, working),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                working,
                Connections::new(),
            )
        }
        ExpressionContext::PivotAggregate => Case::of_step(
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
        .at(Depth::Execution)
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
    expression_context: Option<ExpressionContext>,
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
            expression_context: self.expression_context.unwrap_or_else(select),
            first_zone: self.first_zone,
            second_zone: self.second_zone,
        })
    }

    /// The expression at `at` is `operand`, in place of what it was, and the one before it is the
    /// `Int64` column where there is none.
    fn give(&mut self, at: usize, operand: Operand) {
        while self.given.len() <= at {
            self.given.push(base_operand());
        }
        self.given[at] = operand;
    }
}

/// What an expression is where a cell varies nothing: a column of floats.
pub(super) fn base_operand() -> Operand {
    Operand::Column(World::get().column("Float64").clone(), Form::Column)
}

/// The contexts that execute in Polars' in-memory engine, or evaluate nothing of a call of one
/// value.
const IN_MEMORY_CONTEXTS: [&str; 12] = [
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

/// The functions that take an integer the catalogue holds to a range.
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
pub(super) fn known_arctan2_of_a_struct() -> Vec<Known<Kind>> {
    vec![
    Known::new(
        Kind::Unbuildable,
        Pattern::new().is("function", "polars.arctan2"),
        "Polars overflows its stack on `arctan2` of a struct as the `y` and panics on one as the `x`, \
         whatever the rows are, which ends the process a grid is asked in, so the cell is not asked \
         here: the walk refuses it by the rule angle-is-not-of-a-struct, and the grid of `arctan2` of \
         a struct asks Polars of each in a child process of its own",
    )
    .saying(ARCTAN2_OF_A_STRUCT)
    .shared(),
    Known::new(
        Kind::Unbuildable,
        Pattern::new().is("call", "polars.arctan2 with its defaults"),
        "Polars overflows its stack on `arctan2` of a struct as the `y` and panics on one as the \
         `x`, whatever the rows are, which ends the process a grid is asked in, so the cell is not \
         asked here: the walk refuses it by the rule angle-is-not-of-a-struct, and the grid of \
         `arctan2` of a struct asks Polars of each in a child process of its own",
    )
    .saying(ARCTAN2_OF_A_STRUCT)
    .shared(),
    ]
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let spec = point.spec();
    if let Ok(spec) = &spec
        && is_arctan2_of_a_struct(spec)
    {
        return Judged::new(Outcome::Unbuildable(ARCTAN2_OF_A_STRUCT.to_owned()));
    }
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .map(dageist_polars_fuzz::judge::exact_root_dtype_difference);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// Why the grids that cross an argument stand in a select only.
pub(super) const SELECT_ONLY_ARGUMENTS: &str = "every argument is crossed in a select only: a context does \
     not read an argument differently, except that Polars may not evaluate a call in a context, and \
     the refusals of the classes, the forms and the counts are Polars', in every context; the grid \
     of every context crosses each function with the arguments it is given where a cell varies \
     nothing";

/// Where the grid of the pairs crosses what a grid leaves out of a class axis: every column of the
/// world beside every column in a full run, and one column of each dtype group beside one of each
/// in a quick run, as `World::columns_of_run` keeps them.
pub(super) const THE_PAIRS_CROSS_EVERY_COLUMN: &str = "the grid of the pairs crosses every column \
     of the world beside every column in a full run, and one column of each dtype group beside \
     one of each in a quick run";

pub(super) fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The columns that stand as the first expression where a grid crosses what follows it: an integer,
/// a float, a string, a Boolean, a date and a `Datetime`, so that the classes the functions give a
/// numeric value for, refuse or cast are each met. The grid of the pairs crosses every column of
/// the world in a full run, and one column of each dtype group in a quick run.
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
        format!(
            "the grid crosses what follows the first expression with an integer, a float, a \
             string, a Boolean, a date and a Datetime: {THE_PAIRS_CROSS_EVERY_COLUMN}"
        ),
    )
}

/// The grid of two expressions: every class beside every class, each a column.
fn pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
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
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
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

/// The grid of two time-zone-aware `Datetime`s: the time zones of the two operands of a call.
fn zones_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-zones")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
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
                let datetime = World::get().column("Datetime(us, UTC)").clone();
                point.give(0, Operand::Column(datetime.clone(), Form::Column));
                point.give(1, Operand::Column(datetime, Form::Column));
                point.first_zone = *first;
                point.second_zone = *second;
            },
        )
        .judge(|point| judged(point, &question))
}

/// The columns of the world whose dtype a call gives a dtype of that differs with the time unit,
/// the time zone or the precision of what it is given, each as the first expression: a `Datetime`
/// of each time unit, naive and time-zone-aware, a `Duration` of each time unit, a `Date` and a
/// `Decimal` of each precision, and an `Int64` and a `Float64`, beside each of which a `Datetime`
/// or a `Decimal` is an operand. A column of another dtype is left out, each with why.
pub(super) fn of_every_unit(name: &'static str) -> Choices<Column> {
    World::get()
        .columns(name)
        .keep_unless(|_, column| match column.dtype {
            DataType::Datetime(..)
            | DataType::Duration(_)
            | DataType::Date
            | DataType::Decimal(..)
            | DataType::Int64
            | DataType::Float64 => None,
            _ => Some(format!(
                "the grid crosses the time units, the time zones and the precisions a dtype of a \
                 call differs with: {THE_PAIRS_CROSS_EVERY_COLUMN}"
            )),
        })
}

/// The value labelled `label` on `values`, one of the framework's axes of literals.
fn literal_of(values: &Choices<literals::Written>, label: &str) -> literals::Written {
    values
        .get(label)
        .unwrap_or_else(|| panic!("the framework's values hold {label}"))
        .clone()
}

/// The second expression of the grid of the time units: a column of every time unit, time zone and
/// precision, and the literals with an explicit dtype: an integer, a float and a null, each a value
/// of the framework's own axes (`2` of `literals::edge_integers`, `1.5` of `literals::edge_floats`
/// and the null of `literals::booleans_and_null`) given a dtype word of `literals::dtype_words`.
pub(super) fn second_of_every_unit() -> Choices<Operand> {
    let words = literals::dtype_words();
    let mut axis = of_every_unit("operand").map(|column| Operand::Column(column, Form::Column));
    for (written, word) in [
        (literal_of(&literals::edge_integers(), "2"), "Int64"),
        (literal_of(&literals::edge_floats(), "1.5"), "Float64"),
        (literal_of(&literals::booleans_and_null(), "null"), "Int64"),
    ] {
        let word = words
            .get(word)
            .unwrap_or_else(|| panic!("the framework's dtype words hold {word}"))
            .clone();
        axis = axis.with(
            written.label_as(word.as_deref()),
            Operand::Literal(written, word),
        );
    }
    axis.leave_out(
        "a literal without an explicit dtype",
        "the walk gives such a literal no class to combine with a time unit, a time zone or a \
         precision, so it cannot tell what the call gives (#227): the grid of the forms of the \
         second expression crosses it beside a column",
    )
}

/// The grid of two expressions of every time unit, time zone and precision, the second also a
/// literal.
fn units_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-units")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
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

/// How many values an expression is: a column of three rows, a scalar of it, its first row, a call
/// that gives two values, a call that gives a scalar of the column, a literal, a null literal with
/// an explicit dtype and a numeric literal without one.
pub(super) fn counts(name: &'static str) -> Choices<(Operand, Vec<Value>)> {
    let float = || World::get().column("Float64").clone();
    let column = |form: Form| Operand::Column(float(), form);
    Choices::new(name)
        .with("a column", (column(Form::Column), Vec::new()))
        .with("a scalar", (column(Form::Scalar), Vec::new()))
        .with("the first row", (column(Form::FirstRow), Vec::new()))
        .with(
            "two values",
            (
                column(Form::Column),
                vec![call("Expr.head", json!({ "n": doc::integer_literal(2) }))],
            ),
        )
        .with(
            "a sum",
            (column(Form::Column), vec![call("Expr.sum", json!({}))]),
        )
        .with("a literal", (column(Form::Literal), Vec::new()))
        .with(
            "a null with an explicit dtype",
            (column(Form::NullWithDtype), Vec::new()),
        )
        .with(
            "a dynamic literal",
            (column(Form::IntegerWithoutDtype), Vec::new()),
        )
}

/// The operands of [`counts`] that are one value for the whole table and have a dtype.
pub(super) const ONE_VALUE: [&str; 4] = [
    "a scalar",
    "a sum",
    "a literal",
    "a null with an explicit dtype",
];

/// The engines of Polars that run a step as the streaming engine does.
pub(super) const STREAMING: [&str; 2] = ["streaming", "the one Polars picks"];

/// The line of the first row on the axis `row` beside one of `others` on the axis `beside`, in the
/// steps where Polars' engines part on them: a step that stands beside a column of the table or
/// adds to it. What the call gives of the two is one row that is no scalar, which the in-memory
/// engine refuses where the table has more rows, and the streaming engine broadcasts.
pub(super) fn first_row_in_a_step_of_the_table(
    kind: Kind,
    (row, beside): (&'static str, &'static str),
    others: &[&'static str],
    engines: &[&'static str],
    reason: &'static str,
) -> Known<Kind> {
    Known::new(
        kind,
        Pattern::new()
            .is(row, "the first row")
            .one_of(beside, others)
            .one_of("engine", engines)
            .one_of(
                "step",
                [
                    "select beside a column",
                    "with_columns alone",
                    "with_columns beside a column",
                ],
            ),
        reason,
    )
}

/// The grid of the counts: each of the two expressions is as many values as the rows, a scalar, or
/// two values, beside the other.
fn counts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-counts")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(counts("first"), |point, (operand, methods)| {
            point.give(0, operand.clone());
            point.after[0] = methods.clone();
        })
        .axis(counts("second"), |point, (operand, methods)| {
            point.give(1, operand.clone());
            point.after[1] = methods.clone();
        })
        .judge(|point| judged(point, &question))
}

/// The calls of every function with each setting it takes, as an axis named `name`: the method of
/// `corr` and `propagate_nans` in every combination, `ddof` at the edges of `UInt8` and past them,
/// and the window and `min_samples` in pairs, besides each one at a time.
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
/// world, not thinned by a quick run: a setting changes what a call takes of a pair (the `method`
/// of `corr` ranks the values, so it takes dtypes that `pearson` does not), so each is crossed with
/// every class beside every class.
fn settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-settings")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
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

/// `min_samples` at every edge of the integers, for each rolling function, beside a window of two
/// values and two columns of floats.
fn samples_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut samples = Choices::new("min_samples");
    for (label, written) in literals::edge_integers().iter() {
        let literals::Written::Integer(number) = written else {
            panic!("an edge of the integers is an integer");
        };
        samples = samples.with(label.to_owned(), *number);
    }
    Grid::<Point>::new("two-expressions-samples")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            {
                let mut axis = Choices::new("function");
                for which in Which::ALL {
                    axis = if which.rolls() {
                        axis.with(which.id(), which)
                    } else {
                        axis.leave_out(which.id(), "it takes no min_samples")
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
        let held = expression_from(call(which.id(), Value::Object(arguments)), Vec::new());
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

/// The grid of every context, for each function with its defaults, a first expression of a few
/// classes in every form and a second of floats.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("two-expressions-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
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
    known.extend(known_arctan2_of_a_struct());
    known.push(
        no_value_to_cast(Pattern::new().one_of(
            "operand",
            [
                "Categorical a null with an explicit dtype",
                "null as Categorical",
            ],
        ))
        .shared(),
    );
    known.extend(
        [
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", ["polars.corr", "polars.cov"])
                    .one_of("context", IN_MEMORY_CONTEXTS),
                "Polars' in-memory engine, which a pivot executes its aggregate in and a query \
                 falls back to for a window, the aggregation of a group by and the condition of a \
                 having, accepts what `corr` and `cov` are given of a Boolean, a date, a Datetime \
                 or a string, as Float64, where its streaming engine, which the tables measure and \
                 a step executes on, refuses the dtype; a sort by a scalar evaluates nothing in \
                 either: stricter by design, where Polars skips a part or executes another engine",
            )
            .saying("operation not supported for dtype"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", ["polars.corr", "polars.cov"])
                    .one_of("form", ["a literal", "a null with an explicit dtype"])
                    .contains_one_of(
                        "operand",
                        [
                            " as ",
                            "null as ",
                            " a literal",
                            " a null with an explicit dtype",
                        ],
                    ),
                "Polars evaluates a call of two literals, which no column of the table feeds, as a \
                 scalar of the query, and does not execute the kernel of its streaming engine that \
                 refuses a Boolean, a date, a Datetime or a string, where the tables measure the \
                 call on columns: stricter by design, where Polars skips a part",
            )
            .saying("operation not supported for dtype"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", Which::ALL.map(Which::id))
                    .is("form", "the first row"),
                "the first row is a scalar on every table that has a row, which Polars broadcasts \
                 to each of the rows of the others or accepts as a scalar, and the walk reads it \
                 as a count the data decide, which is neither a scalar nor the table's rows: \
                 stricter by design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", Which::ALL.map(Which::id))
                    .one_of("first", ["the first row"]),
                "the first row is a scalar on every table that has a row, which Polars broadcasts \
                 to each of the rows of the others or accepts as a scalar, and the walk reads it \
                 as a count the data decide, which is neither a scalar nor the table's rows: \
                 stricter by design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("function", Which::ALL.map(Which::id))
                    .one_of("second", ["the first row"]),
                "the first row is a scalar on every table that has a row, which Polars broadcasts \
                 to each of the rows of the others or accepts as a scalar, and the walk reads it \
                 as a count the data decide, which is neither a scalar nor the table's rows: \
                 stricter by design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().is("first", "a dynamic literal"),
                "a numeric literal without an explicit dtype is a first expression whose dtype the \
                 walk leaves not known beside another, where Polars resolves it beside the other \
                 expression (#227)",
            )
            .saying("is not known"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().is("second", "a dynamic literal"),
                "a numeric literal without an explicit dtype is a second expression whose dtype \
                 the walk leaves not known beside another, where Polars resolves it beside the \
                 other expression (#227)",
            )
            .saying("is not known"),
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().one_of("function", SETTING_FUNCTIONS),
                "the catalogue holds an integer literal to the range the parameter of Python's \
                 binding takes, a divisor of UInt8, a window of UInt32 and a min_samples of the \
                 same, and refuses one outside it when it builds the step, as Python does; the \
                 walk reads no literal value (#259)",
            )
            .saying("takes an integer `"),
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().contains_one_of("call", SETTING_FUNCTIONS),
                "the catalogue holds an integer literal to the range the parameter of Python's \
                 binding takes, a divisor of UInt8, a window of UInt32 and a min_samples of the \
                 same, and refuses one outside it when it builds the step, as Python does; the \
                 walk reads no literal value (#259)",
            )
            .saying("takes an integer `"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "a null with an explicit dtype"),
                "Polars casts a null literal with an explicit dtype to a Boolean, to a string or \
                 to the dtype of the expression beside it without casting any value, where the \
                 tables measure the unsupported cast of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .contains_one_of("operand", ["a null with an explicit dtype", "null as "]),
                "Polars casts a null literal with an explicit dtype to a Boolean, to a string or \
                 to the dtype of the expression beside it without casting any value, where the \
                 tables measure the unsupported cast of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars lets an aggregation that gives one value per row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for \
                 the other rows by the rule filter-predicate-is-boolean, whatever the call is: \
                 Polars accepts the condition as a Boolean, and the call is not why it is refused",
            )
            .saying("rule filter-predicate-is-boolean"),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().contains_one_of("operand", [" as Date", " as Datetime("]),
                "Polars panics where a date literal is out of the range of dates it holds, or a \
                 Datetime at the edge of the Int64 range is formatted, when it makes the value to \
                 compute with the other operand (#292)",
            )
            .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .contains_one_of("call", ["spearman"])
                    .contains_one_of("operand", ["Struct("]),
                "the tables measure `corr` by `pearson`, and `spearman` casts a number to the \
                 `Struct` of the other values, which Polars refuses as it ranks them",
            )
            .saying("must specify one field in the struct"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .contains_one_of("call", ["spearman"])
                    .contains_one_of("receiver", ["Struct("]),
                "the tables measure `corr` by `pearson`, and `spearman` casts a number to the \
                 `Struct` of the other values, which Polars refuses as it ranks them",
            )
            .saying("must specify one field in the struct"),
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
fn datetimes_of_two_time_zones_are_what_polars_says() {
    zones_grid().assert_agree(&known(), 10);
}

#[test]
fn every_time_unit_time_zone_and_precision_is_what_polars_says() {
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
fn every_min_samples_is_what_polars_says() {
    samples_grid().assert_agree(&known(), 50);
}

#[test]
fn the_name_each_call_gives_is_what_polars_says() {
    names_grid().assert_agree(&known(), 30);
}

#[test]
fn a_function_of_two_expressions_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 1_000);
}
