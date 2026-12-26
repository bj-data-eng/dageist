//! A transform's step document, which the core's session holds, and the edits that change it.
//!
//! The session holds each transform's document and its revision. A window asks for both with
//! `node_document`, naming the transform, and changes the document by sending an edit with the
//! revision it was made against: the host refuses one made against another revision, so a
//! location from an earlier document never lands on a step that has taken its identifier.
//! Each edit is a call of the engine's editing API, which the engine checks as it makes
//! it; this module only reads the request and writes the answer. The shapes mirror
//! `DocumentStateView`, `EditAnswerView` and the types beside them in
//! `ui/packages/host/src/contract.ts`.
//!
//! One command takes every edit, tagged by its `kind`, so that the check of the revision,
//! the run of the edited document and the answer are written once, not for each edit the
//! engine makes.
//!
//! The document the view receives is not its JSON text: it is a tree of the calls the
//! document holds, with the words the engine shows each integer and float as, so that the view
//! formats no value and never reads an integer or a float it cannot hold.

use std::time::{SystemTime, UNIX_EPOCH};

use dageist::{CheckedSeed, DocumentError, Request, Seed, Stale, WorkedCacheStage};
use dageist_editor::allowed::{InsertionPoint, Literal};
use dageist_editor::catalog::{StepFrame, starts_from_the_schema};
use dageist_editor::document::RunError;
use dageist_editor::document::{
    Document, EditError, EditProblem, Start, Thing, ValueKind, Wanted, column_expression,
    column_root, literal_expression,
};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    Call, EngineContext, Expression, GraphEngine, Inputs, Root, Schema, TimeZonePolicy, Value,
};
use serde::{Deserialize, Serialize};

use crate::budget::Work;
use crate::dtype::DtypeView;
use crate::failure::{ErrorKind, ErrorView};
use crate::graph::known_id;
use crate::graph::workspace::{WorkedSnapshot, Workspace};
use crate::offers::InsertionPointRequest;
use crate::report::{EditLocation, LocationView, RunView, location_view};

/// One call of the document: the entry of the catalogue it uses and the arguments it was
/// given, each by Python's name for its parameter, in the order they were given.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CallView {
    entry: String,
    arguments: Vec<NamedArgumentView>,
}

/// The argument given for one parameter of a call.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NamedArgumentView {
    parameter: String,
    value: ArgumentView,
}

/// The root of an expression.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RootView {
    /// A call of a function that makes an expression, or `polars.when`.
    Call { call: CallView },
    /// A connected value or list, by name.
    Input { name: String },
    /// An expression still to be picked.
    Hole,
}

/// One entry of pairs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PairView {
    key: ArgumentView,
    value: ArgumentView,
}

/// What an argument is. An integer or a float is not sent as a JSON number: the view draws the
/// words the engine shows it as, and never needs to read it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ArgumentView {
    /// An expression: its root, then its methods, in `methods`.
    Expression {
        root: RootView,
        methods: Vec<CallView>,
    },
    /// Names of input columns.
    Columns { names: Vec<String> },
    /// The name of a field of a struct.
    Field { name: String },
    /// An integer, as the engine shows it.
    Integer { shown: String },
    /// A float, as the engine shows it.
    Float { shown: String },
    /// A string.
    String { value: String },
    /// True, false, or unset.
    Boolean { value: Option<bool> },
    /// One word of a closed set.
    Choice { word: String },
    /// A dtype, by its parts.
    Dtype { dtype: DtypeView },
    /// A duration string.
    Duration { value: String },
    /// A regular expression, as typed.
    Pattern { value: String },
    /// A time zone as typed, or `None`.
    TimeZone { zone: Option<String> },
    /// The name of a connected table.
    Table { name: String },
    /// A file, folder or cloud location.
    Path { value: String },
    /// Key and value entries.
    Pairs { pairs: Vec<PairView> },
    /// An ordered list.
    List { items: Vec<ArgumentView> },
    /// Python's `None`, of a parameter that takes it as a value of its own.
    PythonNone,
}

/// One step of the document: its call, and, for a step that groups, the calls on the group by that
/// follow the call that groups, which an expression holds as its `methods`. A step that does not
/// group has none.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepView {
    id: String,
    call: CallView,
    methods: Vec<CallView>,
}

/// What a query starts from where it is not the connected table.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StartView {
    /// An empty table.
    Empty,
    /// A reader of a file, by its identifier and its call.
    Reader { id: String, call: CallView },
}

/// The writer of a query, by its identifier and its call.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WriterView {
    id: String,
    call: CallView,
}

/// The start of a query, its steps, in the order they run, and its writer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentView {
    /// `None` where the query starts from the connected table.
    start: Option<StartView>,
    steps: Vec<StepView>,
    /// `None` where the query ends in no writer.
    writer: Option<WriterView>,
}

fn call_view(call: &Call) -> CallView {
    CallView {
        entry: call.entry_id().to_owned(),
        arguments: call
            .arguments()
            .iter()
            .map(|named_argument| NamedArgumentView {
                parameter: named_argument.parameter().to_owned(),
                value: argument_view(named_argument.value()),
            })
            .collect(),
    }
}

fn expression_view(expression: &Expression) -> ArgumentView {
    ArgumentView::Expression {
        root: match expression.root() {
            Root::Call(call) => RootView::Call {
                call: call_view(call),
            },
            Root::Input(name) => RootView::Input { name: name.clone() },
            Root::Hole => RootView::Hole,
        },
        methods: expression.methods().iter().map(call_view).collect(),
    }
}

fn argument_view(value: &Value) -> ArgumentView {
    match value {
        Value::Expression(expression) => expression_view(expression),
        Value::Columns(names) => ArgumentView::Columns {
            names: names.clone(),
        },
        Value::Field(name) => ArgumentView::Field { name: name.clone() },
        Value::Integer(integer) => ArgumentView::Integer {
            shown: Literal::Integer(*integer).shown(),
        },
        Value::Float(float) => ArgumentView::Float {
            shown: Literal::Float(*float).shown(),
        },
        Value::String(value) => ArgumentView::String {
            value: value.clone(),
        },
        Value::Boolean(value) => ArgumentView::Boolean { value: *value },
        Value::Choice(word) => ArgumentView::Choice { word: word.clone() },
        Value::Dtype(dtype) => ArgumentView::Dtype {
            dtype: dtype.into(),
        },
        Value::Duration(duration) => ArgumentView::Duration {
            value: duration.clone(),
        },
        Value::Pattern(pattern) => ArgumentView::Pattern {
            value: pattern.clone(),
        },
        Value::TimeZone(zone) => ArgumentView::TimeZone { zone: zone.clone() },
        Value::Table(name) => ArgumentView::Table { name: name.clone() },
        Value::Path(path) => ArgumentView::Path {
            value: path.clone(),
        },
        Value::Pairs(pairs) => ArgumentView::Pairs {
            pairs: pairs
                .iter()
                .map(|(key, value)| PairView {
                    key: argument_view(key),
                    value: argument_view(value),
                })
                .collect(),
        },
        Value::List(items) => ArgumentView::List {
            items: items.iter().map(argument_view).collect(),
        },
        Value::None => ArgumentView::PythonNone,
    }
}

/// The view of `document`.
pub fn document_view(document: &Document) -> DocumentView {
    DocumentView {
        start: match document.start() {
            Start::ConnectedTable => None,
            Start::Empty => Some(StartView::Empty),
            Start::Reader(reader) => Some(StartView::Reader {
                id: reader.id().as_str().to_owned(),
                call: call_view(reader.call()),
            }),
        },
        steps: document
            .steps()
            .iter()
            .map(|step| StepView {
                id: step.id().as_str().to_owned(),
                call: call_view(step.call()),
                methods: step.methods().iter().map(call_view).collect(),
            })
            .collect(),
        writer: document.writer().map(|writer| WriterView {
            id: writer.id().as_str().to_owned(),
            call: call_view(writer.call()),
        }),
    }
}

/// What a window needs to draw the node's steps: the document, the revision it is at, the
/// revision of the graph the report was made at, and what running it reported.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentStateView {
    revision: u64,
    /// The revision of the graph whose inputs the report was made from. A window that has seen a
    /// newer graph revision does not take a report made at an older one.
    graph_revision: u64,
    document: DocumentView,
    run: RunView,
}

// -- What an edit is asked for -------------------------------------------------------------

/// A literal that an expression is made of: an integer, a float, a string, a Boolean or a list. A
/// list holds no item that is a list: the model refuses one that is.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum LiteralRequest {
    Integer { value: i64 },
    Float { value: f64 },
    String { value: String },
    Boolean { value: bool },
    List { items: Vec<LiteralRequest> },
}

impl LiteralRequest {
    fn literal(&self) -> Literal {
        match self {
            Self::Integer { value } => Literal::Integer(*value),
            Self::Float { value } => Literal::Float(*value),
            Self::String { value } => Literal::String(value.clone()),
            Self::Boolean { value } => Literal::Boolean(*value),
            Self::List { items } => Literal::List(items.iter().map(Self::literal).collect()),
        }
    }
}

/// An expression of one word, which an edit puts at a location.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ExpressionRequest {
    /// An expression still to be picked.
    Hole,
    /// The column called `name`.
    Column { name: String },
    /// The connected input called `name`.
    Input { name: String },
    /// A literal.
    Literal { literal: LiteralRequest },
}

impl ExpressionRequest {
    fn expression(&self) -> Result<Expression, ErrorView> {
        match self {
            Self::Hole => Ok(Expression::hole()),
            Self::Column { name } => column_expression(name.as_str()),
            Self::Input { name } => Ok(Expression::input(name.as_str())),
            Self::Literal { literal } => literal_expression(&literal.literal()),
        }
        .map_err(|refusal| ErrorView::of(ErrorKind::Failed, refusal.to_string()))
    }
}

/// The root of an expression, for an edit that changes only the root.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum RootRequest {
    Hole,
    Input {
        name: String,
    },
    Column {
        name: String,
    },
    /// A literal, which an expression that has methods is retyped by.
    Literal {
        literal: LiteralRequest,
    },
}

impl RootRequest {
    fn root(&self) -> Result<Root, ErrorView> {
        match self {
            Self::Hole => Ok(Root::Hole),
            Self::Input { name } => Ok(Root::Input(name.clone())),
            Self::Column { name } => column_root(name.as_str())
                .map_err(|refusal| ErrorView::of(ErrorKind::Failed, refusal.to_string())),
            Self::Literal { literal } => literal_expression(&literal.literal())
                .map(|made| made.root().clone())
                .map_err(|refusal| ErrorView::of(ErrorKind::Failed, refusal.to_string())),
        }
    }
}

/// One entry of pairs in a request.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairRequest {
    key: ValueRequest,
    value: ValueRequest,
}

/// An argument that an edit gives a parameter. Its kind is the kind of the parameter it is
/// for, as the catalogue gives it; the model refuses an argument of another kind.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ValueRequest {
    Expression { expression: ExpressionRequest },
    Columns { names: Vec<String> },
    Field { name: String },
    Integer { value: i64 },
    Float { value: f64 },
    String { value: String },
    Boolean { value: Option<bool> },
    Choice { word: String },
    Dtype { dtype: DtypeView },
    Duration { value: String },
    Pattern { value: String },
    TimeZone { zone: Option<String> },
    Table { name: String },
    Path { value: String },
    Pairs { pairs: Vec<PairRequest> },
    List { items: Vec<ValueRequest> },
    PythonNone {},
}

impl ValueRequest {
    fn value(&self, policy: TimeZonePolicy) -> Result<Value, ErrorView> {
        Ok(match self {
            Self::Expression { expression } => Value::Expression(expression.expression()?),
            Self::Columns { names } => Value::Columns(names.clone()),
            Self::Field { name } => Value::Field(name.clone()),
            Self::Integer { value } => Value::Integer(*value),
            Self::Float { value } => Value::Float(*value),
            Self::String { value } => Value::String(value.clone()),
            Self::Boolean { value } => Value::Boolean(*value),
            Self::Choice { word } => Value::Choice(word.clone()),
            Self::Dtype { dtype } => Value::Dtype(dtype.dtype(policy)?),
            Self::Duration { value: duration } => Value::Duration(duration.clone()),
            Self::Pattern { value: pattern } => Value::Pattern(pattern.clone()),
            Self::TimeZone { zone } => Value::TimeZone(zone.clone()),
            Self::Table { name } => Value::Table(name.clone()),
            Self::Path { value: path } => Value::Path(path.clone()),
            Self::Pairs { pairs } => Value::Pairs(
                pairs
                    .iter()
                    .map(|pair| Ok((pair.key.value(policy)?, pair.value.value(policy)?)))
                    .collect::<Result<_, ErrorView>>()?,
            ),
            Self::List { items } => Value::List(
                items
                    .iter()
                    .map(|item| item.value(policy))
                    .collect::<Result<_, _>>()?,
            ),
            Self::PythonNone {} => Value::None,
        })
    }
}

/// The table a new step starts on, and the tables it can bring in.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FrameRequest {
    columns: Vec<String>,
    tables: Vec<String>,
}

/// One edit of the document, by the engine's name for it, with the location it is made at.
/// Each is a call of the engine's editing API on the document the host holds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum EditRequest {
    /// A new step of an entry, started as the catalogue starts it, as the `at`th.
    AddStep {
        at: usize,
        entry: String,
        frame: FrameRequest,
    },
    /// Another entry for a step, started afresh.
    SwapStep {
        step: EditLocation,
        entry: String,
        frame: FrameRequest,
    },
    /// A step taken away.
    RemoveStep { step: EditLocation },
    /// A step moved to the position `to`.
    MoveStep { step: EditLocation, to: usize },
    /// An argument set.
    SetArgument {
        location: EditLocation,
        value: ValueRequest,
    },
    /// An argument taken away.
    ClearArgument { location: EditLocation },
    /// An option added with what the catalogue starts it with.
    AddOption {
        call: EditLocation,
        parameter: String,
    },
    /// One value of a parameter that holds one for each item of another.
    SetForItem {
        call: EditLocation,
        parameter: String,
        item: usize,
        value: ValueRequest,
    },
    /// An item put into a list.
    InsertItem {
        list: EditLocation,
        at: usize,
        item: ValueRequest,
    },
    /// An item taken out of a list.
    RemoveItem { item: EditLocation },
    /// An item of a list moved to the position `to`.
    MoveItem { item: EditLocation, to: usize },
    /// A new test put into a list of conditions.
    InsertPredicate { list: EditLocation, at: usize },
    /// A new group of a function that groups tests put into a list of conditions.
    InsertGroup {
        list: EditLocation,
        at: usize,
        entry: String,
    },
    /// Every test of a list of conditions made the tests of one group.
    GroupItems { list: EditLocation, entry: String },
    /// A group taken apart into the list of conditions it stands in.
    UngroupItem { item: EditLocation },
    /// A group made a group of another function, with the tests it held.
    SwapGroup { group: EditLocation, entry: String },
    /// A further case put into a condition whose root is `when`.
    InsertCase { condition: EditLocation, at: usize },
    /// A further case taken away from a condition whose root is `when`.
    RemoveCase { condition: EditLocation, at: usize },
    /// An entry put into pairs.
    InsertPair {
        pairs: EditLocation,
        at: usize,
        key: ValueRequest,
        value: ValueRequest,
    },
    /// An entry taken out of pairs.
    RemovePair { pair: EditLocation },
    /// An entry of pairs moved to the position `to`.
    MovePair { pair: EditLocation, to: usize },
    /// The root of an expression, changed.
    SetRoot {
        expression: EditLocation,
        root: RootRequest,
    },
    /// An expression given a root function.
    SetRootFunction {
        expression: EditLocation,
        entry: String,
    },
    /// The expression up to a method, or its root alone, made the first argument of a root
    /// function, which takes the place of that part.
    WrapExpression {
        location: EditLocation,
        entry: String,
    },
    /// A method put into an expression.
    InsertMethod {
        expression: EditLocation,
        at: usize,
        entry: String,
        #[serde(rename = "insertionPoint")]
        insertion_point: Option<InsertionPointRequest>,
    },
    /// A method swapped for another method.
    SwapMethod {
        method: EditLocation,
        entry: String,
        #[serde(rename = "insertionPoint")]
        insertion_point: Option<InsertionPointRequest>,
    },
    /// A method taken away.
    RemoveMethod { method: EditLocation },
    /// A method moved to the position `to`.
    MoveMethod { method: EditLocation, to: usize },
    /// A call of a group by, such as `having`, put into a step that groups.
    InsertGroupCall {
        step: EditLocation,
        at: usize,
        entry: String,
    },
    /// A call of a group by made a call of another entry.
    SwapGroupCall { call: EditLocation, entry: String },
    /// A call of a group by taken away.
    RemoveGroupCall { call: EditLocation },
}

fn bad_location(error: impl std::fmt::Display) -> ErrorView {
    ErrorView::of(ErrorKind::UnknownName, format!("a location: {error}"))
}

/// The result of an edit: the edited document, or why the engine refused it. A request the host
/// cannot parse as an edit is not either: it is a failed command.
type Made = Result<Document, EditError>;

impl EditRequest {
    /// The position of the step this edit adds with the columns and dtypes of its table, which
    /// [`make`](Self::make) then needs: see [`starts_from_the_schema`].
    fn starts_from_the_schema_at(&self) -> Option<usize> {
        match self {
            Self::AddStep { at, entry, .. } if starts_from_the_schema(entry) => Some(*at),
            Self::SwapStep { step, entry, .. } if starts_from_the_schema(entry) => {
                Some(step.location().ok()?.step_index()?)
            }
            _ => None,
        }
    }

    /// Makes the edit on `document`, whose table before the step it adds is `schema`, where the
    /// step starts from it.
    ///
    /// # Errors
    ///
    /// When the request names a location, a dtype or a position the engine has no word for: that is
    /// no edit of the engine's to refuse.
    fn make(
        &self,
        document: &Document,
        schema: Option<&Schema>,
        questions: QuestionContext<'_>,
    ) -> Result<Made, ErrorView> {
        let policy = questions.time_zone_policy();
        let location = |view: &EditLocation| view.location().map_err(bad_location);
        let insertion_point_of =
            |request: &Option<InsertionPointRequest>| -> Result<Option<InsertionPoint>, ErrorView> {
                request
                    .as_ref()
                    .map(InsertionPointRequest::insertion_point)
                    .transpose()
            };
        Ok(match self {
            Self::AddStep { at, entry, frame } => document.add_step(
                *at,
                entry,
                &StepFrame {
                    columns: &frame.columns,
                    schema,
                    tables: &frame.tables,
                },
            ),
            Self::SwapStep { step, entry, frame } => document.swap_step(
                &location(step)?,
                entry,
                &StepFrame {
                    columns: &frame.columns,
                    schema,
                    tables: &frame.tables,
                },
            ),
            Self::RemoveStep { step } => document.remove_step(&location(step)?),
            Self::MoveStep { step, to } => document.move_step(&location(step)?, *to),
            Self::SetArgument {
                location: at,
                value,
            } => document.set_argument(&location(at)?, value.value(policy)?),
            Self::ClearArgument { location: at } => document.clear_argument(&location(at)?),
            Self::AddOption { call, parameter } => document.add_option(&location(call)?, parameter),
            Self::SetForItem {
                call,
                parameter,
                item,
                value,
            } => document.set_for_item(&location(call)?, parameter, *item, value.value(policy)?),
            Self::InsertItem { list, at, item } => {
                document.insert_item(&location(list)?, *at, item.value(policy)?)
            }
            Self::RemoveItem { item } => document.remove_item(&location(item)?),
            Self::MoveItem { item, to } => document.move_item(&location(item)?, *to),
            Self::InsertPredicate { list, at } => document.insert_predicate(&location(list)?, *at),
            Self::InsertGroup { list, at, entry } => {
                document.insert_group(&location(list)?, *at, entry)
            }
            Self::GroupItems { list, entry } => document.group_items(&location(list)?, entry),
            Self::UngroupItem { item } => document.ungroup_item(&location(item)?),
            Self::SwapGroup { group, entry } => document.swap_group(&location(group)?, entry),
            Self::InsertCase { condition, at } => document.insert_case(&location(condition)?, *at),
            Self::RemoveCase { condition, at } => document.remove_case(&location(condition)?, *at),
            Self::InsertPair {
                pairs,
                at,
                key,
                value,
            } => document.insert_pair(
                &location(pairs)?,
                *at,
                key.value(policy)?,
                value.value(policy)?,
            ),
            Self::RemovePair { pair } => document.remove_pair(&location(pair)?),
            Self::MovePair { pair, to } => document.move_pair(&location(pair)?, *to),
            Self::SetRoot { expression, root } => {
                document.set_root(&location(expression)?, root.root()?)
            }
            Self::SetRootFunction { expression, entry } => {
                document.set_root_function(&location(expression)?, entry)
            }
            Self::WrapExpression {
                location: at,
                entry,
            } => document.wrap_expression(&location(at)?, entry),
            Self::InsertMethod {
                expression,
                at,
                entry,
                insertion_point: requested,
            } => document.insert_method(
                &location(expression)?,
                *at,
                entry,
                insertion_point_of(requested)?.as_ref(),
                questions,
            ),
            Self::SwapMethod {
                method,
                entry,
                insertion_point: requested,
            } => document.swap_method(
                &location(method)?,
                entry,
                insertion_point_of(requested)?.as_ref(),
                questions,
            ),
            Self::RemoveMethod { method } => document.remove_method(&location(method)?),
            Self::MoveMethod { method, to } => document.move_method(&location(method)?, *to),
            Self::InsertGroupCall { step, at, entry } => {
                document.insert_group_call(&location(step)?, *at, entry)
            }
            Self::SwapGroupCall { call, entry } => {
                document.swap_group_call(&location(call)?, entry)
            }
            Self::RemoveGroupCall { call } => document.remove_group_call(&location(call)?),
        })
    }
}

// -- Why an edit was refused ---------------------------------------------------------------

/// What a value is, by the word the engine's list gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ValueKindView {
    Expression,
    Columns,
    Field,
    Integer,
    Float,
    String,
    Boolean,
    Choice,
    Dtype,
    Duration,
    Pattern,
    TimeZone,
    Table,
    Path,
    Pairs,
    List,
    PythonNone,
}

pub(crate) const fn value_kind_view(kind: ValueKind) -> ValueKindView {
    match kind {
        ValueKind::Expression => ValueKindView::Expression,
        ValueKind::Columns => ValueKindView::Columns,
        ValueKind::Field => ValueKindView::Field,
        ValueKind::Integer => ValueKindView::Integer,
        ValueKind::Float => ValueKindView::Float,
        ValueKind::String => ValueKindView::String,
        ValueKind::Boolean => ValueKindView::Boolean,
        ValueKind::Choice => ValueKindView::Choice,
        ValueKind::Dtype => ValueKindView::Dtype,
        ValueKind::Duration => ValueKindView::Duration,
        ValueKind::Pattern => ValueKindView::Pattern,
        ValueKind::TimeZone => ValueKindView::TimeZone,
        ValueKind::Table => ValueKindView::Table,
        ValueKind::Path => ValueKindView::Path,
        ValueKind::Pairs => ValueKindView::Pairs,
        ValueKind::List => ValueKindView::List,
        ValueKind::PythonNone => ValueKindView::PythonNone,
    }
}

#[cfg(test)]
impl ValueKindView {
    /// Every kind, in the order the contract lists them, for the vocabulary snapshot.
    pub(crate) const ALL: [Self; 17] = [
        Self::Expression,
        Self::Columns,
        Self::Field,
        Self::Integer,
        Self::Float,
        Self::String,
        Self::Boolean,
        Self::Choice,
        Self::Dtype,
        Self::Duration,
        Self::Pattern,
        Self::TimeZone,
        Self::Table,
        Self::Path,
        Self::Pairs,
        Self::List,
        Self::PythonNone,
    ];
}

/// What a location names, by the word the engine's list gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum ThingView {
    Step,
    Start,
    Writer,
    Call,
    Parameter,
    Item,
    Key,
    PairValue,
    Root,
    Method,
    ExpressionWithoutCall,
    /// An argument of this kind.
    #[serde(rename_all = "camelCase")]
    Value {
        of: ValueKindView,
    },
}

const fn thing_view(thing: Thing) -> ThingView {
    match thing {
        Thing::Step => ThingView::Step,
        Thing::Start => ThingView::Start,
        Thing::Writer => ThingView::Writer,
        Thing::Call => ThingView::Call,
        Thing::Parameter => ThingView::Parameter,
        Thing::Item => ThingView::Item,
        Thing::Key => ThingView::Key,
        Thing::PairValue => ThingView::PairValue,
        Thing::Root => ThingView::Root,
        Thing::Method => ThingView::Method,
        Thing::ExpressionWithoutCall => ThingView::ExpressionWithoutCall,
        Thing::Value(kind) => ThingView::Value {
            of: value_kind_view(kind),
        },
    }
}

#[cfg(test)]
impl ThingView {
    /// Every word that is not a kind of value, in the order the contract lists them.
    pub(crate) const KINDS: [&'static str; 12] = [
        "step",
        "start",
        "writer",
        "call",
        "parameter",
        "item",
        "key",
        "pairValue",
        "root",
        "method",
        "expressionWithoutCall",
        "value",
    ];
}

/// What an edit needs the location to name, by the word the engine's list gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum WantedView {
    Call,
    Argument,
    Parameter,
    Item,
    PairPart,
    Method,
    GroupCall,
    Expression,
    List,
    Pairs,
    PartOfStep,
}

const fn wanted_view(wanted: Wanted) -> WantedView {
    match wanted {
        Wanted::Call => WantedView::Call,
        Wanted::Argument => WantedView::Argument,
        Wanted::Parameter => WantedView::Parameter,
        Wanted::Item => WantedView::Item,
        Wanted::PairPart => WantedView::PairPart,
        Wanted::Method => WantedView::Method,
        Wanted::GroupCall => WantedView::GroupCall,
        Wanted::Expression => WantedView::Expression,
        Wanted::List => WantedView::List,
        Wanted::Pairs => WantedView::Pairs,
        Wanted::PartOfStep => WantedView::PartOfStep,
    }
}

#[cfg(test)]
impl WantedView {
    /// Every word, in the order the contract lists them, for the vocabulary snapshot.
    pub(crate) const ALL: [Self; 11] = [
        Self::Call,
        Self::Argument,
        Self::Parameter,
        Self::Item,
        Self::PairPart,
        Self::Method,
        Self::GroupCall,
        Self::Expression,
        Self::List,
        Self::Pairs,
        Self::PartOfStep,
    ];
}

/// Why the engine refused an edit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum ProblemView {
    /// The location names a step the document does not have.
    NoStep { steps: usize },
    /// The location names a step by an identifier the step at its index does not have.
    StepChanged { found: String },
    /// Nothing is at the location.
    Absent,
    /// What is there has no such part.
    DoesNotFit { found: ThingView },
    /// The location names another kind of thing than the edit works on.
    WrongLocation { needs: WantedView, found: ThingView },
    /// The parameter holds no value for each item of another.
    NotPerItem,
    /// The parameter has no default for the items it has no value for.
    NoDefault,
    /// An index out of bounds.
    OutOfBounds { index: usize, length: usize },
    /// An entry the catalogue lacks.
    UnknownEntry { entry: String },
    /// An entry that starts no step.
    NotAStep { entry: &'static str },
    /// A function with no expression parameter that an expression could be the first argument of.
    TakesNoExpression { entry: &'static str },
    /// An expression or entry that is no group of conditions; `entry` is null for an expression
    /// whose root is not a call.
    NotAGroup { entry: Option<&'static str> },
    /// An expression whose root is not `when`, as a condition's is.
    NotACondition { entry: Option<&'static str> },
    /// An option Polars refuses every other word of.
    CannotAdd { reason: String },
    /// An option whose starting value no document can hold, such as a string still to be typed:
    /// it needs its value.
    NeedsValue { parameter: &'static str },
    /// The model refuses the result.
    Refused { reason: String },
}

#[cfg(test)]
impl ProblemView {
    /// Every kind, in the order the contract lists them, for the vocabulary snapshot.
    pub(crate) const KINDS: [&'static str; 16] = [
        "noStep",
        "stepChanged",
        "absent",
        "doesNotFit",
        "wrongLocation",
        "notPerItem",
        "noDefault",
        "outOfBounds",
        "unknownEntry",
        "notAStep",
        "takesNoExpression",
        "notAGroup",
        "notACondition",
        "cannotAdd",
        "needsValue",
        "refused",
    ];
}

fn problem_view(problem: &EditProblem) -> Result<ProblemView, ErrorView> {
    Ok(match problem {
        EditProblem::Engine(error) => return Err(error.into()),
        EditProblem::NoStep { steps } => ProblemView::NoStep { steps: *steps },
        EditProblem::StepChanged { found } => ProblemView::StepChanged {
            found: found.as_str().to_owned(),
        },
        EditProblem::Absent => ProblemView::Absent,
        EditProblem::DoesNotFit { found } => ProblemView::DoesNotFit {
            found: thing_view(*found),
        },
        EditProblem::WrongLocation { needs, found } => ProblemView::WrongLocation {
            needs: wanted_view(*needs),
            found: thing_view(*found),
        },
        EditProblem::NotPerItem => ProblemView::NotPerItem,
        EditProblem::NoDefault => ProblemView::NoDefault,
        EditProblem::OutOfBounds { index, length: len } => ProblemView::OutOfBounds {
            index: *index,
            length: *len,
        },
        EditProblem::UnknownEntry(entry) => ProblemView::UnknownEntry {
            entry: entry.clone(),
        },
        EditProblem::NotAStep { entry } => ProblemView::NotAStep { entry },
        EditProblem::TakesNoExpression { entry } => ProblemView::TakesNoExpression { entry },
        EditProblem::NotAGroup { entry } => ProblemView::NotAGroup { entry: *entry },
        EditProblem::NotACondition { entry } => ProblemView::NotACondition { entry: *entry },
        EditProblem::CannotAdd(refusal) => ProblemView::CannotAdd {
            reason: refusal.reason().to_owned(),
        },
        EditProblem::NeedsValue { parameter } => ProblemView::NeedsValue { parameter },
        EditProblem::Refused(cause) => ProblemView::Refused {
            reason: cause.to_string(),
        },
    })
}

/// What an edit came to.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum EditAnswerView {
    /// Every edit of the list was made: the document as it is now, its new revision, and what
    /// running it reported.
    Edited(DocumentStateView),
    /// The engine refused the edit at `index` of the list, here, for this reason, in words and
    /// as a kind. Nothing of the list was kept: the document is as it was.
    Refused {
        revision: u64,
        /// Which edit of the list was refused, counting from zero.
        index: usize,
        location: LocationView,
        problem: ProblemView,
        message: String,
    },
}

// -- Answers -------------------------------------------------------------------------------

/// The revision a host starts its session at: the milliseconds from the Unix epoch to `now`,
/// an integer far below what the view holds exactly. A page that outlives its host holds a
/// revision of that host, so each start of a host is at a revision a page of an earlier one
/// cannot hold, unless that host made as many edits as there were milliseconds before the next
/// one started. Edits then count up from it by one.
pub(crate) fn first_revision(now: SystemTime) -> u64 {
    let millis = now
        .duration_since(UNIX_EPOCH)
        .map_or(1, |since| since.as_millis());
    u64::try_from(millis).unwrap_or(u64::MAX >> 12).max(1)
}

fn stale(asked: u64, current: u64) -> ErrorView {
    ErrorView::of(
        ErrorKind::Stale,
        format!("the document is at revision {current} now, not {asked}"),
    )
}

/// The failure of a command on a transform's document, which the session refused.
pub(crate) fn document_error(error: DocumentError) -> ErrorView {
    match error {
        DocumentError::NoSuchTransform(node) => ErrorView::of(
            ErrorKind::UnknownName,
            format!("there is no transform {node}"),
        ),
        DocumentError::Stale(Stale { asked, current }) => stale(asked, current),
    }
}

/// The document of the transform `node`, the revision it is at, and what running it reported.
///
/// # Errors
///
/// When the graph has no such transform, or its steps cannot run.
pub fn document_state_view(
    workspace: &Workspace,
    node: &str,
) -> Result<DocumentStateView, ErrorView> {
    let editor_request = Work::Graph.request();
    let engine = workspace.engine_context(&editor_request);
    let node = known_id(node)?;
    let snapshot = workspace.worked_snapshot();
    let (document, revision) = snapshot
        .session
        .document(&node)
        .ok_or_else(|| document_error(DocumentError::NoSuchTransform(node.clone())))?;
    let request = Request::new(&snapshot.session, snapshot.generation, &node);
    let (state, publication) = prepared_state(
        workspace,
        &snapshot,
        request,
        document,
        revision,
        PreparedRead::Report { join: true },
        engine,
    )?;
    publication.publish(workspace, &snapshot);
    Ok(state)
}

#[derive(Default)]
struct PreparedPublication {
    seed: Option<Seed>,
    worked: Option<WorkedCacheStage>,
}

impl PreparedPublication {
    fn revalidate_files(self) -> CheckedPublication {
        let mut worked = self.worked;
        if worked
            .as_mut()
            .is_some_and(|stage| !stage.revalidate_files())
        {
            worked = None;
        }
        CheckedPublication {
            seed: self.seed.and_then(Seed::revalidate),
            worked,
        }
    }

    fn publish(self, workspace: &Workspace, snapshot: &WorkedSnapshot) {
        let mut checked = self.revalidate_files();
        if checked.seed.is_none() && checked.worked.is_none() {
            return;
        }
        let live = workspace.lock();
        let current = checked.worked.is_some() && snapshot.is_current(workspace, &live);
        checked.publish(workspace, snapshot, &live, current);
    }
}

struct CheckedPublication {
    seed: Option<CheckedSeed>,
    worked: Option<WorkedCacheStage>,
}

impl CheckedPublication {
    fn publish(
        &mut self,
        workspace: &Workspace,
        snapshot: &WorkedSnapshot,
        live: &std::sync::MutexGuard<'_, dageist::Session>,
        current: bool,
    ) {
        if let Some(seed) = self.seed.take() {
            seed.publish(workspace.preparations(), live);
        }
        if current && let Some(stage) = &mut self.worked {
            snapshot.cache.publish(stage, workspace.engine());
        }
    }
}

enum PreparedRead {
    Report { join: bool },
    Edit,
}

fn prepared_state(
    workspace: &Workspace,
    snapshot: &WorkedSnapshot,
    request: Request,
    document: &Document,
    revision: u64,
    read: PreparedRead,
    engine: EngineContext<'_, dyn GraphEngine>,
) -> Result<(DocumentStateView, PreparedPublication), ErrorView> {
    let join = matches!(read, PreparedRead::Report { join: true });
    let cached = if let Some(input) = request.ready(workspace.preparations(), join) {
        match input.run(document, &Inputs::new(), engine) {
            Ok(report) => Some(RunView::of_report(&report, document)),
            Err(RunError::Engine(error))
                if matches!(read, PreparedRead::Report { .. }) && error.is_worth_asking_again() =>
            {
                engine.request.check()?;
                request.invalidate_ready(workspace.preparations(), &input);
                None
            }
            Err(error) => return Err(error.into()),
        }
    } else {
        None
    };
    let (run, publication) = if let Some(run) = cached {
        (run, PreparedPublication::default())
    } else {
        let attempt = workspace.preparations().current_attempt();
        let (bindings, stage) = crate::node::bindings_cached(snapshot, request.target(), engine)?;
        let seed = request.seed(attempt, &bindings, engine)?;
        let run = if let Some(seed) = &seed {
            RunView::of_report(
                &seed.input().run(document, &bindings.inputs, engine)?,
                document,
            )
        } else {
            crate::node::run_view(document, &bindings, engine)?
        };
        (
            run,
            PreparedPublication {
                seed,
                worked: Some(stage),
            },
        )
    };
    Ok((
        DocumentStateView {
            revision,
            graph_revision: snapshot.session.graph_revision(),
            document: document_view(document),
            run,
        },
        publication,
    ))
}

/// Makes `requests` in order on the document of the transform `node`, which must be at
/// `revision`, and reports them as one: the edited document at its new revision with what running
/// it reported, or which edit the engine refused and why. The edits are made on a copy, each on
/// the document the one before gave, and the copy is kept only if every one was made, so the
/// revision moves once, by one.
///
/// The edit and its report are made on a snapshot of the session, which must be at `revision`,
/// without holding the lock. The edit is committed under the lock if the workspace is still
/// the same and the document is still at `revision`, so two edits made against one revision
/// cannot both be made.
///
/// # Errors
///
/// A command that fails is a `stale` revision, a transform the graph lacks, a list with no edit in
/// it, a request that names a location or a dtype the engine has no word for, or a failure to run
/// the document.
pub fn edit_view(
    workspace: &Workspace,
    node: &str,
    revision: u64,
    requests: &[EditRequest],
) -> Result<EditAnswerView, ErrorView> {
    let editor_request = Work::Graph.request();
    let engine = workspace.engine_context(&editor_request);
    let node = known_id(node)?;
    let snapshot = workspace.worked_snapshot();
    // A stale edit is said to be stale before anything else about it.
    let (document, current) = snapshot
        .session
        .document(&node)
        .ok_or_else(|| document_error(DocumentError::NoSuchTransform(node.clone())))?;
    if current != revision {
        return Err(stale(revision, current));
    }
    if requests.is_empty() {
        return Err(ErrorView::of(
            ErrorKind::Failed,
            "an edit of the document needs at least one edit",
        ));
    }
    let mut edited = document.clone();
    for (index, request) in requests.iter().enumerate() {
        let schema = match request.starts_from_the_schema_at() {
            Some(at) => schema_before(&snapshot, &node, &edited, at, engine)?,
            None => None,
        };
        match request.make(
            &edited,
            schema.as_ref(),
            QuestionContext::new(workspace.engine(), engine.request),
        )? {
            Ok(made) => edited = made,
            Err(error) => {
                return Ok(EditAnswerView::Refused {
                    revision,
                    index,
                    location: location_view(error.location()),
                    problem: problem_view(error.problem())?,
                    message: error.to_string(),
                });
            }
        }
    }
    let request = Request::new(&snapshot.session, snapshot.generation, &node);
    let (state, publication) = prepared_state(
        workspace,
        &snapshot,
        request,
        &edited,
        revision + 1,
        PreparedRead::Edit,
        engine,
    )?;
    commit_edit(workspace, &node, revision, &snapshot, edited, publication)?;
    Ok(EditAnswerView::Edited(state))
}

/// The columns and dtypes of the table that the step at `at` of `document` begins with, or `None`
/// where the steps before it do not give one.
fn schema_before(
    snapshot: &WorkedSnapshot,
    node: &dageist_graph::NodeId,
    document: &Document,
    at: usize,
    engine: EngineContext<'_, dyn GraphEngine>,
) -> Result<Option<Schema>, ErrorView> {
    let (bindings, _) = crate::node::bindings_cached(snapshot, node, engine)?;
    let report = document.run_frame(&bindings.inputs, &bindings.table, engine)?;
    Ok(match at.checked_sub(1) {
        None => Some(report.source().clone()),
        Some(before) => report
            .steps()
            .get(before)
            .and_then(|step| step.schema().cloned()),
    })
}

fn commit_edit(
    workspace: &Workspace,
    node: &dageist_graph::NodeId,
    revision: u64,
    snapshot: &WorkedSnapshot,
    edited: Document,
    publication: PreparedPublication,
) -> Result<(), ErrorView> {
    let mut publication = publication.revalidate_files();
    let mut session = workspace.lock();
    if workspace.preparations().generation() != snapshot.generation {
        return Err(ErrorView::of(
            ErrorKind::Stale,
            "the workspace changed while reporting the document edit",
        ));
    }
    let current = publication.worked.is_some() && snapshot.is_current(workspace, &session);
    let mut candidate = session.clone();
    candidate
        .edit_document(node, revision, |_| {
            Ok::<_, std::convert::Infallible>(edited)
        })
        .map_err(document_error)?
        .unwrap_or_else(|never| match never {});
    let message = dageist::steps_message(candidate.graph(), node);
    workspace.save_candidate(&mut session, candidate, &message)?;
    publication.publish(workspace, snapshot, &session, current);
    workspace
        .preparations()
        .schedule_edit(workspace.preparation_session(), &session, node);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
