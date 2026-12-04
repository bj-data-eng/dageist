use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use dageist_engine_contract::EnvironmentChange;
use dageist_engine_contract::wire::{
    ChunkError, ControlBody, ControlError, ControlPacket, ControlTransfer, Epoch, FrameError,
    FrameKind, FrameProgress, FrameReader, ModelError, RequestId, StreamId, TransferError,
    TransferRole, WireBlockStream, WireContinuation, WireControl, WireDecision, WireFrame,
    WireOperation, WireReply, WireRequest, WireResult, WireTableRef, WireWalkTurn,
};
use dageist_engine_contract::wire::{StoppableCall, WireDocumentTurn};
use dageist_engine_contract::wire::{
    WireDocumentExecution, WireDocumentMode, WireNativeOutcome, WireNativeStep, WireStepId,
    WireStepRefusal, WireStepRows,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::process::{Child, ChildStderr, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::WorkerLaunch;
use crate::block_stream::{BlockAssembly, ReceivedBlock};
use crate::failure::{Failure, ProtocolViolation, WorkerFailure};
use crate::request::{CALL_CAPACITY, CallState, WriteClaim};

const STDERR_CAP: usize = 64 * 1024;
const EXIT_DIAGNOSTIC_BUDGET: Duration = Duration::from_millis(50);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

pub(crate) struct Pipes {
    child: Child,
    stdout: mpsc::Receiver<Result<Incoming, WorkerFailure>>,
    stdout_eof: Option<tokio::time::Instant>,
    stop_writes: Arc<AtomicBool>,
    expected_replies: ReplyExpectations,
    stdin: mpsc::Sender<Write>,
    stderr_tail: Arc<Mutex<VecDeque<u8>>>,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
    stderr: Option<JoinHandle<()>>,
}

pub(crate) enum Incoming {
    Control(WireControl),
    Block {
        epoch: Epoch,
        id: RequestId,
        block: ReceivedBlock,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ReplyScope {
    pub(crate) epoch: Epoch,
    pub(crate) id: RequestId,
}

struct ExpectedReply {
    /// Whether the reply is to the question of the worker's memory, which has a slot beside the
    /// calls' rather than one of them.
    probe: bool,
    state: Arc<CallState>,
    opening: Option<ReplyOpening>,
    document: Option<Arc<PreparedRequest>>,
    hosted: Option<WireDocumentTurn>,
}

enum ReplyOpening {
    Control,
    Block(ExpectedBlock),
}

struct OpenedReply {
    opening: ReplyOpening,
    sent_stream: Option<StreamId>,
    document: Option<OpenedDocument>,
    hosted: Option<WireDocumentTurn>,
}

struct OpenedDocument {
    request: Arc<PreparedRequest>,
    state: Arc<CallState>,
}

struct ExpectedBlock {
    row_limit: u64,
    projection_width: Option<usize>,
    progress: Arc<BlockProgress>,
}

#[derive(Default)]
struct BlockProgress(Mutex<Option<(usize, usize)>>);

impl BlockProgress {
    fn record(&self, expected: usize, received: usize) {
        if let Ok(mut progress) = self.0.lock() {
            *progress = Some((expected, received));
        }
    }

    fn unfinished(&self) -> Option<(usize, usize)> {
        self.0
            .lock()
            .ok()?
            .filter(|(expected, received)| received < expected)
    }
}

#[derive(Clone, Default)]
struct ReplyExpectations(Arc<Mutex<HashMap<ReplyScope, ExpectedReply>>>);

impl ReplyExpectations {
    #[cfg(test)]
    fn reserve(
        &self,
        scope: ReplyScope,
        state: Arc<CallState>,
        operation: &WireOperation,
    ) -> Result<ReplyReservation, WorkerFailure> {
        self.reserve_with_document(scope, state, operation, None, None)
    }

    fn reserve_with_document(
        &self,
        scope: ReplyScope,
        state: Arc<CallState>,
        operation: &WireOperation,
        document: Option<Arc<PreparedRequest>>,
        hosted: Option<WireDocumentTurn>,
    ) -> Result<ReplyReservation, WorkerFailure> {
        let mut expected = self
            .0
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?;
        if expected.contains_key(&scope) {
            return Err(WorkerFailure::Unexpected(
                "one reservation for each worker request",
            ));
        }
        if let Some(turn) = hosted {
            Self::hosted_parent(&expected, scope.epoch, turn)?;
            if expected.values().any(|record| {
                record
                    .hosted
                    .is_some_and(|hosted| hosted.request == turn.request)
            }) {
                return Err(WorkerFailure::Protocol(
                    ProtocolViolation::ChildForSettledTurn,
                ));
            }
        } else if matches!(operation, WireOperation::Memory) {
            if expected.values().any(|record| record.probe) {
                return Err(WorkerFailure::Unexpected(
                    "one reservation for the worker's memory",
                ));
            }
        } else if expected
            .values()
            .filter(|record| record.hosted.is_none() && !record.probe)
            .count()
            >= CALL_CAPACITY
        {
            return Err(WorkerFailure::Unexpected(
                "bounded worker reply reservations",
            ));
        }
        let (opening, block) = match operation {
            WireOperation::Block {
                table,
                length,
                columns,
                ..
            } => {
                let progress = Arc::new(BlockProgress::default());
                let block = ExpectedBlock {
                    row_limit: *length,
                    // Stored reads use lazy Polars expressions that can expand column selectors.
                    projection_width: (matches!(table, WireTableRef::Window(_))
                        && !columns.is_empty())
                    .then_some(columns.len()),
                    progress: Arc::clone(&progress),
                };
                (ReplyOpening::Block(block), Some(progress))
            }
            _ => (ReplyOpening::Control, None),
        };
        expected.insert(
            scope,
            ExpectedReply {
                probe: matches!(operation, WireOperation::Memory),
                state,
                opening: Some(opening),
                document,
                hosted,
            },
        );
        Ok(ReplyReservation {
            expected: self.clone(),
            scope,
            block,
        })
    }

    fn open(&self, scope: ReplyScope) -> Result<OpenedReply, WorkerFailure> {
        let mut expected = self
            .0
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?;
        expected
            .get_mut(&scope)
            .filter(|expected| expected.state.may_have_written())
            .and_then(|expected| {
                expected.opening.take().map(|opening| OpenedReply {
                    opening,
                    sent_stream: expected.state.sent_stream(),
                    document: expected.document.as_ref().map(|request| OpenedDocument {
                        request: Arc::clone(request),
                        state: Arc::clone(&expected.state),
                    }),
                    hosted: expected.hosted,
                })
            })
            .ok_or(WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply))
    }

    fn hosted_parent(
        expected: &HashMap<ReplyScope, ExpectedReply>,
        epoch: Epoch,
        turn: WireDocumentTurn,
    ) -> Result<&ExpectedReply, WorkerFailure> {
        let scope = ReplyScope {
            epoch,
            id: turn.request,
        };
        let parent = expected
            .get(&scope)
            .filter(|parent| parent.opening.is_some() && parent.state.may_have_written())
            .ok_or(WorkerFailure::Protocol(
                ProtocolViolation::ChildWithoutParent,
            ))?;
        let document = parent.document.as_deref().ok_or(WorkerFailure::Protocol(
            ProtocolViolation::ChildWithoutParent,
        ))?;
        if !matches!(document.document_read()?.phase, DocumentReadPhase::Waiting(ordinal) if ordinal == turn.ordinal)
        {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::ChildForSettledTurn,
            ));
        }
        Ok(parent)
    }

    fn child_reply_role(
        &self,
        epoch: Epoch,
        parent: WireDocumentTurn,
    ) -> Result<TransferRole, WorkerFailure> {
        let expected = self
            .0
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?;
        let owner = Self::hosted_parent(&expected, epoch, parent)?;
        if owner.state.latch_failure().is_some() {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::ChildReplyForSettledParent,
            ));
        }
        Ok(TransferRole::ChildReply { parent })
    }

    fn document_for_walk(&self, scope: ReplyScope) -> Result<Arc<PreparedRequest>, WorkerFailure> {
        let expected = self
            .0
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?;
        let owner = expected
            .get(&scope)
            .filter(|expected| expected.opening.is_some() && expected.state.may_have_written())
            .ok_or(WorkerFailure::Protocol(
                ProtocolViolation::WalkWithoutParent,
            ))?;
        let parent = owner.document.clone().ok_or(WorkerFailure::Protocol(
            ProtocolViolation::WalkWithoutParent,
        ))?;
        if owner.state.latch_failure().is_some() {
            return Err(scope.fault(WorkerFailure::Protocol(
                ProtocolViolation::WalkForSettledParent,
            )));
        }
        Ok(parent)
    }

    fn any_claimed_opening(&self) -> Result<bool, WorkerFailure> {
        let expected = self
            .0
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?;
        Ok(expected
            .values()
            .any(|expected| expected.opening.is_some() && expected.state.may_have_written()))
    }
}

pub(crate) struct ReplyReservation {
    expected: ReplyExpectations,
    scope: ReplyScope,
    block: Option<Arc<BlockProgress>>,
}

impl ReplyReservation {
    pub(crate) fn unfinished_block(&self) -> Option<(usize, usize)> {
        self.block.as_ref()?.unfinished()
    }
}

impl Drop for ReplyReservation {
    fn drop(&mut self) {
        if let Ok(mut expected) = self.expected.0.lock() {
            expected.remove(&self.scope);
        }
    }
}

pub(crate) enum Outgoing {
    Control(WireControl),
    Signal {
        request: Arc<PreparedRequest>,
        state: Arc<CallState>,
        signal: CallSignal,
    },
    DocumentChild {
        request: Arc<PreparedRequest>,
        state: Arc<CallState>,
        parent_state: Arc<CallState>,
    },
    DocumentDecision {
        scope: ReplyScope,
        continuation: Box<WireContinuation>,
        state: Arc<CallState>,
        claimed: Arc<DecisionClaim>,
    },
    Operation {
        request: Arc<PreparedRequest>,
        state: Arc<CallState>,
    },
}

#[derive(Default)]
pub(crate) struct DecisionClaim(OnceLock<Option<StreamId>>);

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

pub(crate) struct PreparedRequest {
    scope: ReplyScope,
    control: WireControl,
    document: Option<Mutex<DocumentRead>>,
}

struct DocumentRead {
    phase: DocumentReadPhase,
    stop_claimed: bool,
    // Inbound identities are bounded by the eligible Walks and one terminal.
    streams: HashSet<StreamId>,
}

enum DocumentReadPhase {
    BeforeWalk,
    Waiting(u64),
    Deciding {
        ordinal: u64,
        decision: DocumentDecisionKind,
        claimed: Arc<DecisionClaim>,
    },
}

#[derive(Clone, Copy)]
enum DocumentDecisionKind {
    Allow,
    Stop,
    Engine,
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

    fn document_read(&self) -> Result<std::sync::MutexGuard<'_, DocumentRead>, WorkerFailure> {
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

    fn admit_walk_stream(&self, ordinal: u64, stream: StreamId) -> Result<(), WorkerFailure> {
        let mut document = self.document_read()?;
        self.expected_walk_id(&document.phase, ordinal)?;
        if !document.streams.insert(stream) {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::RepeatedWalkStream,
            ));
        }
        Ok(())
    }

    fn observe_walk(&self, turn: &WireWalkTurn) -> Result<(), WorkerFailure> {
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

    fn admit_document_terminal_stream(&self, stream: StreamId) -> Result<(), WorkerFailure> {
        let mut document = self.document_read()?;
        terminal_decision(&document.phase)?;
        if !document.streams.insert(stream) {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::RepeatedTerminalStream,
            ));
        }
        Ok(())
    }

    fn claim_plan_stop(&self) -> Result<(), WorkerFailure> {
        let WireOperation::Document(document) = self.operation() else {
            return Err(WorkerFailure::Unexpected("a written Plan request"));
        };
        let mut read = self.document_read()?;
        if !matches!(document.mode, WireDocumentMode::Plan { .. }) || read.stop_claimed {
            return Err(WorkerFailure::Unexpected("one Stop for the active Plan"));
        }
        read.stop_claimed = true;
        Ok(())
    }

    fn expect_document_terminal(&self, body: &ControlBody) -> Result<(), WorkerFailure> {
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
                    mode @ (WireDocumentMode::Plan { .. } | WireDocumentMode::Counted { .. }),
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
                            WireDocumentMode::Plan { .. } => "a report for the direct Plan",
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
// that very step. Only the editor's Stop ends a successfully planned prefix.
fn validate_document_report(
    planned: &[WireStepId],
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
                "observations and output authorized by the Plan's final decision"
            },
        })
    };
    let valid = |step: &WireNativeStep| matches!(step.outcome, WireNativeOutcome::Valid { .. });
    let expected_steps = match last_decision {
        None if planned.is_empty() && has_output => 0,
        Some((ordinal, DocumentDecisionKind::Stop))
            if !has_output && observed.iter().all(valid) =>
        {
            usize::try_from(ordinal).map_err(|_| fault())?
        }
        Some((ordinal, DocumentDecisionKind::Allow)) => {
            let correct_outcome = if has_output {
                observed.len() == planned.len() && observed.iter().all(valid)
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
        || observed.len() > planned.len()
        || !observed
            .iter()
            .zip(planned)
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
        && !refusal_matches_step(refusal, planned, preceding.len())?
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
            // Row preparation can stop at a rebuild refusal even after planning succeeded.
            (Counting::Active | Counting::Ended, WireStepRows::NotCounted {}) => Counting::Ended,
            _ => return false,
        };
    }
    true
}

fn validate_document_preview(
    planned: &[WireStepId],
    has_rows: bool,
    refusal: Option<&WireStepRefusal>,
    last_decision: Option<(u64, DocumentDecisionKind)>,
) -> Result<(), WorkerFailure> {
    let authorized = match (last_decision, has_rows, refusal) {
        (None, true, None) => planned.is_empty(),
        (Some((_, DocumentDecisionKind::Stop)), false, None) => true,
        (Some((ordinal, DocumentDecisionKind::Allow)), true, None) => usize::try_from(ordinal)
            .ok()
            .is_some_and(|index| planned.len().checked_sub(1) == Some(index)),
        (Some((ordinal, DocumentDecisionKind::Allow)), false, Some(refusal)) => {
            match usize::try_from(ordinal) {
                Ok(index) => refusal_matches_step(refusal, planned, index)?,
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
    planned: &[WireStepId],
    index: usize,
) -> Result<bool, WorkerFailure> {
    let refusal = refusal.clone().into_model().map_err(WorkerFailure::Model)?;
    let place = refusal.place();
    Ok(place.step_index() == Some(index)
        && place
            .step_id()
            .is_some_and(|id| planned.get(index) == Some(&WireStepId::from_model(id))))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallSignal {
    Stop(StoppableCall),
    Settle(StoppableCall),
}

impl CallSignal {
    fn body(self) -> ControlBody {
        match self {
            Self::Stop(call) => ControlBody::Stop { call },
            Self::Settle(call) => ControlBody::Settle { call },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteReceipt {
    Hello(Epoch),
    Release(Epoch),
    Open(ReplyScope),
    OpenChild(ReplyScope, WireDocumentTurn, Option<StreamId>),
    Signal(ReplyScope, CallSignal),
    Decide(ReplyScope, u64, Option<StreamId>),
    Stopped(ReplyScope),
    ChildStopped(ReplyScope, WireDocumentTurn),
    DecideStopped(ReplyScope, u64),
}

impl WriteReceipt {
    pub(crate) fn require(self, expected: Self, description: &'static str) -> Result<(), Failure> {
        if self == expected {
            return Ok(());
        }
        Err(WorkerFailure::Unexpected(description).into())
    }
}

type WriteOutcome = Result<WriteReceipt, Failure>;

struct Write {
    outgoing: Outgoing,
    completion: oneshot::Sender<WriteOutcome>,
}

#[derive(Clone)]
pub(crate) struct WorkerWriter(mpsc::Sender<Write>);

impl WorkerWriter {
    pub(crate) async fn send(self, outgoing: Outgoing) -> WriteOutcome {
        let (completion, written) = oneshot::channel();
        self.0
            .send(Write {
                outgoing,
                completion,
            })
            .await
            .map_err(|_| WorkerFailure::Unexpected("active worker writer"))?;
        written
            .await
            .map_err(|_| WorkerFailure::Unexpected("worker write completion"))?
    }
}

impl Pipes {
    pub(crate) fn spawn(launch: &WorkerLaunch, epoch: Epoch) -> Result<Self, WorkerFailure> {
        let mut spill = std::fs::DirBuilder::new();
        spill.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            spill.mode(0o700);
        }
        spill
            .create(&launch.spill_root)
            .map_err(|error| WorkerFailure::Io("create worker spill cache", error))?;

        let mut command = Command::new(&launch.executable);
        command
            .args(&launch.arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        for change in &launch.environment {
            match change {
                EnvironmentChange::Set { name, value } => command.env(name, value),
                EnvironmentChange::Remove { name } => command.env_remove(name),
            };
        }
        let mut child = command
            .spawn()
            .map_err(|error| WorkerFailure::Io("launch engine worker", error))?;
        let stdout = child
            .stdout
            .take()
            .ok_or(WorkerFailure::Unexpected("piped worker output"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or(WorkerFailure::Unexpected("piped worker input"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or(WorkerFailure::Unexpected("piped worker diagnostics"))?;
        let (write, write_requests) = mpsc::channel(1);
        let (controls, read) = mpsc::channel(1);
        let expected_replies = ReplyExpectations::default();
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_CAP)));
        let stop_writes = Arc::new(AtomicBool::new(false));
        Ok(Self {
            child,
            stdout: read,
            stdout_eof: None,
            stdin: write,
            reader: tokio::spawn(read_replies(
                stdout,
                controls,
                expected_replies.clone(),
                epoch,
            )),
            expected_replies,
            writer: tokio::spawn(write_frames(
                stdin,
                write_requests,
                Arc::clone(&stop_writes),
            )),
            stop_writes,
            stderr: Some(tokio::spawn(drain_stderr(stderr, Arc::clone(&stderr_tail)))),
            stderr_tail,
        })
    }

    /// The operating system's identity of the worker, while it runs.
    pub(crate) fn process_id(&self) -> Option<u32> {
        self.child.id()
    }

    pub(crate) fn writer(&self) -> WorkerWriter {
        WorkerWriter(self.stdin.clone())
    }

    pub(crate) fn expect_reply(
        &self,
        request: &Arc<PreparedRequest>,
        state: Arc<CallState>,
    ) -> Result<ReplyReservation, WorkerFailure> {
        let document = request.document.is_some().then(|| Arc::clone(request));
        self.expected_replies.reserve_with_document(
            request.scope(),
            state,
            request.operation(),
            document,
            request.parent(),
        )
    }

    pub(crate) fn stdout_closed(&self) -> bool {
        self.stdout_eof.is_some()
    }

    pub(crate) async fn receive(&mut self) -> Result<Incoming, WorkerFailure> {
        loop {
            if let Some(result) = self.receive_event().await {
                return result;
            }
        }
    }

    // A new EOF returns immediately so the actor stops dispatching before it
    // polls any other ready event. Subsequent reads share the diagnostic cutoff.
    pub(crate) async fn receive_event(&mut self) -> Option<Result<Incoming, WorkerFailure>> {
        let Some(deadline) = self.stdout_eof else {
            if let Some(frame) = self.stdout.recv().await {
                return Some(frame);
            }
            self.stdout_eof = Some(tokio::time::Instant::now() + EXIT_DIAGNOSTIC_BUDGET);
            self.stop_writes.store(true, Ordering::Release);
            return None;
        };
        let status = match tokio::time::timeout_at(deadline, self.child.wait()).await {
            Ok(Ok(status)) => Some(status),
            Ok(Err(error)) => return Some(Err(WorkerFailure::Cleanup(error))),
            Err(_) => None,
        };
        finish_diagnostics(&mut self.stderr, deadline).await;
        let stderr = self
            .stderr_tail
            .lock()
            .map(|tail| tail.iter().copied().collect())
            .unwrap_or_default();
        Some(Err(WorkerFailure::Exited { status, stderr }))
    }

    pub(crate) async fn close(mut self, graceful: bool) -> Result<(), WorkerFailure> {
        self.writer.abort();
        let _ = self.writer.await;
        let reaped = if graceful {
            match tokio::time::timeout(SHUTDOWN_GRACE, self.child.wait()).await {
                Ok(status) => status.map(|_| ()),
                Err(_) => self.child.kill().await,
            }
        } else {
            self.child.kill().await
        };
        self.reader.abort();
        let _ = self.reader.await;
        let deadline = self
            .stdout_eof
            .unwrap_or_else(|| tokio::time::Instant::now() + EXIT_DIAGNOSTIC_BUDGET);
        finish_diagnostics(&mut self.stderr, deadline).await;
        reaped.map_err(WorkerFailure::Cleanup)
    }
}

async fn finish_diagnostics(task: &mut Option<JoinHandle<()>>, deadline: tokio::time::Instant) {
    if let Some(handle) = task.as_mut()
        && tokio::time::timeout_at(deadline, &mut *handle)
            .await
            .is_err()
    {
        handle.abort();
        let _ = handle.await;
    }
    *task = None;
}

async fn read_replies(
    mut input: ChildStdout,
    output: mpsc::Sender<Result<Incoming, WorkerFailure>>,
    expected_replies: ReplyExpectations,
    epoch: Epoch,
) {
    let mut reader = ReplyReader::new(&mut input, &expected_replies, epoch);
    loop {
        let reply = match reader.next_reply().await {
            Ok(Some(reply)) => reply,
            Ok(None) => break,
            Err(error) => {
                let _ = output.send(Err(error)).await;
                break;
            }
        };
        if output.send(Ok(reply)).await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
async fn read_reply(
    input: &mut (impl AsyncRead + Unpin),
    expected_replies: &ReplyExpectations,
    epoch: Epoch,
) -> Result<Option<Incoming>, WorkerFailure> {
    ReplyReader::new(input, expected_replies, epoch)
        .next_reply()
        .await
}

struct ReplyReader<'a, Input> {
    input: &'a mut Input,
    expected_replies: &'a ReplyExpectations,
    epoch: Epoch,
    block: Option<ActiveBlock>,
}

struct ActiveBlock {
    scope: ReplyScope,
    assembly: BlockAssembly,
    progress: Arc<BlockProgress>,
}

impl<'a, Input: AsyncRead + Unpin> ReplyReader<'a, Input> {
    fn new(input: &'a mut Input, expected_replies: &'a ReplyExpectations, epoch: Epoch) -> Self {
        Self {
            input,
            expected_replies,
            epoch,
            block: None,
        }
    }

    async fn next_reply(&mut self) -> Result<Option<Incoming>, WorkerFailure> {
        loop {
            let expected = if self.block.is_some() {
                ExpectedFrame::BlockOrReply(self.expected_replies)
            } else {
                ExpectedFrame::Control
            };
            let frame = match read_frame(self.input, expected).await {
                Ok(Some(frame)) => frame,
                Ok(None) => {
                    return match &self.block {
                        Some(block) => Err(block.scope.fault(block.assembly.incomplete(None))),
                        None => Ok(None),
                    };
                }
                Err(error) => return Err(self.frame_failure(error)),
            };
            let reply = match frame.header().kind() {
                FrameKind::Control => self.control(&frame).await?,
                FrameKind::BinaryChunk => self.block_chunk(&frame)?,
            };
            if reply.is_some() {
                return Ok(reply);
            }
        }
    }

    fn frame_failure(&self, error: FrameReadError) -> WorkerFailure {
        let Some(block) = &self.block else {
            // An incomplete or unauthenticated frame has no decoded scope.
            return error.into_failure();
        };
        match error {
            error @ FrameReadError::PayloadIo {
                kind: FrameKind::BinaryChunk,
                ..
            } => block.scope.fault(
                block
                    .assembly
                    .incomplete(Some(Arc::new(error.into_failure()))),
            ),
            FrameReadError::Other(error @ WorkerFailure::BlockChunk(ChunkError::WrongKind)) => {
                block.scope.fault(error)
            }
            error => self.generation_fault(error.into_failure()),
        }
    }

    fn generation_fault(&self, error: WorkerFailure) -> WorkerFailure {
        WorkerFailure::Correlated {
            epoch: self.epoch,
            request: None,
            cause: Arc::new(error),
        }
    }

    fn walk_parent(&self, scope: ReplyScope) -> Result<Arc<PreparedRequest>, WorkerFailure> {
        if self.block.is_some() {
            return Err(self.generation_fault(WorkerFailure::Protocol(
                ProtocolViolation::DirectReplyDuringBlock,
            )));
        }
        self.expected_replies
            .document_for_walk(scope)
            .map_err(|error| {
                if error.correlation().is_some() {
                    error
                } else {
                    self.generation_fault(error)
                }
            })
    }

    async fn control(&mut self, frame: &WireFrame) -> Result<Option<Incoming>, WorkerFailure> {
        let control = WireControl::decode(frame)
            .map_err(|error| self.generation_fault(WorkerFailure::Control(error)))?;
        let Some(id) = control.request_id() else {
            if self.block.is_some() {
                return Err(self.generation_fault(WorkerFailure::Protocol(
                    ProtocolViolation::ScopedReplyDuringBlock,
                )));
            }
            return Ok(Some(Incoming::Control(control)));
        };
        let scope = ReplyScope {
            epoch: control.epoch(),
            id,
        };
        if let ControlBody::Walk(turn) = control.body() {
            let parent = self.walk_parent(scope)?;
            parent
                .observe_walk(turn)
                .map_err(|error| scope.fault(error))?;
            return Ok(Some(Incoming::Control(control)));
        }
        if let ControlBody::Transfer(metadata) = control.body()
            && let TransferRole::Walk { ordinal } = metadata.role
        {
            let parent = self.walk_parent(scope)?;
            parent
                .admit_walk_stream(ordinal, metadata.stream)
                .map_err(|error| scope.fault(error))?;
            let transfer = ControlTransfer::new(
                scope.epoch,
                scope.id,
                *metadata,
                TransferRole::Walk { ordinal },
            )
            .map_err(|error| scope.fault(WorkerFailure::Transfer(error)))?;
            let incoming = read_control_transfer(self.input, transfer)
                .await
                .map_err(|error| scope.fault(error))?;
            let Some(Incoming::Control(complete)) = &incoming else {
                return Err(scope.fault(WorkerFailure::Unexpected("completed document walk")));
            };
            let ControlBody::Walk(turn) = complete.body() else {
                return Err(scope.fault(WorkerFailure::Unexpected("completed document walk")));
            };
            parent
                .observe_walk(turn)
                .map_err(|error| scope.fault(error))?;
            return Ok(incoming);
        }

        let opened = self
            .expected_replies
            .open(scope)
            .map_err(|error| self.generation_fault(error))?;
        if let Some(parent) = &opened.document
            && !matches!(control.body(), ControlBody::Transfer(_))
        {
            parent
                .request
                .expect_document_terminal(control.body())
                .map_err(|error| scope.fault(error))?;
        }
        match control.body() {
            ControlBody::TransferExpired { stream } => {
                // The supervisor checks expiry against the exact admitted write.
                if self.block.is_some() {
                    let expected = match &opened.document {
                        Some(parent) => parent
                            .request
                            .active_outgoing_stream(opened.sent_stream)
                            .map_err(|error| scope.fault(error))?,
                        None => opened.sent_stream,
                    };
                    if expected != Some(*stream) {
                        return Err(scope.fault(WorkerFailure::Protocol(
                            ProtocolViolation::ExpiryForUnwrittenStream,
                        )));
                    }
                }
                Ok(Some(Incoming::Control(control)))
            }
            ControlBody::Reply(WireReply::Block(WireResult::Value(metadata))) => {
                if self.block.is_some() {
                    return Err(scope.fault(WorkerFailure::Protocol(
                        ProtocolViolation::RepeatedBlockReply,
                    )));
                }
                let ReplyOpening::Block(block) = opened.opening else {
                    return Err(scope.fault(WorkerFailure::Protocol(
                        ProtocolViolation::BlockReplyWithoutBlockRequest,
                    )));
                };
                self.start_block(scope, *metadata, block)?;
                Ok(None)
            }
            ControlBody::Reply(reply) => {
                if self.block.is_some()
                    && matches!(opened.opening, ReplyOpening::Block(_))
                        != matches!(reply, WireReply::Block(_))
                {
                    return Err(scope.fault(WorkerFailure::Model(ModelError::Shape {
                        model: "engine reply",
                        expected: "the requested operation",
                    })));
                }
                Ok(Some(Incoming::Control(control)))
            }
            _ if self.block.is_some() => Err(scope.fault(WorkerFailure::Protocol(
                ProtocolViolation::DirectReplyDuringBlock,
            ))),
            ControlBody::Transfer(metadata) => {
                let role = match opened.hosted {
                    Some(parent) => self
                        .expected_replies
                        .child_reply_role(scope.epoch, parent)
                        .map_err(|error| scope.fault(error))?,
                    None => TransferRole::Reply,
                };
                let transfer = ControlTransfer::new(scope.epoch, scope.id, *metadata, role)
                    .map_err(|error| scope.fault(WorkerFailure::Transfer(error)))?;
                if let Some(parent) = &opened.document {
                    if parent.state.latch_failure().is_some() {
                        return Err(scope.fault(WorkerFailure::Protocol(
                            ProtocolViolation::TerminalForSettledParent,
                        )));
                    }
                    parent
                        .request
                        .admit_document_terminal_stream(metadata.stream)
                        .map_err(|error| scope.fault(error))?;
                }
                let incoming = read_control_transfer(self.input, transfer)
                    .await
                    .map_err(|error| scope.fault(error))?;
                if let Some(parent) = &opened.document {
                    let Some(Incoming::Control(complete)) = &incoming else {
                        return Err(
                            scope.fault(WorkerFailure::Unexpected("completed document terminal"))
                        );
                    };
                    parent
                        .request
                        .expect_document_terminal(complete.body())
                        .map_err(|error| scope.fault(error))?;
                }
                Ok(incoming)
            }
            _ => Ok(Some(Incoming::Control(control))),
        }
    }

    fn start_block(
        &mut self,
        scope: ReplyScope,
        metadata: WireBlockStream,
        expected: ExpectedBlock,
    ) -> Result<(), WorkerFailure> {
        let assembly = BlockAssembly::new(
            scope.epoch,
            scope.id,
            metadata,
            expected.row_limit,
            expected.projection_width,
        )
        .map_err(|error| scope.fault(error))?;
        expected.progress.record(assembly.length(), 0);
        self.block = Some(ActiveBlock {
            scope,
            assembly,
            progress: expected.progress,
        });
        Ok(())
    }

    fn block_chunk(&mut self, frame: &WireFrame) -> Result<Option<Incoming>, WorkerFailure> {
        let Some(block) = &mut self.block else {
            return Err(WorkerFailure::Control(ControlError::WrongKind));
        };
        let scope = block.scope;
        block
            .assembly
            .push(frame)
            .map_err(|error| scope.fault(error))?;
        let received = block.assembly.received();
        let length = block.assembly.length();
        block.progress.record(length, received);
        if received < length {
            return Ok(None);
        }
        let block = self
            .block
            .take()
            .expect("the completed block remains active");
        let block = block
            .assembly
            .finish()
            .map_err(|error| scope.fault(error))?;
        Ok(Some(Incoming::Block {
            epoch: scope.epoch,
            id: scope.id,
            block,
        }))
    }
}

impl ReplyScope {
    fn fault(self, error: WorkerFailure) -> WorkerFailure {
        WorkerFailure::Correlated {
            epoch: self.epoch,
            request: Some(self.id),
            cause: Arc::new(error),
        }
    }
}

async fn read_control_transfer(
    input: &mut (impl AsyncRead + Unpin),
    mut transfer: ControlTransfer,
) -> Result<Option<Incoming>, WorkerFailure> {
    loop {
        let Some(frame) = read_frame(input, ExpectedFrame::ControlChunk)
            .await
            .map_err(FrameReadError::into_failure)?
        else {
            transfer.finish().map_err(WorkerFailure::Transfer)?;
            return Ok(None);
        };
        if let Some(control) = transfer.push(&frame).map_err(WorkerFailure::Transfer)? {
            if matches!(
                control.body(),
                ControlBody::Reply(WireReply::Block(WireResult::Value(_)))
            ) {
                return Err(WorkerFailure::Protocol(
                    ProtocolViolation::DirectBlockHeader,
                ));
            }
            return Ok(Some(Incoming::Control(control)));
        }
    }
}

enum ExpectedFrame<'a> {
    Control,
    ControlChunk,
    BlockOrReply(&'a ReplyExpectations),
}

enum FrameReadError {
    Other(WorkerFailure),
    PayloadIo {
        kind: FrameKind,
        error: std::io::Error,
    },
}

impl From<WorkerFailure> for FrameReadError {
    fn from(error: WorkerFailure) -> Self {
        Self::Other(error)
    }
}

impl FrameReadError {
    fn into_failure(self) -> WorkerFailure {
        match self {
            Self::Other(error) => error,
            Self::PayloadIo { error, .. } => WorkerFailure::Io("read worker frame payload", error),
        }
    }
}

async fn read_frame(
    input: &mut (impl AsyncRead + Unpin),
    expected: ExpectedFrame<'_>,
) -> Result<Option<WireFrame>, FrameReadError> {
    let mut reader = FrameReader::new();
    let first = input
        .read(&mut reader.buffer()[..1])
        .await
        .map_err(|error| WorkerFailure::Io("read worker frame", error))?;
    if first == 0 {
        return Ok(None);
    }
    reader.advance(first).map_err(WorkerFailure::Frame)?;
    let rest = reader.buffer();
    let length = rest.len();
    input
        .read_exact(rest)
        .await
        .map_err(|error| WorkerFailure::Io("read worker frame header", error))?;
    let header = match reader.advance(length) {
        Ok(FrameProgress::Header(header)) => header,
        other => return Err(reader_fault(other)),
    };
    match (expected, header.kind()) {
        (ExpectedFrame::Control, FrameKind::BinaryChunk) => {
            return Err(WorkerFailure::Control(ControlError::WrongKind).into());
        }
        (ExpectedFrame::ControlChunk, FrameKind::Control) => {
            return Err(
                WorkerFailure::Transfer(TransferError::Chunk(ChunkError::WrongKind)).into(),
            );
        }
        (ExpectedFrame::BlockOrReply(expected), FrameKind::Control)
            if !expected.any_claimed_opening()? =>
        {
            return Err(WorkerFailure::BlockChunk(ChunkError::WrongKind).into());
        }
        _ => {}
    }
    let payload = reader.buffer();
    let length = payload.len();
    input
        .read_exact(payload)
        .await
        .map_err(|error| FrameReadError::PayloadIo {
            kind: header.kind(),
            error,
        })?;
    match reader.advance(length) {
        Ok(FrameProgress::Frame(frame)) => Ok(Some(frame)),
        other => Err(reader_fault(other)),
    }
}

/// The failure of a reader that did not complete the part of a frame it was given in full.
fn reader_fault(progress: Result<FrameProgress, FrameError>) -> FrameReadError {
    match progress {
        Err(error) => WorkerFailure::Frame(error).into(),
        Ok(_) => WorkerFailure::Unexpected("a complete frame part").into(),
    }
}

async fn write_frames(
    mut output: impl AsyncWrite + Unpin,
    mut requests: mpsc::Receiver<Write>,
    stop_writes: Arc<AtomicBool>,
) {
    while let Some(request) = requests.recv().await {
        if stop_writes.load(Ordering::Acquire) {
            break;
        }
        let result = write_frame(&mut output, request.outgoing).await;
        let pipe_failed = matches!(&result, Err(Failure::Backend(error)) if
            matches!(error.as_ref(), WorkerFailure::Io(..)));
        let _ = request.completion.send(result);
        if pipe_failed {
            break;
        }
    }
}

async fn write_frame(output: &mut (impl AsyncWrite + Unpin), outgoing: Outgoing) -> WriteOutcome {
    match outgoing {
        Outgoing::Control(control) => {
            let epoch = control.epoch();
            let receipt = match control.body() {
                ControlBody::Hello(_) => WriteReceipt::Hello(epoch),
                ControlBody::Release(_) => WriteReceipt::Release(epoch),
                _ => return Err(WorkerFailure::Unexpected("connection write").into()),
            };
            let stream = StreamId::new(1).ok_or(WorkerFailure::IdentityExhausted)?;
            let packet = ControlPacket::encode(&control, stream).map_err(WorkerFailure::Encode)?;
            write_packet(output, packet).await?;
            Ok(receipt)
        }
        Outgoing::Signal {
            request,
            state,
            signal,
        } => {
            let scope = request.scope();
            let frame = WireControl::new(scope.epoch, Some(scope.id), signal.body())
                .and_then(|control| control.encode())
                .map_err(WorkerFailure::Control)?;
            if let Some(failure) = state.latch_failure() {
                return Err(failure);
            }
            if !state.may_have_written() {
                return Err(WorkerFailure::Unexpected("a written reusable request").into());
            }
            if signal == CallSignal::Stop(StoppableCall::Plan) {
                request.claim_plan_stop()?;
            }
            write_wire_frame(output, &frame).await?;
            Ok(WriteReceipt::Signal(scope, signal))
        }
        Outgoing::DocumentDecision {
            scope,
            continuation,
            state,
            claimed,
        } => {
            let ordinal = continuation.ordinal;
            let stopped = WriteReceipt::DecideStopped(scope, ordinal);
            if document_stopped(&state)? {
                return Ok(stopped);
            }
            let packet = (|| {
                let control = WireControl::new(
                    scope.epoch,
                    Some(scope.id),
                    ControlBody::Decide(*continuation),
                )
                .map_err(WorkerFailure::Control)?;
                let stream = decision_stream(scope.id, ordinal)?;
                ControlPacket::encode_decide(&control, stream, || state.remaining_ms())
                    .map_err(WorkerFailure::Encode)
            })();
            // The last cooperative sample precedes publication on the sole writer.
            if document_stopped(&state)? {
                return Ok(stopped);
            }
            let packet = packet?;
            let stream = packet.stream_id();
            claimed.commit(stream)?;
            write_packet(output, packet).await?;
            Ok(WriteReceipt::Decide(scope, ordinal, stream))
        }
        Outgoing::Operation { request, state } => {
            write_operation(output, &request, &state, None).await
        }
        Outgoing::DocumentChild {
            request,
            state,
            parent_state,
        } => write_operation(output, &request, &state, Some(&parent_state)).await,
    }
}

fn document_stopped(state: &CallState) -> Result<bool, Failure> {
    if let Some(failure) = state.latch_failure() {
        return Err(failure);
    }
    if state.remaining_ms() == 0 {
        return Err(Failure::Deadline);
    }
    Ok(state.stop_requested())
}

fn decision_stream(parent: RequestId, ordinal: u64) -> Result<StreamId, WorkerFailure> {
    // The initial Request reserves the stream whose number is the parent ID.
    ordinal
        .checked_add(1)
        .and_then(|stream| stream.checked_add(u64::from(stream >= parent.get())))
        .and_then(StreamId::new)
        .ok_or(WorkerFailure::IdentityExhausted)
}

async fn write_operation(
    output: &mut (impl AsyncWrite + Unpin),
    request: &PreparedRequest,
    state: &CallState,
    parent_state: Option<&CallState>,
) -> WriteOutcome {
    let scope = request.scope();
    if let Some(failure) = state.failure() {
        return Err(failure);
    }
    if state.stopped_before_write() {
        return Ok(WriteReceipt::Stopped(scope));
    }
    let parent = request.parent();
    let probe_stop = match (parent_state, parent) {
        (Some(parent_state), Some(parent)) => {
            Some((parent_state, WriteReceipt::ChildStopped(scope, parent)))
        }
        (None, None) => request
            .document
            .is_some()
            .then_some((state, WriteReceipt::Stopped(scope))),
        _ => unreachable!("the exact document child owner"),
    };
    if let Some((state, stopped)) = probe_stop
        && document_stopped(state)?
    {
        return Ok(stopped);
    }
    let stream = StreamId::new(scope.id.get()).ok_or(WorkerFailure::IdentityExhausted)?;
    let packet = ControlPacket::encode_request(&request.control, stream, || state.remaining_ms())
        .map_err(WorkerFailure::Encode);
    // Stop can arrive during encoding. A committed child still drains its own reply.
    if let Some((state, stopped)) = probe_stop
        && document_stopped(state)?
    {
        return Ok(stopped);
    }
    let packet = packet?;
    let transfer = packet.stream_id();
    let receipt = match parent {
        Some(parent) => WriteReceipt::OpenChild(scope, parent, transfer),
        None => WriteReceipt::Open(scope),
    };
    if matches!(state.claim(transfer)?, WriteClaim::Stopped) {
        return Ok(WriteReceipt::Stopped(scope));
    }
    write_packet(output, packet).await?;
    Ok(receipt)
}

async fn write_packet(
    output: &mut (impl AsyncWrite + Unpin),
    mut packet: ControlPacket,
) -> Result<(), WorkerFailure> {
    while let Some(frame) = packet.next_frame().map_err(WorkerFailure::Encode)? {
        write_wire_frame(output, &frame).await?;
    }
    Ok(())
}

async fn write_wire_frame(
    output: &mut (impl AsyncWrite + Unpin),
    frame: &WireFrame,
) -> Result<(), WorkerFailure> {
    output
        .write_all(&frame.header().encode())
        .await
        .map_err(|error| WorkerFailure::Io("write worker frame header", error))?;
    output
        .write_all(frame.payload())
        .await
        .map_err(|error| WorkerFailure::Io("write worker frame payload", error))?;
    output
        .flush()
        .await
        .map_err(|error| WorkerFailure::Io("flush worker frame", error))
}

async fn drain_stderr(mut stderr: ChildStderr, tail: Arc<Mutex<VecDeque<u8>>>) {
    let mut buffer = [0_u8; 8 * 1024];
    while let Ok(read) = stderr.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        let Ok(mut tail) = tail.lock() else { break };
        let overflow = (tail.len() + read).saturating_sub(STDERR_CAP);
        tail.drain(..overflow);
        tail.extend(&buffer[..read]);
    }
}

#[cfg(test)]
mod tests;
