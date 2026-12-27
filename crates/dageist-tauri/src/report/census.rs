//! The census of every variant the step editor has to handle, written for the view's tests.
//!
//! The view draws what the host sends and decides nothing about it. Thus the view has to handle
//! each variant that the engine can send: a kind of root, of parameter or of option, a class of
//! dtype, a cause of a refusal, a state of a step and of its rows, and a kind of input and of
//! value that the rows show. This module lists them all, from the Rust types, for the view's test
//! to hold against what it can draw.
//!
//! Each list comes from the type that owns it, and a variant added to that type must reach the list
//! without a hand edit:
//!
//! - A type that has a list of every variant of its own, such as `Rule::ALL`, is read through it.
//! - Any other is listed by `every_variant!`, which takes one arm for each variant, by name, and
//!   expands both a `match` with no wildcard arm and the list the arms give. A variant added to the
//!   type does not compile until it has an arm, and no arm can stand for two variants, because it
//!   names one. An arm gives the samples of its variant, and one that gives none panics when the
//!   list is made, so each variant has a sample in the list. A test of the words checks that they
//!   are distinct.
//!
//! A word in a list is, where the view type is serialized, the word the host serializes for the
//! variant, read from the serialized sample. The words of a few engine types are written here by
//! an exhaustive `match`, which a test holds against the committed fixtures of the host:
//! `kind_word`, `value_type_word`, `shape_word`, `held_literal_word`, `literal_word`, `before_word`
//! and `target_json`.

use dageist_editor::document::{checked_call, column_expression};
use std::collections::BTreeSet;

use dageist_catalog::allowed::{ListElement, Representative, ResultLength, list_literal_dtype};
use dageist_catalog::{Applies, EntryKind, Kind, Shape as ShapeOf, ValueType};
use dageist_editor::allowed::{After, ConditionState, Literal, Unknown};
use dageist_editor::catalog::Setting;
use dageist_editor::document::ValueKind;
use dageist_engine_contract::EngineError;
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    Change, DocumentDtype, Location, Root, Rule, Stage, TimeZonePolicy, Value as Held,
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    CauseView, CountView, LocationView, OutcomeView, RefusalSourceView, RefusalView,
    ResolutionView, StageView, ValuesView, change_view, condition_state_view, location_view,
    result_length_view, stage_view,
};
use crate::catalogue::{DefaultView, setting_view};
use crate::document::{
    EditAnswerView, ProblemView, ThingView, ValueKindView, WantedView, value_kind_view,
};
use crate::node::{InputView, OriginView};
use crate::offers::{LiteralTargetRequest, ValueTypeRequest, read_view};

/// Lists the samples of every variant of a type, from the one definition that names them.
///
/// Each arm is `Variant => samples`, where `samples` is anything that iterates the values that
/// stand for the variant. The macro expands a `match` over the type with one arm for each name and
/// no wildcard, so a variant the invocation lacks does not compile, and an arm names one variant,
/// so none is left standing for another. An arm that yields no sample panics, naming its variant,
/// so a variant cannot be named and left out. It returns the samples of every arm, in order.
macro_rules! every_variant {
    ($ty:ident; $($variant:ident => $samples:expr),+ $(,)?) => {{
        let _every_variant_is_named = |placed: &$ty| match placed {
            $( $ty::$variant { .. } => () ),+
        };
        let mut all = Vec::new();
        $({
            let samples: Vec<_> = IntoIterator::into_iter($samples).collect();
            assert!(
                !samples.is_empty(),
                "the arm for {} yields no sample",
                stringify!($variant)
            );
            all.extend(samples);
        })+
        all
    }};
}

/// What a view's serialization says under `key`: the word the view receives for the variant.
fn word(view: &impl Serialize, key: &str) -> String {
    match &serde_json::to_value(view).expect("a view serializes")[key] {
        Value::String(word) => word.clone(),
        other => panic!("the view has no word under {key}: {other}"),
    }
}

/// The words of `views`, each under `key`.
fn words(views: &[impl Serialize], key: &str) -> Vec<String> {
    views.iter().map(|view| word(view, key)).collect()
}

/// What a view that serializes as one word, such as a unit variant, is written as.
fn plain(view: &impl Serialize) -> String {
    match serde_json::to_value(view).expect("a view serializes") {
        Value::String(word) => word,
        other => panic!("the view is not one word: {other}"),
    }
}

/// The words of `views`, each a unit variant.
fn plains(views: &[impl Serialize]) -> Vec<String> {
    views.iter().map(plain).collect()
}

/// A refusal made of `source`, which has some words.
fn refusal(source: RefusalSourceView) -> RefusalView {
    RefusalView {
        source,
        reason: "why".to_owned(),
        statement: None,
        detail: None,
        polars: None,
    }
}

// What a refusal came from.

fn sources() -> Vec<RefusalSourceView> {
    every_variant!(RefusalSourceView;
        Polars => [RefusalSourceView::Polars { stage: StageView::SchemaResolution }],
        Rule => [RefusalSourceView::Rule { rule: Rule::ALL[0].name() }],
        Structure => [RefusalSourceView::Structure],
    )
}

// Why a step was refused.

fn causes() -> Vec<CauseView> {
    every_variant!(CauseView;
        UnknownTable => [CauseView::UnknownTable { name: String::new() }],
        UnknownInput => [CauseView::UnknownInput { name: String::new() }],
        Build => [CauseView::Build { reason: String::new() }],
        NotAllowed => [CauseView::NotAllowed { refusal: refusal(RefusalSourceView::Structure) }],
        Polars => [CauseView::Polars { reason: String::new() }],
    )
}

// What the execution of a step came to.

fn counts() -> Vec<CountView> {
    every_variant!(CountView;
        NotCounted => [CountView::NotCounted],
        NotReached => [CountView::NotReached { failed: String::new() }],
        Counted => [CountView::Counted { received: 0, kept: 0, first: Vec::new() }],
        Failed => [CountView::Failed { reason: String::new() }],
    )
}

// What running a step came to.

fn here() -> LocationView {
    location_view(&Location::of_step(0, None))
}

fn outcomes() -> Vec<OutcomeView> {
    every_variant!(OutcomeView;
        Valid => [OutcomeView::Valid { columns: Vec::new(), changes: Vec::new() }],
        Refused => [OutcomeView::Refused {
            location: here(),
            cause: CauseView::Polars { reason: String::new() },
            case: None,
        }],
        Incomplete => [OutcomeView::Incomplete { location: here() }],
        NotRun => [OutcomeView::NotRun { blocked_by: String::new() }],
    )
}

/// What the steps before a step reported, as far as it decides what the step reports: the step
/// before it ran well, or it was refused, was incomplete, failed at execution, or was itself not
/// run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    /// There is no step before, or it was accepted and its rows were counted or not read.
    Clear,
    /// It was refused, so what follows is not run.
    Refused,
    /// It holds something still to be picked, so what follows is not run.
    Incomplete,
    /// Polars accepted it at schema resolution and it failed at execution, so what follows is not
    /// executed.
    Failed,
    /// It was not run, because a step before it was refused or incomplete.
    NotRun,
}

/// Every state of what came before, from the one definition that names them.
fn befores() -> Vec<Before> {
    every_variant!(Before;
        Clear => [Before::Clear],
        Refused => [Before::Refused],
        Incomplete => [Before::Incomplete],
        Failed => [Before::Failed],
        NotRun => [Before::NotRun],
    )
}

const fn before_word(before: Before) -> &'static str {
    match before {
        Before::Clear => "clear",
        Before::Refused => "refused",
        Before::Incomplete => "incomplete",
        Before::Failed => "failed",
        Before::NotRun => "notRun",
    }
}

/// What a step with `outcome` can follow: a step is not run after one that was refused or was
/// incomplete, so it is not run then and only then, and any other can follow one that ran or
/// failed on its rows.
const fn follows(outcome: &OutcomeView, before: Before) -> bool {
    match outcome {
        OutcomeView::Valid { .. }
        | OutcomeView::Refused { .. }
        | OutcomeView::Incomplete { .. } => {
            matches!(before, Before::Clear | Before::Failed)
        }
        OutcomeView::NotRun { .. } => {
            matches!(
                before,
                Before::Refused | Before::Incomplete | Before::NotRun
            )
        }
    }
}

/// Whether a step with `outcome` after `before` can be reported as `count`: only a step Polars
/// accepts, after steps that ran or were not read, is executed, and counts its rows or fails at
/// execution; one Polars accepts after a step that failed at execution is not reached; every other
/// step is not counted.
const fn counts_as(outcome: &OutcomeView, before: Before, count: &CountView) -> bool {
    let accepted = matches!(outcome, OutcomeView::Valid { .. });
    match count {
        CountView::NotCounted => !(accepted && matches!(before, Before::Failed)),
        CountView::NotReached { .. } => accepted && matches!(before, Before::Failed),
        CountView::Counted { .. } | CountView::Failed { .. } => {
            accepted && matches!(before, Before::Clear)
        }
    }
}

/// Every state a step can be reported in, as its outcome, the cause of its refusal if it was
/// refused, how its rows came out and what came before it.
fn states() -> Vec<Value> {
    let mut found = Vec::new();
    for outcome in outcomes() {
        // A refusal has one state for each cause: its words are the cause's.
        let held: Vec<(Option<String>, OutcomeView)> = match outcome {
            OutcomeView::Refused { location, case, .. } => causes()
                .into_iter()
                .map(|cause| {
                    (
                        Some(word(&cause, "kind")),
                        OutcomeView::Refused {
                            location: location.clone(),
                            cause,
                            case: case.clone(),
                        },
                    )
                })
                .collect(),
            other @ (OutcomeView::Valid { .. }
            | OutcomeView::Incomplete { .. }
            | OutcomeView::NotRun { .. }) => vec![(None, other)],
        };
        for (cause, outcome) in held {
            for before in befores() {
                if !follows(&outcome, before) {
                    continue;
                }
                for count in counts() {
                    if counts_as(&outcome, before, &count) {
                        found.push(json!({
                            "outcome": word(&outcome, "status"),
                            "cause": cause,
                            "rows": word(&count, "kind"),
                            "after": before_word(before),
                        }));
                    }
                }
            }
        }
    }
    found
}

// The roots of an expression.

fn inputs() -> Vec<InputView> {
    every_variant!(InputView;
        Table => [InputView::Table {
            name: String::new(),
            from: OriginView::Parameter,
            columns: Vec::new(),
        }],
        Value => [InputView::Value {
            name: String::new(),
            from: OriginView::Parameter,
            dtype: String::new(),
            value: None,
        }],
        List => [InputView::List {
            name: String::new(),
            from: OriginView::Parameter,
            dtype: String::new(),
            values: ValuesView { shown: Vec::new(), more: 0 },
        }],
    )
}

/// What an expression whose root is the input is, in the editor's words. A table is no root: a
/// step brings it in whole, and expressions do not read it.
const fn input_root(input: &InputView) -> Option<&'static str> {
    match input {
        InputView::Table { .. } => None,
        InputView::Value { .. } => Some("connectedValue"),
        InputView::List { .. } => Some("connectedList"),
    }
}

fn origins() -> Vec<OriginView> {
    every_variant!(OriginView;
        Node => [OriginView::Node { name: String::new() }],
        Column => [OriginView::Column { node: String::new(), column: String::new() }],
        Parameter => [OriginView::Parameter],
    )
}

/// The root of an expression can be a function that makes an expression, or a condition.
const fn is_root_kind(kind: EntryKind) -> bool {
    match kind {
        EntryKind::Function | EntryKind::Condition => true,
        EntryKind::Reader
        | EntryKind::Writer
        | EntryKind::Expression
        | EntryKind::Frame
        | EntryKind::Grouping
        | EntryKind::GroupedStep
        | EntryKind::GroupedEnd
        | EntryKind::ConditionStep
        | EntryKind::ConditionEnd => false,
    }
}

// The literals a document holds, and the host reads.

/// What a value a document holds is, where it is a numeric, string, Boolean or list literal, in the
/// words of the editor, and `None` for every other kind of value.
const fn held_literal_word(value: &Held) -> Option<&'static str> {
    match value {
        Held::Integer(_) => Some("integer"),
        Held::Float(_) => Some("float"),
        Held::String(_) => Some("string"),
        Held::Boolean(_) => Some("boolean"),
        Held::List(_) => Some("list"),
        Held::Expression(_)
        | Held::Columns(_)
        | Held::Field(_)
        | Held::Choice(_)
        | Held::Dtype(_)
        | Held::Duration(_)
        | Held::Pattern(_)
        | Held::TimeZone(_)
        | Held::Table(_)
        | Held::Path(_)
        | Held::Pairs(_)
        | Held::None => None,
    }
}

fn held_values() -> Vec<Held> {
    let column = column_expression("a").expect("a column");
    every_variant!(Held;
        Expression => [Held::Expression(column)],
        Columns => [Held::Columns(Vec::new())],
        Field => [Held::Field(String::new())],
        Integer => [Held::Integer(0)],
        Float => [Held::Float(0.0)],
        String => [Held::String(String::new())],
        Boolean => [Held::Boolean(Some(true))],
        Choice => [Held::Choice(String::new())],
        Dtype => [Held::Dtype(
            DocumentDtype::parse("Int64", TimeZonePolicy::Validate).expect("a dtype")
        )],
        Duration => [Held::Duration(String::new())],
        Pattern => [Held::Pattern(String::new())],
        TimeZone => [Held::TimeZone(None)],
        Table => [Held::Table(String::new())],
        Path => [Held::Path(String::new())],
        Pairs => [Held::Pairs(Vec::new())],
        List => [Held::List(vec![Held::Integer(0)])],
        None => [Held::None],
    )
}

const fn literal_word(literal: &Literal) -> &'static str {
    match literal {
        Literal::Integer(_) => "integer",
        Literal::Float(_) => "float",
        Literal::String(_) => "string",
        Literal::Boolean(_) => "boolean",
        Literal::List(_) => "list",
    }
}

fn literals() -> Vec<Literal> {
    every_variant!(Literal;
        Integer => [Literal::Integer(0)],
        Float => [Literal::Float(0.0)],
        String => [Literal::String(String::new())],
        Boolean => [Literal::Boolean(true)],
        List => [Literal::List(vec![Literal::Integer(0)])],
    )
}

/// The class of dtype Polars gives a numeric, string, Boolean or list literal, as a document holds
/// it. A numeric or string literal is one the host parses, which the engine asks Polars about; a
/// Boolean literal is a `Boolean`, and a list of integers is a list of 64-bit ones.
fn literal_class(
    value: &Held,
    questions: QuestionContext<'_>,
) -> Result<Option<Representative>, EngineError> {
    match value {
        Held::Integer(integer) => Literal::Integer(*integer).class(questions),
        Held::Float(float) => Literal::Float(*float).class(questions),
        Held::String(string) => Literal::String(string.clone()).class(questions),
        Held::Boolean(_) => Ok(Some(Representative::Boolean)),
        // A list literal is a scalar of the list dtype that Python's constructor of a
        // series gives its elements, which the walk reads as they are typed: an integer in a
        // list is of 64 bits, where one typed alone is settled by Polars as one of 32.
        Held::List(items) => {
            let elements: Option<Vec<ListElement>> = items
                .iter()
                .map(|item| match item {
                    Held::Integer(_) => Some(ListElement::Integer),
                    Held::Float(_) => Some(ListElement::Float),
                    Held::String(_) => Some(ListElement::String),
                    Held::Boolean(Some(_)) => Some(ListElement::Boolean),
                    Held::Boolean(None) => Some(ListElement::Null),
                    _ => None,
                })
                .collect();
            Ok(elements
                .and_then(|elements| list_literal_dtype(&elements, None).ok())
                .as_ref()
                .and_then(Representative::of))
        }
        Held::Expression(_)
        | Held::Columns(_)
        | Held::Field(_)
        | Held::Choice(_)
        | Held::Dtype(_)
        | Held::Duration(_)
        | Held::Pattern(_)
        | Held::TimeZone(_)
        | Held::Table(_)
        | Held::Path(_)
        | Held::Pairs(_)
        | Held::None => Ok(None),
    }
}

/// The kinds of numeric, string, Boolean or list literal that `polars.lit` takes in a document,
/// each with the class of dtype Polars gives it and whether the host parses a typed string as one.
fn literal_values(questions: QuestionContext<'_>) -> Vec<Value> {
    let lit = dageist_catalog::entry("polars.lit").expect("the catalogue has lit");
    let readable: BTreeSet<&str> = literals().iter().map(literal_word).collect();
    held_values()
        .into_iter()
        .filter_map(|value| {
            let literal = held_literal_word(&value)?;
            checked_call(lit, [("value", value.clone())]).ok()?;
            let dtype =
                literal_class(&value, questions).expect("the engine classifies the literal");
            Some(json!({
                "literal": literal,
                "dtype": dtype.map(Representative::name),
                "readable": readable.contains(literal),
            }))
        })
        .collect()
}

// What a typed string is parsed as.

/// The types of literal a literal target may take, from the one definition that names them.
fn value_types() -> Vec<ValueTypeRequest> {
    every_variant!(ValueTypeRequest;
        Integer => [ValueTypeRequest::Integer],
        Float => [ValueTypeRequest::Float],
        String => [ValueTypeRequest::String],
        Date => [ValueTypeRequest::Date],
        Any => [ValueTypeRequest::Any],
        AnyOrList => [ValueTypeRequest::AnyOrList],
    )
}

fn literal_targets() -> Vec<LiteralTargetRequest> {
    every_variant!(LiteralTargetRequest;
        Expression => [LiteralTargetRequest::Expression],
        Value => value_types().into_iter().map(|value_type| LiteralTargetRequest::Value { value_type }),
        Duration => [LiteralTargetRequest::Duration],
        Pattern => [LiteralTargetRequest::Pattern],
        TimeZone => [LiteralTargetRequest::TimeZone],
        Path => [LiteralTargetRequest::Path],
    )
}

/// The literal target a string is typed into, as the contract names it.
fn target_json(target: LiteralTargetRequest) -> Value {
    match target {
        LiteralTargetRequest::Expression => json!({ "kind": "expression" }),
        LiteralTargetRequest::Value { value_type } => json!({
            "kind": "value",
            "type": match value_type {
                ValueTypeRequest::Integer => "integer",
                ValueTypeRequest::Float => "float",
                ValueTypeRequest::String => "string",
                ValueTypeRequest::Date => "date",
                ValueTypeRequest::Any => "any",
                ValueTypeRequest::AnyOrList => "anyorlist",
            },
        }),
        LiteralTargetRequest::Duration => json!({ "kind": "duration" }),
        LiteralTargetRequest::Pattern => json!({ "kind": "pattern" }),
        LiteralTargetRequest::TimeZone => json!({ "kind": "timeZone" }),
        LiteralTargetRequest::Path => json!({ "kind": "path" }),
    }
}

/// Strings typed into a literal target, one for each way the target can parse, or fail to parse,
/// what is typed.
const fn texts(target: LiteralTargetRequest) -> &'static [&'static str] {
    match target {
        LiteralTargetRequest::Expression
        | LiteralTargetRequest::Value {
            value_type: ValueTypeRequest::Any | ValueTypeRequest::AnyOrList,
        } => &["12", "1.5", "text", "True", "[1, 2]", "[1, \"a\"]"],
        LiteralTargetRequest::Value {
            value_type: ValueTypeRequest::Integer,
        } => &["12", "1.5"],
        LiteralTargetRequest::Value {
            value_type: ValueTypeRequest::Float,
        } => &["1.5"],
        LiteralTargetRequest::Value {
            value_type: ValueTypeRequest::String,
        } => &["text"],
        LiteralTargetRequest::Value {
            value_type: ValueTypeRequest::Date,
        } => &["2026-03-10", "not a date"],
        LiteralTargetRequest::Duration => &["1mo", "not a duration"],
        LiteralTargetRequest::Pattern => &["a+"],
        LiteralTargetRequest::TimeZone => &["UTC"],
        LiteralTargetRequest::Path => &["a/b.csv"],
    }
}

/// How each literal target that takes a typed string parses it: the kind of literal and the class
/// of dtype of each reading, or `None` for a string it does not parse.
fn literal_readings(questions: QuestionContext<'_>) -> Vec<Value> {
    let mut found: Vec<Value> = Vec::new();
    for target in literal_targets() {
        for entered in texts(target) {
            let readings = read_view(entered, target, None, None, questions).expect("read");
            let readings = serde_json::to_value(readings).expect("readings serialize");
            for reading in readings["readings"].as_array().expect("a list") {
                let one = if reading["kind"] == "read" {
                    json!({
                        "target": target_json(target),
                        "literal": reading["literal"]["kind"],
                        "dtype": reading["dtype"],
                    })
                } else {
                    json!({ "target": target_json(target), "literal": null, "dtype": null })
                };
                if !found.contains(&one) {
                    found.push(one);
                }
            }
        }
    }
    found
}

// What a parameter holds.

const fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Expression(_) => "expression",
        Kind::Column => "column",
        Kind::Field => "field",
        Kind::Value(_) => "value",
        Kind::Boolean => "boolean",
        Kind::Choice(_) => "choice",
        Kind::Dtype => "dtype",
        Kind::Duration => "duration",
        Kind::Pattern => "pattern",
        Kind::TimeZone => "timeZone",
        Kind::Table => "table",
        Kind::Path => "path",
        Kind::Held(_) => "held",
        Kind::Pairs(..) | Kind::ColumnDtypes => "pairs",
    }
}

const fn value_type_word(value_type: ValueType) -> &'static str {
    match value_type {
        ValueType::Integer => "integer",
        ValueType::Float => "float",
        ValueType::String => "string",
        ValueType::Date => "date",
        ValueType::Any => "any",
        ValueType::AnyOrList => "anyorlist",
    }
}

/// A kind as the catalogue's view writes it, with what makes one of its kind differ from another.
fn kind_json(kind: Kind) -> Value {
    let mut written = json!({ "kind": kind_word(kind) });
    match kind {
        Kind::Value(value_type) => written["type"] = json!(value_type_word(value_type)),
        Kind::Pairs(key, value) => {
            written["key"] = kind_json(*key);
            written["value"] = kind_json(*value);
        }
        // The host sends the view the pairs of a column and a dtype for it.
        Kind::ColumnDtypes => {
            written["key"] = kind_json(Kind::Column);
            written["value"] = kind_json(Kind::Dtype);
        }
        Kind::Expression(_)
        | Kind::Column
        | Kind::Field
        | Kind::Boolean
        | Kind::Choice(_)
        | Kind::Dtype
        | Kind::Duration
        | Kind::Pattern
        | Kind::TimeZone
        | Kind::Table
        | Kind::Path
        | Kind::Held(_) => {}
    }
    written
}

fn kinds() -> Vec<Kind> {
    // `ColumnDtypes` is named so that a new kind is not left out, and is no kind the view is sent:
    // the host shows it as the pairs of a column and a dtype.
    let every = every_variant!(Kind;
        Expression => [Kind::Expression(&[])],
        Column => [Kind::Column],
        Field => [Kind::Field],
        Value => [Kind::Value(ValueType::Integer)],
        Boolean => [Kind::Boolean],
        Choice => [Kind::Choice(&[])],
        Dtype => [Kind::Dtype],
        Duration => [Kind::Duration],
        Pattern => [Kind::Pattern],
        TimeZone => [Kind::TimeZone],
        Table => [Kind::Table],
        Path => [Kind::Path],
        Pairs => [Kind::Pairs(&Kind::Column, &Kind::Column)],
        ColumnDtypes => [Kind::ColumnDtypes],
        Held => [Kind::Held(dageist_catalog::Held::NotYetOffered)],
    );
    // A held parameter is in no entry that the view holds.
    every
        .into_iter()
        .filter(|kind| !matches!(kind, Kind::ColumnDtypes | Kind::Held(_)))
        .collect()
}

/// How a parameter of this kind is set as an option, in the words of the engine's table of
/// options: only a Boolean and a choice have words to be set to.
const fn option_word(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Boolean => Some("boolean"),
        Kind::Choice(_) => Some("choice"),
        Kind::Expression(_)
        | Kind::Column
        | Kind::Field
        | Kind::Value(_)
        | Kind::Dtype
        | Kind::Duration
        | Kind::Pattern
        | Kind::TimeZone
        | Kind::Table
        | Kind::Path
        | Kind::Pairs(..)
        | Kind::ColumnDtypes
        | Kind::Held(_) => None,
    }
}

const fn shape_word(shape: dageist_catalog::Shape) -> &'static str {
    match shape {
        dageist_catalog::Shape::One => "one",
        dageist_catalog::Shape::Many => "many",
        dageist_catalog::Shape::PerItem(_) => "perItem",
    }
}

fn shapes() -> Vec<dageist_catalog::Shape> {
    every_variant!(ShapeOf;
        One => [dageist_catalog::Shape::One],
        Many => [dageist_catalog::Shape::Many],
        PerItem => [dageist_catalog::Shape::PerItem("")],
    )
}

/// How a parameter is held, as the catalogue gives it: its shape and its kind, with the type of a
/// value and the kind of each side of pairs. The forms the catalogue's parameters have, which the
/// view draws one way each.
fn parameter_forms() -> Vec<Value> {
    let mut forms: BTreeSet<String> = BTreeSet::new();
    // The view holds no reader entry and no writer entry, so no form of a parameter of one is a
    // form that it draws.
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| !matches!(entry.applies(), Applies::Reader | Applies::Writer))
    {
        for parameter in entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.offered())
        {
            let form = json!({
                "shape": shape_word(parameter.shape()),
                "kind": kind_json(parameter.kind()),
            });
            forms.insert(form.to_string());
        }
    }
    forms
        .iter()
        .map(|form| serde_json::from_str(form).expect("a form"))
        .collect()
}

// How a value is placed.

fn afters() -> Vec<After> {
    every_variant!(After;
        Root => [After::Root],
        Value => [After::Value { dtype: Representative::ALL[0], result_length: ResultLength::Scalar }],
        Condition => [After::Condition(ConditionState::When)],
    )
}

fn after_word(after: After) -> String {
    word(&super::after_view(after), "kind")
}

/// What a cell of the rows is: a string, or null, which has no string.
const fn cell_word(cell: &Option<String>) -> &'static str {
    match cell {
        Some(_) => "string",
        None => "null",
    }
}

/// Every kind of cell the rows hold and the values of an input show.
fn cells() -> Vec<&'static str> {
    [Some(String::new()), None].iter().map(cell_word).collect()
}

// What the host sends besides the root of an expression.

fn resolutions() -> Vec<ResolutionView> {
    every_variant!(ResolutionView;
        Dtype => [ResolutionView::Dtype { dtype: String::new() }],
        Several => [ResolutionView::Several { dtypes: Vec::new() }],
        Unfinished => [ResolutionView::Unfinished],
        NoContext => [ResolutionView::NoContext],
        Refused => [ResolutionView::Refused { reason: String::new() }],
    )
}

fn defaults() -> Vec<DefaultView> {
    every_variant!(DefaultView;
        Required => [DefaultView::Required],
        PythonNone => [DefaultView::PythonNone],
        Boolean => [DefaultView::Boolean { value: false }],
        Integer => [DefaultView::Integer { value: 0 }],
        Float => [DefaultView::Float { value: 0.0 }],
        String => [DefaultView::String { value: String::new() }],
        Booleans => [DefaultView::Booleans { values: Vec::new() }],
        Empty => [DefaultView::Empty],
        Other => [DefaultView::Other],
    )
}

/// One setting of every kind the engine reports.
fn settings() -> Vec<Setting> {
    every_variant!(Setting;
        ToGive => [Setting::ToGive],
        Boolean => [Setting::Boolean(true)],
        Integer => [Setting::Integer(1)],
        Float => [Setting::Float(1.5)],
        String => [Setting::String(String::new())],
        Word => [Setting::Word(String::new())],
        Column => [Setting::Column(String::new())],
        Element => [Setting::Element("first")],
        Comparison => [Setting::Comparison {
            entry: "Expr.eq",
            column: Box::new(Setting::ToGive),
            other: Box::new(Setting::ToGive),
        }],
        List => [Setting::List(Vec::new())],
        Pairs => [Setting::Pairs(Vec::new())],
    )
}

fn problems() -> Vec<ProblemView> {
    every_variant!(ProblemView;
        NoStep => [ProblemView::NoStep { steps: 0 }],
        StepChanged => [ProblemView::StepChanged { found: String::new() }],
        Absent => [ProblemView::Absent],
        DoesNotFit => [ProblemView::DoesNotFit { found: ThingView::Step }],
        WrongLocation => [ProblemView::WrongLocation { needs: WantedView::Call, found: ThingView::Step }],
        NotPerItem => [ProblemView::NotPerItem],
        NoDefault => [ProblemView::NoDefault],
        OutOfBounds => [ProblemView::OutOfBounds { index: 0, length: 0 }],
        UnknownEntry => [ProblemView::UnknownEntry { entry: String::new() }],
        NotAStep => [ProblemView::NotAStep { entry: "" }],
        TakesNoExpression => [ProblemView::TakesNoExpression { entry: "" }],
        NotAGroup => [ProblemView::NotAGroup { entry: None }],
        NotACondition => [ProblemView::NotACondition { entry: None }],
        CannotAdd => [ProblemView::CannotAdd { reason: String::new() }],
        NeedsValue => [ProblemView::NeedsValue { parameter: "" }],
        Refused => [ProblemView::Refused { reason: String::new() }],
    )
}

/// What a location can name, one for each thing and one for each kind of value.
fn things() -> Vec<ThingView> {
    every_variant!(ThingView;
        Step => [ThingView::Step],
        Start => [ThingView::Start],
        Writer => [ThingView::Writer],
        Call => [ThingView::Call],
        Parameter => [ThingView::Parameter],
        Item => [ThingView::Item],
        Key => [ThingView::Key],
        PairValue => [ThingView::PairValue],
        Root => [ThingView::Root],
        Method => [ThingView::Method],
        ExpressionWithoutCall => [ThingView::ExpressionWithoutCall],
        Value => [ThingView::Value { of: ValueKindView::Expression }],
    )
}

/// What a value an argument holds is, one for each variant of the document's value.
fn value_kinds() -> Vec<ValueKindView> {
    held_values()
        .iter()
        .map(|value| value_kind_view(ValueKind::of(value)))
        .collect()
}

fn wanted() -> Vec<WantedView> {
    every_variant!(WantedView;
        Call => [WantedView::Call],
        Argument => [WantedView::Argument],
        Parameter => [WantedView::Parameter],
        Item => [WantedView::Item],
        PairPart => [WantedView::PairPart],
        Method => [WantedView::Method],
        GroupCall => [WantedView::GroupCall],
        Expression => [WantedView::Expression],
        List => [WantedView::List],
        Pairs => [WantedView::Pairs],
        PartOfStep => [WantedView::PartOfStep],
    )
}

/// What an edit came to, by the word of its status.
fn edit_answers() -> Vec<&'static str> {
    every_variant!(EditAnswerView;
        Edited => ["edited"],
        Refused => ["refused"],
    )
}

/// The roots of an expression in a document, as the editor names the kinds of root.
fn roots(literal_values: &[Value]) -> Vec<Value> {
    every_variant!(Root;
        Call => {
            // A column, a numeric, string or Boolean literal, or another root function.
            let mut called = vec![json!({ "kind": "column" })];
            called.extend(
                literal_values
                    .iter()
                    .map(|value| json!({ "kind": "literal", "literal": value["literal"] })),
            );
            called.extend(
                dageist_catalog::entries()
                    .iter()
                    .filter(|entry| {
                        is_root_kind(entry.kind())
                            && !["polars.col", "polars.lit"].contains(&entry.id().as_str())
                    })
                    .map(|entry| json!({ "kind": "function", "entry": entry.id().as_str() })),
            );
            called
        },
        Input => inputs()
            .iter()
            .filter_map(input_root)
            .map(|kind| json!({ "kind": kind })),
        Hole => [json!({ "kind": "hole" })],
    )
}

/// Every variant the step editor has to handle, as the view's census test reads it.
pub(crate) fn census() -> Value {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
    let literal_values = literal_values(questions);
    json!({
        "roots": roots(&literal_values),
        "literalValues": literal_values,
        "literalReadings": literal_readings(questions),
        "parameterKinds": kinds().into_iter().map(kind_word).collect::<Vec<_>>(),
        "valueTypes": ValueType::ALL.map(value_type_word),
        "parameterShapes": shapes().into_iter().map(shape_word).collect::<Vec<_>>(),
        "parameterForms": parameter_forms(),
        "optionKinds": kinds().into_iter().filter_map(option_word).collect::<Vec<_>>(),
        "defaultKinds": words(&defaults(), "kind"),
        "settingKinds": settings().iter().map(|setting| word(&setting_view(setting), "kind")).collect::<Vec<_>>(),
        "dtypeClasses": Representative::ALL.map(Representative::name).to_vec(),
        "resultLengths": plains(&ResultLength::ALL.map(result_length_view)),
        "afterKinds": afters().into_iter().map(after_word).collect::<Vec<_>>(),
        "conditionStates": plains(&ConditionState::ALL.map(condition_state_view)),
        "resolutions": words(&resolutions(), "kind"),
        "causes": words(&causes(), "kind"),
        "refusalSources": words(&sources(), "by"),
        "stages": plains(&Stage::ALL.map(stage_view)),
        "rules": Rule::ALL
            .iter()
            .map(|rule| json!({ "name": rule.name(), "statement": dageist_catalog::allowed::rule_statement(*rule) }))
            .collect::<Vec<_>>(),
        "notKnown": Unknown::ALL.map(|unknown| json!({ "name": unknown.name(), "because": unknown.to_string() })),
        "outcomes": words(&outcomes(), "status"),
        "rowsStates": words(&counts(), "kind"),
        "changes": plains(&Change::ALL.map(change_view)),
        "states": states(),
        "editAnswers": edit_answers(),
        "problemKinds": words(&problems(), "kind"),
        "thingKinds": words(&things(), "kind"),
        "valueKinds": plains(&value_kinds()),
        "wanted": plains(&wanted()),
        "inputKinds": words(&inputs(), "kind"),
        "origins": words(&origins(), "kind"),
        "cells": cells(),
    })
}

#[cfg(test)]
mod tests;
