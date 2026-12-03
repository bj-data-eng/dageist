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
            if error.is_cancelled() || error.is_deadline_exceeded() {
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
mod tests {
    use dageist_engine_contract::TimeZonePolicy;
    use std::future::poll_fn;
    use std::num::NonZeroU64;
    use std::task::Poll;

    use dageist_engine_contract::wire::{
        CompatibilityDigest, HandleKind, Hello, PROTOCOL_VERSION, WireHandle, WireQueryAnswer,
    };

    use super::*;

    fn reply_scope(epoch: u64, id: u64) -> ReplyScope {
        ReplyScope {
            epoch: Epoch::new(epoch).unwrap(),
            id: RequestId::new(id).unwrap(),
        }
    }

    fn reply_state() -> Arc<CallState> {
        Arc::new(CallState::new(
            std::time::Instant::now() + Duration::from_secs(5),
        ))
    }

    fn block_operation(epoch: Epoch) -> WireOperation {
        WireOperation::Block {
            table: WireTableRef::Window(WireHandle::new(
                epoch,
                NonZeroU64::new(1).unwrap(),
                HandleKind::Table,
            )),
            offset: 0,
            length: 1,
            columns: vec!["value".to_owned()],
        }
    }

    async fn read_direct_reply(
        expectations: &ReplyExpectations,
        epoch: Epoch,
        scope: ReplyScope,
    ) -> Result<Option<Incoming>, WorkerFailure> {
        let frame = WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ReadDate(
                WireResult::Value(String::new()),
            ))),
        )
        .unwrap()
        .encode()
        .unwrap();
        let (mut sender, mut reader) = tokio::io::duplex(1024);
        sender.write_all(&frame.header().encode()).await.unwrap();
        sender.write_all(frame.payload()).await.unwrap();
        read_reply(&mut reader, expectations, epoch).await
    }

    async fn write_duplex_frame(sender: &mut tokio::io::DuplexStream, frame: &WireFrame) {
        sender.write_all(&frame.header().encode()).await.unwrap();
        sender.write_all(frame.payload()).await.unwrap();
    }

    #[tokio::test]
    async fn direct_reply_publishes_before_another_blocks_final_chunk() {
        use dageist_engine_contract::wire::{ChunkAddress, WireChunk, WireQuery, WireQueryAnswer};

        let block = reply_scope(7, 2);
        let later = reply_scope(7, 9);
        let arrow = StreamId::new(4).unwrap();
        let expectations = ReplyExpectations::default();
        let block_state = reply_state();
        let later_state = reply_state();
        let reserved_block = expectations
            .reserve(
                block,
                Arc::clone(&block_state),
                &block_operation(block.epoch),
            )
            .unwrap();
        let _reserved_later = expectations
            .reserve(
                later,
                Arc::clone(&later_state),
                &WireOperation::Ask(WireQuery::ReadDate {
                    text: "requested".to_owned(),
                }),
            )
            .unwrap();
        block_state.claim(None).unwrap();
        later_state.claim(None).unwrap();

        let header = WireControl::new(
            block.epoch,
            Some(block.id),
            ControlBody::Reply(WireReply::Block(WireResult::Value(WireBlockStream::new(
                arrow,
                6,
                1,
                1,
                Duration::from_nanos(123),
            )))),
        )
        .unwrap()
        .encode()
        .unwrap();
        let first =
            WireChunk::encode(ChunkAddress::new(block.epoch, block.id, arrow, 0), b"ab").unwrap();
        let direct = WireControl::new(
            later.epoch,
            Some(later.id),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ReadDate(
                WireResult::Value("interleaved date".to_owned()),
            ))),
        )
        .unwrap()
        .encode()
        .unwrap();
        let (mut sender, mut input) = tokio::io::duplex(1024);
        for frame in [&header, &first, &direct] {
            write_duplex_frame(&mut sender, frame).await;
        }

        let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
        let early = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .expect("the direct reply cannot wait for the terminal Arrow chunk")
            .expect("a claimed direct reply can interrupt the Arrow body")
            .expect("the direct reply is present");
        let Incoming::Control(control) = early else {
            panic!("the second request publishes first");
        };
        assert_eq!(control.epoch(), later.epoch);
        assert_eq!(control.request_id(), Some(later.id));
        let ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ReadDate(WireResult::Value(text)))) =
            control.into_body()
        else {
            panic!("the direct reply keeps its operation");
        };
        assert_eq!(text, "interleaved date");
        assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
        assert!(expectations.open(later).is_err());

        // A's final chunk is unavailable until B has actually been published.
        let last =
            WireChunk::encode(ChunkAddress::new(block.epoch, block.id, arrow, 1), b"cdef").unwrap();
        write_duplex_frame(&mut sender, &last).await;
        let finished = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .expect("the first request resumes after the direct reply")
            .expect("the first request still owns its Arrow body")
            .expect("the complete Arrow block is present");
        let Incoming::Block {
            epoch,
            id,
            block: received,
        } = finished
        else {
            panic!("the last chunk completes the original block");
        };
        assert_eq!((epoch, id), (block.epoch, block.id));
        let received = received.into_model();
        assert_eq!(
            (received.rows(), received.columns(), received.ipc()),
            (1, 1, b"abcdef".as_slice())
        );
        assert_eq!(reserved_block.unfinished_block(), None);
    }

    fn promised_date_question() -> WireOperation {
        use dageist_engine_contract::wire::WireQuery;

        WireOperation::Ask(WireQuery::ReadDate {
            text: "requested".to_owned(),
        })
    }

    fn duplex_date_reply(scope: ReplyScope) -> WireFrame {
        use dageist_engine_contract::wire::WireQueryAnswer;

        WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ReadDate(
                WireResult::Value("interleaved date".to_owned()),
            ))),
        )
        .unwrap()
        .encode()
        .unwrap()
    }

    fn duplex_block_header(scope: ReplyScope, stream: StreamId) -> WireFrame {
        WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Reply(WireReply::Block(WireResult::Value(WireBlockStream::new(
                stream,
                6,
                1,
                1,
                Duration::from_nanos(123),
            )))),
        )
        .unwrap()
        .encode()
        .unwrap()
    }

    async fn start_duplex_block(
        sender: &mut tokio::io::DuplexStream,
        scope: ReplyScope,
        stream: StreamId,
    ) {
        use dageist_engine_contract::wire::{ChunkAddress, WireChunk};

        write_duplex_frame(sender, &duplex_block_header(scope, stream)).await;
        let first =
            WireChunk::encode(ChunkAddress::new(scope.epoch, scope.id, stream, 0), b"ab").unwrap();
        write_duplex_frame(sender, &first).await;
    }

    fn reserve_duplex_block(
        expectations: &ReplyExpectations,
        block: ReplyScope,
    ) -> ReplyReservation {
        let state = reply_state();
        let reservation = expectations
            .reserve(block, Arc::clone(&state), &block_operation(block.epoch))
            .unwrap();
        state.claim(None).unwrap();
        reservation
    }

    #[tokio::test]
    async fn interleaved_reply_rejects_a_forged_epoch_or_request() {
        for forged in [reply_scope(8, 9), reply_scope(7, 10)] {
            let block = reply_scope(7, 2);
            let later = reply_scope(7, 9);
            let arrow = StreamId::new(4).unwrap();
            let expectations = ReplyExpectations::default();
            let reserved_block = reserve_duplex_block(&expectations, block);
            let later_state = reply_state();
            let _reserved_later = expectations
                .reserve(later, Arc::clone(&later_state), &promised_date_question())
                .unwrap();
            later_state.claim(None).unwrap();

            let (mut sender, mut input) = tokio::io::duplex(1024);
            start_duplex_block(&mut sender, block, arrow).await;
            write_duplex_frame(&mut sender, &duplex_date_reply(forged)).await;
            let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
            let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
                .await
                .unwrap()
            else {
                panic!("an unreserved direct reply must not be published");
            };
            assert!(matches!(
                error.underlying(),
                WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply)
            ));
            assert_eq!(error.correlation(), Some((block.epoch, None)));
            assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
        }
    }

    #[tokio::test]
    async fn truncation_after_a_direct_interruption_keeps_the_block_scope() {
        let block = reply_scope(7, 2);
        let later = reply_scope(7, 9);
        let expectations = ReplyExpectations::default();
        let reserved_block = reserve_duplex_block(&expectations, block);
        let later_state = reply_state();
        let _reserved_later = expectations
            .reserve(later, Arc::clone(&later_state), &promised_date_question())
            .unwrap();
        later_state.claim(None).unwrap();

        let (mut sender, mut input) = tokio::io::duplex(1024);
        start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
        write_duplex_frame(&mut sender, &duplex_date_reply(later)).await;
        let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(3), reader.next_reply()).await.unwrap().unwrap(),
            Some(Incoming::Control(control)) if control.epoch() == later.epoch && control.request_id() == Some(later.id)
        ));
        drop(sender);
        let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
            .await
            .unwrap()
        else {
            panic!("Arrow EOF cannot publish a partial block");
        };
        assert!(matches!(
            error.underlying(),
            WorkerFailure::BlockIncomplete {
                expected: 6,
                received: 2,
                cause: None
            }
        ));
        assert_eq!(error.correlation(), Some((block.epoch, Some(block.id))));
        assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
    }

    #[tokio::test]
    async fn interleaved_invalid_truncation_preserves_frame_attribution() {
        use dageist_engine_contract::wire::{ChunkAddress, WireChunk};

        for tail in ["clean EOF", "partial BinaryChunk", "partial Control"] {
            let block = reply_scope(7, 2);
            let later = reply_scope(7, 9);
            let arrow = StreamId::new(4).unwrap();
            let expectations = ReplyExpectations::default();
            let reserved_block = reserve_duplex_block(&expectations, block);
            let later_state = reply_state();
            let _reserved_later = expectations
                .reserve(later, Arc::clone(&later_state), &promised_date_question())
                .unwrap();
            later_state.claim(None).unwrap();

            let (mut sender, mut input) = tokio::io::duplex(1024);
            start_duplex_block(&mut sender, block, arrow).await;
            let next_frame = match tail {
                "clean EOF" => None,
                "partial BinaryChunk" => Some(
                    WireChunk::encode(ChunkAddress::new(block.epoch, block.id, arrow, 1), b"cdef")
                        .unwrap(),
                ),
                "partial Control" => Some(duplex_date_reply(later)),
                _ => unreachable!(),
            };
            if let Some(frame) = next_frame {
                assert!(frame.payload().len() > 1);
                sender.write_all(&frame.header().encode()).await.unwrap();
                sender.write_all(&frame.payload()[..1]).await.unwrap();
            }
            drop(sender);

            let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
            let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
                .await
                .unwrap()
            else {
                panic!("{tail} cannot publish an incomplete result");
            };
            match tail {
                "clean EOF" => {
                    assert!(matches!(
                        error.underlying(),
                        WorkerFailure::BlockIncomplete {
                            expected: 6,
                            received: 2,
                            cause: None,
                        }
                    ));
                    assert_eq!(error.correlation(), Some((block.epoch, Some(block.id))));
                }
                "partial BinaryChunk" => {
                    assert!(matches!(
                        error.underlying(),
                        WorkerFailure::BlockIncomplete {
                            expected: 6,
                            received: 2,
                            cause: Some(_),
                        }
                    ));
                    assert_eq!(error.correlation(), Some((block.epoch, Some(block.id))));
                }
                "partial Control" => {
                    assert!(
                        matches!(error.underlying(), WorkerFailure::Io("read worker frame payload", cause)
                        if cause.kind() == std::io::ErrorKind::UnexpectedEof),
                        "unexpected Control attribution: {error:?}"
                    );
                    assert_eq!(error.correlation(), Some((block.epoch, None)));
                }
                _ => unreachable!(),
            }
            assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
        }
    }

    #[tokio::test]
    async fn interleaved_invalid_direct_role_is_scoped_to_the_other_claim() {
        use dageist_engine_contract::wire::{ModelError, WireEngineError, WireSchema};
        use dageist_engine_contract::{EngineError, Schema};

        let block = reply_scope(7, 2);
        let later = reply_scope(7, 9);
        let empty_schema = Schema::try_from_fields(vec![]).unwrap();
        for (operation, reply) in [
            (
                promised_date_question(),
                WireReply::Block(WireResult::Rejected(WireEngineError::from_model(
                    &EngineError::request("fixture block", "rejected"),
                ))),
            ),
            (
                block_operation(later.epoch),
                WireReply::Schema(WireResult::Value(
                    WireSchema::from_model(&empty_schema).unwrap(),
                )),
            ),
        ] {
            let expectations = ReplyExpectations::default();
            let reserved_block = reserve_duplex_block(&expectations, block);
            let later_state = reply_state();
            let _reserved_later = expectations
                .reserve(later, Arc::clone(&later_state), &operation)
                .unwrap();
            later_state.claim(None).unwrap();
            let frame = WireControl::new(later.epoch, Some(later.id), ControlBody::Reply(reply))
                .unwrap()
                .encode()
                .unwrap();
            let (mut sender, mut input) = tokio::io::duplex(1024);
            start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
            write_duplex_frame(&mut sender, &frame).await;

            let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
            let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
                .await
                .unwrap()
            else {
                panic!("an interleaved terminal must match the operation of its own claim");
            };
            assert!(matches!(
                error.underlying(),
                WorkerFailure::Model(ModelError::Shape {
                    model: "engine reply",
                    expected: "the requested operation",
                })
            ));
            assert_eq!(error.correlation(), Some((later.epoch, Some(later.id))));
            assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
        }
    }

    #[tokio::test]
    async fn transfer_expiry_during_a_block_requires_its_own_written_stream() {
        let transfer = StreamId::new(5).unwrap();
        let wrong = StreamId::new(6).unwrap();
        for (claim, notice, accepted) in [
            (Some(transfer), transfer, true),
            (Some(transfer), wrong, false),
            (None, transfer, false),
        ] {
            let block = reply_scope(7, 2);
            let later = reply_scope(7, 9);
            let expectations = ReplyExpectations::default();
            let reserved_block = reserve_duplex_block(&expectations, block);
            let later_state = reply_state();
            let _reserved_later = expectations
                .reserve(later, Arc::clone(&later_state), &promised_date_question())
                .unwrap();
            later_state.claim(claim).unwrap();
            let expiry = WireControl::new(
                later.epoch,
                Some(later.id),
                ControlBody::TransferExpired { stream: notice },
            )
            .unwrap()
            .encode()
            .unwrap();

            let (mut sender, mut input) = tokio::io::duplex(1024);
            start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
            write_duplex_frame(&mut sender, &expiry).await;
            let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
            let result = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
                .await
                .unwrap();
            if accepted {
                let Some(Incoming::Control(control)) = result.unwrap() else {
                    panic!("the original transfer expiry is published before Arrow finishes");
                };
                assert_eq!(control.epoch(), later.epoch);
                assert_eq!(control.request_id(), Some(later.id));
                assert!(
                    matches!(control.into_body(), ControlBody::TransferExpired { stream } if stream == transfer)
                );
            } else {
                let Err(error) = result else {
                    panic!("expiry belongs only to the written transfer");
                };
                assert_eq!(error.correlation(), Some((later.epoch, Some(later.id))));
                assert!(matches!(
                    error.underlying(),
                    WorkerFailure::Protocol(ProtocolViolation::ExpiryForUnwrittenStream)
                ));
            }
            assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
        }
    }

    #[tokio::test]
    async fn direct_interruptions_cannot_start_another_stream_or_request() {
        use dageist_engine_contract::wire::{ControlStream, WireRequest};

        let block = reply_scope(7, 2);
        let later = reply_scope(7, 9);
        let second_arrow = StreamId::new(7).unwrap();
        let request = WireControl::new(
            later.epoch,
            Some(later.id),
            ControlBody::Request(WireRequest {
                remaining_ms: 5,
                parent_document: None,
                operation: promised_date_question(),
            }),
        )
        .unwrap()
        .encode()
        .unwrap();
        let transfer = WireControl::new(
            later.epoch,
            Some(later.id),
            ControlBody::Transfer(ControlStream {
                stream: second_arrow,
                length: 8 * 1024 * 1024 + 1,
                remaining_ms: None,
                role: TransferRole::Reply,
            }),
        )
        .unwrap()
        .encode()
        .unwrap();
        let second_block = duplex_block_header(later, second_arrow);
        for (operation, frame, reason) in [
            (
                promised_date_question(),
                request,
                ProtocolViolation::DirectReplyDuringBlock,
            ),
            (
                promised_date_question(),
                transfer,
                ProtocolViolation::DirectReplyDuringBlock,
            ),
            (
                block_operation(later.epoch),
                second_block,
                ProtocolViolation::RepeatedBlockReply,
            ),
        ] {
            let expectations = ReplyExpectations::default();
            let reserved_block = reserve_duplex_block(&expectations, block);
            let later_state = reply_state();
            let _reserved_later = expectations
                .reserve(later, Arc::clone(&later_state), &operation)
                .unwrap();
            later_state.claim(None).unwrap();

            let (mut sender, mut input) = tokio::io::duplex(1024);
            start_duplex_block(&mut sender, block, StreamId::new(4).unwrap()).await;
            write_duplex_frame(&mut sender, &frame).await;
            let mut reader = ReplyReader::new(&mut input, &expectations, block.epoch);
            let Err(error) = tokio::time::timeout(Duration::from_secs(3), reader.next_reply())
                .await
                .unwrap()
            else {
                panic!("the second request cannot open a stream or send a request here");
            };
            assert!(
                matches!(error.underlying(), WorkerFailure::Protocol(violation) if *violation == reason)
            );
            assert_eq!(error.correlation(), Some((later.epoch, Some(later.id))));
            assert_eq!(reserved_block.unfinished_block(), Some((6, 2)));
        }
    }

    #[tokio::test]
    async fn opening_stop_and_settle_receipts_keep_the_exact_wire_scope_and_role() {
        let scope = reply_scope(7, 12);
        let state = reply_state();
        let frame = WireHandle::new(scope.epoch, NonZeroU64::new(4).unwrap(), HandleKind::Frame);
        let request = Arc::new(
            PreparedRequest::new(scope, WireOperation::WorkingRows { frame, rows: 3 }).unwrap(),
        );
        let expectations = ReplyExpectations::default();
        let _reservation = expectations
            .reserve(request.scope(), Arc::clone(&state), request.operation())
            .unwrap();
        let (mut output, mut peer) = tokio::io::duplex(1024);

        let opened = write_frame(
            &mut output,
            Outgoing::Operation {
                request: Arc::clone(&request),
                state: Arc::clone(&state),
            },
        )
        .await
        .unwrap();
        assert_eq!(opened, WriteReceipt::Open(scope));
        assert!(state.may_have_written());
        let sent = read_frame(&mut peer, ExpectedFrame::Control)
            .await
            .map_err(FrameReadError::into_failure)
            .unwrap()
            .unwrap();
        let control = WireControl::decode(&sent).unwrap();
        assert_eq!(
            (control.epoch(), control.request_id()),
            (scope.epoch, Some(scope.id))
        );
        assert!(matches!(
            control.body(),
            ControlBody::Request(WireRequest { operation: WireOperation::WorkingRows { frame: actual, rows: 3 }, .. })
                if *actual == frame
        ));

        let working_rows = StoppableCall::WorkingRows;
        for signal in [
            CallSignal::Stop(working_rows),
            CallSignal::Settle(working_rows),
        ] {
            let receipt = write_frame(
                &mut output,
                Outgoing::Signal {
                    request: Arc::clone(&request),
                    state: Arc::clone(&state),
                    signal,
                },
            )
            .await
            .unwrap();
            assert_eq!(receipt, WriteReceipt::Signal(scope, signal));
            let sent = read_frame(&mut peer, ExpectedFrame::Control)
                .await
                .map_err(FrameReadError::into_failure)
                .unwrap()
                .unwrap();
            let control = WireControl::decode(&sent).unwrap();
            assert_eq!(
                (control.epoch(), control.request_id()),
                (scope.epoch, Some(scope.id))
            );
            assert!(matches!(
                (signal, control.body()),
                (
                    CallSignal::Stop(_),
                    ControlBody::Stop {
                        call: StoppableCall::WorkingRows
                    }
                ) | (
                    CallSignal::Settle(_),
                    ControlBody::Settle {
                        call: StoppableCall::WorkingRows
                    }
                )
            ));
            assert!(receipt.require(opened, "opening receipt").is_err());
        }

        assert!(
            WriteReceipt::Signal(scope, CallSignal::Settle(working_rows))
                .require(
                    WriteReceipt::Signal(reply_scope(7, 13), CallSignal::Settle(working_rows)),
                    "settlement receipt"
                )
                .is_err()
        );
    }

    #[tokio::test]
    async fn writer_waits_for_an_occupied_command_slot() {
        let hello = || {
            Outgoing::Control(
                WireControl::new(
                    Epoch::new(1).unwrap(),
                    None,
                    ControlBody::Hello(Hello {
                        version: PROTOCOL_VERSION,
                        compatibility: CompatibilityDigest::from_bytes([0; 32]),
                        time_zone_policy: TimeZonePolicy::Validate,
                    }),
                )
                .unwrap(),
            )
        };
        let (mailbox, mut commands) = mpsc::channel(1);
        let (completion, abandoned) = oneshot::channel();
        mailbox
            .send(Write {
                outgoing: hello(),
                completion,
            })
            .await
            .ok()
            .unwrap();
        drop(abandoned);

        let next = WorkerWriter(mailbox).send(hello());
        tokio::pin!(next);
        poll_fn(|context| {
            assert!(next.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;

        drop(commands.recv().await.unwrap());
        let release = async {
            let command = commands.recv().await.unwrap();
            assert!(
                command
                    .completion
                    .send(Ok(WriteReceipt::Hello(Epoch::new(1).unwrap())))
                    .is_ok()
            );
        };
        let (written, ()) = tokio::join!(next, release);
        assert_eq!(
            written.unwrap(),
            WriteReceipt::Hello(Epoch::new(1).unwrap())
        );
    }
    #[tokio::test]
    async fn child_transfer_requires_the_claimed_lookup_and_its_exact_live_turn() {
        use dageist_engine_contract::wire::{
            ControlStream, HandleKind, WireDocumentMode, WireDocumentRequest, WireHandle,
            WireInputs, WireSchema,
        };
        use dageist_engine_contract::{RequestContext, Schema, StepId};

        let parent_scope = reply_scope(7, 3);
        let child_scope = reply_scope(7, 4);
        let turn = WireDocumentTurn {
            request: parent_scope.id,
            ordinal: 0,
        };
        let expected = TransferRole::ChildReply { parent: turn };
        let unrelated = WireDocumentTurn {
            request: RequestId::new(6).unwrap(),
            ..turn
        };
        let stale = WireDocumentTurn { ordinal: 1, ..turn };
        for (role, budget, claimed, cancelled, eof) in [
            (TransferRole::Reply, None, true, false, false),
            (
                TransferRole::ChildReply { parent: unrelated },
                None,
                true,
                false,
                false,
            ),
            (
                TransferRole::ChildReply { parent: stale },
                None,
                true,
                false,
                false,
            ),
            (expected, Some(500), true, false, false),
            (expected, None, false, false, false),
            (expected, None, true, true, false),
            (expected, None, true, false, true),
        ] {
            let context = RequestContext::within(std::time::Duration::from_secs(60));
            let parent_state = Arc::new(CallState::document(
                std::time::Instant::now() + Duration::from_secs(10),
                context.cancellation_observer(),
            ));
            let frame = WireHandle::new(
                parent_scope.epoch,
                std::num::NonZeroU64::MIN,
                HandleKind::Frame,
            );
            let id = WireStepId::from_model(&StepId::new("lookup").unwrap());
            let parent = Arc::new(
                PreparedRequest::new(
                    parent_scope,
                    WireOperation::Document(WireDocumentRequest {
                        mode: WireDocumentMode::Plan { source: frame },
                        steps: vec![id.clone()],
                        inputs: WireInputs(vec![]),
                    }),
                )
                .unwrap(),
            );
            let expectations = ReplyExpectations::default();
            let _parent = expectations
                .reserve_with_document(
                    parent_scope,
                    Arc::clone(&parent_state),
                    parent.operation(),
                    Some(Arc::clone(&parent)),
                    None,
                )
                .unwrap();
            parent_state.claim(None).unwrap();
            parent
                .observe_walk(&WireWalkTurn {
                    index: 0,
                    ordinal: 0,
                    id,
                    schema: WireSchema::from_model(&Schema::try_from_fields(vec![]).unwrap())
                        .unwrap(),
                })
                .unwrap();

            let child_state = Arc::new(parent_state.document_child());
            let _child = expectations
                .reserve_with_document(
                    child_scope,
                    Arc::clone(&child_state),
                    &WireOperation::Schema { frame },
                    None,
                    Some(turn),
                )
                .unwrap();
            if claimed {
                child_state.claim(None).unwrap();
            }
            if cancelled {
                context.cancel();
            }
            let header = WireControl::new(
                child_scope.epoch,
                Some(child_scope.id),
                ControlBody::Transfer(ControlStream {
                    stream: StreamId::new(1).unwrap(),
                    length: 128,
                    remaining_ms: budget,
                    role,
                }),
            )
            .unwrap()
            .encode()
            .unwrap();
            let (mut writer, mut input) = tokio::io::duplex(1024);
            write_duplex_frame(&mut writer, &header).await;
            let writer = (!eof).then_some(writer);
            let Err(failure) = tokio::time::timeout(
                Duration::from_secs(1),
                read_reply(&mut input, &expectations, child_scope.epoch),
            )
            .await
            .expect("an invalid header cannot wait for child bytes") else {
                panic!("no child body was delivered");
            };
            drop(writer);
            assert_eq!(
                failure.correlation(),
                Some((child_scope.epoch, claimed.then_some(child_scope.id)))
            );
            match failure.underlying() {
                WorkerFailure::Transfer(TransferError::DeclarationRole {
                    expected: found,
                    actual,
                }) => {
                    assert_ne!(role, expected);
                    assert_eq!((*found, *actual), (expected, role));
                }
                WorkerFailure::Transfer(TransferError::BudgetRole(found)) => {
                    assert_eq!(role, expected);
                    assert!(budget.is_some());
                    assert_eq!(*found, expected);
                }
                WorkerFailure::Protocol(ProtocolViolation::ChildReplyForSettledParent) => {
                    assert!(cancelled)
                }
                WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply) => {
                    assert!(!claimed)
                }
                WorkerFailure::Transfer(TransferError::Incomplete {
                    expected: 128,
                    received: 0,
                }) => assert!(eof),
                error => panic!("unexpected child transfer failure: {error}"),
            }
            assert!(
                expectations.0.lock().unwrap()[&parent_scope]
                    .opening
                    .is_some()
            );
        }
    }

    #[test]
    fn successive_decision_streams_skip_the_reserved_parent_opening() {
        let parent = RequestId::new(2).unwrap();
        assert_eq!(decision_stream(parent, 0).unwrap().get(), 1);
        assert_eq!(decision_stream(parent, 1).unwrap().get(), 3);
        assert_eq!(decision_stream(parent, 2).unwrap().get(), 4);
        assert!(matches!(
            decision_stream(parent, u64::MAX),
            Err(WorkerFailure::IdentityExhausted)
        ));
    }

    #[tokio::test]
    async fn document_terminal_transfer_uses_claimed_phase_and_distinct_inbound_stream() {
        use dageist_engine_contract::wire::{
            ChunkAddress, ControlStream, HandleKind, WireChunk, WireDocumentMode,
            WireDocumentRequest, WireHandle, WireInputs, WireSchema,
        };
        use dageist_engine_contract::{Schema, StepId};

        let scope = reply_scope(7, 2);
        let source = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
        let id = WireStepId::from_model(&StepId::new("step").unwrap());
        let schema = WireSchema::from_model(&Schema::try_from_fields(vec![]).unwrap()).unwrap();
        let parent = Arc::new(
            PreparedRequest::new(
                scope,
                WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::Plan { source },
                    steps: vec![id.clone()],
                    inputs: WireInputs(vec![]),
                }),
            )
            .unwrap(),
        );
        let walk_stream = StreamId::new(7).unwrap();
        let fresh_stream = StreamId::new(2).unwrap();
        parent.admit_walk_stream(0, walk_stream).unwrap();
        parent
            .observe_walk(&WireWalkTurn {
                id,
                index: 0,
                ordinal: 0,
                schema: schema.clone(),
            })
            .unwrap();
        let decision = parent
            .prepare_decision(&WireContinuation {
                remaining_ms: 0,
                ordinal: 0,
                decision: WireDecision::Stop {},
            })
            .unwrap();

        for (claimed, stream, fault) in [
            (
                false,
                fresh_stream,
                ProtocolViolation::TerminalAfterDecisionClaim,
            ),
            (true, walk_stream, ProtocolViolation::RepeatedTerminalStream),
        ] {
            if claimed {
                decision.commit(None).unwrap();
            }
            let expectations = ReplyExpectations::default();
            let state = reply_state();
            state.claim(None).unwrap();
            let _reservation = expectations
                .reserve_with_document(
                    scope,
                    state,
                    parent.operation(),
                    Some(Arc::clone(&parent)),
                    None,
                )
                .unwrap();
            let frame = WireControl::new(
                scope.epoch,
                Some(scope.id),
                ControlBody::Transfer(ControlStream {
                    stream,
                    length: 128,
                    remaining_ms: None,
                    role: TransferRole::Reply,
                }),
            )
            .unwrap()
            .encode()
            .unwrap();
            let (mut writer, mut input) = tokio::io::duplex(1024);
            write_duplex_frame(&mut writer, &frame).await;
            let Err(error) = tokio::time::timeout(
                Duration::from_secs(1),
                read_reply(&mut input, &expectations, scope.epoch),
            )
            .await
            .expect("faulty terminal header cannot consume bytes") else {
                panic!("expected rejection of the terminal declaration");
            };
            assert_eq!(error.correlation(), Some((scope.epoch, Some(scope.id))));
            assert!(
                matches!(error.underlying(), WorkerFailure::Protocol(actual) if *actual == fault)
            );
        }

        // This declaration is authorized, but the completed Report tries to
        // publish a Frame after Stop. The ordinary causal validator must run
        // before handing any reassembled result to the supervisor.
        let expectations = ReplyExpectations::default();
        let state = reply_state();
        state.claim(None).unwrap();
        let _reservation = expectations
            .reserve_with_document(
                scope,
                state,
                parent.operation(),
                Some(Arc::clone(&parent)),
                None,
            )
            .unwrap();
        let forged_output = WireHandle::new(
            scope.epoch,
            std::num::NonZeroU64::new(2).unwrap(),
            HandleKind::Frame,
        );
        let result = WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
                WireDocumentExecution::Report {
                    source: schema,
                    steps: vec![],
                    output: Some(forged_output),
                },
            )))),
        )
        .unwrap()
        .encode()
        .unwrap();
        let frame = WireControl::new(
            scope.epoch,
            Some(scope.id),
            ControlBody::Transfer(ControlStream {
                stream: fresh_stream,
                length: u64::try_from(result.payload().len()).unwrap(),
                remaining_ms: None,
                role: TransferRole::Reply,
            }),
        )
        .unwrap()
        .encode()
        .unwrap();
        let chunk = WireChunk::encode(
            ChunkAddress::new(scope.epoch, scope.id, fresh_stream, 0),
            result.payload(),
        )
        .unwrap();
        let (mut writer, mut input) = tokio::io::duplex(1024);
        write_duplex_frame(&mut writer, &frame).await;
        write_duplex_frame(&mut writer, &chunk).await;
        let Err(error) = read_reply(&mut input, &expectations, scope.epoch).await else {
            panic!("Stop cannot authorize a transferred Frame grant");
        };
        assert_eq!(error.correlation(), Some((scope.epoch, Some(scope.id))));
        assert!(matches!(
            error.underlying(),
            WorkerFailure::Model(ModelError::Shape {
                model: "document report",
                ..
            })
        ));
    }

    #[tokio::test]
    async fn walk_transfer_rejects_before_reading_chunks_without_a_live_exact_parent() {
        use dageist_engine_contract::wire::{
            ControlStream, HandleKind, WireDocumentMode, WireDocumentRequest, WireHandle,
            WireInputs,
        };
        use dageist_engine_contract::{RequestContext, StepId};

        let scope = reply_scope(7, 2);
        let original = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
        let prepared = Arc::new(
            PreparedRequest::new(
                scope,
                WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::Plan { source: original },
                    steps: vec![WireStepId::from_model(&StepId::new("step").unwrap())],
                    inputs: WireInputs(vec![]),
                }),
            )
            .unwrap(),
        );
        for (called, claimed, cancelled, ordinal, attributed) in [
            (scope, false, false, 0, None),
            (reply_scope(8, 2), true, false, 0, None),
            (reply_scope(7, 3), true, false, 0, None),
            (scope, true, false, 1, Some(scope.id)),
            (scope, true, true, 0, Some(scope.id)),
        ] {
            let context = RequestContext::within(std::time::Duration::from_secs(60));
            let state = Arc::new(CallState::document(
                std::time::Instant::now() + Duration::from_secs(10),
                context.cancellation_observer(),
            ));
            let expectations = ReplyExpectations::default();
            let _reservation = expectations
                .reserve_with_document(
                    scope,
                    Arc::clone(&state),
                    prepared.operation(),
                    Some(Arc::clone(&prepared)),
                    None,
                )
                .unwrap();
            if claimed {
                assert!(matches!(state.claim(None), Ok(WriteClaim::Started)));
            }
            if cancelled {
                context.cancel();
            }
            let frame = WireControl::new(
                called.epoch,
                Some(called.id),
                ControlBody::Transfer(ControlStream {
                    stream: StreamId::new(42).unwrap(),
                    length: 128,
                    remaining_ms: None,
                    role: TransferRole::Walk { ordinal },
                }),
            )
            .unwrap()
            .encode()
            .unwrap();
            let (mut writer, mut input) = tokio::io::duplex(1024);
            write_duplex_frame(&mut writer, &frame).await;
            let result = tokio::time::timeout(
                Duration::from_secs(1),
                read_reply(&mut input, &expectations, scope.epoch),
            )
            .await
            .expect("a rejected declaration cannot wait for its first chunk");
            let Err(fault) = result else {
                panic!("an inadmissible Walk must not publish");
            };
            assert_eq!(fault.correlation(), Some((scope.epoch, attributed)));
            assert!(matches!(fault.underlying(), WorkerFailure::Protocol(_)));
            assert!(expectations.0.lock().unwrap()[&scope].opening.is_some());
        }
    }

    #[test]
    fn document_advance_requires_the_current_decide_first_claim() {
        use dageist_engine_contract::wire::{
            HandleKind, WireCall, WireDocumentMode, WireDocumentRequest, WireEngineError,
            WireHandle, WireInputs, WireSchema, WireStepId,
        };
        use dageist_engine_contract::{Call, EngineError, Schema, StepId};

        let scope = reply_scope(7, 1);
        let source = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
        let id = ["first", "next"].map(|id| WireStepId::from_model(&StepId::new(id).unwrap()));
        let request = PreparedRequest::new(
            scope,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::Plan { source },
                steps: id.to_vec(),
                inputs: WireInputs(vec![]),
            }),
        )
        .unwrap();
        let walk = |index: u64, id: WireStepId| WireWalkTurn {
            index,
            ordinal: index,
            id,
            schema: WireSchema::from_model(&Schema::try_from_fields(vec![]).unwrap()).unwrap(),
        };
        let first = walk(0, id[0].clone());
        let next = walk(1, id[1].clone());
        let terminal = ControlBody::Reply(WireReply::Document(WireResult::Rejected(
            WireEngineError::from_model(&EngineError::request("document fixture", "refused")),
        )));
        let initial = StreamId::new(scope.id.get());
        assert_eq!(request.active_outgoing_stream(initial).unwrap(), initial);
        let first_stream = StreamId::new(10).unwrap();
        request.admit_walk_stream(0, first_stream).unwrap();
        request.observe_walk(&first).unwrap();
        assert_eq!(request.active_outgoing_stream(initial).unwrap(), None);
        assert!(request.expect_document_terminal(&terminal).is_err());
        assert!(request.observe_walk(&next).is_err());
        let claimed = request
            .prepare_decision(&WireContinuation {
                remaining_ms: 0,
                ordinal: 0,
                decision: WireDecision::Allow {
                    index: 0,
                    id: id[0].clone(),
                    ordinal: 0,
                    call: WireCall::from_model(&Call::from_parts("LazyFrame.reverse", Vec::new()))
                        .unwrap(),
                    links: vec![],
                    unjudged: false,
                },
            })
            .unwrap();
        assert!(request.observe_walk(&next).is_err());
        assert!(
            request
                .admit_walk_stream(1, StreamId::new(1).unwrap())
                .is_err()
        );
        assert!(request.expect_document_terminal(&terminal).is_err());
        assert_eq!(request.active_outgoing_stream(initial).unwrap(), None);
        let outbound = decision_stream(scope.id, 0).unwrap();
        claimed.commit(Some(outbound)).unwrap();
        assert_eq!(
            request
                .active_outgoing_stream(StreamId::new(scope.id.get()))
                .unwrap(),
            Some(outbound)
        );
        assert!(request.expect_document_terminal(&terminal).is_ok());
        assert!(request.admit_walk_stream(1, first_stream).is_err());
        // A distinct lower ID is still admissible under the wire grammar.
        request
            .admit_walk_stream(1, StreamId::new(1).unwrap())
            .unwrap();
        request.observe_walk(&next).unwrap();
        assert_eq!(
            request
                .active_outgoing_stream(StreamId::new(scope.id.get()))
                .unwrap(),
            None
        );
        assert!(request.observe_walk(&next).is_err());
    }

    #[test]
    fn counted_report_keeps_zero_counts_and_the_original_row_failure() {
        use dageist_engine_contract::wire::{WireEngineError, WireSchema};
        use dageist_engine_contract::{EngineError, Schema, StepId};

        let planned = ["first", "second", "third"]
            .map(|id| WireStepId::from_model(&StepId::new(id).unwrap()));
        let schema = WireSchema::from_model(&Schema::try_from_fields(vec![]).unwrap()).unwrap();
        let mut observed = planned
            .each_ref()
            .into_iter()
            .enumerate()
            .map(|(index, id)| WireNativeStep {
                index: u64::try_from(index).unwrap(),
                id: id.clone(),
                expressions: vec![],
                outcome: WireNativeOutcome::Valid {
                    schema: schema.clone(),
                    changes: vec![],
                },
                rows: WireStepRows::Counted {
                    received: 0,
                    kept: 0,
                    first: vec![],
                },
            })
            .collect::<Vec<_>>();
        let validates = |steps: &[WireNativeStep], counted| {
            validate_document_report(
                &planned,
                steps,
                true,
                Some((2, DocumentDecisionKind::Allow)),
                counted,
            )
            .is_ok()
        };
        assert!(validates(&observed, true));
        assert!(!validates(&observed, false));

        observed[0].rows = WireStepRows::Failed {
            error: WireEngineError::from_model(&EngineError::request("count", "bad row")),
        };
        observed[1].rows = WireStepRows::NotReached {
            failed: planned[0].clone(),
        };
        observed[2].rows = WireStepRows::NotReached {
            failed: planned[0].clone(),
        };
        assert!(validates(&observed, true));
        observed[2].rows = WireStepRows::NotReached {
            failed: planned[1].clone(),
        };
        assert!(!validates(&observed, true));

        for step in &mut observed {
            step.rows = WireStepRows::NotCounted {};
        }
        assert!(validates(&observed, true));
        observed[2].rows = WireStepRows::Counted {
            received: 0,
            kept: 0,
            first: vec![],
        };
        assert!(!validates(&observed, true));
    }

    fn report_refusal_with_place(
        place: dageist_engine_contract::Place,
        counted: bool,
    ) -> Result<dageist_engine_contract::Place, WorkerFailure> {
        use dageist_engine_contract::wire::WireSchema;
        use dageist_engine_contract::{NativeOutcome, RunCause, Schema, StepId, StepRefusal};

        let planned =
            ["first", "second"].map(|name| WireStepId::from_model(&StepId::new(name).unwrap()));
        let schema = WireSchema::from_model(&Schema::try_from_fields(vec![]).unwrap()).unwrap();
        let refusal = WireStepRefusal::from_model(&StepRefusal::new(
            place,
            RunCause::UnknownTable("absent".to_owned()),
        ))
        .unwrap();
        let observed = [
            WireNativeStep {
                index: 0,
                id: planned[0].clone(),
                expressions: vec![],
                outcome: WireNativeOutcome::Valid {
                    schema,
                    changes: vec![],
                },
                rows: if counted {
                    WireStepRows::Counted {
                        received: 0,
                        kept: 0,
                        first: vec![],
                    }
                } else {
                    WireStepRows::NotCounted {}
                },
            },
            WireNativeStep {
                index: 1,
                id: planned[1].clone(),
                expressions: vec![],
                outcome: WireNativeOutcome::Refused { refusal },
                rows: WireStepRows::NotCounted {},
            },
        ];
        validate_document_report(
            &planned,
            &observed,
            false,
            Some((1, DocumentDecisionKind::Allow)),
            counted,
        )?;
        let [_, refused] = observed;
        let NativeOutcome::Refused(refusal) =
            refused.into_model().map_err(WorkerFailure::Model)?.outcome
        else {
            panic!("the decoded report retains its refusal");
        };
        Ok(refusal.place().clone())
    }

    fn report_refusal_place(index: usize, id: &str) -> dageist_engine_contract::Place {
        use dageist_engine_contract::{Place, Segment, StepId};
        Place::of_step(index, Some(StepId::new(id).unwrap()))
            .then(Segment::Parameter("exprs".to_owned()))
            .then(Segment::Start)
    }

    #[test]
    fn counted_refusal_cannot_name_the_wrong_step_index() {
        assert!(report_refusal_with_place(report_refusal_place(1, "second"), true).is_ok());
        assert!(matches!(
            report_refusal_with_place(report_refusal_place(0, "second"), true),
            Err(WorkerFailure::Model(ModelError::Shape {
                model: "document report",
                ..
            }))
        ));
    }

    #[test]
    fn counted_refusal_cannot_name_the_wrong_stable_step_id() {
        assert!(report_refusal_with_place(report_refusal_place(1, "second"), true).is_ok());
        assert!(matches!(
            report_refusal_with_place(report_refusal_place(1, "first"), true),
            Err(WorkerFailure::Model(ModelError::Shape {
                model: "document report",
                ..
            }))
        ));
    }

    #[test]
    fn plan_refusal_cannot_name_the_wrong_step_index() {
        assert!(matches!(
            report_refusal_with_place(report_refusal_place(0, "second"), false),
            Err(WorkerFailure::Model(ModelError::Shape {
                model: "document report",
                ..
            }))
        ));
    }

    #[test]
    fn plan_refusal_cannot_name_the_wrong_stable_step_id() {
        assert!(matches!(
            report_refusal_with_place(report_refusal_place(1, "first"), false),
            Err(WorkerFailure::Model(ModelError::Shape {
                model: "document report",
                ..
            }))
        ));
    }

    #[test]
    fn plan_refusal_preserves_a_valid_nested_path() {
        let expected = report_refusal_place(1, "second");
        assert_eq!(
            report_refusal_with_place(expected.clone(), false).unwrap(),
            expected
        );
    }

    #[test]
    fn preview_terminal_is_authorized_only_by_its_selected_prefix() {
        use dageist_engine_contract::wire::{WireDocumentRequest, WireInputs, WireSchema};
        use dageist_engine_contract::{Place, RunCause, Schema, StepId, StepRefusal};

        let steps = ["first", "second"].map(|id| StepId::new(id).unwrap());
        let planned = steps.each_ref().map(WireStepId::from_model);
        let refusal = |index: usize, step: &StepId| {
            WireStepRefusal::from_model(&StepRefusal::new(
                Place::of_step(index, Some(step.clone())),
                RunCause::UnknownTable("absent".to_owned()),
            ))
            .unwrap()
        };
        let first = refusal(0, &steps[0]);
        let first_with_wrong_id = refusal(0, &steps[1]);
        let first_with_wrong_index = refusal(1, &steps[0]);
        let early_allow = Some((0, DocumentDecisionKind::Allow));
        let last_allow = Some((1, DocumentDecisionKind::Allow));
        assert!(validate_document_preview(&[], true, None, None).is_ok());
        assert!(validate_document_preview(&planned, true, None, None).is_err());
        assert!(validate_document_preview(&planned, true, None, early_allow).is_err());
        assert!(validate_document_preview(&planned, true, None, last_allow).is_ok());
        assert!(validate_document_preview(&planned, false, None, last_allow).is_err());
        assert!(validate_document_preview(&planned, false, Some(&first), early_allow).is_ok());
        assert!(validate_document_preview(&planned, true, Some(&first), early_allow).is_err());
        for refusal in [&first_with_wrong_id, &first_with_wrong_index] {
            assert!(
                validate_document_preview(&planned, false, Some(refusal), early_allow).is_err()
            );
        }
        let editor_stop = Some((0, DocumentDecisionKind::Stop));
        assert!(validate_document_preview(&planned, false, None, editor_stop).is_ok());
        assert!(validate_document_preview(&planned, true, None, editor_stop).is_err());

        let scope = reply_scope(7, 3);
        let source = WireHandle::new(scope.epoch, NonZeroU64::MIN, HandleKind::WorkingRows);
        let output = WireHandle::new(scope.epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
        let request = PreparedRequest::new(
            scope,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::Preview { source, limit: 1 },
                steps: vec![],
                inputs: WireInputs(vec![]),
            }),
        )
        .unwrap();
        let report = WireDocumentExecution::Report {
            source: WireSchema::from_model(&Schema::try_from_fields(vec![]).unwrap()).unwrap(),
            steps: vec![],
            output: Some(output),
        };
        assert!(matches!(
            request.expect_document_terminal(&ControlBody::Reply(WireReply::Document(
                WireResult::Value(Some(report))
            ))),
            Err(WorkerFailure::Model(ModelError::Shape {
                model: "document reply",
                ..
            }))
        ));
    }

    #[tokio::test]
    async fn a_plan_none_requires_its_own_stop_before_reader_publication() {
        use dageist_engine_contract::wire::{WireDocumentRequest, WireInputs};
        use dageist_engine_contract::{RequestContext, StepId};

        let scope = reply_scope(7, 3);
        let other = reply_scope(7, 4);
        let make_request = |scope: ReplyScope| {
            let source = WireHandle::new(scope.epoch, NonZeroU64::MIN, HandleKind::Frame);
            Arc::new(
                PreparedRequest::new(
                    scope,
                    WireOperation::Document(WireDocumentRequest {
                        mode: WireDocumentMode::Plan { source },
                        steps: vec![WireStepId::from_model(&StepId::new("head").unwrap())],
                        inputs: WireInputs(vec![]),
                    }),
                )
                .unwrap(),
            )
        };

        for exact_claim_first in [false, true] {
            let original = RequestContext::within(std::time::Duration::from_secs(60));
            let state = reply_state();
            let request = make_request(scope);
            let other_request = make_request(other);
            other_request.claim_plan_stop().unwrap();
            state.claim(None).unwrap();
            state.observe_caller(&original, Some(&|| true)).unwrap();
            let expectations = ReplyExpectations::default();
            let _reservation = expectations
                .reserve_with_document(
                    scope,
                    Arc::clone(&state),
                    request.operation(),
                    Some(Arc::clone(&request)),
                    None,
                )
                .unwrap();
            let frame = WireControl::new(
                scope.epoch,
                Some(scope.id),
                ControlBody::Reply(WireReply::Document(WireResult::Value(None))),
            )
            .unwrap()
            .encode()
            .unwrap();
            let (mut peer, mut incoming) = tokio::io::duplex(1024);
            write_duplex_frame(&mut peer, &frame).await;

            // Force the real writer to stop after claiming its exact scope but before ACK.
            let (mut outgoing, mut received) = tokio::io::duplex(1);
            let send_stop = write_frame(
                &mut outgoing,
                Outgoing::Signal {
                    request: Arc::clone(&request),
                    state,
                    signal: CallSignal::Stop(StoppableCall::Plan),
                },
            );
            tokio::pin!(send_stop);
            if exact_claim_first {
                poll_fn(|cx| {
                    assert!(send_stop.as_mut().poll(cx).is_pending());
                    Poll::Ready(())
                })
                .await;
            }
            let observed = read_reply(&mut incoming, &expectations, scope.epoch).await;
            if !exact_claim_first {
                poll_fn(|cx| {
                    assert!(send_stop.as_mut().poll(cx).is_pending());
                    Poll::Ready(())
                })
                .await;
            }
            // Consider the result only after the claim in both paths. The reader must
            // retain a actual preclaim rejection despite later client-side scheduling.
            if exact_claim_first {
                assert!(matches!(
                    observed,
                    Ok(Some(Incoming::Control(control)))
                        if matches!(control.body(), ControlBody::Reply(WireReply::Document(WireResult::Value(None))))
                ));
            } else {
                let Err(error) = observed else {
                    panic!("local intent and a different parent's claim cannot authorize None");
                };
                assert_eq!(error.correlation(), Some((scope.epoch, Some(scope.id))));
                assert!(matches!(
                    error.underlying(),
                    WorkerFailure::Model(ModelError::Shape {
                        model: "document reply",
                        expected: "a claimed stop of the active plan",
                    })
                ));
            }
            let read_stop = async {
                let frame = read_frame(&mut received, ExpectedFrame::Control)
                    .await
                    .map_err(FrameReadError::into_failure)
                    .unwrap()
                    .unwrap();
                let control = WireControl::decode(&frame).unwrap();
                assert_eq!(
                    (control.epoch(), control.request_id()),
                    (scope.epoch, Some(scope.id))
                );
                assert!(matches!(
                    control.body(),
                    ControlBody::Stop {
                        call: StoppableCall::Plan
                    }
                ));
            };
            let (receipt, ()) = tokio::time::timeout(Duration::from_secs(3), async {
                tokio::join!(send_stop, read_stop)
            })
            .await
            .unwrap();
            assert_eq!(
                receipt.unwrap(),
                WriteReceipt::Signal(scope, CallSignal::Stop(StoppableCall::Plan))
            );
        }
    }

    #[tokio::test]
    async fn an_unclaimed_oversized_document_action_yields_to_cooperative_stop() {
        use dageist_engine_contract::wire::{WireEngineError, WireQuery};
        use dageist_engine_contract::{EngineError, RequestContext};

        let original = RequestContext::within(std::time::Duration::from_secs(60));
        let parent = reply_scope(7, 3);
        let child = reply_scope(7, 4);
        let state = reply_state();
        state.claim(None).unwrap();
        state.observe_caller(&original, Some(&|| true)).unwrap();
        let turn = WireDocumentTurn {
            request: parent.id,
            ordinal: 0,
        };
        // JSON escapes every NUL as six bytes. The decoded string is much smaller
        // than the 64 MiB wire budget which either control would exceed.
        let text = "\0".repeat(11 * 1024 * 1024);
        let continuation = WireContinuation {
            remaining_ms: 0,
            ordinal: turn.ordinal,
            decision: WireDecision::Engine {
                error: WireEngineError::from_model(&EngineError::request(
                    "oversized decision",
                    &text,
                )),
            },
        };
        let claim = Arc::new(DecisionClaim::default());
        let (mut output, mut peer) = tokio::io::duplex(1);
        let receipt = write_frame(
            &mut output,
            Outgoing::DocumentDecision {
                scope: parent,
                continuation: Box::new(continuation),
                state: Arc::clone(&state),
                claimed: Arc::clone(&claim),
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt, WriteReceipt::DecideStopped(parent, turn.ordinal));
        assert!(claim.publication().is_none());

        let child_state = Arc::new(state.document_child());
        let request = Arc::new(
            PreparedRequest::child(
                child,
                WireOperation::Ask(WireQuery::ReadDate { text }),
                turn,
            )
            .unwrap(),
        );
        let receipt = write_frame(
            &mut output,
            Outgoing::DocumentChild {
                request,
                state: Arc::clone(&child_state),
                parent_state: state,
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt, WriteReceipt::ChildStopped(child, turn));
        assert!(!child_state.may_have_written());
        drop(output);
        assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn cancelled_document_cannot_claim_its_queued_first_write() {
        use dageist_engine_contract::RequestContext;
        use dageist_engine_contract::wire::{
            HandleKind, WireDocumentMode, WireDocumentRequest, WireHandle, WireInputs,
        };

        let scope = reply_scope(7, 1);
        let original = RequestContext::within(std::time::Duration::from_secs(60));
        let state = Arc::new(CallState::document(
            std::time::Instant::now() + Duration::from_secs(10),
            original.cancellation_observer(),
        ));
        let source = WireHandle::new(scope.epoch, std::num::NonZeroU64::MIN, HandleKind::Frame);
        let request = Arc::new(
            PreparedRequest::new(
                scope,
                WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::Plan { source },
                    steps: Vec::new(),
                    inputs: WireInputs(Vec::new()),
                }),
            )
            .unwrap(),
        );
        let (writes, queued) = mpsc::channel(1);
        let (completion, written) = oneshot::channel();
        assert!(
            writes
                .try_send(Write {
                    outgoing: Outgoing::Operation {
                        request,
                        state: Arc::clone(&state)
                    },
                    completion,
                })
                .is_ok()
        );
        drop(writes);

        original.cancel();
        let (output, mut peer) = tokio::io::duplex(1024);
        write_frames(output, queued, Arc::new(AtomicBool::new(false))).await;
        assert!(matches!(written.await.unwrap(), Err(Failure::Cancelled)));
        assert!(!state.may_have_written());
        assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn stdout_eof_latch_prevents_a_queued_opening_from_claiming() {
        let scope = reply_scope(7, 1);
        let state = reply_state();
        let request = Arc::new(PreparedRequest::new(scope, promised_date_question()).unwrap());
        let (writes, queued) = mpsc::channel(1);
        let (completion, written) = oneshot::channel();
        assert!(
            writes
                .try_send(Write {
                    outgoing: Outgoing::Operation {
                        request,
                        state: Arc::clone(&state),
                    },
                    completion,
                })
                .is_ok()
        );

        let stop_writes = Arc::new(AtomicBool::new(false));
        let (output, mut peer) = tokio::io::duplex(1024);
        // The request is in the writer queue when the actor observes stdout EOF.
        stop_writes.store(true, Ordering::Release);
        write_frames(output, queued, stop_writes).await;
        assert!(written.await.is_err());
        assert!(!state.may_have_written());
        assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn block_header_cannot_start_assembly_without_a_claimed_block_request() {
        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let metadata = WireBlockStream::new(StreamId::new(2).unwrap(), 10, 1, 1, Duration::ZERO);
        let header = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Reply(WireReply::Block(WireResult::Value(metadata))),
        )
        .unwrap()
        .encode()
        .unwrap();

        for (claimed, expects_block, message) in [
            (false, true, ProtocolViolation::UnrequestedReply),
            (
                true,
                false,
                ProtocolViolation::BlockReplyWithoutBlockRequest,
            ),
        ] {
            let state = reply_state();
            let operation = if expects_block {
                block_operation(epoch)
            } else {
                crate::questions::any_question()
            };
            let expectations = ReplyExpectations::default();
            let reservation = expectations
                .reserve(ReplyScope { epoch, id }, Arc::clone(&state), &operation)
                .unwrap();
            if claimed {
                state.claim(None).unwrap();
            }
            let (mut sender, mut reader) = tokio::io::duplex(1024);
            sender.write_all(&header.header().encode()).await.unwrap();
            sender.write_all(header.payload()).await.unwrap();
            let result = tokio::time::timeout(
                Duration::from_secs(1),
                read_reply(&mut reader, &expectations, epoch),
            )
            .await
            .expect("the unclaimed header must fail before reading a body");
            let Err(fault) = result else {
                panic!("an ineligible header opened a block");
            };
            assert!(
                matches!(fault.underlying(), WorkerFailure::Protocol(actual) if *actual == message)
            );
            assert_eq!(fault.correlation(), Some((epoch, claimed.then_some(id))));
            assert!(reservation.unfinished_block().is_none());
        }
    }

    fn assert_generation_opening_rejection(
        result: Result<Option<Incoming>, WorkerFailure>,
        epoch: Epoch,
    ) {
        let Err(fault) = result else {
            panic!("an unavailable opening accepted a reply");
        };
        assert_eq!(fault.correlation(), Some((epoch, None)));
        assert!(matches!(
            fault.underlying(),
            WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply)
        ));
    }

    #[tokio::test]
    async fn direct_reply_requires_the_first_write_claim_before_publication() {
        let scope = reply_scope(1, 1);
        for claimed in [false, true] {
            let state = reply_state();
            let expectations = ReplyExpectations::default();
            let _reservation = expectations
                .reserve(scope, Arc::clone(&state), &crate::questions::any_question())
                .unwrap();
            if claimed {
                state.claim(None).unwrap();
            }
            let result = read_direct_reply(&expectations, scope.epoch, scope).await;
            if claimed {
                assert!(
                    matches!(result, Ok(Some(Incoming::Control(control))) if control.request_id() == Some(scope.id))
                );
            } else {
                assert_generation_opening_rejection(result, scope.epoch);
            }
        }
    }

    #[tokio::test]
    async fn independently_reserved_replies_claim_out_of_order_and_open_once() {
        let expectations = ReplyExpectations::default();
        let first = reply_scope(7, 21);
        let second = reply_scope(7, 22);
        let first_state = reply_state();
        let second_state = reply_state();
        let operation = crate::questions::any_question();
        let first_reservation = expectations
            .reserve(first, Arc::clone(&first_state), &operation)
            .unwrap();
        let second_reservation = expectations
            .reserve(second, Arc::clone(&second_state), &operation)
            .unwrap();
        second_state.claim(None).unwrap();

        for unavailable in [first, reply_scope(8, 22), reply_scope(7, 23)] {
            assert_generation_opening_rejection(
                read_direct_reply(&expectations, first.epoch, unavailable).await,
                first.epoch,
            );
        }
        let later = read_direct_reply(&expectations, first.epoch, second)
            .await
            .unwrap();
        assert!(matches!(
            later,
            Some(Incoming::Control(control)) if
                control.epoch() == second.epoch && control.request_id() == Some(second.id)
        ));
        assert_generation_opening_rejection(
            read_direct_reply(&expectations, first.epoch, second).await,
            first.epoch,
        );
        assert!(matches!(
            expectations.reserve(second, reply_state(), &operation),
            Err(WorkerFailure::Unexpected(
                "one reservation for each worker request"
            ))
        ));
        drop(second_reservation);

        first_state.claim(None).unwrap();
        let earlier = read_direct_reply(&expectations, first.epoch, first)
            .await
            .unwrap();
        assert!(matches!(
            earlier,
            Some(Incoming::Control(control)) if
                control.epoch() == first.epoch && control.request_id() == Some(first.id)
        ));
        drop(first_reservation);
    }

    #[test]
    fn an_open_block_uses_capacity_until_its_own_reservation_drops() {
        let expectations = ReplyExpectations::default();
        let block = reply_scope(7, 1);
        let state = reply_state();
        let reservation = expectations
            .reserve(block, Arc::clone(&state), &block_operation(block.epoch))
            .unwrap();
        state.claim(None).unwrap();
        let ReplyOpening::Block(opening) = expectations.open(block).unwrap().opening else {
            panic!("the block request owns its dimension limits");
        };
        assert_eq!(opening.row_limit, 1);
        assert_eq!(opening.projection_width, Some(1));
        assert!(matches!(
            expectations.open(block),
            Err(WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply))
        ));

        let capacity = u64::try_from(CALL_CAPACITY).unwrap();
        let operation = crate::questions::any_question();
        let other_reservations = (2..=capacity)
            .map(|id| {
                expectations
                    .reserve(reply_scope(7, id), reply_state(), &operation)
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let next = reply_scope(7, capacity + 1);
        assert!(matches!(
            expectations.reserve(next, reply_state(), &operation),
            Err(WorkerFailure::Unexpected(
                "bounded worker reply reservations"
            ))
        ));

        drop(reservation);
        let _next = expectations
            .reserve(next, reply_state(), &operation)
            .unwrap();
        assert!(matches!(
            expectations.reserve(reply_scope(7, 2), reply_state(), &operation),
            Err(WorkerFailure::Unexpected(
                "one reservation for each worker request"
            ))
        ));
        assert_eq!(other_reservations.len(), CALL_CAPACITY - 1);
    }

    #[test]
    fn the_question_of_the_workers_memory_has_a_reservation_beside_the_calls() {
        let expectations = ReplyExpectations::default();
        let capacity = u64::try_from(CALL_CAPACITY).unwrap();
        let operation = crate::questions::any_question();
        let calls = (1..=capacity)
            .map(|id| {
                expectations
                    .reserve(reply_scope(7, id), reply_state(), &operation)
                    .unwrap()
            })
            .collect::<Vec<_>>();

        let memory = reply_scope(7, capacity + 1);
        let reservation = expectations
            .reserve(memory, reply_state(), &WireOperation::Memory)
            .unwrap();
        assert!(matches!(
            expectations.reserve(
                reply_scope(7, capacity + 2),
                reply_state(),
                &WireOperation::Memory
            ),
            Err(WorkerFailure::Unexpected(
                "one reservation for the worker's memory"
            ))
        ));
        assert!(matches!(
            expectations.reserve(reply_scope(7, capacity + 2), reply_state(), &operation),
            Err(WorkerFailure::Unexpected(
                "bounded worker reply reservations"
            ))
        ));

        drop(reservation);
        drop(calls);
        expectations
            .reserve(memory, reply_state(), &WireOperation::Memory)
            .unwrap();
    }
}
