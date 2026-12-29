//! What running a step document reported, as the view receives it.
//!
//! The engine runs the document and reports each step: whether it is valid
//! and the table it gives, the dtype after each method of each expression, and
//! what the tables of allowed combinations say of every call. This module
//! translates that into one serializable value. It mirrors `RunView` and the
//! types beside it in `ui/packages/host/src/contract.ts`; the view decodes it
//! with the decoders next to the contract.
//!
//! Every name that stands for something the engine knows, such as a context,
//! a rule or a stage, is the word the engine's tables use. Dtypes are the
//! engine's short names, such as `Datetime(us)`.

use dageist_catalog::Laziness;
use dageist_catalog::allowed::{
    Context, Nested, Outer, Representative, ResultDtype, ResultLength, dtype_name,
};
use dageist_editor::allowed::{
    After, ConditionState, Ending, Fields, InsertionPoint, Verdict, refusal_parts,
};
use dageist_editor::document::{
    Document, Outcome, Report, StepReport, Walk, WalkRefusal, WalkedExpression,
};
use dageist_engine_contract::FirstValues;
use dageist_engine_contract::{
    Change, ColumnChange, ColumnDescription, ColumnValues, EmptyStepId, ExpressionDtypes, Location,
    Refusal, RefusalSource, Resolution, RunCause, Segment, Stage, StepId, StepRows,
};
use serde::{Deserialize, Serialize};

use self::case::{CaseView, case_of};

/// A name and the short name of its dtype: a column of a table or a field of a `Struct`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NamedDtypeView {
    name: String,
    dtype: String,
}

impl NamedDtypeView {
    /// The columns of a table, in its order.
    pub fn of_columns(columns: &[ColumnDescription]) -> Vec<Self> {
        columns
            .iter()
            .map(|column| Self {
                name: column.name().to_owned(),
                dtype: column.dtype().to_owned(),
            })
            .collect()
    }
}

/// The first values of a column or a list, each as the string Polars writes it
/// and a null as `null`, and how many more follow them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValuesView {
    shown: Vec<Option<String>>,
    more: usize,
}

impl ValuesView {
    /// The view of `values`.
    pub fn of(values: &FirstValues) -> Self {
        Self {
            shown: values.shown().to_vec(),
            more: values.more(),
        }
    }
}

/// How a step changed a column of the table it was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ChangeView {
    /// The table the step gives has the column and the one it was given did
    /// not.
    Added,
    /// Both have the column, and the step wrote it or gave it another dtype.
    Replaced,
}

const fn change_view(change: Change) -> ChangeView {
    match change {
        Change::Added => ChangeView::Added,
        Change::Replaced => ChangeView::Replaced,
    }
}

/// A column a step added or replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ColumnChangeView {
    name: String,
    change: ChangeView,
}

fn column_change_view(change: &ColumnChange) -> ColumnChangeView {
    ColumnChangeView {
        name: change.name().to_owned(),
        change: change_view(change.change()),
    }
}

/// The first values of one column a step changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ColumnValuesView {
    name: String,
    values: ValuesView,
}

fn column_values_view(column: &ColumnValues) -> ColumnValuesView {
    ColumnValuesView {
        name: column.name().to_owned(),
        values: ValuesView::of(column.values()),
    }
}

/// What the execution of a step on the working window came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum CountView {
    /// The step was not executed: the run read no rows, or a step before it
    /// was refused or incomplete, or the step was.
    NotCounted,
    /// Polars accepts the step, and it was not executed because the step
    /// called `failed` before it could not be.
    NotReached { failed: String },
    /// The step was given `received` rows and kept `kept`.
    Counted {
        received: usize,
        kept: usize,
        /// The first values of each column the step added or replaced.
        first: Vec<ColumnValuesView>,
    },
    /// Polars accepted the step at schema resolution and it failed at execution,
    /// for this reason.
    Failed { reason: String },
}

fn count_view(rows: &StepRows) -> CountView {
    match rows {
        StepRows::NotCounted => CountView::NotCounted,
        StepRows::NotReached { failed } => CountView::NotReached {
            failed: failed.as_str().to_owned(),
        },
        StepRows::Counted(count) => CountView::Counted {
            received: count.received(),
            kept: count.kept(),
            first: count.first().iter().map(column_values_view).collect(),
        },
        StepRows::Failed(error) => CountView::Failed {
            reason: error.to_string(),
        },
    }
}

/// One step of the way from a step to the thing inside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum SegmentView {
    /// The start of the query. A location whose way begins with it stands in no step.
    Start,
    /// The writer of the query. A location whose way begins with it stands in no step.
    Writer,
    /// The argument for a parameter, by Python's name for it.
    Parameter { name: String },
    /// An item of a list.
    Item { index: usize },
    /// The key of an entry of pairs.
    Key { index: usize },
    /// The value of an entry of pairs.
    Value { index: usize },
    /// The root of an expression.
    Root,
    /// A method of an expression, counted from the first after its root.
    Method { index: usize },
}

fn segment_view(segment: &Segment) -> SegmentView {
    match segment {
        Segment::Start => SegmentView::Start,
        Segment::Writer => SegmentView::Writer,
        Segment::Parameter(name) => SegmentView::Parameter { name: name.clone() },
        Segment::Item(index) => SegmentView::Item { index: *index },
        Segment::Key(index) => SegmentView::Key { index: *index },
        Segment::Value(index) => SegmentView::Value { index: *index },
        Segment::Root => SegmentView::Root,
        Segment::Method(index) => SegmentView::Method { index: *index },
    }
}

/// A location in a document: a step, then the way down through its arguments.
/// Both are absent for a location in the document outside its steps, such as the start or the
/// writer of the query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationView {
    step_index: Option<usize>,
    step_id: Option<String>,
    path: Vec<SegmentView>,
}

/// A location an edit is asked at: a step by its index and its identifier, then the way down
/// through its arguments, as the report gives a location. An edit works inside a step, so a request
/// that names no step, or names one without its identifier, is not a request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EditLocation {
    step_index: usize,
    step_id: String,
    path: Vec<SegmentView>,
}

impl EditLocation {
    /// The location this view names.
    ///
    /// # Errors
    ///
    /// When it names a step by an empty identifier.
    pub(crate) fn location(&self) -> Result<Location, EmptyStepId> {
        let id = StepId::new(&self.step_id)?;
        let location = Location::of_step(self.step_index, Some(id));
        Ok(self.path.iter().fold(location, |location, segment| {
            location.then(match segment {
                SegmentView::Start => Segment::Start,
                SegmentView::Writer => Segment::Writer,
                SegmentView::Parameter { name } => Segment::Parameter(name.clone()),
                SegmentView::Item { index } => Segment::Item(*index),
                SegmentView::Key { index } => Segment::Key(*index),
                SegmentView::Value { index } => Segment::Value(*index),
                SegmentView::Root => Segment::Root,
                SegmentView::Method { index } => Segment::Method(*index),
            })
        }))
    }
}

pub(crate) fn location_view(location: &Location) -> LocationView {
    LocationView {
        step_index: location.step_index(),
        step_id: location.step_id().map(|id| id.as_str().to_owned()),
        path: location.path().iter().map(segment_view).collect(),
    }
}

/// What an expression has, up to one of its methods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ResolutionView {
    /// A single column of this dtype.
    Dtype { dtype: String },
    /// More than one column, with their dtypes.
    Several { dtypes: Vec<String> },
    /// A condition that still lacks its `then`.
    Unfinished,
    /// An expression whose root is `element`, which has no dtype outside
    /// the context that evaluates it.
    NoContext,
    /// Polars refuses the expression up to here, with this reason.
    Refused { reason: String },
}

fn resolution_view(resolution: &Resolution) -> ResolutionView {
    match resolution {
        Resolution::Dtype(dtype) => ResolutionView::Dtype {
            dtype: dtype_name(dtype),
        },
        Resolution::Several(dtypes) => ResolutionView::Several {
            dtypes: dtypes.iter().map(dtype_name).collect(),
        },
        Resolution::Unfinished => ResolutionView::Unfinished,
        Resolution::NoContext => ResolutionView::NoContext,
        Resolution::Refused(reason) => ResolutionView::Refused {
            reason: reason.to_string(),
        },
    }
}

/// The dtype of an expression's root, and of the expression after each of its methods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ExpressionDtypesView {
    location: LocationView,
    root: ResolutionView,
    methods: Vec<ResolutionView>,
}

fn expression_dtypes_view(expression: &ExpressionDtypes) -> ExpressionDtypesView {
    ExpressionDtypesView {
        location: location_view(expression.location()),
        root: resolution_view(expression.root()),
        methods: expression.methods().iter().map(resolution_view).collect(),
    }
}

/// How many values an expression gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ResultLengthView {
    Scalar,
    FrameLength,
    /// Another number of values than one or the table's rows, which the data or the arguments
    /// decide.
    Counted,
}

const fn result_length_view(result_length: ResultLength) -> ResultLengthView {
    match result_length {
        ResultLength::Scalar => ResultLengthView::Scalar,
        ResultLength::FrameLength => ResultLengthView::FrameLength,
        ResultLength::Counted => ResultLengthView::Counted,
    }
}

/// How far a condition has come: the call that was last made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ConditionStateView {
    When,
    Then,
    ChainedWhen,
    ChainedThen,
}

const fn condition_state_view(state: ConditionState) -> ConditionStateView {
    match state {
        ConditionState::When => ConditionStateView::When,
        ConditionState::Then => ConditionStateView::Then,
        ConditionState::ChainedWhen => ConditionStateView::ChainedWhen,
        ConditionState::ChainedThen => ConditionStateView::ChainedThen,
    }
}

/// What an expression has so far, where a call would follow it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum AfterView {
    /// No value yet: the call is the root of an expression.
    Root,
    /// A value of a dtype class, which an expression method follows.
    Value {
        /// The class of the dtype, as the tables name it.
        dtype: &'static str,
        #[serde(rename = "resultLength")]
        result_length: ResultLengthView,
    },
    /// A condition that is not finished.
    Condition { state: ConditionStateView },
}

pub(crate) const fn after_view(after: After) -> AfterView {
    match after {
        After::Root => AfterView::Root,
        After::Value {
            dtype,
            result_length,
        } => AfterView::Value {
            dtype: dtype.name(),
            result_length: result_length_view(result_length),
        },
        After::Condition(state) => AfterView::Condition {
            state: condition_state_view(state),
        },
    }
}

/// The location of an expression: the position of a step that holds it, and when
/// it is inside another expression, the position in that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ContextView {
    /// The position of the step, as the tables name it.
    outer: &'static str,
    /// The position inside the expression, as the tables name it.
    nested: Option<&'static str>,
}

pub(crate) fn context_view(context: Context) -> ContextView {
    ContextView {
        outer: Outer::name(context.outer()),
        nested: context.nested().map(Nested::name),
    }
}

/// An insertion point: in which context, after what, and whether what is there is a scalar at
/// schema resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct InsertionPointView {
    context: ContextView,
    after: AfterView,
    #[serde(rename = "scalarAtSchemaResolution")]
    scalar_at_schema_resolution: bool,
}

pub(crate) fn insertion_point_view(insertion_point: &InsertionPoint) -> InsertionPointView {
    InsertionPointView {
        context: context_view(insertion_point.context()),
        after: after_view(insertion_point.after()),
        scalar_at_schema_resolution: insertion_point.scalar_at_schema_resolution(),
    }
}

/// Where Polars refused a combination, as the tables record it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum StageView {
    SchemaResolution,
    Execution,
    EmptyExecution,
}

const fn stage_view(stage: Stage) -> StageView {
    match stage {
        Stage::SchemaResolution => StageView::SchemaResolution,
        Stage::Execution => StageView::Execution,
        Stage::EmptyExecution => StageView::EmptyExecution,
    }
}

/// Who refused a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "by", rename_all = "camelCase")]
pub(crate) enum RefusalSourceView {
    /// Polars, as the tables recorded it, at this stage.
    Polars { stage: StageView },
    /// A rule Polars does not hold, by the name the tables give it.
    Rule { rule: &'static str },
    /// The shape of an expression.
    Structure,
}

/// Why a call may not stand somewhere: the whole reason, which a list shows the first line of,
/// and its parts, which the step editor draws each on a line of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct RefusalView {
    source: RefusalSourceView,
    reason: String,
    /// The rule's statement, or dageist's own words that begin a reason of Polars; `None` for a
    /// refusal of the shape of an expression and for Polars' error alone.
    statement: Option<String>,
    /// dageist's own words of the case after the statement, such as a rule's clause.
    detail: Option<String>,
    /// Polars' or Python's own error, as it said it.
    polars: Option<String>,
}

pub(crate) fn refusal_view(refusal: &Refusal) -> RefusalView {
    let parts = refusal_parts(refusal);
    RefusalView {
        statement: parts.statement().map(str::to_owned),
        detail: parts.detail().map(str::to_owned),
        polars: parts.polars().map(str::to_owned),
        source: match refusal.source() {
            RefusalSource::Polars(stage) => RefusalSourceView::Polars {
                stage: stage_view(stage),
            },
            RefusalSource::Rule(rule) => RefusalSourceView::Rule { rule: rule.name() },
            RefusalSource::Structure => RefusalSourceView::Structure,
        },
        reason: refusal.reason().to_owned(),
    }
}

/// Whether an expression may end where it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum EndingView {
    Allowed,
    Refused {
        refusal: RefusalView,
    },
    /// The tables do not say, for this reason.
    NotKnown {
        because: String,
    },
}

fn ending_view(ending: &Ending) -> EndingView {
    match ending {
        Ending::Allowed => EndingView::Allowed,
        Ending::Refused(refusal) => EndingView::Refused {
            refusal: refusal_view(refusal),
        },
        Ending::NotKnown(unknown) => EndingView::NotKnown {
            because: unknown.to_string(),
        },
    }
}

/// Whether a call may stand where it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum VerdictView {
    /// It may, and gives this.
    Allowed {
        /// The dtype the expression has after it, where the call decides it.
        result: Option<String>,
        #[serde(rename = "resultLength")]
        result_length: ResultLengthView,
        ending: EndingView,
    },
    /// It may not.
    Refused { refusal: RefusalView },
}

pub(crate) fn verdict_view(verdict: &Verdict) -> VerdictView {
    match verdict {
        Verdict::Allowed(allowance) => VerdictView::Allowed {
            result: allowance.result().map(ToString::to_string),
            result_length: result_length_view(allowance.result_length()),
            ending: ending_view(allowance.can_end()),
        },
        Verdict::Refused(refusal) => VerdictView::Refused {
            refusal: refusal_view(refusal),
        },
    }
}

/// A call of an expression: what it follows, and whether it may stand there.
/// Both are absent where the tables were not asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct WalkedCallView {
    follows: Option<AfterView>,
    verdict: Option<VerdictView>,
}

/// An expression of a step, as the tables see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct WalkedExpressionView {
    location: LocationView,
    context: Option<ContextView>,
    /// The root of the expression, then each method.
    calls: Vec<WalkedCallView>,
    /// The location of each method, and after them where a method added at the
    /// end would stand; absent where the context or what comes before is not
    /// known.
    insertion_points: Vec<Option<InsertionPointView>>,
    /// The struct each of the `insertion_points` follows, in the same order, written as the engine
    /// writes it with its fields where the walk knows them; `None` where the value there is no
    /// struct.
    fields: Vec<Option<StructView>>,
    ending: Option<EndingView>,
}

/// A struct one of the `insertion_points` follows: the dtype as the engine writes it, which is
/// `Struct` alone where the walk does not know what it holds, and its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct StructView {
    dtype: String,
    fields: Option<Vec<NamedDtypeView>>,
}

fn struct_view(held: Option<&Fields>) -> StructView {
    StructView {
        dtype: held.map_or_else(
            || ResultDtype::struct_of_unknown_fields().to_string(),
            Fields::written,
        ),
        fields: held.map(|fields| {
            fields
                .iter()
                .map(|field| NamedDtypeView {
                    name: field.name().to_owned(),
                    dtype: field.shown(),
                })
                .collect()
        }),
    }
}

fn walked_expression_view(expression: &WalkedExpression) -> WalkedExpressionView {
    WalkedExpressionView {
        location: location_view(expression.location()),
        context: expression.context().map(context_view),
        calls: expression
            .calls()
            .iter()
            .map(|walked_call| WalkedCallView {
                follows: walked_call.follows().map(after_view),
                verdict: walked_call.verdict().map(verdict_view),
            })
            .collect(),
        insertion_points: expression
            .insertion_points()
            .iter()
            .map(|insertion_point| insertion_point.as_ref().map(insertion_point_view))
            .collect(),
        fields: expression
            .insertion_points()
            .iter()
            .zip(expression.fields())
            .map(|(insertion_point, held)| {
                let follows_a_struct = matches!(
                    insertion_point.as_ref().map(InsertionPoint::after),
                    Some(After::Value {
                        dtype: Representative::Struct,
                        ..
                    })
                );
                follows_a_struct.then(|| struct_view(held.as_ref()))
            })
            .collect(),
        ending: expression.ending().map(ending_view),
    }
}

/// A refusal the tables found, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct WalkRefusalView {
    location: LocationView,
    refusal: RefusalView,
    /// Whether the expression there may not end where it does, and not that a
    /// call may not stand.
    at_end: bool,
    /// What the refused call was applied to, with its dtype; `None` where the location is the step
    /// itself.
    case: Option<CaseView>,
}

fn walk_refusal_view(
    refusal: &WalkRefusal,
    step: &StepReport,
    document: &Document,
    received: &[ColumnDescription],
) -> WalkRefusalView {
    WalkRefusalView {
        location: location_view(refusal.location()),
        refusal: refusal_view(refusal.refusal()),
        at_end: refusal.at_end(),
        case: case_of(
            document,
            step,
            received,
            refusal.location(),
            refusal.at_end(),
        ),
    }
}

/// What the tables of allowed combinations say of a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct WalkView {
    expressions: Vec<WalkedExpressionView>,
    refusal: Option<WalkRefusalView>,
    /// Why the tables could not be asked past a point, where they could not.
    not_known: Option<String>,
}

fn walk_view(
    walk: &Walk,
    step: &StepReport,
    document: &Document,
    received: &[ColumnDescription],
) -> WalkView {
    WalkView {
        expressions: walk
            .expressions()
            .iter()
            .map(walked_expression_view)
            .collect(),
        refusal: walk
            .refusal()
            .map(|refusal| walk_refusal_view(refusal, step, document, received)),
        not_known: walk.not_known().map(str::to_owned),
    }
}

/// Why a step was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum CauseView {
    /// The step names a table that is not connected.
    UnknownTable { name: String },
    /// The root of an expression is an input that is not a connected value or
    /// list.
    UnknownInput { name: String },
    /// The catalogue could not build the call.
    Build { reason: String },
    /// The tables of allowed combinations or a named rule do not let a call stand where it
    /// does, so the step was not run.
    NotAllowed { refusal: RefusalView },
    /// Polars refused, with this reason.
    Polars { reason: String },
}

fn cause_view(cause: &RunCause) -> CauseView {
    match cause {
        RunCause::UnknownTable(name) => CauseView::UnknownTable { name: name.clone() },
        RunCause::UnknownInput(name) => CauseView::UnknownInput { name: name.clone() },
        RunCause::Build(error) => CauseView::Build {
            reason: error.to_string(),
        },
        RunCause::NotAllowed(refusal) => CauseView::NotAllowed {
            refusal: refusal_view(refusal),
        },
        RunCause::SchemaResolution(error) => CauseView::Polars {
            reason: error.to_string(),
        },
    }
}

/// What running one step came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum OutcomeView {
    /// Polars accepts the step, and its table has these columns, of which the
    /// step added or replaced these.
    Valid {
        columns: Vec<NamedDtypeView>,
        changes: Vec<ColumnChangeView>,
    },
    /// The step was refused, here, for this reason. The case is what the refused call was
    /// applied to, with its dtype; `None` where the location is the step itself.
    #[serde(rename_all = "camelCase")]
    Refused {
        location: LocationView,
        cause: CauseView,
        case: Option<CaseView>,
    },
    /// The step holds something still to be picked, here, so it was walked up
    /// to it and not built.
    Incomplete { location: LocationView },
    /// A step before it was refused or incomplete, so it was not run.
    #[serde(rename_all = "camelCase")]
    NotRun { blocked_by: String },
}

fn outcome_view(
    step: &StepReport,
    document: &Document,
    received: &[ColumnDescription],
) -> OutcomeView {
    match step.outcome() {
        Outcome::Valid { schema, changes } => OutcomeView::Valid {
            columns: NamedDtypeView::of_columns(&dageist_catalog::allowed::describe_columns(
                schema,
            )),
            changes: changes.iter().map(column_change_view).collect(),
        },
        Outcome::Refused(refusal) => {
            // A refusal the walk found is the step's: whether it is of the end is the walk's.
            let at_end = step
                .walk()
                .refusal()
                .is_some_and(|found| found.location() == refusal.location() && found.at_end());
            OutcomeView::Refused {
                location: location_view(refusal.location()),
                cause: cause_view(refusal.cause()),
                case: case_of(document, step, received, refusal.location(), at_end),
            }
        }
        Outcome::Incomplete { location } => OutcomeView::Incomplete {
            location: location_view(location),
        },
        Outcome::NotRun { blocked_by } => OutcomeView::NotRun {
            blocked_by: blocked_by.as_str().to_owned(),
        },
    }
}

/// What running one step reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepReportView {
    id: String,
    /// What the step works on, in a few words.
    summary: String,
    /// Whether the step stays in a lazy plan; a step that does not collected
    /// the data it needs when it was built.
    lazy: bool,
    outcome: OutcomeView,
    /// How many rows the step kept of those it received on the working window,
    /// with the first values of what it changed, where the step was executed.
    count: CountView,
    /// The dtypes of every expression in the step's arguments, as far as they
    /// could be built.
    expressions: Vec<ExpressionDtypesView>,
    walk: WalkView,
    /// The locations of the step's arguments that are what their parameter holds
    /// when it is not given, whether or not the step ran.
    at_default: Vec<LocationView>,
}

/// The view of `step` of `document`, which receives a table of the columns `received`.
fn step_report_view(
    step: &StepReport,
    document: &Document,
    received: &[ColumnDescription],
) -> StepReportView {
    StepReportView {
        id: step.id().as_str().to_owned(),
        summary: step.summary().to_owned(),
        lazy: matches!(step.laziness(), Laziness::Lazy),
        outcome: outcome_view(step, document, received),
        count: count_view(step.rows()),
        expressions: step
            .expressions()
            .iter()
            .map(expression_dtypes_view)
            .collect(),
        walk: walk_view(step.walk(), step, document, received),
        at_default: step.at_default().iter().map(location_view).collect(),
    }
}

/// What running a document came to: its steps reported one by one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunView {
    /// The columns of the table the steps start from.
    source: Vec<NamedDtypeView>,
    /// One report for each step, in the document's order.
    steps: Vec<StepReportView>,
}

impl RunView {
    /// The view of what running `document` reported, whose locations are locations in it.
    pub fn of_report(report: &Report, document: &Document) -> Self {
        let source = dageist_catalog::allowed::describe_columns(report.source());
        // Each step receives the table of the last step before it that is valid, and the first
        // the source.
        let mut received = source.clone();
        let mut steps = Vec::with_capacity(report.steps().len());
        for step in report.steps() {
            steps.push(step_report_view(step, document, &received));
            if let Outcome::Valid { schema, .. } = step.outcome() {
                received = dageist_catalog::allowed::describe_columns(schema);
            }
        }
        Self {
            source: NamedDtypeView::of_columns(&source),
            steps,
        }
    }
}

mod case;
#[cfg(test)]
mod census;
#[cfg(test)]
pub(crate) mod fixtures;
