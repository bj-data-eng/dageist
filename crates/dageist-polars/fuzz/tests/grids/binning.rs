//! The grids of this file hold to Polars `bin_intervals`, `bin_quantiles` and `bin_ranks`. They
//! check that the walk and Polars both allow or both refuse the step of each cell, and that the
//! dtype the walk gives is the one Polars gives.
//!
//! What Python does before it asks Polars, as `expr/expr.py` reads: it takes a list of labels or
//! `False` as `labels`, which it requires, and takes a string of labels as the list of its
//! characters, which the walk refuses by design; it takes an integer in `intervals`, `quantiles`
//! or `ranks` as a count, which its binding refuses where it is zero or negative; it makes a
//! `Series` of a list of breakpoints; and it checks the quantiles of `bin_quantiles` and the
//! fractions of `bin_ranks`.
//!
//! What the grids cross:
//!
//! - the receiver: a column of every class and dtype of the world, in each of its forms, a null
//!   with an explicit dtype and an integer literal without a dtype among them, with each form of
//!   the first argument;
//! - in `binning-contexts`, each context of the tables, a window that does not join and one that
//!   does, and a pivot's aggregate, with and without labels and intervals;
//! - the breakpoints: lists of each kind of literal, in order and out of order, with a null, of two
//!   kinds, and of strings that are and are not values of the column, on every receiver;
//! - in `binning-breakpoints-of-numbers`, those lists with the breakpoints given back, on each
//!   dtype of numbers that the walk tells apart, `Decimal` columns on each side of each edge of
//!   their precision and scale among them;
//! - the counts, on each side of their bounds, and the values that are no count;
//! - the fractions, on each side of 0 and 1, in order and out of order, and the values that are no
//!   fraction;
//! - the labels: `False`, too few, as many as the bins and too many, two alike, and the values that
//!   are no list of strings;
//! - `include_intervals` and `right_closed`, followed by calls that read the fields and the
//!   categories of what they give.
//!
//! Each grid crosses the in-memory engine and the streaming engine. Polars is asked as a step, on
//! a table with rows and on one with none. A cell is agreed on where the walk and Polars both
//! allow it with the dtype Polars gives, or both refuse it, and the dtype of schema resolution is
//! compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - a count past the bound is not asked of Polars: the catalogue refuses to build it, and the walk
//!   refuses it, for Polars allocates its breakpoints before it reads the column. A count at the
//!   bound is asked on a table of three rows, which allocates about 11 MB;
//! - a literal of a date or a time, which a document does not hold as a breakpoint: a number is a
//!   breakpoint of a temporal column;
//! - a list of fractions of a Boolean and a number, which the builder refuses before Polars is
//!   asked. The builder refuses a count of `True` and the fractions `[True]` too, so the grid asks
//!   Polars of neither. Polars takes that count as 1, and its `bin_ranks` takes those fractions as
//!   `[1]`;
//! - the engine that Polars picks for a lazy frame, which is the streaming engine.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World, name_of};
use polars::prelude::{DataFrame, DataType, Engine, NamedFrom, Series, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, given, known_unbuildable, select};

/// The call of a cell, the arguments it is given and what follows it.
#[derive(Debug, Clone)]
pub(super) struct Binned {
    entry: &'static str,
    arguments: Map<String, Value>,
}

impl Binned {
    pub(super) fn new(entry: &'static str, arguments: Value) -> Self {
        let Value::Object(arguments) = arguments else {
            panic!("the arguments of a call are an object");
        };
        Self { entry, arguments }
    }

    pub(super) fn call(&self) -> Value {
        call(self.entry, Value::Object(self.arguments.clone()))
    }
}

/// One cell of the grids of the methods of this file and of the `cat` namespace.
#[derive(Debug, Clone)]
pub(super) struct Point {
    pub(super) engine: Engine,
    pub(super) call: Option<Binned>,
    pub(super) receiver: Column,
    pub(super) form: Form,
    /// The calls that follow the call.
    pub(super) after: Vec<Value>,
    pub(super) expression_context: Option<ExpressionContext>,
    /// The table of the receiver, where a cell replaces the world's.
    pub(super) table: Option<DataFrame>,
}

impl Default for Point {
    fn default() -> Self {
        Self {
            engine: Engine::Auto,
            call: None,
            receiver: World::get().column("Int64").clone(),
            form: Form::Column,
            after: Vec::new(),
            expression_context: None,
            table: None,
        }
    }
}

impl Point {
    pub(super) fn set(&mut self, parameter: &str, value: Value) {
        self.call
            .as_mut()
            .expect("a call is given before its arguments")
            .arguments
            .insert(parameter.to_owned(), value);
    }

    fn expression_context(&self) -> ExpressionContext {
        self.expression_context.unwrap_or_else(select)
    }

    /// The case of the cell: the expression in its context.
    fn case(&self) -> Result<Case, String> {
        let binned = self.call.as_ref().ok_or("no call")?;
        let expression_context = self.expression_context();
        let (root, mut methods) = given(
            &self.receiver,
            self.form,
            expression_context,
            "as the receiver",
        )?;
        methods.push(binned.call());
        methods.extend(self.after.iter().cloned());
        let held = expression_from(root, methods);
        let working = self
            .table
            .clone()
            .unwrap_or_else(|| World::get().of(&[self.receiver.label.as_str()]));
        let select_with = |held: Value, working| {
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![held]) }),
                working,
                Connections::new(),
            )
        };
        match expression_context {
            context if context == select() => select_with(held, working),
            ExpressionContext::Context(context) => {
                contexts::at_with(context, held, working, World::get().other().clone())
            }
            ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
                let mut over = json!({ "partition_by": many(vec![column("k")]) });
                if expression_context == ExpressionContext::WindowThatJoins {
                    over["mapping_strategy"] = json!({ "choice": "join" });
                }
                select_with(then(held, [call("Expr.over", over)]), working)
            }
            ExpressionContext::PivotAggregate => Case::of_step(
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["k"] },
                    "on_columns": { "table": "on_k" },
                    "index": { "columns": ["n"] },
                    "values": { "columns": [self.receiver.name] },
                    "aggregate_function": held,
                }),
                working,
                Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
            ),
        }
    }
}

fn question(engine: Engine) -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .on(engine)
}

/// The in-memory and the streaming engine.
pub(super) fn engines() -> Choices<Engine> {
    axes::engines().keep_unless(|_, engine| {
        (*engine == Engine::Auto).then(|| {
            "the engine Polars picks for a lazy frame is the streaming engine, which the axis \
             asks by its name"
                .to_owned()
        })
    })
}

/// The verdict of a cell that `ask` gets of Polars, and the dtype in a select compared in full
/// with the walk's.
pub(super) fn judged_by(
    point: &Point,
    ask: impl FnOnce(Question, Result<Case, String>) -> Judged<Outcome>,
) -> Judged<Outcome> {
    let case = point.case();
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| point.expression_context() == select())
        .map(exact_end_dtype_difference);
    let judged = ask(question(point.engine), case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn judged(point: &Point) -> Judged<Outcome> {
    judged_by(point, |question, case| question.judge(case))
}

fn grid_of(name: &'static str) -> Grid<Point> {
    Grid::<Point>::new(name).axis(engines(), |point, engine| point.engine = *engine)
}

/// The select alone, for the grids that cross arguments.
pub(super) fn select_only() -> Choices<ExpressionContext> {
    ExpressionContext::select_only(
        "the grid stays in a select: the grid of the contexts of the file puts each method in \
         the contexts that it holds",
    )
}

/// Every form of a receiver, a null with an explicit dtype and an integer literal without one
/// among them.
pub(super) fn every_form() -> Choices<Form> {
    Form::axis("form")
        .with("a null with a dtype", Form::NullWithDtype)
        .with("an integer without a dtype", Form::IntegerWithoutDtype)
}

pub(super) fn integer(value: i64) -> Value {
    json!({ "integer": value })
}

fn float(value: f64) -> Value {
    json!({ "float": value })
}

fn text(value: &str) -> Value {
    json!({ "string": value })
}

fn boolean(value: bool) -> Value {
    json!({ "boolean": value })
}

fn null() -> Value {
    json!({ "boolean": null })
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    json!({ "list": items.into_iter().collect::<Vec<_>>() })
}

fn integers(values: &[i64]) -> Value {
    list(values.iter().copied().map(integer))
}

fn floats(values: &[f64]) -> Value {
    list(values.iter().copied().map(float))
}

fn texts(values: &[&str]) -> Value {
    list(values.iter().copied().map(text))
}

fn intervals(given: Value) -> Binned {
    Binned::new(
        "Expr.bin_intervals",
        json!({ "intervals": given, "labels": boolean(false) }),
    )
}

fn quantiles(given: Value) -> Binned {
    Binned::new(
        "Expr.bin_quantiles",
        json!({ "quantiles": given, "labels": boolean(false) }),
    )
}

fn ranks(given: Value) -> Binned {
    Binned::new(
        "Expr.bin_ranks",
        json!({ "ranks": given, "labels": boolean(false) }),
    )
}

/// Each method with each form of its first argument.
fn calls() -> Choices<Binned> {
    Choices::of(
        "call",
        [
            ("bin_intervals(2)", intervals(integer(2))),
            ("bin_intervals([])", intervals(integers(&[]))),
            ("bin_intervals([1, 2])", intervals(integers(&[1, 2]))),
            ("bin_intervals([1.5])", intervals(floats(&[1.5]))),
            ("bin_intervals(['1', '3'])", intervals(texts(&["1", "3"]))),
            ("bin_quantiles(2)", quantiles(integer(2))),
            ("bin_quantiles([0.5])", quantiles(floats(&[0.5]))),
            ("bin_quantiles(0.5)", quantiles(float(0.5))),
            ("bin_ranks(2)", ranks(integer(2))),
            ("bin_ranks([0.5])", ranks(floats(&[0.5]))),
        ],
    )
}

/// The grid of every class of receiver in every form, with each form of the first argument.
fn receivers_grid() -> Verdicts<Outcome> {
    grid_of("binning-receivers")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(calls(), |point, binned| point.call = Some(binned.clone()))
        .axis(World::get().columns_of_run("receiver"), |point, column| {
            point.receiver = column.clone()
        })
        .axis(every_form(), |point, form| point.form = *form)
        .judge(judged)
}

/// Columns of the classes the methods take and one that none takes.
fn own_receivers(labels: &[&str]) -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for label in labels {
        axis = axis.with((*label).to_owned(), World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid of the receivers crosses every class and form",
    )
}

/// Whether a call writes labels, two for its two bins.
fn with_labels() -> Choices<bool> {
    Choices::of("labels", [("False", false), ("two labels", true)])
}

fn with_intervals() -> Choices<bool> {
    Choices::of("include_intervals", [("False", false), ("True", true)])
}

fn set_labels_and_intervals(point: &mut Point, labels: bool) {
    if labels {
        point.set("labels", texts(&["low", "high"]));
    }
}

/// The grid of each context, for each method with one breakpoint or two bins.
fn contexts_grid() -> Verdicts<Outcome> {
    let calls = Choices::of(
        "call",
        [
            ("bin_intervals(2)", intervals(integer(2))),
            ("bin_intervals([2])", intervals(integers(&[2]))),
            ("bin_quantiles(2)", quantiles(integer(2))),
            ("bin_quantiles([0.5])", quantiles(floats(&[0.5]))),
            ("bin_ranks(2)", ranks(integer(2))),
            ("bin_ranks([0.5])", ranks(floats(&[0.5]))),
        ],
    );
    grid_of("binning-contexts")
        .axis(ExpressionContext::axis("context"), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(calls, |point, binned| point.call = Some(binned.clone()))
        .axis(
            own_receivers(&["Int64", "Float64", "String", "Enum", "Categorical"]),
            |point, column| point.receiver = column.clone(),
        )
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .axis(with_labels(), |point, labels| {
            set_labels_and_intervals(point, *labels);
        })
        .axis(with_intervals(), |point, intervals| {
            if *intervals {
                point.set("include_intervals", boolean(true));
            }
        })
        .judge(judged)
}

/// The lists of breakpoints.
fn breakpoints() -> Choices<Value> {
    Choices::of(
        "breakpoints",
        [
            ("none", integers(&[])),
            ("1", integers(&[1])),
            ("1 and 3", integers(&[1, 3])),
            ("1 twice", integers(&[1, 1])),
            ("3 before 1", integers(&[3, 1])),
            ("-1 and 0", integers(&[-1, 0])),
            ("9 and 10", integers(&[9, 10])),
            ("10 and 9", integers(&[10, 9])),
            ("2^62", integers(&[1 << 62])),
            ("0 and 2", integers(&[0, 2])),
            ("2 and 0", integers(&[2, 0])),
            ("1.5", floats(&[1.5])),
            ("2.5 before 1.5", floats(&[2.5, 1.5])),
            ("-0.5 and 0.5", floats(&[-0.5, 0.5])),
            ("an integer and a float", list([integer(1), float(2.0)])),
            ("a null", list([null()])),
            ("1 and a null", list([integer(1), null()])),
            ("False and True", list([boolean(false), boolean(true)])),
            ("True and False", list([boolean(true), boolean(false)])),
            (
                "an integer and a Boolean",
                list([integer(1), boolean(true)]),
            ),
            ("'1' and '3'", texts(&["1", "3"])),
            ("'3' and '1'", texts(&["3", "1"])),
            ("'9' and '10'", texts(&["9", "10"])),
            ("'10' and '9'", texts(&["10", "9"])),
            ("'1.5'", texts(&["1.5"])),
            // Two values of a `Float32` and of a `Decimal` of two places that are one once cast.
            ("'1.004' before '1.001'", texts(&["1.004", "1.001"])),
            ("'1.00000001' before '1'", texts(&["1.00000001", "1"])),
            ("'inf'", texts(&["inf"])),
            ("'a' and 'b'", texts(&["a", "b"])),
            ("'b' and 'a'", texts(&["b", "a"])),
            ("'zz'", texts(&["zz"])),
            ("an empty string", texts(&[""])),
            ("'2026-03-02'", texts(&["2026-03-02"])),
            ("a string and an integer", list([text("1"), integer(2)])),
            ("'1' twice", texts(&["1", "1"])),
            (
                "'2^53+1' before '2^53'",
                texts(&["9007199254740993", "9007199254740992"]),
            ),
            ("2^53 before 2^53+1", integers(&[TWO_TO_53, TWO_TO_53 + 1])),
            ("2^53+1 before 2^53", integers(&[TWO_TO_53 + 1, TWO_TO_53])),
            (
                "2^53+2 before 2^53+1",
                integers(&[TWO_TO_53 + 2, TWO_TO_53 + 1]),
            ),
            ("1.5 twice", floats(&[1.5, 1.5])),
            ("1.5 before 1", list([float(1.5), integer(1)])),
            ("1.5 and 2", list([float(1.5), integer(2)])),
            ("1.0 before 1", list([float(1.0), integer(1)])),
            ("0.5 and 10", list([float(0.5), integer(10)])),
            (
                "2^53.0 and 2^53+1",
                list([float(9_007_199_254_740_992.0), integer(TWO_TO_53 + 1)]),
            ),
            ("2 before True", list([integer(2), boolean(true)])),
            ("1 and True", list([integer(1), boolean(true)])),
            ("0 and True", list([integer(0), boolean(true)])),
            ("0.5 and True", list([float(0.5), boolean(true)])),
            ("1.5 before True", list([float(1.5), boolean(true)])),
            ("-9 and 9", integers(&[-9, 9])),
            ("9 and -9", integers(&[9, -9])),
            ("-10", integers(&[-10])),
            ("10", integers(&[10])),
            ("10^18-1", integers(&[10_i64.pow(18) - 1])),
            ("10^18", integers(&[10_i64.pow(18)])),
            ("-10^18", integers(&[-(10_i64.pow(18))])),
        ],
    )
}

/// The least integer that a `Float64` does not hold each neighbour of.
const TWO_TO_53: i64 = 1 << 53;

/// A `Decimal` column of the given precision and scale, of zeros and a null, which every scale
/// holds.
fn decimal_column(precision: usize, scale: usize) -> (Column, DataFrame) {
    let label = format!("Decimal({precision}, {scale})");
    let name = name_of(&label);
    let dtype = DataType::Decimal(precision, scale);
    let series = Series::new(name.as_str().into(), [Some("0"), None, Some("0")])
        .cast(&dtype)
        .expect("zero in every `Decimal`");
    let table = DataFrame::new(3, vec![series.into()]).expect("a column");
    let class = dageist_catalog::allowed::Representative::of(
        &dageist_polars::polars_types::from_polars_dtype(&dtype),
    );
    (
        Column {
            label,
            name,
            dtype,
            class,
        },
        table,
    )
}

/// Every dtype of numbers that the walk tells apart, a `Decimal` on each side of each edge of its
/// precision and scale, and a `String`.
fn numeric_receivers() -> Choices<(Column, Option<DataFrame>)> {
    let mut axis = Choices::new("receiver");
    for label in [
        "Int8", "Int64", "UInt64", "UInt128", "Float16", "Float32", "Float64", "String",
    ] {
        axis = axis.with(label, (World::get().column(label).clone(), None));
    }
    // The supertype of a `Decimal` and an integer keeps the column's own where its precision less
    // its scale is 19 or more, and holds no integer of `10^(38 - scale)` or more.
    for (precision, scale) in [
        (10, 2),
        (18, 0),
        (19, 0),
        (20, 2),
        (21, 2),
        (38, 19),
        (38, 20),
        (38, 37),
        (38, 38),
    ] {
        let (column, table) = decimal_column(precision, scale);
        axis = axis.with(column.label.clone(), (column, Some(table)));
    }
    axis.leave_out(
        "every other dtype",
        "the grid of the breakpoints on every receiver crosses every dtype of the world",
    )
}

/// The grid of the breakpoints on each dtype of numbers, with the breakpoints given back, so that
/// their dtype is held in full.
fn numbers_grid() -> Verdicts<Outcome> {
    grid_of("binning-breakpoints-of-numbers")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(numeric_receivers(), |point, (column, table)| {
            point.receiver = column.clone();
            point.table = table.clone();
        })
        .axis(breakpoints(), |point, breaks| {
            point.call = Some(intervals(breaks.clone()));
            point.set("include_intervals", boolean(true));
        })
        .judge(judged)
}

/// The grid of the breakpoints on every receiver.
fn breakpoints_grid() -> Verdicts<Outcome> {
    grid_of("binning-breakpoints")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(World::get().columns_of_run("receiver"), |point, column| {
            point.receiver = column.clone()
        })
        .axis(breakpoints(), |point, breaks| {
            point.call = Some(intervals(breaks.clone()));
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("a literal", Form::Literal)],
            ),
            |point, form| point.form = *form,
        )
        .axis(with_intervals(), |point, intervals| {
            if *intervals {
                point.set("include_intervals", boolean(true));
            }
        })
        .judge(judged)
}

/// The counts on each side of their bounds, and the values that are no count.
fn counts() -> Choices<Value> {
    Choices::of(
        "count",
        [
            ("-1", integer(-1)),
            ("0", integer(0)),
            ("1", integer(1)),
            ("2", integer(2)),
            ("3", integer(3)),
            ("7", integer(7)),
            ("100000", integer(100_000)),
            ("100001", integer(100_001)),
            ("2.0", float(2.0)),
            ("True", boolean(true)),
            ("'2'", text("2")),
        ],
    )
}

const COUNTED: [&str; 3] = ["Expr.bin_intervals", "Expr.bin_quantiles", "Expr.bin_ranks"];

fn counted(entry: &str) -> fn(Value) -> Binned {
    match entry {
        "Expr.bin_intervals" => intervals,
        "Expr.bin_quantiles" => quantiles,
        _ => ranks,
    }
}

/// The grid of the counts of each method.
fn counts_grid() -> Verdicts<Outcome> {
    grid_of("binning-counts")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(
            Choices::of("method", COUNTED.map(|entry| (entry, entry))),
            |point, entry| point.call = Some(counted(entry)(integer(2))),
        )
        .axis(counts(), |point, count| {
            let entry = point.call.as_ref().expect("a method").entry;
            point.call = Some(counted(entry)(count.clone()));
        })
        .axis(
            own_receivers(&[
                "Int64",
                "Int8",
                "UInt64",
                "Float16",
                "Float64",
                "Decimal(10, 2)",
                "String",
                "Boolean",
                "Date",
                "Enum",
                "Null",
            ]),
            |point, column| point.receiver = column.clone(),
        )
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .axis(with_intervals(), |point, intervals| {
            if *intervals {
                point.set("include_intervals", boolean(true));
            }
        })
        .judge(judged)
}

/// The quantiles and the fractions.
fn fractions() -> Choices<Value> {
    Choices::of(
        "fractions",
        [
            ("none", floats(&[])),
            ("0", floats(&[0.0])),
            ("0.5", floats(&[0.5])),
            ("1", floats(&[1.0])),
            ("0 and 1 as integers", integers(&[0, 1])),
            ("0.5 twice", floats(&[0.5, 0.5])),
            ("0.75 before 0.25", floats(&[0.75, 0.25])),
            ("1.5", floats(&[1.5])),
            ("-0.5", floats(&[-0.5])),
            ("a null", list([null()])),
            ("True", list([boolean(true)])),
            ("'0.5'", texts(&["0.5"])),
            ("a float 0.5", float(0.5)),
            ("a float 1.5", float(1.5)),
            ("a string", text("0.5")),
        ],
    )
    .leave_out(
        "a list of a Boolean and a number",
        "the builder refuses a Boolean among the fractions before Polars is asked. Polars takes \
         such a list: the engine is stricter by design, and the editor tests hold the refusal of \
         the walk. The builder refuses `[True]` too, though `bin_ranks` of Polars takes it",
    )
}

/// The grid of the quantiles of `bin_quantiles` and the fractions of `bin_ranks`.
fn fractions_grid() -> Verdicts<Outcome> {
    grid_of("binning-fractions")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(
            Choices::of(
                "method",
                [
                    ("Expr.bin_quantiles", "Expr.bin_quantiles"),
                    ("Expr.bin_ranks", "Expr.bin_ranks"),
                ],
            ),
            |point, entry| point.call = Some(counted(entry)(integer(2))),
        )
        .axis(fractions(), |point, given| {
            let entry = point.call.as_ref().expect("a method").entry;
            point.call = Some(counted(entry)(given.clone()));
        })
        .axis(
            own_receivers(&["Int64", "String", "Enum"]),
            |point, column| point.receiver = column.clone(),
        )
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .axis(with_intervals(), |point, intervals| {
            if *intervals {
                point.set("include_intervals", boolean(true));
            }
        })
        .judge(judged)
}

/// The values of `labels`.
fn labels() -> Choices<Value> {
    Choices::of(
        "labels",
        [
            ("False", boolean(false)),
            ("True", boolean(true)),
            ("a string", text("ab")),
            ("none", texts(&[])),
            ("one", texts(&["a"])),
            ("two", texts(&["a", "b"])),
            ("three", texts(&["a", "b", "c"])),
            ("two alike", texts(&["a", "a"])),
            ("two, one empty", texts(&["", "b"])),
            ("two integers", integers(&[1, 2])),
            ("a label and a null", list([text("a"), null()])),
        ],
    )
}

/// The grid of the labels of each method, for one, two and three bins.
fn labels_grid() -> Verdicts<Outcome> {
    let calls = Choices::of(
        "call",
        [
            ("bin_intervals(1)", intervals(integer(1))),
            ("bin_intervals(2)", intervals(integer(2))),
            ("bin_intervals([])", intervals(integers(&[]))),
            ("bin_intervals([1])", intervals(integers(&[1]))),
            ("bin_intervals([1, 2])", intervals(integers(&[1, 2]))),
            ("bin_quantiles(3)", quantiles(integer(3))),
            ("bin_quantiles([0.5])", quantiles(floats(&[0.5]))),
            ("bin_quantiles(0.5)", quantiles(float(0.5))),
            ("bin_ranks(2)", ranks(integer(2))),
            ("bin_ranks([])", ranks(floats(&[]))),
        ],
    );
    grid_of("binning-labels")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(calls, |point, binned| point.call = Some(binned.clone()))
        .axis(labels(), |point, labels| {
            point.set("labels", labels.clone())
        })
        .axis(
            own_receivers(&["Int64", "String", "Null"]),
            |point, column| point.receiver = column.clone(),
        )
        .axis(with_intervals(), |point, intervals| {
            if *intervals {
                point.set("include_intervals", boolean(true));
            }
        })
        .judge(judged)
}

/// The line of a string literal that fills what a call gives where that is an `Enum`.
pub(super) fn a_string_fills_an_enum() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("followed by", "fill_null with another string"),
        "Polars plans a `String` for a `String` literal that fills an `Enum` and gives the `Enum` \
         at execution, and a later step then fails or panics: a Polars bug candidate (#292). The \
         rule refuses the literal whether or not a later step reads it",
    )
    .saying("rule enum-fill-takes-no-string-literal")
}

/// The calls that compare the categories of what they follow with a label of the grids, with a
/// string that is none and with an `Enum` of other categories, and fill it with a string.
pub(super) fn comparisons(label: &'static str) -> [(&'static str, Vec<Value>); 4] {
    let with = |entry: &str, parameter: &str, literal: Value| {
        let mut arguments = json!({});
        arguments[parameter] = json!({ "expression": expression_from(
            call("polars.lit", literal),
            Vec::new(),
        )["expression"] });
        vec![call(entry, arguments)]
    };
    let string = |value: &str| json!({ "value": { "string": value } });
    [
        ("gt a label", with("Expr.gt", "other", string(label))),
        ("gt another string", with("Expr.gt", "other", string("zz"))),
        (
            "eq an Enum of other categories",
            with(
                "Expr.eq",
                "other",
                json!({ "value": { "string": "x" }, "dtype": { "dtype": "Enum(categories=['x'])" } }),
            ),
        ),
        (
            "fill_null with another string",
            with("Expr.fill_null", "value", string("zz")),
        ),
    ]
}

/// What follows the call: a field of the struct, a call that reads it, and a call that compares
/// its categories.
fn followers() -> Choices<Vec<Value>> {
    let field = |name: &str| call("Expr.struct.field", json!({ "name": { "field": name } }));
    let mut axis = Choices::of(
        "followed by",
        [
            ("nothing", Vec::new()),
            ("the field bin", vec![field("bin")]),
            (
                "the field bin, then cat.physical",
                vec![field("bin"), call("Expr.cat.physical", json!({}))],
            ),
            ("the field left", vec![field("left")]),
            (
                "the field right, then to_physical",
                vec![field("right"), call("Expr.to_physical", json!({}))],
            ),
            (
                "the field left, then sort",
                vec![field("left"), call("Expr.sort", json!({}))],
            ),
            ("to_physical", vec![call("Expr.to_physical", json!({}))]),
        ],
    );
    for (label, after) in comparisons("low") {
        axis = axis.with(label, after);
    }
    axis
}

/// The grid of `include_intervals` and `right_closed`, followed by calls that read what they
/// give.
fn followed_grid() -> Verdicts<Outcome> {
    let calls = Choices::of(
        "call",
        [
            ("bin_intervals(2)", intervals(integer(2))),
            ("bin_intervals([2])", intervals(integers(&[2]))),
            ("bin_intervals([2.5])", intervals(floats(&[2.5]))),
            ("bin_intervals(['1'])", intervals(texts(&["1"]))),
            ("bin_quantiles(2)", quantiles(integer(2))),
            ("bin_ranks(2)", ranks(integer(2))),
        ],
    );
    grid_of("binning-followed")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(calls, |point, binned| point.call = Some(binned.clone()))
        .axis(World::get().columns_of_run("receiver"), |point, column| {
            point.receiver = column.clone()
        })
        .axis(with_labels(), |point, labels| {
            set_labels_and_intervals(point, *labels);
        })
        .axis(with_intervals(), |point, intervals| {
            if *intervals {
                point.set("include_intervals", boolean(true));
            }
        })
        .axis(
            Choices::of("right_closed", [("False", false), ("True", true)]),
            |point, closed| {
                if *closed && point.call.as_ref().expect("a call").entry != "Expr.bin_ranks" {
                    point.set("right_closed", boolean(true));
                }
            },
        )
        .axis(followers(), |point, after| point.after = after.clone())
        .judge(judged)
}

fn known() -> Vec<Known<Kind>> {
    known_unbuildable()
}

/// Why the walk refuses a first row beside other values.
const FIRST_ROW: &str = "the first row is one row on every table that has one, which Polars \
     broadcasts to the rows of the other operands. The walk takes it as a count the data decide, \
     which is neither a scalar nor the table's rows, and refuses it beside other values: stricter \
     by design (#232)";

/// Why Polars takes a call in a key that the walk refuses there.
const TAKEN_WHOLE: &str = "Polars takes a key that is wholly a scalar or a literal whatever \
     calls it holds: it drops such a sort key, or order key of a window, without evaluating it, \
     and its check that a join's key be elementwise passes it. The walk refuses the call by what \
     it refuses where the call is run: stricter by design";

/// The contexts of the keys that Polars takes whole, in the grids of the contexts.
const KEYS_TAKEN_WHOLE: [&str; 7] = [
    "sort",
    "sort > over.order_by",
    "select > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
    "aggregate > over.order_by",
    "join_left",
];

/// The lines of the cells of a grid of the contexts that every method of this file and of the
/// `cat` namespace has, with `refused` the words of what the walk refuses of a key.
pub(super) fn known_of_the_contexts(refused: &[&'static str]) -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("form", "the first row"),
            FIRST_ROW,
        )
        .saying_one_of(&[
            "rule values-meet-in-count",
            "neither 1 nor the height of the table, cannot end in",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives one value per row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", KEYS_TAKEN_WHOLE)
                .one_of("form", ["a scalar", "a literal"]),
            TAKEN_WHOLE,
        )
        .saying_one_of(refused),
    ]);
    known
}

fn known_contexts() -> Vec<Known<Kind>> {
    known_of_the_contexts(&[
        "window expression with non-elementwise",
        "all join key expressions must be elementwise",
    ])
}

fn known_followed() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(a_string_fills_an_enum());
    known.push(Known::new(
        Kind::DtypeDiffers,
        Pattern::new()
            .is("followed by", "the field left, then sort")
            .one_of(
                "receiver",
                [
                    "Datetime(ms)",
                    "Datetime(ns)",
                    "Datetime(ms, UTC)",
                    "Datetime(ns, UTC)",
                    "Duration(ms)",
                    "Duration(ns)",
                    "Decimal(10, 2)",
                    "Decimal(38, 10)",
                ],
            ),
        "after `sort`, the walk gives the time unit or the scale of the column that the tables \
         measured, not that of the breakpoints `sort` follows (#425)",
    ));
    known
}

#[test]
fn each_class_of_receiver_is_binned_as_polars_says() {
    receivers_grid().assert_agree(&known(), 500);
}

#[test]
fn each_context_of_a_binning_method_is_what_polars_says() {
    contexts_grid().assert_agree(&known_contexts(), 1000);
}

#[test]
fn the_breakpoints_of_bin_intervals_are_taken_as_polars_takes_them() {
    breakpoints_grid().assert_agree(&known(), 500);
}

#[test]
fn the_breakpoints_beside_numbers_are_taken_and_given_back_as_polars_does() {
    numbers_grid().assert_agree(&known(), 100);
}

#[test]
fn each_count_of_bins_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 300);
}

#[test]
fn each_fraction_of_bins_is_what_polars_says() {
    fractions_grid().assert_agree(&known(), 200);
}

#[test]
fn the_labels_of_bins_are_taken_as_polars_takes_them() {
    labels_grid().assert_agree(&known(), 200);
}

#[test]
fn what_follows_a_binning_method_is_what_polars_says() {
    followed_grid().assert_agree(&known_followed(), 300);
}
