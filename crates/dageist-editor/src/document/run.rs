//! Running a document: building each step through the catalogue and saying,
//! for each, whether Polars accepts it and what it gives.
//!
//! Running reads no data. A step is built in Polars, its result schema comes
//! from `collect_schema`, and the dtype after each method of an expression comes
//! from building the expression up to that method against the schema the step
//! begins from. The one exception is a step that needs a collect: building it
//! collects there, as the step editor's settled choice is.

use std::fmt;
use std::sync::Arc;

use dageist_catalog::Laziness;

use crate::catalog::english;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    AllowedStep, ColumnChange, DocumentExecution, DocumentGate, DocumentMode, DocumentRuns,
    EngineContext, EngineError, ExpressionDtypes, Frame, Inputs, Location, NativeOutcome, RunCause,
    Schema, StepDecision, StepId, StepRefusal, StepRows, WalkTurn, WorkingRows,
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
        /// The `Location` of the expression that is a hole.
        location: Location,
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
    at_default: Vec<Location>,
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
    /// refuses, whose schema is not resolved: the walk says what each expression is.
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

    /// The `Location` of each argument in the step that is what its parameter
    /// holds when it is not given: see [`Step::at_default`]. Whether the step
    /// was run does not change them.
    #[must_use]
    pub fn at_default(&self) -> &[Location] {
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
    /// that reads no data counts no rows.
    #[must_use]
    pub const fn rows(&self) -> &StepRows {
        &self.rows
    }
}

/// What running a document reported, step by step.
pub struct Report {
    source: Schema,
    steps: Arc<[StepReport]>,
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

    /// The columns and dtypes of the table that the query gives, which its writer writes: that of
    /// the last step, or of the table that a document of no step is run on. `None` where a step
    /// is refused, incomplete or not run.
    #[must_use]
    pub fn table_schema(&self) -> Option<&Schema> {
        self.steps
            .last()
            .map_or(Some(&self.source), StepReport::schema)
    }

    /// The output plan attached to this report.
    ///
    /// A run attaches the table the last step gives, or the starting
    /// table for an empty document. A refusal or incomplete step has no
    /// output. [`Self::with_output`] can detach an output from its observations.
    #[must_use]
    pub fn output(&self) -> Option<Frame> {
        self.output.clone()
    }

    /// Shares the observations with a different owner for the same output plan.
    ///
    /// Use an absent output to retain just the observations. If an output is
    /// attached again, it must be the plan these observations describe.
    #[must_use]
    pub fn with_output(&self, output: Option<Frame>) -> Self {
        Self {
            source: self.source.clone(),
            steps: Arc::clone(&self.steps),
            output,
        }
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
    /// at this `Location`.
    Incomplete(Location),
    /// The engine rejected collecting the rows.
    Collecting(EngineError),
    /// An editor question failed while building the plan of the requested rows.
    Engine(EngineError),
}

impl fmt::Display for RowsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchStep(id) => write!(formatter, "there is no step {:?}", id.as_str()),
            Self::Refused(refusal) => refusal.fmt(formatter),
            Self::Incomplete(location) => {
                write!(
                    formatter,
                    "{location}: something in the step is still to be picked"
                )
            }
            Self::Collecting(error) => error.fmt(formatter),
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
            Self::Collecting(error) => Some(error),
            Self::Engine(error) => Some(error),
        }
    }
}

/// Failure of a document run before its report could be completed.
#[derive(Debug)]
pub enum RunError {
    /// The engine rejected building the plan of the document or reading an input schema.
    SchemaResolution(EngineError),
    /// An editor question failed at the engine boundary.
    Engine(EngineError),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SchemaResolution(error) => error.fmt(formatter),
            Self::Engine(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for RunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SchemaResolution(error) => Some(error),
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
    /// Resolves the schema of the document's steps on a frame and reports what each step gives.
    ///
    /// # Errors
    ///
    /// When the source schema cannot be read or the engine cannot finish the request.
    pub fn run_frame(
        &self,
        inputs: &Inputs,
        source: &Frame,
        context: EngineContext<'_, impl DocumentRuns + ?Sized>,
    ) -> Result<Report, RunError> {
        self.run_frame_until(inputs, source, &|| false, context)?
            .ok_or_else(|| {
                RunError::Engine(EngineError::invalid_execution(
                    "planning stopped unexpectedly",
                ))
            })
    }

    /// Resolves the schema of the document's steps on a frame, returning no report on a
    /// cooperative stop.
    ///
    /// # Errors
    ///
    /// When the source schema cannot be read or the engine cannot finish the request.
    pub fn run_frame_until(
        &self,
        inputs: &Inputs,
        source: &Frame,
        stop: &dyn Fn() -> bool,
        context: EngineContext<'_, impl DocumentRuns + ?Sized>,
    ) -> Result<Option<Report>, RunError> {
        let Some(report) = self.report(
            inputs,
            DocumentMode::SchemaResolution { source, stop },
            context,
        )?
        else {
            return Ok(None);
        };
        Ok((!stop()).then_some(report))
    }

    /// Resolves the schema of the document's steps and counts each accepted step once on the
    /// held working rows.
    ///
    /// # Errors
    ///
    /// When the source schema cannot be read or the engine cannot finish the request.
    pub fn run_on(
        &self,
        inputs: &Inputs,
        working: &WorkingRows,
        context: EngineContext<'_, impl DocumentRuns + ?Sized>,
    ) -> Result<Report, RunError> {
        self.report(inputs, DocumentMode::Counted(working), context)?
            .ok_or_else(|| {
                RunError::Engine(EngineError::invalid_execution(
                    "counting stopped unexpectedly",
                ))
            })
    }

    fn report(
        &self,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        context: EngineContext<'_, impl DocumentRuns + ?Sized>,
    ) -> Result<Option<Report>, RunError> {
        let ids: Vec<_> = self.steps().iter().map(|step| step.id().clone()).collect();
        let mut gate = EditorGate::new(self.steps(), true);
        let native = context
            .engine
            .execute_document(context.request, inputs, mode, &ids, &mut gate)
            .map_err(|error| match error {
                QueryError::Rejected(error) => RunError::SchemaResolution(error),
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
        context: EngineContext<'_, impl DocumentRuns + ?Sized>,
    ) -> Result<WorkingRows, RowsError> {
        let last = self
            .steps()
            .iter()
            .position(|step| step.id() == through)
            .ok_or_else(|| RowsError::NoSuchStep(through.clone()))?;
        let steps = &self.steps()[..=last];
        let ids: Vec<_> = steps.iter().map(|step| step.id().clone()).collect();
        let mut gate = EditorGate::new(steps, false);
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
                QueryError::Rejected(error) => RowsError::Collecting(error),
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
                Some(Halt::Incomplete(location)),
            ) => Err(RowsError::Incomplete(location)),
            _ => Err(RowsError::Engine(EngineError::invalid_execution(
                "the engine returned an invalid preview result",
            ))),
        }
    }
}

struct EditorGate<'doc> {
    steps: &'doc [Step],
    walks: Option<Vec<Walk>>,
    next: usize,
    terminal: Option<Halt>,
}

impl<'doc> EditorGate<'doc> {
    fn new(steps: &'doc [Step], report: bool) -> Self {
        Self {
            steps,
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
            return Err(EngineError::invalid_execution(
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
                    .ok_or_else(|| EngineError::invalid_execution("a step has no walk turn"))?;
                if let Some(native) = observations.next() {
                    if native.index != index || native.id != id {
                        return Err(EngineError::invalid_execution(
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
                        Some(Halt::Incomplete(location)) => Outcome::Incomplete { location },
                        None => {
                            return Err(EngineError::invalid_execution(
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
                    .ok_or_else(|| {
                        EngineError::invalid_execution("a reported step has an unknown entry")
                    })?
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
            return Err(EngineError::invalid_execution(
                "the completion does not match the document",
            ));
        }
        Ok(Report {
            source,
            steps: reports.into(),
            output,
        })
    }
}

impl<'doc> DocumentGate<'doc> for EditorGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        let step = self
            .steps
            .get(self.next)
            .filter(|step| {
                step.id() == turn.id && turn.index == self.next && turn.ordinal == self.next
            })
            .filter(|_| self.terminal.is_none())
            .ok_or_else(|| {
                EngineError::invalid_execution("the engine requested an unexpected walk turn")
            })?;
        let walk = step.walk(turn.index, turn.schema, turn.input_facts, turn.questions)?;
        let unjudged = walk.not_known().is_some();
        self.terminal = if let Some(path) = step.first_hole() {
            let base = Location::of_step(turn.index, Some(step.id().clone()));
            Some(Halt::Incomplete(
                path.into_iter().fold(base, Location::then),
            ))
        } else {
            walk.refusal().map(|found| {
                Halt::Refused(StepRefusal::new(
                    found.location().clone(),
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
                methods: step.methods(),
                unjudged,
            }))
        }
    }
}

/// Why the editor stopped asking the backend to build steps.
enum Halt {
    Refused(StepRefusal),
    Incomplete(Location),
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod output_tests {
    use dageist_engine_contract::HandleOwner;

    use super::{Arc, Frame, Report, Schema};

    #[test]
    fn retaining_report_observations_releases_the_original_output() {
        let owner = HandleOwner::new();
        let lease = Arc::new(());
        let original_output = Arc::downgrade(&lease);
        let report = Report {
            source: Schema::default(),
            steps: Arc::from([]),
            output: Some(Frame::with_payload(&owner, lease)),
        };
        let observations = report.with_output(None);
        assert_eq!(observations.source(), report.source());
        assert!(std::ptr::eq(observations.steps(), report.steps()));
        assert!(observations.output().is_none());
        drop(report);
        assert!(original_output.upgrade().is_none());

        let restored = observations.with_output(Some(Frame::with_payload(&owner, 23_u8)));
        assert_eq!(restored.source(), observations.source());
        assert!(std::ptr::eq(restored.steps(), observations.steps()));
        assert_eq!(
            *restored.output().unwrap().payload::<u8>(&owner).unwrap(),
            23
        );
    }
}
