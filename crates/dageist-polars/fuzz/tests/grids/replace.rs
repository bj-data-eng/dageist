//! The grids of this file hold `replace` and `replace_strict` to Polars. They check that the walk
//! and Polars both allow or both refuse the step of each cell.
//!
//! A replacement looks a value of its receiver up in `old` and gives what `new` says in its place;
//! the strict one gives `default` where it finds no match, and `return_dtype` is the dtype it casts
//! what it gives to. What the grids cross:
//!
//! - the receiver: a column of every class and dtype of the world, lists and arrays included, and
//!   how it is given: the column, one value of it, its first row, which executes on a table of zero
//!   rows and has no null among its values, and a literal of the class;
//! - the shape of `old`, `new` and `default`: a literal of the receiver's class, a null literal of
//!   its dtype, a null literal without an explicit dtype, the receiver's column, one value of it
//!   and a count of it, and for `default` that it is left out;
//! - for a list or an array, a literal and a null of its inner dtype, which Polars takes as what
//!   the whole list is looked up by (the issues 210 and 233), in a context and a pivot's aggregate
//!   too; a struct is given none, as the editor writes no literal of one;
//! - the value and the dtype of a literal given as one of them, every value at the edges of every
//!   class and every dtype a document writes, and a column of every other class given as one;
//! - `return_dtype`, every dtype a document writes;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate.
//!
//! Polars is asked as a step, in the rows of a table of three and, where it accepts them, of a
//! table of zero rows, as the tables count a combination. A cell is agreed on where the walk and
//! Polars both allow it with the dtype Polars gives at each part of it, or both refuse it, and the
//! dtype of schema resolution is compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - the shapes cross a column of the receiver, one value of it and a count of two values of it,
//!   not a count of another size, since a count is what the data decide and the walk reads none;
//! - a column of another class is given as one argument at a time, with the receiver's own column
//!   beside it, and no two other columns together;
//! - the contexts cross a replacement that ends the expression and one that an aggregation follows,
//!   `max`, which makes what a key reads one value; another aggregation or a longer expression
//!   after the replacement is no other shape of what a context reads, and the campaigns look for
//!   it;
//! - the chained grids cross a replacement of the receiver's own values that the replacement of the
//!   cell follows, in a select only: the first is given the receiver's column as `new` and, if it
//!   is strict, as `default`, and its `old` is the receiver's column or a column of every other
//!   class; what its `old` is cast to is the receiver's dtype, where Polars checks `old` for
//!   duplicates before the cast, so how many values the first gives is what the data decide, and
//!   the walk reads it as the receiver's count; a third replacement or another call between the two
//!   is no other shape of what the second meets;
//! - the literal grids cross every literal in one argument and a value of the receiver's class in
//!   the others, in a select only: the contexts do not read a literal differently, which the grid
//!   of every context holds with a literal of the receiver's class;
//! - the mapping Python writes as a dict and a list literal are not documents, as the explanation
//!   says, so only expressions are given;
//! - `return_dtype` crosses the cases of the scenarios, not every shape, since it casts what `new`
//!   gives whatever its shape is.

use super::rolling::{unbuildable_classes, where_a_literal_does_not_cast};
use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, column_call, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Literal};
use dageist_polars_fuzz::world::{Column, DTYPE_GROUP_OF_COLUMN, World};
use polars::prelude::df;
use serde_json::{Value, json};

/// How the receiver of a replacement is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The column.
    Column,
    /// The first value of the column, which a table of zero rows gives a null for.
    Scalar,
    /// The first row of the column: no null of it, and no value of a table of zero rows, so that it
    /// executes on both tables where the column holds a null.
    FirstRow,
    /// A literal of the class of the column.
    Literal,
}

impl Form {
    fn axis() -> Choices<Self> {
        Choices::of(
            "form",
            [
                ("a column", Self::Column),
                ("one value", Self::Scalar),
                ("the first row", Self::FirstRow),
                ("a literal", Self::Literal),
            ],
        )
    }

    fn methods(self) -> Vec<Value> {
        match self {
            Self::Column | Self::Literal => Vec::new(),
            Self::Scalar => vec![call("Expr.first", json!({}))],
            Self::FirstRow => vec![call("Expr.head", json!({ "n": integer_literal(1) }))],
        }
    }
}

fn integer_literal(number: i64) -> Value {
    dageist_polars_fuzz::doc::integer_literal(number)
}

/// How an argument of the replacement is given, as far as the receiver's class and column say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    /// Left out, which only `default` may be.
    Omitted,
    /// A literal of the receiver's class.
    Literal,
    /// A null literal of the receiver's class.
    NullWithDtype,
    /// A null literal without an explicit dtype.
    NullWithoutDtype,
    /// The receiver's column.
    Column,
    /// The first value of the receiver's column.
    Scalar,
    /// The first two values of the receiver's column, a count the data decide.
    Count,
}

impl Given {
    const ALL: [(&'static str, Self); 7] = [
        ("omitted", Self::Omitted),
        ("a literal", Self::Literal),
        ("a typed null", Self::NullWithDtype),
        ("an untyped null", Self::NullWithoutDtype),
        ("a column", Self::Column),
        ("one value of a column", Self::Scalar),
        ("a count of a column", Self::Count),
    ];

    /// The shapes of an argument that must be given.
    fn required(name: &'static str) -> Choices<Self> {
        Self::left_out(Choices::of(name, Self::ALL.into_iter().skip(1)))
    }

    /// The shapes of an argument that may be left out.
    fn optional(name: &'static str) -> Choices<Self> {
        Self::left_out(Choices::of(name, Self::ALL))
    }

    /// What the shapes leave out of an argument.
    fn left_out(axis: Choices<Self>) -> Choices<Self> {
        axis.leave_out(
            "a count of another size",
            "a count is what the data decide, which the walk reads none of: a count of two is \
             the one shape of it",
        )
        .leave_out(
            "a mapping or a sequence",
            "the mapping Python writes as a dict and a list literal are not documents, as the \
             explanation says, so only expressions are given",
        )
    }
}

/// An argument of a cell: how it is given, a literal the cell crosses, or a column of another
/// class.
#[derive(Debug, Clone)]
enum Arg {
    Given(Given),
    Literal(Literal),
    Other(Column),
}

/// Where the expression stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpressionContext {
    /// A context of the tables.
    Context(Context),
    /// A window over the groups of a column, which gives a value for each row.
    Window,
    /// A window that joins the values of each group into a list.
    WindowThatJoins,
    /// A pivot's aggregate, which is evaluated on the values of each group.
    PivotAggregate,
}

impl ExpressionContext {
    /// Every context of the tables, a window that does not join and one that does, and a pivot's
    /// aggregate, which stands by itself: a window or a condition inside it is left out.
    fn axis(name: &'static str) -> Choices<Self> {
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
                    "a pivot's aggregate begins with element(), which the grid gives the call that \
                     ends it and no window or condition around it: the contexts that read a key or \
                     a condition are held in the other contexts",
                ),
                _ => axis.with(context.name(), Self::Context(context)),
            };
        }
        axis.with("window", Self::Window)
            .with("window that joins", Self::WindowThatJoins)
            .with("pivot aggregate", Self::PivotAggregate)
    }

    /// A select, and every other context left out for `reason`.
    fn select_only(reason: &'static str) -> Choices<Self> {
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

/// Why the grids that cross a replacement in a select leave the other contexts to the grids of
/// every context.
const SELECT_ONLY_SHAPES: &str = "every shape of the arguments is crossed in a select only; the \
     grids of every context cross the named scenarios in each context";
const SELECT_ONLY_LITERALS: &str = "every literal is crossed in a select only: a context does not \
     read a literal differently, which the grids of every context hold with a literal of the \
     receiver's class";
const SELECT_ONLY_COLUMNS: &str = "a column of every class is crossed in a select only; the \
     grids of every context hold columns of other classes in the named scenarios";
const SELECT_ONLY_AFTER_A_REPLACEMENT: &str = "a replacement that follows a replacement is crossed in a \
     select only; the grids of every context hold a replacement of a column in each context";
const SELECT_ONLY_RETURN: &str = "`return_dtype` is crossed in a select only; the grids of every \
     context hold the scenarios without it";

/// What a cell asks: one replacement of a receiver, in a context.
#[derive(Debug, Clone)]
struct Spec {
    strict: bool,
    receiver: Column,
    form: Form,
    old: Arg,
    new: Arg,
    default: Arg,
    return_dtype: Option<String>,
    expression_context: ExpressionContext,
    /// Whether an aggregation follows the replacement, which makes what a context reads one value.
    aggregate: bool,
    /// A replacement of the receiver's own values that the replacement of the cell follows.
    first: Option<First>,
}

/// A replacement that the cell's replacement follows: it replaces by the receiver's own column,
/// and by a column of another class where `old` is one.
#[derive(Debug, Clone)]
struct First {
    strict: bool,
    old: Arg,
}

/// The class a literal given as an argument of a replacement of `receiver` is of: the receiver's
/// own, or, for a list or an array, that of its inner dtype, which is what the values of a list are
/// looked up and replaced by (the issues 210 and 233). `None` where the tables have no class of the
/// receiver, or for a struct, as the editor writes no literal of one.
fn class_of_literals(receiver: &Column) -> Option<Representative> {
    let class = receiver.class?;
    if class.is_nested() {
        return class.element().map(|element| element.class());
    }
    Some(class)
}

/// The call that begins an expression with the values of the column, where the context gives them,
/// or with the column.
fn source(spec: &Spec, name: &str) -> Value {
    match spec.expression_context {
        ExpressionContext::PivotAggregate => call("polars.element", json!({})),
        _ => column_call(name),
    }
}

fn argument(spec: &Spec, arg: &Arg) -> Result<Option<Value>, String> {
    let receiver = &spec.receiver;
    let name = receiver.name.as_str();
    let class = || {
        class_of_literals(receiver)
            .ok_or_else(|| "the tables have no class of the dtype".to_owned())
    };
    let literal_with_dtype = |literal: Option<Literal>, what: &str| {
        literal
            .map(|literal| literal.expression())
            .ok_or_else(|| format!("the editor types in no {what} of {}", receiver.label))
    };
    Ok(Some(match arg {
        Arg::Given(Given::Omitted) => return Ok(None),
        Arg::Given(Given::Literal) => literal_with_dtype(literals::one_of(class()?), "literal")?,
        Arg::Given(Given::NullWithDtype) => {
            literal_with_dtype(literals::null_of(class()?), "null")?
        }
        Arg::Given(Given::NullWithoutDtype) => expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            Vec::new(),
        ),
        Arg::Given(Given::Column) => expression_from(source(spec, name), Vec::new()),
        Arg::Given(Given::Scalar) => {
            expression_from(source(spec, name), vec![call("Expr.first", json!({}))])
        }
        Arg::Given(Given::Count) => expression_from(
            source(spec, name),
            vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
        ),
        Arg::Literal(literal) => literal.expression(),
        Arg::Other(other) if spec.expression_context == ExpressionContext::PivotAggregate => {
            return Err(format!(
                "a pivot's aggregate reads the values of its group only: no column {}",
                other.label
            ));
        }
        Arg::Other(other) => column(&other.name),
    }))
}

/// The call of the replacement a spec holds: `replace` or `replace_strict`, given its arguments.
fn replacement(spec: &Spec) -> Result<Value, String> {
    let mut arguments = serde_json::Map::new();
    arguments.insert(
        "old".to_owned(),
        argument(spec, &spec.old)?.ok_or("old must be given")?,
    );
    arguments.insert(
        "new".to_owned(),
        argument(spec, &spec.new)?.ok_or("new must be given")?,
    );
    if spec.strict {
        if let Some(default) = argument(spec, &spec.default)? {
            arguments.insert("default".to_owned(), default);
        }
        if let Some(word) = &spec.return_dtype {
            arguments.insert("return_dtype".to_owned(), json!({ "dtype": word }));
        }
    }
    let entry = if spec.strict {
        "Expr.replace_strict"
    } else {
        "Expr.replace"
    };
    Ok(call(entry, Value::Object(arguments)))
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let root = match spec.form {
        Form::Literal => {
            let class = spec
                .receiver
                .class
                .ok_or("the tables have no class of the dtype")?;
            literals::one_of(class)
                .ok_or_else(|| {
                    format!("the editor types in no literal of {}", spec.receiver.label)
                })?
                .call()
        }
        _ => source(spec, &spec.receiver.name),
    };
    let mut methods = spec.form.methods();
    if let Some(first) = &spec.first {
        methods.push(replacement(&Spec {
            strict: first.strict,
            old: first.old.clone(),
            new: Arg::Given(Given::Column),
            default: Arg::Given(if first.strict {
                Given::Column
            } else {
                Given::Omitted
            }),
            return_dtype: None,
            first: None,
            ..spec.clone()
        })?);
    }
    methods.push(replacement(spec)?);
    if spec.aggregate {
        methods.push(call("Expr.max", json!({})));
    }
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on a table of the receiver and any other
/// column the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    let first = spec.first.as_ref().map(|first| &first.old);
    for arg in [&spec.old, &spec.new, &spec.default]
        .into_iter()
        .chain(first)
    {
        if let Arg::Other(other) = arg {
            labels.push(other.label.as_str());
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

/// What a grid asks of a call, besides the receiver: which call, and the three arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Param {
    Old,
    New,
    Default,
}

impl Param {
    fn axis(strict: bool) -> Choices<Self> {
        let mut params = vec![("old", Self::Old), ("new", Self::New)];
        if strict {
            params.push(("default", Self::Default));
        }
        Choices::of("param", params)
    }
}

/// One cell of the grids: what each of them leaves to its default is the cell's own.
#[derive(Default)]
struct Point {
    receiver: Option<Column>,
    form: Option<Form>,
    expression_context: Option<ExpressionContext>,
    old: Option<Given>,
    new: Option<Given>,
    default: Option<Given>,
    scenario: Option<Scenario>,
    param: Option<Param>,
    literal: Literal,
    other: Option<Column>,
    return_dtype: Option<String>,
    aggregate: bool,
    first_strict: bool,
    first_old: Option<Column>,
}

impl Point {
    fn base(&self, strict: bool) -> Result<Spec, String> {
        let receiver = self.receiver.clone().ok_or("no receiver")?;
        Ok(Spec {
            strict,
            receiver,
            form: self.form.ok_or("no form")?,
            old: Arg::Given(Given::Column),
            new: Arg::Given(Given::Column),
            default: Arg::Given(Given::Omitted),
            return_dtype: self.return_dtype.clone(),
            expression_context: self.expression_context.unwrap_or_else(select),
            aggregate: self.aggregate,
            first: None,
        })
    }

    /// The cell of a named scenario that follows a replacement of the receiver's own values, by
    /// the receiver's own column or by a column of another class as `old`.
    fn after_a_replacement(&self, strict: bool) -> Result<Spec, String> {
        let mut spec = self.scenic(strict)?;
        spec.first = Some(First {
            strict: self.first_strict,
            old: self
                .first_old
                .clone()
                .map_or(Arg::Given(Given::Column), Arg::Other),
        });
        Ok(spec)
    }

    /// The cell that crosses the shapes of the three arguments.
    fn shaped(&self, strict: bool) -> Result<Spec, String> {
        let mut spec = self.base(strict)?;
        spec.old = Arg::Given(self.old.ok_or("no old")?);
        spec.new = Arg::Given(self.new.ok_or("no new")?);
        spec.default = Arg::Given(self.default.unwrap_or(Given::Omitted));
        Ok(spec)
    }

    /// The cell that gives one argument a column of another class, and the others the receiver's
    /// own column.
    fn with_columns(&self, strict: bool, other: Column) -> Result<Spec, String> {
        let mut spec = self.base(strict)?;
        if strict {
            spec.default = Arg::Given(Given::Column);
        }
        let tested = Arg::Other(other);
        match self.param.ok_or("no parameter")? {
            Param::Old => spec.old = tested,
            Param::New => spec.new = tested,
            Param::Default => spec.default = tested,
        }
        Ok(spec)
    }

    /// The cell of a named scenario.
    fn scenic(&self, strict: bool) -> Result<Spec, String> {
        let mut spec = self.base(strict)?;
        let scenario = self.scenario.clone().ok_or("no scenario")?;
        spec.old = scenario.old;
        spec.new = scenario.new;
        if strict {
            spec.default = scenario.default;
        }
        Ok(spec)
    }

    /// The cell that gives one argument what the cell crosses, and the others a value of the
    /// receiver that stands for no other: a literal of its class where it has one, and one value of
    /// the column where it has none.
    fn with(&self, strict: bool, tested: Arg) -> Result<Spec, String> {
        let mut spec = self.base(strict)?;
        let class =
            class_of_literals(&spec.receiver).filter(|class| literals::one_of(*class).is_some());
        let standing = Arg::Given(if class.is_some() {
            Given::Literal
        } else {
            Given::Scalar
        });
        spec.old = standing.clone();
        spec.new = standing.clone();
        if strict {
            spec.default = standing;
        }
        match self.param.ok_or("no parameter")? {
            Param::Old => spec.old = tested,
            Param::New => spec.new = tested,
            Param::Default => spec.default = tested,
        }
        Ok(spec)
    }
}

fn select() -> ExpressionContext {
    ExpressionContext::Context(Context::step(Outer::Select))
}

/// A named case: the three arguments of a replacement of a form that the grids of every shape do
/// not name, with what it is about.
#[derive(Debug, Clone)]
struct Scenario {
    old: Arg,
    new: Arg,
    default: Arg,
}

fn scenarios() -> Choices<Scenario> {
    let world = World::get();
    let given = |given| Arg::Given(given);
    let case = |old, new, default| Scenario {
        old: given(old),
        new: given(new),
        default: given(default),
    };
    let other = |label: &str| Arg::Other(world.column(label).clone());
    Choices::of(
        "scenario",
        [
            (
                "a literal for a literal",
                case(Given::Literal, Given::Literal, Given::Literal),
            ),
            (
                "a literal for a typed null",
                case(Given::Literal, Given::NullWithDtype, Given::Literal),
            ),
            (
                "a literal for an untyped null",
                case(Given::Literal, Given::NullWithoutDtype, Given::Literal),
            ),
            (
                "a literal for a literal, no default",
                case(Given::Literal, Given::Literal, Given::Omitted),
            ),
            (
                "columns for columns",
                case(Given::Column, Given::Column, Given::Column),
            ),
            (
                "a column for a column, no default",
                case(Given::Column, Given::Column, Given::Omitted),
            ),
            (
                "a column for a literal",
                case(Given::Column, Given::Literal, Given::Literal),
            ),
            (
                "a literal for a column",
                case(Given::Literal, Given::Column, Given::Literal),
            ),
            (
                "one value for one value",
                case(Given::Scalar, Given::Scalar, Given::Scalar),
            ),
            (
                "a count for a count",
                case(Given::Count, Given::Count, Given::Count),
            ),
            (
                "a literal for a literal, a count for a default",
                case(Given::Literal, Given::Literal, Given::Count),
            ),
            (
                "a literal for a literal, a column for a default",
                case(Given::Literal, Given::Literal, Given::Column),
            ),
            (
                "a literal for a literal, one value for a default",
                case(Given::Literal, Given::Literal, Given::Scalar),
            ),
            (
                "a column for a column of Float64",
                Scenario {
                    old: given(Given::Column),
                    new: other("Float64"),
                    default: given(Given::Omitted),
                },
            ),
            (
                "a column for a column of String",
                Scenario {
                    old: given(Given::Column),
                    new: other("String"),
                    default: given(Given::Omitted),
                },
            ),
            (
                "columns for a column of Float64, a column for a default",
                Scenario {
                    old: given(Given::Column),
                    new: other("Float64"),
                    default: given(Given::Column),
                },
            ),
        ],
    )
    .leave_out(
        "every shape of the three arguments",
        "the grids of every shape cross them in a select; the scenarios are the cases the contexts \
         name",
    )
}

fn shaped_grid(name: &'static str, strict: bool) -> Verdicts<Outcome> {
    let mut grid = Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_SHAPES),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis(), |point, form| point.form = Some(*form))
        .axis(Given::required("old"), |point, given| {
            point.old = Some(*given)
        })
        .axis(Given::required("new"), |point, given| {
            point.new = Some(*given)
        });
    if strict {
        grid = grid.axis(Given::optional("default"), |point, given| {
            point.default = Some(*given);
        });
    }
    let question = question();
    grid.judge(|point| question.judge(point.shaped(strict).and_then(|spec| case_of(&spec))))
}

fn scenic_grid(name: &'static str, strict: bool) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis(), |point, form| point.form = Some(*form))
        .axis(scenarios(), |point, scenario| {
            point.scenario = Some(scenario.clone());
        })
        .axis(
            Choices::of("then", [("nothing", false), ("an aggregate", true)]).leave_out(
                "another aggregate or a longer chain",
                "`max`, which makes what a key reads one value, is the one aggregation after the \
                 replacement: another is no other shape of what a context reads, and the campaigns \
                 look for the rest",
            ),
            |point, aggregate| point.aggregate = *aggregate,
        )
        .judge(|point| question.judge(point.scenic(strict).and_then(|spec| case_of(&spec))))
}

/// The grid of a replacement that follows a replacement of the receiver's own values: the first
/// by the receiver's own column or by a column of another class as `old`, which Polars casts to the
/// receiver's dtype, and the second as each scenario of the arguments says. What the first gives
/// is as many values as Polars says, which the replacement that follows meets.
fn after_a_replacement_grid(name: &'static str, strict: bool) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_AFTER_A_REPLACEMENT),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis(), |point, form| point.form = Some(*form))
        .axis(
            Choices::of(
                "first",
                [("a replacement", false), ("a strict replacement", true)],
            )
            .leave_out(
                "a third replacement or another call between the two",
                "no other shape of what the second meets: the first gives as many values as the \
                 data decide, and the second reads it as the receiver's count",
            ),
            |point, strict| point.first_strict = *strict,
        )
        .axis(
            World::get()
                .columns("first old")
                .map(Some)
                .and(Choices::of("first old", [("the receiver's column", None)]))
                .one_of_each(Scale::of_run(), DTYPE_GROUP_OF_COLUMN, |label, column| {
                    column
                        .as_ref()
                        .map_or_else(|| label.to_owned(), Column::dtype_group)
                }),
            |point, old| point.first_old.clone_from(old),
        )
        .axis(scenarios(), |point, scenario| {
            point.scenario = Some(scenario.clone());
        })
        .judge(|point| {
            question.judge(
                point
                    .after_a_replacement(strict)
                    .and_then(|spec| case_of(&spec)),
            )
        })
}

/// The grid of the literals one argument is given, each value at the edges of every class and each
/// dtype a document writes.
fn literal_grid(name: &'static str, strict: bool) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_LITERALS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis(), |point, form| point.form = Some(*form))
        .axis(
            Param::axis(strict).leave_out(
                "a literal in two arguments at once",
                "the argument given a literal is read apart from the others, which hold a value of \
                 the receiver's class; the scenarios of the contexts give a literal to two",
            ),
            |point, param| point.param = Some(*param),
        )
        .axis(literals::values_of_run(8), |point, value| {
            point.literal.value = Some(value.clone());
        })
        .axis(literals::dtype_words_of_run(), |point, word| {
            point.literal.word.clone_from(word);
        })
        .judge(|point| {
            question.judge(
                point
                    .with(strict, Arg::Literal(point.literal.clone()))
                    .and_then(|spec| case_of(&spec)),
            )
        })
}

/// The grid of a column of every class given as one argument.
fn column_grid(
    name: &'static str,
    strict: bool,
    contexts: Choices<ExpressionContext>,
) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(contexts, |point, expression_context| {
            point.expression_context = Some(*expression_context)
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis(), |point, form| point.form = Some(*form))
        .axis(Param::axis(strict), |point, param| {
            point.param = Some(*param)
        })
        .axis(
            World::get().columns_of_run("other").leave_out(
                "two columns of other classes together",
                "a column of another class is given as one argument at a time, with the receiver's \
                 own column beside it, and no scenario gives two",
            ),
            |point, other| point.other = Some(other.clone()),
        )
        .judge(|point| {
            let other = point
                .other
                .clone()
                .ok_or_else(|| "no other column".to_owned());
            question.judge(
                other
                    .and_then(|other| point.with_columns(strict, other))
                    .and_then(|spec| case_of(&spec)),
            )
        })
}

fn return_dtype_grid(name: &'static str) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_RETURN),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis(), |point, form| point.form = Some(*form))
        .axis(scenarios(), |point, scenario| {
            point.scenario = Some(scenario.clone());
        })
        .axis(literals::dtype_words_of_run(), |point, word| {
            point.return_dtype.clone_from(word);
        })
        .judge(|point| question.judge(point.scenic(true).and_then(|spec| case_of(&spec))))
}

/// The cells no grid can build.
fn known_unbuildable() -> Vec<Known<Kind>> {
    let mut known = unbuildable_classes(
        "the editor writes no literal or null of a list, an array or a struct, so none stands \
         as the receiver or as an argument of that class, nor one of a class whose dtype a \
         document cannot write; a list or an array is given those of its inner dtype",
    );
    known.push(
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("context", "pivot aggregate"),
            "a pivot's aggregate reads the values of its group only",
        )
        .saying("a pivot's aggregate reads the values of its group only")
        .shared(),
    );
    known
}

/// The dtypes the tables have no class of, which no call is told of.
const NO_CLASS: [&str; 3] = ["Binary", "Categorical", "Enum"];

/// The scenarios whose `new` is a column of another dtype than what is replaced, which meets the
/// default or the receiver in the supertype of the two.
const OF_ANOTHER_DTYPE: [&str; 3] = [
    "a column for a column of Float64",
    "a column for a column of String",
    "columns for a column of Float64, a column for a default",
];

fn shared(known: Known<Kind>) -> Known<Kind> {
    known.shared()
}

/// What the walk is by design, what it leaves to the issues that name it, and what the data decide.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(known_stricter());
    known.extend(
        [
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .contains_one_of(
                        "receiver",
                        [
                            "Datetime(us, UTC)",
                            "Decimal(",
                            "Duration(",
                            "Float16",
                            "Null",
                            "Time",
                            "UInt8",
                            "Binary",
                        ],
                    ),
                "the tables measure a replacement of a list or an array only for the inner dtypes \
                 they measure, such as Int64, String, Boolean, Date and Datetime(us), and by \
                 values of such classes, and the rule element-dtype-is-measured refuses another \
                 inner dtype or class, as UInt8, Float16, Decimal, Duration, Time, Null or a \
                 Datetime with a time zone, which Polars is not asked of since it panics on some: \
                 stricter by design",
            )
            .saying("element-dtype-is-measured")
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .contains_one_of(
                        "other",
                        [
                            "Datetime(us, UTC)",
                            "Decimal(",
                            "Duration(",
                            "Float16",
                            "Null",
                            "Time",
                            "UInt8",
                            "Binary",
                        ],
                    ),
                "the tables measure a replacement of a list or an array only for the inner dtypes \
                 they measure, such as Int64, String, Boolean, Date and Datetime(us), and by \
                 values of such classes, and the rule element-dtype-is-measured refuses another \
                 inner dtype or class, as UInt8, Float16, Decimal, Duration, Time, Null or a \
                 Datetime with a time zone, which Polars is not asked of since it panics on some: \
                 stricter by design",
            )
            .saying("element-dtype-is-measured")
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .contains_one_of(
                        "first old",
                        [
                            "Datetime(us, UTC)",
                            "Decimal(",
                            "Duration(",
                            "Float16",
                            "Null",
                            "Time",
                            "UInt8",
                            "Binary",
                        ],
                    ),
                "the tables measure a replacement of a list or an array only for the inner dtypes \
                 they measure, such as Int64, String, Boolean, Date and Datetime(us), and by \
                 values of such classes, and the rule element-dtype-is-measured refuses another \
                 inner dtype or class, as UInt8, Float16, Decimal, Duration, Time, Null or a \
                 Datetime with a time zone, which Polars is not asked of since it panics on some: \
                 stricter by design",
            )
            .saying("element-dtype-is-measured")
            .shared(),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("receiver", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one or whether it takes it, and does not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("other", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one given as a value, or whether it takes it, and does not \
                 offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("first old", NO_CLASS),
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one that a replacement before it is given to replace, or \
                 whether it takes it, and does not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("receiver", "Null"),
                "the tables measured a null given as the values to replace as a column of nulls, \
                 whose rows are duplicates of one another, where Polars looks up the one null it \
                 is (#228)",
            )
            .saying("`old` input for `replace` must not contain duplicates")
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("value", "null"),
                "the tables measured a null given as the values to replace as a column of nulls, \
                 whose rows are duplicates of one another, where Polars looks up the one null it \
                 is (#228)",
            )
            .saying("`old` input for `replace` must not contain duplicates")
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("dtype", "Null"),
                "the tables measured a null given as the values to replace as a column of nulls, \
                 whose rows are duplicates of one another, where Polars looks up the one null it is \
                 (#228)",
            )
            .saying("`old` input for `replace` must not contain duplicates")
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of(
                "old",
                ["a literal", "a typed null", "an untyped null", "one value of a column"],
            ),
                "the tables measured a null given as the values to replace as a column of nulls, \
                 whose rows are duplicates of one another, where Polars looks up the one null it \
                 is (#228)",
            )
            .saying("`old` input for `replace` must not contain duplicates")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of("receiver", ["Boolean", "Array(Boolean, 2)"]),
                "a column given as the values to replace holds a value twice where the world's \
                 rows do, as the rows of the Boolean, Int8, UInt8, Float16, Decimal(10, 2) and \
                 Null columns and of the arrays of Boolean and Int64 do, which the rows decide and \
                 the walk does not read",
            )
            .saying("`old` input for `replace` must not contain duplicates")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of(
                    "other",
                    [
                        "Array(Boolean, 2)",
                        "Array(Int64, 2)",
                        "Boolean",
                        "Decimal(10, 2)",
                        "Float16",
                        "Int8",
                        "Null",
                        "UInt8",
                    ],
                ),
                "a column given as the values to replace holds a value twice where the world's \
                 rows do, as the rows of the Boolean, Int8, UInt8, Float16, Decimal(10, 2) and \
                 Null columns and of the arrays of Boolean and Int64 do, which the rows decide and \
                 the walk does not read",
            )
            .saying("`old` input for `replace` must not contain duplicates")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of(
                "first old",
                [
                    "Array(Boolean, 2)",
                    "Array(Int64, 2)",
                    "Boolean",
                    "Decimal(10, 2)",
                    "Float16",
                    "Int8",
                    "UInt8",
                    "the receiver's column",
                ],
            ),
                "a column given as the values to replace holds a value twice where the world's \
                 rows do, as the rows of the Boolean, Int8, UInt8, Float16, Decimal(10, 2) and \
                 Null columns and of the arrays of Boolean and Int64 do, which the rows decide and \
                 the walk does not read",
            )
            .saying("`old` input for `replace` must not contain duplicates")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().is("default", "omitted"),
                "a strict replacement finds no value to replace by where a value of what it \
                 follows is not among the values it lists and it is given no default, which the \
                 rows decide and the walk does not read",
            )
            .saying("incomplete mapping specified for `replace_strict`")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().is("scenario", "a literal for a literal, no default"),
                "a strict replacement finds no value to replace by where a value of what it \
                 follows is not among the values it lists and it is given no default, which the \
                 rows decide and the walk does not read",
            )
            .saying("incomplete mapping specified for `replace_strict`")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of("old", ["a column", "a count of a column"]),
                "a column or a count given as the values to replace is empty on a table of zero \
                 rows, which Polars refuses, and the rows decide it, which the walk does not read",
            )
            .saying("must specify which values to replace")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of(
                "scenario",
                [
                    "a column for a column of Float64",
                    "a column for a column of String",
                    "a column for a column, no default",
                ],
            ),
                "a column or a count given as the values to replace is empty on a table of zero \
                 rows, which Polars refuses, and the rows decide it, which the walk does not read",
            )
            .saying("must specify which values to replace")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().is("form", "one value").one_of(
                "context",
                [
                    "aggregate",
                    "aggregate > condition.predicate",
                    "aggregate > condition.value",
                    "having",
                    "pivot aggregate",
                ],
            ),
                "a replacement of the one value an aggregation gives, in the groups of a table of \
                 zero rows, is a pattern per row that Polars does not implement there, which the \
                 rows decide and the walk does not read",
            )
            .saying("the table with no rows: not yet implemented")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("receiver", ["Datetime(", "Duration("]),
                "the tables hold one class of Datetime and of Duration for every time unit, so a \
                 strict replacement given a value of the time unit microseconds, which a literal \
                 is, is refused by Polars for a column of another time unit and the walk cannot \
                 tell the time unit (#280)",
            )
            .saying_one_of(&[
                "cannot use values of type `datetime",
                "cannot use values of type `duration",
            ])
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of(
                "receiver",
                ["Decimal(", "Duration(", "Float16", "Int8", "UInt8", "Int64"],
            ),
                "the tables measured a replacement by strings that are not numeric, which Polars \
                 refuses for a numeric column, where the world's strings are integers written out, \
                 which Polars casts: the rows decide whether a string casts, and the walk reads \
                 none",
            )
            .saying("conversion from `str` to")
            .shared(),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of("dtype", ["Duration(us)", "Float16", "Int8", "UInt8"]),
                "the tables measured a replacement by strings that are not numeric, which Polars \
                 refuses for a numeric column, where the world's strings are integers written out, \
                 which Polars casts: the rows decide whether a string casts, and the walk reads \
                 none",
            )
            .saying("conversion from `str` to")
            .shared(),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().starts("receiver", "List(Datetime"),
                "the tables hold one class of Datetime for every time unit, so a column of \
                 Datetime of another time unit than the inner dtype of a list, given as the new \
                 values of a replacement of the list, is refused by Polars as no cast to the list, \
                 and the walk cannot tell the time unit (#280)",
            )
            .saying("to List(Datetime("),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of("context", ["window", "window that joins"]),
                "a replacement of a literal by values for each row of a group is not implemented by \
                 Polars where a window evaluates it, as it is not in `agg` and in `having`, where \
                 the rule literal-beside-values-in-a-group refuses it; the rule does not read a \
                 window, which knows the literal was replaced only after the replacement is walked \
                 (#365)",
            )
            .saying("with a replacement pattern per row"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("context", "window that joins")
                    .is("form", "a literal")
                    .is("scenario", SCALAR_FOR_A_DEFAULT),
                "a literal given a default of a scalar of the group, where a window that joins \
                 evaluates it, is not as long as the rows of the group, which Polars refuses for \
                 the length of the default, and the walk reads the default as a scalar that a \
                 literal meets (#365)",
            )
            .saying("`default` input for `replace_strict` must have the same length"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("context", AN_AGGREGATE_FOLLOWS)
                    .is("form", "a literal")
                    .is("scenario", SCALAR_FOR_A_DEFAULT)
                    .is("then", "an aggregate"),
                "a literal given a default of a scalar of the group, which an aggregation \
                 follows, is not as long as the rows of the group, which Polars refuses for the \
                 length of the default, where the rule literal-beside-values-in-a-group refuses \
                 the same replacement with no method after it and the walk does not read the \
                 literal through the aggregation that follows (#365)",
            )
            .saying("`default` input for `replace_strict` must have the same length"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().is("form", "the first row"),
                "the first row is a count of one at most and a count of two is at most two: they \
                 are the same where a table has one row or zero rows, which the walk allows and \
                 the rows of three do not give: the data decide",
            )
            .saying("`default` input for `replace_strict` must have the same length"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for \
                 the other rows by the rule filter-predicate-is-boolean, whatever the call is: \
                 Polars accepts the condition as a Boolean, and the replacement is not why it is \
                 refused",
            )
            .saying("rule filter-predicate-is-boolean"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "having"),
                "a literal, or one value, replaced by a null is a null whatever its dtype is, \
                 which Polars accepts as the predicate of a `having`, where the walk reads the \
                 dtype of what is replaced and refuses a string, a date or a time (#228)",
            )
            .saying("rule having-casts-to-boolean"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().starts("receiver", "Struct("),
                "Polars resolves the strict replacement of a struct as the dtype it is asked for \
                 at schema resolution and executes it as a struct, so that its schema and its rows \
                 disagree, which the walk reports as the refusal at execution, as it does where \
                 Polars resolves a schema of another dtype than the rows give: stricter by design \
                 (a Polars bug candidate, #292)",
            )
            .saying("and the rows give Struct")
            .shared(),
        ]
        .map(shared),
    );
    known
}

/// The contexts that read a key, which Polars does not evaluate where the key is a scalar.
const KEYS: [&str; 7] = [
    "sort",
    "sort > over.order_by",
    "select > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
    "aggregate > over.order_by",
    "window",
];

/// The scenario whose default is a scalar of the group beside a literal.
const SCALAR_FOR_A_DEFAULT: &str = "a literal for a literal, one value for a default";

/// The contexts where a group is evaluated, besides a window that joins: a window, `agg` with what
/// it holds, `having` and a pivot's aggregate.
const AN_AGGREGATE_FOLLOWS: [&str; 6] = [
    "window",
    "aggregate",
    "aggregate > condition.value",
    "aggregate > condition.predicate",
    "having",
    "pivot aggregate",
];

/// The scenarios whose default is the table's rows, a column of the receiver.
const A_DEFAULT_OF_THE_ROWS: [&str; 3] = [
    "columns for columns",
    "a literal for a literal, a column for a default",
    "columns for a column of Float64, a column for a default",
];

/// The scenarios that give a count of values the data decide.
const A_COUNT_OF_VALUES: [&str; 2] = [
    "a count for a count",
    "a literal for a literal, a count for a default",
];

/// What the walk is stricter on by design, or on account of the engine Polars executes a query
/// with.
fn known_stricter() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", KEYS.into_iter().chain(["join_left"]))
                .is("then", "an aggregate"),
            "a key that an aggregation makes one value is taken whole by Polars, in a sort, an \
             order key of a window and a join's key, and is not evaluated, whatever the \
             replacement before it is given: the walk refuses a replacement of such a key by what \
             it refuses at execution (the limit of a key that is wholly a scalar)",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", KEYS)
                .one_of("form", ["one value", "a literal"]),
            "a key that is wholly a scalar, a literal or the one value of a column, is taken \
             whole by Polars whatever methods it holds, as a sort key, an order key of a window or \
             of an aggregation, and is not evaluated: the walk refuses a replacement of such a key \
             by what it refuses at execution (the limit of a key that is wholly a scalar)",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("form", ["one value", "a literal"])
                .one_of(
                    "first old",
                    World::get()
                        .columns("first old")
                        .labels()
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                ),
            "a replacement of a scalar, given the values to replace of a column of another dtype, \
             is given a row by Polars for each of them that equals the value once it is cast to \
             the dtype of what it replaces, as the check for duplicates in `old` is made before \
             the cast, so what follows it meets as many values as the data leave: the streaming \
             engine executes the default of the rows beside them where the in-memory engine \
             refuses it for the lengths once the data leave another number than the rows, and the \
             walk reads the replacement as a scalar and refuses what it is not met by: stricter \
             by design (#132)",
        )
        .saying("rule replacement-values-match-in-number"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("form", "the first row"),
            "the first row is a scalar on every table that has a row, which Polars meets with \
             each of the rows of the others or accepts as a scalar, and the walk reads it as a \
             count the data decide, which is neither a scalar nor the table's rows: stricter by \
             design",
        )
        .saying_one_of(&[
            "rule values-meet-in-count",
            "neither 1 nor the height of the table, cannot end in",
        ]),
    ];
    known.extend(known_default_beside_a_scalar());
    known.extend(known_counts());
    known.extend(vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives a value for each row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "Array(String, 2)"),
            "Polars resolves the strict replacement of an array of strings as String at schema \
             resolution and executes it as an array of strings, so that its schema and its rows \
             disagree, which the walk reports as the refusal at execution, as it does where Polars \
             resolves a schema of another dtype than the rows give: stricter by design (a Polars \
             bug candidate, #292)",
        )
        .saying("the schema says String and the rows give Array(String")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("receiver", ["List(", "Array("]),
            "the tables measured a replacement of a list or an array with a scalar `new`, a null \
             or a column of another dtype, so they refuse at schema resolution what Polars \
             accepts: its values are lists of what a column of the dtype gives (#233, #210)",
        )
        .saying_one_of(&[
            "failed to determine supertype of list",
            "failed to determine supertype of array",
            "must be a scalar value",
            "to list type is not supported",
        ])
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "empty lists"),
            "the tables measured a replacement of a list with a value of its inner dtype, which \
             they refuse for the length of what replaces it, where Polars accepts a value that \
             matches none of the lists and gives them back (#210, #233)",
        )
        .saying("must have the same length as `old` or have length"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("receiver", "List("),
            "the tables measured a replacement of a list with a value of its inner dtype, which \
             they refuse for the length of what replaces it, where Polars accepts a value that \
             matches none of the lists and gives them back (#210, #233)",
        )
        .saying("must have the same length as `old` or have length"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("receiver", "Array("),
            "the tables measured a replacement of an array with a null literal of its inner dtype, \
             which they refuse for the cast of the null to the array, where Polars takes the null \
             as one that replaces the whole array (#210, #233)",
        )
        .saying_one_of(&["to FixedSizeList(", "to Array("]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .starts("receiver", "Array(")
                .is("scenario", "a column for a literal"),
            "a strict replacement of an array by a literal of its inner dtype gives the dtype of \
             that literal, as Polars takes the literal as what replaces the whole array, and the \
             walk does not tell the dtype it gives (#210, #233)",
        )
        .saying("is not known"),
    ]);
    known.into_iter().map(shared).collect()
}

/// A default of the table's rows beside a receiver of a scalar, which Polars' streaming engine
/// executes and its in-memory engine refuses, where the axes give a default of the receiver's
/// column: the shapes, the scenarios, the first replacement of the chained grids and the column of
/// another class given as the default or beside it.
fn known_default_beside_a_scalar() -> Vec<Known<Kind>> {
    let beside_one_value = || Pattern::new().one_of("form", ["one value", "a literal"]);
    [
        beside_one_value().is("default", "a column"),
        beside_one_value().one_of("scenario", A_DEFAULT_OF_THE_ROWS),
        beside_one_value().is("first", "a strict replacement"),
        beside_one_value().one_of("param", ["old", "new", "default"]),
    ]
    .into_iter()
    .map(|pattern| {
        Known::new(
            Kind::WalkRefusesOnly,
            pattern,
            "Polars' streaming engine executes a default of the table's rows beside a receiver of \
             one value, which its in-memory engine refuses, as it executes a count of values the \
             data decide there; the walk refuses it for both: stricter by design (#132)",
        )
        .saying("rule replacement-values-match-in-number")
    })
    .collect()
}

/// A count of values the data decide beside a scalar, which the walk does not read as the one
/// value or the rows that Polars accepts it as: a count given as the default in the shapes, and the
/// scenarios that give one.
fn known_counts() -> Vec<Known<Kind>> {
    [
        Pattern::new().is("default", "a count of a column"),
        Pattern::new().one_of("scenario", A_COUNT_OF_VALUES),
    ]
    .into_iter()
    .map(|pattern| {
        Known::new(
            Kind::WalkRefusesOnly,
            pattern,
            "a count of values that the data or the arguments decide is neither a scalar nor the \
             table's rows to the tables, which refuse it beside a scalar or beside the rows, \
             where Polars accepts it where the data give it one value or the rows: stricter by \
             design",
        )
        .saying("rule values-meet-in-count")
    })
    .collect()
}

/// What a null literal without an explicit dtype, a numeric literal without an explicit dtype, and
/// arguments of different dtypes leave the walk unable to tell of a strict replacement.
fn known_unknown_dtypes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("new", "an untyped null"),
            "a null literal without an explicit dtype takes that of what it meets, which the walk \
             does not tell of the new values of a strict replacement beside its default (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("default", "an untyped null"),
            "a null literal without an explicit dtype takes that of what it meets, which the walk \
             does not tell of the default of a strict replacement beside its new values (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("scenario", "a literal for an untyped null"),
            "a null literal without an explicit dtype takes that of what it meets, which the walk \
             does not tell of the new values of a strict replacement beside its default (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("scenario", OF_ANOTHER_DTYPE),
            "new values of another dtype than what a strict replacement follows, or than its default, \
             meet it in their supertype, and the walk judges two arguments that meet apart: it does \
             not tell whether Polars finds the supertype or what the call gives, by design",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("value", "null")
                .is("dtype", "none")
                .one_of("param", ["new", "default"]),
            "a null literal without an explicit dtype takes that of what it meets, which the walk \
             does not tell of the new values or the default of a strict replacement beside the \
             other (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("dtype", "none").one_of("param", ["new", "default"]),
            "a numeric literal without an explicit dtype takes the dtype of the number beside it \
             and has no dtype beside other dtypes, so the walk does not tell the dtype a strict \
             replacement gives where the new values or the default are one (#227)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("dtype", "none").is("param", "old"),
            "a numeric literal without an explicit dtype takes the dtype of the number beside it \
             and has no dtype beside a string, a Boolean, a Date, a Datetime or a Duration, which \
             the walk does not judge (#227)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("param", ["new", "default"]),
            "new values and a default of other dtypes meet in their supertype, and the walk judges \
             two arguments that meet apart: it does not tell whether Polars finds the supertype or \
             what the call gives, by design",
        )
        .saying("is not known"),
    ]
    .into_iter()
    .map(shared)
    .collect()
}

/// The line of a null literal of another dtype than what a replacement replaces, which another
/// line of the same kind may also match: it comes first in the list of the grid of the literals, as
/// of lines as specific as one another the first names the cell.
fn known_null_literal_of_another_dtype() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("value", "null"),
        "the tables measured a null literal of another dtype than what it replaces as a column \
         of values of that dtype, and refuse its cast to the receiver's dtype, a string to a \
         Datetime, a Datetime to a Time, a number to an array, where Polars accepts the null \
         whatever its dtype is, as it accepts it without an explicit dtype (#228)",
    )
    .saying_one_of(&["casting from ", "must specify one field in the struct"])
}

/// What a literal given to a replacement does that the walk does not read: it is read when the step
/// is built or at execution, and the walk reads no literal value.
fn known_literal_values() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "receiver",
                [
                    "Date",
                    "Datetime(us)",
                    "Datetime(us, UTC)",
                    "Decimal(10, 2)",
                    "Duration(us)",
                    "Int8",
                    "Time",
                    "UInt8",
                ],
            ),
            "a literal given as the values to replace or their new values does not fit the dtype \
             of what it replaces, an integer out of the range of a narrower integer dtype, a float \
             with a fractional part, a Date, a Datetime or a Duration that is not an integer of \
             it: Polars casts it to that dtype strictly at execution, and the walk reads no \
             literal value (#225)",
        )
        .saying_one_of(&["conversion from `", "casting from ", "cannot cast "])
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("dtype", ["Float32", "Float64"]),
            "a float literal beside a decimal has more digits than the precision of the decimal \
             holds, which Polars finds as it casts it at execution, and the walk reads no literal \
             value (#225)",
        )
        .saying("decimal precision"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().is("dtype", "Date"),
            "Polars panics where a date literal is out of the range of dates it holds, when it \
             makes the value to meet the column (a Polars bug candidate, #292)",
        )
        .saying("Polars panicked: out-of-range date"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("dtype", ["Datetime(us)", "Datetime(us, UTC)"]),
            "Polars panics when a replacement casts a Datetime at the edge of the physical i64 \
             range to a string, which is outside the range it can format (a Polars bug candidate, \
             #292)",
        )
        .saying("Polars panicked: invalid or out-of-range datetime"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "Null"),
            "the table of the schema refuses a cast of a value to the dtype Null, which a column \
             of nulls is, where Polars folds it (#228)",
        )
        .saying("to `null` failed"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("dtype", "none"),
            "a numeric literal without an explicit dtype takes the dtype of the number beside it \
             and has no dtype beside other dtypes, so the walk does not tell the dtype of what a \
             replacement of it gives or whether Polars accepts it (#227)",
        )
        .saying("is not known"),
    ]
    .into_iter()
    .chain(where_a_literal_does_not_cast(
        Kind::BuildRefusesOnly,
        "the value does not cast to the dtype it is given: an integer out of its range, a \
             string that does not parse as a number of it, a string given Boolean, a float that \
             overflows it. The step engine refuses the step when it builds the literal, as \
             Python's lit does, and the walk allows it, though it could foretell it by casting the \
             value as the catalogue does (#225)",
        &["conversion from `", "casting from ", "cannot cast "],
    ))
    .collect::<Vec<_>>()
    .into_iter()
    .map(shared)
    .collect()
}

#[test]
fn a_replacement_of_every_shape_is_what_polars_says_in_a_select() {
    shaped_grid("replace-shapes", false).assert_agree(&known(), 8_916);
}

#[test]
fn a_strict_replacement_of_every_shape_is_what_polars_says_in_a_select() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    shaped_grid("replace-strict-shapes", true).assert_agree(&known, 61_644);
}

#[test]
fn a_replacement_is_what_polars_says_in_every_context() {
    scenic_grid("replace-contexts", false).assert_agree(&known(), 299_394);
}

#[test]
fn a_strict_replacement_is_what_polars_says_in_every_context() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    scenic_grid("replace-strict-contexts", true).assert_agree(&known, 299_394);
}

#[test]
fn a_replacement_that_follows_a_replacement_is_what_polars_says() {
    after_a_replacement_grid("replace-chained", false).assert_agree(&known(), 625_680);
}

#[test]
fn a_strict_replacement_that_follows_a_replacement_is_what_polars_says() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    after_a_replacement_grid("replace-strict-chained", true).assert_agree(&known, 625_680);
}

#[test]
fn each_literal_a_replacement_is_given_is_what_polars_says() {
    let mut known = known();
    known.insert(0, known_null_literal_of_another_dtype());
    known.extend(known_literal_values());
    literal_grid("replace-literals", false).assert_agree(&known, 1_492_678);
}

#[test]
fn each_literal_a_strict_replacement_is_given_is_what_polars_says() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    known.extend(known_literal_values());
    known.push(known_null_literal_of_another_dtype());
    literal_grid("replace-strict-literals", true).assert_agree(&known, 2_204_783);
}

#[test]
fn a_column_of_every_class_given_to_a_replacement_is_what_polars_says() {
    column_grid(
        "replace-columns",
        false,
        ExpressionContext::select_only(SELECT_ONLY_COLUMNS),
    )
    .assert_agree(&known(), 40_716);
}

#[test]
fn a_column_of_every_class_given_to_a_strict_replacement_is_what_polars_says() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    column_grid(
        "replace-strict-columns",
        true,
        ExpressionContext::select_only(SELECT_ONLY_COLUMNS),
    )
    .assert_agree(&known, 61_074);
}

#[test]
fn a_strict_replacement_cast_to_each_dtype_is_what_polars_says() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    return_dtype_grid("replace-strict-return-dtypes").assert_agree(&known, 87_120);
}
