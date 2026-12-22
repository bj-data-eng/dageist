//! The grids of this file hold nine methods to Polars. Each of the methods follows another column,
//! looks for a value or asks what a dtype holds. The grids check that the walk and Polars both
//! allow or both refuse the step of each cell.
//!
//! The methods are `Expr.min_by` and `max_by`, which give the value of one column where another is
//! least or greatest, `top_k_by` and `bottom_k_by`, which give the `k` values that another column
//! ranks highest or lowest, `dot`, which gives the dot product of two columns, `index_of`, which
//! gives the index of the first row that holds a value, `is_empty`, which says whether a column
//! holds no rows, and `lower_bound` and `upper_bound`, which give the least and the greatest value
//! a dtype holds.
//!
//! Python refuses no argument of these before Polars is asked, as `expr.py` reads: `by` of the four
//! methods that follow another column is one expression or a list of them. `by` of `min_by` and
//! `max_by` is one expression, and that of `top_k_by` and `bottom_k_by` a list of keys, of one key
//! here and with one Boolean `reverse`: the grids of lists of keys and Booleans in
//! `keys_and_boolean_parameters.rs` cross the lists, and the Boolean for each key. Polars refuses,
//! whatever the values, a `by` of another length than what it follows, an `element` whose length is
//! not 1, one that is no dtype the values hold, and the receivers that hold no bound.
//!
//! What the grids cross:
//!
//! - the receiver of each method: a column of every class and dtype of the world, lists, arrays and
//!   structs included, and how it is given: the column, its first value, its first row, which runs
//!   on a table of no rows and has no null among its values, and a literal of the class;
//! - the key `by` of the four methods that follow one, and the `other` of `dot`: a column of every
//!   class and dtype of the world in each form, a null with the explicit dtype of the class, a
//!   numeric literal at the edges of the integers and of the floats given each dtype or no explicit
//!   dtype, and a null given each dtype or no explicit dtype, beside a receiver of each class in
//!   every form;
//! - the `element` of `index_of`: the same, beside a receiver of every class, with the value of the
//!   class of the receiver as the one it is held to;
//! - the count `k` of `top_k_by` and `bottom_k_by`: the same forms, at the edges of the integers
//!   and the floats;
//! - each class of `other` beside each class of receiver of `dot`, a column in each of the forms;
//! - each Boolean parameter, `reverse` and `ignore_nulls`, set each way;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate;
//! - a bound of a bound, with no method, an absolute value, a sum or the first value between the
//!   two, in every context, beside a column of an integer, of a string, of a float and of a date;
//! - a numeric literal, with or without an explicit dtype, as the bound's receiver, after the
//!   methods that keep it dynamic, give it a dtype or are not followed.
//!
//! Polars is asked as a step, on a table of three rows and on an empty table, as the tables
//! count a combination. A cell is agreed on where the walk and Polars both allow it with the dtype
//! Polars gives, the full name of it where both allow the call in a select, or both refuse it, and
//! the dtype of the schema is compared even where the rows then fail.
//!
//! What the axes leave out, and why:
//!
//! - the keys, the others, the elements and the counts are crossed in a select only, and with the
//!   receivers that the rule of each reads: a context does not read an argument differently, and
//!   the grid of every context crosses each method with its base arguments;
//! - the Boolean parameters are crossed in a select only, for the same reason;
//! - the bound of a numeric literal is crossed in a select only, with the methods that come
//!   between, the literal with or without an explicit dtype. The grids of the numeric literals
//!   without an explicit dtype hold it in every context. A quick run keeps one literal of each sign
//!   and class;
//! - the classes of `other` of `dot` and the classes of receiver of `index_of` are crossed with a
//!   column alone, and the forms of each with a receiver of a few classes: the class decides which
//!   pairs Polars multiplies and which values it looks up, and the form decides how many.

use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::df;
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, KEYS, NO_CLASS, given, known_unbuildable, select};
use super::value_methods::{Operand, dtype_polars_gives, operand_forms, operands};

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    MinBy,
    MaxBy,
    TopKBy,
    BottomKBy,
    Dot,
    IndexOf,
    IsEmpty,
    LowerBound,
    UpperBound,
}

impl Which {
    const ALL: [Self; 9] = [
        Self::MinBy,
        Self::MaxBy,
        Self::TopKBy,
        Self::BottomKBy,
        Self::Dot,
        Self::IndexOf,
        Self::IsEmpty,
        Self::LowerBound,
        Self::UpperBound,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::MinBy => "Expr.min_by",
            Self::MaxBy => "Expr.max_by",
            Self::TopKBy => "Expr.top_k_by",
            Self::BottomKBy => "Expr.bottom_k_by",
            Self::Dot => "Expr.dot",
            Self::IndexOf => "Expr.index_of",
            Self::IsEmpty => "Expr.is_empty",
            Self::LowerBound => "Expr.lower_bound",
            Self::UpperBound => "Expr.upper_bound",
        }
    }

    /// The name of the parameter that is a key the values follow, where the method has one.
    const fn key(self) -> Option<&'static str> {
        match self {
            Self::MinBy | Self::MaxBy | Self::TopKBy | Self::BottomKBy => Some("by"),
            _ => None,
        }
    }

    /// The name of the parameter that is another operand of the values, where it is not the key,
    /// the count or the element.
    const fn other(self) -> Option<&'static str> {
        match self {
            Self::Dot => Some("other"),
            _ => None,
        }
    }

    /// Whether the method takes a count `k`.
    const fn counts(self) -> bool {
        matches!(self, Self::TopKBy | Self::BottomKBy)
    }

    /// Whether the method looks for an element.
    const fn looks_for_one(self) -> bool {
        matches!(self, Self::IndexOf)
    }

    /// The Boolean parameter the method takes, where it takes one.
    const fn boolean(self) -> Option<&'static str> {
        match self {
            Self::TopKBy | Self::BottomKBy => Some("reverse"),
            Self::IsEmpty => Some("ignore_nulls"),
            _ => None,
        }
    }
}

/// Every method as an axis named `name`, with `keep` of them.
fn methods(name: &'static str, keep: impl Fn(Which) -> bool) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = if keep(which) {
            axis.with(which.id(), which)
        } else {
            axis.leave_out(
                which.id(),
                "the grid crosses what the method reads; the other grids of the file hold the rest",
            )
        };
    }
    axis
}

/// What a parameter that is an expression is given: an operand of the value grids, or the value of
/// the receiver's own class, which an `index_of` is held to.
#[derive(Debug, Clone)]
enum Given {
    Operand(Operand),
    /// A literal of the class of the receiver where the editor writes one, else a null given its
    /// dtype, else the first value of the receiver, which is a scalar of its own dtype.
    OfReceiver,
}

/// How the key is given by default: a column of `Int64`.
fn base_key() -> Given {
    Given::Operand(Operand::Column(
        World::get().column("Int64").clone(),
        Form::Column,
    ))
}

/// What `k` is given by default: an integer literal of the dtype `Int64`.
fn base_count() -> Given {
    Given::Operand(Operand::Literal(
        Written::Integer(2),
        Some("Int64".to_owned()),
    ))
}

/// What a cell asks: one call of a method, in a context, on a column.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    /// The Booleans and the options a call is given.
    arguments: Map<String, Value>,
    receiver: Column,
    form: Form,
    /// The key, the other expression, the element or the count that the cell gives, and the name
    /// of the parameter it is given as.
    operands: Vec<(&'static str, Given)>,
    expression_context: ExpressionContext,
    /// The methods between the receiver and the call: no method, or a bound and what follows it.
    before: Vec<Value>,
}

/// The expression of an operand given as the parameter `name` of the call at `expression_context`.
fn operand_expression(spec: &Spec, given_as: &Given) -> Result<Value, String> {
    match given_as {
        Given::Operand(Operand::Column(column, form)) => {
            let (root, methods) = given(column, *form, spec.expression_context, "as the operand")?;
            Ok(expression_from(root, methods))
        }
        Given::Operand(Operand::Literal(written, word)) => Ok(written.expression(word.as_deref())),
        Given::OfReceiver => {
            let own = spec
                .receiver
                .class
                .and_then(|class| literals::one_of(class).or_else(|| literals::null_of(class)));
            match own {
                Some(literal) => Ok(literal.expression()),
                None => {
                    let (root, methods) = given(
                        &spec.receiver,
                        Form::Scalar,
                        spec.expression_context,
                        "as the element",
                    )?;
                    Ok(expression_from(root, methods))
                }
            }
        }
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
    methods.extend(spec.before.iter().cloned());
    let mut arguments = spec.arguments.clone();
    for (name, given_as) in &spec.operands {
        let held = operand_expression(spec, given_as)?;
        // The ranking methods take their keys as a list, of one key here: the grids of lists of
        // keys and Booleans hold the rest.
        let held = if spec.which.counts() && *name == "by" {
            many(vec![held])
        } else {
            held
        };
        arguments.insert((*name).to_owned(), held);
    }
    methods.push(call(spec.which.id(), Value::Object(arguments)));
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    for (_, given_as) in &spec.operands {
        if let Given::Operand(Operand::Column(operand, _)) = given_as {
            labels.push(operand.label.as_str());
        }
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

/// The columns that stand as the receiver where a grid crosses an argument: one of an integer, of a
/// string, of a float and of a date, so that a receiver a bound is held for, one it is refused for
/// and one it gives another dtype for are each met. The grid of the receivers crosses the rest.
fn own_receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for label in ["Int64", "String", "Float64", "Date"] {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid crosses an argument with an integer, a string, a float and a date: the grid of \
         the receivers crosses every class",
    )
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    which: Option<Which>,
    arguments: Map<String, Value>,
    receiver: Option<Column>,
    form: Option<Form>,
    operands: Vec<(&'static str, Given)>,
    expression_context: Option<ExpressionContext>,
    before: Vec<Value>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no method")?,
            arguments: self.arguments.clone(),
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            operands: self.operands.clone(),
            expression_context: self.expression_context.unwrap_or_else(select),
            before: self.before.clone(),
        })
    }

    /// The method is the one given, with its base arguments: a key of integers, another expression
    /// of integers, the value of the receiver's own class as the element, and the count of two.
    fn call(&mut self, which: Which) {
        self.which = Some(which);
        self.arguments = Map::new();
        self.operands.clear();
        if let Some(name) = which.key() {
            self.operands.push((name, base_key()));
        }
        if let Some(name) = which.other() {
            self.operands.push((name, base_key()));
        }
        if which.counts() {
            self.operands.push(("k", base_count()));
        }
        if which.looks_for_one() {
            self.operands.push(("element", Given::OfReceiver));
        }
    }

    /// The parameter `name` is given `given_as`, instead of what it was given.
    fn give(&mut self, name: &'static str, given_as: Given) {
        match self.operands.iter_mut().find(|(held, _)| *held == name) {
            Some(held) => held.1 = given_as,
            None => self.operands.push((name, given_as)),
        }
    }
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case.as_ref().ok().filter(|_| held).map(dtype_polars_gives);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// Why the grids that cross an argument stand in a select only.
const SELECT_ONLY_ARGUMENTS: &str = "every argument is crossed in a select only: a context does \
     not read an argument differently, except that Polars may not evaluate a call in a context, \
     and the refusals of the keys, the others, the elements and the counts are Polars', whatever \
     the context; the grid of every context crosses each method with its base arguments";

fn forms() -> Choices<Form> {
    Form::axis("form")
}

/// The grid of every class of receiver in every form, for each method with its base arguments.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("by-and-bounds-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which)
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, for each method with its base arguments, over a column of an integer,
/// of a string, of a float and of a date.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("by-and-bounds-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which)
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// What stands between a value and the bound that is asked of it.
#[derive(Debug, Clone, Copy)]
enum Between {
    Nothing,
    Absolute,
    CumSum,
    CumSumThenAbsolute,
    CumProd,
    CumMax,
    AddIntegerWithoutDtype,
    FillNullIntegerWithoutDtype,
    FilledForward,
    FilledForwardThenAbsolute,
    CastToInt64,
    Summed,
    First,
}

impl Between {
    fn methods(self) -> Vec<Value> {
        match self {
            Self::Nothing => Vec::new(),
            Self::Absolute => vec![call("Expr.abs", json!({}))],
            Self::CumSum => vec![call("Expr.cum_sum", json!({}))],
            Self::CumSumThenAbsolute => {
                vec![call("Expr.cum_sum", json!({})), call("Expr.abs", json!({}))]
            }
            Self::CumProd => vec![call("Expr.cum_prod", json!({}))],
            Self::CumMax => vec![call("Expr.cum_max", json!({}))],
            Self::AddIntegerWithoutDtype => vec![call(
                "Expr.add",
                json!({ "other": Written::Integer(1).expression(None) }),
            )],
            Self::FillNullIntegerWithoutDtype => vec![call(
                "Expr.fill_null",
                json!({ "value": Written::Integer(0).expression(None) }),
            )],
            Self::FilledForward => vec![call(
                "Expr.fill_null",
                json!({ "strategy": doc::choice("forward") }),
            )],
            Self::FilledForwardThenAbsolute => vec![
                call(
                    "Expr.fill_null",
                    json!({ "strategy": doc::choice("forward") }),
                ),
                call("Expr.abs", json!({})),
            ],
            Self::CastToInt64 => vec![call("Expr.cast", json!({ "dtype": doc::dtype("Int64") }))],
            Self::Summed => vec![call("Expr.sum", json!({}))],
            Self::First => vec![call("Expr.first", json!({}))],
        }
    }
}

/// What stands between a numeric literal and the bound that is asked of it: the methods that keep
/// it dynamic, the ones that give it a dtype and the ones the walk does not follow.
fn betweens() -> Choices<Between> {
    Choices::of(
        "between",
        [
            ("no method", Between::Nothing),
            ("its absolute value", Between::Absolute),
            ("a cumulative sum", Between::CumSum),
            (
                "a cumulative sum, then its absolute value",
                Between::CumSumThenAbsolute,
            ),
            ("a running product", Between::CumProd),
            ("a running greatest", Between::CumMax),
            ("a sum with a literal", Between::AddIntegerWithoutDtype),
            (
                "a fill with a literal",
                Between::FillNullIntegerWithoutDtype,
            ),
            ("a fill from the row before", Between::FilledForward),
            (
                "a fill from the row before, then its absolute value",
                Between::FilledForwardThenAbsolute,
            ),
            ("a cast to Int64", Between::CastToInt64),
        ],
    )
}

/// What stands between a bound and the bound of it: no method, an elementwise method that Polars
/// evaluates, an aggregation, and a method that gives the first value.
fn betweens_of_a_bound() -> Choices<Between> {
    Choices::of(
        "between",
        [
            ("no method", Between::Nothing),
            ("its absolute value", Between::Absolute),
            ("its sum", Between::Summed),
            ("its first value", Between::First),
        ],
    )
}

/// One cell of the grid of the bounds of a numeric literal.
#[derive(Default)]
struct LiteralPoint {
    which: Option<Which>,
    literal: Option<Written>,
    with_dtype: bool,
    between: Option<Between>,
    expression_context: Option<ExpressionContext>,
}

/// Why the grid of the bound of a numeric literal stands in a select only.
const SELECT_ONLY_LITERALS: &str = "a numeric literal is crossed in a select only: the grids of \
     the numeric literals without an explicit dtype hold the bound of such a literal in every \
     context, and a context does not read a bound differently";

/// The grid of the bound of a numeric literal, with or without an explicit dtype, after what stands
/// between it and the bound.
fn literals_grid() -> Verdicts<Outcome> {
    let question = question();
    // At a quick run, one literal of each class the walk and Polars tell apart: an integer by its
    // sign and the smallest integer dtype that holds it, and a float by its sign and by whether it
    // has a fraction or is zero.
    let numbers = literals::edge_integers()
        .and(literals::edge_floats())
        .named("literal")
        .one_of_each(
            Scale::of_run(),
            "the sign and class of an integer, and the sign, fraction and zero of a float",
            |_, written| match written {
                Written::Integer(literal) => {
                    format!("{:?}", literals::sign_and_dtype_of_integer(*literal))
                }
                Written::Float(literal) => format!(
                    "float {} {} {}",
                    literal.is_sign_negative(),
                    literal.fract() != 0.0,
                    *literal == 0.0
                ),
                other => other.label(),
            },
        );
    Grid::<LiteralPoint>::new("by-and-bounds-literals")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_LITERALS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| {
                matches!(which, Which::LowerBound | Which::UpperBound)
            }),
            |point, which| point.which = Some(*which),
        )
        .axis(numbers, |point, literal| {
            point.literal = Some(literal.clone())
        })
        .axis(
            Choices::of(
                "dtype",
                [
                    ("without an explicit dtype", false),
                    ("as its own dtype", true),
                ],
            ),
            |point, with_dtype| point.with_dtype = *with_dtype,
        )
        .axis(betweens(), |point, between| point.between = Some(*between))
        .judge(|point| {
            let (
                Some(which),
                Some(literal),
                Some(between),
                Some(ExpressionContext::Context(context)),
            ) = (
                point.which,
                &point.literal,
                point.between,
                point.expression_context,
            )
            else {
                return Judged::new(Outcome::Unbuildable("a cell holds no choice".to_owned()));
            };
            let word = point.with_dtype.then_some(match literal {
                Written::Float(_) => "Float64",
                _ => "Int64",
            });
            let mut methods = between.methods();
            methods.push(call(which.id(), json!({})));
            let held = expression_from(literal.call(word), methods);
            let case = contexts::at(context, held, World::get().of(&["Int64"]));
            let in_a_select = context == Context::step(Outer::Select);
            let held_to_polars = case
                .as_ref()
                .ok()
                .filter(|_| in_a_select)
                .map(dtype_polars_gives);
            let judged = question.judge(case);
            match (judged.outcome(), held_to_polars.flatten()) {
                (Outcome::BothAllow, Some(difference)) => {
                    Judged::new(Outcome::DtypeDiffers(difference))
                }
                _ => judged,
            }
        })
}

/// The grid of a bound of a bound: a bound that follows a bound, with no method, an elementwise
/// method or an aggregation between them, in every context. In the query plan, Polars replaces the
/// last bound with a literal and drops every expression before it, so that what stands between the
/// two is not evaluated, in whatever context the expression stands.
fn bound_of_a_bound_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("by-and-bounds-bound-of-a-bound")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("outer bound", |which| {
                matches!(which, Which::LowerBound | Which::UpperBound)
            }),
            |point, which| point.call(*which),
        )
        .axis(
            Choices::of(
                "inner bound",
                [
                    (Which::LowerBound.id(), Which::LowerBound),
                    (Which::UpperBound.id(), Which::UpperBound),
                ],
            ),
            |point, which| point.before = vec![call(which.id(), json!({}))],
        )
        .axis(betweens_of_a_bound(), |point, between| {
            point.before.extend(between.methods());
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the bound drops what it follows, whatever form that is: the grid of the contexts \
                 crosses every form with one bound",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The grid of each Boolean parameter, set each way, beside every form of the receiver.
fn boolean_parameters_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut settings = Choices::new("setting");
    for which in Which::ALL {
        if let Some(boolean) = which.boolean() {
            for set in [true, false] {
                settings = settings.with(
                    format!("{} {boolean}={set}", which.id()),
                    (which, boolean, set),
                );
            }
        }
    }
    Grid::<Point>::new("by-and-bounds-boolean-parameters")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(settings, |point, (which, boolean, set)| {
            point.call(*which);
            point
                .arguments
                .insert((*boolean).to_owned(), doc::boolean(*set));
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// Every operand as an axis named `name`: the columns of the world in each form, a numeric literal
/// at the edges and a null, each given each dtype or no explicit dtype, as the grid of `truncdiv`
/// crosses them.
fn given_operands(name: &'static str, parameter: &'static str) -> Choices<(&'static str, Given)> {
    let mut axis = Choices::new(name);
    for (label, operand) in operands(name).iter() {
        axis = axis.with(
            label.to_owned(),
            (parameter, Given::Operand(operand.clone())),
        );
    }
    axis
}

/// What the key of the four methods, the other expression of `dot`, the element of `index_of` and
/// the count of `top_k_by` and `bottom_k_by` are, one grid for each parameter, crossed with a
/// receiver of every form and of the classes of `own_receivers`.
fn operands_grid(
    name: &'static str,
    keep: fn(Which) -> bool,
    parameter: &'static str,
) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", keep), |point, which| point.call(*which))
        .axis(
            given_operands("operand", parameter),
            |point, (name, operand)| {
                point.give(name, operand.clone());
            },
        )
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of the key of the four methods that follow another column.
fn keys_grid() -> Verdicts<Outcome> {
    operands_grid("by-and-bounds-keys", |which| which.key().is_some(), "by")
}

/// The grid of the other expression of `dot`.
fn others_grid() -> Verdicts<Outcome> {
    operands_grid(
        "by-and-bounds-others",
        |which| which.other().is_some(),
        "other",
    )
}

/// The grid of the count of `top_k_by` and `bottom_k_by`.
fn counts_grid() -> Verdicts<Outcome> {
    operands_grid("by-and-bounds-counts", |which| which.counts(), "k")
}

/// The grid of the element of `index_of`, beside a receiver of every class: the dtype the values
/// hold decides what Polars looks up, so every class is crossed with every operand, as a column.
fn elements_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut operands = given_operands("operand", "element");
    operands = operands.with("the value of the receiver", ("element", Given::OfReceiver));
    Grid::<Point>::new("by-and-bounds-elements")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which.looks_for_one()),
            |point, which| point.call(*which),
        )
        .axis(operands, |point, (name, operand)| {
            point.give(name, operand.clone());
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change which dtype Polars looks a value up \
                 in: the grid of the receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The grid of every class of receiver beside every class of the other expression of `dot`, each a
/// column.
fn pairs_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut others = Choices::new("operand");
    for (label, column) in World::get().columns("other").iter() {
        others = others.with(
            label.to_owned(),
            Given::Operand(Operand::Column(column.clone(), Form::Column)),
        );
    }
    Grid::<Point>::new("by-and-bounds-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which.other().is_some()),
            |point, which| point.call(*which),
        )
        .axis(others, |point, operand| {
            point.give("other", operand.clone())
        })
        .axis(World::get().columns("receiver"), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change which pairs Polars multiplies: the grid \
                 of the others crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The forms of a column as the key, the other expression or the element beside a receiver of every
/// form, for a receiver of an integer: the result length of each decides how Polars broadcasts
/// them.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut operands = Choices::new("operand");
    for (label, column) in World::get().columns_of_run("operand").iter() {
        for (form_label, form) in operand_forms().iter() {
            operands = operands.with(
                format!("{label} {form_label}"),
                Given::Operand(Operand::Column(column.clone(), *form)),
            );
        }
    }
    Grid::<Point>::new("by-and-bounds-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| {
                which.key().is_some() || which.other().is_some()
            }),
            |point, which| point.call(*which),
        )
        .axis(operands, |point, operand| {
            let name = point
                .which
                .and_then(|which| which.key().or_else(|| which.other()))
                .expect("a method that is given a key or another expression");
            point.give(name, operand.clone());
        })
        .axis(
            Choices::of(
                "receiver",
                [("Int64", World::get().column("Int64").clone())],
            )
            .leave_out(
                "every other class",
                "the form of an operand does not change with the class of the receiver: the \
                 grids of the keys and the others cross a few classes, and the grid of the \
                 receivers every class",
            ),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// What the grids that cross every method of the catalogue leave apart of the methods of this one,
/// where `axis` is the axis that names the method or the parameter of it that is given: an element
/// literal without an explicit dtype beside a receiver Polars cannot cast it to, a numeric literal
/// as what `dot` multiplies by, the values of a group as the keys that rank a scalar, and a date
/// that `add_business_days` is given that falls on a day the week mask leaves out.
pub(super) fn known_in_the_grids_of_every_method(axis: &'static str) -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["Expr.index_of"]),
            "Polars casts the element of index_of to the dtype of the receiver without a loss, and \
             refuses a numeric literal without an explicit dtype that the dtype cannot hold at \
             schema resolution, which the walk does not read (#225, #504)",
        )
        .saying_one_of(&[
            "losslessly to i",
            "losslessly to u",
            "losslessly to f",
            "losslessly to decimal",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["Expr.index_of"]),
            "Polars casts the element of index_of to the dtype of the receiver without a loss, and \
             refuses a numeric literal without an explicit dtype beside a Boolean, a string, \
             nulls, a list, an array or a struct, or a value of another dtype beside a numeric \
             literal as the receiver, or a float literal without an explicit dtype, whether it has \
             a fraction or not, beside floats of fewer than 64 bits, where the walk allows it \
             beside another dtype (#227, #504)",
        )
        .saying_one_of(&[
            "losslessly to bool",
            "losslessly to str",
            "losslessly to null",
            "losslessly to list",
            "losslessly to array",
            "losslessly to struct",
            "to dyn",
            "from dyn",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["Expr.dot"]),
            "Polars multiplies a list, an array or a string by a numeric literal without an \
             explicit dtype and refuses the sum of the product, as it refuses the sum of the \
             product of two of them, which the walk allows beside a numeric literal (#227)",
        )
        .saying("operation not supported for dtype"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["Expr.bottom_k_by", "Expr.top_k_by"]),
            "a literal, the first value of a column or an aggregate that the values of a group \
             rank is a scalar, which Polars refuses in a group as of another length than the \
             values it ranks, and takes in a select. The walk does not follow the result length of \
             a call of a scalar beside the values of a group (#252)",
        )
        .saying("should have the same length as the source column length"),
        super::business_days::a_date_that_is_no_business_day(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["Expr.dt.add_business_days"]),
        ),
    ]
    .map(Known::shared)
    .into()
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
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars lets an aggregate that gives one value per row of its group stand in a \
                 pivot where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "the first row"),
                "the first row is one row on every table that has one, which Polars broadcasts to \
                 the rows of the other operands or takes as a scalar. The walk reads it as a count \
                 the data decide, which is neither a scalar nor the table's rows, and refuses it \
                 beside other values: stricter by design (#232)",
            )
            .saying_one_of(&[
                "rule values-meet-in-count",
                "neither 1 nor the height of the table, cannot end in",
            ]),
            // A key that is wholly a scalar is taken whole by Polars and not evaluated.
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("context", KEYS)
                    .one_of("form", ["a scalar", "a literal"]),
                "a key that is wholly a scalar, a literal or the first value of a column, is taken \
                 whole by Polars whatever calls it holds, as a sort key or an order key of a \
                 window, and is not evaluated: the walk refuses a call of such a key by what it \
                 refuses when it is run (the limit of a key that is wholly a scalar)",
            ),
        ]
        .map(Known::shared),
    );
    known.extend(
        [
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().contains_one_of("operand", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one or whether it takes it as a key, a count or an element, \
                 and does not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of("method", ["Expr.bottom_k_by", "Expr.top_k_by"]),
                "Polars casts the count of top_k_by and bottom_k_by as it casts that of top_k and \
                 bottom_k, to an index of 32 bits: a negative count, a null, a string or a numeric \
                 value that its dtype cannot hold is refused at execution, and the walk reads no \
                 value of a count (#229)",
            )
            .saying("invalid value of 'k' in top_k"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.bottom_k_by", "Expr.top_k_by"])
                    .contains_one_of("operand", [" a scalar"]),
                "the first value of a column of a table with no rows is a null, which is no count \
                 Polars reads at execution: the rows decide, and the walk reads the first value of \
                 a column as the count it is on a table that has a row",
            )
            .saying("the table with no rows: invalid value of 'k' in top_k"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.bottom_k_by", "Expr.top_k_by"])
                    .is("context", "aggregate > condition.value"),
                "the call gives as many values as it is given a count of, which Polars takes beside \
                 the values of a group where the group has as many, as the sample's groups do, and \
                 the walk refuses a count of values that the arguments decide beside another by the \
                 rule values-meet-in-count, whatever the count is: stricter by design",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.bottom_k_by", "Expr.top_k_by"])
                    .is("context", "window"),
                "the walk refuses a window whose input is a count of values that the arguments \
                 decide, by the rule window-input-is-not-counted, whatever the partition is: \
                 stricter by design",
            )
            .saying("rule window-input-is-not-counted"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.bottom_k_by", "Expr.top_k_by"])
                    .one_of("context", ["aggregate", "window that joins"])
                    .one_of("form", ["a literal", "a scalar"]),
                "a literal or the first value of a column that a group's values rank is a scalar, \
                 which Polars refuses in a group as of another length than the values it ranks, \
                 and takes in a select. The walk does not follow the result length of a call of a \
                 scalar beside the values of a group (#252)",
            )
            .saying("should have the same length as the source column length"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.max_by", "Expr.min_by"])
                    .one_of(
                        "context",
                        [
                            "aggregate",
                            "aggregate > condition.value",
                            "having",
                            "window",
                            "window that joins",
                        ],
                    )
                    .is("form", "the first row"),
                "the first row is one row on every table that has one, which Polars takes beside \
                 the others in a select and refuses beside the values of a group that has more \
                 rows, as of another length than they. The walk reads it as a count the data \
                 decide, and does not check its length against the values of a group (#232)",
            )
            .saying("matching group lengths"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("method", "Expr.index_of")
                    .is("receiver", "Float16")
                    .contains_one_of("operand", [" as none"]),
                "Polars casts an element literal without an explicit dtype to the dtype of the \
                 receiver, without a loss. It refuses a numeric literal that `Float16` cannot hold \
                 so: any float literal without an explicit dtype, whether it has a fraction or \
                 not, and the integers 32768 and -32768, which the walk does not read and allows \
                 (#225, #504)",
            )
            .saying("losslessly"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("method", ["Expr.lower_bound", "Expr.upper_bound"])
                    .is("context", "aggregate > over.partition_by")
                    .one_of("form", ["a scalar", "the first row"]),
                "in the query plan, Polars replaces the bound of a dtype with a literal of it and \
                 drops the one value it follows before it checks the partition of a window in a \
                 group, and the walk refuses the key by what the tables say of the call before the \
                 bound, the one value that Polars no longer evaluates (#278)",
            )
            .saying("non-elementwise `partition_by`"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .is("context", "aggregate > over.partition_by")
                    .one_of("between", ["its first value", "its sum"]),
                "in the query plan, Polars replaces the bound of a dtype with a literal of it and \
                 drops what it follows, a value of the group among it, before it checks the \
                 partition of a window in a group, and the walk refuses the key by what the tables \
                 say of the call before the bound, which Polars no longer evaluates (#278)",
            )
            .saying("non-elementwise `partition_by`"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .is("method", "Expr.dot")
                    .one_of("context", KEYS)
                    .is("receiver", "Date"),
                "a key that is a scalar, as the dot product is, is taken whole by Polars and not \
                 evaluated in what orders the rows, so Polars does not multiply its operands there, where the \
                 walk refuses the product of a date by an integer as it does where it is \
                 evaluated: stricter by design",
            )
            .saying("not allowed on"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new()
                    .is("dtype", "without an explicit dtype")
                    .is("between", "a fill with a literal"),
                "a numeric literal without an explicit dtype that is filled with another numeric \
                 literal is the supertype of the two, which Polars gives a dtype and the walk \
                 leaves not known, as it leaves the dtype of such a literal beside another operand \
                 (#227)",
            )
            .saying("the dtype of the expression before `Expr.fill_null` is not known"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().is("dtype", "as its own dtype").one_of(
                    "between",
                    [
                        "a fill from the row before",
                        "a fill from the row before, then its absolute value",
                        "a cast to Int64",
                    ],
                ),
                "the walk does not say what a literal gives after a fill that carries the last \
                 value along or a cast to a dtype other than its own, as the tables read a literal \
                 as a column of its dtype and not as the scalar it is (#258)",
            )
            .saying("the dtype of the expression before"),
            Known::new(
                Kind::DtypeDiffers,
                Pattern::new()
                    .is("dtype", "without an explicit dtype")
                    .is("between", "a running product"),
                "Polars resolves the running product of a float literal without an explicit dtype \
                 to Int64 at schema resolution and gives Float64 at execution, so the bound of the \
                 resolved dtype is that of Int64, where the walk gives the Float64 of execution (a \
                 Polars bug candidate, #292)",
            )
            .saying("Polars gives Int64"),
        ]
        .map(Known::shared),
    );
    known.extend(super::value_methods::known_arguments());
    known.extend(super::value_methods::known_operands());
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().is("method", "Expr.dot"),
                "Polars panics in a debug build where the sum of the products of two literals \
                 overflows: a check that only a debug build makes, which a release build does \
                 not",
            )
            .saying("attempt to add with overflow")
            .shared(),
        );
    }
    known
}

#[test]
fn every_receiver_of_a_by_or_a_bound_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_by_or_a_bound_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_boolean_parameter_of_a_by_or_a_bound_is_what_polars_says() {
    boolean_parameters_grid().assert_agree(&known(), 96);
}

#[test]
fn every_key_is_what_polars_says() {
    keys_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_other_of_dot_is_what_polars_says() {
    others_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_count_of_a_top_k_by_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_element_of_index_of_is_what_polars_says() {
    elements_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_pair_of_classes_of_dot_is_what_polars_says() {
    pairs_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_form_of_a_key_and_an_other_is_what_polars_says() {
    forms_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_bound_of_a_bound_is_what_polars_says_in_every_context() {
    bound_of_a_bound_grid().assert_agree(&known(), 1_000);
}

#[test]
fn the_bound_of_a_numeric_literal_is_what_polars_says_in_every_context() {
    literals_grid().assert_agree(&known(), 1_000);
}
