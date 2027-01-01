//! The grids of this file hold `Expr.repeat_by` to Polars, and what `polars.list` and
//! `Expr.repeat_by` make of a numeric literal without an explicit dtype. They check that the walk
//! and Polars both allow or both refuse the step of each cell, and that the walk gives the dtype
//! that Polars gives.
//!
//! `repeat_by` gives each row a list of its value, as long as the count the row of `by` holds.
//! Polars reads `by` as a `UInt32`, broadcasts the two to one length and refuses no size before it
//! makes the lists, so each cell is asked only where the guard of the harness bounds its values:
//! `dageist_polars_fuzz::repeat_size`.
//!
//! Polars keeps a numeric literal without an explicit dtype dynamic in the list that either
//! function makes, so that a value taken out of the list again adapts to the column beside it:
//! `pl.lit(100)` in a list, taken out by `list.first` and added to an `Int8` column, gives `Int8`.
//! The walk keeps that fact or says that it cannot tell.
//!
//! The other facts of `polars.list` are held by the grids of `gathering.rs`.
//!
//! What the grids cross:
//!
//! - every column of the world as the receiver of `repeat_by` beside every column as `by`, one of
//!   each dtype group in a quick run;
//! - every form of the receiver, a column, a scalar of it, its first row, a literal and a null,
//!   beside every `by`: a column of each dtype group in every form, numeric literals at the edges
//!   of the integers and the floats, and nulls, each with each dtype or with none;
//! - a column of every class in every form beside a column of counts and a literal count;
//! - literal counts about the edges of the integers that a `UInt32` holds, casts included;
//! - the time units, the time zones and the precisions of the receiver and of `by`;
//! - the counted operands of each side, in a select and in `with_columns`, alone and beside a
//!   column of the table;
//! - lists and arrays of every time unit, time zone and precision as the receiver;
//! - every method of the `list` namespace and `explode` after `repeat_by`;
//! - every context;
//! - numeric literals without an explicit dtype at the edges through each function, to each method
//!   of the `list` namespace and `explode`, and then added to a column.
//!
//! Each cell asks Polars on a table with rows and on a table with none, in each of its engines.
//!
//! What the axes leave out, and why: a `by` literal whose count of values is past what the harness
//! asks of Polars, such as 2^31 on three rows, which the guard holds back, and the methods of the
//! list that are given an argument, in the grid of what follows `repeat_by`.

use dageist_catalog::{Applies, Entry};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, given, known_unbuildable, select};
use super::shared_lines::no_value_to_cast;
use super::two_expressions::{
    ONE_VALUE, STREAMING, counts, first_row_in_a_step_of_the_table, of_every_unit, own_receivers,
    second_of_every_unit,
};
use super::value_methods::{Operand, operand_forms, operands};

/// The column of counts that holds `1`, a null and `3`.
const COUNTS: &str = "Int64";

/// How many values an expression is, and how it is given.
#[derive(Debug, Clone)]
struct Argument {
    operand: Operand,
    methods: Vec<Value>,
}

impl Argument {
    fn column(column: &Column) -> Self {
        Self {
            operand: Operand::Column(column.clone(), Form::Column),
            methods: Vec::new(),
        }
    }

    fn literal(number: i64) -> Self {
        Self {
            operand: Operand::Literal(Written::Integer(number), None),
            methods: Vec::new(),
        }
    }

    fn label(&self) -> Option<&str> {
        match &self.operand {
            Operand::Column(column, _) => Some(column.label.as_str()),
            Operand::Literal(..) => None,
        }
    }

    fn expression(&self, expression_context: ExpressionContext) -> Result<Value, String> {
        let held = match &self.operand {
            Operand::Column(column, form) => {
                let (root, methods) = given(column, *form, expression_context, "as an expression")?;
                expression_from(root, methods)
            }
            Operand::Literal(written, word) => written.expression(word.as_deref()),
        };
        Ok(if self.methods.is_empty() {
            held
        } else {
            then(held, self.methods.clone())
        })
    }
}

/// One cell of the grids of `repeat_by`.
#[derive(Default)]
struct Point {
    receiver: Option<Argument>,
    by: Option<Argument>,
    after: Option<&'static Entry>,
    /// What stands beside the expression in a select, and whether the step is `with_columns`.
    step: Option<(bool, bool)>,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
}

impl Point {
    fn context(&self) -> ExpressionContext {
        self.expression_context.unwrap_or_else(select)
    }

    /// The expression of the cell.
    fn expression(&self) -> Result<Value, String> {
        let receiver = self.receiver.as_ref().ok_or("no receiver")?;
        let by = self.by.as_ref().ok_or("no count")?;
        let held = receiver.expression(self.context())?;
        let by = by.expression(self.context())?;
        let mut methods = vec![call("Expr.repeat_by", json!({ "by": by }))];
        if let Some(entry) = self.after {
            let element = receiver_column(receiver);
            methods.push(method_of(entry, &element)?);
        }
        Ok(then(held, methods))
    }

    fn case(&self) -> Result<Case, String> {
        let held = self.expression()?;
        let labels: Vec<&str> = [self.receiver.as_ref(), self.by.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(Argument::label)
            .chain([COUNTS])
            .collect();
        let values = labels
            .first()
            .map_or("n", |label| World::get().column(label).name.as_str());
        let working = World::get().of(&labels);
        let (with_columns, beside) = self.step.unwrap_or((false, false));
        let beside = beside.then(|| column("n"));
        match self.context() {
            ExpressionContext::Context(context)
                if context
                    == dageist_catalog::allowed::Context::step(
                        dageist_catalog::allowed::Outer::Select,
                    )
                    && (with_columns || beside.is_some()) =>
            {
                let mut items = vec![held];
                items.extend(beside);
                let step = if with_columns {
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
                if self.context() == ExpressionContext::WindowThatJoins {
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
}

/// The column that the receiver is made of, which a method of the `list` namespace takes its
/// literals from.
fn receiver_column(receiver: &Argument) -> Column {
    match &receiver.operand {
        Operand::Column(column, _) => column.clone(),
        Operand::Literal(..) => World::get().column("Int64").clone(),
    }
}

/// The method `entry`, given what it needs, after the list of the values of `held`.
fn method_of(entry: &'static Entry, held: &Column) -> Result<Value, String> {
    let mut arguments = Map::new();
    for parameter in entry.parameters() {
        if parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler_of(entry, parameter, Some(held))?,
            );
        }
    }
    Ok(call(entry.id().as_str(), Value::Object(arguments)))
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// The judgement of the case, with the dtype the walk gives at the end of the expression held to
/// what Polars resolves, where both allow it in a select.
fn judged_case(case: Result<Case, String>, engine: Engine, held: bool) -> Judged<Outcome> {
    let difference = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .and_then(exact_end_dtype_difference);
    let judged = question().on(engine).judge(case);
    match (judged.outcome(), difference) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn judged(point: &Point) -> Judged<Outcome> {
    let held = point.context() == select() && point.step.is_none_or(|(_, beside)| !beside);
    judged_case(point.case(), point.engine.expect("an engine"), held)
}

/// A select, and every other context left out: the grid of every context crosses it.
fn in_a_select() -> Choices<ExpressionContext> {
    ExpressionContext::select_only(
        "the dtypes, the forms and the counts are crossed in a select only: the grid of every \
         context crosses what follows the rule of each context",
    )
}

/// Every column of the world, as the receiver.
fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// A column of counts and a literal count, which the grids that vary the receiver give as `by`.
fn plain_counts() -> Choices<Argument> {
    Choices::of(
        "by",
        [
            (
                "a column of counts",
                Argument::column(World::get().column(COUNTS)),
            ),
            ("a literal", Argument::literal(2)),
        ],
    )
}

/// The grid of every column beside every column as `by`.
fn pairs_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-pairs")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(receivers(), |point, column| {
            point.receiver = Some(Argument::column(column));
        })
        .axis(World::get().columns_of_run("by"), |point, column| {
            point.by = Some(Argument::column(column));
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The grid of every form of a few receivers beside every `by`.
fn forms_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-forms")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(Argument::column(column));
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Argument {
                operand: Operand::Column(_, held),
                ..
            }) = point.receiver.as_mut()
            {
                *held = *form;
            }
        })
        .axis(operands("by"), |point, by| {
            point.by = Some(Argument {
                operand: by.clone(),
                methods: Vec::new(),
            });
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The grid of every column in every form beside a column of counts and a literal count.
fn receiver_forms_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-receiver-forms")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(receivers(), |point, column| {
            point.receiver = Some(Argument::column(column));
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Argument {
                operand: Operand::Column(_, held),
                ..
            }) = point.receiver.as_mut()
            {
                *held = *form;
            }
        })
        .axis(plain_counts(), |point, by| point.by = Some(by.clone()))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The literals about the edges of the counts that a `UInt32` holds: -1 and 0, the values each
/// side of 2^32, the floats about -1, which Polars truncates toward zero, strings of digits and
/// of no integer, and casts whose stored number is one of them.
fn count_edges() -> Choices<Argument> {
    let words = literals::dtype_words();
    let word = |name: &str| {
        words
            .get(name)
            .unwrap_or_else(|| panic!("the framework's dtype words hold {name}"))
            .clone()
    };
    let mut axis = Choices::new("by");
    let add = |written: Written, dtype: Option<String>| {
        let label = written.label_as(dtype.as_deref());
        let argument = Argument {
            operand: Operand::Literal(written, dtype),
            methods: Vec::new(),
        };
        (label, argument)
    };
    for number in [-1_i64, 0, 1, 4_294_967_295, 4_294_967_296, i64::MAX] {
        for dtype in [None, word("Int64")] {
            let (label, argument) = add(Written::Integer(number), dtype);
            axis = axis.with(label, argument);
        }
    }
    for number in [
        -1.5,
        -1.0,
        -0.999_999_9,
        -0.5,
        0.5,
        4_294_967_295.0,
        4_294_967_296.0,
    ] {
        for dtype in [None, word("Float64")] {
            let (label, argument) = add(Written::Float(number), dtype);
            axis = axis.with(label, argument);
        }
    }
    for text in [
        "0",
        "2",
        "+2",
        "02",
        "-1",
        "1.5",
        "x",
        "4294967295",
        "4294967296",
    ] {
        let (label, argument) = add(Written::String(text.to_owned()), None);
        axis = axis.with(format!("the string {label}"), argument);
    }
    for dtype in ["Date", "Time", "Duration(us)", "Datetime(us)"] {
        for number in [-1_i64, 2, 4_294_967_296] {
            let (label, argument) = add(Written::Integer(number), word(dtype));
            axis = axis.with(label, argument);
        }
    }
    axis.leave_out(
        "a float that is no number",
        "a document writes no NaN as a number; the casts and the floats about each edge hold what \
         Polars does with a value that no `UInt32` holds",
    )
}

/// The grid of the literal counts about the edges of a `UInt32`, beside a column.
fn count_edges_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-count-edges")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(
            Choices::of("receiver", [("Int64", World::get().column(COUNTS).clone())]).leave_out(
                "every other class",
                "the rule reads the count alone, whatever it repeats: the grid of the pairs \
                 crosses every class of the value beside every class of the count",
            ),
            |point, column| point.receiver = Some(Argument::column(column)),
        )
        .axis(count_edges(), |point, by| point.by = Some(by.clone()))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The grid of the time units, the time zones and the precisions of the receiver and of `by`.
fn units_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-units")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(of_every_unit("receiver"), |point, column| {
            point.receiver = Some(Argument::column(column));
        })
        .axis(second_of_every_unit(), |point, by| {
            point.by = Some(Argument {
                operand: by.clone(),
                methods: Vec::new(),
            });
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// A counted operand, as the receiver or as `by`.
fn counted(name: &'static str) -> Choices<Argument> {
    let mut axis = Choices::new(name);
    for (label, (operand, methods)) in counts(name).iter() {
        axis = axis.with(
            label.to_owned(),
            Argument {
                operand: operand.clone(),
                methods: methods.clone(),
            },
        );
    }
    axis
}

/// The grid of the counts of the receiver and of `by`, in a select and in `with_columns`, alone and
/// beside a column of the table.
fn counts_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-counts")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(counted("receiver"), |point, argument| {
            point.receiver = Some(argument.clone());
        })
        .axis(counted("by"), |point, argument| {
            point.by = Some(argument.clone());
        })
        .axis(
            Choices::of(
                "step",
                [
                    ("select alone", (false, false)),
                    ("select beside a column", (false, true)),
                    ("with_columns alone", (true, false)),
                    ("with_columns beside a column", (true, true)),
                ],
            ),
            |point, step| point.step = Some(*step),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// A column of every time unit, time zone and precision, stored as a list and as an array, which
/// `repeat_by` gives a list of lists or of arrays of.
fn nested(name: &'static str) -> Choices<Argument> {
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
    axis
}

fn nested_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-nested")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(nested("receiver"), |point, argument| {
            point.receiver = Some(argument.clone());
        })
        .axis(plain_counts(), |point, by| point.by = Some(by.clone()))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The methods of the `list` namespace and `explode`, which take what the list holds.
fn methods() -> Choices<&'static Entry> {
    axes::entries("method", Applies::Expression).keep_unless(|id, _| {
        (!(id.starts_with("Expr.list.") || id == "Expr.explode"))
            .then(|| "it takes nothing out of a list".to_owned())
    })
}

/// The methods of the list `repeat_by` gives that take no argument, and `explode`.
fn methods_of_the_list() -> Choices<&'static Entry> {
    methods().keep_unless(|_, entry| {
        entry
            .parameters()
            .iter()
            .any(|parameter| parameter.is_needed())
            .then(|| {
                "a method that is given an argument is held by the grids of the list methods; what \
                 this grid holds is the dtype that a method reads of the list `repeat_by` gives"
                    .to_owned()
            })
    })
}

/// The grid of what follows `repeat_by`: each method of the list it gives.
fn followed_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-followed")
        .axis(in_a_select(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(of_every_unit("receiver"), |point, column| {
            point.receiver = Some(Argument::column(column));
        })
        .axis(plain_counts(), |point, by| point.by = Some(by.clone()))
        .axis(methods_of_the_list(), |point, entry| {
            point.after = Some(entry)
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The grid of every context.
fn contexts_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("repeat-by-contexts")
        .axis(ExpressionContext::axis("context"), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(Argument::column(column));
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Argument {
                operand: Operand::Column(_, held),
                ..
            }) = point.receiver.as_mut()
            {
                *held = *form;
            }
        })
        .axis(plain_counts(), |point, by| point.by = Some(by.clone()))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// How the list is made of the literal without an explicit dtype.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Made {
    /// `polars.list` of the literal alone.
    ListOfTheLiteral,
    /// `polars.list` of the column the value is added to and the literal.
    ListBesideTheColumn,
    /// `repeat_by` of the literal by a column of counts.
    RepeatedByAColumn,
    /// `repeat_by` of the literal by a literal count.
    RepeatedByALiteral,
}

/// One cell of the grid of the literals without an explicit dtype.
#[derive(Default)]
struct Dynamic {
    literal: Option<Written>,
    made: Option<Made>,
    method: Option<&'static Entry>,
    beside: Option<Column>,
    engine: Option<Engine>,
}

/// The integers and the floats at the edges, without an explicit dtype.
fn numbers() -> Choices<Written> {
    let mut axis = Choices::new("literal");
    for values in [
        literals::of_run(literals::edge_integers(), 8),
        literals::of_run(literals::edge_floats(), 8),
    ] {
        for (label, written) in values.iter() {
            axis = axis.with(label.to_owned(), written.clone());
        }
    }
    axis.leave_out(
        "a value that is no number",
        "a string, a Boolean or a null keeps no dynamic dtype",
    )
}

/// The columns the value taken out is added to.
fn beside() -> Choices<Column> {
    World::get().classes("column").keep_unless(|label, _| {
        (!["Int8", "Int64", "Float32"].contains(&label)).then(|| {
            "the literal falls back to `Int32` or `Float64`, so that a column of `Int8`, `Int64` \
             or `Float32` tells whether it stayed dynamic"
                .to_owned()
        })
    })
}

impl Dynamic {
    fn case(&self) -> Result<Case, String> {
        let literal = self.literal.as_ref().ok_or("no literal")?;
        let entry = self.method.ok_or("no method")?;
        let beside = self.beside.as_ref().ok_or("no column")?;
        let literal = literal.expression(None);
        let repeated = |by: Value| {
            then(
                literal.clone(),
                [call("Expr.repeat_by", json!({ "by": by }))],
            )
        };
        let made = match self.made.ok_or("no way")? {
            Made::ListOfTheLiteral => {
                expression_from(call("polars.list", json!({ "exprs": literal })), Vec::new())
            }
            Made::ListBesideTheColumn => expression_from(
                call(
                    "polars.list",
                    json!({ "exprs": column(&beside.name), "more_exprs": many(vec![literal.clone()]) }),
                ),
                Vec::new(),
            ),
            Made::RepeatedByAColumn => repeated(column(&World::get().column(COUNTS).name)),
            Made::RepeatedByALiteral => repeated(doc::integer_literal(2)),
        };
        let taken = then(
            made,
            [
                method_of(entry, beside)?,
                call("Expr.add", json!({ "other": column(&beside.name) })),
            ],
        );
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![taken]) }),
            World::get().of(&[beside.label.as_str(), COUNTS]),
            Connections::new(),
        )
    }
}

fn dynamic_grid() -> Verdicts<Outcome> {
    Grid::<Dynamic>::new("lists-of-a-literal-without-a-dtype")
        .axis(numbers(), |point, literal| {
            point.literal = Some(literal.clone());
        })
        .axis(
            Choices::of(
                "made by",
                [
                    ("list of the literal", Made::ListOfTheLiteral),
                    (
                        "list of the column and the literal",
                        Made::ListBesideTheColumn,
                    ),
                    ("repeat_by a column", Made::RepeatedByAColumn),
                    ("repeat_by a literal", Made::RepeatedByALiteral),
                ],
            ),
            |point, made| point.made = Some(*made),
        )
        .axis(methods(), |point, entry| point.method = Some(entry))
        .axis(beside(), |point, beside| {
            point.beside = Some(beside.clone())
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| judged_case(point.case(), point.engine.expect("an engine"), true))
}

/// The time units and the precisions that a column of another dtype than the class's example has.
const OTHER_PARTS: [&str; 5] = [
    "Datetime(ms",
    "Datetime(ns",
    "Duration(ms",
    "Duration(ns",
    "Decimal(38",
];

/// The first row of a column, which is one value on a table that has a row and none on one that
/// has none, so that the walk reads it as a count the data decide.
fn first_rows() -> Vec<Known<Kind>> {
    let first_row = "the first row is one value on every table that has a row, which Polars \
                     broadcasts to the rows of the other side or takes as a scalar, and the walk \
                     reads it as a count the data decide, which is neither a scalar nor the \
                     table's rows: stricter by design (#232)";
    [
        Pattern::new().is("form", "the first row"),
        Pattern::new().is("receiver", "the first row"),
        Pattern::new().contains_one_of("by", ["the first row"]),
    ]
    .into_iter()
    .map(|pattern| {
        Known::new(Kind::WalkRefusesOnly, pattern, first_row)
            .saying_one_of(&["rule values-meet-in-count", "cannot end in"])
    })
    .chain([Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("form", "the first row")
            .is("context", "sort")
            .one_of("engine", ["streaming", "the one Polars picks"]),
        "the first row repeated is a count the data decide, which the in-memory engine refuses as \
         the key of a sort of another length and the streaming engine takes where it is one value \
         by chance: the walk follows the in-memory engine (#430)",
    )
    .saying("cannot end in")])
    .collect()
}

/// The lines of the first row beside a value that is one for the whole table, in the steps where
/// Polars' engines part on the two.
fn first_rows_where_the_engines_part() -> Vec<Known<Kind>> {
    let refused = "in a step that stands beside a column of the table or adds to it, what \
                   `repeat_by` gives of the first row and a value that is one for the whole table \
                   is one row that is no scalar, which Polars' in-memory engine refuses where the \
                   table has three rows and the streaming engine broadcasts: the walk reads the \
                   first row as a count the data decide and refuses the call, as the in-memory \
                   engine does (#430)";
    let no_class = "the walk gives the list `repeat_by` makes of a literal without an explicit \
                    dtype no class, and judges no count of values of a value of no class (#237). \
                    In a step that stands beside a column of the table or adds to it, what the \
                    call gives of that literal and the first row is one row that is no scalar, \
                    which Polars' in-memory engine refuses and its streaming engine broadcasts \
                    (#430)";
    let mut by_a_literal_without_dtype = ONE_VALUE.to_vec();
    by_a_literal_without_dtype.push("a dynamic literal");
    vec![
        first_row_in_a_step_of_the_table(
            Kind::WalkRefusesOnly,
            ("receiver", "by"),
            &by_a_literal_without_dtype,
            &STREAMING,
            refused,
        )
        .saying("rule values-meet-in-count"),
        first_row_in_a_step_of_the_table(
            Kind::WalkRefusesOnly,
            ("by", "receiver"),
            &ONE_VALUE,
            &STREAMING,
            refused,
        )
        .saying("rule values-meet-in-count"),
        first_row_in_a_step_of_the_table(
            Kind::PolarsRefusesOnly,
            ("by", "receiver"),
            &["a dynamic literal"],
            &["in memory"],
            no_class,
        )
        .saying_one_of(&[
            "lengths don't match",
            "height of the DataFrame",
            "doesn't match the DataFrame height",
        ]),
    ]
}

/// What a grid of every entry's literal parameters says apart of a `by` of `repeat_by`, which the
/// tables measure as a count: the lines its cells need.
pub(super) fn known_counts_of_repeat_by() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("parameter", "Expr.repeat_by(by)"),
            "a count of the axis that can make more than the 1,000,000 values the guard of the \
             harness lets a grid ask is not asked of Polars, which makes every list of \
             `repeat_by` and refuses no size first",
        )
        .saying("refuses no size first")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "Expr.repeat_by(by)"),
            "the tables measured a `by` of `String` on strings of days, such as `1d`, which no \
             `UInt32` holds, and refuse it by its dtype, whatever it holds, where Polars casts \
             each string to a count and takes a string of digits, and gives a null list for a \
             null (#228): the document writes the strings and the nulls of a literal, and the \
             rows hold those of a column",
        )
        .saying("conversion from `str` to `u32` failed")
        .shared(),
    ]
}

/// The panics of the calls of a list of a literal without an explicit dtype, which the walk
/// cannot tell.
fn known_panics_of_a_list_of_a_literal_without_a_dtype() -> Vec<Known<Kind>> {
    let made = |ways: &[&'static str]| Pattern::new().one_of("made by", ways.iter().copied());
    let mut known = vec![
        Known::new(
            Kind::PolarsPanicked,
            made(&[
                "list of the literal",
                "repeat_by a column",
                "repeat_by a literal",
            ])
            .is("method", "Expr.list.contains"),
            "the elements of a list of a literal without an explicit dtype stay of an unknown \
             dtype, and Polars panics where `list.contains` makes a column of it (#727)",
        )
        .saying("constructing a Series with data type Unknown"),
        Known::new(
            Kind::PolarsPanicked,
            made(&["list of the column and the literal"]).is("method", "Expr.list.contains"),
            "a list of a column and a literal without an explicit dtype plans another dtype than \
             it gives, and Polars panics where `list.contains` reads the values as the dtype of \
             the plan (#292)",
        )
        .saying("cannot get ref"),
        Known::new(
            Kind::PolarsPanicked,
            made(&["list of the literal"]).one_of("method", ["Expr.list.diff", "Expr.list.shift"]),
            "the change or the shift of a list of one value is a list of one null, and Polars \
             panics where it adds a list of one row that holds a single null to a longer column \
             (#827)",
        )
        .saying("called `Option::unwrap()` on a `None` value"),
    ];
    // A release build of Polars wraps the sum.
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                made(&["repeat_by a column", "repeat_by a literal"])
                    .is("method", "Expr.list.sum")
                    .is("literal", "-9223372036854775808"),
                "the sum of the least `Int64` taken twice or more overflows, which only a debug \
                 build of Polars stops at (#292)",
            )
            .saying("attempt to add with overflow"),
        );
    }
    known.into_iter().map(Known::shared).collect()
}

/// What the walk and Polars say apart, each with why.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(
        no_value_to_cast(Pattern::new().one_of(
            "by",
            [
                "Categorical a null with an explicit dtype",
                "null as Categorical",
            ],
        ))
        .shared(),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.list.item"),
            "the counts of `repeat_by` decide how many values each sub-list holds, which the walk \
             leaves to Polars: Polars refuses `list.item` of a sub-list of more than one value at \
             execution",
        )
        .saying("aggregation 'item' expected a single value, got")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("by", "Null").one_of(
                "receiver",
                [
                    "Array(Struct(x: Int64, y: String), 2)",
                    "List(Struct(x: Int64, y: String))",
                ],
            ),
            "a null given as a count after a list or an array of structs is not judged: the line \
             of the class that stands for these says nothing of a null (#228)",
        )
        .saying("the dtype the arguments decide is not known")
        .shared(),
    );
    known.extend(first_rows());
    known.extend(first_rows_where_the_engines_part());
    known.extend(known_panics_of_a_list_of_a_literal_without_a_dtype());
    known.extend([
        Known::new(
            Kind::Unbuildable,
            Pattern::new().contains_one_of("by", [" as "]),
            "Polars makes every list of `repeat_by` and refuses no size first, so the guard of the \
             harness holds a literal count that can make more than 1,000,000 values",
        )
        .saying("refuses no size first"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().contains_one_of("by", ["4294967295"]),
            "2^32 - 1 is the greatest count a `UInt32` holds, and Polars would make that many \
             values for each row, so the guard of the harness holds it",
        )
        .saying("refuses no size first"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("context", "pivot aggregate")
                .is("by", "a column of counts"),
            "in a pivot's aggregate a column is the element of the values of a group, whose count \
             the guard of the harness cannot read",
        )
        .saying("refuses no size first"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of("by", [" as "]),
            "the value does not cast to the dtype it is given: an integer out of its range or a \
             numeric literal given the dtype Null. The step engine refuses the step when it builds \
             the literal, as Python's lit does, and the walk allows it (#225)",
        )
        .saying_one_of(&["conversion from `"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("by", ["String", "the string "]),
            "the tables measured a `by` of `String` on strings of days, such as `1d`, which no \
             `UInt32` holds, and refuse it by its dtype, whatever it holds, where Polars casts \
             each string to a count and takes a string of digits, and gives a null list for a \
             null (#228): the document writes the strings and the nulls of a literal, and the \
             rows hold those of a column",
        )
        .saying("conversion from `str` to `u32` failed"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "by",
                ["Binary a null with an explicit dtype", "null as Binary"],
            ),
            "Polars takes a null of `Binary` as the count of `repeat_by` and gives a null list; \
             the tables measured the cast of the non-null values of `Binary`, which Polars refuses \
             (#228)",
        )
        .saying("casting from BinaryView to"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives one value per row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "a dynamic literal")
                .contains_one_of("by", ["two values", "the first row"]),
            "the walk gives the list `repeat_by` makes of a literal without an explicit dtype no \
             class, and judges no count of values of a value of no class (#237)",
        )
        .saying("lengths don't match"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "a dynamic literal")
                .contains_one_of("by", ["two values", "the first row"]),
            "the walk gives the list `repeat_by` makes of a literal without an explicit dtype no \
             class, and judges no count of values of a value of no class (#237)",
        )
        .saying("height of the DataFrame"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "a dynamic literal")
                .contains_one_of("by", ["two values", "the first row"]),
            "the walk gives the list `repeat_by` makes of a literal without an explicit dtype no \
             class, and judges no count of values of a value of no class (#237)",
        )
        .saying("doesn't match the DataFrame height"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .contains_one_of("method", ["Expr."])
                .contains_one_of("receiver", OTHER_PARTS),
            "after a method that takes a value out of a list, or gives a list, the walk gives the \
             dtype of the class the tables measured, in `us` or as `Decimal(10, 2)`, and not the \
             time unit or the precision of the list (#425)",
        )
        .saying_one_of(&["Datetime(us", "Duration(us", "Decimal(10, 2)"]),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("method", "Expr.list.sum")
                .is("receiver", "Decimal(38, 10)"),
            "after `list.sum` the walk gives the scale of the class the tables measured, 2, and \
             not that of the list (#425)",
        )
        .saying("the walk gives Decimal(38, 2)"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.list.std")
                .contains_one_of("receiver", ["Date", "Datetime("]),
            "Polars resolves `list.std` of a list of temporal values as the temporal dtype and gives \
             a float in its rows, which the walk keeps as the refusal the tables record (a Polars \
             bug candidate, #292)",
        )
        .saying("and the rows give"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().starts("made by", "list "),
            "Polars keeps a numeric literal without an explicit dtype dynamic in the list \
             `polars.list` makes of it, and gives rows of another dtype than the schema says \
             beside a column, so the walk leaves the dtype of the list not known, and cannot tell \
             what the methods after it give (#227)",
        )
        .saying("the dtype of an argument of `polars.list` is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().starts("made by", "repeat_by "),
            "Polars keeps a numeric literal without an explicit dtype dynamic in the list \
             `repeat_by` makes of it, so that a value taken out of it adapts to the column beside \
             it, and the walk gives the list no class and cannot tell what the methods after it \
             give (#227)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .starts("made by", "repeat_by ")
                .one_of("method", ["Expr.list.agg", "Expr.list.eval"]),
            "the walk gives the list `repeat_by` makes of a literal without an explicit dtype no \
             class, so it tells no dtype of the element of a body, nor of a body that is the \
             element (#227)",
        )
        .saying("the dtype of the body of"),
    ]);
    // Each grid of this file holds the same list, and names the cells of some of its lines.
    known.into_iter().map(Known::shared).collect()
}

#[test]
fn every_pair_of_classes_given_to_repeat_by_is_what_polars_says() {
    pairs_grid().assert_agree(&known(), 100);
}

#[test]
fn every_form_of_a_count_is_what_polars_says() {
    forms_grid().assert_agree(&known(), 100);
}

#[test]
fn every_form_of_a_receiver_of_repeat_by_is_what_polars_says() {
    receiver_forms_grid().assert_agree(&known(), 100);
}

#[test]
fn every_literal_count_about_the_edges_of_a_u32_is_what_polars_says() {
    count_edges_grid().assert_agree(&known(), 50);
}

#[test]
fn every_time_unit_zone_and_precision_given_to_repeat_by_is_what_polars_says() {
    units_grid().assert_agree(&known(), 100);
}

#[test]
fn every_count_of_what_repeat_by_is_given_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 100);
}

#[test]
fn repeat_by_of_lists_and_arrays_of_every_unit_is_what_polars_says() {
    nested_grid().assert_agree(&known(), 100);
}

#[test]
fn every_method_after_repeat_by_is_what_polars_says() {
    followed_grid().assert_agree(&known(), 100);
}

#[test]
fn repeat_by_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 100);
}

#[test]
fn a_value_taken_out_of_a_list_of_a_literal_without_a_dtype_is_what_polars_says() {
    dynamic_grid().assert_agree(&known(), 100);
}
