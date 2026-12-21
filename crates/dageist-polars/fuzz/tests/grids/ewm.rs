//! The grids of this file hold the exponentially weighted methods of `Expr` to Polars. They check
//! that the walk and Polars both allow or both refuse the step of each cell.
//!
//! An exponentially weighted method takes a statistic of the values before each row, each weighted
//! by how long ago it came. The methods are the catalogue's entries whose names begin with
//! `Expr.ewm_`: four that weigh by the rows, `ewm_mean`, `ewm_sum`, `ewm_std` and `ewm_var`, and
//! two that weigh by the time between the rows of a key, `ewm_mean_by` and `ewm_sum_by`. A method
//! that the left-out list still waits to catalogue fails the grids as they are built, so that none
//! is missed.
//!
//! The four methods over the rows are given their decay by one of `com`, `span`, `half_life` and
//! `alpha`, as Python's `_prepare_alpha` reads them: exactly one of the four is given, each in the
//! range its formula takes, and Python turns it into `alpha` before Polars is asked. Its refusals
//! are the grids' own to judge, since Polars never meets them.
//!
//! What the grids cross:
//!
//! - the receiver: a column of every class and dtype of the world, lists, arrays and structs
//!   included, and how it is given: the column, one value of it, its first row, which runs on a
//!   table of no rows and has no null among its values, and a literal of the class;
//! - the decay of a method over the rows: no decay given, each of the four given each of the floats
//!   the framework gives at its edges, the numbers beside the bounds of each range and every pair
//!   of the four, and all four given;
//! - the other parameters of a method over the rows, one at a time: a Boolean set each way and an
//!   integer at every edge of every integer class;
//! - for the methods of `_by`, the key: a column of every class and dtype of the world, given the
//!   same four ways, with a half-life of a day;
//! - the half-life of a method of `_by`: every unit Polars reads, in amounts at their edges, with
//!   the forms that are no duration, against a key of every class;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate.
//!
//! Polars is asked as a step, on a table of three rows and on an empty table, as the tables count a
//! combination. A cell is agreed on where the walk and Polars both allow it with the dtype Polars
//! gives in each context of it, or both refuse it, and the dtype of the schema is compared even
//! where execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - the decay is crossed with a select only, and the other settings too: a context does not read a
//!   setting differently, and the grids of every context cross each method with its defaults;
//! - the numbers NaN and the infinities are not given as a decay: a document writes a number as
//!   JSON, which holds neither;
//! - the settings are crossed with a decay of `com` of one half, which every range takes, so that
//!   the one parameter a cell varies is the only one that differs from cell to cell;
//! - the half-lives of a method of `_by` are crossed with a receiver of `Int64` only: the half-life
//!   is read of the key and not of the values, and the grid of the keys crosses every receiver.

use dageist_catalog::{Entry, Reason as LeftOutReason};
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::df;
use serde_json::{Map, Value, json};

use super::rolling::{
    ExpressionContext, Form, KEY, KEYS, NO_CLASS, SELECT_ONLY_KEYS, SELECT_ONLY_WINDOWS, given,
    key_forms, keys, known_unbuildable, lengths,
};

/// An exponentially weighted method: an entry of the catalogue.
#[derive(Debug, Clone)]
struct Method(&'static Entry);

impl Method {
    fn id(&self) -> &'static str {
        self.0.id().as_str()
    }

    /// Whether it weighs by the time between the rows of a key.
    fn is_by(&self) -> bool {
        self.id().ends_with("_by")
    }
}

/// The methods over the rows, or those of `_by` where `by`, as an axis named `name`: every entry
/// that begins `Expr.ewm_`.
fn methods(name: &'static str, by: bool) -> Choices<Method> {
    let mut axis = Choices::new(name);
    let other = if by {
        "it weighs by the rows, which the other grids of the file hold"
    } else {
        "it weighs by the time between the rows of a key, which the other grids of the file hold"
    };
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.id().as_str().starts_with("Expr.ewm_"))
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
        .filter(|item| item.id().starts_with("Expr.ewm_"))
    {
        let id = item.id();
        axis = match item.reason() {
            LeftOutReason::NotYetCatalogued => {
                panic!("{id} waits to be catalogued: catalogue it, so that these grids hold it")
            }
            LeftOutReason::TakesPythonFunction => axis.leave_out(id, "it takes a Python function"),
            _ => axis.leave_out(id, "the catalogue never offers it"),
        };
    }
    axis
}

/// The four ways Python's `_prepare_alpha` is given a decay, and the bounds of the range each is
/// read in: the lower bound, which one reads as it does, and for `alpha` an upper bound too. The
/// grids hold the catalogue to these, which are Python's own and not the catalogue's.
const WAYS: [(&str, f64, Option<f64>); 4] = [
    ("com", 0.0, None),
    ("span", 1.0, None),
    ("half_life", 0.0, None),
    ("alpha", 0.0, Some(1.0)),
];

/// The decay a call is given: the numbers of the parameters of `WAYS` it holds, in the order of
/// `WAYS`.
#[derive(Debug, Clone, Default)]
struct Decays {
    given: Vec<(&'static str, f64)>,
    /// Whether the number is one that sits beside a bound of the range of its way.
    beside: bool,
}

impl Decays {
    fn one(way: &'static str, number: f64, beside: bool) -> Self {
        Self {
            given: vec![(way, number)],
            beside,
        }
    }

    /// What a quick run keeps one of: none given, a pair or all four given, each way a number is
    /// given as with the side of its range it falls on, that number being beside a bound or not,
    /// and a negative zero apart.
    fn kind(&self) -> String {
        match self.given.as_slice() {
            [] => "none given".to_owned(),
            [(way, number)] => {
                let (_, lower, upper) = WAYS
                    .iter()
                    .find(|(name, ..)| name == way)
                    .expect("a way of giving a decay");
                let side = if *number < *lower {
                    "below the range"
                } else if number == lower {
                    "at its lower bound"
                } else if upper.is_some_and(|upper| *number > upper) {
                    "above the range"
                } else if *upper == Some(*number) {
                    "at its upper bound"
                } else {
                    "inside the range"
                };
                format!(
                    "{way} {side}{}{}",
                    if self.beside { " beside a bound" } else { "" },
                    if number.is_sign_negative() && *number == 0.0 {
                        " as a negative zero"
                    } else {
                        ""
                    }
                )
            }
            many => format!(
                "{} given",
                many.iter()
                    .map(|(way, _)| *way)
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
        }
    }

    fn arguments(&self) -> Vec<(&'static str, Value)> {
        self.given
            .iter()
            .map(|(way, number)| (*way, json!({ "float": number })))
            .collect()
    }
}

/// The decay of a method over the rows as an axis named `name`: no decay given, each way given each
/// float at the edges the framework gives, and the numbers right beside the bounds
/// of its range, every pair of the ways with the number 1.0, which every range takes, and all four.
fn decays(name: &'static str) -> Choices<Decays> {
    let mut axis = Choices::new(name).with("none given", Decays::default());
    let mut seen = std::collections::BTreeSet::new();
    for (way, lower, upper) in WAYS {
        for (_, written) in literals::edge_floats().iter() {
            let Written::Float(number) = written else {
                panic!("an edge of the floats is a number with a fraction");
            };
            if seen.insert((way, number.to_bits())) {
                axis = axis.with(
                    format!("{way} {number:?}"),
                    Decays::one(way, *number, false),
                );
            }
        }
        for bound in [Some(lower), upper].into_iter().flatten() {
            for number in [bound.next_down(), bound, bound.next_up()] {
                if seen.insert((way, number.to_bits())) {
                    axis = axis.with(format!("{way} {number:?}"), Decays::one(way, number, true));
                }
            }
        }
    }
    for (at, (first, ..)) in WAYS.iter().enumerate() {
        for (second, ..) in &WAYS[at + 1..] {
            axis = axis.with(
                format!("{first} and {second}"),
                Decays {
                    given: vec![(first, 1.0), (second, 1.0)],
                    beside: false,
                },
            );
        }
    }
    axis = axis.with(
        "com, span, half_life and alpha",
        Decays {
            given: WAYS.iter().map(|(way, ..)| (*way, 1.0)).collect(),
            beside: false,
        },
    );
    axis.one_of_each(
        Scale::of_run(),
        "side of a range that a number falls on for each way, with the numbers beside the bounds, a \
         negative zero, each pair and the four apart",
        |_, decays| decays.kind(),
    )
}

/// What a call is given by default: the decay of a half.
fn default_decay() -> Decays {
    Decays::one("com", 0.5, false)
}

/// A call of a method: the arguments each parameter that is neither the decay nor the key nor the
/// half-life of a method of `_by` is given.
#[derive(Debug, Clone)]
struct Call {
    method: Method,
    arguments: Map<String, Value>,
}

/// The settings of a method as calls, and those left out with why.
type Settings = (Vec<(String, Call)>, Vec<(String, &'static str)>);

fn settings_of(method: &Method) -> Settings {
    let entry = method.0;
    let mut calls: Vec<(String, Call)> = Vec::new();
    let settings = axes::settings(entry, None).expect("a method of parameters a grid can give");
    for setting in settings {
        if WAYS
            .iter()
            .any(|(way, ..)| setting.label.starts_with(&format!("{way} ")))
        {
            continue;
        }
        let mut arguments = setting
            .arguments
            .as_object()
            .cloned()
            .expect("the arguments of a call");
        for (way, ..) in WAYS {
            arguments.remove(way);
        }
        arguments.remove("by");
        if method.is_by() {
            arguments.remove("half_life");
        }
        calls.push((
            format!("{} {}", method.id(), setting.label),
            Call {
                method: method.clone(),
                arguments,
            },
        ));
    }
    (calls, Vec::new())
}

/// The calls of every method over the rows, or of `_by` where `by`, as an axis named `name`: its
/// defaults and each parameter set one at a time.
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
    }
    axis
}

/// The calls of every method over the rows, or of `_by` where `by`, with their defaults, as an axis
/// named `name`.
fn defaults(name: &'static str, by: bool) -> Choices<Call> {
    let mut axis = Choices::new(name);
    for (id, method) in methods("method", by).iter() {
        axis = axis.with(
            id,
            Call {
                method: method.clone(),
                arguments: Map::new(),
            },
        );
    }
    axis
}

/// What a cell asks: one call of an exponentially weighted method, in a context.
#[derive(Debug, Clone)]
struct Spec {
    call: Call,
    decays: Decays,
    receiver: Column,
    form: Form,
    /// The key of a method of `_by`, and how it is given.
    by: Option<(Column, Form)>,
    /// The duration string the half-life of a method of `_by` is written as.
    half_life: String,
    expression_context: ExpressionContext,
}

/// The half-life a method of `_by` is given where a cell does not vary it.
const HALF_LIFE: &str = "1d";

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
        arguments.insert(
            "half_life".to_owned(),
            json!({ "duration": spec.half_life }),
        );
    } else {
        for (way, argument) in spec.decays.arguments() {
            arguments.insert(way.to_owned(), argument);
        }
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

/// One cell of the grids.
#[derive(Default)]
struct Point {
    call: Option<Call>,
    decays: Option<Decays>,
    receiver: Option<Column>,
    form: Option<Form>,
    by: Option<Column>,
    by_form: Option<Form>,
    expression_context: Option<ExpressionContext>,
    half_life: Option<String>,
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
            decays: self.decays.clone().unwrap_or_else(default_decay),
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            by,
            half_life: self
                .half_life
                .clone()
                .unwrap_or_else(|| HALF_LIFE.to_owned()),
            expression_context: self
                .expression_context
                .unwrap_or_else(super::rolling::select),
        })
    }
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    question.judge(point.spec().and_then(|spec| case_of(&spec)))
}

/// Why the grids that cross the decay and the settings stand in a select only.
const SELECT_ONLY_SETTINGS: &str = "every setting is crossed in a select only: a context does not \
     read a setting differently, except that Polars may not evaluate a call in a context, and the \
     refusals of the decay are Python's, whatever the context; the grids of every context cross \
     each method with its defaults";

/// The grid of the decay of each method over the rows, over every receiver.
fn decays_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("ewm-decays")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_SETTINGS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(defaults("method", false), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(decays("decay"), |point, decays| {
            point.decays = Some(decays.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every setting of each method over the rows, over every receiver.
fn settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("ewm-settings")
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

/// The grid of the keys of each method of `_by`, over every receiver, each with its half-life.
fn keys_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("ewm-keys")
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

/// The grid of the half-life of each method of `_by`, over a key of every class.
fn half_lives_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("ewm-half-lives")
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
        .axis(lengths("half-life"), |point, length| {
            point.half_life = Some(length.clone());
        })
        .axis(
            Choices::of(
                "receiver",
                [("Int64", World::get().column("Int64").clone())],
            )
            .leave_out(
                "every other class",
                "the half-life is read of the key and not of the values: the grid of the keys \
                 crosses every receiver",
            ),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(key_forms(), |point, (key, receiver)| {
            point.by_form = Some(*key);
            point.form = Some(*receiver);
        })
        .judge(|point| judged(point, &question))
}

/// The grid of every context, over every receiver and each method over the rows with its defaults.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("ewm-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(defaults("method", false), |point, call| {
            point.call = Some(call.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis("form"), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, over every receiver and each method of `_by` with its half-life,
/// given a key of one class.
fn by_contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("ewm-by-contexts")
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

/// The receivers whose result Polars 2.2.0 gives one dtype at schema resolution and another at
/// execution, which the walk reports as the refusal at execution.
const SCHEMA_DIFFERS_FROM_EXECUTION: [&str; 11] = [
    "Date",
    "Datetime(ms)",
    "Datetime(ns)",
    "Datetime(us)",
    "Datetime(ms, UTC)",
    "Datetime(ns, UTC)",
    "Datetime(us, UTC)",
    "Duration(us)",
    "Time",
    "Null",
    "String",
];

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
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
                Kind::BuildRefusesOnly,
                Pattern::new().one_of("receiver", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk stops at the \
                 receiver as one it cannot tell and does not reach a refusal of the call that does \
                 not read the receiver, which the build gives in Python's words (#237)",
            )
            .saying("the catalogue refuses to build the step"),
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().contains_one_of("call", [" min_samples "]),
                "the catalogue holds an integer literal to the range the parameter of Python's \
                 binding takes, a negative count of samples or one past the width of its unsigned \
                 integer, and refuses one outside it when it builds the step, as Python does; the \
                 walk reads no value of a literal (#259)",
            )
            .saying("takes an integer `")
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of("receiver", SCHEMA_DIFFERS_FROM_EXECUTION),
                "Polars 2.2.0 resolves the mean and the sum of a date, a datetime, a time, a \
                 duration, a string and nulls, and the standard deviation and the variance of all \
                 but a duration, to the dtype of what they follow at schema resolution and \
                 executes them as floats of 64 bits, so that its schema and its result disagree, \
                 which the walk reports as the refusal at execution, as it does where Polars \
                 resolves a schema of another dtype than execution gives: stricter by design (a \
                 Polars bug candidate, #292)",
            )
            .saying("and the rows give Float"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.ewm_std", "Expr.ewm_var"])
                    .is("receiver", "Duration(us)")
                    .one_of(
                        "context",
                        [
                            "join_left",
                            "sort",
                            "sort > condition.value",
                            "sort > over.order_by",
                            "sort > over.partition_by",
                        ],
                    ),
                "Polars does not resolve the dtype of what a sort key or a join key follows, so it \
                 sorts by the standard deviation or the variance of a duration, which it \
                 refuses as a value of a select, where the walk refuses it by the tables: stricter \
                 by design",
            )
            .saying("is not supported for `duration"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("context", KEYS)
                    .one_of("form", ["one value", "a literal"]),
                "a key that is wholly a scalar, a literal or the one value of a column, is taken \
                 whole by Polars whatever calls it holds, as a sort key or an order key of a \
                 window, and is not evaluated: the walk refuses an exponentially weighted method of \
                 such a key by what it refuses when it is run (the limit of a key that is wholly \
                 one value)",
            ),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars lets an aggregate that gives a value for each row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "the first row"),
                "the first row is a scalar on every table that has a row, which Polars meets with \
                 each of the rows of the others or takes as a scalar, and the walk reads it as a \
                 count the data decide, which is neither a scalar nor the table's rows: stricter \
                 by design",
            )
            .saying_one_of(&[
                "rule values-meet-in-count",
                "neither 1 nor the height of the table, cannot end in",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.ewm_mean_by", "Expr.ewm_sum_by"])
                    .is("context", "pivot aggregate")
                    .is("receiver", "Float16")
                    .one_of("form", ["a column", "the first row"]),
                "a pivot's aggregate is given the values of its group as the key, cast to the dtype \
                 of the key, whose count the data decide: the walk refuses by the row the tables \
                 measured, in which the key and the values of a group differ in length, where \
                 Polars takes the key beside the values of the world's table; the rows decide it \
                 and the walk reads no row",
            )
            .saying("have different lengths"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().is("by form", "an open number"),
                "an integer literal without an explicit dtype is a key whose dtype the walk leaves \
                 not known, so it cannot tell what a half-life is read of it, where Polars infers \
                 it as Int32 (#227)",
            )
            .saying("the dtype of an argument of"),
        ]
        .map(Known::shared),
    );
    known
}

#[test]
fn every_decay_of_an_exponentially_weighted_method_is_what_python_and_polars_say() {
    decays_grid().assert_agree(&known(), 210_000);
}

#[test]
fn every_setting_of_an_exponentially_weighted_method_is_what_polars_says() {
    settings_grid().assert_agree(&known(), 33_000);
}

#[test]
fn every_key_of_an_exponentially_weighted_method_is_what_polars_says() {
    keys_grid().assert_agree(&known(), 105_000);
}

#[test]
fn every_half_life_is_what_polars_says_of_a_key_of_every_class() {
    half_lives_grid().assert_agree(&known(), 54_000);
}

#[test]
fn an_exponentially_weighted_method_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 31_000);
}

#[test]
fn an_exponentially_weighted_method_of_a_key_is_what_polars_says_in_every_context() {
    by_contexts_grid().assert_agree(&known(), 15_000);
}
