//! The three grids of this file hold `Expr.reinterpret` to Python and Polars. The method reads the
//! bits of a numeric value as a value of another numeric dtype with the same width. The grids check
//! that the walk and Polars, asked through its Python API, both allow or both refuse the step of
//! each cell.
//!
//! Python takes `signed` and `dtype`, each by keyword, and refuses a call that gives neither or
//! both with a `ValueError` before Polars is asked, whatever it follows, the table and the engine;
//! a `signed` written as `None` is not given. A call that gives one of them is asked of Polars,
//! which resolves the step's schema: it accepts an integer, a float or a decimal and refuses every
//! other dtype it follows; `signed=true` gives an unsigned integer as the signed one of its width
//! and `signed=false` a signed one as the unsigned one, and each leaves every other numeric dtype
//! as it is; `dtype` takes the dtypes of the width of what it follows, and a decimal as `Int128`
//! only. It keeps the count of values and stands wherever an elementwise call stands. A numeric
//! literal without an explicit dtype is refused by the walk's rule
//! `open-number-is-not-reinterpreted`, where Polars refuses it at schema resolution for a `dtype`
//! and at execution for `signed`.
//!
//! What the grids cross, each in its own grid:
//!
//! - the forms: every column of the world as what the call follows, in each form (the column, a
//!   scalar of it, its first row and a literal of its class, where the editor writes one), with a
//!   call that gives neither, `signed` as true, as false and as `None`, each dtype a document
//!   writes alone, with `signed` as `None` and with `signed` as true and as false;
//! - the contexts: every context, those of the tables, a window that does not join and one that
//!   does, and a pivot's aggregate, over an integer, an unsigned one, a float of 16 and of 64 bits
//!   and a decimal, as the column and as a scalar of it, with `signed` and with each of four
//!   dtypes, and with a call that gives neither and one that gives both: `signed` and `dtype` are
//!   held to stand alike wherever they stand, and Python's refusal of the two calls to be the same
//!   in every context;
//! - the literals without an explicit dtype: each literal a quick run keeps one of for each class
//!   Polars falls back to, without an explicit dtype and with the one dtype that is its own, in
//!   every context except a pivot's aggregate, after what leaves the literal's dtype unresolved,
//!   among it a `clip` given a lower bound with an explicit dtype and a `pow` given an exponent
//!   with an explicit dtype, what resolves it and what gives it a dtype, with `signed` as true and
//!   as false, with each of five dtypes, and with a call that gives neither and one that gives
//!   both.
//!
//! Every grid asks each engine Polars executes a query with, the one it picks, the in-memory one
//! and the streaming one, on a table of three rows and, beside it, on a table of zero rows, as the
//! tables count a combination. A cell is agreed on where the walk and Polars both allow it and the
//! class of the dtype the walk gives at the base expression and after each call, where it gives one
//! and Polars resolves one, is the class Polars resolves; or both refuse it; or the walk says it
//! cannot tell and Polars refuses it. The dtypes are compared even where the execution then fails.
//! For a call that gives neither or both of its two parameters the one refusal of the walk that
//! counts is by the rule that holds Python's refusal, and for a literal without an explicit dtype
//! whose dtype stays unresolved it is by the rule of the unresolved literals, so that no such cell
//! is agreed on because the walk refuses it for another cause. After a `clip` given a bound with an
//! explicit dtype and a `pow` given an exponent with an explicit dtype the walk does not refuse by
//! the rule of the unresolved literals (#459), and `Known` lines name the cells where Polars then
//! refuses alone.
//!
//! What the axes leave out, and why, each on its axis:
//!
//! - the receivers a quick run keeps are every column whose class is an integer, a float or a
//!   decimal, which the call reads one by one, and one column of each other group of classes;
//! - the dtypes a quick run keeps are every numeric dtype, each of which is a width the call reads,
//!   and one of each other group of classes, beside the lists the tables measure;
//! - a dtype of a decimal, an array, a struct, a binary, a categorical or an enum: a document holds
//!   no dtype word of one, so the call cannot be given it, and the decimals Polars refuses at
//!   schema resolution are for the Python oracle and not this axis;
//! - the time units and time zones of `Datetime` and `Duration` beyond those the tables measure:
//!   each is refused alike, as neither `Datetime` nor `Duration` is a numeric dtype with a width;
//! - `signed` as a value that is not a Boolean: a document holds a Boolean for a parameter that
//!   takes one, and Python refuses any other with a `TypeError`;
//! - `signed` written as `None`, alone and beside a dtype, in the contexts and over the literals:
//!   the walk, the builder and the option table read it as a call that does not give `signed`,
//!   whatever the context and the literal, and the grid of the forms holds it in a select;
//! - a field read from a struct that holds a literal without an explicit dtype, whose dtype is
//!   unresolved in Polars too and which is no call between the literal and the reinterpretation: no
//!   grid crosses it before `reinterpret` (#459).

use dageist_catalog::allowed::Representative;
use dageist_editor::document::WalkRefusal;
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::lists;
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, given, known_unbuildable, select};

/// The entry the grids hold.
const ID: &str = "Expr.reinterpret";

/// The rule that holds Python's refusal of a call that gives neither `signed` nor `dtype`, or both.
const EXACTLY_ONE: &str = "reinterpret-takes-signed-or-a-dtype";

/// The rule that refuses a literal without an explicit dtype, whose dtype stays unresolved.
const OPEN_NUMBER: &str = "open-number-is-not-reinterpreted";

/// How `signed` is written in a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signed {
    /// The parameter is not in the call.
    Absent,
    /// The parameter is written as `None`, which Python reads as not given.
    Null,
    /// The parameter is a Boolean.
    Boolean(bool),
}

/// What a call of `reinterpret` is given: `signed` and the dtype, each or neither.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Given {
    signed: Signed,
    /// The word of the dtype the call is given, as a document writes it.
    dtype: Option<String>,
}

impl Given {
    /// Whether `signed` is given: a Boolean is, and `None` is not.
    const fn gives_signed(&self) -> bool {
        matches!(self.signed, Signed::Boolean(_))
    }

    /// Whether Python refuses the call before it asks Polars: it gives neither or both.
    const fn is_refused_by_python(&self) -> bool {
        self.gives_signed() == self.dtype.is_some()
    }

    /// The arguments of the call.
    fn arguments(&self) -> Map<String, Value> {
        let mut arguments = Map::new();
        match self.signed {
            Signed::Absent => {}
            Signed::Null => {
                arguments.insert("signed".to_owned(), json!({ "boolean": null }));
            }
            Signed::Boolean(set) => {
                arguments.insert("signed".to_owned(), doc::boolean(set));
            }
        }
        if let Some(word) = &self.dtype {
            arguments.insert("dtype".to_owned(), doc::dtype(word));
        }
        arguments
    }
}

/// Whether a class is a numeric one the call reads: an integer, a float or a decimal.
fn is_numeric(class: Representative) -> bool {
    matches!(
        axes::dtype_group_of_class(class),
        "signed integer" | "unsigned integer" | "float" | "decimal"
    )
}

/// The measured lists a dtype is given as, which have a line in the tables, beside the list of
/// lists a document writes and the tables have no class of.
const MEASURED_LISTS: [&str; 3] = ["List(Int64)", "List(String)", "List(List(Int64))"];

/// What a quick run keeps one dtype of: each numeric dtype its own, each list the tables measure
/// its own, and one of each other group of classes, a list of one by the group of its inner dtype.
fn dtype_group_of_target(label: &str) -> String {
    if MEASURED_LISTS.contains(&label) {
        return label.to_owned();
    }
    if let Some(inner) = label
        .strip_prefix("List(")
        .and_then(|inner| inner.strip_suffix(')'))
    {
        let kind = Representative::from_name(inner).map_or("none", axes::dtype_group_of_run);
        return format!("a list of {kind}");
    }
    match Representative::from_name(label) {
        Some(class) if is_numeric(class) => label.to_owned(),
        Some(class) => axes::dtype_group_of_run(class).to_owned(),
        None => label.to_owned(),
    }
}

/// Every dtype a document writes that a call can be given: each scalar dtype of the tables, the
/// list of each of them and the list of lists, as words a document holds, with what no document
/// holds named.
fn targets() -> Choices<String> {
    let mut axis = Choices::new("dtype");
    for (label, word) in literals::dtype_words().iter() {
        if let Some(word) = word {
            axis = axis.with(label.to_owned(), word.clone());
        }
    }
    for (label, word) in lists::dtype_words().iter() {
        if label.starts_with("List(")
            && let Some(word) = word
        {
            axis = axis.with(label.to_owned(), word.clone());
        }
    }
    axis.leave_out(
        "Decimal(p, s)",
        "a document holds no Decimal dtype word (`DocumentDtype` refuses it); the decimal targets \
         Polars refuses at schema resolution are for the Python oracle, not this axis",
    )
    .leave_out(
        "Array(...) and Struct(...)",
        "a document holds no dtype word of an array or a struct",
    )
    .leave_out(
        "Binary, Categorical and Enum",
        "a document holds no dtype word of one",
    )
}

/// Every form of a call: neither parameter, `signed` as `None`, true and false, and each dtype
/// alone, beside `signed` as `None`, as true and as false, as an axis named `name`.
fn forms(name: &'static str) -> Choices<Given> {
    let mut axis = Choices::new(name)
        .with(
            "neither",
            Given {
                signed: Signed::Absent,
                dtype: None,
            },
        )
        .with(
            "signed=None",
            Given {
                signed: Signed::Null,
                dtype: None,
            },
        )
        .with(
            "signed=true",
            Given {
                signed: Signed::Boolean(true),
                dtype: None,
            },
        )
        .with(
            "signed=false",
            Given {
                signed: Signed::Boolean(false),
                dtype: None,
            },
        );
    for (label, word) in targets().iter() {
        for (prefix, signed) in [
            ("", Signed::Absent),
            ("signed=None, ", Signed::Null),
            ("signed=true, ", Signed::Boolean(true)),
            ("signed=false, ", Signed::Boolean(false)),
        ] {
            axis = axis.with(
                format!("{prefix}dtype={label}"),
                Given {
                    signed,
                    dtype: Some(word.clone()),
                },
            );
        }
    }
    for left in targets().left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis.leave_out(
        "Datetime and Duration of the units and zones the tables do not measure",
        "neither Datetime nor Duration is a numeric dtype with a width, so each time unit and time \
         zone is refused alike as the dtype the call is given, and as the dtype it follows",
    )
    .leave_out(
        "signed as a value that is not a Boolean",
        "a document holds a Boolean for a parameter that takes one, and Python refuses any other \
         with a TypeError before Polars is asked",
    )
    .one_of_each(
        Scale::of_run(),
        "form of a call and dtype it is given: each numeric dtype its own, each list the tables \
         measure its own and one of each other dtype group",
        |label, given| {
            let shape = format!("{:?} {}", given.signed, given.dtype.is_some());
            let target = label
                .rsplit("dtype=")
                .next()
                .filter(|_| given.dtype.is_some());
            (shape, target.map(dtype_group_of_target))
        },
    )
}

/// The engines a query is executed in: the one Polars picks for the query, and each of the two.
fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("the one Polars picks", Engine::Auto),
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

/// What a call follows: a column in a form, or a numeric literal.
#[derive(Debug, Clone)]
enum Receiver {
    /// A column of the world, as `Form` gives it.
    Column(Column, Form),
    /// A numeric literal, given the dtype `word` where it has one.
    Literal(Written, Option<&'static str>),
}

impl Receiver {
    /// The column of the world the table of the cell holds, which a pivot reads the values of.
    fn column(&self) -> Column {
        match self {
            Self::Column(column, _) => column.clone(),
            Self::Literal(..) => World::get().column("Int64").clone(),
        }
    }

    /// Whether the literal is without an explicit dtype.
    const fn is_without_dtype(&self) -> bool {
        matches!(self, Self::Literal(_, None))
    }
}

/// What a cell asks: one call of `reinterpret` after a base expression, in a context.
#[derive(Debug, Clone)]
struct Spec {
    receiver: Receiver,
    /// The methods between the base expression and the call.
    between: Vec<Value>,
    call: Given,
    expression_context: ExpressionContext,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (receiver, mut methods) = match &spec.receiver {
        Receiver::Column(held, form) => {
            given(held, *form, spec.expression_context, "as the receiver")?
        }
        Receiver::Literal(number, word) => (number.call(*word), Vec::new()),
    };
    methods.extend(spec.between.iter().cloned());
    methods.push(call(ID, Value::Object(spec.call.arguments())));
    Ok(expression_from(receiver, methods))
}

/// The case of the cell: the expression in its context, on the table of the column it reads.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let receiver = spec.receiver.column();
    let working = World::get().of(&[receiver.label.as_str()]);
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
                "values": { "columns": [receiver.name] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

/// Whether the walk refused by the rule that holds Python's refusal of neither or both.
fn refused_by_the_first_rule(refusal: &WalkRefusal) -> bool {
    matches!(refusal.refusal().source(), RefusalSource::Rule(rule) if rule.name() == EXACTLY_ONE)
}

/// Whether the walk refused by the rule of the literals without an explicit dtype.
fn refused_by_the_rule_of_a_literal_without_dtype(refusal: &WalkRefusal) -> bool {
    matches!(refusal.refusal().source(), RefusalSource::Rule(rule) if rule.name() == OPEN_NUMBER)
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
    receiver: Option<Receiver>,
    between: Vec<Value>,
    /// Whether the methods between the base expression and the call leave the literal's dtype
    /// unresolved.
    keeps_no_dtype: bool,
    call: Option<Given>,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            receiver: self.receiver.clone().ok_or("no receiver")?,
            between: self.between.clone(),
            call: self.call.clone().ok_or("no call")?,
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }
}

/// The judgement of a cell: the walk and Polars each say allow or refuse, and where both allow it,
/// the class of the dtype the walk gives at the base expression and after each call, where it gives
/// one and Polars resolves one, is held to the class Polars resolves. For a call Python refuses the
/// one refusal of the walk that counts is by the rule that says so, and for a literal whose dtype
/// stays unresolved it is by the rule of the unresolved literals.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let mut question = point.engine.map_or(*question, |engine| question.on(engine));
    let spec = point.spec();
    if spec
        .as_ref()
        .is_ok_and(|spec| spec.call.is_refused_by_python())
    {
        question.walk_counts = refused_by_the_first_rule;
    } else if spec
        .as_ref()
        .is_ok_and(|spec| spec.receiver.is_without_dtype() && point.keeps_no_dtype)
    {
        question.walk_counts = refused_by_the_rule_of_a_literal_without_dtype;
    }
    question.judge(spec.and_then(|spec| case_of(&spec)))
}

/// Why the grid of the forms stands in a select only.
const SELECT_ONLY_FORMS: &str = "every form of the call is crossed in a select only: the grid of \
     the contexts crosses `signed` as true and as false, four dtypes, a call that gives neither \
     and one that gives both in every context over five receivers, and the grid of the literals \
     crosses `signed` as true and as false, five dtypes and the same two calls in every context \
     but a pivot's aggregate over literals, and a context does not read what a call is given \
     differently, except that Polars may not evaluate a call there";

/// The columns that stand as what a call follows, as an axis named `receiver`, each in the forms of
/// a column: a quick run keeps every column whose class is numeric and one of each other group.
fn receivers() -> Choices<(Column, Form)> {
    let mut axis = Choices::new("receiver");
    for (label, held) in World::get().columns("receiver").iter() {
        for (form_label, form) in [
            ("a column", Form::Column),
            ("a scalar", Form::Scalar),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
        ] {
            let name = format!("{label} {form_label}");
            let with_dtype = match form {
                Form::Literal => held.class.and_then(literals::one_of).is_some(),
                _ => true,
            };
            axis = if with_dtype {
                axis.with(name, (held.clone(), form))
            } else {
                axis.leave_out(
                    name,
                    "the editor writes no literal of a list, an array or a struct, nor of a class \
                     whose dtype a document cannot write, or the tables have no class of",
                )
            };
        }
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis.one_of_each(
        Scale::of_run(),
        "form and dtype of a column: every column whose class is an integer, a float or a decimal, \
         and one column of each other dtype group or dtype with no class",
        |label, (held, form)| {
            if held.class.is_some_and(is_numeric) {
                label.to_owned()
            } else {
                format!("{} {form:?}", held.dtype_group())
            }
        },
    )
}

/// The grid of every group of columns as what the call follows, in every form of the column and of
/// the call, in each engine.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("reinterpret-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_FORMS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(receivers(), |point, (held, form)| {
            point.receiver = Some(Receiver::Column(held.clone(), *form));
        })
        .axis(forms("call"), |point, call| point.call = Some(call.clone()))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The columns of the grid of the contexts: an integer, an unsigned one, a float of 64 and of 16
/// bits and a decimal, each width and each numeric dtype group the call reads differently.
const CONTEXT_RECEIVERS: [&str; 5] = ["Int64", "UInt64", "Float64", "Float16", "Decimal(10, 2)"];

/// The receivers of the grid of the contexts, as an axis named `receiver`.
fn context_receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for (label, held) in World::get().columns("receiver").iter() {
        axis = if CONTEXT_RECEIVERS.contains(&label) {
            axis.with(label, held.clone())
        } else if held.class.is_some_and(is_numeric) {
            axis.leave_out(
                label,
                "the call reads a numeric dtype by its width and its dtype group, and the five \
                 columns crossed hold each width of an integer and of a float that differs in \
                 context; the grid of the forms crosses every numeric dtype as a column, a scalar, \
                 a first row and a literal",
            )
        } else {
            axis.leave_out(
                label,
                "no column that is not numeric is read differently in a context: Polars refuses \
                 each at schema resolution whatever the context is, which the grid of the forms \
                 holds",
            )
        };
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// Why a `signed` written as `None` is left out of the axes of the contexts and of the literals.
const SIGNED_AS_NULL: &str = "a `signed` written as `None` is a document of its own, an argument \
     that is a Boolean not set; the walk's rule, the builder and the option table, whose word for \
     it is the parameter's default, read it as a call that does not give `signed`, whatever the \
     context and the literal, and the grid of the forms holds it, alone and beside every dtype, in \
     a select over every column";

/// The axis `axis` with the two calls Python refuses whatever they follow and wherever they stand,
/// labelled as the grid of the forms labels them: one that gives neither `signed` nor a `dtype`,
/// and one that gives both.
fn refused_forms(axis: Choices<Given>) -> Choices<Given> {
    axis.with(
        "neither",
        Given {
            signed: Signed::Absent,
            dtype: None,
        },
    )
    .with(
        "signed=true, dtype=Int64",
        Given {
            signed: Signed::Boolean(true),
            dtype: Some("Int64".to_owned()),
        },
    )
}

/// The forms of the call the contexts are crossed with: `signed` true and false, and four dtypes,
/// two of 64 bits that an integer and a float give each other, one of 16 bits and the widest, and
/// the two calls Python refuses.
fn context_forms() -> Choices<Given> {
    let mut axis = Choices::new("call");
    for (label, signed) in [("signed=true", true), ("signed=false", false)] {
        axis = axis.with(
            label,
            Given {
                signed: Signed::Boolean(signed),
                dtype: None,
            },
        );
    }
    for word in ["Int64", "Float64", "Int16", "Int128"] {
        axis = axis.with(
            format!("dtype={word}"),
            Given {
                signed: Signed::Absent,
                dtype: Some(word.to_owned()),
            },
        );
    }
    refused_forms(axis)
        .leave_out("signed as none", SIGNED_AS_NULL)
        .leave_out(
            "every other dtype",
            "the grid of the forms crosses every dtype in a select; a context does not read a \
             dtype differently, except that Polars may not evaluate a call there",
        )
}

/// The grid of every context, over the receivers `context_receivers` names, as a column and as a
/// scalar of it, for `signed` and four dtypes, in each engine.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("reinterpret-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(context_receivers(), |point, held| {
            point.receiver = Some(Receiver::Column(held.clone(), Form::Column));
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("a scalar", Form::Scalar)],
            )
            .leave_out(
                "the first row and a literal",
                "they give the count the column gives, or one value: the grid of the forms crosses \
                 every form in a select",
            ),
            |point, form| {
                if let Some(Receiver::Column(_, held_form)) = &mut point.receiver {
                    *held_form = *form;
                }
            },
        )
        .axis(context_forms(), |point, call| {
            point.call = Some(call.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The label of the choice of a `clip` given a lower bound with an explicit dtype.
const CLIP_WITH_AN_EXPLICIT_BOUND: &str = "a clip given a lower bound with an explicit dtype";

/// The label of the choice of a `pow` given an exponent with an explicit dtype.
const POWER_WITH_AN_EXPLICIT_EXPONENT: &str = "a power given an exponent with an explicit dtype";

/// What stands between a numeric literal and the call.
#[derive(Debug, Clone, Copy)]
enum Between {
    NoMethod,
    Absolute,
    Negated,
    AddIntegerWithoutDtype,
    CumSum,
    FillNullIntegerWithoutDtype,
    CastToInt64,
    Summed,
    Max,
    First,
    AbsoluteThenSummed,
    NegatedThenMax,
    ClippedWithAnExplicitBound,
    PoweredWithAnExplicitExponent,
}

impl Between {
    /// The methods of the choice, where `word` is the dtype the literal of the cell falls back to,
    /// which an operand with an explicit dtype of a call is given.
    fn methods(self, word: &str) -> Vec<Value> {
        let abs = || call("Expr.abs", json!({}));
        match self {
            Self::NoMethod => Vec::new(),
            Self::Absolute => vec![abs()],
            Self::Negated => vec![call("Expr.neg", json!({}))],
            Self::AddIntegerWithoutDtype => vec![call(
                "Expr.add",
                json!({ "other": Written::Integer(1).expression(None) }),
            )],
            Self::CumSum => vec![call("Expr.cum_sum", json!({}))],
            Self::FillNullIntegerWithoutDtype => vec![call(
                "Expr.fill_null",
                json!({ "value": Written::Integer(0).expression(None) }),
            )],
            Self::CastToInt64 => vec![call("Expr.cast", json!({ "dtype": doc::dtype("Int64") }))],
            Self::Summed => vec![call("Expr.sum", json!({}))],
            Self::Max => vec![call("Expr.max", json!({}))],
            Self::First => vec![call("Expr.first", json!({}))],
            Self::AbsoluteThenSummed => vec![abs(), call("Expr.sum", json!({}))],
            Self::NegatedThenMax => {
                vec![call("Expr.neg", json!({})), call("Expr.max", json!({}))]
            }
            Self::ClippedWithAnExplicitBound => vec![call(
                "Expr.clip",
                json!({ "lower_bound": Written::Integer(0).expression(Some(word)) }),
            )],
            Self::PoweredWithAnExplicitExponent => vec![call(
                "Expr.pow",
                json!({ "exponent": Written::Integer(1).expression(Some(word)) }),
            )],
        }
    }

    /// Whether the literal's dtype stays unresolved through the calls: the calls that keep it as it
    /// is, and an aggregation after a call that kept it, which resolves only the literal it
    /// directly follows.
    const fn keeps_no_dtype(self) -> bool {
        matches!(
            self,
            Self::NoMethod
                | Self::Absolute
                | Self::Negated
                | Self::AddIntegerWithoutDtype
                | Self::AbsoluteThenSummed
                | Self::NegatedThenMax
                | Self::ClippedWithAnExplicitBound
                | Self::PoweredWithAnExplicitExponent
        )
    }
}

/// What stands between a numeric literal and the call: the calls that leave its dtype unresolved,
/// among them a `clip` given a lower bound with an explicit dtype and a `pow` given an exponent
/// with an explicit dtype, an aggregation directly after the literal and after a call that leaves
/// its dtype unresolved, and the calls that give it a dtype.
fn betweens() -> Choices<Between> {
    Choices::of(
        "between",
        [
            ("no method", Between::NoMethod),
            ("its absolute value", Between::Absolute),
            ("its negation", Between::Negated),
            (
                "a sum with a numeric literal",
                Between::AddIntegerWithoutDtype,
            ),
            ("a cumulative sum", Between::CumSum),
            (
                "a fill with a numeric literal",
                Between::FillNullIntegerWithoutDtype,
            ),
            ("a cast to Int64", Between::CastToInt64),
            ("its sum", Between::Summed),
            ("its maximum", Between::Max),
            ("its first value", Between::First),
            (
                "its absolute value, then its sum",
                Between::AbsoluteThenSummed,
            ),
            (
                "its negation, then its greatest value",
                Between::NegatedThenMax,
            ),
            (
                CLIP_WITH_AN_EXPLICIT_BOUND,
                Between::ClippedWithAnExplicitBound,
            ),
            (
                POWER_WITH_AN_EXPLICIT_EXPONENT,
                Between::PoweredWithAnExplicitExponent,
            ),
        ],
    )
    .leave_out(
        "a field read from a struct that holds the literal",
        "a field read from a struct that holds the literal is unresolved in Polars too and is no \
         call between the literal and the reinterpretation; no grid crosses it before \
         `reinterpret` (#459)",
    )
}

/// The numeric literals, as an axis named `literal`: a quick run keeps one of each class Polars
/// falls back to where the literal has no explicit dtype.
fn numeric_literals() -> Choices<Written> {
    literals::edge_integers()
        .and(literals::edge_floats())
        .named("literal")
        .one_of_each(
            Scale::of_run(),
            "class Polars falls back to for a numeric literal without an explicit dtype: an \
             integer that fits 32 bits, one that does not and a float",
            |_, written| literals::falls_back_to(written).map(Representative::name),
        )
}

/// The calls the literals are crossed with: `signed` true and false, and five dtypes, the two of 32
/// bits a literal without an explicit dtype falls back to, and the three of 64 bits, and the two
/// calls Python refuses.
fn numeric_literal_forms() -> Choices<Given> {
    let mut axis = Choices::new("call");
    for (label, signed) in [("signed=true", true), ("signed=false", false)] {
        axis = axis.with(
            label,
            Given {
                signed: Signed::Boolean(signed),
                dtype: None,
            },
        );
    }
    for word in ["Int32", "UInt32", "Int64", "UInt64", "Float64"] {
        axis = axis.with(
            format!("dtype={word}"),
            Given {
                signed: Signed::Absent,
                dtype: Some(word.to_owned()),
            },
        );
    }
    refused_forms(axis)
        .leave_out("signed as none", SIGNED_AS_NULL)
        .leave_out(
            "every other dtype",
            "the dtype a literal without an explicit dtype falls back to decides the refusal, not \
             the dtype the call is given, which the grid of the forms crosses in a select, among \
             its forms of a literal",
        )
}

/// The grid of the numeric literals, with an explicit dtype and without, in every context but a
/// pivot's aggregate, after what stands between them and the call, in each engine.
fn numeric_literals_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("reinterpret-literals-without-dtype")
        .axis(
            ExpressionContext::axis("context").keep_unless(|_, expression_context| {
                (*expression_context == ExpressionContext::PivotAggregate).then(|| {
                    "a pivot's aggregate is evaluated on the values of each group, which a literal \
                     does not read; the grid of the contexts crosses it over columns"
                        .to_owned()
                })
            }),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .axis(numeric_literals(), |point, number| {
            point.receiver = Some(Receiver::Literal(number.clone(), None));
        })
        .axis(
            Choices::of(
                "dtype",
                [
                    ("without an explicit dtype", false),
                    ("as its own dtype", true),
                ],
            ),
            |point, explicit| {
                if let Some(Receiver::Literal(number, word)) = &mut point.receiver {
                    *word = explicit.then_some(match number {
                        Written::Float(_) => "Float64",
                        _ => "Int64",
                    });
                }
            },
        )
        .axis(betweens(), |point, between| {
            let Some(Receiver::Literal(number, _)) = &point.receiver else {
                unreachable!("the axis of the literals is applied before the axis of what follows");
            };
            let word = literals::falls_back_to(number)
                .map(Representative::name)
                .expect("a literal of the axis falls back to a class: it is an integer or a float");
            point.between = between.methods(word);
            point.keeps_no_dtype = between.keeps_no_dtype();
        })
        .axis(numeric_literal_forms(), |point, call| {
            point.call = Some(call.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The dtypes a call is given that are a list of an inner dtype the tables measure no line for, as
/// the labels of the forms that give one beside `signed` as `None` or alone.
fn unmeasured_list_forms() -> Vec<String> {
    let mut labels = Vec::new();
    for (label, _) in targets().iter() {
        if label.starts_with("List(") && !MEASURED_LISTS.contains(&label) {
            labels.push(format!("dtype={label}"));
            labels.push(format!("signed=None, dtype={label}"));
        }
    }
    labels
}

/// What the walk and Polars say apart in the grid of the forms.
fn known_of_the_forms() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("call", unmeasured_list_forms()),
            "a dtype that is a list of an inner dtype the tables do not measure has a class and no \
             line of the option table, so the walk allows a call given one after every dtype it \
             follows, where Polars refuses a dtype that is not numeric of the width of what it \
             follows (#456)",
        )
        .saying_one_of(&["cannot reinterpret"]),
    );
    known
}

/// Every call of the axis that Python refuses before it asks Polars: one that gives neither
/// `signed` nor a `dtype`, and one that gives both.
fn calls_python_refuses(forms: &Choices<Given>) -> Vec<String> {
    forms
        .iter()
        .filter(|(_, given)| given.is_refused_by_python())
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// Why the walk refuses a call that gives neither or both of `signed` and a `dtype` for another
/// cause than Python does, where the cell is held to the rule that holds Python's refusal.
const REFUSED_FIRST_FOR_ANOTHER_CAUSE: &str = "Python refuses a call that gives neither or both of \
     `signed` and `dtype` before it asks Polars, and the builder refuses it in every context; the \
     walk refuses first for another cause, in the context or at what the call follows, before it \
     reaches the call";

/// Every call of the axis that Python takes, but `signed=true`, which the tables were measured
/// with: the calls that may give another dtype than it gives. The `Kind` and the `saying` of a line
/// bound it to the cells where one does.
fn calls_python_takes_but_signed_true(forms: &Choices<Given>) -> Vec<String> {
    forms
        .iter()
        .filter(|(label, given)| *label != "signed=true" && !given.is_refused_by_python())
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// Why the walk does not tell what an option gives after a scalar where it gives another dtype.
const AFTER_A_SCALAR: &str = "the option table was measured on a column, so after a scalar the \
     walk does not say what the call gives where an option makes it give another dtype than \
     `signed=true` gives, which the dtype table was measured with, as `signed=false` of an integer \
     and a `dtype` other than the one `signed=true` gives do; it reads the dtype as not known and \
     so does not offer the call where the dtype of an argument, of what a window follows or of \
     what ends the expression in its context is needed (#258)";

/// What the walk and Polars say apart in the grid of the contexts.
fn known_of_the_contexts() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("form", "a scalar")
                .one_of("call", calls_python_takes_but_signed_true(&context_forms())),
            AFTER_A_SCALAR,
        )
        .saying_one_of(&[
            "the dtype of an argument of",
            "the dtype of the expression before `Expr.over` is not known",
            "whether the expression may end in its context is not known",
        ]),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    ["join_left > over.partition_by", "join_left > over.order_by"],
                )
                .one_of("call", calls_python_refuses(&context_forms())),
            REFUSED_FIRST_FOR_ANOTHER_CAUSE,
        )
        .saying("reinterpret requires exactly one of"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "aggregate > over.partition_by",
                        "having > over.partition_by",
                    ],
                )
                .is("form", "a scalar")
                .one_of("call", calls_python_refuses(&context_forms())),
            REFUSED_FIRST_FOR_ANOTHER_CAUSE,
        )
        .saying("reinterpret requires exactly one of"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives one value per row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
    ]);
    known
}

/// The contexts of a sort and of the order of a window, where Polars does not evaluate a key that
/// is a scalar.
const ORDER_KEYS: [&str; 6] = [
    "aggregate > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
    "select > over.order_by",
    "sort",
    "sort > over.order_by",
];

/// The labels of the literals whose class Polars falls back to is a float.
fn literals_of_a_float() -> Vec<String> {
    numeric_literals()
        .iter()
        .filter(|(_, written)| {
            literals::falls_back_to(written)
                .is_some_and(|class| axes::dtype_group_of_class(class) == "float")
        })
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// The labels of the calls between a literal and the call that give another call an operand with an
/// explicit dtype.
fn betweens_with_an_explicit_operand() -> [&'static str; 2] {
    [CLIP_WITH_AN_EXPLICIT_BOUND, POWER_WITH_AN_EXPLICIT_EXPONENT]
}

/// What the walk and Polars say apart in the grid of the literals without an explicit dtype.
fn known_of_the_numeric_literals() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", ORDER_KEYS)
                .is("dtype", "without an explicit dtype")
                .one_of("call", ["signed=true", "signed=false"]),
            "a key that is a scalar, as a literal is, is taken whole by Polars as the key of a \
             sort and as the key that orders a window, and is not evaluated, so that `signed` of a \
             literal without an explicit dtype, which Polars refuses at execution, is accepted \
             there, where the walk refuses it as it refuses it in every context: stricter by \
             design",
        )
        .saying("rule open-number-is-not-reinterpreted"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", ["aggregate > over.order_by", "join_left"])
                .is("between", "a cumulative sum"),
            "Polars accepts a key that is wholly a scalar, a literal that a cumulative sum \
             follows, as a join's left key and as the key that orders a window in an aggregation \
             of a group, where the walk refuses the cumulative sum with the tables' words for a \
             call that is not elementwise (#426)",
        )
        .saying_one_of(&[
            "window expression with non-elementwise",
            "all join key expressions must be elementwise",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("dtype", "without an explicit dtype")
                .is("between", "a fill with a numeric literal"),
            "a literal without an explicit dtype that is filled with another literal is the \
             supertype of the two, which Polars gives a dtype and the walk leaves not known, as it \
             leaves the dtype of such a literal beside another operand (#227)",
        )
        .saying("the dtype of the expression before `Expr.fill_null` is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("dtype", "without an explicit dtype")
                .is("between", "a sum with a numeric literal")
                .one_of("context", ORDER_KEYS),
            "a literal without an explicit dtype that is added to another literal is the supertype \
             of the two, which Polars gives a dtype and the walk leaves not known (#227), so that \
             it stops before the reinterpretation and does not reach the rule that refuses it, \
             where Polars does not evaluate the key and accepts it",
        )
        .saying("the dtype of the expression before `Expr.add` is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("dtype", "as its own dtype")
                .is("between", "a cast to Int64")
                .one_of("literal", literals_of_a_float()),
            "the walk does not say what a literal gives after a cast to a dtype other than its \
             own, as the tables take a literal as a column of its dtype and not as the scalar it \
             is (#258)",
        )
        .saying("the dtype of the expression before `Expr.reinterpret` is not known"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("dtype", "without an explicit dtype")
                .one_of("between", betweens_with_an_explicit_operand()),
            "Polars leaves the dtype of a literal without an explicit dtype unresolved through a \
             `clip` given a bound with an explicit dtype and through a `pow` given an exponent of \
             the dtype the literal falls back to, and refuses the call that follows at schema \
             resolution or execution, where the walk takes the literal as one with an explicit \
             dtype after them and does not refuse the call by the rule (#459)",
        )
        .saying("cannot reinterpret"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("context", "having > over.order_by")
                .is("dtype", "without an explicit dtype")
                .one_of("between", betweens_with_an_explicit_operand()),
            "Polars refuses a window in the predicate of a group whatever literal orders it, as \
             the values of the group are a list it cannot cast to a Boolean, and the walk refuses \
             it there by the rule having-gives-one-value; after a literal without an explicit \
             dtype whose dtype a `clip` given a bound with an explicit dtype or a `pow` given an \
             exponent with an explicit dtype leaves unresolved, it does not refuse the call by the \
             rule of the unresolved literals, the one refusal this grid counts of such a literal, \
             as it takes the literal as one with an explicit dtype after them (#459)",
        )
        .saying("cannot cast List type"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    ["join_left > over.partition_by", "join_left > over.order_by"],
                )
                .one_of("call", calls_python_refuses(&numeric_literal_forms())),
            REFUSED_FIRST_FOR_ANOTHER_CAUSE,
        )
        .saying("reinterpret requires exactly one of"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "join_left",
                        "join_left > condition.predicate",
                        "join_left > condition.value",
                    ],
                )
                .is("between", "a cumulative sum")
                .one_of("call", calls_python_refuses(&numeric_literal_forms())),
            REFUSED_FIRST_FOR_ANOTHER_CAUSE,
        )
        .saying("reinterpret requires exactly one of"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "aggregate > over.partition_by",
                        "having > over.partition_by",
                    ],
                )
                .one_of(
                    "between",
                    [
                        "a cumulative sum",
                        "its sum",
                        "its maximum",
                        "its first value",
                        "its absolute value, then its sum",
                        "its negation, then its greatest value",
                    ],
                )
                .one_of("call", calls_python_refuses(&numeric_literal_forms())),
            REFUSED_FIRST_FOR_ANOTHER_CAUSE,
        )
        .saying("reinterpret requires exactly one of"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    ["aggregate > over.order_by", "having > over.order_by"],
                )
                .is("between", "a cumulative sum")
                .one_of("call", calls_python_refuses(&numeric_literal_forms())),
            REFUSED_FIRST_FOR_ANOTHER_CAUSE,
        )
        .saying("reinterpret requires exactly one of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "call",
                calls_python_takes_but_signed_true(&numeric_literal_forms()),
            ),
            AFTER_A_SCALAR,
        )
        .saying_one_of(&[
            "the dtype of an argument of",
            "the dtype of the expression before `Expr.over` is not known",
            "whether the expression may end in its context is not known",
        ]),
    ]);
    known
}

#[test]
fn every_form_of_reinterpret_is_what_python_and_polars_say() {
    forms_grid().assert_agree(&known_of_the_forms(), 73_080);
}

#[test]
fn reinterpret_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known_of_the_contexts(), 8_940);
}

#[test]
fn a_literal_without_an_explicit_dtype_is_what_polars_says_before_reinterpret() {
    numeric_literals_grid().assert_agree(&known_of_the_numeric_literals(), 82_296);
}

#[test]
fn the_entry_and_the_rules_of_the_grids_are_in_the_catalogue() {
    assert!(
        dageist_catalog::entry(ID).is_some(),
        "{ID} is no entry of the catalogue"
    );
    for wanted in [EXACTLY_ONE, OPEN_NUMBER] {
        assert!(
            Rule::ALL.iter().any(|rule| rule.name() == wanted),
            "{wanted} is the name of no rule"
        );
    }
}
