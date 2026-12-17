//! The document turns of a request as the pipes hold them: what is expected of each, and
//! the validation of the report, the preview and the decisions.

use super::{
    DecisionClaim, DocumentDecisionKind, DocumentRead, DocumentReadPhase, PreparedRequest,
    ReplyScope,
};
use crate::failure::{Failure, ProtocolViolation, WorkerFailure};
use crate::request::CallState;
use dageist_engine_contract::wire::{
    ControlBody, ModelError, RequestId, StreamId, WireContinuation, WireControl, WireDecision,
    WireDocumentExecution, WireDocumentMode, WireDocumentTurn, WireNativeOutcome, WireNativeStep,
    WireOperation, WireReply, WireRequest, WireResult, WireStepId, WireStepRefusal, WireStepRows,
    WireWalkTurn,
};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

impl DecisionClaim {
    pub(crate) fn publication(&self) -> Option<Option<StreamId>> {
        self.0.get().copied()
    }

    pub(crate) fn commit(&self, stream: Option<StreamId>) -> Result<(), WorkerFailure> {
        self.0
            .set(stream)
            .map_err(|_| WorkerFailure::Unexpected("one document decision claim"))
    }
}

impl PreparedRequest {
    pub(crate) fn new(scope: ReplyScope, operation: WireOperation) -> Result<Self, WorkerFailure> {
        Self::prepare(scope, operation, None)
    }

    pub(crate) fn child(
        scope: ReplyScope,
        operation: WireOperation,
        parent: WireDocumentTurn,
    ) -> Result<Self, WorkerFailure> {
        Self::prepare(scope, operation, Some(parent))
    }

    fn prepare(
        scope: ReplyScope,
        operation: WireOperation,
        parent_document: Option<WireDocumentTurn>,
    ) -> Result<Self, WorkerFailure> {
        let document = matches!(operation, WireOperation::Document(_)).then(|| {
            Mutex::new(DocumentRead {
                phase: DocumentReadPhase::BeforeWalk,
                stop_claimed: false,
                streams: HashSet::new(),
            })
        });
        let control = WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Request(WireRequest {
                remaining_ms: 0,
                parent_document,
                operation,
            }),
        )
        .map_err(WorkerFailure::Control)?;
        Ok(Self {
            scope,
            control,
            document,
        })
    }

    pub(super) fn document_read(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, DocumentRead>, WorkerFailure> {
        self.document
            .as_ref()
            .ok_or(WorkerFailure::Unexpected("document parent"))?
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("document turn lock"))
    }

    fn expected_walk_id(
        &self,
        phase: &DocumentReadPhase,
        ordinal: u64,
    ) -> Result<&WireStepId, WorkerFailure> {
        let expected = match phase {
            DocumentReadPhase::BeforeWalk => Some(0),
            DocumentReadPhase::Deciding {
                ordinal,
                decision: DocumentDecisionKind::Allow,
                claimed,
            } if claimed.publication().is_some() => ordinal.checked_add(1),
            _ => None,
        };
        let WireOperation::Document(document) = self.operation() else {
            return Err(WorkerFailure::Unexpected("document parent"));
        };
        let index = usize::try_from(ordinal).ok();
        if expected != Some(ordinal) {
            return Err(WorkerFailure::Protocol(ProtocolViolation::WalkOutOfOrder));
        }
        index
            .and_then(|index| document.steps.get(index))
            .ok_or(WorkerFailure::Protocol(ProtocolViolation::WalkOutOfOrder))
    }

    pub(super) fn admit_walk_stream(
        &self,
        ordinal: u64,
        stream: StreamId,
    ) -> Result<(), WorkerFailure> {
        let mut document = self.document_read()?;
        self.expected_walk_id(&document.phase, ordinal)?;
        if !document.streams.insert(stream) {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::RepeatedWalkStream,
            ));
        }
        Ok(())
    }

    pub(super) fn observe_walk(&self, turn: &WireWalkTurn) -> Result<(), WorkerFailure> {
        let mut document = self.document_read()?;
        let id = self.expected_walk_id(&document.phase, turn.ordinal)?;
        if turn.index != turn.ordinal || turn.id != *id {
            return Err(WorkerFailure::Protocol(ProtocolViolation::WalkOutOfOrder));
        }
        document.phase = DocumentReadPhase::Waiting(turn.ordinal);
        Ok(())
    }

    pub(crate) fn prepare_decision(
        &self,
        continuation: &WireContinuation,
    ) -> Result<Arc<DecisionClaim>, WorkerFailure> {
        let mut document = self.document_read()?;
        if !matches!(document.phase, DocumentReadPhase::Waiting(ordinal) if ordinal == continuation.ordinal)
        {
            return Err(WorkerFailure::Unexpected(
                "decision for the observed document turn",
            ));
        }
        let claimed = Arc::new(DecisionClaim::default());
        document.phase = DocumentReadPhase::Deciding {
            ordinal: continuation.ordinal,
            decision: match &continuation.decision {
                WireDecision::Allow { .. } => DocumentDecisionKind::Allow,
                WireDecision::Stop {} => DocumentDecisionKind::Stop,
                WireDecision::Engine { .. } => DocumentDecisionKind::Engine,
            },
            claimed: Arc::clone(&claimed),
        };
        Ok(claimed)
    }

    pub(super) fn admit_document_terminal_stream(
        &self,
        stream: StreamId,
    ) -> Result<(), WorkerFailure> {
        let mut document = self.document_read()?;
        terminal_decision(&document.phase)?;
        if !document.streams.insert(stream) {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::RepeatedTerminalStream,
            ));
        }
        Ok(())
    }

    pub(super) fn claim_schema_resolution_stop(&self) -> Result<(), WorkerFailure> {
        let WireOperation::Document(document) = self.operation() else {
            return Err(WorkerFailure::Unexpected(
                "a written schema resolution request",
            ));
        };
        let mut read = self.document_read()?;
        if !matches!(document.mode, WireDocumentMode::SchemaResolution { .. }) || read.stop_claimed
        {
            return Err(WorkerFailure::Unexpected(
                "one Stop for the active schema resolution",
            ));
        }
        read.stop_claimed = true;
        Ok(())
    }

    pub(super) fn expect_document_terminal(&self, body: &ControlBody) -> Result<(), WorkerFailure> {
        if let ControlBody::Reply(WireReply::Document(WireResult::Engine(error))) = body {
            let error = error.clone().into_model();
            if crate::failure::retires_generation(&error) {
                return Ok(());
            }
        }

        let document = self.document_read()?;
        if matches!(
            body,
            ControlBody::Reply(WireReply::Document(WireResult::Value(None)))
        ) {
            // Check at authenticated reader publication, before yielding to the actor.
            // A Stop claimed after this read cannot authorize this terminal.
            return if document.stop_claimed {
                Ok(())
            } else {
                Err(WorkerFailure::Model(ModelError::Shape {
                    model: "document reply",
                    expected: "a claimed stop of the active plan",
                }))
            };
        }
        let decision = terminal_decision(&document.phase)?;
        if let ControlBody::Reply(WireReply::Document(WireResult::Value(report))) = body {
            let WireOperation::Document(document) = self.operation() else {
                return Err(WorkerFailure::Unexpected("document parent"));
            };
            match (document.mode, report) {
                (
                    mode @ (WireDocumentMode::SchemaResolution { .. }
                    | WireDocumentMode::Counted { .. }),
                    Some(WireDocumentExecution::Report { steps, output, .. }),
                ) => validate_document_report(
                    &document.steps,
                    steps,
                    output.is_some(),
                    decision,
                    matches!(mode, WireDocumentMode::Counted { .. }),
                )?,
                (
                    WireDocumentMode::Preview { .. },
                    Some(WireDocumentExecution::Preview { rows, refusal }),
                ) => validate_document_preview(
                    &document.steps,
                    rows.is_some(),
                    refusal.as_ref(),
                    decision,
                )?,
                (mode, _) => {
                    return Err(WorkerFailure::Model(ModelError::Shape {
                        model: "document reply",
                        expected: match mode {
                            WireDocumentMode::SchemaResolution { .. } => {
                                "a report for the direct schema resolution"
                            }
                            WireDocumentMode::Counted { .. } => "a report for Counted",
                            WireDocumentMode::Preview { .. } => "a result for Preview",
                        },
                    }));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn scope(&self) -> ReplyScope {
        self.scope
    }

    fn request(&self) -> &WireRequest {
        let ControlBody::Request(request) = self.control.body() else {
            unreachable!("a prepared request owns a request control");
        };
        request
    }

    pub(crate) fn operation(&self) -> &WireOperation {
        &self.request().operation
    }

    pub(crate) fn active_outgoing_stream(
        &self,
        opening: Option<StreamId>,
    ) -> Result<Option<StreamId>, WorkerFailure> {
        if self.document.is_none() {
            return Ok(opening);
        }
        let document = self.document_read()?;
        Ok(match &document.phase {
            DocumentReadPhase::BeforeWalk => opening,
            DocumentReadPhase::Waiting(_) => None,
            DocumentReadPhase::Deciding { claimed, .. } => claimed.publication().flatten(),
        })
    }

    pub(crate) fn parent(&self) -> Option<WireDocumentTurn> {
        self.request().parent_document
    }
}

fn terminal_decision(
    phase: &DocumentReadPhase,
) -> Result<Option<(u64, DocumentDecisionKind)>, WorkerFailure> {
    match phase {
        DocumentReadPhase::BeforeWalk => Ok(None),
        DocumentReadPhase::Deciding {
            ordinal,
            decision,
            claimed,
        } if claimed.publication().is_some() => Ok(Some((*ordinal, *decision))),
        _ => Err(WorkerFailure::Protocol(
            ProtocolViolation::TerminalAfterDecisionClaim,
        )),
    }
}

// A native report ends an Allow with the full valid document or a refusal at
// that very step. Only the editor's Stop ends a prefix whose schema was resolved.
pub(super) fn validate_document_report(
    document_steps: &[WireStepId],
    observed: &[WireNativeStep],
    has_output: bool,
    last_decision: Option<(u64, DocumentDecisionKind)>,
    counted: bool,
) -> Result<(), WorkerFailure> {
    let fault = || {
        WorkerFailure::Model(ModelError::Shape {
            model: "document report",
            expected: if counted {
                "observations and output authorized by the Counted run"
            } else {
                "observations and output authorized by the schema resolution's final decision"
            },
        })
    };
    let valid = |step: &WireNativeStep| matches!(step.outcome, WireNativeOutcome::Valid { .. });
    let expected_steps = match last_decision {
        None if document_steps.is_empty() && has_output => 0,
        Some((ordinal, DocumentDecisionKind::Stop))
            if !has_output && observed.iter().all(valid) =>
        {
            usize::try_from(ordinal).map_err(|_| fault())?
        }
        Some((ordinal, DocumentDecisionKind::Allow)) => {
            let correct_outcome = if has_output {
                observed.len() == document_steps.len() && observed.iter().all(valid)
            } else {
                observed.split_last().is_some_and(|(last, earlier)| {
                    matches!(last.outcome, WireNativeOutcome::Refused { .. })
                        && earlier.iter().all(valid)
                })
            };
            if !correct_outcome {
                return Err(fault());
            }
            usize::try_from(ordinal)
                .ok()
                .and_then(|index| index.checked_add(1))
                .ok_or_else(fault)?
        }
        _ => return Err(fault()),
    };
    if observed.len() != expected_steps
        || observed.len() > document_steps.len()
        || !observed
            .iter()
            .zip(document_steps)
            .enumerate()
            .all(|(index, (step, id))| usize::try_from(step.index) == Ok(index) && step.id == *id)
        || if counted {
            !valid_counted_rows(observed)
        } else {
            !observed
                .iter()
                .all(|step| matches!(step.rows, WireStepRows::NotCounted {}))
        }
    {
        return Err(fault());
    }
    if let Some((last, preceding)) = observed.split_last()
        && let WireNativeOutcome::Refused { refusal } = &last.outcome
        && !refusal_matches_step(refusal, document_steps, preceding.len())?
    {
        return Err(fault());
    }
    Ok(())
}

fn valid_counted_rows(observed: &[WireNativeStep]) -> bool {
    enum Counting<'a> {
        Active,
        Failed(&'a WireStepId),
        Ended,
    }
    let mut counting = Counting::Active;
    for step in observed {
        if matches!(step.outcome, WireNativeOutcome::Refused { .. }) {
            return matches!(step.rows, WireStepRows::NotCounted {});
        }
        counting = match (counting, &step.rows) {
            (Counting::Active, WireStepRows::Counted { .. }) => Counting::Active,
            (Counting::Active, WireStepRows::Failed { .. }) => Counting::Failed(&step.id),
            (Counting::Failed(expected), WireStepRows::NotReached { failed })
                if failed == expected =>
            {
                Counting::Failed(expected)
            }
            // Row preparation can stop at a rebuild refusal even after schema resolution succeeded.
            (Counting::Active | Counting::Ended, WireStepRows::NotCounted {}) => Counting::Ended,
            _ => return false,
        };
    }
    true
}

pub(super) fn validate_document_preview(
    document_steps: &[WireStepId],
    has_rows: bool,
    refusal: Option<&WireStepRefusal>,
    last_decision: Option<(u64, DocumentDecisionKind)>,
) -> Result<(), WorkerFailure> {
    let authorized = match (last_decision, has_rows, refusal) {
        (None, true, None) => document_steps.is_empty(),
        (Some((_, DocumentDecisionKind::Stop)), false, None) => true,
        (Some((ordinal, DocumentDecisionKind::Allow)), true, None) => usize::try_from(ordinal)
            .ok()
            .is_some_and(|index| document_steps.len().checked_sub(1) == Some(index)),
        (Some((ordinal, DocumentDecisionKind::Allow)), false, Some(refusal)) => {
            match usize::try_from(ordinal) {
                Ok(index) => refusal_matches_step(refusal, document_steps, index)?,
                Err(_) => false,
            }
        }
        _ => false,
    };
    if authorized {
        Ok(())
    } else {
        Err(WorkerFailure::Model(ModelError::Shape {
            model: "document preview",
            expected: "rows or a refusal authorized by the Preview's final decision",
        }))
    }
}

fn refusal_matches_step(
    refusal: &WireStepRefusal,
    document_steps: &[WireStepId],
    index: usize,
) -> Result<bool, WorkerFailure> {
    let refusal = refusal.clone().into_model().map_err(WorkerFailure::Model)?;
    let location = refusal.location();
    Ok(location.step_index() == Some(index)
        && location
            .step_id()
            .is_some_and(|id| document_steps.get(index) == Some(&WireStepId::from_model(id))))
}

pub(super) fn document_stopped(state: &CallState) -> Result<bool, Failure> {
    if let Some(failure) = state.latch_failure() {
        return Err(failure);
    }
    if state.remaining_ms() == 0 {
        return Err(Failure::Deadline);
    }
    Ok(state.stop_requested())
}

pub(super) fn decision_stream(parent: RequestId, ordinal: u64) -> Result<StreamId, WorkerFailure> {
    // The initial Request reserves the stream whose number is the parent ID.
    ordinal
        .checked_add(1)
        .and_then(|stream| stream.checked_add(u64::from(stream >= parent.get())))
        .and_then(StreamId::new)
        .ok_or(WorkerFailure::IdentityExhausted)
}
