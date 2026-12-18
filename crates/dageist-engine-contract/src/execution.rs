//! The turns and final report from one document request.

use crate::polars::{LocalPolarsQuestions, QuestionContext};
use crate::{
    Call, ColumnChange, Engine, EngineError, ExpressionDtypes, Frame, InputFacts, RequestContext,
    Schema, StepId, StepRefusal, StepRows, WorkingRows,
};

/// The engine and request borrowed for one document operation.
///
/// The engine is any type that offers what the operation uses: a whole [`Engine`] unless the
/// operation names the capabilities it needs.
pub struct EngineContext<'a, E: ?Sized + 'a = dyn Engine + 'a> {
    /// The engine executing the operation.
    pub engine: &'a E,
    /// The request shared by the operation's calls.
    pub request: &'a RequestContext,
}

impl<'a, E: ?Sized + 'a> Clone for EngineContext<'a, E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, E: ?Sized + 'a> Copy for EngineContext<'a, E> {}

impl<'a, E: ?Sized + 'a> EngineContext<'a, E> {
    /// Borrows an engine and request for a document operation.
    #[must_use]
    pub const fn new(engine: &'a E, request: &'a RequestContext) -> Self {
        Self { engine, request }
    }
}

impl<'a, E: LocalPolarsQuestions + 'a> EngineContext<'a, E> {
    /// Uses the same engine and request for pure questions.
    #[must_use]
    pub fn questions(self) -> QuestionContext<'a> {
        QuestionContext::new(self.engine, self.request)
    }
}

/// The source and execution mode of one transaction.
pub enum DocumentMode<'a> {
    /// Resolve the schema of the document over a frame.
    SchemaResolution {
        /// The source of the first step.
        source: &'a Frame,
        /// A cooperative stop between steps, which discards the transaction.
        stop: &'a dyn Fn() -> bool,
    },
    /// Resolve the schema, then execute each accepted step once over these held working rows.
    Counted(&'a WorkingRows),
    /// Resolve the schema of the declared prefix over held rows and collect a bounded preview.
    Preview {
        /// The held rows before the document's first step.
        source: &'a WorkingRows,
        /// The maximum preview rows.
        limit: usize,
    },
}

/// The exact input and connected facts the editor sees at one step.
pub struct WalkTurn<'a> {
    /// The position of the step in the document.
    pub index: usize,
    /// The declared step identity.
    pub id: &'a StepId,
    /// The position in the execution continuation.
    pub ordinal: usize,
    /// The source schema, or the previous step's accepted output schema.
    pub schema: &'a Schema,
    /// The typed facts of the connected inputs.
    pub input_facts: &'a dyn InputFacts,
    /// Questions scoped to the engine and request executing this turn.
    pub questions: QuestionContext<'a>,
}

/// Calls the editor has admitted, borrowed from its document snapshot.
pub struct AllowedStep<'a> {
    /// The position of the step in the document.
    pub index: usize,
    /// The step's identifier.
    pub id: &'a StepId,
    /// The corresponding execution continuation.
    pub ordinal: usize,
    /// The initial call.
    pub call: &'a Call,
    /// Grouping methods in the document's order.
    pub methods: &'a [Call],
    /// Whether the walk left part of the step unjudged.
    pub unjudged: bool,
}

/// The decision for a turn of editor admission.
pub enum StepDecision<'a> {
    /// The engine may build the supplied calls.
    Allow(AllowedStep<'a>),
    /// The editor retains a refusal or an incomplete step and stops the transaction.
    Stop,
}

/// Steps the editor admits as the execution engine asks for them.
pub trait DocumentGate<'doc> {
    /// Walks the next step against the engine's exact input.
    ///
    /// # Errors
    ///
    /// A question failed operationally before the editor could give a decision.
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError>;
}

/// The backend's observations of one admitted step.
#[derive(Debug)]
pub struct NativeStep {
    /// The admitted step position.
    pub index: usize,
    /// The admitted step ID.
    pub id: StepId,
    /// The dtypes resolved while building its expressions.
    pub expressions: Vec<ExpressionDtypes>,
    /// The result of schema resolution.
    pub outcome: NativeOutcome,
    /// What a counted execution observed of the step's rows.
    pub rows: StepRows,
}

/// What the backend observed while resolving a step's schema.
#[derive(Debug)]
pub enum NativeOutcome {
    /// The step was accepted.
    Valid {
        /// The exact schema of the output.
        schema: Schema,
        /// The columns added or replaced, in output order.
        changes: Vec<ColumnChange>,
    },
    /// The first admitted step the backend could not resolve the schema of.
    Refused(StepRefusal),
}

/// The completed native part of the document operation.
#[derive(Debug)]
pub enum DocumentExecution {
    /// A report of schema resolution or of a counted execution, through its last admitted step.
    Report {
        /// The schema before the first step.
        source: Schema,
        /// Native observations, in step order.
        steps: Vec<NativeStep>,
        /// The full output frame, if all steps were accepted.
        output: Option<Frame>,
    },
    /// A preview transaction.
    Preview {
        /// The preview rows, if all prefix steps were accepted.
        rows: Option<WorkingRows>,
        /// A refusal at schema resolution, if the editor admitted a step Polars refused.
        refusal: Option<StepRefusal>,
    },
}
