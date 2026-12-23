//! The grids of this file hold seven functions to Polars. Some of these functions count the rows,
//! gather expressions or write a string from them. Others give the indices where a condition holds,
//! or the order of the rows. The grids check that the walk and Polars both allow or both refuse the
//! step of each cell.
//!
//! The functions are `polars.len`, which gives the number of rows of its context as a scalar;
//! `polars.concat_list` and `polars.concat_arr`, which gather the values of each row of several
//! expressions into a list or into an array whose width is the sum of the widths of its arguments;
//! `polars.list`, which collects the values of each row into a list, each value one element, a
//! list included;
//! `polars.format`, which writes a string from a template and the values of its expressions;
//! `polars.arg_where`, which gives the indices where a condition is true, and `polars.arg_sort_by`,
//! which gives, for each position in the order the rows would take if they were sorted by several
//! expressions, the row that takes it.
//!
//! Python refuses no argument of these before Polars is asked, as `len.py`, `as_datatype.py` and
//! `lazy.py` read, but `arg_sort_by`, whose `extend_bool` refuses a list of Booleans that is not as
//! long as its expressions, and `arg_where`, which reads `eager`: each parses its arguments into
//! expressions, a list given as the first argument is the same call as its items given one by one,
//! and a string is a column. Polars' own `format` reads a template and refuses it when the
//! expressions are built: a brace that opens or closes no placeholder, a placeholder for no
//! expression and an expression for no placeholder. `concat_arr` refuses what is not of one dtype
//! before execution, and `arg_where` reads a condition that is a Boolean.
//!
//! What the grids cross:
//!
//! - no expression, for the functions that Python lets be written so, which are `len` and `format`;
//! - one expression: a column of every class and dtype of the world, lists, arrays and structs
//!   included, and how it is given: the column, a scalar of it, its first row, which runs on a
//!   table of no rows and has no null among its values, a literal of the class, and a null of its
//!   dtype;
//! - two expressions: every class beside every class, each a column, and the second of each form: a
//!   column of every class in every form, a numeric literal at the edges of the integers and of the
//!   floats given each dtype or no explicit dtype, and a null given each dtype or no explicit
//!   dtype, beside a first expression of a few classes in every form;
//! - two expressions of every time unit, every time zone and every precision a datetime, a duration
//!   and a decimal have, each beside each: the dtype a call gives is held to Polars in full there;
//! - arrays and lists of datetimes, durations and decimals, of time zones and of precisions that
//!   differ, and of those that nest one in another, gathered by `concat_list`, `concat_arr` and
//!   `list` beside one another: the time unit, the time zone and the precision are read at every
//!   depth;
//! - arrays of widths that differ, one to five, beside arrays of other inner dtypes, a list and a
//!   null: `concat_arr` gives an array as wide as all of them together;
//! - three expressions, and a call of more, each a column of one of the classes that are listed
//!   below, and a call of more whose datetimes, durations and decimals are of different time units,
//!   time zones and precisions;
//! - each Boolean parameter of `arg_sort_by`, `descending`, `nulls_last` and `maintain_order`, not
//!   set, true and false, beside a first expression of every class and a second of every class;
//! - the template of `format`: the framework's strings, and the shapes of a brace: a placeholder, a
//!   doubled brace, a brace that opens or closes no placeholder, a placeholder that holds an index,
//!   a name or a specification, each with no expression, one, two and three;
//! - how many values each expression is: the rows of the table, a scalar of it, its first row, two
//!   values, a scalar that a sum gives, a literal, a null, a numeric literal and the count of the
//!   rows, in a select and in `with_columns`, alone and beside a column of the table;
//! - the name each call gives, by a select that holds a column beside it;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate;
//! - each of Polars' engines, for `list`: every class beside every class, every form of a second
//!   expression, every count, time zone, unit and precision, the lists and arrays of them, made of
//!   a column and stored, the arrays of widths that differ and every context.
//!
//! Polars is asked as a step, on a table of three rows and on an empty table, as the tables count a
//! combination. A cell is agreed on where the walk and Polars both allow it with the dtype Polars
//! gives, the full name of it where both allow the call in a select, or both refuse it, and the
//! dtype of the schema is compared even where execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - `concat_list`, `concat_arr`, `list` and `arg_sort_by` take their first expression as `exprs`,
//!   which Python requires, so no call of no expression is written of them;
//! - `eager` of `arg_where` is in Python's signature and is not offered: it takes a Series, which a
//!   step does not hold, and `multithreaded` of `arg_sort_by` changes no result, so it is kept for
//!   Python's signature and not offered;
//! - the list form of `descending` and `nulls_last`, a Boolean for each expression, is not crossed
//!   here: the grids give one Boolean to every expression, and the `keys-boolean-parameters-*`
//!   grids of `keys_and_boolean_parameters.rs` cross the list form;
//! - the Boolean parameters, the templates, the widths and the number of expressions are crossed in
//!   a select only, and with the receivers that the rule of each reads: a context does not read an
//!   argument differently, and the grid of every context crosses each function with its base
//!   arguments;
//! - three expressions are crossed with integers, floats, strings, Booleans, dates, naive datetimes
//!   and durations, a null, a decimal, a list, an array and a struct. A call of more is crossed
//!   with `Int64`, `Float64`, `String`, `Boolean`, `Datetime` of each time unit, naive and in UTC,
//!   `Duration` of each time unit, `Decimal` of two precisions, `Array(Int64, 2)` and
//!   `List(Int64)`: the grid of the pairs crosses every column of the world beside every column in
//!   a full run, and one column of each dtype group beside one of each in a quick run;
//! - the widths are crossed with integers, floats, strings and Booleans, a list and a null, which
//!   decide the supertype of `concat_arr`, `concat_list` and `list`: the grid of the pairs crosses
//!   every column of the world beside every column in a full run, and one column of each dtype
//!   group beside one of each in a quick run, at the one width the world's arrays have;
//! - no step makes an empty array, so no width of 0 is written.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, known_unbuildable, select};
use super::two_expressions::{
    ONE_VALUE, SELECT_ONLY_ARGUMENTS, STREAMING, THE_PAIRS_CROSS_EVERY_COLUMN, counts,
    first_row_in_a_step_of_the_table, of_every_unit, own_receivers, question as asked,
    second_of_every_unit,
};
use super::value_methods::{Operand, operand_forms, operands};

/// A function of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Len,
    ConcatList,
    ConcatArr,
    List,
    Format,
    ArgWhere,
    ArgSortBy,
}

impl Which {
    const ALL: [Self; 7] = [
        Self::Len,
        Self::ConcatList,
        Self::ConcatArr,
        Self::List,
        Self::Format,
        Self::ArgWhere,
        Self::ArgSortBy,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Len => "polars.len",
            Self::ConcatList => "polars.concat_list",
            Self::ConcatArr => "polars.concat_arr",
            Self::List => "polars.list",
            Self::Format => "polars.format",
            Self::ArgWhere => "polars.arg_where",
            Self::ArgSortBy => "polars.arg_sort_by",
        }
    }

    /// Whether the function takes expressions, one or several.
    const fn takes_expressions(self) -> bool {
        !matches!(self, Self::Len)
    }

    /// Whether the function takes several expressions, as a pair of them is a call of it.
    const fn takes_several(self) -> bool {
        matches!(
            self,
            Self::ConcatList | Self::ConcatArr | Self::List | Self::Format | Self::ArgSortBy
        )
    }

    /// Whether Python takes the first expression as a parameter of its own, `exprs`, and the rest
    /// as `*more_exprs`, so that a call of no expression cannot be written.
    const fn first_is_required(self) -> bool {
        matches!(
            self,
            Self::ConcatList | Self::ConcatArr | Self::List | Self::ArgSortBy
        )
    }

    /// Whether the function is told how to order, by Booleans.
    const fn orders(self) -> bool {
        matches!(self, Self::ArgSortBy)
    }
}

/// Every function that keeps as an axis named `name`, and the rest left out for `why`.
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

/// The functions that take several expressions.
fn several(name: &'static str) -> Choices<Which> {
    functions(
        name,
        Which::takes_several,
        "it takes no more than one expression, so no pair of them is a call of it",
    )
}

/// The functions that take an expression.
fn expressing(name: &'static str) -> Choices<Which> {
    functions(
        name,
        Which::takes_expressions,
        "it takes no expression, which `polars.len` does not",
    )
}

/// An expression a call is given.
#[derive(Debug, Clone)]
enum Argument {
    /// An operand, and the methods after it.
    Of(Operand, Vec<Value>),
    /// The count of the rows, `polars.len`.
    Len,
    /// An array as wide as `usize` of the column, which `concat_arr` makes of it.
    Array(Column, usize),
    /// The column wrapped in each of the shapes in turn, the first inside: a list that
    /// `concat_list` makes of it, or an array that `concat_arr` makes of two of it.
    Nested(Column, Vec<Wrap>),
}

/// How a column of a dtype with a unit, a zone or a precision is wrapped to make the element of a
/// list or an array of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrap {
    /// A list of it, which `concat_list` of it gives.
    List,
    /// An array of two of it, which `concat_arr` of it twice gives.
    Array,
}

impl Argument {
    fn column(column: &Column) -> Self {
        Self::Of(Operand::Column(column.clone(), Form::Column), Vec::new())
    }
}

/// What stands beside the call in a select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    /// No item: the call is the one item.
    Nothing,
    /// A column of the table, which has the rows the table has.
    AColumn,
}

/// What a cell asks: one call of a function, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    /// The expressions the function is given, in order.
    arguments: Vec<Argument>,
    /// The template of `format`, where the cell sets it: a `{}` for each expression otherwise.
    template: Option<String>,
    descending: Option<bool>,
    nulls_last: Option<bool>,
    maintain_order: Option<bool>,
    beside: Beside,
    /// Whether the call stands in `with_columns` and not in `select`, where the context is a
    /// select.
    with_columns: bool,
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

/// The arguments of a call of `concat_arr` given `held`, the first as `exprs` and the rest as
/// `more_exprs`.
fn gathered(held: Vec<Value>) -> Value {
    let mut arguments = Map::new();
    let mut held = held.into_iter();
    if let Some(first) = held.next() {
        arguments.insert("exprs".to_owned(), first);
    }
    let more: Vec<Value> = held.collect();
    if !more.is_empty() {
        arguments.insert("more_exprs".to_owned(), many(more));
    }
    Value::Object(arguments)
}

/// The expression an argument is, as an argument of the call at `expression_context`.
fn argument_expression(
    argument: &Argument,
    expression_context: ExpressionContext,
) -> Result<Value, String> {
    match argument {
        Argument::Of(operand, methods) => {
            let held = operand_expression(operand, expression_context)?;
            Ok(if methods.is_empty() {
                held
            } else {
                then(held, methods.clone())
            })
        }
        Argument::Len => Ok(expression_from(call("polars.len", json!({})), Vec::new())),
        Argument::Nested(held, wraps) => {
            let mut held = operand_expression(
                &Operand::Column(held.clone(), Form::Column),
                expression_context,
            )?;
            for wrap in wraps {
                held = match wrap {
                    Wrap::List => expression_from(
                        call("polars.concat_list", gathered(vec![held])),
                        Vec::new(),
                    ),
                    Wrap::Array => expression_from(
                        call("polars.concat_arr", gathered(vec![held.clone(), held])),
                        Vec::new(),
                    ),
                };
            }
            Ok(held)
        }
        Argument::Array(held, width) => {
            let mut items = Vec::new();
            for _ in 0..*width {
                items.push(operand_expression(
                    &Operand::Column(held.clone(), Form::Column),
                    expression_context,
                )?);
            }
            Ok(expression_from(
                call("polars.concat_arr", gathered(items)),
                Vec::new(),
            ))
        }
    }
}

/// The column an argument reads, where it reads one.
fn argument_column(argument: &Argument) -> Option<&Column> {
    match argument {
        Argument::Of(Operand::Column(held, _), _)
        | Argument::Array(held, _)
        | Argument::Nested(held, _) => Some(held),
        Argument::Of(Operand::Literal(..), _) | Argument::Len => None,
    }
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let mut held = Vec::new();
    for argument in &spec.arguments {
        held.push(argument_expression(argument, spec.expression_context)?);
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
    let mut arguments = match spec.which {
        Which::Len => Value::Object(Map::new()),
        Which::ConcatList | Which::ConcatArr | Which::List | Which::ArgSortBy => gathered(held),
        Which::ArgWhere => {
            let mut arguments = Map::new();
            if let Some(condition) = held.into_iter().next() {
                arguments.insert("condition".to_owned(), condition);
            }
            Value::Object(arguments)
        }
        Which::Format => {
            let mut arguments = Map::new();
            let template = spec
                .template
                .clone()
                .unwrap_or_else(|| "{}".repeat(spec.arguments.len()));
            arguments.insert("f_string".to_owned(), doc::string(&template));
            if !held.is_empty() {
                arguments.insert("args".to_owned(), many(held));
            }
            Value::Object(arguments)
        }
    };
    if spec.which.orders() {
        for (name, set) in [
            ("descending", spec.descending),
            ("nulls_last", spec.nulls_last),
            ("maintain_order", spec.maintain_order),
        ] {
            if let (Some(set), Some(arguments)) = (set, arguments.as_object_mut()) {
                arguments.insert(name.to_owned(), doc::boolean(set));
            }
        }
    }
    Ok(expression_from(
        call(spec.which.id(), arguments),
        Vec::new(),
    ))
}

/// The context of an item of `select`.
fn select_context() -> dageist_catalog::allowed::Context {
    dageist_catalog::allowed::Context::step(dageist_catalog::allowed::Outer::Select)
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels: Vec<&str> = Vec::new();
    for argument in &spec.arguments {
        if let Some(held) = argument_column(argument) {
            labels.push(held.label.as_str());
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
    arguments: Vec<Argument>,
    template: Option<String>,
    descending: Option<bool>,
    nulls_last: Option<bool>,
    maintain_order: Option<bool>,
    beside: Beside,
    with_columns: bool,
    expression_context: Option<ExpressionContext>,
    first_zone: Option<&'static str>,
    second_zone: Option<&'static str>,
    /// The engine of Polars that executes the step, where a grid crosses the engines.
    engine: Option<Engine>,
}

impl Default for Point {
    fn default() -> Self {
        Self {
            which: None,
            arguments: Vec::new(),
            template: None,
            descending: None,
            nulls_last: None,
            maintain_order: None,
            beside: Beside::Nothing,
            with_columns: false,
            expression_context: None,
            first_zone: None,
            second_zone: None,
            engine: None,
        }
    }
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no function")?,
            arguments: self.arguments.clone(),
            template: self.template.clone(),
            descending: self.descending,
            nulls_last: self.nulls_last,
            maintain_order: self.maintain_order,
            beside: self.beside,
            with_columns: self.with_columns,
            expression_context: self.expression_context.unwrap_or_else(select),
            first_zone: self.first_zone,
            second_zone: self.second_zone,
        })
    }

    /// The function is the one given, with no other argument set.
    fn call(&mut self, which: Which) {
        self.which = Some(which);
        self.descending = None;
        self.nulls_last = None;
        self.maintain_order = None;
    }

    /// The expression at `at` is `argument`, instead of what it was, and the ones before it are the
    /// column of `Int64` where there are none.
    fn give(&mut self, at: usize, argument: Argument) {
        while self.arguments.len() <= at {
            self.arguments.push(base_argument());
        }
        self.arguments[at] = argument;
    }

    /// The first expression is `column`, a column.
    fn receive(&mut self, column: &Column) {
        self.give(0, Argument::column(column));
    }

    /// The first expression is given as `form`, where it is a column.
    fn form(&mut self, form: Form) {
        if let Some(Argument::Of(Operand::Column(_, held), _)) = self.arguments.first_mut() {
            *held = form;
        }
    }
}

/// What an expression is by default: a column of `Int64`.
fn base_argument() -> Argument {
    Argument::column(World::get().column("Int64"))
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
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// The verdicts of `grid`, each cell asked of the engine Polars picks.
fn judged_as_picked(grid: Grid<Point>) -> Verdicts<Outcome> {
    let question = question();
    grid.judge(|point| judged(point, &question))
}

/// The verdicts of `grid` in each engine of Polars.
fn judged_in_each_engine(grid: Grid<Point>) -> Verdicts<Outcome> {
    judged_as_picked(grid.axis(axes::engines(), |point, engine| {
        point.engine = Some(*engine);
    }))
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The classes that three expressions are crossed with: integers, floats, strings, Booleans, dates,
/// naive datetimes and durations, a null, a decimal, a list, an array and a struct.
const OF_EACH_DTYPE: [&str; 13] = [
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
    "Array(Int64, 2)",
    "Struct(x: Int64, y: String)",
];

/// The columns that three expressions are crossed with.
fn of_each_dtype(name: &'static str) -> Choices<Column> {
    World::get().classes(name).keep_unless(|label, _| {
        (!OF_EACH_DTYPE.contains(&label)).then(|| {
            format!(
                "three expressions are crossed with integers, floats, strings, Booleans, dates, \
                 naive datetimes and durations, a null, a decimal, a list, an array and a struct: \
                 {THE_PAIRS_CROSS_EVERY_COLUMN}"
            )
        })
    })
}

/// The grid of a call of no expression.
fn no_expressions_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-no-expressions")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| !which.first_is_required() && which != Which::ArgWhere,
                "Python requires the first expression of it, as `exprs` or as `condition`, so no \
                 call of no expression is written",
            ),
            |point, which| {
                point.call(*which);
                point.arguments.clear();
            },
        )
        .judge(|point| judged(point, &question))
}

/// The grid of one expression: every class of it in every form.
fn ones_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-ones")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(expressing("function"), |point, which| point.call(*which))
        .axis(receivers(), |point, receiver| point.receive(receiver))
        .axis(operand_forms(), |point, form| point.form(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of two expressions: every class beside every class, each a column.
fn pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(several("function"), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(World::get().columns_of_run("operand"), |point, second| {
            point.give(1, Argument::column(second));
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the forms of the second expression, beside a first of a few classes in every form.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(several("function"), |point, which| point.call(*which))
        .axis(own_receivers(), |point, first| point.receive(first))
        .axis(operand_forms(), |point, form| point.form(*form))
        .axis(operands("operand"), |point, second| {
            point.give(1, Argument::Of(second.clone(), Vec::new()));
        })
        .judge(|point| judged(point, &question))
}

/// The axes of the grid `gathering-zones`, of the functions of `functions`.
fn zones_axes(name: &'static str, functions: Choices<Which>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(functions, |point, which| point.call(*which))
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
                point.give(0, Argument::column(&datetime));
                point.give(1, Argument::column(&datetime));
                point.first_zone = *first;
                point.second_zone = *second;
            },
        )
}

/// The grid of two datetimes in a time zone each: Polars finds no supertype of two time zones.
fn zones_grid() -> Verdicts<Outcome> {
    judged_as_picked(zones_axes("gathering-zones", several("function")))
}

/// The axes of the grid `gathering-units`, of the functions of `functions`.
fn units_axes(name: &'static str, functions: Choices<Which>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(functions, |point, which| point.call(*which))
        .axis(of_every_unit("receiver"), |point, first| {
            point.receive(first);
        })
        .axis(second_of_every_unit(), |point, second| {
            point.give(1, Argument::Of(second.clone(), Vec::new()));
        })
}

/// The grid of two expressions of every time unit, time zone and precision, the second also a
/// literal.
fn units_grid() -> Verdicts<Outcome> {
    judged_as_picked(units_axes("gathering-units", several("function")))
}

/// The shapes the element of a list or an array is wrapped in: no shape, an array of two, a list, a
/// list of arrays of two and an array of two lists.
fn nestings() -> [(&'static str, Vec<Wrap>); 5] {
    [
        ("itself", Vec::new()),
        ("in an array", vec![Wrap::Array]),
        ("in a list", vec![Wrap::List]),
        ("in an array in a list", vec![Wrap::Array, Wrap::List]),
        ("in a list in an array", vec![Wrap::List, Wrap::Array]),
    ]
}

/// A column of every unit, zone and precision, as it is, in an array, in a list and in each inside
/// the other: the dtype that a list or an array gathers has them at every depth.
fn nested(name: &'static str) -> Choices<Argument> {
    let mut axis = Choices::new(name);
    for (label, column) in of_every_unit(name).iter() {
        for (how, wraps) in nestings() {
            axis = axis.with(
                format!("{label} {how}"),
                Argument::Nested(column.clone(), wraps),
            );
        }
    }
    left_out_of_the_nestings(axis)
}

/// The nestings and the elements an axis of lists and arrays leaves out, each with why.
fn left_out_of_the_nestings(axis: Choices<Argument>) -> Choices<Argument> {
    axis.leave_out(
        "a zone other than UTC",
        "the time zone is read where the tables measure the datetimes in a list or an array, as \
         for UTC, and a time-zone-aware datetime deeper is refused by element-dtype-is-measured",
    )
    .leave_out(
        "an element of another class",
        format!("it carries no unit, zone or precision, and {THE_PAIRS_CROSS_EVERY_COLUMN}"),
    )
    .leave_out(
        "an array of another width",
        "the width of an array carries no unit, zone or precision, which is what this axis varies",
    )
    .leave_out(
        "a list in a list, an array in an array, or deeper",
        "the tables have no class for them, so the walk cannot tell what a call gives of one and \
         does not offer it (#237)",
    )
}

/// The lines of the grid of the lists and the arrays: what the walk is told apart from the tables
/// there.
fn nested_known() -> Vec<Known<Kind>> {
    let measured = "the tables do not measure the method on a list or an array of that inner \
                    dtype, which Polars may panic on, so the rule element-dtype-is-measured leaves \
                    it out: stricter by design";
    let no_class = "the tables have no class for a list of an array or an array of a list, so the \
                    walk cannot tell what a call gives of one or whether it takes it, and does not \
                    offer it (#237)";
    let mut known = known();
    for axis in ["first", "second"] {
        known.push(Known::shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of(axis, [" in an array", " in a list"]),
                measured,
            )
            .saying("rule element-dtype-is-measured"),
        ));
        known.push(Known::shared(
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new()
                    .contains_one_of(axis, [" in an array in a list", " in a list in an array"]),
                no_class,
            )
            .saying("the dtype of an argument of"),
        ));
    }
    known
}

/// The axes of the grid `gathering-nested`, of the functions of `functions`.
fn nested_axes(name: &'static str, functions: Choices<Which>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(functions, |point, which| point.call(*which))
        .axis(nested("first"), |point, argument| {
            point.give(0, argument.clone())
        })
        .axis(nested("second"), |point, argument| {
            point.give(1, argument.clone())
        })
}

/// The grid of two expressions that hold a unit, a zone or a precision at some depth of a list or
/// an array, each beside each: the supertype that `concat_list` and `concat_arr` take is held to
/// Polars in full.
fn nested_grid() -> Verdicts<Outcome> {
    judged_as_picked(nested_axes(
        "gathering-nested",
        functions(
            "function",
            |which| matches!(which, Which::ConcatList | Which::ConcatArr | Which::List),
            "its result is no list or array that its expressions' elements decide",
        ),
    ))
}

/// An expression for the grid of the widths: a column, an array of the world, an array of a width
/// that `concat_arr` makes of copies of a column, a list and a null. It holds the classes that
/// decide the supertype of `concat_arr` and `concat_list`, and no array of width 0.
fn widths(name: &'static str) -> Choices<Argument> {
    let world = World::get();
    Choices::new(name)
        .with("integers", Argument::column(world.column("Int64")))
        .with(
            "an array of 2 integers",
            Argument::column(world.column("Array(Int64, 2)")),
        )
        .with(
            "an array of 1 integer",
            Argument::Array(world.column("Int64").clone(), 1),
        )
        .with(
            "an array of 3 integers",
            Argument::Array(world.column("Int64").clone(), 3),
        )
        .with(
            "an array of 5 integers",
            Argument::Array(world.column("Int64").clone(), 5),
        )
        .with(
            "an array of 3 floats",
            Argument::Array(world.column("Float64").clone(), 3),
        )
        .with(
            "an array of 3 strings",
            Argument::Array(world.column("String").clone(), 3),
        )
        .with(
            "an array of 3 Booleans",
            Argument::Array(world.column("Boolean").clone(), 3),
        )
        .with(
            "a list of integers",
            Argument::column(world.column("List(Int64)")),
        )
        .with("a null", Argument::column(world.column("Null")))
        .leave_out(
            "every other class",
            format!(
                "the widths are crossed with integers, floats, strings and Booleans, a list and a \
                 null, which decide the supertype of `concat_arr` and `concat_list`: \
                 {THE_PAIRS_CROSS_EVERY_COLUMN}, at the one width the world's arrays have"
            ),
        )
        .leave_out(
            "an array of width 0",
            "no step makes an empty array, so no width of 0 is written",
        )
}

/// The axes of the grid `gathering-widths`, of the functions of `functions`.
fn widths_axes(name: &'static str, functions: Choices<Which>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(functions, |point, which| point.call(*which))
        .axis(widths("first"), |point, argument| {
            point.give(0, argument.clone())
        })
        .axis(widths("second"), |point, argument| {
            point.give(1, argument.clone())
        })
}

/// The grid of arrays of widths that differ, beside integers, arrays of other inner dtypes, a list
/// and a null.
fn widths_grid() -> Verdicts<Outcome> {
    judged_as_picked(widths_axes(
        "gathering-widths",
        functions(
            "function",
            |which| matches!(which, Which::ConcatList | Which::ConcatArr | Which::List),
            "its result is no array or list whose width or elements the widths of its \
                 expressions decide",
        ),
    ))
}

/// The grid of three expressions, each a column of a class of [`OF_EACH_DTYPE`].
fn threes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-threes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(several("function"), |point, which| point.call(*which))
        .axis(of_each_dtype("first"), |point, column| {
            point.give(0, Argument::column(column));
        })
        .axis(of_each_dtype("second"), |point, column| {
            point.give(1, Argument::column(column));
        })
        .axis(of_each_dtype("third"), |point, column| {
            point.give(2, Argument::column(column));
        })
        .judge(|point| judged(point, &question))
}

/// How many expressions a call of more than three is given, and the classes of them: `Int64`,
/// `Float64`, `String`, `Boolean`, `Datetime` of each time unit, naive and in UTC, `Duration` of
/// each time unit, `Decimal` of two precisions, `Array(Int64, 2)` and `List(Int64)`.
fn many_expressions() -> Choices<Vec<&'static str>> {
    let mut axis = Choices::new("expressions");
    for count in [4_usize, 5, 8] {
        for (label, classes) in [
            ("integers", vec!["Int64"]),
            ("integers and floats", vec!["Int64", "Float64"]),
            ("integers and strings", vec!["Int64", "String"]),
            ("Booleans", vec!["Boolean"]),
            ("datetimes", vec!["Datetime(us)"]),
            (
                "datetimes of every unit",
                vec!["Datetime(ms)", "Datetime(us)", "Datetime(ns)"],
            ),
            (
                "datetimes of every unit in a zone",
                vec![
                    "Datetime(ms, UTC)",
                    "Datetime(us, UTC)",
                    "Datetime(ns, UTC)",
                ],
            ),
            (
                "durations of every unit",
                vec!["Duration(ms)", "Duration(us)", "Duration(ns)"],
            ),
            (
                "decimals of two precisions",
                vec!["Decimal(10, 2)", "Decimal(38, 10)"],
            ),
            ("arrays of 2", vec!["Array(Int64, 2)"]),
            ("lists", vec!["List(Int64)"]),
        ] {
            let held: Vec<&'static str> =
                (0..count).map(|at| classes[at % classes.len()]).collect();
            axis = axis.with(format!("{count} {label}"), held);
        }
    }
    axis.leave_out(
        "every other class",
        format!(
            "a call of more than three expressions is crossed with `Int64`, `Float64`, `String`, \
             `Boolean`, `Datetime` of each time unit, naive and in UTC, `Duration` of each time \
             unit, `Decimal` of two precisions, `Array(Int64, 2)` and `List(Int64)`: \
             {THE_PAIRS_CROSS_EVERY_COLUMN}"
        ),
    )
}

/// The grid of a call of more than three expressions.
fn many_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-many")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(several("function"), |point, which| point.call(*which))
        .axis(many_expressions(), |point, classes| {
            point.arguments = classes
                .iter()
                .map(|label| Argument::column(World::get().column(label)))
                .collect();
        })
        .judge(|point| judged(point, &question))
}

/// Why the grids of the Boolean parameters of `arg_sort_by` leave out the list form of
/// `descending` and `nulls_last`.
const NOT_A_LIST_OF_BOOLEANS: &str = "the grid gives one Boolean to every expression, and not a \
     Boolean for each expression: the grids `keys-boolean-parameters-one`, \
     `keys-boolean-parameters-two` and `keys-boolean-parameters-three` of \
     `keys_and_boolean_parameters.rs` cross a list of Booleans for `descending` and \
     `nulls_last` of `arg_sort_by`";

/// Why the grids of the Boolean parameters of `arg_sort_by` leave out `multithreaded`.
const NOT_MULTITHREADED: &str = "`multithreaded` changes no result, so it is kept for Python's \
     signature and not offered";

/// The three ways a Boolean parameter is given: not at all, true and false.
fn boolean_settings(name: &'static str) -> Choices<Option<bool>> {
    Choices::of(
        name,
        [
            ("not set", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

/// The Boolean parameters of `arg_sort_by`, each alone and together, set and not set. `descending`
/// and `nulls_last` are one Boolean for every expression, and `multithreaded` is not crossed.
fn boolean_parameter_settings() -> Choices<(Option<bool>, Option<bool>, Option<bool>)> {
    Choices::new("Boolean parameters")
        .with("none set", (None, None, None))
        .with("descending", (Some(true), None, None))
        .with("descending false", (Some(false), None, None))
        .with("nulls_last", (None, Some(true), None))
        .with("nulls_last false", (None, Some(false), None))
        .with("maintain_order", (None, None, Some(true)))
        .with("maintain_order false", (None, None, Some(false)))
        .with("descending and nulls_last", (Some(true), Some(true), None))
        .with(
            "descending and maintain_order",
            (Some(true), None, Some(true)),
        )
        .with(
            "nulls_last and maintain_order",
            (None, Some(true), Some(true)),
        )
        .with("all three", (Some(true), Some(true), Some(true)))
        .leave_out("a list of Booleans", NOT_A_LIST_OF_BOOLEANS)
        .leave_out("multithreaded", NOT_MULTITHREADED)
}

/// The grid of the Boolean parameters of `arg_sort_by`, beside a first expression of every class
/// and a second of every class.
fn boolean_parameters_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-boolean-parameters")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                Which::orders,
                "it takes no Boolean parameter of how to order the rows",
            ),
            |point, which| point.call(*which),
        )
        .axis(
            boolean_parameter_settings(),
            |point, (descending, nulls_last, order)| {
                point.descending = *descending;
                point.nulls_last = *nulls_last;
                point.maintain_order = *order;
            },
        )
        .axis(receivers(), |point, first| point.receive(first))
        .axis(World::get().columns_of_run("operand"), |point, second| {
            point.give(1, Argument::column(second));
        })
        .judge(|point| judged(point, &question))
}

/// The Boolean parameters of `arg_sort_by` beside one expression in every form, and one given by
/// itself.
fn boolean_parameters_on_one_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-boolean-parameters-on-one")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                Which::orders,
                "it takes no Boolean parameter of how to order the rows",
            ),
            |point, which| point.call(*which),
        )
        .axis(
            boolean_settings("descending").leave_out("a list of Booleans", NOT_A_LIST_OF_BOOLEANS),
            |point, set| {
                point.descending = *set;
            },
        )
        .axis(
            boolean_settings("nulls_last").leave_out("a list of Booleans", NOT_A_LIST_OF_BOOLEANS),
            |point, set| {
                point.nulls_last = *set;
            },
        )
        .axis(
            boolean_settings("maintain_order").leave_out("multithreaded", NOT_MULTITHREADED),
            |point, set| {
                point.maintain_order = *set;
            },
        )
        .axis(receivers(), |point, first| point.receive(first))
        .axis(operand_forms(), |point, form| point.form(*form))
        .judge(|point| judged(point, &question))
}

/// The shapes of a brace in the template of `format`, each as a name and a string: what makes it a
/// shape is in its name.
fn brace_shapes() -> Vec<(&'static str, &'static str)> {
    vec![
        ("no brace", "abc"),
        ("one placeholder", "{}"),
        ("two placeholders", "{}{}"),
        ("three placeholders", "{}{}{}"),
        ("a placeholder within a string", "a {} b {} c"),
        ("a doubled open brace", "{{"),
        ("a doubled close brace", "}}"),
        ("an empty doubled pair", "{{}}"),
        ("a doubled pair around a placeholder", "{{{}}}"),
        ("a placeholder after a doubled open brace", "{{{}"),
        ("a placeholder before a doubled close brace", "{}}}"),
        ("an open brace that opens no placeholder", "{"),
        ("a close brace that closes no placeholder", "}"),
        ("a placeholder and an open brace", "{}{"),
        ("a placeholder and a close brace", "{}}"),
        ("three open braces", "{{{"),
        ("an index placeholder", "{0}"),
        ("index placeholders in order", "{0}{1}"),
        ("index placeholders reversed", "{1}{0}"),
        ("an index placeholder twice", "{0}{0}"),
        ("an index placeholder out of bounds", "{9}"),
        ("a placeholder and an index placeholder", "{}{0}"),
        ("an index placeholder and a placeholder", "{0}{}"),
        ("a name placeholder of a column", "{k}"),
        ("a name placeholder of no column", "{zz}"),
        ("a name that is no name", "{1x}"),
        ("a space between the braces", "{ }"),
        ("a name of a letter outside ASCII", "{é}"),
        ("a specification of digits", "{:.2f}"),
        ("a specification of integers", "{:d}"),
        ("a specification of strings", "{:s}"),
        ("an empty specification", "{:}"),
        ("a specification that is none", "{:zz}"),
        ("an index placeholder with a specification", "{0:>8}"),
        ("a name placeholder with an empty specification", "{k:}"),
    ]
}

/// The template of `format`: the framework's strings, which no brace is among, and the shapes of a
/// brace.
fn templates() -> Choices<String> {
    let mut axis = Choices::new("template");
    for (label, written) in literals::of_run(literals::edge_strings(), 6).iter() {
        let literals::Written::String(string) = written else {
            panic!("an edge of the strings is a string");
        };
        axis = axis.with(format!("the string {label}"), string.clone());
    }
    for (label, string) in brace_shapes() {
        axis = axis.with(label, string.to_owned());
    }
    axis
}

/// How many expressions `format` is given: none, one, two and three columns of integers.
fn expression_counts() -> Choices<usize> {
    Choices::of(
        "expressions",
        [("none", 0), ("one", 1), ("two", 2), ("three", 3)],
    )
    .leave_out(
        "a class other than integers",
        "the templates are crossed beside columns of integers, which `base_argument` gives: the \
         grid `gathering-template-classes` crosses three templates beside every column of the \
         world in a full run, and one column of each dtype group in a quick run",
    )
}

/// The grid of the template of `format`, beside none, one, two and three expressions.
fn templates_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-templates")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| which == Which::Format,
                "it takes no template",
            ),
            |point, which| point.call(*which),
        )
        .axis(templates(), |point, template| {
            point.template = Some(template.clone());
        })
        .axis(expression_counts(), |point, count| {
            point.arguments = (0..*count).map(|_| base_argument()).collect();
        })
        .judge(|point| judged(point, &question))
}

/// The template of `format` beside an expression of every class: a placeholder for each.
fn template_classes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-template-classes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| which == Which::Format,
                "it takes no template",
            ),
            |point, which| point.call(*which),
        )
        .axis(
            Choices::of(
                "template",
                [
                    ("a placeholder", "{}"),
                    ("a placeholder within a string", "<{}>"),
                    ("a specification", "{:.1f}"),
                ]
                .map(|(label, template)| (label, template.to_owned())),
            ),
            |point, template| point.template = Some(template.clone()),
        )
        .axis(receivers(), |point, first| point.receive(first))
        .axis(operand_forms(), |point, form| point.form(*form))
        .judge(|point| judged(point, &question))
}

/// How many values an expression is, with the count of the rows beside them.
fn counted(name: &'static str) -> Choices<Argument> {
    let mut axis = Choices::new(name);
    for (label, (operand, methods)) in counts(name).iter() {
        axis = axis.with(
            label.to_owned(),
            Argument::Of(operand.clone(), methods.clone()),
        );
    }
    axis.with("the count of the rows", Argument::Len)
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

/// The axes of the grid `gathering-counts`, of the functions of `functions`.
fn counts_axes(name: &'static str, functions: Choices<Which>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(functions, |point, which| point.call(*which))
        .axis(counted("first"), |point, argument| {
            point.give(0, argument.clone())
        })
        .axis(counted("second"), |point, argument| {
            point.give(1, argument.clone())
        })
        .axis(steps(), |point, (beside, with_columns)| {
            point.beside = *beside;
            point.with_columns = *with_columns;
        })
}

/// The grid of the counts of the two expressions, each beside the other, in a select and in
/// `with_columns`, alone and beside a column of the table.
fn counts_grid() -> Verdicts<Outcome> {
    judged_as_picked(counts_axes("gathering-counts", several("function")))
}

/// How many values a condition is: one Boolean per row, a scalar, its first row, two values, a
/// scalar that a call gives, a literal and a null. `eager` of `arg_where`, the parameter that
/// follows the condition, is not crossed.
fn counted_conditions(name: &'static str) -> Choices<Argument> {
    let booleans = || World::get().column("Boolean").clone();
    let held =
        |form: Form, methods: Vec<Value>| Argument::Of(Operand::Column(booleans(), form), methods);
    Choices::new(name)
        .with("a column", held(Form::Column, Vec::new()))
        .with("a scalar", held(Form::Scalar, Vec::new()))
        .with("the first row", held(Form::FirstRow, Vec::new()))
        .with(
            "two values",
            held(
                Form::Column,
                vec![call("Expr.head", json!({ "n": doc::integer_literal(2) }))],
            ),
        )
        .with(
            "a scalar of an aggregate",
            held(Form::Column, vec![call("Expr.any", json!({}))]),
        )
        .with("a literal", held(Form::Literal, Vec::new()))
        .with(
            "a null with an explicit dtype",
            held(Form::NullWithDtype, Vec::new()),
        )
        .leave_out(
            "eager",
            "`eager` of `arg_where` is in Python's signature and is not offered: it takes a \
             Series, which a step does not hold",
        )
}

/// The grid of the counts of the condition of `arg_where`.
fn condition_counts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-condition-counts")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| which == Which::ArgWhere,
                "it takes no condition",
            ),
            |point, which| point.call(*which),
        )
        .axis(counted_conditions("condition"), |point, argument| {
            point.give(0, argument.clone());
        })
        .axis(steps(), |point, (beside, with_columns)| {
            point.beside = *beside;
            point.with_columns = *with_columns;
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the count of the rows, which is a scalar, in a select and in `with_columns`, alone
/// and beside a column of the table.
fn len_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-len")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| which == Which::Len,
                "it is not the count of the rows",
            ),
            |point, which| {
                point.call(*which);
                point.arguments.clear();
            },
        )
        .axis(steps(), |point, (beside, with_columns)| {
            point.beside = *beside;
            point.with_columns = *with_columns;
        })
        .judge(|point| judged(point, &question))
}

/// What stands beside the call in the grid of the names: a field of the struct, read under a name.
#[derive(Debug, Clone, Copy)]
enum Named {
    /// No item.
    Nothing,
    /// The field `x`, which is the first expression of the call where the field is given first.
    TheField,
    /// A field renamed to the word the call is named by, whatever its expressions are.
    Renamed(&'static str),
}

/// What the first expression of a call is in the grid of the names.
#[derive(Debug, Clone, Copy)]
enum First {
    /// The field `x` of a struct.
    TheField,
    /// A column of integers.
    TheColumn,
    /// No expression: the call is given none.
    Nothing,
}

/// One cell of the grid of the names.
#[derive(Default)]
struct Names {
    which: Option<Which>,
    first: Option<First>,
    beside: Option<Named>,
}

impl Names {
    /// The case: a select of the call and, where a cell has one, the field the item beside reads.
    ///
    /// The first expression is the field `x` of a struct or a column of integers, so that the call
    /// is named after it where it is named after its first expression. The item beside is a field
    /// of the struct, read under the name the cell gives it: Polars refuses two items that write
    /// one name.
    fn case(&self) -> Result<Case, String> {
        let which = self.which.ok_or("no function")?;
        let first = self.first.ok_or("no first expression")?;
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
        // The condition of `arg_where` is a Boolean: the field or the column, that is not null.
        let boolean_of = |held: Value| then(held, [call("Expr.is_not_null", json!({}))]);
        let expression_of = |held: Value| {
            if which == Which::ArgWhere {
                boolean_of(held)
            } else {
                held
            }
        };
        let held = match first {
            First::TheField => expression_of(field("x")),
            First::TheColumn => expression_of(column(&integer.name)),
            First::Nothing => column(&integer.name),
        };
        let arguments = match (which, first) {
            (Which::Len, _) => json!({}),
            (Which::Format, First::Nothing) => json!({ "f_string": doc::string("a") }),
            (Which::Format, _) => {
                json!({ "f_string": doc::string("{}"), "args": many(vec![held]) })
            }
            (Which::ArgWhere, _) => json!({ "condition": held }),
            _ => gathered(vec![held, column(&integer.name)]),
        };
        let mut selected = vec![expression_from(call(which.id(), arguments), Vec::new())];
        match self.beside.unwrap_or(Named::Nothing) {
            Named::Nothing => {}
            Named::TheField => selected.push(field("x")),
            Named::Renamed(name) => selected.push(renamed(name)),
        }
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(selected) }),
            World::get().of(&[structs.label.as_str(), integer.label.as_str()]),
            Connections::new(),
        )
    }
}

/// The grid of the name each call gives, which Polars writes after the first of its expressions,
/// `literal` where the call has none and `len` for the count of the rows: a select that holds the
/// call and a field, which is read under the name of the first expression, under `len`, under
/// `literal` or under no name beside it. Polars refuses two items of a select that are named alike,
/// and the walk says it of the items that name a field.
fn names_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Names>::new("gathering-names")
        .axis(
            Choices::of("function", Which::ALL.map(|which| (which.id(), which))),
            |point, which| {
                point.which = Some(*which);
            },
        )
        .axis(
            Choices::of(
                "first",
                [
                    ("the field x", First::TheField),
                    ("a column", First::TheColumn),
                    ("no expression", First::Nothing),
                ],
            ),
            |point, first| point.first = Some(*first),
        )
        .axis(
            Choices::of(
                "beside",
                [
                    ("no item", Named::Nothing),
                    ("the field x", Named::TheField),
                    ("a field named len", Named::Renamed("len")),
                    ("a field named literal", Named::Renamed("literal")),
                ],
            ),
            |point, beside| point.beside = Some(*beside),
        )
        .judge(|point| question.judge(point.case()))
}

/// The grid of every context, for each function with a first expression of a few classes in every
/// form.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(expressing("function"), |point, which| {
            point.call(*which);
            point.give(1, base_argument());
        })
        .axis(own_receivers(), |point, first| point.receive(first))
        .axis(operand_forms(), |point, form| point.form(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of `list` in each engine of Polars: every class beside every class, each a column.
fn list_engine_pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-list-engines-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(listing(), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(World::get().columns_of_run("operand"), |point, second| {
            point.give(1, Argument::column(second));
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the forms of the second expression of `list`, beside a first of a few classes in
/// every form, in each engine of Polars.
fn list_engine_forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-list-engines-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(listing(), |point, which| point.call(*which))
        .axis(own_receivers(), |point, first| point.receive(first))
        .axis(operand_forms(), |point, form| point.form(*form))
        .axis(operands("operand"), |point, second| {
            point.give(1, Argument::Of(second.clone(), Vec::new()));
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| judged(point, &question))
}

/// The grid of every context of `list` in each engine of Polars.
fn list_engine_contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-list-engines-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(listing(), |point, which| {
            point.call(*which);
            point.give(1, base_argument());
        })
        .axis(own_receivers(), |point, first| point.receive(first))
        .axis(operand_forms(), |point, form| point.form(*form))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the counts of the two expressions of `list` in each engine of Polars.
fn list_engine_counts_grid() -> Verdicts<Outcome> {
    judged_in_each_engine(counts_axes("gathering-list-engines-counts", listing()))
}

/// The grid of the time zones of the two expressions of `list` in each engine of Polars.
fn list_engine_zones_grid() -> Verdicts<Outcome> {
    judged_in_each_engine(zones_axes("gathering-list-engines-zones", listing()))
}

/// The grid of the units, zones and precisions of the two expressions of `list` in each engine of
/// Polars.
fn list_engine_units_grid() -> Verdicts<Outcome> {
    judged_in_each_engine(units_axes("gathering-list-engines-units", listing()))
}

/// The grid of the lists and arrays that `list` collects, made of a column, in each engine of
/// Polars.
fn list_engine_nested_grid() -> Verdicts<Outcome> {
    judged_in_each_engine(nested_axes("gathering-list-engines-nested", listing()))
}

/// The grid of the lists and arrays that `list` collects, stored as columns, in each engine of
/// Polars.
fn list_engine_stored_grid() -> Verdicts<Outcome> {
    judged_in_each_engine(stored_axes("gathering-list-engines-stored", listing()))
}

/// The grid of arrays of widths that differ, collected by `list`, in each engine of Polars.
fn list_engine_widths_grid() -> Verdicts<Outcome> {
    judged_in_each_engine(widths_axes("gathering-list-engines-widths", listing()))
}

/// The lines of a grid of `list` in each engine, which the grid of the same name without the
/// engines holds too.
fn of_each_engine(known: Vec<Known<Kind>>) -> Vec<Known<Kind>> {
    known.into_iter().map(Known::shared).collect()
}

/// The lines of the first row beside a value that is one for the whole table, in the steps where
/// Polars' engines part on the two.
fn first_rows_where_the_engines_part() -> Vec<Known<Kind>> {
    let mut one_value = ONE_VALUE.to_vec();
    one_value.push("the count of the rows");
    let refused = "in a step that stands beside a column of the table or adds to it, what `list` \
                   gives of the first row and a value that is one for the whole table is one row \
                   that is no scalar, which Polars' in-memory engine refuses where the table has \
                   three rows and the streaming engine broadcasts: the walk reads the first row as \
                   a count the data decide and refuses the call, as the in-memory engine does \
                   (#430)";
    let not_known = "the walk leaves the dtype of what `list` gives of the first row and a numeric \
                     literal without an explicit dtype not known (#227) and says nothing of its \
                     count, where in a step that stands beside a column of the table or adds to it \
                     what Polars gives of the two is one row that is no scalar, which its \
                     in-memory engine refuses and its streaming engine broadcasts (#430)";
    [("first", "second"), ("second", "first")]
        .into_iter()
        .flat_map(|axes| {
            [
                first_row_in_a_step_of_the_table(
                    Kind::WalkRefusesOnly,
                    axes,
                    &one_value,
                    &STREAMING,
                    refused,
                )
                .saying("rule values-meet-in-count"),
                first_row_in_a_step_of_the_table(
                    Kind::CannotTellPolarsAllows,
                    axes,
                    &["a dynamic literal"],
                    &STREAMING,
                    not_known,
                )
                .saying("is not known"),
            ]
        })
        .collect()
}

#[test]
fn every_count_of_what_list_is_given_is_what_each_engine_of_polars_says() {
    let mut known = of_each_engine(known());
    known.extend(first_rows_where_the_engines_part());
    list_engine_counts_grid().assert_agree(&known, 500);
}

#[test]
fn two_time_zones_given_to_list_are_what_each_engine_of_polars_says() {
    list_engine_zones_grid().assert_agree(&of_each_engine(known()), 10);
}

#[test]
fn every_unit_zone_and_precision_given_to_list_is_what_each_engine_of_polars_says() {
    list_engine_units_grid().assert_agree(&of_each_engine(known()), 500);
}

#[test]
fn lists_and_arrays_given_to_list_are_what_each_engine_of_polars_says() {
    list_engine_nested_grid().assert_agree(&of_each_engine(nested_known()), 1_000);
}

#[test]
fn stored_lists_and_arrays_given_to_list_are_what_each_engine_of_polars_says() {
    list_engine_stored_grid().assert_agree(&of_each_engine(stored_known()), 400);
}

#[test]
fn arrays_of_widths_that_differ_given_to_list_are_what_each_engine_of_polars_says() {
    list_engine_widths_grid().assert_agree(&of_each_engine(known()), 100);
}

/// `list` alone, which the grids of the engines cross.
fn listing() -> Choices<Which> {
    functions(
        "function",
        |which| which == Which::List,
        "the grids of each engine are of `list` alone: the others are asked of the engine Polars \
         picks, in the grids of this file",
    )
}

#[test]
fn every_pair_given_to_list_is_what_each_engine_of_polars_says() {
    list_engine_pairs_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_form_given_to_list_is_what_each_engine_of_polars_says() {
    list_engine_forms_grid().assert_agree(&known(), 500);
}

#[test]
fn list_is_what_each_engine_of_polars_says_in_every_context() {
    list_engine_contexts_grid().assert_agree(&known(), 100);
}

/// The grid of every context, for the count of the rows.
fn len_contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("gathering-len-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            functions(
                "function",
                |which| which == Which::Len,
                "it is not the count of the rows",
            ),
            |point, which| {
                point.call(*which);
                point.arguments.clear();
            },
        )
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
        ]
        .map(Known::shared),
    );
    known.extend(counts_and_contexts().into_iter().map(Known::shared));
    known.extend(casts_and_panics());
    known.extend(super::value_methods::known_operands());
    known
}

/// The functions that share one reason for the first row: those of the grid other than the ranking
/// and the count of the rows.
const COUNTED_AS_SCALAR: [&str; 5] = [
    "polars.arg_where",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.format",
    "polars.list",
];

/// The four contexts of the first row, for the functions given, each excused for `reason`: the
/// first row is a scalar on a table that has a row, which a count the data decide cannot be told
/// from.
fn first_rows(functions: &[&str], reason: &'static str) -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("function", functions)
                .is("form", "the first row"),
            reason,
        )
        .saying_one_of(&["rule values-meet-in-count", "cannot end in"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("function", functions)
                .is("first", "the first row"),
            reason,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("function", functions)
                .is("second", "the first row"),
            reason,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("function", functions)
                .contains_one_of("operand", [" the first row"]),
            reason,
        )
        .saying("rule values-meet-in-count"),
    ]
}

/// The lines of the counts of the expressions, of the contexts and of what the walk is told apart
/// from the tables: where Polars lets a count by, and where it does not say.
fn counts_and_contexts() -> Vec<Known<Kind>> {
    let first_row = "the first row is a scalar on every table that has a row, which Polars \
                     broadcasts to the rows of the others or takes as a scalar, and the walk reads \
                     it as a count the data decide, which is neither a scalar nor the table's \
                     rows: stricter by design";
    let ranked_first_row = "the first row is a scalar on every table that has a row, which the \
                            in-memory engine refuses as the key of a ranking of the rows, as the \
                            key of a sort of a different length, and the streaming engine \
                            broadcasts and runs: the walk follows the in-memory engine and refuses \
                            it as a count the data decide, which is neither a scalar nor the \
                            table's rows: stricter than the streaming engine by design";
    let positions = "the indices of the true values of a scalar are one index or none, as the \
                     value decides, which the walk does not read: it takes the count as one the \
                     data decide, which is neither a scalar nor the table's rows, where Polars \
                     allows the value that is true: stricter by design";
    let without_dtype = "a numeric literal without an explicit dtype is an expression whose dtype the walk \
                leaves not known beside another, where Polars settles it beside the other \
                expression (#227)";
    let three = "for three expressions or more, Polars takes the supertype of one expression after \
                 another and casts each expression to it. The pairs of the tables do not give that \
                 dtype. Thus the walk gives no dtype for such a call whose expressions are of more \
                 than one class, and leaves it to Polars (#384)";
    let mut known = first_rows(&COUNTED_AS_SCALAR, first_row);
    known.extend(first_rows(&["polars.arg_sort_by"], ranked_first_row));
    known.extend(vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("function", "polars.arg_where").one_of(
                "condition",
                [
                    "a literal",
                    "a scalar",
                    "a scalar of an aggregate",
                    "the first row",
                    "two values",
                ],
            ),
            positions,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.arg_where")
                .one_of("form", ["a literal", "a scalar"]),
            positions,
        )
        .saying_one_of(&["rule values-meet-in-count", "cannot end in"]),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("function", "polars.arg_where")
                .is("context", "group_key")
                .one_of("form", ["a literal", "a null with an explicit dtype"]),
            "Polars' streaming engine panics when it builds the query plan of a grouping by the \
             indices of the true values of a scalar, where its in-memory engine answers (#292)",
        )
        .saying("lower_group_by.rs"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.arg_sort_by")
                .is("context", "pivot aggregate"),
            "Polars panics when it builds the positions that sort the values of a pivot's group, \
             whose first key has no name it can read, which the tables measure where the key is \
             what the group's values are called: the walk refuses what the tables measured, \
             where the grid's keys that are not the values of the group are named (a Polars bug \
             candidate, #292)",
        )
        .saying("unable to find root column name"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives one value per row of its group stand in a \
             pivot where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.format")
                .contains_one_of(
                    "template",
                    ["index placeholder", "name placeholder", "specification"],
                ),
            "Polars' `format` reads a placeholder that holds an index, a name or a specification, \
             as `{0}`, `{name}`, `{:.2f}` and `{:}`, and runs it, and the catalogue does not offer \
             it: the template writes `{}` for each expression and doubles a brace to write it, so \
             a placeholder other than `{}` is refused in the words that say so, \
             where a brace that opens or closes no placeholder and a count of placeholders that \
             differs from the expressions are refused in the words that name them; Polars refuses \
             a placeholder that holds another string too (`{ }`, `{a b}`), which the cells where \
             both refuse hold",
        )
        .saying("a placeholder other than `{}`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of(
                    "function",
                    ["polars.concat_arr", "polars.concat_list", "polars.list"],
                )
                .is("first", "a dynamic literal"),
            without_dtype,
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of(
                    "function",
                    ["polars.concat_arr", "polars.concat_list", "polars.list"],
                )
                .is("second", "a dynamic literal"),
            without_dtype,
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().starts("third", ""),
            three,
        )
        .saying("the supertype of three or more expressions of different dtypes is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().starts("expressions", ""),
            three,
        )
        .saying("the supertype of three or more expressions of different dtypes is not known"),
    ]);
    known
}

/// The lines of the dtypes Polars gives without casting a value, and of the panics it has on a
/// literal.
fn casts_and_panics() -> Vec<Known<Kind>> {
    let null_with_dtype = "Polars gives a null with an explicit dtype a Boolean, a string or the \
                      dtype of the expression beside it without casting any value, where the \
                      tables measure the unsupported cast of the non-null values of the dtype \
                      (#228)";
    let said = [
        "casting from ",
        "conversion from ",
        "cannot cast ",
        "must specify one field in the struct",
    ];
    let null_column = "a column of the dtype Null is null in every row, and Polars gives null for \
                       the whole call without casting the other expressions to a string, where the \
                       tables measure each expression that `format` is given on rows that hold \
                       values: the data decide";
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "function",
                    ["polars.concat_list", "polars.format", "polars.list"],
                )
                .is("form", "a null with an explicit dtype"),
            null_with_dtype,
        )
        .saying_one_of(&said),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "function",
                    ["polars.concat_list", "polars.format", "polars.list"],
                )
                .contains_one_of("operand", ["a null with an explicit dtype", "null as "]),
            null_with_dtype,
        )
        .saying_one_of(&said),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.format")
                .contains_one_of("operand", [" as Duration("]),
            "Polars formats a literal of a duration as the string of that scalar, where the \
             tables measure a column of durations, which it does not cast to a string (#258)",
        )
        .saying("casting from "),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.format")
                .is("receiver", "Null"),
            null_column,
        )
        .saying_one_of(&said),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.format")
                .is("operand", "Null"),
            null_column,
        )
        .saying_one_of(&said),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.format")
                .is("first", "Null"),
            null_column,
        )
        .saying_one_of(&said),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.format")
                .is("second", "Null"),
            null_column,
        )
        .saying_one_of(&said),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.format")
                .is("third", "Null"),
            null_column,
        )
        .saying_one_of(&said),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of(
                    "function",
                    ["polars.concat_list", "polars.format", "polars.list"],
                )
                .contains_one_of("operand", [" as Date", " as Datetime("]),
            "Polars panics where a date literal is out of the range of `Date`, or a datetime at \
             the edge of `Int64` is formatted, when it makes the value that it broadcasts to what \
             is beside it (#292)",
        )
        .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
    ]
    .into_iter()
    .map(Known::shared)
    .collect()
}

#[test]
fn a_call_of_no_expression_is_what_polars_says() {
    no_expressions_grid().assert_agree(&known(), 0);
}

#[test]
fn every_class_of_one_expression_is_what_polars_says() {
    ones_grid().assert_agree(&known(), 100);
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
fn every_unit_zone_and_precision_is_what_polars_says() {
    units_grid().assert_agree(&known(), 900);
}

/// The lists and the arrays of a datetime, a duration and a decimal of every time unit, time zone
/// and precision the world stores as columns, each as one: what a column of a table is, which a
/// call that gathers is given as it is and not made of what it gathers.
fn stored(name: &'static str) -> Choices<Argument> {
    let world = World::get();
    let columns = world.columns("column");
    let mut axis = Choices::new(name);
    for (label, dtype) in dageist_polars_fuzz::world::nested_units() {
        let column = columns
            .iter()
            .map(|(_, column)| column)
            .find(|column| column.dtype == dtype)
            .unwrap_or_else(|| panic!("the world stores no column of {label}"));
        axis = axis.with(label, Argument::column(column));
    }
    left_out_of_the_nestings(axis).leave_out(
        "a stored list or array of a date, an integer or a float",
        "it carries no unit, zone or precision; the nested axis holds each, made of a column",
    )
}

/// The axes of the grid `gathering-stored`, of the functions of `functions`.
fn stored_axes(name: &'static str, functions: Choices<Which>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(functions, |point, which| point.call(*which))
        .axis(stored("first"), |point, argument| {
            point.give(0, argument.clone())
        })
        .axis(stored("second"), |point, argument| {
            point.give(1, argument.clone())
        })
}

/// The grid of the lists and the arrays that the world stores as columns, each beside each.
fn stored_grid() -> Verdicts<Outcome> {
    judged_as_picked(stored_axes(
        "gathering-stored",
        functions(
            "function",
            |which| matches!(which, Which::ConcatList | Which::ConcatArr | Which::List),
            "its result is no list or array that its expressions' elements decide",
        ),
    ))
}

/// The lines of the grid of the stored lists and arrays.
fn stored_known() -> Vec<Known<Kind>> {
    let measured = "the tables do not measure the method on a list or an array of that inner \
                    dtype, which Polars may panic on, so the rule element-dtype-is-measured leaves \
                    it out: stricter by design";
    let mut known = known();
    for axis in ["first", "second"] {
        known.push(Known::shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of(axis, ["Datetime(", "Duration(", "Decimal("]),
                measured,
            )
            .saying("rule element-dtype-is-measured"),
        ));
    }
    known
}

#[test]
fn stored_lists_and_arrays_of_every_unit_zone_and_precision_are_what_polars_says() {
    stored_grid().assert_agree(&stored_known(), 400);
}

#[test]
fn lists_and_arrays_of_every_unit_zone_and_precision_are_what_polars_says() {
    nested_grid().assert_agree(&nested_known(), 5_000);
}

#[test]
fn arrays_of_widths_that_differ_are_what_polars_says() {
    widths_grid().assert_agree(&known(), 100);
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
fn every_boolean_parameter_of_arg_sort_by_is_what_polars_says() {
    boolean_parameters_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_boolean_parameter_of_arg_sort_by_beside_one_expression_is_what_polars_says() {
    boolean_parameters_on_one_grid().assert_agree(&known(), 500);
}

#[test]
fn every_template_of_format_is_what_polars_says() {
    templates_grid().assert_agree(&known(), 100);
}

#[test]
fn every_class_given_to_format_is_what_polars_says() {
    template_classes_grid().assert_agree(&known(), 100);
}

#[test]
fn every_count_of_what_a_function_is_given_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_count_of_the_condition_of_arg_where_is_what_polars_says() {
    condition_counts_grid().assert_agree(&known(), 20);
}

#[test]
fn the_count_of_the_rows_beside_the_table_is_what_polars_says() {
    len_grid().assert_agree(&known(), 4);
}

#[test]
fn the_name_each_call_gives_is_what_polars_says() {
    names_grid().assert_agree(&known(), 50);
}

#[test]
fn each_function_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 1_000);
}

#[test]
fn the_count_of_the_rows_is_what_polars_says_in_every_context() {
    len_contexts_grid().assert_agree(&known(), 10);
}
