//! The rolling window methods of `Expr` held to Polars over grids, both ways.
//!
//! A rolling method takes a statistic of the values in a window that slides along a column: the
//! last `window_size` values, or, for a method of `_by`, the values of the rows that lie within a
//! duration of the row's own key. The methods are the catalogue's entries whose names start with
//! `Expr.rolling_`, and, until an entry is catalogued, the items of the left-out list that wait for
//! one: a method that has no entry is an unbuildable cell, so that a grid fails for it.
//!
//! What the grids cross:
//!
//! - the receiver: a column of every class and dtype of the world, lists, arrays and structs
//!   included, and how it is given: the column, one value of it, its first row, which runs on a
//!   table of no rows and has no null among its values, and a literal of the class;
//! - for the methods of `_by`, the key: a column of every class and dtype of the world, given the
//!   same four ways, and a window written as the key reads it, `2i` for a whole number and `2d` for
//!   a date or a moment;
//! - each parameter of each method, one at a time, from the axes the catalogue and the framework
//!   give: a flag set each way, every word of a choice, a whole number at every edge of every class
//!   of whole numbers, and a number with a fraction at every edge of every class of floats; the
//!   window and the least number of samples are crossed in pairs besides;
//! - the length of the window of a method of `_by`: every unit Polars reads, in amounts at their
//!   edges, with the forms that are no duration, against a key of every class;
//! - every place an expression stands: those of the tables, a window that does not join and one
//!   that does, and, for the methods that follow one column, a pivot's aggregate.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of none, as the tables
//! count a combination. A cell is agreed on where the walk and Polars both allow it with the dtype
//! Polars gives at each place of it, or both refuse it, and the dtype of the schema is compared even
//! where the rows then fail.
//!
//! What the axes leave out, and why:
//!
//! - `weights` is in Python's signature and is not offered, since a step has no kind for a list of
//!   numbers: no setting of it is given;
//! - a window of more than 70,000 values: Polars reserves a buffer of the width of the window for
//!   the median, a quantile and a rank, so a width of millions asks it for memory, which the
//!   worker's settings bound and no grid asks;
//! - a number with a fraction typed into the share of a quantile is given as a float only, which
//!   a whole number typed there is the number it names;
//! - the settings are crossed with the key of a `_by` method of one class, the moment `Datetime(us)`:
//!   a setting reads no dtype of the key, which the grid of the keys holds, each method with its
//!   defaults;
//! - the grids of every place cross each method with its defaults, and a pivot's aggregate, which
//!   reads the values of its group only, is crossed with the methods that follow one column;
//! - `Expr.rolling` groups by a window, which is #243, and `Expr.rolling_map` takes a Python
//!   function.

use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Entry, Reason as LeftOutReason};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{call, chain, column, column_call, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::df;
use serde_json::{Map, Value, json};

/// The most values a window is given: Polars reserves a buffer of this many for the median, a
/// quantile and a rank, so a width of millions asks it for memory.
const MOST_WINDOW: i64 = 70_000;

/// A rolling method: an entry, or the word that it waits for one.
#[derive(Debug, Clone)]
enum Method {
    Entry(&'static Entry),
    NotCatalogued(&'static str),
}

impl Method {
    fn id(&self) -> &'static str {
        match self {
            Self::Entry(entry) => entry.id().as_str(),
            Self::NotCatalogued(id) => id,
        }
    }

    /// Whether it reads the window as a duration of a key.
    fn is_by(&self) -> bool {
        self.id().ends_with("_by")
    }
}

/// The methods of one kind, as an axis named `name`: every entry that starts `Expr.rolling_`, and
/// every item of the left-out list that waits for one.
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
        let method = Method::Entry(entry);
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
                let method = Method::NotCatalogued(id);
                if method.is_by() == by {
                    axis.with(id, method)
                } else {
                    axis.leave_out(id, other)
                }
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

/// The classes of whole numbers a window of a count of rows is read of.
const COUNTED_KEYS: [&str; 4] = ["Int32", "Int64", "UInt32", "UInt64"];

/// The settings of the parameters of `entry`, one at a time, as calls, and the settings left out
/// with why.
fn settings_of(method: &Method) -> (Vec<(String, Call)>, Vec<(String, &'static str)>) {
    let Method::Entry(entry) = method else {
        return (Vec::new(), Vec::new());
    };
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
                "weights is in Python's signature and is not offered: a step has no kind for a \
                 list of numbers",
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
        .is_none_or(|width| width.abs() <= MOST_WINDOW)
}

/// The window and the least number of samples crossed, for each method that follows a column:
/// both at the numbers that sit either side of each other.
const PAIRS: [i64; 5] = [0, 1, 2, 3, 5];

/// The calls of every method of one kind, as an axis named `name`: its defaults and each parameter
/// set one at a time; for a method that follows a column, the window and the least number of
/// samples in pairs besides.
fn calls(name: &'static str, by: bool) -> Choices<Call> {
    let mut axis = Choices::new(name);
    for (_, method) in methods("method", by).iter() {
        match method {
            Method::NotCatalogued(id) => {
                axis = axis.with(
                    *id,
                    Call {
                        method: method.clone(),
                        arguments: Map::new(),
                    },
                );
            }
            Method::Entry(_) => {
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
        }
    }
    axis
}

/// The call of a method that follows a column, given a window of `window` values and a least
/// number of `samples`.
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
    let Method::Entry(entry) = method else {
        return Map::new();
    };
    let mut arguments = Map::new();
    for parameter in entry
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

/// The calls of every method of one kind with their defaults, as an axis named `name`.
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

/// How a column is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The column.
    Column,
    /// The first value of the column, which a table of no rows gives a null for.
    OneValue,
    /// The first row of the column: no null of it, and no value of a table of no rows, so that it
    /// runs on both tables where the column holds a null.
    FirstRow,
    /// A literal of the class of the column.
    Literal,
}

impl Form {
    fn axis(name: &'static str) -> Choices<Self> {
        Choices::of(
            name,
            [
                ("a column", Self::Column),
                ("one value", Self::OneValue),
                ("the first row", Self::FirstRow),
                ("a literal", Self::Literal),
            ],
        )
    }

    fn links(self) -> Vec<Value> {
        match self {
            Self::Column | Self::Literal => Vec::new(),
            Self::OneValue => vec![call("Expr.first", json!({}))],
            Self::FirstRow => vec![call(
                "Expr.head",
                json!({ "n": dageist_polars_fuzz::doc::whole(1) }),
            )],
        }
    }
}

/// Where the expression stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stand {
    /// A place of the tables.
    Context(Context),
    /// A window over the groups of a column, which gives a value for each row.
    Window,
    /// A window that joins the values of each group into a list.
    WindowThatJoins,
    /// A pivot's aggregate, which is evaluated on the values of each group.
    PivotAggregate,
}

fn select() -> Stand {
    Stand::Context(Context::step(Outer::Select))
}

impl Stand {
    /// Every place of the tables, a window that does not join and one that does, and, where the
    /// method follows one column, a pivot's aggregate.
    fn axis(name: &'static str, pivot: bool) -> Choices<Self> {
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
                    "a pivot's aggregate starts from element(), which the grid gives the call \
                     that ends it and no window or condition around it: the places that read a \
                     key or a condition are held at the other places",
                ),
                _ => axis.with(context.name(), Self::Context(context)),
            };
        }
        axis = axis
            .with("window", Self::Window)
            .with("window that joins", Self::WindowThatJoins);
        if pivot {
            axis.with("pivot aggregate", Self::PivotAggregate)
        } else {
            axis.leave_out(
                "pivot aggregate",
                "a pivot's aggregate reads the values of its group only, so it has no column to \
                 give a method of `_by` as its key",
            )
        }
    }

    /// A select, and every other place left out for `reason`.
    fn select_only(reason: &'static str) -> Choices<Self> {
        let mut axis = Choices::of("place", [("select", select())]);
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
const SELECT_ONLY_SETTINGS: &str = "every setting is crossed in a select only; the grids of every \
     place cross each method with its defaults at each place";
const SELECT_ONLY_KEYS: &str = "every key is crossed in a select only; the grids of every place \
     cross each method with a key of one class at each place";
const SELECT_ONLY_WINDOWS: &str = "every length of a window is crossed in a select only: a place \
     does not read a duration differently";

/// What a cell asks: one call of a rolling method, at a place.
#[derive(Debug, Clone)]
struct Spec {
    call: Call,
    receiver: Column,
    form: Form,
    /// The key of a method of `_by`, and how it is given.
    by: Option<(Column, Form)>,
    /// The text the window of a method of `_by` is written as, where the cell says: the key's own.
    window: Option<String>,
    stand: Stand,
}

/// The start of an expression that reads `column` as `form` gives it, with the links after it.
fn given(
    column: &Column,
    form: Form,
    stand: Stand,
    what: &str,
) -> Result<(Value, Vec<Value>), String> {
    let start = match form {
        Form::Literal => {
            let class = column
                .class
                .ok_or("the tables have no class of the dtype")?;
            literals::one_of(class)
                .ok_or_else(|| {
                    format!("the editor types in no literal of {} {what}", column.label)
                })?
                .call()
        }
        _ if stand == Stand::PivotAggregate => call("polars.element", json!({})),
        _ => column_call(&column.name),
    };
    Ok((start, form.links()))
}

/// The text a window is written as, which the key reads: a count of rows for a whole number of 32
/// or 64 bits, and a length of time for the rest.
fn window_of(key: &Column) -> String {
    if COUNTED_KEYS.contains(&key.label.as_str()) {
        "2i".to_owned()
    } else {
        "2d".to_owned()
    }
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (start, mut links) = given(&spec.receiver, spec.form, spec.stand, "as the receiver")?;
    let mut arguments = spec.call.arguments.clone();
    if let Some((key, form)) = &spec.by {
        let (key_start, key_links) = given(key, *form, spec.stand, "as the key")?;
        arguments.insert("by".to_owned(), chain(key_start, key_links));
        let text = spec.window.clone().unwrap_or_else(|| window_of(key));
        arguments.insert("window_size".to_owned(), json!({ "duration": text }));
    }
    links.push(call(spec.call.method.id(), Value::Object(arguments)));
    Ok(chain(start, links))
}

/// The case of the cell: the expression at its place, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    if let Method::NotCatalogued(id) = &spec.call.method {
        return Err(format!("the catalogue holds no entry for {id} yet"));
    }
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    if let Some((key, _)) = &spec.by {
        labels.push(key.label.as_str());
    }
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
        .at(Depth::Rows)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

fn receivers() -> Choices<Column> {
    World::get().columns("receiver")
}

fn keys() -> Choices<Column> {
    World::get().columns("by")
}

/// The moment a key is, where a cell does not cross the keys.
const KEY: &str = "Datetime(us)";

/// One cell of the grids.
#[derive(Default)]
struct Point {
    call: Option<Call>,
    receiver: Option<Column>,
    form: Option<Form>,
    by: Option<Column>,
    by_form: Option<Form>,
    stand: Option<Stand>,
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
            stand: self.stand.unwrap_or_else(select),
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
        .axis(Stand::select_only(SELECT_ONLY_SETTINGS), |point, stand| {
            point.stand = Some(*stand);
        })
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
        .axis(Stand::select_only(SELECT_ONLY_SETTINGS), |point, stand| {
            point.stand = Some(*stand);
        })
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
        .axis(Stand::select_only(SELECT_ONLY_KEYS), |point, stand| {
            point.stand = Some(*stand);
        })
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
const UNITS: [&str; 12] = [
    "ns", "us", "ms", "s", "m", "h", "d", "w", "mo", "q", "y", "i",
];

/// The amounts at the edges of the units: nothing, one, two, and a unit's worth of the finer one
/// below it.
const AMOUNTS: [u64; 6] = [0, 1, 2, 1000, 1_000_000, 106_751];

/// Lengths of more than one amount.
const COMPOUNDS: [&str; 6] = ["1d1h", "2d12h", "1mo1w1d", "1d1ns", "106751d23h", "106752d"];

/// Texts that are no length, or one written with a sign.
const OTHER_TEXTS: [&str; 15] = [
    "", "-", "+", "d", "1", "1x", "1d-1h", "1.5d", "1 d", "1D", "+1d", "-1d", "-1i", "-0d", "+0i",
];

/// The lengths of a window as an axis named `name`.
fn lengths(name: &'static str) -> Choices<String> {
    let mut axis = Choices::new(name);
    for unit in UNITS {
        for amount in AMOUNTS {
            let text = format!("{amount}{unit}");
            axis = axis.with(text.clone(), text);
        }
    }
    for text in COMPOUNDS.into_iter().chain(OTHER_TEXTS) {
        axis = axis.with(format!("{text:?}"), text.to_owned());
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
        .axis(Stand::select_only(SELECT_ONLY_WINDOWS), |point, stand| {
            point.stand = Some(*stand);
        })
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
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "one value, the first row and a literal",
                "the length of a window is read of the key and not of the values: the grid of \
                 the keys crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The grid of every place, over every receiver and each method that follows one column with its
/// defaults.
fn places_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-places")
        .axis(Stand::axis("place", true), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(defaults("method", false), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every place, over every receiver and each method of `_by` with its defaults, given a
/// key of one class.
fn by_places_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("rolling-by-places")
        .axis(Stand::axis("place", false), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(defaults("method", true), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    Vec::new()
}

#[test]
fn every_setting_of_a_rolling_method_is_what_polars_says() {
    settings_grid().assert_agree(&known(), 1);
}

#[test]
fn every_setting_of_a_rolling_method_of_a_key_is_what_polars_says() {
    by_settings_grid().assert_agree(&known(), 1);
}

#[test]
fn every_key_of_a_rolling_method_is_what_polars_says() {
    keys_grid().assert_agree(&known(), 1);
}

#[test]
fn every_length_of_a_window_is_what_polars_says_of_a_key_of_every_class() {
    windows_grid().assert_agree(&known(), 1);
}

#[test]
fn a_rolling_method_is_what_polars_says_in_every_place() {
    places_grid().assert_agree(&known(), 1);
}

#[test]
fn a_rolling_method_of_a_key_is_what_polars_says_in_every_place() {
    by_places_grid().assert_agree(&known(), 1);
}
