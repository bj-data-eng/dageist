//! The grids of this file hold the two checks of a constant body of `Expr.list.agg`,
//! `Expr.arr.agg` and `Expr.arr.eval` with `as_list` against the plans of a step. Each body is
//! built into a `select` of the call followed by another, where Polars simplifies the body twice,
//! as it does in a group. The check of the engine then says
//! whether the plan that Polars converts the step to, or that plan optimized, evaluates a body
//! once for each element. No plan is executed, so no body is evaluated and no grid holds a cell
//! back.
//!
//! The judge of the body as it is written must refuse each body that one of these plans
//! evaluates by element. A judge that refuses a body which each plan evaluates for each sub-list
//! is stricter, which the grids count, and the grid of the usual bodies names by its cause.
//!
//! What the grids cross:
//!
//! - the inner dtype: the list of every column of the world;
//! - the literals: every value of every value type at its edges, with each dtype word and with
//!   none;
//! - the comparisons, `eq_missing`, `ne_missing` and `is_between`, the literal on each side and in
//!   each position;
//! - what a literal is compared with: the elements, counts of them and of their nulls made each way
//!   that Polars makes one, and values that are no count;
//! - each catalogued method of an expression between the elements, a count and a comparison;
//! - each catalogued method after a literal and after an aggregation, with arguments that
//!   aggregate, count the rows or are literals;
//! - the place: the body of the call of the step, and of the same call in a body;
//! - the entry: each method whose body the rule of a constant body judges.
//!
//! A test beside the grids also counts the rows of a few bodies in a plain `select`, which holds
//! the check to what Polars evaluates.
//!
//! What the axes leave out is named on each.

use dageist_catalog::{Applies, Entry, may_be_constant, refuses_a_constant_body};
use dageist_editor::document::{Document, Step};
use dageist_engine_contract::{Expression, Root, TimeZonePolicy, Value as CallValue};
use dageist_fuzz::grid::{self, Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars::{
    converted_plan_evaluates_a_body_for_each_element, evaluates_a_body_for_each_element,
};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{self, call, expression_from, many, then};
use dageist_polars_fuzz::literals::{self, Literal, Written};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::world::{Column, World};
use polars::lazy::dsl::EvalVariant;
use polars::prelude::{DataFrame, Engine};
use serde_json::{Value, json};

use super::array_bodies::{Arrays, table_of as table_of_arrays};
use super::list_bodies::{Lists, col_root, table_of};

/// The width of the arrays of these grids: that of [`Arrays::Elements`].
const WIDTH: usize = 3;

/// What the check of the plan and the judge say of a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// The plan evaluates the body for each sub-list and the judge allows it.
    EachSubList,
    /// The plan evaluates the body by element and the judge refuses it.
    BothConstant,
    /// The judge refuses a body that the plan evaluates for each sub-list.
    Stricter,
    /// [`Kind::Stricter`] of a usual body, which a line names by its cause.
    StricterOfAUsualBody,
    /// The judge allows a body that the converted plan evaluates by element.
    Missed,
    /// The judge allows a body that the plan evaluates by element once it is optimized, and not
    /// as it is converted.
    MissedOnceOptimized,
    /// Polars refuses the step, or the document holds no such step.
    Refused,
    /// Polars panics as it converts the step.
    Panicked,
}

impl grid::Kind for Kind {
    const ALL: &'static [Self] = &[
        Self::EachSubList,
        Self::BothConstant,
        Self::Stricter,
        Self::StricterOfAUsualBody,
        Self::Missed,
        Self::MissedOnceOptimized,
        Self::Refused,
        Self::Panicked,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::EachSubList => "for each sub-list",
            Self::BothConstant => "by element and refused by the judge",
            Self::Stricter => "refused by the judge alone",
            Self::StricterOfAUsualBody => "a usual body refused by the judge alone",
            Self::Missed => "by element and allowed by the judge",
            Self::MissedOnceOptimized => "by element once optimized and allowed by the judge",
            Self::Refused => "Polars refuses",
            Self::Panicked => "Polars panicked",
        }
    }

    fn is_agreed(self) -> bool {
        !matches!(
            self,
            Self::StricterOfAUsualBody | Self::Missed | Self::MissedOnceOptimized | Self::Panicked
        )
    }

    fn is_judged(self) -> bool {
        !matches!(self, Self::Refused)
    }
}

/// An outcome, with what the panic said of one.
#[derive(Clone)]
struct Outcome(Kind, String);

impl grid::Outcome for Outcome {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

/// The method that holds a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Holding {
    #[default]
    ListAgg,
    ArrAgg,
    ArrEvalAsList,
}

impl Holding {
    const ALL: [(&'static str, Self); 3] = [
        ("list.agg", Self::ListAgg),
        ("arr.agg", Self::ArrAgg),
        ("arr.eval as_list", Self::ArrEvalAsList),
    ];

    /// The call of the method on the body `held`.
    fn of(self, held: Value) -> Value {
        match self {
            Self::ListAgg => call("Expr.list.agg", json!({ "expr": held })),
            Self::ArrAgg => call("Expr.arr.agg", json!({ "expr": held })),
            Self::ArrEvalAsList => call(
                "Expr.arr.eval",
                json!({ "expr": held, "as_list": { "boolean": true } }),
            ),
        }
    }

    /// The table of the helpers and the column `l` of the values of `inner` that the method takes.
    fn table(self, inner: &Column) -> DataFrame {
        match self {
            Self::ListAgg => table_of(inner, Lists::Elements),
            Self::ArrAgg | Self::ArrEvalAsList => table_of_arrays(inner, Arrays::Elements),
        }
    }
}

fn entries() -> Choices<Holding> {
    Choices::of("entry", Holding::ALL)
}

/// The variants of the bodies that the engine checks in a plan.
const CHECKED: [EvalVariant; 3] = [
    EvalVariant::ListAgg,
    EvalVariant::ArrayAgg,
    EvalVariant::Array { as_list: true },
];

/// Whether the judge refuses a body of one of these methods in `expression`, at any depth, as the
/// walk and the engine ask it of each.
fn the_judge_refuses(expression: &Expression) -> bool {
    let root = match expression.root() {
        Root::Call(call) => Some(call),
        _ => None,
    };
    root.into_iter().chain(expression.methods()).any(|call| {
        call.arguments().iter().any(|argument| {
            let mut held = Vec::new();
            expressions(argument.value(), &mut held);
            held.into_iter().any(|body| {
                refuses_a_constant_body(call) && may_be_constant(body) || the_judge_refuses(body)
            })
        })
    })
}

/// The expressions that `value` holds, alone or in a list.
fn expressions<'a>(value: &'a CallValue, found: &mut Vec<&'a Expression>) {
    match value {
        CallValue::Expression(expression) => found.push(expression),
        CallValue::List(items) => items.iter().for_each(|item| expressions(item, found)),
        _ => {}
    }
}

/// The one expression that `step` selects.
fn selected(step: &Step) -> Option<&Expression> {
    let Some(CallValue::List(items)) = step.call().argument("exprs") else {
        return None;
    };
    match items.first()? {
        CallValue::Expression(expression) => Some(expression),
        _ => None,
    }
}

fn element() -> Value {
    call("polars.element", json!({}))
}

fn elements(methods: Vec<Value>) -> Value {
    expression_from(element(), methods)
}

/// Where a body stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    /// The body of the method of the step.
    #[default]
    Alone,
    /// The body of the same method over the elements imploded, in the body of the one of the
    /// step.
    InABody,
}

impl Place {
    const ALL: [(&'static str, Self); 2] = [("alone", Self::Alone), ("in a body", Self::InABody)];

    fn of(self, holding: Holding, held: Value) -> Value {
        match self {
            Self::Alone => held,
            Self::InABody => {
                let mut methods = vec![call("Expr.implode", json!({}))];
                if holding != Holding::ListAgg {
                    let width = json!({ "integer": WIDTH });
                    methods.push(call("Expr.list.to_array", json!({ "width": width })));
                }
                methods.push(holding.of(held));
                elements(methods)
            }
        }
    }
}

/// What the plan and the judge say of the body `held` after a list or an array of the values of
/// `inner`, as `holding` takes it.
fn judged(holding: Holding, inner: &Column, held: Value) -> Outcome {
    let expression = expression_from(
        col_root("l"),
        vec![holding.of(held), call("Expr.is_null", json!({}))],
    );
    let text = doc::document(vec![doc::step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )]);
    let Ok(document) = Document::read(&text, TimeZonePolicy::Validate) else {
        return Outcome(Kind::Refused, String::new());
    };
    let step = &document.steps()[0];
    let constant = selected(step).is_some_and(the_judge_refuses);
    let table = holding.table(inner);
    let connected = |_: &str| None;
    let asked = panics::watch(|| {
        let frame = ask::plan_of_step(step, &table, Connected::tables(&connected))?;
        let by_element = evaluates_a_body_for_each_element(&frame, &CHECKED)
            .map_err(|error| error.to_string())?;
        // Whether the converted plan, or only an optimized one, holds a body that the judge
        // allows.
        let converted = by_element
            && !constant
            && converted_plan_evaluates_a_body_for_each_element(&frame, &CHECKED)
                .map_err(|error| error.to_string())?;
        Ok::<_, String>((by_element, converted))
    });
    let kind = match asked {
        Err(panic) => return Outcome(Kind::Panicked, format!("Polars panicked: {panic:?}")),
        Ok(Err(_)) => Kind::Refused,
        Ok(Ok((by_element, converted))) => match (constant, by_element) {
            (false, false) => Kind::EachSubList,
            (true, true) => Kind::BothConstant,
            (true, false) => Kind::Stricter,
            (false, true) if converted => Kind::Missed,
            (false, true) => Kind::MissedOnceOptimized,
        },
    };
    let said = if matches!(kind, Kind::Missed | Kind::MissedOnceOptimized) {
        "the judge allows it".to_owned()
    } else {
        String::new()
    };
    Outcome(kind, said)
}

/// What the judge of a grid gives for a cell: no worker judges it, as no worker says whether a
/// plan evaluates a body by element.
fn given(outcome: Outcome) -> Judged<Outcome> {
    Judged::new(outcome).second_judge(parity::unwired())
}

/// The cell of a comparison of a value of the elements with a literal.
#[derive(Default, Clone)]
struct Point {
    inner: Option<Column>,
    value: Option<Value>,
    literal: Literal2,
    form: Option<Form>,
    place: Place,
    holding: Holding,
}

/// The value and the dtype word of a literal.
#[derive(Default, Clone)]
struct Literal2 {
    value: Option<Written>,
    word: Option<String>,
}

impl Literal2 {
    fn expression(&self) -> Result<Value, String> {
        self.value
            .as_ref()
            .map(|value| value.expression(self.word.as_deref()))
            .ok_or_else(|| "no value".to_owned())
    }
}

/// How a value `V` and a literal `L` stand beside each other.
#[derive(Debug, Clone, Copy)]
enum Form {
    /// `V.method(L)`.
    ValueFirst(&'static str),
    /// `L.method(V)`.
    LiteralFirst(&'static str),
    /// `V.is_between(L, L)`.
    ValueBetween,
    /// `L.is_between(L, V)`.
    LiteralBetweenLiteralAndValue,
    /// `L.is_between(V, L)`.
    LiteralBetweenValueAndLiteral,
    /// `L.is_between(V, V)`.
    LiteralBetweenValues,
}

/// The comparisons of two expressions.
const COMPARISONS: [&str; 8] = [
    "Expr.eq",
    "Expr.ne",
    "Expr.lt",
    "Expr.le",
    "Expr.gt",
    "Expr.ge",
    "Expr.eq_missing",
    "Expr.ne_missing",
];

fn between(low: &Value, high: &Value) -> Value {
    call(
        "Expr.is_between",
        json!({ "lower_bound": low, "upper_bound": high }),
    )
}

impl Form {
    fn body(self, value: &Value, literal: &Value) -> Value {
        match self {
            Self::ValueFirst(method) => then(
                value.clone(),
                vec![call(method, json!({ "other": literal }))],
            ),
            Self::LiteralFirst(method) => then(
                literal.clone(),
                vec![call(method, json!({ "other": value }))],
            ),
            Self::ValueBetween => then(value.clone(), vec![between(literal, literal)]),
            Self::LiteralBetweenLiteralAndValue => {
                then(literal.clone(), vec![between(literal, value)])
            }
            Self::LiteralBetweenValueAndLiteral => {
                then(literal.clone(), vec![between(value, literal)])
            }
            Self::LiteralBetweenValues => then(literal.clone(), vec![between(value, value)]),
        }
    }
}

/// Every comparison with the literal on each side, and `is_between` in each position.
fn forms() -> Vec<(String, Form)> {
    let mut forms: Vec<(String, Form)> = Vec::new();
    for method in COMPARISONS {
        let word = method.trim_start_matches("Expr.");
        forms.push((format!("V {word} L"), Form::ValueFirst(method)));
        forms.push((format!("L {word} V"), Form::LiteralFirst(method)));
    }
    forms.extend([
        ("V is_between(L, L)".to_owned(), Form::ValueBetween),
        (
            "L is_between(L, V)".to_owned(),
            Form::LiteralBetweenLiteralAndValue,
        ),
        (
            "L is_between(V, L)".to_owned(),
            Form::LiteralBetweenValueAndLiteral,
        ),
        ("L is_between(V, V)".to_owned(), Form::LiteralBetweenValues),
    ]);
    forms
}

fn inners() -> Choices<Column> {
    World::get().columns("inner dtype")
}

fn point_judged(point: &Point) -> Outcome {
    let cell = || {
        let inner = point.inner.as_ref()?;
        let form = point.form?;
        let value = point.value.as_ref()?;
        let literal = point.literal.expression().ok()?;
        let body = point.place.of(point.holding, form.body(value, &literal));
        Some((inner, body))
    };
    match cell() {
        Some((inner, body)) => judged(point.holding, inner, body),
        None => Outcome(Kind::Refused, String::new()),
    }
}

/// The literal of each value with each dtype word, crossed with the first element, which has the
/// inner dtype of the list.
fn literals_grid() -> Verdicts<Outcome> {
    let first = elements(vec![call("Expr.first", json!({}))]);
    Grid::<Point>::new("list-body-plan-literals")
        .axis(entries(), |point, holding| point.holding = *holding)
        .axis(inners(), |point, inner| point.inner = Some(inner.clone()))
        .axis(literals::every_value(), |point, value| {
            point.literal.value = Some(value.clone());
        })
        .axis(literals::dtype_words(), |point, word| {
            point.literal.word.clone_from(word);
        })
        .axis(
            Choices::of(
                "form",
                [
                    ("V ge L", Form::ValueFirst("Expr.ge")),
                    ("L ge V", Form::LiteralFirst("Expr.ge")),
                    ("V eq L", Form::ValueFirst("Expr.eq")),
                    ("V eq_missing L", Form::ValueFirst("Expr.eq_missing")),
                    ("L ne_missing V", Form::LiteralFirst("Expr.ne_missing")),
                    ("V is_between(L, L)", Form::ValueBetween),
                    ("L is_between(L, V)", Form::LiteralBetweenLiteralAndValue),
                    ("L is_between(V, L)", Form::LiteralBetweenValueAndLiteral),
                ],
            )
            .leave_out(
                "the other comparisons",
                "the grid of the values crosses every comparison, with each on both sides",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(move |point| {
            let mut point = point.clone();
            point.value = Some(first.clone());
            given(point_judged(&point))
        })
}

/// What a literal is compared with: counts of the elements and of their nulls, each way that
/// Polars makes one, and values that are no count.
fn compared_values() -> Vec<(&'static str, Value)> {
    let of =
        |methods: &[&str]| elements(methods.iter().map(|name| call(name, json!({}))).collect());
    let one = |methods: Vec<Value>| {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            methods,
        )
    };
    vec![
        ("len", of(&["Expr.len"])),
        ("null_count", of(&["Expr.null_count"])),
        ("is_null.sum", of(&["Expr.is_null", "Expr.sum"])),
        ("is_not_null.sum", of(&["Expr.is_not_null", "Expr.sum"])),
        (
            "eq_missing(None).sum",
            elements(vec![
                call("Expr.eq_missing", json!({ "other": literal_null() })),
                call("Expr.sum", json!({})),
            ]),
        ),
        (
            "lit(1).is_null.sum",
            one(vec![
                call("Expr.is_null", json!({})),
                call("Expr.sum", json!({})),
            ]),
        ),
        (
            "pl.len",
            expression_from(call("polars.len", json!({})), Vec::new()),
        ),
        ("min", of(&["Expr.min"])),
        ("max", of(&["Expr.max"])),
        ("sum", of(&["Expr.sum"])),
        ("mean", of(&["Expr.mean"])),
        ("first", of(&["Expr.first"])),
        ("count", of(&["Expr.count"])),
        ("element", of(&[])),
        ("is_null", of(&["Expr.is_null"])),
    ]
}

fn literal_null() -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    )
}

/// The dtype words that the grid of the values gives a literal.
const WORDS_OF_A_COUNT: [&str; 13] = [
    "none",
    "Int8",
    "Int64",
    "UInt32",
    "UInt64",
    "UInt128",
    "Float64",
    "Boolean",
    "Null",
    "Date",
    "Datetime(us)",
    "Duration(us)",
    "Decimal",
];

/// Each value compared with each literal, over lists of `Int64`, each comparison on both sides.
fn values_grid() -> Verdicts<Outcome> {
    let words = literals::dtype_words().keep_unless(|label, _| {
        (!WORDS_OF_A_COUNT.contains(&label))
            .then(|| "the grid of the literals crosses each dtype word".to_owned())
    });
    let integers = World::get().columns("inner dtype").keep_unless(|label, _| {
        (label != "Int64").then(|| "a count has the same dtype over each inner dtype".to_owned())
    });
    Grid::<Point>::new("list-body-plan-values")
        .axis(entries(), |point, holding| point.holding = *holding)
        .axis(integers, |point, inner| point.inner = Some(inner.clone()))
        .axis(
            Choices::of("compared", compared_values()),
            |point, value| {
                point.value = Some(value.clone());
            },
        )
        .axis(literals::every_value(), |point, value| {
            point.literal.value = Some(value.clone());
        })
        .axis(words, |point, word| point.literal.word.clone_from(word))
        .axis(Choices::of("form", forms()), |point, form| {
            point.form = Some(*form);
        })
        .axis(Choices::of("place", Place::ALL), |point, place| {
            point.place = *place;
        })
        .judge(|point| given(point_judged(point)))
}

/// The literals that stand as a receiver and as a bound of `is_between`.
fn bounds() -> Vec<(String, Value)> {
    let of = |value: Written, word: Option<&str>| (value.label_as(word), value.expression(word));
    vec![
        of(Written::Integer(0), None),
        of(Written::Integer(-1), None),
        of(Written::Integer(200), None),
        of(Written::Integer(-200), None),
        of(Written::Integer(5_000_000_000), None),
        of(Written::Float(0.5), None),
        of(Written::Null, None),
        of(Written::Boolean(true), None),
        of(Written::String("1".to_owned()), None),
        of(Written::Integer(0), Some("Int8")),
        of(Written::Integer(0), Some("UInt8")),
        of(Written::Float(0.5), Some("Int64")),
        of(Written::Integer(2_932_896), Some("Date")),
        of(Written::Float(1e300), None),
    ]
}

/// The cell of an `is_between` of a value and two literals.
#[derive(Default, Clone)]
struct BetweenPoint {
    inner: Option<Column>,
    value: Option<Value>,
    one: Option<Value>,
    other: Option<Value>,
    position: usize,
    closed: &'static str,
    holding: Holding,
}

/// `is_between` of each pair of literals, with the value as the receiver and as each bound.
fn between_grid() -> Verdicts<Outcome> {
    let values = ["Expr.first", "Expr.len", "Expr.null_count"]
        .into_iter()
        .map(|name| (name.to_owned(), elements(vec![call(name, json!({}))])))
        .chain([("element".to_owned(), elements(Vec::new()))]);
    Grid::<BetweenPoint>::new("list-body-plan-between")
        .axis(entries(), |point, holding| point.holding = *holding)
        .axis(inners(), |point, inner| point.inner = Some(inner.clone()))
        .axis(Choices::of("value", values), |point, value| {
            point.value = Some(value.clone());
        })
        .axis(
            Choices::of(
                "position",
                [
                    ("the receiver", 0),
                    ("the lower bound", 1),
                    ("the upper bound", 2),
                ],
            ),
            |point, position| point.position = *position,
        )
        .axis(Choices::of("one", bounds()), |point, literal| {
            point.one = Some(literal.clone());
        })
        .axis(Choices::of("other", bounds()), |point, literal| {
            point.other = Some(literal.clone());
        })
        .axis(
            Choices::of("closed", [("both", "both"), ("none", "none")]),
            |point, closed| point.closed = closed,
        )
        .judge(|point| {
            let cell = || {
                let inner = point.inner.as_ref()?;
                let value = point.value.clone()?;
                let (one, other) = (point.one.clone()?, point.other.clone()?);
                let (receiver, low, high) = match point.position {
                    0 => (value, one, other),
                    1 => (one, value, other),
                    _ => (one, other, value),
                };
                let bounded = call(
                    "Expr.is_between",
                    json!({
                        "lower_bound": low,
                        "upper_bound": high,
                        "closed": { "choice": point.closed },
                    }),
                );
                Some((inner, then(receiver, vec![bounded])))
            };
            given(match cell() {
                Some((inner, body)) => judged(point.holding, inner, body),
                None => Outcome(Kind::Refused, String::new()),
            })
        })
}

/// The places of a method between the elements, a source of a count and a comparison.
const METHOD_PLACES: [&str; 11] = [
    "element.M.len >= 0",
    "element.M.null_count >= 0",
    "element.M.is_null.sum >= 0",
    "element.is_null.M.sum >= 0",
    "element.len.M >= 0",
    "element.is_null.sum.M >= 0",
    "element.len.M.is_between(0, 5e9)",
    "element.len >= lit(0).M",
    "element.sum.M == None",
    "element.M == None",
    "element.M",
];

/// The body of `place` with the call `made` of a catalogued method.
fn with_method(place: &str, made: &Value) -> Value {
    let method = |name: &str| call(name, json!({}));
    let at_least_zero = || call("Expr.ge", json!({ "other": integer(0) }));
    let equals_null = || call("Expr.eq", json!({ "other": literal_null() }));
    let zero = || {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 0 } })),
            vec![made.clone()],
        )
    };
    let made = || made.clone();
    elements(match place {
        "element.M.len >= 0" => vec![made(), method("Expr.len"), at_least_zero()],
        "element.M.null_count >= 0" => {
            vec![made(), method("Expr.null_count"), at_least_zero()]
        }
        "element.M.is_null.sum >= 0" => vec![
            made(),
            method("Expr.is_null"),
            method("Expr.sum"),
            at_least_zero(),
        ],
        "element.is_null.M.sum >= 0" => vec![
            method("Expr.is_null"),
            made(),
            method("Expr.sum"),
            at_least_zero(),
        ],
        "element.len.M >= 0" => vec![method("Expr.len"), made(), at_least_zero()],
        "element.is_null.sum.M >= 0" => vec![
            method("Expr.is_null"),
            method("Expr.sum"),
            made(),
            at_least_zero(),
        ],
        "element.len.M.is_between(0, 5e9)" => vec![
            method("Expr.len"),
            made(),
            call(
                "Expr.is_between",
                json!({ "lower_bound": integer(0), "upper_bound": integer(5_000_000_000) }),
            ),
        ],
        "element.len >= lit(0).M" => vec![
            method("Expr.len"),
            call("Expr.ge", json!({ "other": zero() })),
        ],
        "element.sum.M == None" => vec![method("Expr.sum"), made(), equals_null()],
        "element.M == None" => vec![made(), equals_null()],
        _ => vec![made()],
    })
}

fn integer(value: i64) -> Value {
    Written::Integer(value).expression(None)
}

/// The cell of a catalogued method.
#[derive(Default, Clone)]
struct MethodPoint {
    method: Option<&'static Entry>,
    filler: Option<Column>,
    at: &'static str,
    place: Place,
    holding: Holding,
}

/// Each catalogued method of an expression where it can stand between the elements and a
/// comparison and between a count and a comparison, over lists of `Int64`.
fn methods_grid() -> Verdicts<Outcome> {
    let methods = axes::entries("method", Applies::Expression)
        .keep_unless(|_, entry| axes::call_of(entry, None).err());
    let fillers = World::get()
        .columns("arguments of")
        .keep_unless(|label, _| {
            (!matches!(label, "Int64" | "Boolean")).then(|| {
                "a method is given the arguments that the harness gives it beside an `Int64`, \
                 which the elements and their counts are, or a `Boolean`, which their null tests \
                 are"
                .to_owned()
            })
        });
    let inner = World::get().column("Int64");
    Grid::<MethodPoint>::new("list-body-plan-methods")
        .axis(entries(), |point, holding| point.holding = *holding)
        .axis(methods, |point, entry| point.method = Some(entry))
        .axis(fillers, |point, filler| point.filler = Some(filler.clone()))
        .axis(
            Choices::of("at", METHOD_PLACES.map(|place| (place, place))),
            |point, at| point.at = at,
        )
        .axis(Choices::of("place", Place::ALL), |point, place| {
            point.place = *place;
        })
        .judge(move |point| {
            let body = || {
                let entry = point.method?;
                let mut made = axes::call_of(entry, point.filler.as_ref()).ok()?;
                // `over` needs a key or an order, which the catalogue holds as optional
                // parameters.
                if entry.id().as_str() == "Expr.over" {
                    made["arguments"]["partition_by"] = many(vec![elements(Vec::new())]);
                }
                Some(point.place.of(point.holding, with_method(point.at, &made)))
            };
            given(match body() {
                Some(held) => judged(point.holding, inner, held),
                None => Outcome(Kind::Refused, String::new()),
            })
        })
}

/// The receivers of the grid of the methods after a value that reads no element of its own, or
/// aggregates the elements.
fn receivers() -> Vec<(&'static str, Value)> {
    vec![
        ("lit(1)", expression_from(literal_of(1), Vec::new())),
        (
            "element().sum()",
            elements(vec![call("Expr.sum", json!({}))]),
        ),
    ]
}

fn literal_of(value: i64) -> Value {
    call("polars.lit", json!({ "value": { "integer": value } }))
}

/// What each argument of the grid of the receivers is: an aggregation of the elements, the count
/// of the rows or a literal.
fn arguments_that_read_no_element() -> Vec<(&'static str, Value)> {
    vec![
        (
            "element().sum()",
            elements(vec![call("Expr.sum", json!({}))]),
        ),
        (
            "element().first()",
            elements(vec![call("Expr.first", json!({}))]),
        ),
        (
            "len()",
            expression_from(call("polars.len", json!({})), Vec::new()),
        ),
        ("lit(2)", expression_from(literal_of(2), Vec::new())),
    ]
}

/// The cell of a method after a receiver that reads no element of its own.
#[derive(Default, Clone)]
struct ReceiverPoint {
    parameter: Option<axes::Param>,
    receiver: Option<Value>,
    argument: Option<Value>,
    place: Place,
    holding: Holding,
}

/// Each catalogued method of an expression after a literal and after an aggregation, its
/// parameters that hold an expression each given an aggregation, the count of the rows or a
/// literal, over lists of `Int64`.
fn receivers_grid() -> Verdicts<Outcome> {
    let inner = World::get().column("Int64");
    Grid::<ReceiverPoint>::new("list-body-plan-receivers")
        .axis(entries(), |point, holding| point.holding = *holding)
        .axis(axes::expression_parameters("parameter"), |point, param| {
            point.parameter = Some(*param);
        })
        .axis(Choices::of("receiver", receivers()), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("argument", arguments_that_read_no_element()),
            |point, argument| point.argument = Some(argument.clone()),
        )
        .axis(Choices::of("place", Place::ALL), |point, place| {
            point.place = *place;
        })
        .judge(move |point| {
            let body = || {
                let param = point.parameter?;
                let receiver = point.receiver.clone()?;
                let argument = point.argument.clone()?;
                let mut made = axes::call_of(param.entry, Some(inner)).ok()?;
                // The parameter of the cell, and each other one that the call is given an
                // expression for, holds the argument.
                for parameter in param.entry.parameters() {
                    let name = parameter.name();
                    let given = made["arguments"].get(name).is_some();
                    if matches!(parameter.kind(), dageist_catalog::Kind::Expression(_))
                        && (given || name == param.parameter.name())
                    {
                        made["arguments"][name] = match parameter.shape() {
                            dageist_catalog::Shape::Many => many(vec![argument.clone()]),
                            _ => argument.clone(),
                        };
                    }
                }
                Some(point.place.of(point.holding, then(receiver, vec![made])))
            };
            given(match body() {
                Some(held) => judged(point.holding, inner, held),
                None => Outcome(Kind::Refused, String::new()),
            })
        })
}

/// The aggregations of the usual bodies.
const USUAL: [&str; 6] = [
    "Expr.min",
    "Expr.max",
    "Expr.sum",
    "Expr.mean",
    "Expr.first",
    "Expr.len",
];

/// The cell of a usual body.
#[derive(Default, Clone)]
struct UsualPoint {
    inner: Option<Column>,
    aggregation: &'static str,
    comparison: &'static str,
    given_the_word: bool,
    holding: Holding,
}

/// A usual body: an aggregation compared with a literal of the class of the element.
fn usual_grid() -> Verdicts<Outcome> {
    let inners = inners().keep_unless(|_, column| {
        column
            .class
            .and_then(literals::one_of)
            .is_none()
            .then(|| "the harness writes no literal of this class".to_owned())
    });
    Grid::<UsualPoint>::new("list-body-plan-usual")
        .axis(entries(), |point, holding| point.holding = *holding)
        .axis(inners, |point, inner| point.inner = Some(inner.clone()))
        .axis(
            Choices::of("aggregation", USUAL.map(|name| (name, name))),
            |point, name| point.aggregation = name,
        )
        .axis(
            Choices::of(
                "comparison",
                [
                    "Expr.eq", "Expr.ne", "Expr.lt", "Expr.le", "Expr.gt", "Expr.ge",
                ]
                .map(|name| (name, name)),
            ),
            |point, name| point.comparison = name,
        )
        .axis(
            Choices::of("literal", [("with its dtype", true), ("without", false)]),
            |point, given| point.given_the_word = *given,
        )
        .judge(|point| {
            let cell = || {
                let inner = point.inner.as_ref()?;
                let literal: Literal = literals::one_of(inner.class?)?;
                let word = literal.word.filter(|_| point.given_the_word);
                let literal = literal.value?.expression(word.as_deref());
                let body = elements(vec![
                    call(point.aggregation, json!({})),
                    call(point.comparison, json!({ "other": literal })),
                ]);
                Some((inner, body))
            };
            let Outcome(kind, said) = match cell() {
                Some((inner, body)) => judged(point.holding, inner, body),
                None => Outcome(Kind::Refused, String::new()),
            };
            let kind = if kind == Kind::Stricter {
                Kind::StricterOfAUsualBody
            } else {
                kind
            };
            let said = if kind == Kind::StricterOfAUsualBody {
                "the judge refuses it".to_owned()
            } else {
                said
            };
            given(Outcome(kind, said))
        })
}

/// The line of the literals of a `Date` at the edges of `Int32`, on which Polars panics as it
/// converts the step.
fn known_of_dates_out_of_range() -> Known<Kind> {
    Known::new(
        Kind::Panicked,
        Pattern::new().is("dtype", "Date").one_of(
            "value",
            ["-2147483648", "-2147483648.0", "2147483647", "2147483647.0"],
        ),
        "Polars panics where a date literal is out of the range of `Date`, when it makes the \
         value as an operand of the call (#292)",
    )
    .saying("out-of-range date")
}

#[test]
fn no_literal_makes_a_body_by_element_that_the_judge_allows() {
    literals_grid().assert_agree(&[known_of_dates_out_of_range()], 100_000);
}

#[test]
fn no_value_compared_with_a_literal_is_by_element_where_the_judge_allows_it() {
    values_grid().assert_agree(&[known_of_dates_out_of_range()], 100_000);
}

#[test]
fn no_is_between_is_by_element_where_the_judge_allows_it() {
    between_grid().assert_agree(&[], 100_000);
}

#[test]
fn no_method_before_a_comparison_is_by_element_where_the_judge_allows_it() {
    let known = [Known::new(
        Kind::Panicked,
        Pattern::new()
            .is("method", "Expr.is_in")
            .is("at", "element.len >= lit(0).M"),
        "Polars panics as it converts `is_in` of a literal without an explicit dtype by another, \
         which it cannot make a `Series` of (a Polars bug candidate, #292)",
    )
    .saying("constructing a Series")];
    methods_grid().assert_agree(&known, 1_000);
}

#[test]
fn no_method_after_a_value_that_reads_no_element_is_by_element_where_the_judge_allows_it() {
    let known = [Known::new(
        Kind::Panicked,
        Pattern::new()
            .is("parameter", "Expr.is_in(other)")
            .is("receiver", "lit(1)")
            .is("argument", "lit(2)"),
        "Polars panics as it converts `is_in` of a literal without an explicit dtype by another, \
         which it cannot make a `Series` of (a Polars bug candidate, #292)",
    )
    .saying("constructing a Series")];
    receivers_grid().assert_agree(&known, 200);
}

#[test]
fn a_usual_body_that_the_judge_refuses_alone_has_a_line_of_its_cause() {
    let known = [Known::new(
        Kind::StricterOfAUsualBody,
        Pattern::new().is("aggregation", "Expr.len").one_of(
            "inner dtype",
            [
                "Binary",
                "Categorical",
                "Categorical named",
                "Enum",
                "Enum reversed",
                "String",
            ],
        ),
        "the literal of the class of the element is a string, which the judge takes for one that \
         may be below a count, so that Polars may decide the comparison; Polars keeps it: stricter \
         by design",
    )
    .saying("the judge refuses it")];
    usual_grid().assert_agree(&known, 500);
}

/// The bodies whose rows are counted: each in a plain `select`, followed by a call, on a table of
/// three rows whose lists hold five elements. Polars gives a row for each element of a body that
/// it evaluates by element.
#[test]
fn the_check_of_a_plan_says_what_polars_evaluates_in_a_select() {
    let inner = World::get().column("Int64");
    let table = table_of(inner, Lists::Elements);
    let connected = |_: &str| None;
    let lit = |value: Written, word: Option<&str>| value.expression(word);
    let max = || elements(vec![call("Expr.max", json!({}))]);
    let count = || elements(vec![call("Expr.len", json!({}))]);
    let bodies = [
        lit(Written::Integer(1), None),
        max(),
        elements(Vec::new()),
        then(
            count(),
            vec![call("Expr.ge", json!({ "other": integer(0) }))],
        ),
        then(
            count(),
            vec![call(
                "Expr.ge",
                json!({ "other": lit(Written::Float(0.5), Some("Int64")) }),
            )],
        ),
        then(
            lit(Written::Integer(0), Some("Int8")),
            vec![between(&max(), &lit(Written::Integer(-200), None))],
        ),
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call("Expr.sort", json!({}))],
        ),
        // A constant once the plan is optimized and not before it.
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call(
                "Expr.sort_by",
                json!({ "by": many(vec![elements(vec![call("Expr.sum", json!({}))])]) }),
            )],
        ),
    ];
    for held in bodies {
        let expression = expression_from(
            col_root("l"),
            vec![
                Holding::ListAgg.of(held.clone()),
                call("Expr.is_null", json!({})),
            ],
        );
        let text = doc::document(vec![doc::step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let step = &document.steps()[0];
        let frame = ask::plan_of_step(step, &table, Connected::tables(&connected)).expect("a plan");
        let by_element = evaluates_a_body_for_each_element(&frame, &[EvalVariant::ListAgg])
            .expect("a checked plan");
        let rows = ask::collect_on(
            Engine::Auto,
            step,
            0,
            &table,
            Connected::tables(&connected),
            10,
        )
        .expect("rows")
        .height();
        assert_eq!(by_element, rows != table.height(), "{held}: {rows} rows");
    }
}
