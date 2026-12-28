//! The grids of this file hold the rolling window methods of `Expr` to Polars. They check that the
//! walk and Polars both allow or both refuse the step of each cell.
//!
//! A rolling method takes a statistic of the values in a window that slides along a column: the
//! last `window_size` values, or, for a method of `_by`, the values of the rows that lie within a
//! duration of the row's own key. The methods are the catalogue's entries whose names begin with
//! `Expr.rolling_`. A rolling method the left-out list still waits to catalogue fails the grids as
//! they are built, so that none is missed.
//!
//! What the grids cross:
//!
//! - the receiver: a column of every class and dtype of the world, lists, arrays and structs
//!   included, and how it is given: the column, its first value, its first row, which executes on a
//!   table of zero rows and has no null among its values, and a literal of the class;
//! - for the methods of `_by`, the key: a column of every class and dtype of the world, given the
//!   same four ways, and a window written as the key reads it, `2i` for an integer and `2d` for a
//!   `Date` or a `Datetime`;
//! - each parameter of each method, one at a time, from the axes the catalogue and the framework
//!   give: a Boolean set each way, every word of a choice, an integer at every edge of every
//!   integer class, and a float at every edge of every class of floats; the window and
//!   `min_samples` are crossed in pairs besides;
//! - the length of the window of a method of `_by`: every unit Polars parses, in amounts at their
//!   edges, with the forms that are no duration, against a key of every class;
//! - every context: those of the tables, a window that does not join and one that does, and, for
//!   the methods that follow one column, a pivot's aggregate.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of zero rows, as the
//! tables count a combination. A cell is agreed on where the walk and Polars both allow it with the
//! dtype Polars gives at each part of it, or both refuse it, and the dtype of schema resolution is
//! compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - `weights` is in Python's signature and is not offered, since a step has no parameter kind for
//!   a list of floats: no setting of it is given;
//! - a window of more than 70,000 values: Polars reserves a buffer of the width of the window for
//!   the median, a quantile and a rank, so a width of millions asks it for memory, which the
//!   worker's settings bound and no grid asks;
//! - the share of a quantile is crossed with the floats at the edges of the float classes only: an
//!   integer literal there is the float it names, so it adds no setting;
//! - the settings are crossed with the key of a `_by` method of one class, `Datetime(us)`: a
//!   setting reads no dtype of the key, which the grid of the keys holds, each method with its
//!   defaults;
//! - the grids of every context cross each method with its defaults, and each method that follows a
//!   column besides with a `min_samples` above its window, the one setting a rule of the walk
//!   refuses; a pivot's aggregate reads the values of its group only, so the key of a method of
//!   `_by` there is those values cast to the dtype of the key;
//! - `Expr.rolling` groups by a window, which is #243, and `Expr.rolling_map` takes a Python
//!   function.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_catalog::{Entry, Reason as LeftOutReason};
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{
    Choices, Grid, Judged, Kind as GridKind, Known, Pattern, Scale, Verdicts,
};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, column_call, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::{Column, DTYPE_GROUP_OF_COLUMN, World};
use polars::prelude::df;
use serde_json::{Map, Value, json};

/// The most values a window is given: Polars reserves a buffer of this many for the median, a
/// quantile and a rank, so a width of millions asks it for memory.
const MOST_WINDOW: i64 = 70_000;

/// A rolling method: an entry of the catalogue.
#[derive(Debug, Clone)]
struct Method(&'static Entry);

impl Method {
    fn id(&self) -> &'static str {
        self.0.id().as_str()
    }

    /// Whether it reads the window as a duration of a key.
    fn is_by(&self) -> bool {
        self.id().ends_with("_by")
    }
}

/// The methods of one group, as an axis named `name`: every entry whose name begins with
/// `Expr.rolling_`.
///
/// # Panics
///
/// When the left-out list still waits for a rolling method to be catalogued, which no cell could be
/// built of.
fn methods(name: &'static str, by: bool) -> Choices<Method> {
    let mut axis = Choices::new(name);
    let other = if by {
        "it reads its window as a count of values, which the other grids of the file hold"
    } else {
        "it reads its window as a duration of a key, which the other grids of the file hold"
    };
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.id().as_str().starts_with("Expr.rolling_"))
    {
        let method = Method(entry);
        axis = if method.is_by() == by {
            axis.with(method.id(), method)
        } else {
            axis.leave_out(method.id(), other)
        };
    }
    for item in dageist_catalog::left_out()
        .iter()
        .filter(|item| item.id().starts_with("Expr.rolling"))
    {
        let id = item.id();
        axis = match (id, item.reason()) {
            ("Expr.rolling", _) => axis.leave_out(
                id,
                "it groups by a window of a key, which is its own issue (#243)",
            ),
            (_, LeftOutReason::TakesPythonFunction) => {
                axis.leave_out(id, "it takes a Python function")
            }
            (_, LeftOutReason::NotYetCatalogued) => {
                panic!("{id} waits to be catalogued: catalogue it, so that these grids hold it")
            }
            (_, _) => axis.leave_out(id, "the catalogue never offers it"),
        };
    }
    axis
}

/// A call of a method: the arguments each parameter that is not the key is given, apart from the
/// window of a method of `_by`, which is written as the key reads it.
#[derive(Debug, Clone)]
struct Call {
    method: Method,
    arguments: Map<String, Value>,
}

/// The integer classes a window of a count of rows is read of.
pub(super) const COUNTED_KEYS: [&str; 4] = ["Int32", "Int64", "UInt32", "UInt64"];

/// The settings of a method as calls, and those left out with why.
type Settings = (Vec<(String, Call)>, Vec<(String, &'static str)>);

fn settings_of(method: &Method) -> Settings {
    let entry = method.0;
    let mut calls: Vec<(String, Call)> = Vec::new();
    let mut left_out: Vec<(String, &'static str)> = Vec::new();
    let settings = axes::settings(entry, None).expect("a method of parameters a grid can give");
    for setting in settings {
        let mut arguments = setting
            .arguments
            .as_object()
            .cloned()
            .expect("the arguments of a call");
        arguments.remove("by");
        let window = arguments.remove("window_size").filter(|_| !method.is_by());
        let varies_window = setting.label.starts_with("window_size ");
        if setting.label.starts_with("weights ") {
            left_out.push((
                format!("{} {}", method.id(), setting.label),
                "weights is in Python's signature and is not offered: a step has no parameter kind \
                 for a list of floats",
            ));
            continue;
        }
        if varies_window && !is_safe_window(&window) {
            left_out.push((
                format!("{} {}", method.id(), setting.label),
                "a window of more than 70,000 values reserves a buffer of that many for the \
                 median, a quantile and a rank, which asks Polars for memory that the worker's \
                 settings bound",
            ));
            continue;
        }
        if method.is_by() {
            // The window of a method of `_by` is written for the key a cell gives it.
        } else if let Some(window) = window {
            arguments.insert("window_size".to_owned(), window);
        } else {
            arguments.insert("window_size".to_owned(), json!({ "integer": 2 }));
        }
        calls.push((
            format!("{} {}", method.id(), setting.label),
            Call {
                method: method.clone(),
                arguments,
            },
        ));
    }
    (calls, left_out)
}

/// Whether a window the setting gives is a width a grid asks Polars of.
fn is_safe_window(window: &Option<Value>) -> bool {
    window
        .as_ref()
        .and_then(|window| window["integer"].as_i64())
        .is_none_or(|width| width.unsigned_abs() <= MOST_WINDOW.unsigned_abs())
}

/// The window and `min_samples` crossed, for each method that follows a column: both at
/// integers that sit on either side of each other.
const PAIRS: [i64; 5] = [0, 1, 2, 3, 5];

/// The calls of every method of one group, as an axis named `name`: its defaults and each parameter
/// set one at a time; for a method that follows a column, the window and `min_samples` in pairs
/// besides.
fn calls(name: &'static str, by: bool) -> Choices<Call> {
    let mut axis = Choices::new(name);
    for (_, method) in methods("method", by).iter() {
        let (calls, left_out) = settings_of(method);
        for (label, call) in calls {
            axis = axis.with(label, call);
        }
        for (label, reason) in left_out {
            axis = axis.leave_out(label, reason);
        }
        if !by {
            for window in PAIRS {
                for samples in PAIRS {
                    let (label, call) = pair(method, window, samples);
                    axis = axis.with(label, call);
                }
            }
        }
    }
    axis
}

/// The call of a method that follows a column, given a window of `window` values and a
/// `min_samples` of `samples`.
fn pair(method: &Method, window: i64, samples: i64) -> (String, Call) {
    let mut arguments = defaults_of(method);
    arguments.insert("window_size".to_owned(), json!({ "integer": window }));
    arguments.insert("min_samples".to_owned(), json!({ "integer": samples }));
    (
        format!(
            "{} window_size {window}, min_samples {samples}",
            method.id()
        ),
        Call {
            method: method.clone(),
            arguments,
        },
    )
}

/// What a method is given where a cell varies nothing: each parameter that must be given what a
/// grid gives it, and a window of two values for a method that follows a column.
fn defaults_of(method: &Method) -> Map<String, Value> {
    let mut arguments = Map::new();
    for parameter in method
        .0
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
    {
        if parameter.name() == "by" || parameter.name() == "window_size" {
            continue;
        }
        arguments.insert(
            parameter.name().to_owned(),
            axes::filler(parameter, None).expect("a parameter a grid can give"),
        );
    }
    if !method.is_by() {
        arguments.insert("window_size".to_owned(), json!({ "integer": 2 }));
    }
    arguments
}

/// The calls of every method of one group with their defaults, as an axis named `name`.
fn defaults(name: &'static str, by: bool) -> Choices<Call> {
    let mut axis = Choices::new(name);
    for (id, method) in methods("method", by).iter() {
        axis = axis.with(
            id,
            Call {
                method: method.clone(),
                arguments: defaults_of(method),
            },
        );
    }
    axis
}

/// The calls of every method that follows a column with its defaults, and each of them given more
/// samples than its window holds: a `min_samples` of three of a window of two values, which Polars
/// refuses for all the methods that read it, in the context where it evaluates them.
fn defaults_and_set_off(name: &'static str) -> Choices<Call> {
    let mut axis = defaults(name, false);
    for (_, method) in methods("method", false).iter() {
        let (label, call) = pair(method, 2, 3);
        axis = axis.with(label, call);
    }
    axis
}

/// How a column is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    /// The column.
    Column,
    /// The first value of the column, which a table of zero rows gives a null for.
    Scalar,
    /// The first row of the column: no null of it, and empty on a table of zero rows, so that it
    /// executes on both tables where the column holds a null.
    FirstRow,
    /// A literal of the class of the column.
    Literal,
    /// A null literal of the dtype of the class of the column.
    NullWithDtype,
    /// An integer literal without an explicit dtype, whatever the class of the column is.
    IntegerWithoutDtype,
}

impl Form {
    pub(super) fn axis(name: &'static str) -> Choices<Self> {
        Choices::of(
            name,
            [
                ("a column", Self::Column),
                ("a scalar", Self::Scalar),
                ("the first row", Self::FirstRow),
                ("a literal", Self::Literal),
            ],
        )
    }

    pub(super) fn methods(self) -> Vec<Value> {
        match self {
            Self::Column | Self::Literal | Self::NullWithDtype | Self::IntegerWithoutDtype => {
                Vec::new()
            }
            Self::Scalar => vec![call("Expr.first", json!({}))],
            Self::FirstRow => vec![call(
                "Expr.head",
                json!({ "n": dageist_polars_fuzz::doc::integer_literal(1) }),
            )],
        }
    }
}

/// The context of the expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExpressionContext {
    /// A context of the tables.
    Context(Context),
    /// A window over the groups of a column, which gives one value per row.
    Window,
    /// A window that joins the values of each group into a list.
    WindowThatJoins,
    /// A pivot's aggregate, which is evaluated on the values of each group.
    PivotAggregate,
}

pub(super) fn select() -> ExpressionContext {
    ExpressionContext::Context(Context::step(Outer::Select))
}

impl ExpressionContext {
    /// Every context of the tables, a window that does not join and one that does, and a pivot's
    /// aggregate.
    pub(super) fn axis(name: &'static str) -> Choices<Self> {
        let mut axis = Choices::new(name);
        for context in Context::all() {
            axis = match (context.outer(), context.nested()) {
                (Outer::JoinRight, _) => axis.leave_out(
                    context.name(),
                    "a join's key stands on both sides in the case of a left key, which judges it \
                     as a right key too",
                ),
                (Outer::PivotAggregate, None) => axis,
                (Outer::PivotAggregate, Some(_)) => axis.leave_out(
                    context.name(),
                    "the root of a pivot's aggregate is element(). The grid gives it the call that \
                     ends the expression, and no window or condition around it: the contexts that \
                     read a key or a condition are held in the other contexts",
                ),
                _ => axis.with(context.name(), Self::Context(context)),
            };
        }
        axis = axis
            .with("window", Self::Window)
            .with("window that joins", Self::WindowThatJoins);
        axis.with("pivot aggregate", Self::PivotAggregate)
    }

    /// A select, and every other context left out for `reason`.
    pub(super) fn select_only(reason: &'static str) -> Choices<Self> {
        let mut axis = Choices::of("context", [("select", select())]);
        for context in Context::all() {
            if context != Context::step(Outer::Select) {
                axis = axis.leave_out(context.name(), reason);
            }
        }
        for label in ["window", "window that joins", "pivot aggregate"] {
            axis = axis.leave_out(label, reason);
        }
        axis
    }
}

/// Why the grids that cross every setting stand in a select only.
const SELECT_ONLY_SETTINGS: &str = "every setting is crossed in a select only: a context does not \
     read a setting differently, except that Polars may not evaluate a call in a context, and the \
     walk refuses the one setting that a rule of its own refuses, a `min_samples` above the window, \
     in every context; the grids of every context cross each method with its defaults and, for a \
     method that follows a column, with that setting, in each context";
pub(super) const SELECT_ONLY_KEYS: &str = "every key is crossed in a select only; the grids of every context \
     cross each method with a key of one class in each context";
pub(super) const SELECT_ONLY_WINDOWS: &str = "every length of a window is crossed in a select only: a context \
     does not read a duration differently";

/// What a cell asks: one call of a rolling method, in a context.
#[derive(Debug, Clone)]
struct Spec {
    call: Call,
    receiver: Column,
    form: Form,
    /// The key of a method of `_by`, and how it is given.
    by: Option<(Column, Form)>,
    /// The string the window of a method of `_by` is written as, where the cell says: the key's
    /// own.
    window: Option<String>,
    expression_context: ExpressionContext,
}

/// The base expression that reads `column` as `form` gives it, with the methods after it.
pub(super) fn given(
    column: &Column,
    form: Form,
    expression_context: ExpressionContext,
    what: &str,
) -> Result<(Value, Vec<Value>), String> {
    let root = match form {
        Form::Literal => {
            let class = column
                .class
                .ok_or("the tables have no class of the dtype")?;
            literals::one_of(class)
                .ok_or_else(|| format!("the editor reads no literal of {} {what}", column.label))?
                .call()
        }
        Form::NullWithDtype => {
            let class = column
                .class
                .ok_or("the tables have no class of the dtype")?;
            literals::null_of(class)
                .ok_or_else(|| format!("the editor reads no null of {} {what}", column.label))?
                .call()
        }
        Form::IntegerWithoutDtype => literals::Written::Integer(1).call(None),
        _ if expression_context == ExpressionContext::PivotAggregate => {
            call("polars.element", json!({}))
        }
        _ => column_call(&column.name),
    };
    Ok((root, form.methods()))
}

/// The string a window is written as, which the key reads: a count of rows for an integer of 32 or
/// 64 bits, and a duration for the rest.
fn window_of(key: &Column) -> String {
    if COUNTED_KEYS.contains(&key.label.as_str()) {
        "2i".to_owned()
    } else {
        "2d".to_owned()
    }
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (root, mut methods) = given(
        &spec.receiver,
        spec.form,
        spec.expression_context,
        "as the receiver",
    )?;
    let mut arguments = spec.call.arguments.clone();
    if let Some((key, form)) = &spec.by {
        let (key_start, mut key_methods) =
            given(key, *form, spec.expression_context, "as the key")?;
        if spec.expression_context == ExpressionContext::PivotAggregate {
            // The group's values are all a pivot's aggregate reads, so its key is those values,
            // cast to the dtype of the key.
            let word = DocumentDtype::new(
                from_polars_dtype(&key.dtype),
                dageist_polars_fuzz::asked_policy(),
            )
            .map_err(|error| {
                format!("a document holds no dtype word for {}: {error}", key.label)
            })?;
            key_methods.push(call(
                "Expr.cast",
                json!({ "dtype": dageist_polars_fuzz::doc::dtype(&word.to_string()) }),
            ));
        }
        arguments.insert("by".to_owned(), expression_from(key_start, key_methods));
        let text = spec.window.clone().unwrap_or_else(|| window_of(key));
        arguments.insert("window_size".to_owned(), json!({ "duration": text }));
    }
    methods.push(call(spec.call.method.id(), Value::Object(arguments)));
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    if let Some((key, _)) = &spec.by {
        labels.push(key.label.as_str());
    }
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
                "values": { "columns": [spec.receiver.name] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// What a quick run keeps one key of: a dtype group, as for the receivers, and each integer
/// class that a window counts rows of its own, since the length of a window of a key of one of them
/// is a count of rows and of no other integer class a duration.
pub(super) fn dtype_group_of_key(key: &Column) -> String {
    if COUNTED_KEYS.contains(&key.label.as_str()) {
        key.label.clone()
    } else {
        key.dtype_group()
    }
}

/// Every column as the key of a method of `_by`: at a quick run one of each dtype group, as for
/// the receivers, and each integer class that a window counts rows of, `Int32`, `Int64`, `UInt32`
/// and `UInt64`, beside them.
pub(super) fn keys() -> Choices<Column> {
    World::get().columns("by").one_of_each(
        Scale::of_run(),
        &format!(
            "{DTYPE_GROUP_OF_COLUMN}, and each class of integer a window counts rows of its own"
        ),
        |_, key| dtype_group_of_key(key),
    )
}

/// The `Datetime` dtype of the key, where a cell does not cross the keys.
pub(super) const KEY: &str = "Datetime(us)";

/// One cell of the grids.
#[derive(Default)]
struct Point {
    call: Option<Call>,
    receiver: Option<Column>,
    form: Option<Form>,
    by: Option<Column>,
    by_form: Option<Form>,
    expression_context: Option<ExpressionContext>,
    window: Option<String>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        let call = self.call.clone().ok_or("no call")?;
        let by = if call.method.is_by() {
            Some((
                self.by
                    .clone()
                    .unwrap_or_else(|| World::get().column(KEY).clone()),
                self.by_form.unwrap_or(Form::Column),
            ))
        } else {
            None
        };
        Ok(Spec {
            call,
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            by,
            window: self.window.clone(),
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    question.judge(point.spec().and_then(|spec| case_of(&spec)))
}

/// The grid of every setting of each method that follows a column, over every receiver.
fn settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-settings")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_SETTINGS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(calls("call", false), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every setting of each method of `_by`, over every receiver and a key of one class.
fn by_settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-by-settings")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_SETTINGS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(calls("call", true), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of the keys of each method of `_by`, over every receiver, each with its defaults.
fn keys_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-keys")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_KEYS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(defaults("method", true), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .axis(keys(), |point, key| point.by = Some(key.clone()))
        .axis(Form::axis("by form"), |point, form| {
            point.by_form = Some(*form);
        })
        .judge(|point| judged(point, &question))
}

/// The units a length of a window is written in: those of a duration, and the count of rows.
pub(super) const UNITS: [&str; 12] = [
    "ns", "us", "ms", "s", "m", "h", "d", "w", "mo", "q", "y", "i",
];

/// The amounts at the edges of the units: zero, one, two, and a unit's worth of the finer one below
/// it.
const AMOUNTS: [u64; 6] = [0, 1, 2, 1000, 1_000_000, 106_751];

/// Lengths of more than one amount.
const COMPOUNDS: [&str; 6] = ["1d1h", "2d12h", "1mo1w1d", "1d1ns", "106751d23h", "106752d"];

/// Strings that are no length, or one written with a sign.
const OTHER_STRINGS: [&str; 15] = [
    "", "-", "+", "d", "1", "1x", "1d-1h", "1.5d", "1 d", "1D", "+1d", "-1d", "-1i", "-0d", "+0i",
];

/// The lengths of a window as an axis named `name`.
pub(super) fn lengths(name: &'static str) -> Choices<String> {
    let mut axis = Choices::new(name);
    for unit in UNITS {
        for amount in AMOUNTS {
            let string = format!("{amount}{unit}");
            axis = axis.with(string.clone(), string);
        }
    }
    for string in COMPOUNDS.into_iter().chain(OTHER_STRINGS) {
        axis = axis.with(format!("{string:?}"), string.to_owned());
    }
    axis.leave_out(
        "an amount or a length that overflows an i64 of nanoseconds",
        "the engine refuses a length that Polars cannot add up before it asks, as the grid of the \
         durations holds, and Polars wraps or panics by the build for one: the two compared here \
         are the lengths 106752d and 106751d23h, the edge of it",
    )
}

/// The grid of the length of each method of `_by`'s window, over a key of every class.
fn windows_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-windows")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_WINDOWS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(defaults("method", true), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(keys(), |point, key| point.by = Some(key.clone()))
        .axis(lengths("length"), |point, length| {
            point.window = Some(length.clone());
        })
        .axis(
            Choices::of(
                "receiver",
                [("Int64", World::get().column("Int64").clone())],
            )
            .leave_out(
                "every other class",
                "the length of a window is read of the key and not of the values: the grid of \
                 the keys crosses every receiver",
            ),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(key_forms(), |point, (key, receiver)| {
            point.by_form = Some(*key);
            point.form = Some(*receiver);
        })
        .judge(|point| judged(point, &question))
}

/// How the key of a window is given, with the receiver it follows given in a form that is as many
/// values as the key: a column beside a column, a scalar beside a scalar, the first row beside
/// the first row and a literal beside a literal, a null literal with an explicit dtype and an
/// integer literal without an explicit dtype beside a literal. The length of a window is read of
/// the key and not of the values, and the grid of the keys crosses every form of each with the
/// other.
pub(super) fn key_forms() -> Choices<(Form, Form)> {
    Choices::of(
        "by form",
        [
            ("a column", (Form::Column, Form::Column)),
            ("a scalar", (Form::Scalar, Form::Scalar)),
            ("the first row", (Form::FirstRow, Form::FirstRow)),
            ("a literal", (Form::Literal, Form::Literal)),
            (
                "a null with an explicit dtype",
                (Form::NullWithDtype, Form::Literal),
            ),
            (
                "a dynamic literal",
                (Form::IntegerWithoutDtype, Form::Literal),
            ),
        ],
    )
}

/// The grid of every context, over every receiver and each method that follows one column with its
/// defaults, and with more samples than its window holds.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(defaults_and_set_off("method"), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, over every receiver and each method of `_by` with its defaults, given
/// a key of one class.
fn by_contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-by-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(defaults("method", true), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The axes of the grids on which a class stands, as a column, a literal or a null of it, a key, a
/// pair, an operand or an argument: the grids that cross every class of the world with a method
/// name the class in the label of one of them, such as `receiver`, `other` or `operand`.
pub(super) const CLASS_AXES: [&str; 18] = [
    "receiver",
    "other",
    "operand",
    "by",
    "column",
    "first key",
    "second key",
    "first old",
    "holidays",
    "patterns",
    "replace_with",
    "base",
    "count",
    "index",
    "k",
    "n",
    "value",
    "receiver form",
];

/// The words of the labels of the classes a document can write no literal or null of: those of a
/// list, an array, a struct and a decimal.
const NO_LITERAL: [&str; 5] = ["List(", "Array(", "Struct(", "Decimal(", "empty lists"];

/// The words of the labels of the classes the tables have no class of: Categorical and
/// Enum, and a list or an array of a list, an array or a struct.
const NO_TABLE_CLASS: [&str; 5] = ["Categorical", "Enum", "(List(", "(Array(", "(Struct("];

/// The cells no grid can build for the class of a literal or a null: one line for each axis of
/// [`CLASS_AXES`], as each names the cells where its axis holds a class of the words the reason
/// speaks of. A grid has some of the axes, so every line is shared. `of_a_list` is the reason of
/// the first line, which a grid may word for its own call.
pub(super) fn unbuildable_classes(of_a_list: &'static str) -> Vec<Known<Kind>> {
    CLASS_AXES
        .into_iter()
        .flat_map(|axis| {
            [
                Known::new(
                    Kind::Unbuildable,
                    Pattern::new().contains_one_of(axis, NO_LITERAL),
                    of_a_list,
                )
                .saying("the editor reads no")
                .shared(),
                Known::new(
                    Kind::Unbuildable,
                    Pattern::new().contains_one_of(axis, NO_TABLE_CLASS),
                    "the tables have no class of the dtype, so no literal of it can be made",
                )
                .saying("the tables have no class of the dtype")
                .shared(),
            ]
        })
        .collect()
}

/// The cells no grid can build.
pub(super) fn known_unbuildable() -> Vec<Known<Kind>> {
    let mut known = unbuildable_classes(
        "the editor writes no literal or null of a list, an array or a struct, so none stands \
         as the receiver or as the key of that class, nor one of a class whose dtype a \
         document cannot write",
    );
    known.extend(["receiver", "by"].map(|axis| {
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("context", "pivot aggregate")
                .contains_one_of(axis, NO_CLASS),
            "a pivot's aggregate is given the values of its group cast to the dtype of the \
                 key, and a document holds no word for a dtype such as Categorical or Enum",
        )
        .saying("a document holds no dtype word for")
        .shared()
    }));
    known
}

/// The names of the classes of `Representative::ALL` that `keep` holds, as the grids label them: a
/// class names its column, and the names are those of the unthinned axis of the classes, which a
/// quick run thins and a full run holds whole.
pub(super) fn classes_where(keep: impl Fn(Representative) -> bool) -> Vec<String> {
    Representative::ALL
        .into_iter()
        .filter(|class| keep(*class))
        .map(|class| class.name().to_owned())
        .collect()
}

/// The dtypes a literal is given in the grids, as the unthinned axis of the dtype words holds them:
/// every dtype that a literal can be given, which `none` is not.
pub(super) fn given_dtypes() -> Vec<String> {
    literals::dtype_words()
        .iter()
        .filter(|(_, word)| word.is_some())
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// The axes whose labels write a value with the dtype it is given, as `-128 as Int8`.
pub(super) const DTYPE_AXES: [&str; 7] = [
    "operand", "other", "value", "count", "index", "size", "literal",
];

/// The lines of the cells where a literal is given a dtype that the value does not cast to: one
/// for a grid with an axis of the dtype given, and one for each axis of [`DTYPE_AXES`], as a grid
/// has some of them. `kind` and `reason` are the line's, which each grid words for its call.
pub(super) fn where_a_literal_does_not_cast<K: GridKind>(
    kind: K,
    reason: &'static str,
    said: &[&'static str],
) -> Vec<Known<K>> {
    let given = given_dtypes();
    let typed: Vec<String> = given.iter().map(|dtype| format!(" as {dtype}")).collect();
    std::iter::once(Pattern::new().one_of("dtype", given))
        .chain(
            DTYPE_AXES
                .into_iter()
                .map(|axis| Pattern::new().contains_one_of(axis, typed.clone())),
        )
        .map(|pattern| {
            Known::new(kind, pattern, reason)
                .saying_one_of(said)
                .shared()
        })
        .collect()
}

/// The words of the refusals that the tables record for a numeric string. The tables were measured
/// with the string `1d` for it, so Polars casts what they refuse. The words name the failed
/// conversion, the unpacking of a string as a numeric value and the cast of a string to a Boolean.
pub(super) const STRING_AS_1D: [&str; 3] = [
    "conversion from `str`",
    "cannot unpack series of type `str`",
    "casting from Utf",
];

/// The lines of the committed tables of dtypes and of options that refuse with a message holding
/// one of `words`, each as its fields: the entry, then the parameter, the receiver and the argument
/// for a line of a dtype, or the receiver and the options for a line of an option, and the outcome
/// last. As the reader of each table does (`DtypeLine::parse` and `OptionLine::parse`), a line is
/// split into the count of fields of its table, the last of them the rest of the line, because the
/// message of a refusal can hold the separator. The lines of the dtype table come first, and those
/// of each table are sorted.
pub(super) fn lines_the_tables_refuse(words: &[&str]) -> Vec<Vec<String>> {
    use dageist_catalog::allowed::table::{DtypeLine, OptionLine, Outcome, Tables};

    let refused = |outcome: &Outcome| {
        let said = outcome.to_string();
        said.starts_with("refused ") && words.iter().any(|word| said.contains(word))
    };
    let tables = Tables::committed();
    let mut dtypes: Vec<String> = tables
        .dtypes
        .iter()
        .filter(|(_, outcome)| refused(outcome))
        .map(|((entry, parameter, receiver, argument), outcome)| {
            DtypeLine {
                entry,
                parameter,
                receiver,
                argument,
                outcome: outcome.clone(),
            }
            .render()
        })
        .collect();
    dtypes.sort();
    let mut options: Vec<String> = tables
        .options
        .iter()
        .filter(|(_, outcome)| refused(outcome))
        .map(|((entry, receiver, options), outcome)| {
            OptionLine {
                entry,
                receiver,
                options,
                outcome: outcome.clone(),
            }
            .render()
        })
        .collect();
    options.sort();
    [(dtypes, 5), (options, 4)]
        .into_iter()
        .flat_map(|(lines, count)| lines.into_iter().map(move |line| (line, count)))
        .map(|(line, count)| line.splitn(count, " | ").map(str::to_owned).collect())
        .collect()
}

/// The entries of the lines [`lines_the_tables_refuse`] gives, once each, that `keep` accepts.
pub(super) fn entries_the_tables_refuse(
    words: &[&str],
    keep: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let mut entries: Vec<String> = lines_the_tables_refuse(words)
        .into_iter()
        .filter(|fields| keep(fields))
        .map(|fields| fields[0].clone())
        .collect();
    entries.sort();
    entries.dedup();
    entries
}

/// The dtypes the tables have no class of, which no call is told of.
pub(super) const NO_CLASS: [&str; 2] = ["Categorical", "Enum"];

/// The contexts that read a key, which Polars does not evaluate where the key is a scalar.
pub(super) const KEYS: [&str; 8] = [
    "join_left",
    "sort",
    "sort > over.order_by",
    "select > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
    "aggregate > over.order_by",
    "window",
];

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(
        [
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("receiver", NO_CLASS),
                "the tables have no class for Categorical or Enum, so the walk cannot tell \
                 what a call gives of one or whether it takes it, and does not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("context", KEYS)
                    .one_of("form", ["a scalar", "a literal"]),
                "a key that is wholly a scalar (a literal or the first value of a column) is taken \
                 whole by Polars whatever methods it holds, as a sort key or an order key of a \
                 window, and is not evaluated. The walk refuses a rolling method of such a key by \
                 what it refuses at execution (the limit of a key that is wholly a scalar)",
            ),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars lets an aggregate that gives one value per row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "the first row"),
                "the first row is a scalar on every table that has a row, which Polars broadcasts \
                 to the rows of the others or accepts as a scalar. The walk reads it as a count \
                 the data decide, which is neither a scalar nor the table's rows: stricter by \
                 design",
            )
            .saying_one_of(&[
                "rule values-meet-in-count",
                "neither 1 nor the height of the table, cannot end in",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for \
                 the other rows by the rule filter-predicate-is-boolean, whatever the call is: \
                 Polars accepts the condition as a Boolean, and the call is not why it is refused",
            )
            .saying("rule filter-predicate-is-boolean"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "having"),
                "a rolling method of a literal, or of a scalar, that gives a null where a window \
                 holds too few values is a null whatever its dtype is, which Polars accepts as the \
                 predicate of a `having`, where the walk reads the dtype of what it gives and \
                 refuses a string, a date or a time, as it does a null kept through a fill (#257)",
            )
            .saying("rule having-casts-to-boolean"),
        ]
        .map(Known::shared),
    );
    known.extend(known_data());
    known.extend(known_polars());
    known
}

/// What the walk says apart from Polars of a key that is no column of a known class, which only the
/// grid of the lengths of a window gives.
fn known_windows() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("by form", "a dynamic literal"),
            "an integer literal without an explicit dtype is a key whose dtype the walk leaves not \
             known, where Polars casts it to Int32, which a window written in `i` is read of: the \
             walk cannot tell the type of window such a key is given, as it can of a key that is a \
             column of a known class (#374)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("by form", "a null with an explicit dtype")
                .one_of("by", ["Duration(us)", "Time"]),
            "Polars reads a window of a duration beside a null of Duration or of Time, which it \
             takes for a temporal key, and does not read the dtype of a key that holds no value \
             but a null, where the tables take the null as a column of that dtype and refuse it, \
             as they refuse a column of it (#228)",
        )
        .saying("`by` argument of dtype"),
    ]
}

/// What the data decide, which the walk does not read.
fn known_data() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("form", "the first row")
                .one_of("by form", ["a literal", "a scalar"]),
            "the first row is one value on a table that has a row and is empty on one that has \
             not, where a key of a scalar is a scalar on both. Polars accepts the two as it \
             accepts the same count. The walk reads the first row as a count the data decide, \
             which is neither the key's scalar nor the values' count, and refuses it beside the \
             key: stricter by design",
        )
        .saying("rule rolling-key-matches-the-values"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "pivot aggregate")
                .is("form", "the first row"),
            "a pivot's aggregate takes the key of a window, the group's own values, beside the \
             first row of them, where Polars refuses the same beside a column of a table and in an \
             aggregation of a group by for the lengths of the two: it evaluates the two as the \
             values of each group and does not truncate the key; the walk reads the first row as \
             the count the data decide, which is not the key's count: stricter by design",
        )
        .saying("rule rolling-key-matches-the-values"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "pivot aggregate")
                .one_of("method", ["Expr.rolling_rank", "Expr.rolling_rank_by"]),
            "Polars gives the ranks of a group in which no window holds enough values as another \
             dtype than the ranks of a group in which one does, and cannot gather them into the \
             lists of a pivot, which panics where the rows leave such a group beside one that \
             does, and the tables measured rows that do; the rows decide it and the walk reads \
             none: stricter by design",
        )
        .saying("cannot build list with different dtypes"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.rolling_rank_by").one_of(
                "context",
                [
                    "aggregate",
                    "aggregate > condition.value",
                    "window",
                    "window that joins",
                ],
            ),
            "Polars gives the ranks of a group whose key holds a null as another dtype than the \
             ranks of the groups that hold no null, and cannot gather them into lists, where the \
             world's key holds a null; the rows decide it and the walk reads none",
        )
        .saying("cannot build list with different dtypes"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().starts("call", "Expr.rolling_rank window_size 0"),
            "the rank of a window of zero values panics in Polars' kernel of values that hold a \
             null, at execution, and the world's values hold one; the rows decide it, and the \
             worker reports the panic and is replaced",
        )
        .saying("index out of bounds"),
    ]
    .map(Known::shared)
    .into()
}

/// What the walk leaves to the issues that name it, and what is stricter by design.
fn known_polars() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts("call", "Expr.rolling_quantile"),
            "Polars refuses a quantile outside 0 to 1 as it builds the step, and the walk reads no \
             literal value of a quantile (#224)",
        )
        .saying("`quantile` should be between"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of(
                "call",
                [" min_samples ", " window_size ", " ddof ", " seed "],
            ),
            "the catalogue holds an integer literal to the range the parameter of Python's binding \
             takes, a count of values, of samples or of the deviation's divisor, negative or out \
             of the range of its unsigned integer, and refuses one outside it when it builds the \
             step, as Python does; the walk reads no such value (#259), and refuses only a \
             negative seed, by the rule seed-is-unsigned",
        )
        .saying("takes an integer `"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "receiver",
                [
                    "Date",
                    "Datetime(ms)",
                    "Datetime(ns)",
                    "Datetime(us)",
                    "Datetime(ms, UTC)",
                    "Datetime(ns, UTC)",
                    "Datetime(us, UTC)",
                    "Time",
                    "Float16",
                    "Null",
                    "String",
                ],
            ),
            "Polars 2.2.0 resolves the mean, the median, a quantile, the standard deviation and \
             the variance of the values in a window as the dtype of what they follow, or, of a \
             Date, as a Datetime, at schema resolution, and executes the standard deviation and \
             the variance of a Date, a Datetime and a Time, and each of the five of a narrow \
             float, of strings and of nulls, as Float64, so that its schema and its rows disagree, \
             which the walk reports as the refusal at execution, as it does where Polars resolves \
             a schema of another dtype than the rows give: stricter by design; a build of its main \
             branch has fixed all but the nulls (a Polars bug candidate, #292)",
        )
        .saying("and the rows give Float"),
    ]
    .map(Known::shared)
    .into()
}

#[test]
fn every_setting_of_a_rolling_method_is_what_polars_says() {
    settings_grid().assert_agree(&known(), 281_000);
}

#[test]
fn every_setting_of_a_rolling_method_of_a_key_is_what_polars_says() {
    by_settings_grid().assert_agree(&known(), 145_000);
}

#[test]
fn every_key_of_a_rolling_method_is_what_polars_says() {
    keys_grid().assert_agree(&known(), 613_000);
}

#[test]
fn every_length_of_a_window_is_what_polars_says_of_a_key_of_every_class() {
    let mut known = known();
    known.extend(known_windows());
    windows_grid().assert_agree(&known, 200_000);
}

#[test]
fn a_rolling_method_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 109_000);
}

#[test]
fn a_rolling_method_of_a_key_is_what_polars_says_in_every_context() {
    by_contexts_grid().assert_agree(&known(), 89_000);
}
