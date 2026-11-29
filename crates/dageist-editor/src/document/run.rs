//! Running a document: building each step through the catalogue and saying,
//! for each, whether Polars accepts it and what it gives.
//!
//! Running reads no data. A step is built in Polars, its result schema comes
//! from `collect_schema`, and the dtype after each link of an expression comes
//! from building the expression up to that link against the schema the step
//! starts from. The one exception is a step that needs a collect: building it
//! collects there, as the step editor's settled choice is.

use std::fmt;

use dageist_catalog::Laziness;

use crate::catalog::english;
use dageist_engine_contract::polars::{QueryError, QuestionContext};
use dageist_engine_contract::{
    AllowedStep, ColumnChange, DocumentExecution, DocumentGate, DocumentMode, EngineContext,
    EngineError, ExpressionDtypes, Frame, Inputs, NativeOutcome, Place, RunCause, Schema,
    StepDecision, StepId, StepRefusal, StepRows, WalkTurn, WorkingRows,
};

use super::model::{Document, Step};
use super::walk::Walk;

/// What running one step came to.
#[derive(Debug)]
pub enum Outcome {
    /// Polars accepts the step, and its table has this schema.
    Valid {
        /// The columns and dtypes of the table the step gives.
        schema: Schema,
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
    pub const fn schema(&self) -> Option<&Schema> {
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
    source: Schema,
    steps: Vec<StepReport>,
    output: Option<Frame>,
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
    pub const fn source(&self) -> &Schema {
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
    pub fn output(&self) -> Option<Frame> {
        self.output.clone()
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
    Polars(EngineError),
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
    Polars(EngineError),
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

impl From<EngineError> for RunError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl Document {
    /// Plans the document on a frame and reports what each step gives.
    ///
    /// # Errors
    ///
    /// When the source schema cannot be read or the engine cannot finish the request.
    pub fn run_frame(
        &self,
        inputs: &Inputs,
        source: &Frame,
        context: EngineContext<'_>,
    ) -> Result<Report, RunError> {
        self.run_frame_until(inputs, source, &|| false, context)?
            .ok_or_else(|| RunError::Engine(invalid_execution("planning stopped unexpectedly")))
    }

    /// Plans the document on a frame, returning no report on a cooperative stop.
    ///
    /// # Errors
    ///
    /// When the source schema cannot be read or the engine cannot finish the request.
    pub fn run_frame_until(
        &self,
        inputs: &Inputs,
        source: &Frame,
        stop: &dyn Fn() -> bool,
        context: EngineContext<'_>,
    ) -> Result<Option<Report>, RunError> {
        let Some(report) = self.report(inputs, DocumentMode::Plan { source, stop }, context)?
        else {
            return Ok(None);
        };
        Ok((!stop()).then_some(report))
    }

    /// Plans the document and counts each accepted step once on the held working rows.
    ///
    /// # Errors
    ///
    /// When the source schema cannot be read or the engine cannot finish the request.
    pub fn run_on(
        &self,
        inputs: &Inputs,
        working: &WorkingRows,
        context: EngineContext<'_>,
    ) -> Result<Report, RunError> {
        self.report(inputs, DocumentMode::Counted(working), context)?
            .ok_or_else(|| RunError::Engine(invalid_execution("counting stopped unexpectedly")))
    }

    fn report(
        &self,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        context: EngineContext<'_>,
    ) -> Result<Option<Report>, RunError> {
        let ids: Vec<_> = self.steps().iter().map(|step| step.id().clone()).collect();
        let mut gate = EditorGate::new(self.steps(), context.questions(), true);
        let native = context
            .engine
            .execute_document(context.request, inputs, mode, &ids, &mut gate)
            .map_err(|error| match error {
                QueryError::Rejected(error) => RunError::Polars(error),
                QueryError::Engine(error) => RunError::Engine(error),
            })?;
        let report = native.map(|native| gate.report(native)).transpose()?;
        if report.is_some() {
            context.request.check()?;
        }
        Ok(report)
    }

    /// Collects the document prefix through `through` and limits the preview to `limit` rows.
    ///
    /// # Errors
    ///
    /// When the step does not exist, a prefix step is refused or incomplete, or the engine
    /// cannot collect the preview or complete the request.
    pub fn rows(
        &self,
        inputs: &Inputs,
        working: &WorkingRows,
        through: &StepId,
        limit: usize,
        context: EngineContext<'_>,
    ) -> Result<WorkingRows, RowsError> {
        let last = self
            .steps()
            .iter()
            .position(|step| step.id() == through)
            .ok_or_else(|| RowsError::NoSuchStep(through.clone()))?;
        let steps = &self.steps()[..=last];
        let ids: Vec<_> = steps.iter().map(|step| step.id().clone()).collect();
        let mut gate = EditorGate::new(steps, context.questions(), false);
        let native = context
            .engine
            .execute_document(
                context.request,
                inputs,
                DocumentMode::Preview {
                    source: working,
                    limit,
                },
                &ids,
                &mut gate,
            )
            .map_err(|error| match error {
                QueryError::Rejected(error) => RowsError::Polars(error),
                QueryError::Engine(error) => RowsError::Engine(error),
            })?;
        match (native, gate.terminal) {
            (
                Some(DocumentExecution::Preview {
                    rows: Some(rows),
                    refusal: None,
                }),
                None,
            ) if gate.next == steps.len() => Ok(rows),
            (
                Some(DocumentExecution::Preview {
                    rows: None,
                    refusal: Some(refusal),
                }),
                None,
            )
            | (
                Some(DocumentExecution::Preview {
                    rows: None,
                    refusal: None,
                }),
                Some(Halt::Refused(refusal)),
            ) => Err(RowsError::Refused(refusal)),
            (
                Some(DocumentExecution::Preview {
                    rows: None,
                    refusal: None,
                }),
                Some(Halt::Incomplete(place)),
            ) => Err(RowsError::Incomplete(place)),
            _ => Err(RowsError::Engine(invalid_execution(
                "the engine returned an invalid preview result",
            ))),
        }
    }
}

fn invalid_execution(reason: &'static str) -> EngineError {
    EngineError::request("executing the document", reason)
}

struct EditorGate<'doc, 'request> {
    steps: &'doc [Step],
    questions: QuestionContext<'request>,
    walks: Option<Vec<Walk>>,
    next: usize,
    terminal: Option<Halt>,
}

impl<'doc, 'request> EditorGate<'doc, 'request> {
    fn new(steps: &'doc [Step], questions: QuestionContext<'request>, report: bool) -> Self {
        Self {
            steps,
            questions,
            walks: report.then(|| Vec::with_capacity(steps.len())),
            next: 0,
            terminal: None,
        }
    }

    fn report(self, native: DocumentExecution) -> Result<Report, EngineError> {
        let DocumentExecution::Report {
            source,
            steps,
            output,
        } = native
        else {
            return Err(invalid_execution(
                "the engine returned a preview in place of a report",
            ));
        };
        let mut walks = self.walks.unwrap_or_default().into_iter();
        let mut observations = steps.into_iter();
        let mut terminal = self.terminal;
        let mut blocked_by: Option<StepId> = None;
        let mut reports = Vec::with_capacity(self.steps.len());
        for (index, step) in self.steps.iter().enumerate() {
            let id = step.id().clone();
            let (outcome, walk, expressions, rows) = if let Some(blocked_by) = &blocked_by {
                (
                    Outcome::NotRun {
                        blocked_by: blocked_by.clone(),
                    },
                    Walk::default(),
                    Vec::new(),
                    StepRows::NotCounted,
                )
            } else {
                let walk = walks
                    .next()
                    .ok_or_else(|| invalid_execution("a step has no walk turn"))?;
                if let Some(native) = observations.next() {
                    if native.index != index || native.id != id {
                        return Err(invalid_execution(
                            "a native observation does not match its admitted step",
                        ));
                    }
                    let outcome = match native.outcome {
                        NativeOutcome::Valid { schema, changes } => {
                            Outcome::Valid { schema, changes }
                        }
                        NativeOutcome::Refused(refusal) => {
                            blocked_by = Some(id.clone());
                            Outcome::Refused(refusal)
                        }
                    };
                    (outcome, walk, native.expressions, native.rows)
                } else {
                    let outcome = match terminal.take() {
                        Some(Halt::Refused(refusal)) => Outcome::Refused(refusal),
                        Some(Halt::Incomplete(place)) => Outcome::Incomplete { place },
                        None => {
                            return Err(invalid_execution(
                                "an admitted step has no native observation",
                            ));
                        }
                    };
                    blocked_by = Some(id.clone());
                    (outcome, walk, Vec::new(), StepRows::NotCounted)
                }
            };
            reports.push(StepReport {
                id,
                summary: step.summary(english()),
                laziness: dageist_catalog::entry(step.call().entry_id())
                    .ok_or_else(|| invalid_execution("a reported step has an unknown entry"))?
                    .laziness(),
                expressions,
                walk,
                at_default: step.at_default(index),
                outcome,
                rows,
            });
        }
        if observations.next().is_some()
            || walks.next().is_some()
            || terminal.is_some()
            || blocked_by.is_some() == output.is_some()
        {
            return Err(invalid_execution(
                "the completion does not match the document",
            ));
        }
        Ok(Report {
            source,
            steps: reports,
            output,
        })
    }
}

impl<'doc> DocumentGate<'doc> for EditorGate<'doc, '_> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        let step = self
            .steps
            .get(self.next)
            .filter(|step| {
                step.id() == turn.id && turn.index == self.next && turn.ordinal == self.next
            })
            .filter(|_| self.terminal.is_none())
            .ok_or_else(|| invalid_execution("the engine requested an unexpected walk turn"))?;
        let walk = step.walk(turn.index, turn.schema, turn.input_facts, self.questions)?;
        let unjudged = walk.not_known().is_some();
        self.terminal = if let Some(path) = step.first_hole() {
            let base = Place::of_step(turn.index, Some(step.id().clone()));
            Some(Halt::Incomplete(path.into_iter().fold(base, Place::then)))
        } else {
            walk.refusal().map(|found| {
                Halt::Refused(StepRefusal::new(
                    found.place().clone(),
                    RunCause::NotAllowed(found.refusal().clone()),
                ))
            })
        };
        if let Some(walks) = &mut self.walks {
            walks.push(walk);
        }
        self.next += 1;
        if self.terminal.is_some() {
            Ok(StepDecision::Stop)
        } else {
            Ok(StepDecision::Allow(AllowedStep {
                index: turn.index,
                id: step.id(),
                ordinal: turn.ordinal,
                call: step.call(),
                links: step.links(),
                unjudged,
            }))
        }
    }
}

/// Why the editor stopped asking the backend to build steps.
enum Halt {
    Refused(StepRefusal),
    Incomplete(Place),
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use std::sync::Arc;

    use dageist_engine_contract::{Dtype, RequestContext};
    use dageist_polars::InProcessEngine;
    use polars::prelude::{DataFrame, DataType, Field, IntoLazy, Schema as NativeSchema, col};

    #[test]
    fn the_editor_retains_a_walk_but_reports_a_hole_before_its_refusal() {
        let bad_pattern = json!({"expression": {
            "start": {"entry": "polars.lit", "arguments": {"value": {"string": "("}}},
            "then": []
        }});
        let text = json!({"version": 1, "steps": [
            {"id": "index", "call": {"entry": "LazyFrame.with_row_index", "arguments": {}}},
            {"id": "project", "call": {"entry": "LazyFrame.select", "arguments": {
                "exprs": {"many": [
                    {"expression": {
                        "start": {"entry": "polars.col", "arguments": {"name": {"columns": ["index"]}}},
                        "then": []
                    }},
                    {"expression": {
                        "start": {"entry": "polars.col", "arguments": {"name": {"columns": ["a"]}}},
                        "then": []
                    }}
                ]}
            }}},
            {"id": "select", "call": {"entry": "LazyFrame.select", "arguments": {
                "exprs": {"many": [
                    {"expression": {
                        "start": {"entry": "polars.col", "arguments": {"name": {"columns": ["a"]}}},
                        "then": [{"entry": "Expr.str.split", "arguments": {
                            "by": bad_pattern, "literal": {"flag": false}
                        }}]
                    }},
                    {"expression": {"start": {"hole": null}, "then": []}}
                ]}
            }}},
            {"id": "blocked", "call": {"entry": "LazyFrame.head", "arguments": {}}}
        ]})
        .to_string();
        let document = Document::read(&text).unwrap();
        let schema: NativeSchema = [Field::new("a".into(), DataType::String)]
            .into_iter()
            .collect();
        let engine = InProcessEngine::new();
        let source = engine.frame_from_lazy(DataFrame::empty_with_schema(&schema).lazy());
        let request = RequestContext::local();
        let report = document
            .run_frame(
                &Inputs::new(),
                &source,
                EngineContext::new(&engine, &request),
            )
            .unwrap();

        assert_eq!(report.source().get("a"), Some(&Dtype::String));
        assert_eq!(
            report.steps()[0].schema().unwrap().get("index"),
            Some(&Dtype::UInt32)
        );
        assert!(matches!(report.steps()[1].outcome(), Outcome::Valid { .. }));
        assert_eq!(
            report.steps()[1].schema().unwrap().get("index"),
            Some(&Dtype::UInt32)
        );
        assert!(report.steps()[2].walk().refusal().is_some());
        assert!(matches!(
            report.steps()[2].outcome(),
            Outcome::Incomplete { .. }
        ));
        assert!(
            matches!(report.steps()[3].outcome(), Outcome::NotRun { blocked_by }
            if blocked_by.as_str() == "select")
        );
        assert!(report.output().is_none());
    }

    #[test]
    fn a_source_schema_failure_preserves_cancellation_arriving_during_the_query() {
        let document = Document::read(r#"{"version": 1, "steps": []}"#).unwrap();
        let run = |cancel| {
            let request = Arc::new(RequestContext::local());
            let schema_request = Arc::clone(&request);
            let engine = InProcessEngine::new();
            let source = engine.frame_from_lazy(
                DataFrame::default()
                    .lazy()
                    .map(
                        Ok,
                        Default::default(),
                        Some(Arc::new(move |schema: &NativeSchema| {
                            if cancel {
                                schema_request.cancel();
                            }
                            Ok(Arc::new(schema.clone()))
                        })),
                        Some("test source"),
                    )
                    .select([col("missing_source_column")]),
            );
            document.run_frame(
                &Inputs::new(),
                &source,
                EngineContext::new(&engine, &request),
            )
        };

        assert!(matches!(
            run(false),
            Err(RunError::Polars(error)) if error.to_string().contains("missing_source_column")
        ));
        assert!(matches!(
            run(true),
            Err(RunError::Engine(error)) if error.is_cancelled()
        ));
    }
}
