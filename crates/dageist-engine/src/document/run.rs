//! Running a document: building each step through the catalogue and saying,
//! for each, whether Polars accepts it and what it gives.
//!
//! Running reads no data. A step is built in Polars, its result schema comes
//! from `collect_schema`, and the dtype after each link of an expression comes
//! from building the expression up to that link against the schema the step
//! starts from. The one exception is a step that needs a collect: building it
//! collects there, as the step editor's settled choice is.

use crate::EngineError;
use crate::questions::{MomentDtype, QueryError, QuestionContext};
use std::fmt;

use polars::prelude::{
    DataFrame, DataType, Expr, Field, IdxSize, IntoLazy, LazyFrame, PolarsError, Schema, SchemaRef,
    col,
};

use crate::allowed::{self, Context, Outer, Position, Refusal};
use crate::catalog::{
    Argument, Arguments, Build, BuildError, Conditional, Kind, Laziness, english,
};

use super::changes::ColumnChange;
use super::counts::{Counted, StepRows};
use super::error::{Place, Segment};
use super::inputs::Inputs;
use super::model::{Call, Document, Expression, Start, Step, StepId, Value};
use super::polars_types::{from_polars_dtype, from_polars_schema, try_to_polars_dtype};
use super::types::Dtype;
use super::walk::Walk;

/// What an expression has, up to one of its links.
#[derive(Debug, Clone)]
pub enum Resolution {
    /// A single column of this dtype.
    Dtype(DataType),
    /// More than one column, as `col` of several names gives, with their
    /// dtypes.
    Several(Vec<DataType>),
    /// A condition that still lacks its `then`, which has no dtype yet.
    Unfinished,
    /// An expression that starts from `element`, whose dtype is that of what
    /// the context that evaluates it supplies.
    NoContext,
    /// Polars refuses the expression up to here, with this reason.
    Refused(PolarsError),
}

/// The dtype of an expression at the start and after each of its links.
#[derive(Debug, Clone)]
pub struct ExpressionDtypes {
    place: Place,
    start: Resolution,
    links: Vec<Resolution>,
}

impl ExpressionDtypes {
    /// Where the expression is: the step, then the way to the argument that
    /// holds it.
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// What the start alone has.
    #[must_use]
    pub const fn start(&self) -> &Resolution {
        &self.start
    }

    /// What the expression has after each link, in order.
    #[must_use]
    pub fn links(&self) -> &[Resolution] {
        &self.links
    }
}

/// Why a step was refused.
#[derive(Debug)]
pub enum RunCause {
    /// The step names a table that is not connected.
    UnknownTable(String),
    /// An expression starts from an input that is not a connected value or
    /// list.
    UnknownInput(String),
    /// The catalogue could not build the call: an argument is missing, or
    /// Polars refused it.
    Build(BuildError),
    /// The tables of allowed combinations or a named rule do not let an entry stand where it does,
    /// as the walk found, such as `element` outside a pivot's aggregate or a call that the tables
    /// record Polars refusing. Polars was not asked: a step the walk refuses is not run. Polars
    /// decides what the tables cannot judge, as it builds.
    NotAllowed(Refusal),
    /// Polars refused the step when it worked out its schema.
    Polars(PolarsError),
}

impl fmt::Display for RunCause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTable(name) => write!(formatter, "there is no connected table {name:?}"),
            Self::UnknownInput(name) => {
                write!(formatter, "there is no connected value or list {name:?}")
            }
            Self::Build(error) => error.fmt(formatter),
            Self::NotAllowed(refusal) => refusal.fmt(formatter),
            Self::Polars(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for RunCause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Build(error) => Some(error),
            Self::NotAllowed(refusal) => Some(refusal),
            Self::Polars(error) => Some(error),
            _ => None,
        }
    }
}

/// A step that was refused, where in it, and why.
#[derive(Debug)]
pub struct StepRefusal {
    place: Place,
    cause: Box<RunCause>,
}

impl StepRefusal {
    /// Where the refusal is: the step, then the way to the argument or the
    /// link of an expression.
    #[must_use]
    pub const fn place(&self) -> &Place {
        &self.place
    }

    /// Why. When Polars refused, its own error is the reason.
    #[must_use]
    pub fn cause(&self) -> &RunCause {
        &self.cause
    }
}

impl fmt::Display for StepRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.place, self.cause)
    }
}

impl std::error::Error for StepRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.cause)
    }
}

/// What running one step came to.
#[derive(Debug)]
pub enum Outcome {
    /// Polars accepts the step, and its table has this schema.
    Valid {
        /// The columns and dtypes of the table the step gives.
        schema: SchemaRef,
        /// The columns the step added or replaced, in the order of the table
        /// it gives.
        changes: Vec<ColumnChange>,
    },
    /// The step was refused.
    Refused(StepRefusal),
    /// The step holds a hole, where the editor has not picked something yet,
    /// so it was walked up to it and not built. A step after it is not run.
    Incomplete {
        /// The start of the expression that is a hole.
        place: Place,
    },
    /// A step before it was refused, so it was not run.
    NotRun {
        /// The first step that was refused.
        blocked_by: StepId,
    },
}

/// What running one step reported.
#[derive(Debug)]
pub struct StepReport {
    id: StepId,
    summary: String,
    laziness: Laziness,
    expressions: Vec<ExpressionDtypes>,
    walk: Walk,
    at_default: Vec<Place>,
    outcome: Outcome,
    rows: StepRows,
}

impl StepReport {
    /// The step's identifier.
    #[must_use]
    pub const fn id(&self) -> &StepId {
        &self.id
    }

    /// What the step works on, in a few English words: see
    /// [`Step::summary`].
    #[must_use]
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// Whether the step stays in a lazy plan. A step that needs a collect
    /// collected the data it needs when it was built.
    #[must_use]
    pub const fn laziness(&self) -> Laziness {
        self.laziness
    }

    /// The dtypes of every expression in the step's arguments, including the
    /// expressions inside other expressions' arguments, as far as they could
    /// be built. Empty for a step that was not run, and for one the walk
    /// refuses, which is not planned: the walk says what each expression is.
    #[must_use]
    pub fn expressions(&self) -> &[ExpressionDtypes] {
        &self.expressions
    }

    /// What the tables of allowed combinations say of the step: every
    /// expression in it, including those Polars was not asked about because it
    /// refused the step first. Empty for a step that was not run.
    #[must_use]
    pub const fn walk(&self) -> &Walk {
        &self.walk
    }

    /// The places of the arguments in the step that are what their parameter
    /// holds when it is not given: see [`Step::at_default`]. Whether the step
    /// was run does not change them.
    #[must_use]
    pub fn at_default(&self) -> &[Place] {
        &self.at_default
    }

    /// What came of the step.
    #[must_use]
    pub const fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    /// The schema the step gives, when it is valid.
    #[must_use]
    pub const fn schema(&self) -> Option<&SchemaRef> {
        match &self.outcome {
            Outcome::Valid { schema, .. } => Some(schema),
            _ => None,
        }
    }

    /// How many rows the step kept of those it received, and the first values
    /// of what it added, where the run held rows: [`Document::run_on`]. A run
    /// that reads no data counts none.
    #[must_use]
    pub const fn rows(&self) -> &StepRows {
        &self.rows
    }
}

/// What running a document reported, step by step.
pub struct Report {
    source: SchemaRef,
    steps: Vec<StepReport>,
    output: Option<LazyFrame>,
}

impl fmt::Debug for Report {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Report")
            .field("source", &self.source)
            .field("steps", &self.steps)
            .field("output", &self.output.as_ref().map(|_| "a plan"))
            .finish()
    }
}

impl Report {
    /// The schema of the table the document was run on.
    #[must_use]
    pub const fn source(&self) -> &SchemaRef {
        &self.source
    }

    /// One report for each step, in the document's order.
    #[must_use]
    pub fn steps(&self) -> &[StepReport] {
        &self.steps
    }

    /// The table the last step gives, as a plan, when every step was built:
    /// the table the document was run on when it has no steps, and nothing
    /// when a step was refused or is still to be completed.
    #[must_use]
    pub fn output(&self) -> Option<crate::frame::Frame> {
        self.output.clone().map(crate::frame::Frame::of_lazy)
    }
}

/// Why a step's rows could not be collected.
#[derive(Debug)]
pub enum RowsError {
    /// The document has no such step.
    NoSuchStep(StepId),
    /// This step, up to the one asked for, was refused.
    Refused(StepRefusal),
    /// This step, up to the one asked for, holds something still to be picked,
    /// at this place.
    Incomplete(Place),
    /// Polars could not collect the rows.
    Polars(PolarsError),
    /// An editor question failed while planning the requested rows.
    Engine(EngineError),
}

impl fmt::Display for RowsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchStep(id) => write!(formatter, "there is no step {:?}", id.as_str()),
            Self::Refused(refusal) => refusal.fmt(formatter),
            Self::Incomplete(place) => {
                write!(
                    formatter,
                    "{place}: something in the step is still to be picked"
                )
            }
            Self::Polars(error) => error.fmt(formatter),
            Self::Engine(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for RowsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoSuchStep(_) => None,
            Self::Refused(refusal) => Some(refusal),
            Self::Incomplete(_) => None,
            Self::Polars(error) => Some(error),
            Self::Engine(error) => Some(error),
        }
    }
}

/// Failure of a document run before its report could be completed.
#[derive(Debug)]
pub enum RunError {
    /// The native planner or input schema could not be read.
    Polars(PolarsError),
    /// An editor question failed at the engine boundary.
    Engine(EngineError),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Polars(error) => error.fmt(formatter),
            Self::Engine(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for RunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Polars(error) => Some(error),
            Self::Engine(error) => Some(error),
        }
    }
}

impl From<PolarsError> for RunError {
    fn from(error: PolarsError) -> Self {
        Self::Polars(error)
    }
}

impl From<EngineError> for RunError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl Document {
    /// Builds every step in order, the first on `source`, and reports each:
    /// valid with its schema and the dtypes of its expressions, refused with
    /// its place and the reason, or not run because a step before it was
    /// refused. A step the tables refuse, which its [`Walk`] says, is refused
    /// where the walk found the refusal and with its words, and is neither
    /// built nor planned, whether or not Polars would accept it; any other
    /// step that Polars refuses is refused with Polars' reason. No data is
    /// read, except by a step that needs a collect.
    ///
    /// `inputs` are what the steps' `table` arguments and `input` starts name.
    ///
    /// # Errors
    ///
    /// When Polars cannot work out the schema of `source` itself.
    /// An engine question failure returns [`RunError::Engine`].
    pub fn run(
        &self,
        inputs: &Inputs,
        source: LazyFrame,
        questions: QuestionContext<'_>,
    ) -> Result<Report, RunError> {
        self.run_until(inputs, source, &|| false, questions)
            .map(|report| report.expect("an uninterrupted run has a report"))
    }

    fn run_until(
        &self,
        inputs: &Inputs,
        source: LazyFrame,
        stop: &impl Fn() -> bool,
        questions: QuestionContext<'_>,
    ) -> Result<Option<Report>, RunError> {
        if stop() {
            return Ok(None);
        }
        crate::startup::ensure();

        // Keep the schema plan of the last accepted prefix private to this run.
        let mut arenas = Some((Default::default(), Default::default()));
        let mut read_schema = |frame: &mut LazyFrame| {
            if let Some((plans, expressions)) = &mut arenas {
                if let Ok(schema) = frame.schema_with_arenas(plans, expressions) {
                    return Ok(schema);
                }
                // A failed conversion can take both arenas. Retry with a fresh
                // Polars plan so the refusal includes the ordinary error context.
                arenas = None;
                *frame = own_plan(frame.clone());
            }
            frame.clone().collect_schema()
        };
        let mut frame = own_plan(source);
        let mut schema = read_schema(&mut frame)?;
        let source_schema = schema.clone();
        let mut prefix = Some(frame);
        let mut blocked_by: Option<StepId> = None;
        let mut steps = Vec::with_capacity(self.steps().len());
        for (index, step) in self.steps().iter().enumerate() {
            if stop() {
                return Ok(None);
            }
            let (id, laziness) = (step.id().clone(), step.call().entry().laziness());
            if let Some(blocked_by) = &blocked_by {
                steps.push(StepReport {
                    id,
                    summary: step.summary(english()),
                    laziness,
                    expressions: Vec::new(),
                    walk: Walk::default(),
                    at_default: step.at_default(index),
                    outcome: Outcome::NotRun {
                        blocked_by: blocked_by.clone(),
                    },
                    rows: StepRows::NotCounted,
                });
                continue;
            }
            let input = prefix.take().expect("an unblocked run has a prefix");
            let run = run_step_with_schema(
                index,
                step,
                inputs,
                input,
                &schema,
                RunMode::Traced(questions),
                &mut read_schema,
            )?;
            let outcome = match run.result {
                Ok((next, next_schema)) => {
                    let changes = ColumnChange::between(&schema, &next_schema, &run.written);
                    prefix = Some(next);
                    schema = next_schema.clone();
                    Outcome::Valid {
                        schema: next_schema,
                        changes,
                    }
                }
                Err(Halt::Refused(refusal)) => {
                    blocked_by = Some(id.clone());
                    Outcome::Refused(refusal)
                }
                Err(Halt::Incomplete(place)) => {
                    blocked_by = Some(id.clone());
                    Outcome::Incomplete { place }
                }
            };
            steps.push(StepReport {
                id,
                summary: step.summary(english()),
                laziness,
                expressions: run.expressions,
                walk: run.walk,
                at_default: step.at_default(index),
                outcome,
                rows: StepRows::NotCounted,
            });
        }
        if stop() {
            return Ok(None);
        }
        let output = prefix.map(|frame| {
            if let Some((plans, expressions)) = arenas {
                // This frame alone owns the arenas named by its root plan.
                let frame = own_plan(frame);
                frame.set_cached_arena(plans, expressions);
                frame
            } else {
                frame
            }
        });
        Ok(Some(Report {
            source: source_schema,
            steps,
            output,
        }))
    }

    /// Runs the document as [`run`](Self::run) does, the first step on the
    /// table `start` gives.
    ///
    /// # Errors
    ///
    /// When Polars cannot work out the schema of `start` itself.
    /// An engine question failure returns [`RunError::Engine`].
    pub fn run_frame(
        &self,
        inputs: &Inputs,
        start: &crate::frame::Frame,
        questions: QuestionContext<'_>,
    ) -> Result<Report, RunError> {
        self.run(inputs, start.lazy(), questions)
    }

    /// Runs the document on `start`, reporting no result when `stop` signals cancellation.
    ///
    /// Checks `stop` before planning and between steps. A Polars call already in progress
    /// runs to completion.
    ///
    /// # Errors
    ///
    /// When Polars cannot work out the schema of `start` itself.
    /// An engine question failure returns [`RunError::Engine`].
    pub fn run_frame_until(
        &self,
        inputs: &Inputs,
        start: &crate::frame::Frame,
        stop: &impl Fn() -> bool,
        questions: QuestionContext<'_>,
    ) -> Result<Option<Report>, RunError> {
        self.run_until(inputs, start.lazy(), stop, questions)
    }

    /// Runs the document as [`run`](Self::run) does, on the rows of `working`,
    /// a table held in memory, and counts for each step the rows it was given
    /// and the rows it gave, with the first values of the columns it added or
    /// replaced.
    ///
    /// Each step is collected once, and the table it gives is the one the next
    /// step is given, so the document is run over the window once and not
    /// again for every step. That is bounded work because `working` is a
    /// window held in memory, which is the only table this takes. A step is
    /// counted only when the run accepts it and every step before it ran: a
    /// step Polars accepts but cannot collect on these rows is
    /// [`StepRows::Failed`], and each step after it that Polars accepts is
    /// [`StepRows::NotReached`], which names the step that failed.
    ///
    /// # Errors
    ///
    /// When Polars cannot work out the schema of `working` itself.
    /// An engine question failure returns [`RunError::Engine`].
    pub fn run_on(
        &self,
        inputs: &Inputs,
        working: &DataFrame,
        questions: QuestionContext<'_>,
    ) -> Result<Report, RunError> {
        let mut report = self.run(inputs, working.clone().lazy(), questions)?;
        let mut frame = working.clone();
        let mut failed: Option<StepId> = None;
        for (index, (step, reported)) in self.steps().iter().zip(&mut report.steps).enumerate() {
            let Outcome::Valid { changes, .. } = &reported.outcome else {
                if failed.is_some() {
                    // Refused or incomplete after a failure: the outcome says what is the matter.
                    continue;
                }
                break;
            };
            if let Some(failed) = &failed {
                reported.rows = StepRows::NotReached {
                    failed: failed.clone(),
                };
                continue;
            }
            let schema = frame.schema().clone();
            let Ok((next, _)) = run_step(
                index,
                step,
                inputs,
                frame.clone().lazy(),
                &schema,
                RunMode::Counted(questions),
            )?
            .result
            else {
                // The run built this step on the schema; it builds on the rows too.
                break;
            };
            let counted = next.collect().and_then(|collected| {
                Counted::of(frame.height(), &collected, changes).map(|count| (collected, count))
            });
            match counted {
                Ok((collected, count)) => {
                    reported.rows = StepRows::Counted(count);
                    frame = collected;
                }
                Err(error) => {
                    reported.rows = StepRows::Failed(error);
                    failed = Some(step.id().clone());
                }
            }
        }
        Ok(report)
    }

    /// The rows of the table the step `through` gives, at most `limit` of
    /// them, with the steps up to it run on `working`: a table held in memory.
    /// A step the tables refuse is not run, so no rows are collected for it
    /// or after it.
    ///
    /// # Errors
    ///
    /// When the document has no such step, a step up to it is refused, or
    /// Polars cannot collect the rows.
    /// An engine question failure returns [`RowsError::Engine`].
    pub fn rows(
        &self,
        inputs: &Inputs,
        working: &DataFrame,
        through: &StepId,
        limit: usize,
        questions: QuestionContext<'_>,
    ) -> Result<DataFrame, RowsError> {
        crate::startup::ensure();
        let last = self
            .steps()
            .iter()
            .position(|step| step.id() == through)
            .ok_or_else(|| RowsError::NoSuchStep(through.clone()))?;
        let mut frame = working.clone().lazy();
        let mut schema = working.schema().clone();
        for (index, step) in self.steps()[..=last].iter().enumerate() {
            // Traced, so that what Polars panics on is refused before it is asked.
            let (next, next_schema) = run_step(
                index,
                step,
                inputs,
                frame,
                &schema,
                RunMode::Traced(questions),
            )
            .map_err(RowsError::Engine)?
            .result
            .map_err(|halt| match halt {
                Halt::Refused(refusal) => RowsError::Refused(refusal),
                Halt::Incomplete(place) => RowsError::Incomplete(place),
            })?;
            frame = next;
            schema = next_schema;
        }
        frame
            .limit(IdxSize::try_from(limit).unwrap_or(IdxSize::MAX))
            .collect()
            .map_err(RowsError::Polars)
    }
}

/// What building one step came to, and what was learned of its expressions on
/// the way.
struct StepRun {
    expressions: Vec<ExpressionDtypes>,
    walk: Walk,
    /// The names of the columns the step writes, when the run is traced.
    written: Vec<String>,
    result: Result<(LazyFrame, SchemaRef), Halt>,
}

/// Why a step was not built.
enum Halt {
    /// It was refused.
    Refused(StepRefusal),
    /// It holds a hole, at this place.
    Incomplete(Place),
}

// Start with a fresh Polars cache, leaving any sibling LazyFrames with their own arenas.
fn own_plan(frame: LazyFrame) -> LazyFrame {
    let optimizations = frame.get_current_optimizations();
    LazyFrame::from_logical_plan(frame.logical_plan, optimizations)
}

// Counted replay still checks authored values through the request.
#[derive(Clone, Copy)]
enum RunMode<'a> {
    Traced(QuestionContext<'a>),
    Counted(QuestionContext<'a>),
}

impl<'a> RunMode<'a> {
    const fn questions(self) -> QuestionContext<'a> {
        match self {
            Self::Traced(questions) | Self::Counted(questions) => questions,
        }
    }

    const fn is_traced(self) -> bool {
        matches!(self, Self::Traced(_))
    }
}

fn run_step(
    index: usize,
    step: &Step,
    inputs: &Inputs,
    input: LazyFrame,
    schema: &SchemaRef,
    mode: RunMode<'_>,
) -> Result<StepRun, EngineError> {
    run_step_with_schema(index, step, inputs, input, schema, mode, |frame| {
        frame.clone().collect_schema()
    })
}

fn run_step_with_schema(
    index: usize,
    step: &Step,
    inputs: &Inputs,
    input: LazyFrame,
    schema: &SchemaRef,
    mode: RunMode<'_>,
    read_schema: impl FnOnce(&mut LazyFrame) -> Result<SchemaRef, PolarsError>,
) -> Result<StepRun, EngineError> {
    let base = Place::of_step(index, Some(step.id().clone()));
    // What the tables say of the step does not depend on Polars building it.
    let questions = mode.questions();
    let trace = mode.is_traced();
    let walk = if trace {
        step.walk(index, &from_polars_schema(schema), inputs, questions)?
    } else {
        Walk::default()
    };
    let mut builder = Builder {
        inputs,
        questions,
        probe: trace.then(|| DataFrame::empty_with_schema(schema).lazy()),
        blind: walk.not_known().is_some(),
        elements: Vec::new(),
        given: Vec::new(),
        base: base.clone(),
        path: Vec::new(),
        positions: Vec::new(),
        traces: Vec::new(),
        written: Vec::new(),
        grouping: None,
    };
    // A step with a hole is not built: it is walked, and says where it is incomplete.
    if let Some(path) = step.first_hole() {
        return Ok(StepRun {
            result: Err(Halt::Incomplete(path.into_iter().fold(base, Place::then))),
            expressions: Vec::new(),
            walk,
            written: Vec::new(),
        });
    }
    // A step the tables refuse is not run, whether or not Polars would plan it: Polars plans a part
    // that it never evaluates, and panics on some of what the tables refuse, in a thread of its own
    // that cannot be recovered from. It is refused where the walk found the refusal, with the
    // walk's words, and is neither planned nor collected.
    if let Some(found) = walk.refusal() {
        return Ok(StepRun {
            result: Err(Halt::Refused(StepRefusal {
                place: found.place().clone(),
                cause: Box::new(RunCause::NotAllowed(found.refusal().clone())),
            })),
            expressions: Vec::new(),
            walk,
            written: Vec::new(),
        });
    }
    let mut frame = match builder.step(step, input) {
        Ok(frame) => frame,
        Err(Stop::Engine(error)) => return Err(error),
        Err(Stop::Located { path, cause }) => {
            let place = path.into_iter().fold(base, Place::then);
            return Ok(StepRun {
                result: Err(match cause {
                    Some(cause) => Halt::Refused(StepRefusal { place, cause }),
                    None => Halt::Incomplete(place),
                }),
                expressions: builder.traces,
                walk,
                written: Vec::new(),
            });
        }
    };
    let result = match read_schema(&mut frame) {
        Ok(schema) => Ok((frame, schema)),
        Err(error) => Err(Halt::Refused(builder.polars_refusal(error))),
    };
    let mut result = result;
    let mut written = Vec::new();
    if trace && result.is_ok() {
        match builder.written_names(schema) {
            Ok(names) => written = names,
            // The step is Polars' to refuse, as it is for any schema it cannot work out.
            Err(error) => {
                result = Err(Halt::Refused(StepRefusal {
                    place: base,
                    cause: Box::new(RunCause::Polars(error)),
                }));
            }
        }
    }
    Ok(StepRun {
        expressions: builder.traces,
        walk,
        written,
        result,
    })
}

/// An empty table of the schema of `table`, if Polars can work it out.
fn probe_of(table: LazyFrame) -> Option<LazyFrame> {
    let mut table = table;
    let schema = table.collect_schema().ok()?;
    Some(DataFrame::empty_with_schema(&schema).lazy())
}

/// Where building stopped, and why.
enum Stop {
    Located {
        path: Vec<Segment>,
        /// Why, or `None` where it stopped at a hole.
        cause: Option<Box<RunCause>>,
    },
    Engine(EngineError),
}

/// An expression partway built: an expression, or a condition that waits for
/// its next link.
enum Built {
    Expr(Expr),
    Condition(Conditional),
}

struct Builder<'a> {
    inputs: &'a Inputs,
    questions: QuestionContext<'a>,
    /// An empty table of the schema the step starts from, when the dtypes of
    /// expressions are wanted.
    probe: Option<LazyFrame>,
    /// Whether the tables could not follow the dtype of the step's expressions to their ends, so
    /// that what the dtypes Polars gives say of a call that Polars panics on, the tables did not.
    blind: bool,
    /// The dtypes of the values a pivot aggregates, which an expression that starts from `element`
    /// is evaluated against.
    elements: Vec<DataType>,
    /// The dtypes of the expressions the call built last was given, by the names of its parameters.
    given: Vec<(String, Dtype)>,
    base: Place,
    path: Vec<Segment>,
    /// The named positions, of a step and of the expressions inside it, that
    /// hold the expression being built, outermost first.
    positions: Vec<Position>,
    traces: Vec<ExpressionDtypes>,
    /// The expressions the step writes as columns, named as they are written.
    written: Vec<Expr>,
    /// The keys of the group by the step makes, once its call is built: the aggregates and the
    /// predicates after it are evaluated on the rows of each group.
    grouping: Option<Vec<Expr>>,
}

impl Builder<'_> {
    fn stop<T>(&self, cause: RunCause) -> Result<T, Stop> {
        Err(Stop::Located {
            path: self.path.clone(),
            cause: Some(Box::new(cause)),
        })
    }

    /// The catalogue's result, with its error placed at the parameter it names.
    fn built<T>(&self, result: Result<T, BuildError>) -> Result<T, Stop> {
        result.map_err(|error| {
            let mut path = self.path.clone();
            let parameter = match &error {
                BuildError::Missing { parameter }
                | BuildError::WrongKind { parameter, .. }
                | BuildError::UnknownChoice { parameter, .. }
                | BuildError::OutOfRange { parameter, .. }
                | BuildError::NotAPattern { parameter, .. }
                | BuildError::NotADuration { parameter, .. }
                | BuildError::NotATimeZone { parameter, .. }
                | BuildError::Repeated { parameter } => Some((*parameter).to_owned()),
                BuildError::UnknownParameter { parameter } => Some(parameter.clone()),
                BuildError::OutOfOrder { .. } | BuildError::Polars(_) => None,
            };
            path.extend(parameter.map(Segment::Parameter));
            Stop::Located {
                path,
                cause: Some(Box::new(RunCause::Build(error))),
            }
        })
    }

    fn checked<E>(
        &self,
        answer: Result<(), QueryError<E>>,
        rejected: impl FnOnce(E) -> BuildError,
    ) -> Result<(), Stop> {
        match answer {
            Ok(()) => Ok(()),
            Err(QueryError::Rejected(error)) => self.built(Err(rejected(error))),
            Err(QueryError::Engine(error)) => Err(Stop::Engine(error)),
        }
    }

    /// Whether the function that starts an expression may stand in the named
    /// positions that hold the expression, as the named rules beside the
    /// tables of allowed combinations say: `element` stands only in a pivot's
    /// aggregate. Nothing else is asked of the tables here. A row of the
    /// context table was measured with the chain ending at one entry, with one
    /// argument, such as a bare `element()` or an untyped `lit(1)`, so it
    /// cannot judge a start that other arguments or more links follow. Where
    /// no named position holds the expression, there is nothing to ask. Polars
    /// decides the rest when the step is built.
    fn stands_here(&self, call: &Call) -> Result<(), Stop> {
        let Some(context) = Context::from_positions(&self.positions) else {
            return Ok(());
        };
        match allowed::rule_forbids(call.entry(), context) {
            Ok(()) => Ok(()),
            Err(refusal) => self.stop(RunCause::NotAllowed(refusal)),
        }
    }

    /// A call of an entry that cannot stand where the document put it. A
    /// document cannot hold one, so this is not reached.
    fn misplaced<T>(&self, call: &Call) -> Result<T, Stop> {
        self.built(Err(BuildError::OutOfOrder {
            expected: "a call that can stand here",
            found: call.entry().id().as_str(),
        }))
    }

    fn step(&mut self, step: &Step, input: LazyFrame) -> Result<LazyFrame, Stop> {
        let call = step.call();
        self.elements = self.values_of_a_pivot(call);
        let arguments = self.arguments(call)?;
        match crate::catalog::builder(&call.entry().id()).expect("catalogue entry has a builder") {
            Build::Frame(build) => {
                if self.probe.is_some() {
                    self.written =
                        self.built(crate::catalog::written_columns(call.entry(), &arguments))?;
                }
                self.built(build(input, &arguments))
            }
            Build::Grouping(build) => {
                self.grouping = Some(self.built(crate::catalog::group_keys(&arguments))?);
                let mut group = self.built(build(input, &arguments))?;
                for (at, link) in step.links().iter().enumerate() {
                    self.path.push(Segment::Link(at));
                    let arguments = self.arguments(link)?;
                    match crate::catalog::builder(&link.entry().id())
                        .expect("catalogue entry has a builder")
                    {
                        Build::GroupedStep(build) => {
                            group = self.built(build(group, &arguments))?
                        }
                        Build::GroupedEnd(build) => return self.built(build(group, &arguments)),
                        _ => return self.misplaced(link),
                    }
                    self.path.pop();
                }
                // A step that groups is finished by its last call, which it cannot be made
                // without.
                self.misplaced(call)
            }
            _ => self.misplaced(call),
        }
    }

    /// The names of the columns the step writes, as Polars names the
    /// expressions it was given against the table the step was given.
    ///
    /// # Errors
    ///
    /// When Polars cannot name them, which the step it accepted is not
    /// expected to come to.
    fn written_names(&self, given: &SchemaRef) -> Result<Vec<String>, PolarsError> {
        if self.written.is_empty() {
            return Ok(Vec::new());
        }
        DataFrame::empty_with_schema(given)
            .lazy()
            .select(self.written.clone())
            .collect_schema()
            .map(|schema| schema.iter_names().map(ToString::to_string).collect())
    }

    /// The arguments of `call`, built, and checked as the catalogue checks them.
    fn arguments(&mut self, call: &Call) -> Result<Arguments, Stop> {
        let entry = call.entry().id().as_str();
        let mut given: Vec<(&str, Argument)> = Vec::new();
        let mut dtypes_given: Vec<(String, Dtype)> = Vec::new();
        for argument in call.arguments() {
            self.path
                .push(Segment::Parameter(argument.parameter().to_owned()));
            let position = Position::of_parameter(entry, argument.parameter());
            self.positions.extend(position);
            // An expression in a position that is evaluated against another
            // table's columns, as a join's `right_on` is, sees that table's.
            let from_table = match position {
                Some(Position::Outer(outer)) => outer
                    .evaluated_against()
                    .and_then(|table| call.argument(table))
                    .and_then(|table| match table {
                        Value::Table(name) => self.inputs.table(name),
                        _ => None,
                    }),
                _ => None,
            };
            let from_another_table = from_table.is_some();
            let built = if let Some(table) = from_table {
                let own = self.probe.take();
                self.probe = own.as_ref().and_then(|_| probe_of(table));
                let built = self.argument(argument.value());
                self.probe = own;
                built?
            } else {
                self.argument(argument.value())?
            };
            // A connected list that `is_in` looks the value up in is one list of its values, as
            // Polars asks for them: a series of their dtype is a collection nested as the value is,
            // which Polars deprecates as ambiguous and warns of.
            let built = match built {
                Argument::Expression(expression)
                    if entry == "Expr.is_in"
                        && argument.parameter() == "other"
                        && self.inputs.is_a_list_alone(argument.value()) =>
                {
                    Argument::Expression(expression.implode(true))
                }
                other => other,
            };
            // What Polars panics on is not run: a value of a dtype the tables do not judge, given to
            // a method that depends on the element dtype, as a list of lists is.
            if !from_another_table {
                let dtypes: Vec<_> = self
                    .argument_dtypes(&built)
                    .iter()
                    .map(from_polars_dtype)
                    .collect();
                for dtype in &dtypes {
                    if let Err(refusal) =
                        allowed::refuse_an_argument_not_judged(call.entry(), dtype)
                    {
                        return self.stop(RunCause::NotAllowed(refusal));
                    }
                }
                if let [dtype] = dtypes.as_slice() {
                    dtypes_given.push((argument.parameter().to_owned(), dtype.clone()));
                }
            }
            given.push((argument.parameter(), built));
            if position.is_some() {
                self.positions.pop();
            }
            self.path.pop();
        }
        // A separator typed in is a pattern where the call takes it so, and is refused at its
        // place as one: Polars would refuse it only when the rows run. In a traced run the walk
        // refuses a pattern that is none first, and a step it refuses is not built; this asks
        // Polars of what the walk let through, and of a run that is not traced.
        for (parameter, text) in call.patterns() {
            let typed_expression = call.entry().parameters().iter().any(|known| {
                known.name() == parameter && matches!(known.kind(), Kind::Expression(_))
            });
            if typed_expression {
                self.checked(
                    self.questions
                        .engine
                        .check_pattern(self.questions.request, text),
                    |error| BuildError::NotAPattern { parameter, error },
                )?;
            }
        }
        self.given = dtypes_given;
        self.built(Arguments::for_entry(call.entry(), given))
    }

    fn argument(&mut self, value: &Value) -> Result<Argument, Stop> {
        Ok(match value {
            Value::Expression(expression) => Argument::Expression(self.expression(expression)?),
            Value::Columns(names) => Argument::Columns(names.clone()),
            Value::Field(name) => Argument::Field(name.clone()),
            Value::Integer(number) => Argument::Integer(*number),
            Value::Float(number) => Argument::Float(*number),
            Value::String(text) => Argument::String(text.clone()),
            Value::Flag(flag) => Argument::Flag(*flag),
            Value::Choice(word) => Argument::Choice(word.clone()),
            Value::Dtype(dtype) => {
                Argument::Dtype(try_to_polars_dtype(dtype.as_dtype()).map_err(|error| {
                    Stop::Located {
                        path: Vec::new(),
                        cause: Some(Box::new(RunCause::Polars(error))),
                    }
                })?)
            }
            Value::Duration(text) => Argument::Duration(text.clone()),
            Value::Pattern(text) => Argument::Pattern(text.clone()),
            Value::TimeZone(zone) => Argument::TimeZone(zone.clone()),
            Value::Path(text) => Argument::Path(text.clone()),
            Value::Table(name) => match self.inputs.table(name) {
                Some(table) => Argument::Table(table),
                None => return self.stop(RunCause::UnknownTable(name.clone())),
            },
            Value::Pairs(pairs) => {
                let mut built = Vec::with_capacity(pairs.len());
                for (at, (key, entry)) in pairs.iter().enumerate() {
                    self.path.push(Segment::Key(at));
                    let key = self.argument(key)?;
                    self.path.pop();
                    self.path.push(Segment::Value(at));
                    let entry = self.argument(entry)?;
                    self.path.pop();
                    built.push((key, entry));
                }
                Argument::Pairs(built)
            }
            Value::Many(items) => {
                let mut built = Vec::with_capacity(items.len());
                for (at, item) in items.iter().enumerate() {
                    self.path.push(Segment::Item(at));
                    built.push(self.argument(item)?);
                    self.path.pop();
                }
                Argument::Many(built)
            }
        })
    }

    /// Builds `expression` link by link, and, when the dtypes are wanted,
    /// works out the dtype of each prefix of it.
    fn expression(&mut self, expression: &Expression) -> Result<Expr, Stop> {
        let place = self
            .path
            .iter()
            .cloned()
            .fold(self.base.clone(), Place::then);
        let from_element = matches!(
            expression.start(),
            Start::Call(call) if call.entry().id().as_str() == "polars.element"
        );
        self.path.push(Segment::Start);
        let mut state = match expression.start() {
            Start::Input(name) => match self.inputs.literal(name) {
                Some(literal) => Built::Expr(literal),
                None => return self.stop(RunCause::UnknownInput(name.clone())),
            },
            // A step with a hole is not built.
            Start::Hole => {
                return Err(Stop::Located {
                    path: self.path.clone(),
                    cause: None,
                });
            }
            Start::Call(call) => {
                self.stands_here(call)?;
                let arguments = self.arguments(call)?;
                match crate::catalog::builder(&call.entry().id())
                    .expect("catalogue entry has a builder")
                {
                    Build::Function(build) => Built::Expr(self.built(build(&arguments))?),
                    Build::Condition(build) => Built::Condition(self.built(build(&arguments))?),
                    _ => return self.misplaced(call),
                }
            }
        };
        self.path.pop();
        let start = self.traced(&state, from_element);
        let mut links = Vec::with_capacity(expression.links().len());
        for (at, link) in expression.links().iter().enumerate() {
            self.path.push(Segment::Link(at));
            // A duration typed in is a duration string where the call takes it so, and is refused
            // at its place when Polars reads it as none for the moment it is given to, whose dtype,
            // unit and zone included, is the one the value before the call has where it is
            // worked out, and the finest `Datetime` otherwise: Polars would refuse it only when
            // the rows run, or panic. In a traced run the walk refuses a duration that is none
            // first, and a step it refuses is not built; this asks Polars of what the walk let
            // through, and of a run that is not traced.
            let durations = link.durations();
            if !durations.is_empty() {
                let moment = match self.resolve(&state, from_element) {
                    Some(Resolution::Dtype(DataType::Date)) => MomentDtype::Date,
                    Some(Resolution::Dtype(dtype @ DataType::Datetime(..))) => {
                        match from_polars_dtype(&dtype) {
                            Dtype::Datetime(unit, zone) => MomentDtype::Datetime(unit, zone),
                            _ => MomentDtype::Unknown,
                        }
                    }
                    _ => MomentDtype::Unknown,
                };
                for (parameter, text, using) in durations {
                    self.checked(
                        self.questions.engine.check_duration(
                            self.questions.request,
                            text,
                            using,
                            &moment,
                        ),
                        |error| BuildError::NotADuration { parameter, error },
                    )?;
                }
            }
            // What Polars panics on is refused before it is asked, as the rule says, by the dtype
            // the value before the call has: a panic of its own may not be recovered from. Where
            // the tables lost the dtype, as after a list of lists, they said nothing of the call,
            // so what they record of the dtype Polars gives is asked of it here.
            let receivers: Vec<_> = if self.probe.is_some() {
                self.receivers(&state, from_element)
                    .iter()
                    .map(from_polars_dtype)
                    .collect()
            } else {
                Vec::new()
            };
            for receiver in &receivers {
                let refused =
                    allowed::rule_forbids_a_receiver(link.entry(), receiver).and_then(|()| {
                        if self.blind {
                            allowed::refuse_a_receiver_not_judged(link.entry(), receiver)
                        } else {
                            Ok(())
                        }
                    });
                if let Err(refusal) = refused {
                    return self.stop(RunCause::NotAllowed(refusal));
                }
            }
            let arguments = self.arguments(link)?;
            if self.blind {
                let given: Vec<(&str, Dtype)> = self
                    .given
                    .iter()
                    .map(|(name, dtype)| (name.as_str(), dtype.clone()))
                    .collect();
                for receiver in &receivers {
                    if let Err(refusal) = allowed::refuse_a_call_the_tables_refuse_after_lists(
                        link.entry(),
                        receiver,
                        &given,
                    ) {
                        return self.stop(RunCause::NotAllowed(refusal));
                    }
                }
            }
            state = match (
                crate::catalog::builder(&link.entry().id()).expect("catalogue entry has a builder"),
                state,
            ) {
                (Build::Expression(build), Built::Expr(receiver)) => {
                    Built::Expr(self.built(build(receiver, &arguments))?)
                }
                (Build::Expression(build), Built::Condition(condition)) => {
                    let receiver = self.built(condition.into_expr())?;
                    Built::Expr(self.built(build(receiver, &arguments))?)
                }
                (Build::ConditionStep(build), Built::Condition(condition)) => {
                    Built::Condition(self.built(build(condition, &arguments))?)
                }
                (Build::ConditionEnd(build), Built::Condition(condition)) => {
                    Built::Expr(self.built(build(condition, &arguments))?)
                }
                _ => return self.misplaced(link),
            };
            self.path.pop();
            links.push(self.traced(&state, from_element));
        }
        if let (Some(start), true) = (start, self.probe.is_some()) {
            self.traces.push(ExpressionDtypes {
                place,
                start,
                links: links.into_iter().flatten().collect(),
            });
        }
        match state {
            Built::Expr(expr) => Ok(expr),
            Built::Condition(condition) => self.built(condition.into_expr()),
        }
    }

    /// The dtypes of the value `state` is, which a call that follows it is given: the one dtype it
    /// has, or one for each of the values a pivot aggregates where it starts from `element`.
    fn receivers(&self, state: &Built, from_element: bool) -> Vec<DataType> {
        if !from_element {
            return match self.resolve(state, false) {
                Some(Resolution::Dtype(dtype)) => vec![dtype],
                _ => Vec::new(),
            };
        }
        let (true, Built::Expr(expr)) = (self.probe.is_some(), state) else {
            return Vec::new();
        };
        // A pivot evaluates the aggregate against the values of a group, as a list of them is
        // evaluated: what it gives is a list of the dtype it has.
        self.elements
            .iter()
            .filter_map(|dtype| {
                let schema: Schema = [Field::new("values".into(), dtype.clone())]
                    .into_iter()
                    .collect();
                let mut frame =
                    DataFrame::empty_with_schema(&schema)
                        .lazy()
                        .select([col("values")
                            .implode(true)
                            .list()
                            .eval(expr.clone())
                            .alias("given")]);
                match frame.collect_schema().ok()?.get("given")? {
                    DataType::List(inner) => Some((**inner).clone()),
                    _ => None,
                }
            })
            .collect()
    }

    /// The dtypes of the expressions `argument` holds, when the dtypes are wanted and Polars can
    /// work them out here.
    fn argument_dtypes(&self, argument: &Argument) -> Vec<DataType> {
        let Some(probe) = &self.probe else {
            return Vec::new();
        };
        match argument {
            Argument::Expression(expr) => {
                let mut frame = probe.clone().select([expr.clone()]);
                match frame.collect_schema() {
                    Ok(schema) => schema.iter().map(|(_, dtype)| dtype.clone()).collect(),
                    Err(_) => Vec::new(),
                }
            }
            Argument::Many(items) => items
                .iter()
                .flat_map(|item| self.argument_dtypes(item))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The dtypes of the values a pivot aggregates, from the table the probe stands for.
    fn values_of_a_pivot(&self, call: &Call) -> Vec<DataType> {
        let Some(probe) = &self.probe else {
            return Vec::new();
        };
        if call.entry().id().as_str() != "LazyFrame.pivot" {
            return Vec::new();
        }
        let Ok(schema) = probe.clone().collect_schema() else {
            return Vec::new();
        };
        let named = |parameter: &str| match call.argument(parameter) {
            Some(Value::Columns(names)) => Some(names.clone()),
            _ => None,
        };
        let (on, index, values) = (named("on"), named("index"), named("values"));
        schema
            .iter()
            .filter(|(name, _)| match &values {
                Some(values) => values.iter().any(|value| value.as_str() == name.as_str()),
                None => {
                    let held = |names: &Option<Vec<String>>| {
                        names
                            .iter()
                            .flatten()
                            .any(|held| held.as_str() == name.as_str())
                    };
                    !held(&on) && !held(&index)
                }
            })
            .map(|(_, dtype)| dtype.clone())
            .collect()
    }

    /// The dtype `state` has where the report says it, when the dtypes are wanted: what it gives
    /// where it stands. In an aggregate or a predicate of a group by that is what it gives for
    /// each group, which is a value for a chain that aggregates and a list of the values of the
    /// group for one that does not; anywhere else it is [`resolve`](Self::resolve)'s.
    fn traced(&self, state: &Built, from_element: bool) -> Option<Resolution> {
        let in_a_group = matches!(
            Context::from_positions(&self.positions).map(|context| context.outer()),
            Some(Outer::Aggregate | Outer::Having)
        );
        let (Some(keys), Some(probe), true, false) =
            (&self.grouping, &self.probe, in_a_group, from_element)
        else {
            return self.resolve(state, from_element);
        };
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => match condition.clone().into_expr() {
                Ok(expr) => expr,
                Err(_) => return Some(Resolution::Unfinished),
            },
        };
        // The keys come first in what a group by gives, and then the aggregates.
        let mut keyed = probe.clone().group_by(keys.clone()).agg(Vec::<Expr>::new());
        let kept = match keyed.collect_schema() {
            Ok(schema) => schema.len(),
            Err(error) => return Some(Resolution::Refused(error)),
        };
        // What it is named is of no matter to its dtype, and a key read by it is named as the key
        // is, which Polars refuses as a column named twice.
        let mut frame = probe
            .clone()
            .group_by(keys.clone())
            .agg([expr.name().prefix("traced ")]);
        Some(match frame.collect_schema() {
            Ok(schema) => {
                let mut dtypes: Vec<DataType> = schema
                    .iter()
                    .skip(kept)
                    .map(|(_, dtype)| dtype.clone())
                    .collect();
                if dtypes.len() == 1 {
                    Resolution::Dtype(dtypes.remove(0))
                } else {
                    Resolution::Several(dtypes)
                }
            }
            Err(error) => Resolution::Refused(error),
        })
    }

    /// The dtype `state` has, when the dtypes are wanted.
    fn resolve(&self, state: &Built, from_element: bool) -> Option<Resolution> {
        let probe = self.probe.as_ref()?;
        if from_element {
            return Some(Resolution::NoContext);
        }
        let expr = match state {
            Built::Expr(expr) => expr.clone(),
            Built::Condition(condition) => match condition.clone().into_expr() {
                Ok(expr) => expr,
                Err(_) => return Some(Resolution::Unfinished),
            },
        };
        let mut frame = probe.clone().select([expr]);
        Some(match frame.collect_schema() {
            Ok(schema) => {
                let mut dtypes: Vec<DataType> =
                    schema.iter().map(|(_, dtype)| dtype.clone()).collect();
                if dtypes.len() == 1 {
                    Resolution::Dtype(dtypes.remove(0))
                } else {
                    Resolution::Several(dtypes)
                }
            }
            Err(error) => Resolution::Refused(error),
        })
    }

    /// The refusal for a step Polars refused: at the first link of an
    /// expression Polars refused on its own if there is one, and Polars' reason
    /// for that link; at the step otherwise, with Polars' reason for it.
    fn polars_refusal(&self, error: PolarsError) -> StepRefusal {
        for trace in &self.traces {
            let refused = std::iter::once((Segment::Start, &trace.start))
                .chain(
                    trace
                        .links
                        .iter()
                        .enumerate()
                        .map(|(at, link)| (Segment::Link(at), link)),
                )
                .find_map(|(segment, resolution)| match resolution {
                    Resolution::Refused(reason) => Some((segment, reason.clone())),
                    _ => None,
                });
            if let Some((segment, reason)) = refused {
                return StepRefusal {
                    place: trace.place.clone().then(segment),
                    cause: Box::new(RunCause::Polars(reason)),
                };
            }
        }
        StepRefusal {
            place: self.base.clone(),
            cause: Box::new(RunCause::Polars(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::questions::{InProcessQuestions, RequestContext};

    #[test]
    fn counted_builder_queries_distinguish_rejections_from_cancellation() {
        let literal = |text: &str| {
            json!({"expression": {
                "start": {"entry": "polars.lit", "arguments": {"value": {"string": text}}},
                "then": []
            }})
        };
        let links = [
            json!({"entry": "Expr.str.split", "arguments": {
                "by": literal("("), "literal": {"flag": false}
            }}),
            json!({"entry": "Expr.dt.offset_by", "arguments": {"by": literal("bad")}}),
        ];
        for (at, link) in links.into_iter().enumerate() {
            let text = json!({"version": 1, "steps": [{
                "id": "select",
                "call": {"entry": "LazyFrame.select", "arguments": {
                    "exprs": {"many": [{"expression": {
                        "start": {"entry": "polars.col", "arguments": {"name": {"columns": ["a"]}}},
                        "then": [link]
                    }}]}
                }}
            }]})
            .to_string();
            let document = Document::read(&text).unwrap();
            let step = &document.steps()[0];
            let frame = DataFrame::empty();
            let run = |request| {
                run_step(
                    0,
                    step,
                    &Inputs::new(),
                    frame.clone().lazy(),
                    frame.schema(),
                    RunMode::Counted(QuestionContext::new(&InProcessQuestions, request)),
                )
            };

            let ordinary = RequestContext::local();
            let Ok(built) = run(&ordinary) else {
                panic!("an authored rejection is a step result");
            };
            let Err(Halt::Refused(refusal)) = built.result else {
                panic!("Polars refuses the authored pattern or duration");
            };
            assert_eq!(
                refusal.place().path(),
                [
                    Segment::Parameter("exprs".to_owned()),
                    Segment::Item(0),
                    Segment::Link(0),
                    Segment::Parameter("by".to_owned()),
                ]
            );
            match (at, refusal.cause()) {
                (0, RunCause::Build(BuildError::NotAPattern { .. }))
                | (1, RunCause::Build(BuildError::NotADuration { .. })) => {}
                _ => panic!("unexpected refusal: {refusal}"),
            }

            let stopped = RequestContext::local();
            stopped.cancel();
            let Err(error) = run(&stopped) else {
                panic!("a cancelled query is an engine error");
            };
            assert!(error.is_cancelled());
        }
    }
}
