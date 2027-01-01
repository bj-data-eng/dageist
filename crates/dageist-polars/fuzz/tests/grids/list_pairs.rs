//! The grids of this file hold to Polars the methods of the `list` namespace that take another
//! list. They check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! The methods are `Expr.list.concat`, which Python builds as `concat_list([self, *other])`;
//! `Expr.list.gather`, which takes the indices of the elements to keep as a list of integers;
//! `Expr.list.set_union`, `set_difference`, `set_intersection` and `set_symmetric_difference`,
//! which are set operations on the elements of two lists; and `Expr.arr.dot`, which multiplies two
//! arrays of one width by their positions and sums.
//!
//! Python refuses no argument of these before Polars is asked, as `list.py` and `array.py` read,
//! but it turns what it is given into an expression: a Python collection is `pl.lit(collection)`, a
//! list literal, which is a scalar of the dtype `List(T)`, and `dot` makes a sequence an array
//! with `lit(sequence).list.to_array(len(sequence))`, so a document writes that as the calls it is.
//! A list that stands where Polars takes an array is refused by Polars, whatever the rows.
//!
//! What the grids cross:
//!
//! - the receiver and the other list, each a column of every class and dtype of the world, lists
//!   and arrays of every inner dtype included: every class beside every class;
//! - the other expression in every form: a column, a scalar of it, its first row, a literal and a
//!   null with the explicit dtype of the class, a numeric literal at the edges of the integers and
//!   of the floats given each dtype or no explicit dtype, and a null given each dtype or no
//!   explicit dtype, beside a receiver of a few classes in every form;
//! - the other list as a list literal: every sequence of element classes, the list of one element
//!   of each class with the dtype of a list of it, and a list given every dtype word, and the same
//!   list made an array by `to_array`, beside a list and an array receiver and one that is neither;
//! - the other list made of expressions: a list that `concat_list` makes of a column of every
//!   class, and an array that `concat_arr` makes of one, of every width one to three;
//! - the receiver and the other list of every time unit, time zone and precision, each stored and
//!   built, which Polars reads at every depth of the lists and the arrays;
//! - the indices of `gather`, with `null_on_oob` not set, true and false;
//! - arrays built of null, of Int64 and of strings at every width one to three, each as the
//!   receiver and as the other list, beside the stored arrays: the width an operand that is a null
//!   array leaves open, and the one a null array that is the receiver does not;
//! - several lists given to `concat`, each a column or one built, crossed over every class of the
//!   receiver, of the second list and of the third;
//! - the `set_*` methods beside structs: the lists of a struct the world holds and the lists built
//!   of them, beside a receiver of every class and as the receiver, which are the pairs whose
//!   elements Polars makes a struct, and which it panics on only where it makes them one of a
//!   field. The tables have no class for a list of structs, so the walk cannot tell what the call
//!   gives of one and a refusal of Polars stands as a panic does: the grid cannot tell the one from
//!   the other there, and the evidence of the rule `element-dtype-is-implemented` for these pairs
//!   is the test of `tables/panics.rs`, which runs each pair in a process of its own, in each
//!   engine;
//! - the `set_*` methods given a null as the other list, a null literal given each dtype word or
//!   none and a null with the explicit dtype of each class, beside a receiver of every class, in
//!   every context, a group and a window and the order of a window among them (the grid
//!   `list-set-null-classes`): Polars means to accept a set beside a null, so the walk allows it,
//!   and where Polars panics on it the cell is a Polars bug candidate (#292) that a `Known` line
//!   names; the grid `list-set-nulls` crosses the same sets with the nulls a document can make, on
//!   each side, in every context and after the calls that tell the engines apart;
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
//! - a list of lists, which a document does not hold, and the dtype of an array given to a list,
//!   which a document cannot write: the framework's axes of lists with an explicit dtype say so;
//! - the classes of the receiver and of the other list are crossed in a select only, with every
//!   class beside every class by the grid of the pairs and a few classes by the rest: a context
//!   does not read an argument differently, and the grid of every context crosses each method with
//!   its base arguments;
//! - the arrays built have the widths one to three, which are the widths the world's arrays and the
//!   arrays `dot` is given decide: no step makes an array of width 0;
//! - `list.concat` of more than one list is crossed with columns of one class and a column of the
//!   class that decides the supertype of `concat_list`, as the grid of `concat_list` crosses three
//!   expressions.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::lists::{self, Listed};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::df;
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, given, known_unbuildable, select};
use super::shared_lines::no_value_to_cast;
use super::two_expressions::{SELECT_ONLY_ARGUMENTS, of_every_unit, question as asked};
use super::value_methods::{Operand, known_operands, operand_forms, operands};

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Concat,
    Gather,
    Union,
    Difference,
    Intersection,
    SymmetricDifference,
    Dot,
}

impl Which {
    const ALL: [Self; 7] = [
        Self::Concat,
        Self::Gather,
        Self::Union,
        Self::Difference,
        Self::Intersection,
        Self::SymmetricDifference,
        Self::Dot,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Concat => "Expr.list.concat",
            Self::Gather => "Expr.list.gather",
            Self::Union => "Expr.list.set_union",
            Self::Difference => "Expr.list.set_difference",
            Self::Intersection => "Expr.list.set_intersection",
            Self::SymmetricDifference => "Expr.list.set_symmetric_difference",
            Self::Dot => "Expr.arr.dot",
        }
    }

    /// The name of the parameter that is the other list.
    const fn parameter(self) -> &'static str {
        match self {
            Self::Gather => "indices",
            _ => "other",
        }
    }

    /// Whether the parameter takes several expressions, which Python gives as a list.
    const fn takes_several(self) -> bool {
        matches!(self, Self::Concat)
    }
}

/// Every method that keeps as an axis named `name`, and the rest left out for `why`.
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
    methods(name, |_| true, "every method is crossed")
}

/// How a column is wrapped to make the list or the array a call gathers it into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrap {
    /// A list of it, which `concat_list` of it gives.
    List,
    /// An array of that many of it, which `concat_arr` of it that often gives.
    Array(usize),
}

/// An expression a cell holds: the receiver, or the other list.
#[derive(Debug, Clone)]
enum Held {
    /// A column of the world, and how it is given.
    Column(Column, Form),
    /// A literal, and the dtype it is given where it has one.
    Literal(Written, Option<String>),
    /// A list literal written with `polars.lit`, and the dtype it is given where it has one.
    ListLiteral(Listed, Option<String>),
    /// A list literal, made an array of the width of its elements by `list.to_array`.
    ArrayLiteral(Listed, Option<String>),
    /// A column gathered into a list, or into an array, by the function that makes one.
    Built(Column, Wrap),
    /// A column made the one field of a struct by `polars.struct`, and the struct gathered into a
    /// list or an array.
    Structed(Column, Wrap),
}

impl Held {
    fn column(column: &Column) -> Self {
        Self::Column(column.clone(), Form::Column)
    }

    /// The column the expression reads, where it reads one.
    fn reads(&self) -> Option<&Column> {
        match self {
            Self::Column(held, _) | Self::Built(held, _) | Self::Structed(held, _) => Some(held),
            Self::Literal(..) | Self::ListLiteral(..) | Self::ArrayLiteral(..) => None,
        }
    }
}

impl From<Operand> for Held {
    fn from(operand: Operand) -> Self {
        match operand {
            Operand::Column(held, form) => Self::Column(held, form),
            Operand::Literal(written, word) => Self::Literal(written, word),
        }
    }
}

/// The expression `held` is, as an argument of a call at `expression_context`.
fn expression_of(held: &Held, expression_context: ExpressionContext) -> Result<Value, String> {
    match held {
        Held::Column(column, form) => {
            let (root, methods) = given(column, *form, expression_context, "as an expression")?;
            Ok(expression_from(root, methods))
        }
        Held::Literal(written, word) => Ok(written.expression(word.as_deref())),
        Held::ListLiteral(list, word) => Ok(list.expression(word.as_deref())),
        Held::ArrayLiteral(list, word) => Ok(then(
            list.expression(word.as_deref()),
            [call(
                "Expr.list.to_array",
                json!({ "width": doc::integer(i64::try_from(list.items().len()).unwrap_or(0)) }),
            )],
        )),
        Held::Built(column, wrap) => {
            let (root, methods) =
                given(column, Form::Column, expression_context, "as an expression")?;
            Ok(gathered(expression_from(root, methods), *wrap))
        }
        Held::Structed(column, wrap) => {
            let (root, methods) =
                given(column, Form::Column, expression_context, "as an expression")?;
            let record = expression_from(
                call(
                    "polars.struct",
                    json!({ "exprs": many(vec![expression_from(root, methods)]) }),
                ),
                Vec::new(),
            );
            Ok(gathered(record, *wrap))
        }
    }
}

/// `item` gathered into a list, or into an array of that many of it, by the function that makes
/// one.
fn gathered(item: Value, wrap: Wrap) -> Value {
    match wrap {
        Wrap::List => expression_from(
            call("polars.concat_list", json!({ "exprs": item })),
            Vec::new(),
        ),
        Wrap::Array(width) => {
            let mut arguments = Map::new();
            arguments.insert("exprs".to_owned(), item.clone());
            if width > 1 {
                arguments.insert(
                    "more_exprs".to_owned(),
                    many(vec![item; width.saturating_sub(1)]),
                );
            }
            expression_from(
                call("polars.concat_arr", Value::Object(arguments)),
                Vec::new(),
            )
        }
    }
}

/// What stands beside the call in a select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    Nothing,
    AColumn,
}

/// What a cell asks: one call of a method, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    receiver: Held,
    /// The other lists, in order: one for every method but `concat`, which takes several.
    others: Vec<Held>,
    null_on_oob: Option<bool>,
    beside: Beside,
    expression_context: ExpressionContext,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let root = expression_of(&spec.receiver, spec.expression_context)?;
    let mut held = Vec::new();
    for other in &spec.others {
        held.push(expression_of(other, spec.expression_context)?);
    }
    let mut arguments = Map::new();
    if spec.which.takes_several() {
        arguments.insert(spec.which.parameter().to_owned(), many(held));
    } else if let Some(first) = held.into_iter().next() {
        arguments.insert(spec.which.parameter().to_owned(), first);
    }
    if let Some(set) = spec.null_on_oob {
        arguments.insert("null_on_oob".to_owned(), doc::boolean(set));
    }
    Ok(then(
        root,
        [call(spec.which.id(), Value::Object(arguments))],
    ))
}

fn select_context() -> Context {
    Context::step(Outer::Select)
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels: Vec<&str> = Vec::new();
    labels.extend(spec.receiver.reads().map(|held| held.label.as_str()));
    for other in &spec.others {
        labels.extend(other.reads().map(|held| held.label.as_str()));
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
        ExpressionContext::Context(context) if context == select_context() && beside.is_some() => {
            let mut items = vec![held];
            items.extend(beside);
            Case::of_step(
                "LazyFrame.select",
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
    receiver: Held,
    others: Vec<Held>,
    null_on_oob: Option<bool>,
    beside: Beside,
    expression_context: Option<ExpressionContext>,
}

impl Default for Point {
    fn default() -> Self {
        Self {
            which: None,
            receiver: Held::column(World::get().column("List(Int64)")),
            others: Vec::new(),
            null_on_oob: None,
            beside: Beside::Nothing,
            expression_context: None,
        }
    }
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        let which = self.which.ok_or("no method")?;
        let others = if self.others.is_empty() {
            vec![base_other(which)]
        } else {
            self.others.clone()
        };
        Ok(Spec {
            which,
            receiver: self.receiver.clone(),
            others,
            null_on_oob: self.null_on_oob,
            beside: self.beside,
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }

    /// The method is `which`, and the receiver is the one the method takes by default.
    fn call(&mut self, which: Which) {
        self.which = Some(which);
        self.receiver = base_receiver(which);
        self.null_on_oob = None;
    }

    /// The receiver is `column`, a column.
    fn receive(&mut self, column: &Column) {
        self.receiver = Held::column(column);
    }

    /// The other list is `other`, the only one.
    fn give(&mut self, other: Held) {
        self.others = vec![other];
    }
}

/// The receiver a call is given by default: the list or the array the method takes.
fn base_receiver(which: Which) -> Held {
    let label = if which == Which::Dot {
        "Array(Int64, 2)"
    } else {
        "List(Int64)"
    };
    Held::column(World::get().column(label))
}

/// The other list a call is given by default: a column of the dtype the method takes, and for
/// `gather` the index of the first element.
fn base_other(which: Which) -> Held {
    match which {
        Which::Dot => Held::column(World::get().column("Array(Int64, 2)")),
        Which::Gather => Held::ListLiteral(Listed::of(vec![Written::Integer(0)]), None),
        _ => Held::column(World::get().column("List(Int64)")),
    }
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
        .map(dageist_polars_fuzz::judge::exact_end_dtype_difference);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The grid of every class beside every class, each a column.
fn pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(World::get().columns_of_run("other"), |point, second| {
            point.give(Held::column(second));
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the forms of the other expression, beside a receiver of a few classes in every form.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(operand_forms(), |point, form| {
            if let Held::Column(_, held) = &mut point.receiver {
                *held = *form;
            }
        })
        .axis(operands("other"), |point, second| {
            point.give(second.clone().into());
        })
        .judge(|point| judged(point, &question))
}

/// The list literals: every sequence of element classes, up to two, and the list of one element of
/// each class with the dtype of a list of it.
fn list_literals() -> Choices<Held> {
    let mut axis = Choices::new("other");
    for (label, list) in lists::sequences(2).iter() {
        axis = axis.with(
            format!("list literal {label}"),
            Held::ListLiteral(list.clone(), None),
        );
    }
    for class in Representative::ALL {
        if let Some((list, word)) = lists::one_of_class(class) {
            axis = axis.with(
                format!("list literal {}", list.label_as(Some(&word))),
                Held::ListLiteral(list, Some(word)),
            );
        }
    }
    axis
}

/// The same lists made arrays of the width of their elements.
fn array_literals() -> Choices<Held> {
    let mut axis = Choices::new("other");
    for (label, list) in lists::sequences(2).iter() {
        axis = axis.with(
            format!("list literal {label} as an array"),
            Held::ArrayLiteral(list.clone(), None),
        );
    }
    for class in Representative::ALL {
        if let Some((list, word)) = lists::one_of_class(class) {
            axis = axis.with(
                format!("list literal {} as an array", list.label_as(Some(&word))),
                Held::ArrayLiteral(list, Some(word)),
            );
        }
    }
    axis
}

/// The grid of the list literals.
fn list_literal_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-literals")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(list_literals().and(array_literals()), |point, second| {
            point.give(second.clone())
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the list literals, given every dtype word, beside a list and an array.
fn list_literal_dtypes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-literal-dtypes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(lists::dtype_words_of_run(), |point, word| {
            let list = Listed::of(vec![Written::Integer(1), Written::Integer(0)]);
            point.give(Held::ListLiteral(list, word.clone()));
        })
        .judge(|point| judged(point, &question))
}

/// How a column is gathered: into a list of it, or into an array of one to three of it.
const WRAPS: [(&str, Wrap); 4] = [
    ("a list of", Wrap::List),
    ("an array of one", Wrap::Array(1)),
    ("an array of two", Wrap::Array(2)),
    ("an array of three", Wrap::Array(3)),
];

/// The lists and the arrays that a function makes of a column of every class.
fn built(name: &'static str) -> Choices<Held> {
    let mut axis = Choices::new(name);
    for (label, column) in World::get().columns_of_run("column").iter() {
        for (wrap_label, wrap) in WRAPS {
            axis = axis.with(
                format!("{wrap_label} {label}"),
                Held::Built(column.clone(), wrap),
            );
        }
    }
    axis
}

/// The grid of the lists and the arrays that expressions make.
fn built_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-built")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(built("other"), |point, second| point.give(second.clone()))
        .judge(|point| judged(point, &question))
}

/// The grid of the units, the zones and the precisions of the elements, stored and built, at every
/// depth: the receiver and the other list are each a column of a datetime, a duration or a decimal,
/// stored in a list or an array or made by a function, beside each other.
fn units_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-units")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| point.call(*which))
        .axis(stored_units("receiver"), |point, first| {
            point.receiver = first.clone();
        })
        .axis(stored_units("other"), |point, second| {
            point.give(second.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The lists and the arrays of every unit, zone and precision, stored in the world and built from
/// the column of the unit.
fn stored_units(name: &'static str) -> Choices<Held> {
    let units = of_every_unit(name);
    let mut axis = Choices::new(name);
    for (label, column) in units.iter() {
        axis = axis.with(
            format!("built list of {label}"),
            Held::Built(column.clone(), Wrap::List),
        );
        axis = axis.with(
            format!("built array of {label}"),
            Held::Built(column.clone(), Wrap::Array(2)),
        );
    }
    for (label, column) in World::get().columns("stored").iter() {
        let inner = label
            .strip_prefix("List(")
            .or_else(|| label.strip_prefix("Array("));
        if column.depth() == 1
            && inner.is_some_and(|inner| units.labels().any(|unit| inner.starts_with(unit)))
        {
            axis = axis.with(format!("stored {label}"), Held::column(column));
        }
    }
    axis
}

/// The indices `gather` takes, with `null_on_oob` not set, true and false.
fn oob_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-gather-oob")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "method",
                |which| which == Which::Gather,
                "only `gather` takes `null_on_oob`",
            ),
            |point, which| point.call(*which),
        )
        .axis(receivers(), |point, first| point.receive(first))
        .axis(
            Choices::of(
                "null_on_oob",
                [
                    ("not set", None),
                    ("true", Some(true)),
                    ("false", Some(false)),
                ],
            ),
            |point, set| point.null_on_oob = *set,
        )
        .axis(
            Choices::of(
                "contexts",
                [
                    (
                        "the first",
                        Held::ListLiteral(Listed::of(vec![Written::Integer(0)]), None),
                    ),
                    (
                        "the first and one out of bounds",
                        Held::ListLiteral(
                            Listed::of(vec![Written::Integer(0), Written::Integer(9)]),
                            None,
                        ),
                    ),
                    (
                        "the last",
                        Held::ListLiteral(Listed::of(vec![Written::Integer(-1)]), None),
                    ),
                    (
                        "a column of lists",
                        Held::column(World::get().column("List(Int64)")),
                    ),
                ],
            ),
            |point, contexts| point.give(contexts.clone()),
        )
        .judge(|point| judged(point, &question))
}

/// The arrays a width is crossed with, stored and built of an integer and of a null, beside which
/// an array of nulls is no other width's, and array literals.
fn widths(name: &'static str, list_literal: bool) -> Choices<Held> {
    let numbers = World::get().column("Int64");
    let nulls = World::get().column("Null");
    let mut axis = Choices::new(name)
        .with(
            "stored of two",
            Held::column(World::get().column("Array(Int64, 2)")),
        )
        .with(
            "stored nulls of two",
            Held::column(World::get().column("Array(Null, 2)")),
        );
    for width in 1..=3 {
        axis = axis
            .with(
                format!("built of {width}"),
                Held::Built(numbers.clone(), Wrap::Array(width)),
            )
            .with(
                format!("built nulls of {width}"),
                Held::Built(nulls.clone(), Wrap::Array(width)),
            );
    }
    if list_literal {
        axis = axis
            .with(
                "list literal of two as an array",
                Held::ArrayLiteral(
                    Listed::of(vec![Written::Integer(2), Written::Integer(3)]),
                    None,
                ),
            )
            .with(
                "list literal of three as an array",
                Held::ArrayLiteral(
                    Listed::of(vec![
                        Written::Integer(2),
                        Written::Integer(3),
                        Written::Integer(4),
                    ]),
                    None,
                ),
            )
            .with(
                "list literal of two",
                Held::ListLiteral(
                    Listed::of(vec![Written::Integer(2), Written::Integer(3)]),
                    None,
                ),
            );
    }
    axis
}

/// The grid of the widths of the arrays `concat` joins and `dot` multiplies, stored, built and
/// written as literals, of integers and of nulls, as the receiver and as the other array.
fn widths_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-array-widths")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "method",
                |which| matches!(which, Which::Dot | Which::Concat),
                "only `dot` and `concat` read the width of an array",
            ),
            |point, which| point.call(*which),
        )
        .axis(widths("receiver", false), |point, receiver| {
            point.receiver = receiver.clone();
        })
        .axis(widths("other", true), |point, other| {
            point.give(other.clone())
        })
        .judge(|point| judged(point, &question))
}

/// The grid of several lists given to `concat`: every class beside every class beside every class.
fn several_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-concat-several")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(
                "method",
                Which::takes_several,
                "only `concat` takes several lists",
            ),
            |point, which| point.call(*which),
        )
        .axis(receivers(), |point, first| point.receive(first))
        .axis(World::get().columns_of_run("second"), |point, second| {
            point.others = vec![Held::column(second)];
        })
        .axis(World::get().columns_of_run("third"), |point, third| {
            point.others.push(Held::column(third));
        })
        .judge(|point| judged(point, &question))
}

/// The lists and the arrays of structs: the struct of the world gathered, and a struct of the one
/// field that each class of the world makes, each gathered into a list and into an array of one to
/// three.
fn structs(name: &'static str) -> Choices<Held> {
    let mut axis = Choices::new(name);
    let record = World::get().column("Struct(x: Int64, y: String)");
    for (wrap_label, wrap) in WRAPS {
        axis = axis.with(
            format!("{wrap_label} Struct(x: Int64, y: String)"),
            Held::Built(record.clone(), wrap),
        );
    }
    for (label, column) in World::get().columns_of_run("field").iter() {
        for (wrap_label, wrap) in WRAPS {
            axis = axis.with(
                format!("{wrap_label} struct of {label}"),
                Held::Structed(column.clone(), wrap),
            );
        }
    }
    axis
}

/// The grid of the sets of lists beside a list or an array of structs, which Polars panics on for
/// some elements: every class beside the structs, and the structs beside themselves.
fn set_structs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-set-structs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(sets("method"), |point, which| point.call(*which))
        .axis(
            World::get()
                .columns("receiver")
                .map(|column| Held::column(&column))
                .and(structs("receiver")),
            |point, first| point.receiver = first.clone(),
        )
        .axis(structs("other"), |point, second| point.give(second.clone()))
        .judge(|point| judged(point, &question))
}

/// The grid of the sets of lists of structs beside a list or an array of every class.
fn struct_receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-set-struct-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(sets("method"), |point, which| point.call(*which))
        .axis(structs("receiver"), |point, first| {
            point.receiver = first.clone();
        })
        .axis(World::get().columns_of_run("other"), |point, second| {
            point.give(Held::column(second));
        })
        .judge(|point| judged(point, &question))
}

/// The four sets of lists, and every other method left out for `why`.
fn sets(name: &'static str) -> Choices<Which> {
    methods(
        name,
        |which| {
            matches!(
                which,
                Which::Union | Which::Difference | Which::Intersection | Which::SymmetricDifference
            )
        },
        "only the set methods of lists take the elements of two lists as sets",
    )
}

/// The other list of a set that is a null: a null literal, given each dtype word or none, and the
/// null of the dtype of a column of every class.
fn null_others() -> Choices<Held> {
    let mut axis = Choices::new("other");
    for (word_label, word) in lists::dtype_words_of_run().iter() {
        axis = axis.with(
            format!("null as {word_label}"),
            Held::Literal(Written::Null, word.clone()),
        );
    }
    for (label, column) in World::get().columns_of_run("operand").iter() {
        axis = axis.with(
            format!("{label} a null with an explicit dtype"),
            Held::Column(column.clone(), Form::NullWithDtype),
        );
    }
    axis
}

/// The grid of the sets of lists beside a null, in every context: Polars asserts the lengths of the
/// validity of the lists and the null where one list stands beside the lists of a group.
fn set_nulls_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-set-null-classes")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(sets("method"), |point, which| point.call(*which))
        .axis(receivers(), |point, first| point.receive(first))
        .axis(null_others(), |point, second| point.give(second.clone()))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, for each method with its base arguments, beside a column or not.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| point.call(*which))
        .axis(
            Choices::of(
                "beside",
                [("nothing", Beside::Nothing), ("a column", Beside::AColumn)],
            ),
            |point, beside| point.beside = *beside,
        )
        .judge(|point| judged(point, &question))
}

/// The cells no grid can build, and the dtypes the tables have no class of.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(known_operands());
    known.extend(known_set_methods());
    known.push(
        no_value_to_cast(Pattern::new().one_of(
            "other",
            [
                "Categorical a null with an explicit dtype",
                "null as Categorical",
                "null as Categorical itself",
            ],
        ))
        .shared(),
    );
    known
}

/// The set operations on the elements of two lists.
const SETS: [&str; 4] = [
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
    "Expr.list.set_union",
];

/// A built or stored list or array of what the tables have no class for: a list of arrays, of lists
/// or of structs.
const NO_CLASS_ELEMENTS: [&str; 12] = [
    "a list of Array(",
    "a list of List(",
    "a list of Struct(",
    "an array of one Array(",
    "an array of two Array(",
    "an array of three Array(",
    "an array of one List(",
    "an array of two List(",
    "an array of three List(",
    "an array of one Struct(",
    "an array of two Struct(",
    "an array of three Struct(",
];

/// What the grids leave to a `Known` line: the data, the schema and the rows of a set method, the
/// numeric literal without an explicit dtype and the null given a dtype, and the first row.
fn known_set_methods() -> Vec<Known<Kind>> {
    let null_with_dtype = ["a null with an explicit dtype", "null as "];
    let first_row = "the first row is a scalar on every table that has a row, which Polars \
                     broadcasts to the rows of the other operand or takes as a scalar, and the \
                     walk reads it as a count the data decide, which is neither a scalar nor the \
                     table's rows: stricter by design (#232)";
    let mut known: Vec<Known<Kind>> = [
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.list.gather").one_of(
                "contexts",
                [
                    "the first and one out of bounds",
                    "the last",
                    "a column of lists",
                ],
            ),
            "an index of `list.gather` is out of bounds in a list of the table, which the data \
             decide: the indices the grid gives are those of a list of one element or two, and a \
             stored list holds fewer",
        )
        .saying("gather indices are out of bounds"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.list.gather")
                .contains_one_of(
                    "other",
                    [
                        "List(",
                        "list literal [",
                        "a list of Int8",
                        "a list of UInt8",
                        "built list of Int64",
                    ],
                ),
            "an index of `list.gather` is out of bounds in a list of the table, which the data \
             decide: the indices that are given are a column of lists or a list literal, whose \
             values a stored list may not hold as many as",
        )
        .saying("gather indices are out of bounds"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.list.gather")
                .one_of("dtype", ["none", "List(Int8)", "List(UInt8)"]),
            "an index of `list.gather` is out of bounds in a list of the table, which the data \
             decide: the literal indices under each dtype word are those of a list of one element \
             or two, and a stored list holds fewer",
        )
        .saying("gather indices are out of bounds"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("method", SETS),
            "Polars resolves the dtype of a set of two lists to the receiver's and gives the \
             elements of the supertype of both at execution, so the dtype of its schema is not \
             that of its rows, which the tables record as a refusal and the walk keeps (a Polars \
             bug candidate, #292)",
        )
        .saying("the schema says"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("method", SETS)
                .contains_one_of("other", ["struct of "]),
            "the tables have no class for a list of structs, so the walk cannot tell what a set \
             gives of a list beside one, and does not offer it (#237)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("method", SETS)
                .contains_one_of("receiver", ["a list of struct of "]),
            "the tables have no class for a list of structs, so the walk cannot tell what a set \
             gives of one beside another list, and does not offer it (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", SETS)
                .contains_one_of("other", ["list literal ["]),
            "Polars casts a list literal to the dtype of the list beside it, as a scalar, where \
             the tables, measured with columns, record the cast of a column it refuses (#258)",
        )
        .saying("not supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "method",
                    ["Expr.list.concat", SETS[0], SETS[1], SETS[2], SETS[3]],
                )
                .contains_one_of("other", null_with_dtype),
            "Polars gives a null with an explicit dtype a list, a datetime or a string dtype \
             without casting any value, where the tables measure the unsupported cast of the \
             non-null values of the dtype (#228)",
        )
        .saying_one_of(&[
            "casting from ",
            "conversion from ",
            "must specify one field in the struct",
        ]),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("method", SETS)
                .contains_one_of("other", ["a null with an explicit dtype", "null as "]),
            "Polars means to accept a set beside a null, and its kernel reads the validity of the \
             scalar beside the validity of the lists of many rows or groups, and panics in the \
             contexts and after the calls its engines decide, in a group, a window and the order \
             of one (a Polars bug candidate, #292); the grid `list-set-nulls` crosses what follows \
             the call",
        )
        .saying("assertion `left == right` failed"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.list.concat")
                .is("form", "a null with an explicit dtype"),
            "Polars gives a null receiver its explicit dtype without casting any value, where the \
             tables measure the unsupported cast of the non-null values of the dtype (#228)",
        )
        .saying_one_of(&[
            "casting from ",
            "conversion from ",
            "must specify one field in the struct",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("method", "Expr.list.concat")
                .contains_one_of("other", [" as none"]),
            "a numeric literal without an explicit dtype is an operand whose dtype the walk leaves \
             not known, where Polars settles it beside the receiver (#227)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("method", "Expr.list.concat")
                .contains_one_of("other", NO_CLASS_ELEMENTS),
            "the tables have no class for a list of arrays, of lists or of structs, so the walk \
             cannot tell what a call gives of one beside another expression or whether it takes \
             it, and does not offer it (#237)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("method", "Expr.list.concat")
                .starts("third", ""),
            "Polars joins three lists or more by the supertype of one after another, to which it \
             casts each, which the pairs of the tables do not say, so the walk gives no dtype of \
             a call of three or more lists of more than one class and leaves it to Polars (#384)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("method", [SETS[0], SETS[1], SETS[2], SETS[3]])
                .contains_one_of(
                    "other",
                    [
                        "null as List(List(",
                        "null as List(Array(",
                        "null as List(Struct(",
                    ],
                ),
            "the tables have no class for a list of lists, of arrays or of structs, so the walk \
             cannot tell what a set gives of a null of that dtype beside a list, and does not \
             offer it (#237)",
        )
        .saying("is not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.list.concat")
                .contains_one_of("other", NO_CLASS_ELEMENTS),
            "the tables do not measure the method on a list or an array of that inner dtype, which \
             Polars may panic on, so the rule element-dtype-is-measured leaves it out: stricter by \
             design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("form", "the first row"),
            first_row,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("other", [" the first row"]),
            first_row,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("method", "Expr.list.concat")
                .contains_one_of("other", ["as Date", "as Datetime"]),
            "a date literal out of the range of `Date`, and a datetime at the edge of the `Int64` \
             range, are cast to a string by Polars as it gathers them into a list of strings, and \
             panic in the limit of the calendar's range, which Polars already tracks (#292)",
        )
        .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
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
                .is("context", "pivot aggregate")
                .one_of("method", SETS),
            "the tables measure a set method in a pivot's aggregate beside a null, as a group has \
             no other column, and Polars' kernel asserts that the one null is as many as the \
             three values of the group and panics (#826), where the grid's other list is the \
             group's own values, as many: the data decide",
        )
        .saying("Polars panicked"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("method", SETS),
            "the walk cannot tell what a set gives of a list of structs, and Polars' kernel of the \
             sets takes no struct and panics. The same cell gives the panic in one run and an \
             error of Polars in another (#826)",
        )
        .saying("not implemented for dtype Struct"),
    ]
    .map(Known::shared)
    .into();
    known.extend(
        known_of_a_concat_of_structs()
            .into_iter()
            .map(Known::shared),
    );
    known
}

/// The panics of a concat of lists of which one holds structs: an array of structs beside an
/// array, a third of `Binary` beside a struct as the second, and strings and binaries after a
/// `Struct`. A debug build of Polars asserts the dtype of what each joins; a release build panics
/// after a `Struct`, and refuses the others with an error, beside which a task can panic.
fn known_of_a_concat_of_structs() -> Vec<Known<Kind>> {
    let concat = || Pattern::new().is("method", "Expr.list.concat");
    let after_a_struct = concat()
        .is("receiver", "Struct(x: Int64, y: String)")
        .one_of("second", ["String", "List(String)"])
        .contains_one_of("third", ["Binary"]);
    let arrays = concat()
        .contains_one_of("receiver", ["Array("])
        .contains_one_of("other", ["array of one Struct(", "array of three Struct("]);
    let strings = concat()
        .one_of("receiver", ["List(String)", "String"])
        .is("second", "Struct(x: Int64, y: String)")
        .contains_one_of("third", ["Binary"]);
    // A release build of dageist refuses the other two with an error, and a task of the
    // streaming engine can panic beside the refusal.
    if !cfg!(debug_assertions) {
        return vec![
            Known::new(
                Kind::PolarsPanicked,
                after_a_struct,
                "the walk cannot tell what a concat gives of a `Struct` beside strings and \
                 binaries, and Polars' kernel of the concat is given values of more than one \
                 dtype, reads each as the dtype of the first and panics; a debug build panics \
                 before it, at its assertion of one dtype for what it joins (#891)",
            )
            .saying("called `Option::unwrap()` on a `None` value"),
            Known::new(
                Kind::PolarsPanicked,
                arrays,
                "the walk cannot tell what a concat gives of an array beside an array of structs. \
                 A release build refuses it with an error, and a task of the streaming engine \
                 can panic in the kernel of the concat beside the refusal, in one run and not in \
                 another; a debug build panics at its assertion of one dtype for what it joins \
                 (a Polars bug candidate, #292)",
            )
            .saying("called `Option::unwrap()` on a `None` value"),
            Known::new(
                Kind::PolarsPanicked,
                strings,
                "the walk cannot tell what a concat gives of strings beside a struct and \
                 binaries. A release build refuses it with an error, and a task of the streaming \
                 engine can panic as it reads the struct as a list beside the refusal, in one \
                 run and not in another; a debug build panics at its assertion of one dtype for \
                 what it joins (a Polars bug candidate, #292)",
            )
            .saying("invalid series dtype: expected `List`, got `struct"),
        ];
    }
    let mut known = vec![
        Known::new(
            Kind::PolarsPanicked,
            after_a_struct,
            "the walk cannot tell what a concat gives of a `Struct` beside strings and binaries, \
             and a debug build of Polars asserts one dtype for what it joins and panics; a \
             release build panics too, in the kernel of the concat (#891)",
        )
        .saying("assertion `left == right` failed"),
    ];
    known.extend([arrays, strings].map(|pattern| {
        Known::new(
            Kind::PolarsPanicked,
            pattern,
            "the walk cannot tell what a concat gives of structs beside values of another dtype, \
             and a debug build of Polars asserts one dtype for what it joins and panics, where a \
             release build refuses the concat with an error, beside which a task can panic. In a \
             debug build, the same cell gives the panic in one run and an error of Polars in \
             another (a Polars bug candidate, #292)",
        )
        .saying("assertion `left == right` failed")
    }));
    known
}

#[test]
fn every_class_beside_every_class_is_what_polars_says() {
    pairs_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_form_of_the_other_expression_is_what_polars_says() {
    forms_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_list_literal_is_what_polars_says() {
    list_literal_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_list_literal_with_every_dtype_word_is_what_polars_says() {
    list_literal_dtypes_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_list_or_an_array_made_of_expressions_is_what_polars_says() {
    built_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_unit_zone_and_precision_in_a_list_is_what_polars_says() {
    units_grid().assert_agree(&known(), 1_000);
}

#[test]
fn the_indices_gather_takes_are_what_polars_says() {
    oob_grid().assert_agree(&known(), 80);
}

#[test]
fn the_widths_of_arrays_are_what_polars_says() {
    widths_grid().assert_agree(&known(), 100);
}

#[test]
fn several_lists_given_to_concat_are_what_polars_says() {
    several_grid().assert_agree(&known(), 100);
}

#[test]
fn each_method_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 500);
}

#[test]
fn a_set_of_lists_beside_structs_is_what_polars_says() {
    set_structs_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_set_of_lists_of_structs_beside_every_class_is_what_polars_says() {
    struct_receivers_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_set_of_lists_beside_a_null_is_what_polars_says_in_every_context() {
    set_nulls_grid().assert_agree(&known(), 1_000);
}
