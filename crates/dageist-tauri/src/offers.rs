//! Commands that answer what the step editor may offer: which calls an insertion
//! point accepts, which values fit a slot, how a string entered for
//! a slot parses, what an entry's options may be set to, and what a new step
//! starts with.
//!
//! The engine's tables of allowed combinations decide every answer, and the
//! engine parses every entered string; this module translates what the engine
//! says into serializable views and the view's requests into what the engine is
//! asked. The shapes mirror `OffersView`, `FitsView`, `ReadingsView` and
//! `OptionsView` in `ui/packages/host/src/contract.ts`, and `StepEntriesView`
//! for the steps that can be added.
//!
//! A request names where a call would stand the way the engine's walk reports
//! it: the positions that hold the expression, outermost first, and what the
//! expression has so far. The positions are the words the catalogue gives each
//! expression parameter, so the view never works out which context a slot
//! stands in.

use dageist_catalog::allowed::{
    Context, ContextPosition, Nested, Outer, Representative, ResultLength,
};
use dageist_catalog::{Applies, Entry, ValueType};
use dageist_editor::allowed::{
    self, After, ArgumentSlot, Candidate, ConditionState, InsertionPoint, Literal, LiteralTarget,
    Slot,
};
use dageist_editor::catalog::{self, StepFrame};
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::QuestionContext;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::budget::Work;
use crate::failure::{ErrorKind, ErrorView};
use crate::graph::workspace::Workspace;
use crate::report::{
    ConditionStateView, InsertionPointView, RefusalView, ResultLengthView, VerdictView,
    insertion_point_view, refusal_view, verdict_view,
};

/// Reads the position named by the word `name` out of `all`, by the word the
/// engine's tables give it.
fn named<'de, D: Deserializer<'de>, T: Copy>(
    deserializer: D,
    all: &[T],
    name_of: fn(T) -> &'static str,
    what: &str,
) -> Result<T, D::Error> {
    let name = String::deserialize(deserializer)?;
    all.iter()
        .copied()
        .find(|candidate| name_of(*candidate) == name)
        .ok_or_else(|| D::Error::custom(format!("{name:?} is not {what}")))
}

fn outer_named<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Outer, D::Error> {
    named(
        deserializer,
        &Outer::ALL,
        Outer::name,
        "a position of a step",
    )
}

fn nested_named<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Nested, D::Error> {
    named(
        deserializer,
        &Nested::ALL,
        Nested::name,
        "a position inside an expression",
    )
}

fn class_named<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Representative, D::Error> {
    let name = String::deserialize(deserializer)?;
    Representative::of_name(&name)
        .ok_or_else(|| D::Error::custom(format!("{name:?} is not a dtype the tables cover")))
}

/// A position that holds an expression: of a step, or inside an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ContextPositionRequest {
    /// A position of a step.
    Outer {
        #[serde(deserialize_with = "outer_named")]
        name: Outer,
    },
    /// A position inside an expression.
    Nested {
        #[serde(deserialize_with = "nested_named")]
        name: Nested,
    },
}

impl ContextPositionRequest {
    const fn position(self) -> ContextPosition {
        match self {
            Self::Outer { name } => ContextPosition::Outer(name),
            Self::Nested { name } => ContextPosition::Nested(name),
        }
    }
}

/// The context the expression found by following `context_positions`, outermost first,
/// stands in.
fn context_of(context_positions: &[ContextPositionRequest]) -> Result<Context, ErrorView> {
    let context_positions: Vec<ContextPosition> = context_positions
        .iter()
        .copied()
        .map(ContextPositionRequest::position)
        .collect();
    Context::from_context_positions(&context_positions).ok_or_else(|| {
        ErrorView::of(
            ErrorKind::UnknownName,
            "an expression is found by a position of a step first",
        )
    })
}

/// What an expression has so far, as a request names it; the same words as
/// the `after` the engine's walk reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum AfterRequest {
    /// No value yet: a call would be the root of the expression.
    Root,
    /// A value of a class of dtype and of a result length.
    Value {
        #[serde(deserialize_with = "class_named")]
        dtype: Representative,
        #[serde(rename = "resultLength")]
        result_length: ResultLengthView,
    },
    /// A condition that is not finished.
    Condition { state: ConditionStateView },
}

impl From<AfterRequest> for After {
    fn from(after: AfterRequest) -> Self {
        match after {
            AfterRequest::Root => Self::Root,
            AfterRequest::Value {
                dtype,
                result_length,
            } => Self::Value {
                dtype,
                result_length: match result_length {
                    ResultLengthView::Scalar => ResultLength::Scalar,
                    ResultLengthView::FrameLength => ResultLength::FrameLength,
                    ResultLengthView::Counted => ResultLength::Counted,
                },
            },
            AfterRequest::Condition { state } => Self::Condition(match state {
                ConditionStateView::When => ConditionState::When,
                ConditionStateView::Then => ConditionState::Then,
                ConditionStateView::ChainedWhen => ConditionState::ChainedWhen,
                ConditionStateView::ChainedThen => ConditionState::ChainedThen,
            }),
        }
    }
}

/// An insertion point of a call: the context positions that hold the expression, what it has so
/// far, and whether that is a scalar at schema resolution, as the walk reports it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InsertionPointRequest {
    #[serde(rename = "contextPositions")]
    context_positions: Vec<ContextPositionRequest>,
    after: AfterRequest,
    #[serde(rename = "scalarAtSchemaResolution")]
    scalar_at_schema_resolution: bool,
}

impl InsertionPointRequest {
    pub(crate) fn insertion_point(&self) -> Result<InsertionPoint, ErrorView> {
        Ok(
            InsertionPoint::new(context_of(&self.context_positions)?, self.after.into())
                .with_scalar_at_schema_resolution(self.scalar_at_schema_resolution),
        )
    }
}

/// A value that a list holds, that may be picked for a slot: the dtype of a column
/// or an input by the short name the engine reports.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum CandidateRequest {
    /// A column of the table the expression is read against.
    Column { dtype: String },
    /// A connected value or list.
    Input { dtype: String, list: bool },
}

/// The argument a candidate would be given: a parameter of a method that
/// is at `insertion_point`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ArgumentRequest {
    /// The method, by the identifier the catalogue gives it.
    entry: String,
    /// The parameter, by Python's name.
    parameter: String,
    /// The insertion point of the method.
    insertion_point: InsertionPointRequest,
}

/// One option of an entry that is already chosen.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChosenOptionRequest {
    /// The parameter, by Python's name.
    parameter: String,
    /// The word as the option table writes it: `true`, `false`, `unset`, or the
    /// word of a choice.
    word: String,
}

/// The type of literal a parameter takes, by the word the catalogue gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ValueTypeRequest {
    Integer,
    Float,
    String,
    Date,
    Any,
    AnyOrList,
}

impl From<ValueTypeRequest> for ValueType {
    fn from(value_type: ValueTypeRequest) -> Self {
        match value_type {
            ValueTypeRequest::Integer => Self::Integer,
            ValueTypeRequest::Float => Self::Float,
            ValueTypeRequest::String => Self::String,
            ValueTypeRequest::Date => Self::Date,
            ValueTypeRequest::Any => Self::Any,
            ValueTypeRequest::AnyOrList => Self::AnyOrList,
        }
    }
}

/// What a string is entered for: the kinds of parameter that take a literal,
/// written as the catalogue writes the kind of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum LiteralTargetRequest {
    /// An expression: an integer, float or string literal fits it.
    Expression,
    /// A literal of a type.
    Value {
        #[serde(rename = "type")]
        value_type: ValueTypeRequest,
    },
    /// A Polars duration string.
    Duration,
    /// A regular expression.
    Pattern,
    /// A time zone.
    TimeZone,
    /// A file, folder or cloud location.
    Path,
}

impl From<LiteralTargetRequest> for LiteralTarget {
    fn from(target: LiteralTargetRequest) -> Self {
        match target {
            LiteralTargetRequest::Expression => Self::Expression,
            LiteralTargetRequest::Value { value_type } => Self::Value(value_type.into()),
            LiteralTargetRequest::Duration => Self::Duration,
            LiteralTargetRequest::Pattern => Self::Pattern,
            LiteralTargetRequest::TimeZone => Self::TimeZone,
            LiteralTargetRequest::Path => Self::Path,
        }
    }
}

/// A literal that a call is given, an integer, a float, a string, a Boolean or a list, with the
/// words the engine shows it as: what the view puts in a block, since the view words no value of
/// its own. A list holds the views of its items, which are none of them a list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum LiteralView {
    Integer {
        value: i64,
        shown: String,
    },
    Float {
        value: f64,
        shown: String,
    },
    String {
        value: String,
        shown: String,
    },
    Boolean {
        value: bool,
        shown: String,
    },
    List {
        items: Vec<LiteralView>,
        shown: String,
    },
}

fn literal_view(literal: &Literal) -> LiteralView {
    let shown = literal.shown();
    match literal {
        Literal::Integer(value) => LiteralView::Integer {
            value: *value,
            shown,
        },
        Literal::Float(value) => LiteralView::Float {
            value: *value,
            shown,
        },
        Literal::String(value) => LiteralView::String {
            value: value.clone(),
            shown,
        },
        Literal::Boolean(value) => LiteralView::Boolean {
            value: *value,
            shown,
        },
        Literal::List(items) => LiteralView::List {
            items: items.iter().map(literal_view).collect(),
            shown,
        },
    }
}

/// What a method is given for its first parameter when it is added, when the
/// tables allow Polars' default there.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct DefaultArgumentView {
    parameter: &'static str,
    literal: LiteralView,
}

/// An entry and whether it may stand where the call was asked about.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryOfferView {
    entry: &'static str,
    verdict: VerdictView,
    /// What a method is given when it is added: only for a method that may
    /// stand, and has a default that the tables allow as its argument.
    argument: Option<DefaultArgumentView>,
    /// The first parameter a method that may stand starts without giving, which holds what
    /// Polars gives it when it is not given: the method is complete as it starts.
    left_out: Option<&'static str>,
    /// The parameters a method that may stand starts with as parameters to give, besides its
    /// argument: those a step must give and Polars gives no default.
    unset_parameters: Vec<&'static str>,
}

/// Every call, offered or refused at the insertion point.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OffersView {
    /// The insertion point of the call, as the engine took it.
    insertion_point: InsertionPointView,
    /// One for each entry, ordered by identifier.
    entries: Vec<EntryOfferView>,
}

/// A function and whether it may hold the expression so far as its first argument.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct WrapOfferView {
    entry: &'static str,
    verdict: VerdictView,
}

/// Every root function of an expression, offered or refused as the one that holds the
/// expression so far.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WrapsView {
    /// The insertion point of the expression so far, as the engine took it.
    insertion_point: InsertionPointView,
    /// One for each root function of an expression, ordered by identifier.
    entries: Vec<WrapOfferView>,
}

/// What the tables say of a candidate in a slot.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum FitView {
    /// The candidate has this class of dtype, and the tables judged it.
    #[serde(rename_all = "camelCase")]
    Judged {
        dtype: &'static str,
        verdict: VerdictView,
    },
    /// The candidate has no class of dtype the tables cover, so they say
    /// nothing of it.
    Unjudged { reason: String },
}

/// What the tables say of each candidate, in the order they were asked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct FitsView {
    fits: Vec<FitView>,
}

/// One way an entered string parses.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ReadingView {
    /// The string parses as this literal, which has this dtype where Polars gives it one, and
    /// what the tables say of it where a slot was given. The slot judges the literal the
    /// document would hold, which the document writes as a string where it holds no date, so a
    /// date reads with the dtype `Date` and is judged as the `String` that carries it.
    Read {
        literal: LiteralView,
        dtype: Option<&'static str>,
        /// Boxed, as a fit is much larger than the reason of a string that does not parse.
        fit: Option<Box<FitView>>,
    },
    /// The string does not parse as what it was entered for, for this reason.
    Unread { reason: String },
}

/// How a string entered for a slot parses, each way in the order the slot offers it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct ReadingsView {
    readings: Vec<ReadingView>,
}

/// One word an option may be set to, and why Polars refuses it, if it does.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct OptionWordView {
    word: String,
    refusal: Option<RefusalView>,
}

/// An option of an entry: its default, and the words it may be set to.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct OptionView {
    parameter: &'static str,
    /// The word the option has when it is not set.
    default: Option<String>,
    /// The word the option starts with when it is added: the first that is not
    /// the default and that Polars allows beside the options chosen; `None`
    /// where there is none.
    starter: Option<String>,
    /// Why the option cannot be added, where it has no starter.
    stuck: Option<RefusalView>,
    words: Vec<OptionWordView>,
}

/// The Boolean options and choices of an entry that have one word.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct OptionsView {
    options: Vec<OptionView>,
}

/// An entry of the list of steps that can be added.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct StepEntryView {
    entry: &'static str,
}

/// Which steps of the list can be added to a table.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct StepEntriesView {
    /// One for each step that can, ordered by identifier. What a new step holds is the engine's to
    /// say when it is added, as an edit, so this says only that it can be.
    entries: Vec<StepEntryView>,
}

fn entry_named(id: &str) -> Result<&'static Entry, ErrorView> {
    dageist_catalog::entry(id).ok_or_else(|| {
        ErrorView::of(
            ErrorKind::UnknownName,
            format!("the catalogue has no entry {id}"),
        )
    })
}

/// Every call, offered or refused at the insertion point that `request` names.
pub fn offers_view(
    request: &InsertionPointRequest,
    questions: QuestionContext<'_>,
) -> Result<OffersView, ErrorView> {
    let insertion_point = request.insertion_point()?;
    let entries = allowed::offers(&insertion_point, questions)?
        .into_iter()
        .map(|offer| {
            let entry = offer.entry();
            let argument = if offer.verdict().is_allowed() {
                allowed::default_argument(entry, &insertion_point, questions)?.map(|default| {
                    DefaultArgumentView {
                        parameter: default.parameter(),
                        literal: literal_view(default.literal()),
                    }
                })
            } else {
                None
            };
            let left_out = offer
                .verdict()
                .is_allowed()
                .then(|| allowed::left_out_at_start(entry))
                .flatten();
            let unset_parameters = if offer.verdict().is_allowed() {
                allowed::unset_parameters_at_root(entry)
            } else {
                Vec::new()
            };
            Ok(EntryOfferView {
                entry: entry.id().as_str(),
                verdict: verdict_view(offer.verdict()),
                argument,
                left_out,
                unset_parameters,
            })
        })
        .collect::<Result<_, EngineError>>()?;
    Ok(OffersView {
        insertion_point: insertion_point_view(&insertion_point),
        entries,
    })
}

/// Every root function of an expression, offered or refused as the one that holds, as its
/// first argument, the expression that has come to the insertion point that `request` names.
pub fn wraps_view(
    request: &InsertionPointRequest,
    questions: QuestionContext<'_>,
) -> Result<WrapsView, ErrorView> {
    let insertion_point = request.insertion_point()?;
    let entries = allowed::wraps(&insertion_point, questions)?
        .into_iter()
        .map(|offer| WrapOfferView {
            entry: offer.entry().id().as_str(),
            verdict: verdict_view(offer.verdict()),
        })
        .collect();
    Ok(WrapsView {
        insertion_point: insertion_point_view(&insertion_point),
        entries,
    })
}

/// The candidate a request names, or what the engine cannot judge of it.
fn candidate_of(request: &CandidateRequest) -> Result<Candidate, String> {
    let class = |name: &str| {
        Representative::of_name(name)
            .ok_or_else(|| format!("the tables cover no class of the dtype {name}"))
    };
    Ok(match request {
        CandidateRequest::Column { dtype } => Candidate::Column(class(dtype)?),
        CandidateRequest::Input { dtype, list } => Candidate::Input {
            dtype: class(dtype)?,
            result_length: if *list {
                ResultLength::Counted
            } else {
                ResultLength::Scalar
            },
        },
    })
}

/// The slot that an expression found by following `root_context_positions` and the argument
/// `argument` names stand in, or `None` where neither is given.
fn slot_of(
    root_context_positions: Option<&[ContextPositionRequest]>,
    argument: Option<&ArgumentRequest>,
) -> Result<Option<Slot<'static>>, ErrorView> {
    let context = root_context_positions.map(context_of).transpose()?;
    let insertion_point = argument
        .map(|argument| argument.insertion_point.insertion_point())
        .transpose()?;
    Ok(match (argument, insertion_point) {
        (Some(argument), Some(insertion_point)) => {
            let entry = entry_named(&argument.entry)?;
            let parameter = entry
                .parameters()
                .iter()
                .map(dageist_catalog::Parameter::name)
                .find(|name| *name == argument.parameter)
                .ok_or_else(|| {
                    ErrorView::of(
                        ErrorKind::UnknownName,
                        format!("{} has no parameter {}", argument.entry, argument.parameter),
                    )
                })?;
            Slot::new(
                context,
                Some(ArgumentSlot::new(entry, parameter, insertion_point)),
            )
        }
        _ => Slot::new(context, None),
    })
}

/// What the tables say of `candidate` in `slot`.
fn judged(
    candidate: &Candidate,
    slot: &Slot<'_>,
    questions: QuestionContext<'_>,
) -> Result<FitView, EngineError> {
    Ok(match allowed::fit(candidate, slot, questions)? {
        Some(found) => FitView::Judged {
            dtype: found.dtype().name(),
            verdict: verdict_view(found.verdict()),
        },
        None => FitView::Unjudged {
            reason: "Polars gives the literal no dtype the tables cover".to_owned(),
        },
    })
}

/// What the tables say of each of `candidates` in the slot: as an expression
/// found by following `root_context_positions`, and as the argument `argument` names, when they
/// are given.
pub fn fits_view(
    root_context_positions: Option<&[ContextPositionRequest]>,
    argument: Option<&ArgumentRequest>,
    candidates: &[CandidateRequest],
    questions: QuestionContext<'_>,
) -> Result<FitsView, ErrorView> {
    let slot = slot_of(root_context_positions, argument)?.ok_or_else(|| {
        ErrorView::of(
            ErrorKind::UnknownName,
            "a slot is a position of an expression, an argument of a method, or both",
        )
    })?;
    let fits = candidates
        .iter()
        .map(|request| match candidate_of(request) {
            Err(reason) => Ok(FitView::Unjudged { reason }),
            Ok(candidate) => judged(&candidate, &slot, questions),
        })
        .collect::<Result<_, EngineError>>()?;
    Ok(FitsView { fits })
}

/// How `entered` parses for `target`, each way the engine parses it, and for each that parses,
/// what the tables say of it in the slot an expression found by following `root_context_positions`
/// and the argument `argument` name, when either is given.
pub fn read_view(
    entered: &str,
    target: LiteralTargetRequest,
    root_context_positions: Option<&[ContextPositionRequest]>,
    argument: Option<&ArgumentRequest>,
    questions: QuestionContext<'_>,
) -> Result<ReadingsView, ErrorView> {
    let slot = slot_of(root_context_positions, argument)?;
    let readings = allowed::read_literal(entered, target.into(), questions)?
        .into_iter()
        .map(|reading| {
            Ok(match reading {
                Ok(read) => ReadingView::Read {
                    literal: literal_view(read.literal()),
                    dtype: read.dtype().map(Representative::name),
                    fit: slot
                        .as_ref()
                        .map(|slot| {
                            judged(&Candidate::Literal(read.literal().clone()), slot, questions)
                        })
                        .transpose()?
                        .map(Box::new),
                },
                Err(unread) => ReadingView::Unread {
                    reason: unread.to_string(),
                },
            })
        })
        .collect::<Result<_, EngineError>>()?;
    Ok(ReadingsView { readings })
}

/// The Boolean options and choices of the entry `entry` that have one word, each with its default
/// and what Polars says of every word it may be set to, beside the options already
/// `chosen`.
pub fn options_view(entry: &str, chosen: &[ChosenOptionRequest]) -> Result<OptionsView, ErrorView> {
    let entry = entry_named(entry)?;
    for option in chosen {
        if !entry
            .parameters()
            .iter()
            .any(|parameter| parameter.name() == option.parameter)
        {
            return Err(ErrorView::of(
                ErrorKind::UnknownName,
                format!(
                    "{} has no parameter {}",
                    entry.id().as_str(),
                    option.parameter
                ),
            ));
        }
    }
    let chosen: Vec<(&str, &str)> = chosen
        .iter()
        .map(|option| (option.parameter.as_str(), option.word.as_str()))
        .collect();
    let options = allowed::option_offers(entry, &chosen)
        .into_iter()
        .map(|option| OptionView {
            parameter: option.parameter(),
            default: option.default_word().map(str::to_owned),
            starter: option.starter().map(str::to_owned),
            stuck: option.stuck().as_ref().map(refusal_view),
            words: option
                .words()
                .iter()
                .map(|word| OptionWordView {
                    word: word.word().to_owned(),
                    refusal: word.refusal().map(refusal_view),
                })
                .collect(),
        })
        .collect();
    Ok(OptionsView { options })
}

/// Which steps of the list can be added to a table of `columns`, with the connected `tables` it
/// can bring in. The engine decides it.
pub fn step_entries_view(columns: &[String], tables: &[String]) -> StepEntriesView {
    let frame = StepFrame {
        columns,
        schema: None,
        tables,
    };
    let entries = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Frame)
        .filter(|entry| catalog::step_entry(entry, &frame).is_some())
        .map(|entry| StepEntryView {
            entry: entry.id().as_str(),
        })
        .collect();
    StepEntriesView { entries }
}

/// Answers which calls may stand at the insertion point `insertion_point`, asking the engine of
/// `workspace`. Both transports answer through it.
pub fn offers_answer(
    workspace: &Workspace,
    insertion_point: &InsertionPointRequest,
) -> Result<OffersView, ErrorView> {
    let request = Work::Question.request();
    offers_view(
        insertion_point,
        QuestionContext::new(workspace.engine(), &request),
    )
}

/// Answers which functions may hold the expression that has come to `insertion_point`, asking the
/// engine of `workspace`. Both transports answer through it.
pub fn wraps_answer(
    workspace: &Workspace,
    insertion_point: &InsertionPointRequest,
) -> Result<WrapsView, ErrorView> {
    let request = Work::Question.request();
    wraps_view(
        insertion_point,
        QuestionContext::new(workspace.engine(), &request),
    )
}

/// Answers which of `candidates` fit a slot, asking the engine of `workspace`. Both transports
/// answer through it.
pub fn fits_answer(
    workspace: &Workspace,
    root_context_positions: Option<&[ContextPositionRequest]>,
    argument: Option<&ArgumentRequest>,
    candidates: &[CandidateRequest],
) -> Result<FitsView, ErrorView> {
    let request = Work::Question.request();
    fits_view(
        root_context_positions,
        argument,
        candidates,
        QuestionContext::new(workspace.engine(), &request),
    )
}

/// Answers how the string `entered` parses for `target`, asking the engine of `workspace`. Both
/// transports answer through it.
pub fn readings_answer(
    workspace: &Workspace,
    entered: &str,
    target: LiteralTargetRequest,
    root_context_positions: Option<&[ContextPositionRequest]>,
    argument: Option<&ArgumentRequest>,
) -> Result<ReadingsView, ErrorView> {
    let request = Work::Question.request();
    read_view(
        entered,
        target,
        root_context_positions,
        argument,
        QuestionContext::new(workspace.engine(), &request),
    )
}

/// Answers which calls may stand where an expression found by following
/// `context_positions`, outermost first, has `after`, which is a scalar at schema resolution where
/// `scalar_at_schema_resolution` is true.
#[tauri::command]
pub async fn offers_at<R: Runtime>(
    app: AppHandle<R>,
    context_positions: Vec<ContextPositionRequest>,
    after: AfterRequest,
    scalar_at_schema_resolution: bool,
) -> Result<OffersView, ErrorView> {
    let insertion_point = InsertionPointRequest {
        context_positions,
        after,
        scalar_at_schema_resolution,
    };
    crate::native_ipc::blocking(move || offers_answer(&app.state::<Workspace>(), &insertion_point))
        .await
}

/// Answers which functions may hold, as their first argument, the expression found by following
/// `context_positions`, outermost first, as it stands so far, where it has `after`, which is a
/// scalar at schema resolution where `scalar_at_schema_resolution` is true.
#[tauri::command]
pub async fn wraps_at<R: Runtime>(
    app: AppHandle<R>,
    context_positions: Vec<ContextPositionRequest>,
    after: AfterRequest,
    scalar_at_schema_resolution: bool,
) -> Result<WrapsView, ErrorView> {
    let insertion_point = InsertionPointRequest {
        context_positions,
        after,
        scalar_at_schema_resolution,
    };
    crate::native_ipc::blocking(move || wraps_answer(&app.state::<Workspace>(), &insertion_point))
        .await
}

/// Answers which of `candidates` fit a slot: an expression at the insertion point
/// `root_context_positions` gives, the argument `argument` names, or both.
#[tauri::command]
pub async fn candidate_fits<R: Runtime>(
    app: AppHandle<R>,
    root_context_positions: Option<Vec<ContextPositionRequest>>,
    argument: Option<ArgumentRequest>,
    candidates: Vec<CandidateRequest>,
) -> Result<FitsView, ErrorView> {
    crate::native_ipc::blocking(move || {
        fits_answer(
            &app.state::<Workspace>(),
            root_context_positions.as_deref(),
            argument.as_ref(),
            &candidates,
        )
    })
    .await
}

/// Answers how the string `text` parses entered for `target`, and where a slot is given, whether
/// each reading fits it: an expression at the insertion point `root_context_positions` gives, the
/// argument `argument` names, or both.
#[tauri::command]
pub async fn read_literal<R: Runtime>(
    app: AppHandle<R>,
    text: String,
    target: LiteralTargetRequest,
    root_context_positions: Option<Vec<ContextPositionRequest>>,
    argument: Option<ArgumentRequest>,
) -> Result<ReadingsView, ErrorView> {
    crate::native_ipc::blocking(move || {
        readings_answer(
            &app.state::<Workspace>(),
            &text,
            target,
            root_context_positions.as_deref(),
            argument.as_ref(),
        )
    })
    .await
}

/// Answers what the Boolean options and choices of `entry` that have one word may be set to, beside
/// the options already `chosen`. A list, as `week_mask` is, has no one word.
#[tauri::command(async)]
pub fn option_offers(
    entry: String,
    chosen: Vec<ChosenOptionRequest>,
) -> Result<OptionsView, ErrorView> {
    options_view(&entry, &chosen)
}

/// Answers what each step of the list starts with when it is added to a table of `columns`,
/// with the connected `tables` it can bring in.
#[tauri::command(async)]
pub fn step_entries(columns: Vec<String>, tables: Vec<String>) -> StepEntriesView {
    step_entries_view(&columns, &tables)
}

#[cfg(test)]
mod tests;
