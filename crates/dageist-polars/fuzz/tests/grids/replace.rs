//! `replace` and `replace_strict` held to Polars over grids, both ways.
//!
//! A replacement looks a value of its receiver up in `old` and gives what `new` says in its place;
//! the strict one gives `default` where it finds none, and `return_dtype` is the dtype it converts
//! what it gives to. What the grids cross:
//!
//! - the receiver: a column of every class and dtype of the world, lists and arrays included, and
//!   how it is given: the column, one value of it, its first row, which runs on a table of no rows
//!   and has no null among its values, and a literal of the class;
//! - the shape of `old`, `new` and `default`: a literal of the receiver's class, a null typed as
//!   it, a null typed as nothing, the receiver's column, one value of it and a count of it, and for
//!   `default` that it is left out;
//! - for a list or an array, a literal and a null of the class of its elements, which Polars
//!   takes as what the whole list is looked up by (the issues 210 and 233), at a place and a
//!   pivot's aggregate too; a struct is given none, which the editor types in no literal of;
//! - the value and the dtype of a literal given as one of them, every value at the edges of every
//!   class and every dtype a document writes, and a column of every other class given as one;
//! - `return_dtype`, every dtype a document writes;
//! - every place an expression stands: those of the tables, a window that does not join and one
//!   that does, and a pivot's aggregate.
//!
//! Polars is asked as a step, in the rows of a table of three and, where it takes them, of a table
//! of none, as the tables count a combination. A cell is agreed on where the walk and Polars both
//! allow it with the dtype Polars gives at each place of it, or both refuse it, and the dtype of
//! the schema is compared even where the rows then fail.
//!
//! What the axes leave out, and why:
//!
//! - the shapes cross a column of the receiver, one value of it and a count of two values of it,
//!   not a count of another size, since a count is what the data decide and the walk reads none;
//! - a column of another class is given as one argument at a time, with the receiver's own column
//!   beside it, and no two other columns together;
//! - the places cross a replacement that ends the expression and one that an aggregate follows,
//!   `max`, which makes what a key reads one value; another aggregate or a longer chain after the
//!   replacement is no other shape of what a place reads, and the campaigns look for it;
//! - the chained grids cross a replacement of the receiver's own values that the replacement of the
//!   cell follows, in a select only: the first is given the receiver's column as `new` and, if it is
//!   strict, as `default`, and its `old` is the receiver's column or a column of every other
//!   class; what its `old` is cast to is the receiver's dtype, where Polars checks `old` for
//!   duplicates before the cast, so how many values the first gives is what the data decide, and
//!   the walk reads it as the receiver's count; a third replacement or another call between the
//!   two is no other shape of what the second meets;
//! - the literal grids cross every literal in one argument and a value of the receiver's class
//!   in the others, in a select only: the places do not read a literal differently, which the
//!   grid of every place holds with a literal of the receiver's class;
//! - the mapping Python writes as a dict and a sequence typed in are not documents, as the
//!   explanation says, so only expressions are given;
//! - `return_dtype` crosses the cases of the scenarios, not every shape, since it converts what
//!   `new` gives whatever its shape is.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::doc::{call, chain, column, column_call, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Literal};
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::{Column, KIND_OF_COLUMN, World};
use polars::prelude::df;
use serde_json::{Value, json};

/// How the receiver of a replacement is given.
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
    fn axis() -> Choices<Self> {
        Choices::of(
            "form",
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
            Self::FirstRow => vec![call("Expr.head", json!({ "n": whole(1) }))],
        }
    }
}

fn whole(number: i64) -> Value {
    dageist_polars_fuzz::doc::whole(number)
}

/// How an argument of the replacement is given, as far as the receiver's class and column say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    /// Left out, which only `default` may be.
    Omitted,
    /// A literal of the receiver's class.
    Literal,
    /// A null typed as the receiver's class.
    TypedNull,
    /// A null typed as nothing.
    UntypedNull,
    /// The receiver's column.
    Column,
    /// The first value of the receiver's column.
    OneValue,
    /// The first two values of the receiver's column, a count the data decide.
    Count,
}

impl Given {
    const ALL: [(&'static str, Self); 7] = [
        ("omitted", Self::Omitted),
        ("a literal", Self::Literal),
        ("a typed null", Self::TypedNull),
        ("an untyped null", Self::UntypedNull),
        ("a column", Self::Column),
        ("one value of a column", Self::OneValue),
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
            "the mapping Python writes as a dict and a sequence typed in are not documents, as \
             the explanation says, so only expressions are given",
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

impl Stand {
    /// Every place of the tables, a window that does not join and one that does, and a pivot's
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
                    "a pivot's aggregate starts from element(), which the grid gives the call \
                     that ends it and no window or condition around it: the places that read a \
                     key or a condition are held at the other places",
                ),
                _ => axis.with(context.name(), Self::Context(context)),
            };
        }
        axis.with("window", Self::Window)
            .with("window that joins", Self::WindowThatJoins)
            .with("pivot aggregate", Self::PivotAggregate)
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

/// Why the grids that cross a replacement in a select leave the other places to the grids of every
/// place.
const SELECT_ONLY_SHAPES: &str = "every shape of the arguments is crossed in a select only; the \
     grids of every place cross the named scenarios at each place";
const SELECT_ONLY_LITERALS: &str = "every literal is crossed in a select only: a place does not \
     read a literal differently, which the grids of every place hold with a literal of the \
     receiver's class";
const SELECT_ONLY_COLUMNS: &str = "a column of every class is crossed in a select only; the \
     grids of every place hold columns of other classes in the named scenarios";
const SELECT_ONLY_CHAINED: &str = "a replacement that follows a replacement is crossed in a \
     select only; the grids of every place hold a replacement of a column at each place";
const SELECT_ONLY_RETURN: &str = "`return_dtype` is crossed in a select only; the grids of every \
     place hold the scenarios without it";

/// What a cell asks: one replacement of a receiver, at a place.
#[derive(Debug, Clone)]
struct Spec {
    strict: bool,
    receiver: Column,
    form: Form,
    old: Arg,
    new: Arg,
    default: Arg,
    return_dtype: Option<String>,
    stand: Stand,
    /// Whether an aggregate follows the replacement, which makes what a place reads one value.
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

/// The class a literal given as an argument of a replacement of `receiver` is of: the receiver's own,
/// or, for a list or an array, that of its elements, which is what the values of a list are
/// looked up and replaced by (the issues 210 and 233). None where the tables have no class of the
/// receiver, or for a struct, which the editor types in no literal of.
fn class_of_literals(receiver: &Column) -> Option<Representative> {
    let class = receiver.class?;
    if class.is_nested() {
        return class.element().map(|element| element.class());
    }
    Some(class)
}

/// The call that starts an expression at the values of the column, where the place gives them, or
/// at the column.
fn source(spec: &Spec, name: &str) -> Value {
    match spec.stand {
        Stand::PivotAggregate => call("polars.element", json!({})),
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
    let typed = |literal: Option<Literal>, what: &str| {
        literal
            .map(|literal| literal.expression())
            .ok_or_else(|| format!("the editor types in no {what} of {}", receiver.label))
    };
    Ok(Some(match arg {
        Arg::Given(Given::Omitted) => return Ok(None),
        Arg::Given(Given::Literal) => typed(literals::one_of(class()?), "literal")?,
        Arg::Given(Given::TypedNull) => typed(literals::null_of(class()?), "null")?,
        Arg::Given(Given::UntypedNull) => chain(
            call("polars.lit", json!({ "value": { "flag": null } })),
            Vec::new(),
        ),
        Arg::Given(Given::Column) => chain(source(spec, name), Vec::new()),
        Arg::Given(Given::OneValue) => {
            chain(source(spec, name), vec![call("Expr.first", json!({}))])
        }
        Arg::Given(Given::Count) => chain(
            source(spec, name),
            vec![call("Expr.head", json!({ "n": whole(2) }))],
        ),
        Arg::Literal(literal) => literal.expression(),
        Arg::Other(other) if spec.stand == Stand::PivotAggregate => {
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
    let start = match spec.form {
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
    let mut links = spec.form.links();
    if let Some(first) = &spec.first {
        links.push(replacement(&Spec {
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
    links.push(replacement(spec)?);
    if spec.aggregate {
        links.push(call("Expr.max", json!({})));
    }
    Ok(chain(start, links))
}

/// The case of the cell: the expression at its place, on a table of the receiver and any other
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
    stand: Option<Stand>,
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
            stand: self.stand.unwrap_or_else(select),
            aggregate: self.aggregate,
            first: None,
        })
    }

    /// The cell of a named scenario that follows a replacement of the receiver's own values, by
    /// the receiver's own column or by a column of another class as `old`.
    fn chained(&self, strict: bool) -> Result<Spec, String> {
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
    /// receiver that stands for none: a literal of its class where it has one, and one value of
    /// the column where it has none.
    fn with(&self, strict: bool, tested: Arg) -> Result<Spec, String> {
        let mut spec = self.base(strict)?;
        let class =
            class_of_literals(&spec.receiver).filter(|class| literals::one_of(*class).is_some());
        let standing = Arg::Given(if class.is_some() {
            Given::Literal
        } else {
            Given::OneValue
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

fn select() -> Stand {
    Stand::Context(Context::step(Outer::Select))
}

/// A named case: the three arguments of a replacement of a kind that the grids of every shape do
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
                case(Given::Literal, Given::TypedNull, Given::Literal),
            ),
            (
                "a literal for an untyped null",
                case(Given::Literal, Given::UntypedNull, Given::Literal),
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
                case(Given::OneValue, Given::OneValue, Given::OneValue),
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
                case(Given::Literal, Given::Literal, Given::OneValue),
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
        "the grids of every shape cross them in a select; the scenarios are the cases the places \
         name",
    )
}

fn shaped_grid(name: &'static str, strict: bool) -> Verdicts<Outcome> {
    let mut grid = Grid::<Point>::new(name)
        .axis(Stand::select_only(SELECT_ONLY_SHAPES), |point, stand| {
            point.stand = Some(*stand)
        })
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
        .axis(Stand::axis("place"), |point, stand| {
            point.stand = Some(*stand);
        })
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
                "`max`, which makes what a key reads one value, is the one aggregate after the \
                 replacement: another is no other shape of what a place reads, and the campaigns \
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
fn chained_grid(name: &'static str, strict: bool) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(Stand::select_only(SELECT_ONLY_CHAINED), |point, stand| {
            point.stand = Some(*stand);
        })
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
                .one_of_each(Scale::of_run(), KIND_OF_COLUMN, |label, column| {
                    column
                        .as_ref()
                        .map_or_else(|| label.to_owned(), Column::kind)
                }),
            |point, old| point.first_old.clone_from(old),
        )
        .axis(scenarios(), |point, scenario| {
            point.scenario = Some(scenario.clone());
        })
        .judge(|point| question.judge(point.chained(strict).and_then(|spec| case_of(&spec))))
}

/// The grid of the literals one argument is given, each value at the edges of every class and each
/// dtype a document writes.
fn literal_grid(name: &'static str, strict: bool) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(Stand::select_only(SELECT_ONLY_LITERALS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(Form::axis(), |point, form| point.form = Some(*form))
        .axis(
            Param::axis(strict).leave_out(
                "a literal in two arguments at once",
                "the argument given a literal is read apart from the others, which hold a value \
                 of the receiver's class; the scenarios of the places give a literal to two",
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
fn column_grid(name: &'static str, strict: bool, places: Choices<Stand>) -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new(name)
        .axis(places, |point, stand| point.stand = Some(*stand))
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
        .axis(Stand::select_only(SELECT_ONLY_RETURN), |point, stand| {
            point.stand = Some(*stand);
        })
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
    vec![
        Known::new(
            Kind::Unbuildable,
            Pattern::new(),
            "the editor types in no literal or null of a list, an array or a struct, so none \
             stands as the receiver or as an argument of that class, nor one of a class whose \
             dtype a document cannot write; a list or an array is given those of its elements",
        )
        .saying("types in no")
        .shared(),
        Known::new(
            Kind::Unbuildable,
            Pattern::new(),
            "the tables have no class of the dtype, so no literal of it can be made",
        )
        .saying("the tables have no class of the dtype")
        .shared(),
        Known::new(
            Kind::Unbuildable,
            Pattern::new(),
            "a pivot's aggregate reads the values of its group only",
        )
        .saying("a pivot's aggregate reads the values of its group only")
        .shared(),
    ]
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
                Pattern::new(),
                "the tables measure a replacement of a list or an array only for the element dtypes \
                 they measure, whole numbers, floats, text, Booleans, dates and datetimes, and the \
                 rule element-dtype-is-measured refuses another element, which Polars is not asked \
                 of since it panics on some: stricter by design",
            )
            .saying("element-dtype-is-measured"),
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
                Pattern::new(),
                "the tables measured a null given as the values to replace as a column of nulls, \
                 whose rows are duplicates of one another, where Polars looks up the one null it is \
                 (#228)",
            )
            .saying("`old` input for `replace` must not contain duplicates"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new(),
                "a column given as the values to replace holds a value twice where the world's rows \
                 do, as the Booleans, the arrays of Booleans and the empty lists of three rows do, \
                 which the rows decide and the walk does not read",
            )
            .saying("`old` input for `replace` must not contain duplicates"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new(),
                "a strict replacement finds no value to replace by where a value of what it follows \
                 is none of the values it lists and it is given no default, which the rows decide \
                 and the walk does not read",
            )
            .saying("incomplete mapping specified for `replace_strict`"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new(),
                "a column or a count given as the values to replace is none on a table of no rows, \
                 which Polars refuses, and the rows decide it, which the walk does not read",
            )
            .saying("must specify which values to replace"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new(),
                "a replacement of the one value an aggregate gives, in the groups of a table of no \
                 rows, is a pattern per row that Polars does not implement there, which the rows \
                 decide and the walk does not read",
            )
            .saying("the table with no rows: not yet implemented"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new(),
                "the tables hold one class of moments and of lengths of time for every unit, so a \
                 strict replacement given a value of the unit microseconds, which a literal is, is \
                 refused by Polars for a column of another unit and the walk cannot tell the unit \
                 (#280)",
            )
            .saying_one_of(&[
                "cannot use values of type `datetime",
                "cannot use values of type `duration",
            ]),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new(),
                "the tables measured a replacement by text with texts that are no numbers, which \
                 Polars refuses for a column of numbers, where the world's text is whole numbers \
                 written out, which Polars converts: the rows decide whether a text converts, and \
                 the walk reads none",
            )
            .saying("conversion from `str` to"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().starts("receiver", "List(Datetime"),
                "the tables hold one class of moments for every unit, so a column of moments of \
                 another unit than the elements of a list, given as the new values of a \
                 replacement of the list, is refused by Polars as no cast to the list, and the \
                 walk cannot tell the unit (#280)",
            )
            .saying("to List(Datetime("),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of("place", ["window", "window that joins"]),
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
                    .is("place", "window that joins")
                    .is("form", "a literal")
                    .is("scenario", ONE_VALUE_FOR_A_DEFAULT),
                "a literal given a default of one value of the group, where a window that joins \
                 evaluates it, is not as long as the rows of the group, which Polars refuses for \
                 the length of the default, and the walk reads the default as one value that a \
                 literal meets (#365)",
            )
            .saying("`default` input for `replace_strict` must have the same length"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("place", AN_AGGREGATE_FOLLOWS)
                    .is("form", "a literal")
                    .is("scenario", ONE_VALUE_FOR_A_DEFAULT)
                    .is("then", "an aggregate"),
                "a literal given a default of one value of the group, which an aggregate follows, \
                 is not as long as the rows of the group, which Polars refuses for the length of \
                 the default, where the rule literal-beside-values-in-a-group refuses the same \
                 replacement with nothing after it and the walk does not read the literal through \
                 the aggregate that follows (#365)",
            )
            .saying("`default` input for `replace_strict` must have the same length"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().is("form", "the first row"),
                "the first row is a count of one at most and a count of two is at most two: they \
                 are the same where a table has one row or none, which the walk allows and the \
                 rows of three do not give: the data decide",
            )
            .saying("`default` input for `replace_strict` must have the same length"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("place", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for the \
                 other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
                 takes the condition as a Boolean, and the replacement is not why it is refused",
            )
            .saying("rule filter-predicate-is-boolean"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("place", "having"),
                "a literal, or one value, replaced by a null is a null whatever its dtype is, which \
                 Polars takes as the predicate of a `having`, where the walk reads the dtype of \
                 what is replaced and refuses text, a date or a time (#228)",
            )
            .saying("rule having-casts-to-boolean"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new(),
                "Polars plans the strict replacement of a struct as the dtype it is asked for and \
                 runs it as a struct, so that its plan and its rows disagree, which the walk \
                 reports as the refusal at the rows, as it does where Polars works out a schema of \
                 another dtype than the rows give: stricter by design, and a candidate to report \
                 to Polars",
            )
            .saying("and the rows give Struct"),
        ]
        .map(shared),
    );
    known
}

/// The places that read a key, which Polars does not evaluate where the key is one value.
const KEYS: [&str; 7] = [
    "sort",
    "sort > over.order_by",
    "select > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
    "aggregate > over.order_by",
    "window",
];

/// The scenario whose default is one value of the group beside a literal.
const ONE_VALUE_FOR_A_DEFAULT: &str = "a literal for a literal, one value for a default";

/// The places where a group is evaluated, besides a window that joins: a window, `agg` with what it
/// holds, `having` and a pivot's aggregate.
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

/// What the walk is stricter on by design, or on account of the engine Polars runs a query with.
fn known_stricter() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("place", KEYS.into_iter().chain(["join_left"]))
                .is("then", "an aggregate"),
            "a key that an aggregate makes one value is taken whole by Polars, in a sort, an order \
             key of a window and a join's key, and is not evaluated, whatever the replacement \
             before it is given: the walk refuses a replacement of such a key by what it refuses \
             when it is run (the limit of a key that is wholly one value)",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("place", KEYS)
                .one_of("form", ["one value", "a literal"]),
            "a key that is wholly one value, a literal or the one value of a column, is taken whole \
             by Polars whatever calls it holds, as a sort key, an order key of a window or of an \
             aggregate, and is not evaluated: the walk refuses a replacement of such a key by what \
             it refuses when it is run (the limit of a key that is wholly one value)",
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
            "a replacement of one value, given the values to replace of a column of another dtype, is \
             given a row by Polars for each of them that equals the value once it is cast to the \
             dtype of what it replaces, as the check for duplicates in `old` is made before the \
             cast, so what follows it meets as many values as the data leave: the streaming engine \
             runs the default of the rows beside them where the in-memory engine refuses it for the \
             lengths once the data leave another number than the rows, and the walk reads the \
             replacement as one value and refuses what it is not met by: stricter by design (#132)",
        )
        .saying("rule replacement-values-match-in-number"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("form", "the first row"),
            "the first row is one value on every table that has a row, which Polars meets with each \
             of the rows of the others or takes as one value, and the walk reads it as a count the \
             data decide, which is neither one value nor the table's rows: stricter by design",
        )
        .saying_one_of(&[
            "rule values-meet-in-count",
            "which is neither one value nor the table's rows, may not end an expression in",
        ]),
    ];
    known.extend(known_default_beside_one_value());
    known.extend(known_counts());
    known.extend(vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new(),
            "Polars lets an aggregate that gives a value for each row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new(),
            "Polars plans the strict replacement of an array of text as text and runs it as an \
             array of text, so that its plan and its rows disagree, which the walk reports as the \
             refusal at the rows, as it does where Polars works out a schema of another dtype \
             than the rows give: stricter by design, and a candidate to report to Polars",
        )
        .saying("the schema says String and the rows give Array(String"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new(),
            "the tables measured a replacement of a list or an array with a scalar `new`, a null or \
             a column of another dtype, so they refuse at the plan what Polars takes: its values are \
             lists of what a column of the dtype gives (#233, #210)",
        )
        .saying_one_of(&[
            "failed to determine supertype of list",
            "failed to determine supertype of array",
            "must be a scalar value",
            "to list type is not supported",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "empty lists"),
            "the tables measured a replacement of a list with a value of its elements, which they \
             refuse for the length of what replaces it, where Polars takes a value that is none \
             of the lists and gives them back (#210, #233)",
        )
        .saying("must have the same length as `old` or have length"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("receiver", "List("),
            "the tables measured a replacement of a list with a value of its elements, which they \
             refuse for the length of what replaces it, where Polars takes a value that is none \
             of the lists and gives them back (#210, #233)",
        )
        .saying("must have the same length as `old` or have length"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("receiver", "Array("),
            "the tables measured a replacement of an array with a null typed as its elements, \
             which they refuse for the cast of the null to the array, where Polars takes the null \
             as one that replaces the whole array (#210, #233)",
        )
        .saying_one_of(&["to FixedSizeList(", "to Array("]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .starts("receiver", "Array(")
                .is("scenario", "a column for a literal"),
            "a strict replacement of an array by a literal of its elements gives the dtype of \
             that literal, as Polars takes the literal as what replaces the whole array, and the \
             walk does not tell the dtype it gives (#210, #233)",
        )
        .saying("is not known"),
    ]);
    known.into_iter().map(shared).collect()
}

/// A default of the table's rows beside a receiver of one value, which Polars' streaming engine
/// runs and its in-memory engine refuses, where the axes give a default of the receiver's column:
/// the shapes, the scenarios, the first replacement of a chain and the column of another class
/// given as the default or beside it.
fn known_default_beside_one_value() -> Vec<Known<Kind>> {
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
            "Polars' streaming engine runs a default of the table's rows beside a receiver of one \
             value, which its in-memory engine refuses, as it runs a count of values the data \
             decide there; the walk refuses it for both: stricter by design (#132)",
        )
        .saying("rule replacement-values-match-in-number")
    })
    .collect()
}

/// A count of values the data decide beside one value, which the walk does not read as the one
/// value or the rows that Polars takes it as: a count given as the default in the shapes, and the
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
            "a count of values that the data or the arguments decide is neither one value nor the \
             table's rows to the tables, which refuse it beside one value or beside the rows, \
             where Polars takes it where the data give it one value or the rows: stricter by \
             design",
        )
        .saying("rule values-meet-in-count")
    })
    .collect()
}

/// What a null typed as nothing, a number typed without a dtype, and arguments of different dtypes
/// leave the walk unable to tell of a strict replacement.
fn known_unknown_dtypes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("new", "an untyped null"),
            "a null given no dtype takes that of what it meets, which the walk does not tell of the \
             new values of a strict replacement beside its default (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("default", "an untyped null"),
            "a null given no dtype takes that of what it meets, which the walk does not tell of the \
             default of a strict replacement beside its new values (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("scenario", "a literal for an untyped null"),
            "a null given no dtype takes that of what it meets, which the walk does not tell of the \
             new values of a strict replacement beside its default (#228)",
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
            "a null given no dtype takes that of what it meets, which the walk does not tell of the \
             new values or the default of a strict replacement beside the other (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("dtype", "none").one_of("param", ["new", "default"]),
            "a number given no dtype adapts to the number beside it and has none beside other dtypes, \
             so the walk does not tell the dtype a strict replacement gives where the new values or \
             the default are one (#227)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("dtype", "none").is("param", "old"),
            "a number given no dtype adapts to the number beside it and has none beside text, a \
             Boolean, a date, a moment or a length of time, which the walk does not judge (#227)",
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

/// What a value typed in to a replacement does that the walk does not read: it is read when the step
/// is built or when the rows run, and no value typed in is read by the walk.
fn known_literal_values() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new(),
            "the value does not cast to the dtype it is given: a whole number past its edges, a \
             text that is no number of it, a text given Boolean, a float that overflows it. The \
             step engine refuses the step when it builds the literal, as Python's lit does, and \
             the walk allows it, though it could foretell it by casting the value as the \
             catalogue does (#225)",
        )
        .saying_one_of(&["conversion from `", "casting from ", "cannot cast "]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new(),
            "a value typed in as the values to replace or their new values does not fit the dtype \
             of what it replaces, a whole number past a narrower whole dtype, a float with a \
             fraction, a date, a moment or a length of time that is no whole number of it: Polars \
             casts it to that dtype strictly when the rows run, and the walk reads no value typed \
             in (#225)",
        )
        .saying_one_of(&["conversion from `", "casting from ", "cannot cast "]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("dtype", ["Float32", "Float64"]),
            "a float typed in beside a decimal has more digits than the precision of the decimal \
             holds, which Polars finds as it casts it when the rows run, and the walk reads no \
             value typed in (#225)",
        )
        .saying("decimal precision"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().is("dtype", "Date"),
            "Polars panics where a date typed in is past the dates it holds, when it makes the \
             value to meet the column (a Polars bug candidate)",
        )
        .saying("Polars panicked: out-of-range date"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("dtype", ["Datetime(us)", "Datetime(us, UTC)"]),
            "Polars panics when a replacement converts a moment at the edge of the physical i64 \
             range to text, which is outside the range it can format (a Polars bug candidate)",
        )
        .saying("Polars panicked: invalid or out-of-range datetime"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("value", "null"),
            "the tables measured a null typed as another dtype than what it replaces as a column \
             of values of that dtype, and refuse its cast to the receiver's dtype, a text to a \
             moment, a moment to a time of day, a number to an array, where Polars takes the null \
             whatever its dtype is, as it takes it given no dtype (#228)",
        )
        .saying_one_of(&["casting from ", "must specify one field in the struct"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "Null"),
            "the table of the schema refuses a conversion of a value to the dtype Null, which a \
             column of nulls is, where Polars folds it (#228)",
        )
        .saying("to `null` failed"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("dtype", "none"),
            "a number given no dtype adapts to the number beside it and has none beside other \
             dtypes, so the walk does not tell the dtype of what a replacement of it gives or \
             whether Polars takes it (#227)",
        )
        .saying("is not known"),
    ]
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
fn a_replacement_is_what_polars_says_in_every_place() {
    scenic_grid("replace-places", false).assert_agree(&known(), 299_394);
}

#[test]
fn a_strict_replacement_is_what_polars_says_in_every_place() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    scenic_grid("replace-strict-places", true).assert_agree(&known, 299_394);
}

#[test]
fn a_replacement_that_follows_a_replacement_is_what_polars_says() {
    chained_grid("replace-chained", false).assert_agree(&known(), 625_680);
}

#[test]
fn a_strict_replacement_that_follows_a_replacement_is_what_polars_says() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    chained_grid("replace-strict-chained", true).assert_agree(&known, 625_680);
}

#[test]
fn each_literal_a_replacement_is_given_is_what_polars_says() {
    let mut known = known();
    known.extend(known_literal_values());
    literal_grid("replace-literals", false).assert_agree(&known, 1_492_678);
}

#[test]
fn each_literal_a_strict_replacement_is_given_is_what_polars_says() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    known.extend(known_literal_values());
    literal_grid("replace-strict-literals", true).assert_agree(&known, 2_204_783);
}

#[test]
fn a_column_of_every_class_given_to_a_replacement_is_what_polars_says() {
    column_grid(
        "replace-columns",
        false,
        Stand::select_only(SELECT_ONLY_COLUMNS),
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
        Stand::select_only(SELECT_ONLY_COLUMNS),
    )
    .assert_agree(&known, 61_074);
}

#[test]
fn a_strict_replacement_converted_to_each_dtype_is_what_polars_says() {
    let mut known = known();
    known.extend(known_unknown_dtypes());
    return_dtype_grid("replace-strict-return-dtypes").assert_agree(&known, 87_120);
}
