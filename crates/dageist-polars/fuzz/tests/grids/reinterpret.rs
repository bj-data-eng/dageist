//! `Expr.reinterpret`, which reads the bits of a number as another number of the same width, held to
//! Python and Polars over three grids, both ways.
//!
//! Python takes `signed` and `dtype`, each by keyword, and refuses a call that gives neither or both
//! with a `ValueError` before Polars is asked, whatever it follows, the table and the engine; a
//! `signed` written as `None` is not given. A call that gives one of them is asked of Polars, which
//! plans the step: it takes a whole number, a float or a decimal and refuses every other dtype it
//! follows; `signed=true` gives an unsigned whole number as the signed one of its width and
//! `signed=false` a signed one as the unsigned one, and each leaves every other number as it is;
//! `dtype` takes the dtypes of the width of what it follows, and a decimal as `Int128` only. It
//! keeps the count of values and stands wherever an elementwise call stands. A number typed
//! without a dtype is refused by the walk's rule `open-number-is-not-reinterpreted`, where Polars
//! plans the step for a `dtype` and where the rows evaluate it for `signed`.
//!
//! What the grids cross, each in its own grid:
//!
//! - the forms: every column of the world as what the call follows, in each form (the column, one
//!   value of it, its first row and a literal of its class, where the editor types one in), with
//!   a call that gives neither, `signed` as true, as false and as none, each dtype a document
//!   writes alone, with `signed` as none and with `signed` as true and as false;
//! - the places: every place an expression stands, those of the tables, a window that does not
//!   join and one that does, and a pivot's aggregate, over a whole number, an unsigned one, a
//!   float of 16 and of 64 bits and a decimal, as the column and as one value of it, with `signed`
//!   and with each of four dtypes, and with a call that gives neither and one that gives both:
//!   `signed` and `dtype` are held to stand alike wherever they stand, and Python's refusal of the
//!   two calls to be the same at every place;
//! - the numbers typed without a dtype: each number a quick run keeps one of for each class Polars
//!   falls back to, typed without a dtype and typed with the one dtype that is its own, at every
//!   place except a pivot's aggregate, after what keeps the number open, among it a `clip` given a
//!   typed lower bound and a `pow` given a typed exponent, what settles it and what gives it a
//!   dtype, with `signed` as true and as false, with each of five dtypes, and with a call that
//!   gives neither and one that gives both.
//!
//! Every grid asks each engine Polars runs the rows with, the one it picks, the in-memory one and
//! the streaming one, on a table of three rows and, beside it, on a table of none, as the tables
//! count a combination. A cell is agreed on where the walk and Polars both allow it and the class
//! of the dtype the walk gives at the start and after each call, where it gives one and Polars
//! plans one, is the class Polars plans; or both refuse it; or the walk says it cannot tell and
//! Polars refuses it. The dtypes are compared even where the rows then fail. A call that gives
//! neither or both of its two parameters is agreed on only where the walk refuses it by the rule
//! that holds Python's refusal, and a number typed without a dtype that stays open is agreed on
//! only where the walk refuses it by the rule of the open numbers, so that no cell is refused for
//! another cause.
//!
//! What the axes leave out, and why, each on its axis:
//!
//! - the receivers a quick run keeps are every column whose class is a whole number, a float or a
//!   decimal, which the call reads one by one, and one column of each other kind;
//! - the dtypes a quick run keeps are every dtype of a number, each of which is a width the call
//!   reads, and one of each other kind of class, beside the lists the tables measure;
//! - a dtype of a decimal, an array, a struct, a binary, a categorical or an enum: a document holds
//!   no dtype word of one, so the call cannot be given it, and the decimals Polars refuses at the
//!   plan are for the Python oracle and not this axis;
//! - the units and zones of the moments and lengths of time beyond those the tables measure: each
//!   is refused alike, as no moment and no length of time is a number of a width;
//! - `signed` as a value that is no flag: a document holds a flag for a parameter that takes one,
//!   and Python refuses any other with a `TypeError`;
//! - `signed` written as none, alone and beside a dtype, at the places and over the numbers: the
//!   walk, the builder and the option table read it as a call that does not give `signed`, whatever
//!   the place and the number, and the grid of the forms holds it in a select;
//! - a field read from a struct that holds a number typed without a dtype, which is open in Polars
//!   too and is no call between the number and the reinterpretation: no grid crosses it before
//!   `reinterpret` (#459).

use dageist_catalog::allowed::Representative;
use dageist_editor::document::WalkRefusal;
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Scale, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{self, call, chain, column, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::lists;
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, df};
use serde_json::{Map, Value, json};

use super::rolling::{Form, Stand, given, known_unbuildable, select};

/// The entry the grids hold.
const ID: &str = "Expr.reinterpret";

/// The rule that holds Python's refusal of a call that gives neither `signed` nor `dtype`, or both.
const EXACTLY_ONE: &str = "reinterpret-takes-signed-or-a-dtype";

/// The rule that refuses a number typed without a dtype, which stays open.
const OPEN_NUMBER: &str = "open-number-is-not-reinterpreted";

/// How `signed` is written in a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signed {
    /// The parameter is not in the call.
    Absent,
    /// The parameter is written as none, which Python reads as not given.
    Null,
    /// The parameter is a flag.
    Flag(bool),
}

/// What a call of `reinterpret` is given: `signed` and the dtype, each or neither.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Given {
    signed: Signed,
    /// The word of the dtype the call is given, as a document writes it.
    dtype: Option<String>,
}

impl Given {
    /// Whether `signed` is given: a flag is, and none is not.
    const fn gives_signed(&self) -> bool {
        matches!(self.signed, Signed::Flag(_))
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
                arguments.insert("signed".to_owned(), json!({ "flag": null }));
            }
            Signed::Flag(set) => {
                arguments.insert("signed".to_owned(), doc::flag(set));
            }
        }
        if let Some(word) = &self.dtype {
            arguments.insert("dtype".to_owned(), doc::dtype(word));
        }
        arguments
    }
}

/// Whether a class is a number the call reads: a whole number, a float or a decimal.
fn is_a_number(class: Representative) -> bool {
    matches!(
        axes::kind_of_class(class),
        "signed whole number" | "unsigned whole number" | "float" | "decimal"
    )
}

/// The measured lists a dtype is given as, which have a line in the tables, beside the list of
/// lists a document writes and the tables have no class of.
const MEASURED_LISTS: [&str; 3] = ["List(Int64)", "List(String)", "List(List(Int64))"];

/// What a quick run keeps one dtype of: each number its own, each list the tables measure its own,
/// and one of each other kind of class, a list of one by the kind of its element.
fn kind_of_target(label: &str) -> String {
    if MEASURED_LISTS.contains(&label) {
        return label.to_owned();
    }
    if let Some(inner) = label
        .strip_prefix("List(")
        .and_then(|inner| inner.strip_suffix(')'))
    {
        let kind = Representative::from_name(inner).map_or("none", axes::kind_of_run);
        return format!("a list of {kind}");
    }
    match Representative::from_name(label) {
        Some(class) if is_a_number(class) => label.to_owned(),
        Some(class) => axes::kind_of_run(class).to_owned(),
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
         Polars refuses at the plan are for the Python oracle, not this axis",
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

/// Every form of a call: neither parameter, `signed` as none, true and false, and each dtype alone,
/// beside `signed` as none, as true and as false, as an axis named `name`.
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
                signed: Signed::Flag(true),
                dtype: None,
            },
        )
        .with(
            "signed=false",
            Given {
                signed: Signed::Flag(false),
                dtype: None,
            },
        );
    for (label, word) in targets().iter() {
        for (prefix, signed) in [
            ("", Signed::Absent),
            ("signed=None, ", Signed::Null),
            ("signed=true, ", Signed::Flag(true)),
            ("signed=false, ", Signed::Flag(false)),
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
        "no moment and no length of time is a number of a width, so each unit and zone is refused \
         alike as the dtype the call is given, and as the dtype it follows",
    )
    .leave_out(
        "signed as a value that is no flag",
        "a document holds a flag for a parameter that takes one, and Python refuses any other with \
         a TypeError before Polars is asked",
    )
    .one_of_each(
        Scale::of_run(),
        "form of a call and dtype it is given: each number its own, each list the tables measure \
         its own and one of each other kind of class",
        |label, given| {
            let shape = format!("{:?} {}", given.signed, given.dtype.is_some());
            let target = label
                .rsplit("dtype=")
                .next()
                .filter(|_| given.dtype.is_some());
            (shape, target.map(kind_of_target))
        },
    )
}

/// The engines the rows are run in: the one Polars picks for the plan, and each of the two.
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

/// What a call follows: a column in a form, or a number typed in.
#[derive(Debug, Clone)]
enum Start {
    /// A column of the world, as `Form` gives it.
    Column(Column, Form),
    /// A number typed in, given the dtype `word` where it has one.
    Number(Written, Option<&'static str>),
}

impl Start {
    /// The column of the world the table of the cell holds, which a pivot reads the values of.
    fn column(&self) -> Column {
        match self {
            Self::Column(column, _) => column.clone(),
            Self::Number(..) => World::get().column("Int64").clone(),
        }
    }

    /// Whether the number is typed without a dtype.
    const fn is_open(&self) -> bool {
        matches!(self, Self::Number(_, None))
    }
}

/// What a cell asks: one call of `reinterpret` after a start, at a place.
#[derive(Debug, Clone)]
struct Spec {
    start: Start,
    /// The links between the start and the call.
    between: Vec<Value>,
    call: Given,
    stand: Stand,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (start, mut links) = match &spec.start {
        Start::Column(held, form) => given(held, *form, spec.stand, "as the receiver")?,
        Start::Number(number, word) => (number.call(*word), Vec::new()),
    };
    links.extend(spec.between.iter().cloned());
    links.push(call(ID, Value::Object(spec.call.arguments())));
    Ok(chain(start, links))
}

/// The case of the cell: the expression at its place, on the table of the column it reads.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let receiver = spec.start.column();
    let working = World::get().of(&[receiver.label.as_str()]);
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

/// Whether the walk refused by the rule of the numbers typed without a dtype.
fn refused_by_the_open_number_rule(refusal: &WalkRefusal) -> bool {
    matches!(refusal.refusal().source(), RefusalSource::Rule(rule) if rule.name() == OPEN_NUMBER)
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Rows)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    start: Option<Start>,
    between: Vec<Value>,
    /// Whether the links between the start and the call keep the number open.
    keeps_open: bool,
    call: Option<Given>,
    stand: Option<Stand>,
    engine: Option<Engine>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            start: self.start.clone().ok_or("no start")?,
            between: self.between.clone(),
            call: self.call.clone().ok_or("no call")?,
            stand: self.stand.unwrap_or_else(select),
        })
    }
}

/// The judgement of a cell: the walk and Polars each say allow or refuse, and where both allow it,
/// the class of the dtype the walk gives at the start and after each call, where it gives one and
/// Polars plans one, is held to the class Polars plans. A call Python refuses is held to the rule
/// that says so, and a number that stays open to the rule of the open numbers.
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
        .is_ok_and(|spec| spec.start.is_open() && point.keeps_open)
    {
        question.walk_counts = refused_by_the_open_number_rule;
    }
    question.judge(spec.and_then(|spec| case_of(&spec)))
}

/// Why the grid of the forms stands in a select only.
const SELECT_ONLY_FORMS: &str = "every form of the call is crossed in a select only: the grid of \
     the places crosses `signed` as true and as false, four dtypes, a call that gives neither and \
     one that gives both at every place over five receivers, and the grid of the numbers crosses \
     `signed` as true and as false, five dtypes and the same two calls at every place but a \
     pivot's aggregate over numbers typed in, and a place does not read what a call is given \
     differently, except that Polars may not evaluate a call there";

/// The columns that stand as what a call follows, as an axis named `receiver`, each in the forms
/// of a column: a quick run keeps every column whose class is a number and one of each other kind.
fn receivers() -> Choices<(Column, Form)> {
    let mut axis = Choices::new("receiver");
    for (label, held) in World::get().columns("receiver").iter() {
        for (form_label, form) in [
            ("a column", Form::Column),
            ("one value", Form::OneValue),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
        ] {
            let name = format!("{label} {form_label}");
            let typed_in = match form {
                Form::Literal => held.class.and_then(literals::one_of).is_some(),
                _ => true,
            };
            axis = if typed_in {
                axis.with(name, (held.clone(), form))
            } else {
                axis.leave_out(
                    name,
                    "the editor types in no literal of a list, an array or a struct, nor of a \
                     class whose dtype a document cannot write, or the tables have no class of",
                )
            };
        }
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis.one_of_each(
        Scale::of_run(),
        "form of a column and kind of column: every column whose class is a whole number, a float \
         or a decimal, and one column of each other kind of class or dtype with no class",
        |label, (held, form)| {
            if held.class.is_some_and(is_a_number) {
                label.to_owned()
            } else {
                format!("{} {form:?}", held.kind())
            }
        },
    )
}

/// The grid of every kind of column as what the call follows, in every form of the column and of
/// the call, in each engine.
fn forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("reinterpret-forms")
        .axis(Stand::select_only(SELECT_ONLY_FORMS), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(receivers(), |point, (held, form)| {
            point.start = Some(Start::Column(held.clone(), *form));
        })
        .axis(forms("call"), |point, call| point.call = Some(call.clone()))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The columns of the places grid: a whole number, an unsigned one, a float of 64 and of 16 bits
/// and a decimal, each width and each kind of number the call reads differently.
const PLACE_RECEIVERS: [&str; 5] = ["Int64", "UInt64", "Float64", "Float16", "Decimal(10, 2)"];

/// The receivers of the grid of the places, as an axis named `receiver`.
fn place_receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for (label, held) in World::get().columns("receiver").iter() {
        axis = if PLACE_RECEIVERS.contains(&label) {
            axis.with(label, held.clone())
        } else if held.class.is_some_and(is_a_number) {
            axis.leave_out(
                label,
                "the call reads a number by its width and its kind, and the five columns crossed \
                 hold each width of a whole number and of a float that differs in place; the grid of \
                 the forms crosses every number as a column, one value, a first row and a literal",
            )
        } else {
            axis.leave_out(
                label,
                "no column that is no number is read differently at a place: Polars refuses each at \
                 the plan whatever the place is, which the grid of the forms holds",
            )
        };
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// Why a `signed` written as none is left out of the axes of the places and of the numbers.
const SIGNED_AS_NONE: &str = "a `signed` written as none is a document of its own, an argument \
     that is a flag not set; the walk's rule, the builder and the option table, whose word for it \
     is the parameter's default, read it as a call that does not give `signed`, whatever the place \
     and the number, and the grid of the forms holds it, alone and beside every dtype, in a select \
     over every column";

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
            signed: Signed::Flag(true),
            dtype: Some("Int64".to_owned()),
        },
    )
}

/// The forms of the call the places are crossed with: `signed` true and false, and four dtypes, two
/// of 64 bits that a whole number and a float give each other, one of 16 bits and the widest, and
/// the two calls Python refuses.
fn place_forms() -> Choices<Given> {
    let mut axis = Choices::new("call");
    for (label, signed) in [("signed=true", true), ("signed=false", false)] {
        axis = axis.with(
            label,
            Given {
                signed: Signed::Flag(signed),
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
        .leave_out("signed as none", SIGNED_AS_NONE)
        .leave_out(
            "every other dtype",
            "the grid of the forms crosses every dtype in a select; a place does not read a dtype \
             differently, except that Polars may not evaluate a call there",
        )
}

/// The grid of every place, over the receivers `place_receivers` names, as a column and as one
/// value of it, for `signed` and four dtypes, in each engine.
fn places_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("reinterpret-places")
        .axis(Stand::axis("place"), |point, stand| {
            point.stand = Some(*stand);
        })
        .axis(place_receivers(), |point, held| {
            point.start = Some(Start::Column(held.clone(), Form::Column));
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("one value", Form::OneValue)],
            )
            .leave_out(
                "the first row and a literal",
                "they give the count the column gives, or one value: the grid of the forms crosses \
                 every form in a select",
            ),
            |point, form| {
                if let Some(Start::Column(_, held_form)) = &mut point.start {
                    *held_form = *form;
                }
            },
        )
        .axis(place_forms(), |point, call| point.call = Some(call.clone()))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The label of the choice of a `clip` given a typed lower bound.
const CLIP_WITH_A_TYPED_BOUND: &str = "a clip given a typed lower bound";

/// The label of the choice of a `pow` given a typed exponent.
const POWER_WITH_A_TYPED_EXPONENT: &str = "a power given a typed exponent";

/// What stands between a number typed in and the call.
#[derive(Debug, Clone, Copy)]
enum Between {
    Nothing,
    Absolute,
    Negated,
    SumWithNumber,
    Running,
    FilledWithNumber,
    CastToInt64,
    Summed,
    Greatest,
    First,
    AbsoluteThenSummed,
    NegatedThenGreatest,
    ClippedWithATypedBound,
    PoweredWithATypedExponent,
}

impl Between {
    /// The links of the choice, where `word` is the dtype the number of the cell falls back to,
    /// which a typed operand of a call is given.
    fn links(self, word: &str) -> Vec<Value> {
        let abs = || call("Expr.abs", json!({}));
        match self {
            Self::Nothing => Vec::new(),
            Self::Absolute => vec![abs()],
            Self::Negated => vec![call("Expr.neg", json!({}))],
            Self::SumWithNumber => vec![call(
                "Expr.add",
                json!({ "other": Written::Integer(1).expression(None) }),
            )],
            Self::Running => vec![call("Expr.cum_sum", json!({}))],
            Self::FilledWithNumber => vec![call(
                "Expr.fill_null",
                json!({ "value": Written::Integer(0).expression(None) }),
            )],
            Self::CastToInt64 => vec![call("Expr.cast", json!({ "dtype": doc::dtype("Int64") }))],
            Self::Summed => vec![call("Expr.sum", json!({}))],
            Self::Greatest => vec![call("Expr.max", json!({}))],
            Self::First => vec![call("Expr.first", json!({}))],
            Self::AbsoluteThenSummed => vec![abs(), call("Expr.sum", json!({}))],
            Self::NegatedThenGreatest => {
                vec![call("Expr.neg", json!({})), call("Expr.max", json!({}))]
            }
            Self::ClippedWithATypedBound => vec![call(
                "Expr.clip",
                json!({ "lower_bound": Written::Integer(0).expression(Some(word)) }),
            )],
            Self::PoweredWithATypedExponent => vec![call(
                "Expr.pow",
                json!({ "exponent": Written::Integer(1).expression(Some(word)) }),
            )],
        }
    }

    /// Whether the number stays open through the calls: the calls that keep it as it is, and an
    /// aggregate after a call that kept it, which settles only the number it directly follows.
    const fn keeps_open(self) -> bool {
        matches!(
            self,
            Self::Nothing
                | Self::Absolute
                | Self::Negated
                | Self::SumWithNumber
                | Self::AbsoluteThenSummed
                | Self::NegatedThenGreatest
                | Self::ClippedWithATypedBound
                | Self::PoweredWithATypedExponent
        )
    }
}

/// What stands between a number typed in and the call: the calls that keep it open, among them a
/// `clip` given a typed lower bound and a `pow` given a typed exponent, an aggregate directly after
/// the number and after a call that keeps it open, and the calls that give it a dtype.
fn betweens() -> Choices<Between> {
    Choices::of(
        "between",
        [
            ("nothing", Between::Nothing),
            ("its absolute value", Between::Absolute),
            ("its negation", Between::Negated),
            ("a sum with a number typed in", Between::SumWithNumber),
            ("a running sum", Between::Running),
            ("a fill with a number typed in", Between::FilledWithNumber),
            ("a cast to Int64", Between::CastToInt64),
            ("its sum", Between::Summed),
            ("its greatest value", Between::Greatest),
            ("its first value", Between::First),
            (
                "its absolute value, then its sum",
                Between::AbsoluteThenSummed,
            ),
            (
                "its negation, then its greatest value",
                Between::NegatedThenGreatest,
            ),
            (CLIP_WITH_A_TYPED_BOUND, Between::ClippedWithATypedBound),
            (
                POWER_WITH_A_TYPED_EXPONENT,
                Between::PoweredWithATypedExponent,
            ),
        ],
    )
    .leave_out(
        "a field read from a struct that holds the number",
        "a field read from a struct that holds the number is open in Polars too and is no call \
         between the number and the reinterpretation; no grid crosses it before `reinterpret` \
         (#459)",
    )
}

/// The numbers typed in, as an axis named `number`: a quick run keeps one of each class Polars
/// falls back to where the number has no dtype.
fn numbers() -> Choices<Written> {
    literals::edge_integers()
        .and(literals::edge_floats())
        .named("number")
        .one_of_each(
            Scale::of_run(),
            "class Polars falls back to for a number typed without a dtype: a whole number that fits \
             32 bits, one that does not and a number with a fraction",
            |_, written| literals::falls_back_to(written).map(Representative::name),
        )
}

/// The calls the numbers are crossed with: `signed` true and false, and five dtypes, the two of 32
/// bits a number typed without a dtype is read as, and the three of 64 bits, and the two calls
/// Python refuses.
fn number_forms() -> Choices<Given> {
    let mut axis = Choices::new("call");
    for (label, signed) in [("signed=true", true), ("signed=false", false)] {
        axis = axis.with(
            label,
            Given {
                signed: Signed::Flag(signed),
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
        .leave_out("signed as none", SIGNED_AS_NONE)
        .leave_out(
            "every other dtype",
            "the dtype a number typed without a dtype is read as decides the refusal, not the \
             dtype the call is given, which the grid of the forms crosses in a select, among its \
             forms of a literal typed in",
        )
}

/// The grid of the numbers typed in, with a dtype and without, at every place but a pivot's
/// aggregate, after what stands between them and the call, in each engine.
fn numbers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("reinterpret-open-numbers")
        .axis(
            Stand::axis("place").keep_unless(|_, stand| {
                (*stand == Stand::PivotAggregate).then(|| {
                    "a pivot's aggregate is evaluated on the values of each group, which a number \
                     typed in does not read; the grid of the places crosses it over columns"
                        .to_owned()
                })
            }),
            |point, stand| point.stand = Some(*stand),
        )
        .axis(numbers(), |point, number| {
            point.start = Some(Start::Number(number.clone(), None));
        })
        .axis(
            Choices::of(
                "dtype",
                [("without a dtype", false), ("as its own dtype", true)],
            ),
            |point, typed| {
                if let Some(Start::Number(number, word)) = &mut point.start {
                    *word = typed.then_some(match number {
                        Written::Float(_) => "Float64",
                        _ => "Int64",
                    });
                }
            },
        )
        .axis(betweens(), |point, between| {
            let Some(Start::Number(number, _)) = &point.start else {
                unreachable!("the axis of the numbers is applied before the axis of what follows");
            };
            let word = literals::falls_back_to(number)
                .map(Representative::name)
                .expect(
                    "a number of the axis falls back to a class: it is whole or has a fraction",
                );
            point.between = between.links(word);
            point.keeps_open = between.keeps_open();
        })
        .axis(number_forms(), |point, call| {
            point.call = Some(call.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The cells no grid can build, and what the walk and Polars say apart.
fn known() -> Vec<Known<Kind>> {
    known_unbuildable()
}

#[test]
fn every_form_of_reinterpret_is_what_python_and_polars_say() {
    forms_grid().assert_agree(&known(), 1);
}

#[test]
fn reinterpret_is_what_polars_says_in_every_place() {
    places_grid().assert_agree(&known(), 1);
}

#[test]
fn a_number_typed_without_a_dtype_is_what_polars_says_before_reinterpret() {
    numbers_grid().assert_agree(&known(), 1);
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
