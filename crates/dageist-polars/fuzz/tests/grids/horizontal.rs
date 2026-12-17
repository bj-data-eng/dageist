//! Nine functions that combine several expressions held to Polars over grids, both ways.
//!
//! The functions are `polars.all_horizontal` and `any_horizontal`, which say whether all or any of
//! the expressions hold in each row, `min_horizontal`, `max_horizontal`, `sum_horizontal` and
//! `mean_horizontal`, which give the least, the greatest, the sum and the mean of the values of
//! each row, `coalesce`, which gives the first value of each row that is not null, `concat_str`,
//! which joins the strings of each row, and `cum_sum_horizontal`, which gives the running sum along
//! each row as a struct with a field for each expression, named as the expression is.
//!
//! Python refuses no argument of these before Polars is asked, as `horizontal.py`, `lazy.py` and
//! `as_datatype.py` read: each parses its arguments into a list of expressions, a list given as the
//! first argument is the same call as its items given one by one, and a string is a column. The
//! catalogue holds the expressions as the arguments, as `polars.struct` does, and `coalesce` and
//! `concat_str` as Python names them, `exprs` and `more_exprs`. Polars refuses, whatever the
//! values, a call of no expression, and the classes that no supertype, no sum or no string join
//! takes.
//!
//! What the grids cross:
//!
//! - no expression, for the functions that Python lets be written so;
//! - one expression: a column of every class and dtype of the world, lists, arrays and structs
//!   included, and how it is given: the column, one value of it, its first row, which runs on a table
//!   of no rows and has no null among its values, a literal of the class, and a null of its dtype;
//! - two expressions: every class beside every class, each a column, and the second of each form: a
//!   column of every class in every form, a numeric literal at the edges of the integers and of the
//!   floats given each dtype or no explicit dtype, and a null given each dtype or no explicit
//!   dtype, beside a first expression of a few classes in every form;
//! - two expressions of every time unit, every time zone and every precision a datetime, a duration
//!   and a decimal have, each beside each: the dtype a call gives is held to Polars in full there;
//! - three expressions, and a call of more, each a column of a class of each kind, and a call of
//!   more whose datetimes, durations and decimals are of different time units, time zones and
//!   precisions;
//! - the Boolean parameter `ignore_nulls` of `sum_horizontal`, `mean_horizontal` and `concat_str`
//!   set each way, beside every class, and the separator of `concat_str`, a string at each of the
//!   edges of the framework's strings;
//! - the name each call gives, by a select that holds a column beside it, the column the call is
//!   named after and the column it is not: two items of a select that are named alike are refused;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate.
//!
//! Polars is asked as a step, on a table of three rows and on an empty table, as the tables count a
//! combination. A cell is agreed on where the walk and Polars both allow it with the dtype Polars
//! gives, the full name of it where both allow the call in a select, or both refuse it, and the
//! dtype of the schema is compared even where execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - `coalesce` and `concat_str` take their first expression as `exprs`, which Python requires, so
//!   no call of no expression is written of them;
//! - the Boolean parameters are crossed with a first expression of every class in every form and a
//!   second of every class in the form of a column only: the forms of a value the Boolean
//!   parameters do not read are those of the grids of the forms and of the contexts;
//! - `eager` of `coalesce` is in Python's signature and is not offered: it takes Series, which a
//!   step does not hold;
//! - the Boolean parameters, the separators, the forms of the second expression and the number of
//!   expressions are crossed in a select only, and with the receivers that the rule of each reads:
//!   a context does not read an argument differently, and the grid of every context crosses each
//!   function with its base arguments;
//! - three expressions are crossed with a class of each kind, and a call of more with the classes
//!   that decide what the functions give of integers, floats, strings and datetimes: the grid of
//!   the pairs crosses every class beside every class.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::df;
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, known_unbuildable, select};
use super::value_methods::{Operand, operand_forms, operands};

/// The functions a call of no expression is written for: Python takes all their expressions as
/// `*exprs`.
const FUNCTIONS_OF_NO_EXPRESSIONS: [&str; 7] = [
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.min_horizontal",
    "polars.max_horizontal",
    "polars.sum_horizontal",
    "polars.mean_horizontal",
    "polars.cum_sum_horizontal",
];

/// A function of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    AllHorizontal,
    AnyHorizontal,
    MinHorizontal,
    MaxHorizontal,
    SumHorizontal,
    MeanHorizontal,
    Coalesce,
    ConcatStr,
    CumSumHorizontal,
}

impl Which {
    const ALL: [Self; 9] = [
        Self::AllHorizontal,
        Self::AnyHorizontal,
        Self::MinHorizontal,
        Self::MaxHorizontal,
        Self::SumHorizontal,
        Self::MeanHorizontal,
        Self::Coalesce,
        Self::ConcatStr,
        Self::CumSumHorizontal,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::AllHorizontal => "polars.all_horizontal",
            Self::AnyHorizontal => "polars.any_horizontal",
            Self::MinHorizontal => "polars.min_horizontal",
            Self::MaxHorizontal => "polars.max_horizontal",
            Self::SumHorizontal => "polars.sum_horizontal",
            Self::MeanHorizontal => "polars.mean_horizontal",
            Self::Coalesce => "polars.coalesce",
            Self::ConcatStr => "polars.concat_str",
            Self::CumSumHorizontal => "polars.cum_sum_horizontal",
        }
    }

    /// Whether Python takes the first expression as a parameter of its own, `exprs`, and the rest
    /// as `*more_exprs`, so that a call of no expression cannot be written.
    const fn first_is_required(self) -> bool {
        matches!(self, Self::Coalesce | Self::ConcatStr)
    }

    /// The Boolean parameter the function takes, where it takes one.
    const fn boolean(self) -> Option<&'static str> {
        match self {
            Self::SumHorizontal | Self::MeanHorizontal | Self::ConcatStr => Some("ignore_nulls"),
            _ => None,
        }
    }

    /// Whether the function takes a separator.
    const fn separates(self) -> bool {
        matches!(self, Self::ConcatStr)
    }
}

/// Every function as an axis named `name`, with `keep` of them.
fn functions(
    name: &'static str,
    keep: impl Fn(Which) -> bool,
    why: &'static str,
) -> Choices<Which> {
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

/// Every function.
fn every_function(name: &'static str) -> Choices<Which> {
    functions(name, |_| true, "")
}

/// What a cell asks: one call of a function, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    boolean: Option<bool>,
    separator: Option<String>,
    /// The expressions the function is given, in order.
    given: Vec<Operand>,
    expression_context: ExpressionContext,
    /// The time zone `dt.convert_time_zone` gives the first expression, where it is given one.
    first_zone: Option<&'static str>,
    /// The time zone `dt.convert_time_zone` gives the second expression, where it is given one.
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
    for operand in &spec.given {
        held.push(operand_expression(operand, spec.expression_context)?);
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
    let mut arguments = Map::new();
    if spec.which.first_is_required() {
        let mut held = held.into_iter();
        if let Some(first) = held.next() {
            arguments.insert("exprs".to_owned(), first);
        }
        let more: Vec<Value> = held.collect();
        if !more.is_empty() {
            arguments.insert("more_exprs".to_owned(), many(more));
        }
    } else {
        arguments.insert("exprs".to_owned(), many(held));
    }
    if let (Some(name), Some(set)) = (spec.which.boolean(), spec.boolean) {
        arguments.insert(name.to_owned(), doc::boolean(set));
    }
    if let Some(separator) = &spec.separator {
        arguments.insert("separator".to_owned(), doc::string(separator));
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

fn question() -> Question {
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
    boolean: Option<bool>,
    separator: Option<String>,
    given: Vec<Operand>,
    expression_context: Option<ExpressionContext>,
    first_zone: Option<&'static str>,
    second_zone: Option<&'static str>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no function")?,
            boolean: self.boolean,
            separator: self.separator.clone(),
            given: self.given.clone(),
            expression_context: self.expression_context.unwrap_or_else(select),
            first_zone: self.first_zone,
            second_zone: self.second_zone,
        })
    }

    /// The function is the one given, with no other argument set.
    fn call(&mut self, which: Which) {
        self.which = Some(which);
        self.boolean = None;
        self.separator = None;
    }

    /// The expression at `at` is `operand`, instead of what it was, and the ones before it are the
    /// column of `Int64` where there are none.
    fn give(&mut self, at: usize, operand: Operand) {
        while self.given.len() <= at {
            self.given.push(base_operand());
        }
        self.given[at] = operand;
    }
}

/// What an expression is by default: a column of `Int64`.
fn base_operand() -> Operand {
    Operand::Column(World::get().column("Int64").clone(), Form::Column)
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let spec = point.spec();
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
const SELECT_ONLY_ARGUMENTS: &str = "every argument is crossed in a select only: a context does \
     not read an argument differently, except that Polars may not evaluate a call in a context, \
     and the refusals of the classes, the forms and the number of expressions are Polars', \
     whatever the context; the grid of every context crosses each function with its base \
     arguments";

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The columns that stand as the first expression where a grid crosses what follows it: an integer,
/// a float, a string, a Boolean, a date and a datetime, so that the classes the functions give an
/// integer, a float, a string, a Boolean and a datetime for are each met. The grid of the pairs
/// crosses every class.
fn own_receivers() -> Choices<Column> {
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
        "the grid crosses what follows the first expression with an integer, a float, a string, a \
         Boolean, a date and a datetime: the grid of the pairs crosses every class",
    )
}

/// The classes three expressions and more are crossed with, one of each kind: the sums, the least
/// and the greatest of an integer, a float, a string, a Boolean, a date, a datetime and a duration,
/// the supertype of what Polars cannot find one for, a null, a decimal, a list, an array and a
/// struct.
const OF_EACH_DTYPE: [&str; 12] = [
    "Int8",
    "UInt64",
    "Float64",
    "String",
    "Boolean",
    "Date",
    "Datetime(us)",
    "Duration(us)",
    "Null",
    "Decimal(10, 2)",
    "List(Int64)",
    "Struct(x: Int64, y: String)",
];

/// The columns that three expressions and more are crossed with.
fn of_each_dtype(name: &'static str) -> Choices<Column> {
    World::get().classes(name).keep_unless(|label, _| {
        (!OF_EACH_DTYPE.contains(&label)).then(|| {
            "three expressions are crossed with a class of each kind: the grid of the pairs crosses \
             every class beside every class"
                .to_owned()
        })
    })
}

/// The grid of a call of no expression.
fn no_expressions_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-no-expressions")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| !which.first_is_required(),
                "Python requires the first expression of it as `exprs`, so no call of no \
                 expression is written",
            ),
            |point, which| {
                point.call(*which);
                point.given.clear();
            },
        )
        .judge(|point| judged(point, &question))
}

/// The grid of one expression: every class of it in every form.
fn ones_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-ones")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
        })
        .axis(receivers(), |point, receiver| {
            point.given = vec![Operand::Column(receiver.clone(), Form::Column)];
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Operand::Column(_, held)) = point.given.first_mut() {
                *held = *form;
            }
        })
        .judge(|point| judged(point, &question))
}

/// The grid of two expressions: every class beside every class, each a column.
fn pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
        })
        .axis(receivers(), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
        })
        .axis(World::get().columns_of_run("operand"), |point, second| {
            point.give(1, Operand::Column(second.clone(), Form::Column))
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the forms of the second expression, beside a first of a few classes in every form.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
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

/// The grid of two datetimes in a time zone each: Polars finds no dtype that two time zones have in
/// common.
fn zones_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-zones")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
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

/// One cell of the grid of the names: a call, the expressions it is given, and the item that stands
/// beside it in a select.
#[derive(Default)]
struct Named {
    which: Option<Which>,
    /// Whether the field is the first expression of the call, and a column the second, or the
    /// other way about.
    field_first: bool,
    /// The item beside the call, where there is one.
    beside: Option<Beside>,
}

/// The item that stands beside the call in a select: a field of the struct, read under a name.
#[derive(Debug, Clone, Copy)]
enum Beside {
    /// The field `x`, which is the first expression of the call where the field is given first.
    TheField,
    /// A field renamed `cum_sum`, the name of the running sum.
    CumSum,
    /// A field renamed as the column of integers is.
    TheIntegers,
}

impl Named {
    /// The case: a select of the call and, where a cell has one, the field the item beside reads.
    ///
    /// The expressions are the field `x` of a struct and a column of integers, so that the call is
    /// named after the field where it is named after its first expression, and `cum_sum` where it
    /// is Polars' running sum. The item beside is a field of the struct, read under the name the
    /// cell gives it: Polars refuses two items that write one name.
    fn case(&self) -> Result<Case, String> {
        let which = self.which.ok_or("no function")?;
        let structs = World::get().column("Struct(x: Int64, y: String)");
        let integer = World::get().column("Int64");
        let field = |name: &str| {
            then(
                column(&structs.name),
                [call(
                    "Expr.struct.field",
                    json!({ "name": { "field": name } }),
                )],
            )
        };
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
        let items = if self.field_first {
            vec![field("x"), column(&integer.name)]
        } else {
            vec![column(&integer.name), field("x")]
        };
        let mut arguments = Map::new();
        if which.first_is_required() {
            let mut items = items.into_iter();
            if let Some(first) = items.next() {
                arguments.insert("exprs".to_owned(), first);
            }
            arguments.insert("more_exprs".to_owned(), many(items.collect()));
        } else {
            arguments.insert("exprs".to_owned(), many(items));
        }
        let held = expression_from(call(which.id(), Value::Object(arguments)), Vec::new());
        let mut selected = vec![held];
        match self.beside {
            Some(Beside::TheField) => selected.push(field("x")),
            Some(Beside::CumSum) => selected.push(renamed("cum_sum")),
            Some(Beside::TheIntegers) => selected.push(renamed(&integer.name)),
            None => {}
        }
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(selected) }),
            World::get().of(&[structs.label.as_str(), integer.label.as_str()]),
            Connections::new(),
        )
    }
}

/// The grid of the name each call gives, which Polars writes after the first of its expressions and
/// `cum_sum_horizontal` writes `cum_sum`: a select that holds the call and a field, which is read
/// under the name of the first expression, under the name of the other, under `cum_sum` or under no
/// name beside it, and the field given first or second. Polars refuses two items of a select that
/// are named alike, and the walk says it of the items that name a field.
fn names_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Named>::new("horizontal-names")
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
                    ("no item", None),
                    ("the field x", Some(Beside::TheField)),
                    ("a field named cum_sum", Some(Beside::CumSum)),
                    (
                        "a field named as the whole numbers are",
                        Some(Beside::TheIntegers),
                    ),
                ],
            ),
            |point, beside| point.beside = *beside,
        )
        .judge(|point| question.judge(point.case()))
}

/// The datetimes, the durations, the dates and the decimals the functions give a dtype of that
/// differs with the time unit, the time zone or the precision of what they are given: each time
/// unit of a datetime with and without a time zone, each time unit of a duration, a date, a decimal
/// of two precisions, and an integer and a float, beside which a datetime or a decimal is met.
const OF_EVERY_UNIT: [&str; 14] = [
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

/// The columns of every time unit, time zone and precision, each as the first or the second
/// expression.
fn of_every_unit(name: &'static str) -> Choices<Column> {
    let mut axis = Choices::new(name);
    for label in OF_EVERY_UNIT {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid crosses the time units, the time zones and the precisions a dtype of a call \
         differs with: the grid of the pairs crosses every class beside every class, one of each \
         time unit",
    )
}

/// The second expression of the grid of the units: a column of every time unit, time zone and
/// precision, and the literals with an explicit dtype: an integer, a float and a null.
fn second_of_every_unit() -> Choices<Operand> {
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
        "the walk gives such a number no class to meet a time unit, a time zone or a precision \
         with, so it cannot tell what the call gives (#227): the grid of the forms of the second \
         expression crosses it beside a column",
    )
}

/// The grid of two expressions of every time unit, time zone and precision, the second also a
/// literal.
fn units_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-units")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
        })
        .axis(of_every_unit("receiver"), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
        })
        .axis(second_of_every_unit(), |point, second| {
            point.give(1, second.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of three expressions, each a column of a class of each kind.
fn threes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-threes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
        })
        .axis(of_each_dtype("first"), |point, column| {
            point.give(0, Operand::Column(column.clone(), Form::Column));
        })
        .axis(of_each_dtype("second"), |point, column| {
            point.give(1, Operand::Column(column.clone(), Form::Column));
        })
        .axis(of_each_dtype("third"), |point, column| {
            point.give(2, Operand::Column(column.clone(), Form::Column));
        })
        .judge(|point| judged(point, &question))
}

/// How many expressions a call of more than three is given, and the classes of them.
fn many_expressions() -> Choices<Vec<&'static str>> {
    let mut axis = Choices::new("expressions");
    for count in [4_usize, 5, 8] {
        for (label, classes) in [
            ("whole numbers", vec!["Int64"]),
            ("whole numbers and floats", vec!["Int64", "Float64"]),
            ("whole numbers and text", vec!["Int64", "String"]),
            ("flags", vec!["Boolean"]),
            ("moments", vec!["Datetime(us)"]),
            (
                "moments of every unit",
                vec!["Datetime(ms)", "Datetime(us)", "Datetime(ns)"],
            ),
            (
                "moments of every unit in a zone",
                vec![
                    "Datetime(ms, UTC)",
                    "Datetime(us, UTC)",
                    "Datetime(ns, UTC)",
                ],
            ),
            (
                "lengths of time of every unit",
                vec!["Duration(ms)", "Duration(us)", "Duration(ns)"],
            ),
            (
                "decimals of two precisions",
                vec!["Decimal(10, 2)", "Decimal(38, 10)"],
            ),
        ] {
            let held: Vec<&'static str> =
                (0..count).map(|at| classes[at % classes.len()]).collect();
            axis = axis.with(format!("{count} {label}"), held);
        }
    }
    axis
}

/// The grid of a call of more than three expressions.
fn many_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-many")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
        })
        .axis(many_expressions(), |point, classes| {
            point.given = classes
                .iter()
                .map(|label| Operand::Column(World::get().column(label).clone(), Form::Column))
                .collect();
        })
        .judge(|point| judged(point, &question))
}

/// The grid of each Boolean parameter, set each way, beside a first expression of every class in
/// every form and a second of every class.
fn boolean_parameters_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-boolean-parameters")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| which.boolean().is_some(),
                "the function takes no Boolean parameter",
            ),
            |point, which| point.call(*which),
        )
        .axis(
            Choices::of("ignore_nulls", [("true", true), ("false", false)]),
            |point, set| point.boolean = Some(*set),
        )
        .axis(World::get().columns_of_run("receiver"), |point, first| {
            point.give(0, Operand::Column(first.clone(), Form::Column));
        })
        .axis(World::get().columns_of_run("operand"), |point, second| {
            point.give(1, Operand::Column(second.clone(), Form::Column));
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Operand::Column(_, held)) = point.given.first_mut() {
                *held = *form;
            }
        })
        .judge(|point| judged(point, &question))
}

/// The columns that stand as the second expression where a grid crosses the separators.
fn own_receivers_again() -> Choices<Column> {
    let mut axis = Choices::new("operand");
    for label in ["Int64", "String", "Boolean", "Null"] {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the separators are crossed with the classes that decide what `concat_str` gives of an \
         integer, a string, a Boolean and a null: the grid of the pairs crosses every class",
    )
}

/// The grid of the separator of `concat_str`, a string at each edge, beside two strings and an
/// integer, with `ignore_nulls` set each way.
fn separators_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut separators = Choices::new("separator");
    for (label, written) in literals::edge_strings().iter() {
        let literals::Written::String(string) = written else {
            panic!("an edge of the texts is a text");
        };
        separators = separators.with(label.to_owned(), string.clone());
    }
    Grid::<Point>::new("horizontal-separators")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                Which::separates,
                "it takes no separator, which only `concat_str` does",
            ),
            |point, which| point.call(*which),
        )
        .axis(separators, |point, separator| {
            point.separator = Some(separator.clone());
        })
        .axis(
            Choices::of("ignore_nulls", [("true", true), ("false", false)]),
            |point, set| point.boolean = Some(*set),
        )
        .axis(own_receivers_again(), |point, second| {
            point.give(1, Operand::Column(second.clone(), Form::Column));
        })
        .judge(|point| judged(point, &question))
}

/// The grid of every context, for each function with two expressions of a few classes in every form
/// of the first.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("horizontal-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_function("function"), |point, which| {
            point.call(*which)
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
                Kind::CannotTellPolarsAllows,
                Pattern::new().starts("third", ""),
                "Polars meets three expressions or more by the supertype of one after another, to \
                 which it casts each, which the pairs of the tables do not say, so the walk gives no \
                 dtype of a call of three or more expressions of more than one class and leaves it \
                 to Polars (#384)",
            )
            .saying("the supertype of three or more expressions of different dtypes is not known"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().starts("expressions", ""),
                "Polars meets three expressions or more by the supertype of one after another, to \
                 which it casts each, which the pairs of the tables do not say, so the walk gives no \
                 dtype of a call of three or more expressions of more than one class and leaves it \
                 to Polars (#384)",
            )
            .saying("the supertype of three or more expressions of different dtypes is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "a typed null"),
                "Polars gives a typed null a Boolean, a string or the dtype of the expression \
                 beside it without casting any value, where the tables measure the unsupported \
                 cast of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of("operand", ["a typed null", "null as "]),
                "Polars gives a typed null a Boolean, a string or the dtype of the expression \
                 beside it without casting any value, where the tables measure the unsupported \
                 cast of the non-null values of the dtype (#228)",
            )
            .saying_one_of(&[
                "casting from ",
                "conversion from ",
                "must specify one field in the struct",
            ]),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new()
                    .is("function", "polars.cum_sum_horizontal")
                    .is("context", "pivot aggregate"),
                "the walk does not follow what the values of a pivot's group are named, which the \
                 fields of the struct that a call makes of them are named after, so it does not \
                 say whether the names that call reads or renames are fields of it, and leaves it \
                 to Polars, which allows the running sum there",
            )
            .saying("the fields of the `Struct` are not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars lets an aggregate that gives a value for each row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().contains_one_of("operand", [" as Date", " as Datetime("]),
                "Polars panics where a date literal is out of the range of `Date`, or a datetime \
                 at the edge of `Int64` is formatted, when it makes the value to meet what is \
                 beside it (#292)",
            )
            .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of(
                    "function",
                    [
                        "polars.concat_str",
                        "polars.coalesce",
                        "polars.min_horizontal",
                        "polars.max_horizontal",
                        "polars.sum_horizontal",
                    ],
                ),
                "a struct that is null is cast to the string that is beside it, which Polars does \
                 for a null and refuses for a struct that holds a value: the tables measured a \
                 column of structs that do, and the one value or the first row of it, which Polars \
                 reads as the one value it is, holds no value on the table of no rows (#258)",
            )
            .saying("conversion from `struct"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of("function", ["polars.sum_horizontal"]),
                "Polars fills the nulls of what it sums only where the values hold one, and \
                 refuses that for a list, an array or a struct (\"fill null strategy not yet \
                 supported\"): the tables measured a column that holds nulls, and the one value or \
                 the first row of it holds no null where the table has a row, which Polars sums as \
                 it is (#258)",
            )
            .saying("fill null strategy not yet supported"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of("function", ["polars.sum_horizontal"]),
                "Polars fills the nulls of what it sums where the values hold one, and refuses \
                 that for a list, an array or a struct: the one value or the first row of a column \
                 is a null on the table of no rows, which the tables, measured on a column of rows \
                 with values and nulls both, do not cover (#258)",
            )
            .saying("fill null strategy not yet supported"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("function", "polars.sum_horizontal")
                    .is("ignore_nulls", "false"),
                "Polars adds the lists and the arrays of a row one to another elementwise, which \
                 it refuses where their lengths differ at execution: the lengths the data hold \
                 decide, which the walk does not read, and a list literal as one value is a list \
                 of the length of its own",
            )
            .saying("list lengths differed"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for the \
                 other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
                 takes the condition as a Boolean, and the call is not why it is refused",
            )
            .saying("rule filter-predicate-is-boolean"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("function", ["polars.all_horizontal", "polars.any_horizontal"])
                    .one_of("context", ["filter", "filter > condition.predicate"]),
                "Polars reads the dtype of the predicate of a filter before it casts the \
                 expressions of the call to a Boolean, so it refuses the call of numbers there and \
                 takes it where another call stands over it, a disagreement of its own that the \
                 walk does not copy: the call casts them wherever it stands (a Polars bug candidate, #292)",
            )
            .saying_one_of(&[
                "filter predicate must be of type",
                "invalid series dtype: expected `Boolean`",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("function", "polars.mean_horizontal"),
                "Polars resolves the mean of one decimal to a float and gives the decimal at \
                 execution, a disagreement of its own that the tables record as the refusal \"the \
                 schema says Float64 and the rows give Decimal\", which the walk keeps (a Polars \
                 bug candidate, #292)",
            )
            .saying("the schema says Float"),
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().one_of("function", FUNCTIONS_OF_NO_EXPRESSIONS),
                "a call of no expression: the parameter `exprs` is needed, which the catalogue \
                 marks and refuses the call when it builds the step, as Polars refuses it (a \
                 compute error, \"cannot return empty fold because the number of output rows is \
                 unknown\", in Python and through the engine); the walk allows it (#259)",
            )
            .saying("Required parameter `exprs` is not set"),
        ]
        .map(Known::shared),
    );
    known.extend(super::value_methods::known_operands());
    known
}

#[test]
fn a_call_of_no_expression_is_what_polars_says() {
    no_expressions_grid().assert_agree(&known(), 0);
}

#[test]
fn every_class_of_one_expression_is_what_polars_says() {
    ones_grid().assert_agree(&known(), 1_000);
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
fn the_name_each_call_gives_is_what_polars_says() {
    names_grid().assert_agree(&known(), 70);
}

#[test]
fn every_unit_zone_and_precision_is_what_polars_says() {
    units_grid().assert_agree(&known(), 1_000);
}

#[test]
fn three_expressions_are_what_polars_says() {
    threes_grid().assert_agree(&known(), 1_000);
}

#[test]
fn more_than_three_expressions_are_what_polars_says() {
    many_grid().assert_agree(&known(), 100);
}

#[test]
fn every_boolean_parameter_is_what_polars_says() {
    boolean_parameters_grid().assert_agree(&known(), 100);
}

#[test]
fn every_separator_is_what_polars_says() {
    separators_grid().assert_agree(&known(), 100);
}

#[test]
fn a_horizontal_function_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 1_000);
}
