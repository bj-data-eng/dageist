//! The in-process collaboration between the document editor and the execution engine.

use crate::Frame;
use crate::engine::{Engine, WorkingRows};
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{RequestContext, Schema};

use super::{Call, ColumnChange, ExpressionDtypes, InputFacts, StepId, StepRefusal, StepRows};

/// The engine and request borrowed for one document operation.
#[derive(Clone, Copy)]
pub struct EngineContext<'a> {
    /// The engine executing the operation.
    pub engine: &'a dyn Engine,
    /// The request shared by execution and its editor questions.
    pub request: &'a RequestContext,
}

impl<'a> EngineContext<'a> {
    /// Borrows an engine and request for a document operation.
    #[must_use]
    pub const fn new(engine: &'a dyn Engine, request: &'a RequestContext) -> Self {
        Self { engine, request }
    }

    /// Uses the same engine and request for pure questions.
    #[must_use]
    pub fn questions(self) -> QuestionContext<'a> {
        QuestionContext::new(self.engine, self.request)
    }
}

/// The source and execution mode of one transaction.
pub enum DocumentMode<'a> {
    /// Plan the document over a frame.
    Plan {
        /// The source of the first step.
        source: &'a Frame,
        /// A cooperative stop between steps, which discards the run.
        stop: &'a dyn Fn() -> bool,
    },
    /// Plan, then run each accepted step once over these held working rows.
    Counted(&'a WorkingRows),
    /// Plan the declared prefix over held rows and collect a bounded preview.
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
    /// Grouping links in the document's order.
    pub links: &'a [Call],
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
    /// The planning result.
    pub outcome: NativeOutcome,
    /// What a counted run observed of the step's rows.
    pub rows: StepRows,
}

/// What the backend observed while planning a step.
#[derive(Debug)]
pub enum NativeOutcome {
    /// The step was accepted.
    Valid {
        /// The exact schema of the output.
        schema: Schema,
        /// The columns added or replaced, in output order.
        changes: Vec<ColumnChange>,
    },
    /// The first admitted step the backend could not plan.
    Refused(StepRefusal),
}

/// The completed native part of the document operation.
#[derive(Debug)]
pub enum DocumentExecution {
    /// A planned or counted report, through its last admitted step.
    Report {
        /// The schema before the first step.
        source: Schema,
        /// Native observations, in step order.
        steps: Vec<NativeStep>,
        /// The full planned output, if all steps were accepted.
        output: Option<Box<Frame>>,
    },
    /// A preview transaction.
    Preview {
        /// The preview rows, if all prefix steps were accepted.
        rows: Option<WorkingRows>,
        /// A native planning refusal, if the editor admitted a step Polars refused.
        refusal: Option<StepRefusal>,
    },
}
