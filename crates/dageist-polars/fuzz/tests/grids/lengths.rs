//! The grids of this file hold three methods to Polars. These methods give a column of another
//! length than the column that they follow. The grids check that the walk and Polars both allow or
//! both refuse the step of each cell.
//!
//! The methods are `Expr.append`, which gives the values of its receiver followed by the values of
//! another expression, `Expr.extend_constant`, which gives them followed by a value repeated a
//! number of times, and `Expr.arg_true`, which gives the indices of the values that are true.
//! Each gives a column that is as long as the data it follows and what it adds, so that it stands
//! beside the columns of a table only where Polars takes the length.
//!
//! Python parses each argument as an expression, and a string as a column, except the `value` of
//! `extend_constant`, which it reads as a literal, a string among them. `append` takes `upcast`,
//! which is true unless it is set: Polars then casts the two to their supertype, and refuses two
//! dtypes that differ where it is false. `extend_constant` reads `value` as a scalar cast to
//! the dtype of its receiver, as `fill_null` does, and `n` as a count: Polars reads the first value
//! of the expression it is given and refuses it where it is no one value, negative or null.
//! `arg_true` reads a column of Booleans, and gives indices as the dtype of an index, whose number
//! the values decide.
//!
//! What the grids cross:
//!
//! - the receiver: a column of every class and dtype of the world, lists, arrays and structs
//!   included, and how it is given: the column, a scalar of it, its first row, which runs on a
//!   table of no rows and has no null among its values, a literal of the class, and a null of its
//!   dtype;
//! - for `append`, the other expression: a column of every class beside every class, `upcast` set
//!   each way and unset; the other in every form of every class, a numeric literal at the edges of
//!   the integers and of the floats given each dtype or no explicit dtype, and a null given each
//!   dtype or no explicit dtype; every time unit, time zone and precision a datetime, a duration
//!   and a decimal have;
//! - for `extend_constant`, the value: a column of every class in every form, and the framework's
//!   literals of every class, given each dtype or no explicit dtype; and the count: an integer
//!   literal, a float, a string and a Boolean, a null, and a column of every class in every form;
//! - the counts of what the methods are given: a column, a scalar, the first row, a call that gives
//!   two values and one that gives a scalar, a literal, a null with an explicit dtype and a numeric
//!   literal;
//! - the name each call gives, which is the receiver's, by a select that holds a column beside it;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate; and the two steps that take several items, `select` and `with_columns`,
//!   each alone and beside a column of the table.
//!
//! Polars is asked as a step, on a table of three rows and on an empty table, as the tables count a
//! combination. A cell is agreed on where the walk and Polars both allow it with the dtype Polars
//! gives, the full name of it where both allow the call in a select, or both refuse it, and the
//! dtype of the schema is compared even where execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - a count of `extend_constant` of more than 70,000 values: Polars builds a column of the count
//!   at once and refuses no size first, so a count of millions asks it for memory, which the
//!   worker's settings bound and no grid asks; the axis writes no count past it, and `Case` reads
//!   each count that a case writes or calculates, a count that calls a function included, before
//!   the case is asked (`dageist_polars_fuzz::extension::past_what_is_asked`), so a cell beyond it,
//!   or one with a count that calculates in a group or a window, is unbuildable and is named by the
//!   `Known` line of the literals' grids;
//! - `Count::plus`, which adds what two columns hold and stops at the largest count, and the bound
//!   of 2^64 of the count literal: `Count::plus` is held by its unit test in `dageist-catalog`, for
//!   no grid builds a column of that many values, and the bound by the grid of the counts of
//!   `literal.rs` (`literal-counts`), which asks a float of 2^64 and past, that Polars cannot read
//!   as a count and refuses before any value is made, and not by the grids here, which ask no count
//!   past 70,000;
//! - the settings are crossed in a select only, with the receivers that the rule of each reads: a
//!   context does not read an argument differently, and the grid of every context crosses each
//!   method with its base arguments.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::df;
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, known_unbuildable, select};
use super::two_expressions::{
    SELECT_ONLY_ARGUMENTS, counts, of_every_unit, own_receivers, question as asked,
    second_of_every_unit,
};
use super::value_methods::{Operand, operand_forms, operands};

/// The most values `extend_constant` is asked to add: Polars builds the column of its count at
/// once.
const MOST_COUNT: f64 = dageist_polars_fuzz::doc::MOST_EXTENSION;

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Append,
    ExtendConstant,
    ArgTrue,
}

impl Which {
    const ALL: [Self; 3] = [Self::Append, Self::ExtendConstant, Self::ArgTrue];

    const fn id(self) -> &'static str {
        match self {
            Self::Append => "Expr.append",
            Self::ExtendConstant => "Expr.extend_constant",
            Self::ArgTrue => "Expr.arg_true",
        }
    }
}

/// Every method as an axis named `name`, with those that `keep` kept and the rest left out for
/// `why`.
fn methods(name: &'static str, keep: impl Fn(Which) -> bool, why: &'static str) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = if keep(which) {
            axis.with(which.id(), which)
        } else {
            axis.leave_out(which.id(), why)
        };
    }
    axis
}

fn every_method(name: &'static str) -> Choices<Which> {
    methods(name, |_| true, "")
}

/// The context of an item of `select`.
fn select_context() -> dageist_catalog::allowed::Context {
    dageist_catalog::allowed::Context::step(dageist_catalog::allowed::Outer::Select)
}

/// What stands beside the call in a select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    /// No item: the call is the one item.
    Nothing,
    /// A column of the table, which has the rows the table has.
    AColumn,
}

/// What a cell asks: one call of a method, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    receiver: Operand,
    /// What follows the receiver before the method, which a cell of the grid of the counts gives.
    receiver_after: Vec<Value>,
    other: Option<Operand>,
    other_after: Vec<Value>,
    upcast: Option<bool>,
    value: Option<Operand>,
    count: Option<Operand>,
    beside: Beside,
    /// Whether the call stands in `with_columns` and not in `select`, where the context is a
    /// select.
    with_columns: bool,
    expression_context: ExpressionContext,
    /// The time zone `dt.convert_time_zone` gives the receiver, where it is given one.
    receiver_zone: Option<&'static str>,
    /// The time zone `dt.convert_time_zone` gives the other expression, where it is given one.
    other_zone: Option<&'static str>,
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

/// The column of an operand, where it is one.
const fn column_of(operand: &Operand) -> Option<&Column> {
    match operand {
        Operand::Column(column, _) => Some(column),
        Operand::Literal(..) => None,
    }
}

fn in_time_zone(expression: Value, zone: Option<&'static str>) -> Value {
    match zone {
        Some(zone) => then(
            expression,
            [call(
                "Expr.dt.convert_time_zone",
                json!({ "time_zone": { "time_zone": zone } }),
            )],
        ),
        None => expression,
    }
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let mut receiver = operand_expression(&spec.receiver, spec.expression_context)?;
    if !spec.receiver_after.is_empty() {
        receiver = then(receiver, spec.receiver_after.clone());
    }
    let receiver = in_time_zone(receiver, spec.receiver_zone);
    let mut arguments = Map::new();
    match spec.which {
        Which::Append => {
            let other = match &spec.other {
                Some(other) => other.clone(),
                None => column_of(&spec.receiver)
                    .map_or_else(super::two_expressions::base_operand, |column| {
                        Operand::Column(column.clone(), Form::Column)
                    }),
            };
            let mut other = operand_expression(&other, spec.expression_context)?;
            if !spec.other_after.is_empty() {
                other = then(other, spec.other_after.clone());
            }
            arguments.insert("other".to_owned(), in_time_zone(other, spec.other_zone));
            if let Some(set) = spec.upcast {
                arguments.insert("upcast".to_owned(), doc::boolean(set));
            }
        }
        Which::ExtendConstant => {
            // Where the cell sets no value, the receiver's own first row is the value: it is of the
            // dtype of the receiver whatever the dtype is, which no numeric literal is.
            let value = match (&spec.value, column_of(&spec.receiver)) {
                (Some(value), _) => operand_expression(value, spec.expression_context)?,
                (None, Some(held)) => then(column(&held.name), [call("Expr.first", json!({}))]),
                (None, None) => operand_expression(
                    &Operand::Literal(axes::companion(None), None),
                    spec.expression_context,
                )?,
            };
            let count = spec
                .count
                .clone()
                .unwrap_or(Operand::Literal(Written::Integer(1), None));
            arguments.insert("value".to_owned(), value);
            arguments.insert(
                "n".to_owned(),
                operand_expression(&count, spec.expression_context)?,
            );
        }
        Which::ArgTrue => {}
    }
    Ok(then(
        receiver,
        [call(spec.which.id(), Value::Object(arguments))],
    ))
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels: Vec<&str> = Vec::new();
    for operand in [
        Some(&spec.receiver),
        spec.other.as_ref(),
        spec.value.as_ref(),
        spec.count.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if let Operand::Column(column, _) = operand {
            labels.push(column.label.as_str());
        }
    }
    let values = labels
        .first()
        .map_or("n", |label| World::get().column(label).name.as_str());
    let working = World::get().of(&labels);
    let beside = match spec.beside {
        Beside::Nothing => None,
        Beside::AColumn => Some(column("n")),
    };
    match spec.expression_context {
        ExpressionContext::Context(context)
            if context == select_context() && (spec.with_columns || beside.is_some()) =>
        {
            let mut items = vec![held];
            items.extend(beside);
            let step = if spec.with_columns {
                "LazyFrame.with_columns"
            } else {
                "LazyFrame.select"
            };
            Case::of_step(
                step,
                json!({ "exprs": many(items) }),
                working,
                Connections::new(),
            )
        }
        ExpressionContext::Context(context) => contexts::at(context, held, working),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            let mut items = vec![then(held, [call("Expr.over", over)])];
            items.extend(beside);
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(items) }),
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

fn question() -> Question {
    asked()
}

/// One cell of the grids.
struct Point {
    which: Option<Which>,
    receiver: Option<Operand>,
    receiver_after: Vec<Value>,
    other: Option<Operand>,
    other_after: Vec<Value>,
    upcast: Option<bool>,
    value: Option<Operand>,
    count: Option<Operand>,
    beside: Beside,
    with_columns: bool,
    expression_context: Option<ExpressionContext>,
    receiver_zone: Option<&'static str>,
    other_zone: Option<&'static str>,
}

impl Default for Point {
    fn default() -> Self {
        Self {
            which: None,
            receiver: None,
            receiver_after: Vec::new(),
            other: None,
            other_after: Vec::new(),
            upcast: None,
            value: None,
            count: None,
            beside: Beside::Nothing,
            with_columns: false,
            expression_context: None,
            receiver_zone: None,
            other_zone: None,
        }
    }
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no method")?,
            receiver: self.receiver.clone().ok_or("no receiver")?,
            receiver_after: self.receiver_after.clone(),
            other: self.other.clone(),
            other_after: self.other_after.clone(),
            upcast: self.upcast,
            value: self.value.clone(),
            count: self.count.clone(),
            beside: self.beside,
            with_columns: self.with_columns,
            expression_context: self.expression_context.unwrap_or_else(select),
            receiver_zone: self.receiver_zone,
            other_zone: self.other_zone,
        })
    }

    fn receive(&mut self, column: &Column) {
        self.receiver = Some(Operand::Column(column.clone(), Form::Column));
    }

    fn form(&mut self, form: Form) {
        if let Some(Operand::Column(_, held)) = self.receiver.as_mut() {
            *held = form;
        }
    }
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    question.judge(point.spec().and_then(|spec| case_of(&spec)))
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

fn forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("a column", Form::Column),
            ("a scalar", Form::Scalar),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
            ("a null with an explicit dtype", Form::NullWithDtype),
        ],
    )
}

/// The grid of the receiver of each method: every class of it in every form.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(receivers(), |point, receiver| point.receive(receiver))
        .axis(forms(), |point, form| point.form(*form))
        .judge(|point| judged(point, &question))
}

/// The three ways `upcast` is given: not at all, true and false.
fn upcasts() -> Choices<Option<bool>> {
    Choices::of(
        "upcast",
        [
            ("not set", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

/// The grid of `append`: every class beside every class, each a column, with `upcast` set each way.
fn pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "function",
                |which| which == Which::Append,
                "it takes no other expression",
            ),
            |point, which| point.which = Some(*which),
        )
        .axis(receivers(), |point, receiver| point.receive(receiver))
        .axis(World::get().columns_of_run("operand"), |point, other| {
            point.other = Some(Operand::Column(other.clone(), Form::Column));
        })
        .axis(upcasts(), |point, upcast| point.upcast = *upcast)
        .judge(|point| judged(point, &question))
}

/// The grid of the forms of the other expression of `append`, beside a receiver of a few classes in
/// every form, with `upcast` set each way.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "function",
                |which| which == Which::Append,
                "it takes no other expression",
            ),
            |point, which| point.which = Some(*which),
        )
        .axis(own_receivers(), |point, receiver| point.receive(receiver))
        .axis(operand_forms(), |point, form| point.form(*form))
        .axis(operands("operand"), |point, other| {
            point.other = Some(other.clone());
        })
        .axis(
            Choices::of("upcast", [("not set", None), ("false", Some(false))]),
            |point, upcast| point.upcast = *upcast,
        )
        .judge(|point| judged(point, &question))
}

/// The grid of the units of `append`: every unit, zone and precision beside each, with `upcast` set
/// each way.
fn units_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-units")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "function",
                |which| which == Which::Append,
                "it takes no other expression",
            ),
            |point, which| point.which = Some(*which),
        )
        .axis(of_every_unit("receiver"), |point, receiver| {
            point.receive(receiver);
        })
        .axis(second_of_every_unit(), |point, other| {
            point.other = Some(other.clone());
        })
        .axis(upcasts(), |point, upcast| point.upcast = *upcast)
        .judge(|point| judged(point, &question))
}

/// The grid of two datetimes in a time zone each: Polars finds no supertype for two time zones.
fn zones_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-zones")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "function",
                |which| which == Which::Append,
                "it takes no other expression",
            ),
            |point, which| point.which = Some(*which),
        )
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
                point.receive(&datetime);
                point.other = Some(Operand::Column(datetime, Form::Column));
                point.receiver_zone = *first;
                point.other_zone = *second;
            },
        )
        .axis(upcasts(), |point, upcast| point.upcast = *upcast)
        .judge(|point| judged(point, &question))
}

/// What stands beside the call, in `select` and in `with_columns`: no item, or a column of the
/// table.
fn steps() -> Choices<(Beside, bool)> {
    Choices::of(
        "step",
        [
            ("select alone", (Beside::Nothing, false)),
            ("select beside a column", (Beside::AColumn, false)),
            ("with_columns alone", (Beside::Nothing, true)),
            ("with_columns beside a column", (Beside::AColumn, true)),
        ],
    )
}

/// The grid of the counts of the two expressions of `append`, each beside the other, in a select
/// and in `with_columns`, alone and beside a column of the table.
fn counts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-counts")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "function",
                |which| which == Which::Append,
                "it takes no other expression",
            ),
            |point, which| point.which = Some(*which),
        )
        .axis(counts("receiver"), |point, (operand, methods)| {
            point.receiver = Some(operand.clone());
            point.receiver_after = methods.clone();
        })
        .axis(counts("operand"), |point, (operand, methods)| {
            point.other = Some(operand.clone());
            point.other_after = methods.clone();
        })
        .axis(steps(), |point, (beside, with_columns)| {
            point.beside = *beside;
            point.with_columns = *with_columns;
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the counts of the receiver of every method, in a select and in `with_columns`, alone
/// and beside a column of the table.
fn receiver_counts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-receiver-counts")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(counts("receiver"), |point, (operand, methods)| {
            point.receiver = Some(operand.clone());
            point.receiver_after = methods.clone();
        })
        .axis(steps(), |point, (beside, with_columns)| {
            point.beside = *beside;
            point.with_columns = *with_columns;
        })
        .judge(|point| judged(point, &question))
}

/// The value of `extend_constant`: a column of every class in every form, and the framework's
/// literals of every class given each dtype or no explicit dtype.
fn values() -> Choices<Operand> {
    operands("value")
}

/// The grid of the value `extend_constant` adds, beside a receiver of every class.
fn values_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-values")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "function",
                |which| which == Which::ExtendConstant,
                "it takes no value",
            ),
            |point, which| point.which = Some(*which),
        )
        .axis(receivers(), |point, receiver| point.receive(receiver))
        .axis(values(), |point, value| point.value = Some(value.clone()))
        .judge(|point| judged(point, &question))
}

/// Whether the literal is a count that Polars is asked of: no more than the values of a column that
/// a grid builds.
fn is_asked(written: &Written) -> bool {
    match written {
        Written::Integer(number) => (*number as f64).abs() <= MOST_COUNT,
        Written::Float(number) => number.abs() <= MOST_COUNT,
        Written::String(string) => string.trim().parse::<f64>().map_or(true, |number| {
            !number.is_finite() || number.abs() <= MOST_COUNT
        }),
        Written::Boolean(_) | Written::Null => true,
    }
}

const NOT_ASKED: &str = "Polars builds a column of the count at once and refuses no size first, so a \
     count of more than 70,000 values asks it for memory, which the worker's settings bound and no \
     grid asks: the count is judged from its value, and not asked";

/// The count of `extend_constant`: an integer, a float, a string and a Boolean literal, a null
/// given each dtype or no explicit dtype, and a column of every class in every form.
fn count_operands() -> Choices<Operand> {
    let mut axis = Choices::new("count");
    for (label, written) in super::value_methods::integers()
        .iter()
        .chain(literals::of_run(literals::edge_floats(), 8).iter())
        .chain(literals::of_run(literals::edge_strings(), 4).iter())
        .chain(literals::booleans_and_null().iter())
    {
        if !is_asked(written) {
            axis = axis.leave_out(label.to_owned(), NOT_ASKED);
            continue;
        }
        let words = match written {
            Written::Integer(_) | Written::Float(_) | Written::Null => {
                literals::dtype_words_of_run()
            }
            _ => Choices::of("dtype", [("none", None)]),
        };
        for (word_label, word) in words.iter() {
            axis = axis.with(
                format!("{label} as {word_label}"),
                Operand::Literal(written.clone(), word.clone()),
            );
        }
    }
    for (label, column) in World::get().columns_of_run("count").iter() {
        for (form_label, form) in operand_forms().iter() {
            axis = axis.with(
                format!("{label} {form_label}"),
                Operand::Column(column.clone(), *form),
            );
        }
    }
    axis
}

/// The grid of the count `extend_constant` adds, beside a receiver of a few classes.
fn count_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-count")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "function",
                |which| which == Which::ExtendConstant,
                "it takes no count",
            ),
            |point, which| point.which = Some(*which),
        )
        .axis(own_receivers(), |point, receiver| point.receive(receiver))
        .axis(count_operands(), |point, count| {
            point.count = Some(count.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the name each call gives, which is the receiver's: a select that holds the call and
/// the field `x` beside it, the receiver a field of a struct or a column of integers.
#[derive(Default)]
struct Named {
    which: Option<Which>,
    /// Whether the receiver is the field `x`.
    field: bool,
    /// Whether the field `x` stands beside the call.
    beside: bool,
}

impl Named {
    fn case(&self) -> Result<Case, String> {
        let which = self.which.ok_or("no method")?;
        let structs = World::get().column("Struct(x: Int64, y: String)");
        let booleans = World::get().column("Boolean");
        let field = |name: &str| {
            then(
                column(&structs.name),
                [call(
                    "Expr.struct.field",
                    json!({ "name": { "field": name } }),
                )],
            )
        };
        let receiver = if self.field {
            field("x")
        } else if which == Which::ArgTrue {
            column(&booleans.name)
        } else {
            column(&World::get().column("Int64").name)
        };
        let arguments = match which {
            Which::Append => json!({ "other": column(&World::get().column("Int64").name) }),
            Which::ExtendConstant => json!({
                "value": literals::Written::Integer(1).expression(None),
                "n": literals::Written::Integer(1).expression(None),
            }),
            Which::ArgTrue => json!({}),
        };
        let held = then(receiver, [call(which.id(), arguments)]);
        let mut selected = vec![held];
        if self.beside {
            selected.push(field("x"));
        }
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(selected) }),
            World::get().of(&[structs.label.as_str(), booleans.label.as_str(), "Int64"]),
            Connections::new(),
        )
    }
}

fn names_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Named>::new("lengths-names")
        .axis(every_method("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(
            Choices::of("receiver", [("the field x", true), ("a column", false)]),
            |point, field| point.field = *field,
        )
        .axis(
            Choices::of("beside", [("no item", false), ("the field x", true)]),
            |point, beside| point.beside = *beside,
        )
        .judge(|point| question.judge(point.case()))
}

/// The grid of every context, for each method with a receiver of a few classes in every form.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("lengths-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("function"), |point, which| {
            point.which = Some(*which);
        })
        .axis(own_receivers(), |point, receiver| point.receive(receiver))
        .axis(forms(), |point, form| point.form(*form))
        .judge(|point| judged(point, &question))
}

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
                Kind::CannotTellPolarsAllows,
                Pattern::new().contains_one_of("operand", NO_CLASS),
                "the tables have no class for Categorical or Enum, so the walk cannot tell \
                 what a call gives of one beside another expression or whether it takes it, and does \
                 not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "a null with an explicit dtype"),
                "Polars gives a null with an explicit dtype a Boolean, a string or the dtype of \
                 the expression beside it without casting any value, where the tables measure the \
                 unsupported cast of the non-null values of the dtype (#228)",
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
                "Polars gives a null with an explicit dtype a Boolean, a string or the dtype of \
                 the expression beside it without casting any value, where the tables measure the \
                 unsupported cast of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars lets an aggregate that gives one value per row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for the \
                 other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
                 takes the condition as a Boolean, and the call is not why it is refused",
            )
            .saying("rule filter-predicate-is-boolean"),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().contains_one_of("operand", [" as Date", " as Datetime("]),
                "Polars panics where a date literal is out of the range of `Date`, or a datetime \
                 at the edge of `Int64` is formatted, when it combines the value with what is \
                 beside it (#292)",
            )
            .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().contains_one_of("value", NO_CLASS),
                "the tables have no class for Categorical or Enum, so the walk cannot tell \
                 what a call gives of one beside another expression or whether it takes it, and does \
                 not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .contains_one_of("value", ["a null with an explicit dtype", "null as "]),
                "Polars gives a null with an explicit dtype a Boolean, a string or the dtype of \
                 the expression beside it without casting any value, where the tables measure the \
                 unsupported cast of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().contains_one_of("value", [" as Date", " as Datetime("]),
                "Polars panics where a date literal is out of the range of `Date`, or a datetime \
                 at the edge of `Int64` is formatted, when it combines the value with what is \
                 beside it (#292)",
            )
            .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().contains_one_of("value", [" as none"]),
                "a numeric literal without an explicit dtype is a value whose dtype the walk \
                 leaves not known beside the receiver, where Polars settles it (#227)",
            )
            .saying("the dtype of an argument of"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().contains_one_of("count", [" as none"]),
                "a float literal without an explicit dtype is a count whose dtype the walk leaves \
                 not known, where Polars truncates it toward zero and reads it as a count (#227)",
            )
            .saying("the dtype of an argument of"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of("count", [" as String", "\"-0\" as none"]),
                "Polars' streaming engine parses a string of a float, or of minus zero, into a \
                 count where its in-memory engine refuses it as a string that is no integer count \
                 of values; the walk follows the in-memory engine (#292)",
            )
            .saying("rule range-is-valid"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("count", [" a scalar"]),
                "the count is the value of a column that the table of no rows has no row of, which \
                 is null, and Polars refuses a null count at execution: the data decide, which the \
                 walk does not read",
            )
            .saying("n can not be None"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of(
                    "step",
                    [
                        "select beside a column",
                        "with_columns alone",
                        "with_columns beside a column",
                    ],
                ),
                "two expressions of one and of two values, or one of two values and the one value a \
                 call adds, are as many values as the three rows of the sample, which Polars \
                 allows; a count that the data decide is neither a scalar nor the rows: stricter by \
                 design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .is("function", "Expr.arg_true")
                    .one_of("form", ["a literal", "a scalar", "the first row"]),
                "the indices of the true values of a scalar are one index or none, as the value \
                 decides, which the walk does not read: it takes the count as one the data decide, \
                 which is neither a scalar nor the table's rows, where Polars allows the value \
                 that is true: stricter by design",
            )
            .saying_one_of(&["rule values-meet-in-count", "cannot end in"]),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .is("function", "Expr.arg_true")
                    .is("context", "group_key")
                    .one_of("form", ["a literal", "a null with an explicit dtype"]),
                "Polars' streaming engine panics when it builds the query plan of a grouping by \
                 the indices of the true values of a scalar, where its in-memory engine answers \
                 (#292)",
            )
            .saying("lower_group_by.rs"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .is("function", "Expr.extend_constant")
                    .is("receiver", "Binary")
                    .is("value", "List(UInt8) a scalar"),
                "the tables do not measure the method on a list of that inner dtype, which Polars \
                 may panic on, so the rule element-dtype-is-measured leaves it out; Polars casts \
                 the `List(UInt8)` to the `Binary` of the receiver: stricter by design",
            )
            .saying("rule element-dtype-is-measured"),
        ]
        .map(Known::shared),
    );
    known.extend(super::value_methods::known_operands());
    known
}

#[test]
fn every_receiver_of_a_method_that_changes_the_length_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 100);
}

#[test]
fn every_pair_of_classes_of_append_is_what_polars_says() {
    pairs_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_form_of_the_other_expression_of_append_is_what_polars_says() {
    forms_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_unit_zone_and_precision_of_append_is_what_polars_says() {
    units_grid().assert_agree(&known(), 700);
}

#[test]
fn datetimes_of_two_time_zones_appended_are_what_polars_says() {
    zones_grid().assert_agree(&known(), 10);
}

#[test]
fn every_count_of_what_a_method_is_given_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 250);
}

#[test]
fn every_count_of_a_receiver_is_what_polars_says() {
    receiver_counts_grid().assert_agree(&known(), 90);
}

#[test]
fn every_value_of_extend_constant_is_what_polars_says() {
    values_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_count_of_extend_constant_is_what_polars_says() {
    count_grid().assert_agree(&known(), 300);
}

#[test]
fn the_name_each_call_gives_is_what_polars_says() {
    names_grid().assert_agree(&known(), 10);
}

#[test]
fn a_method_that_changes_the_length_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 1_000);
}
