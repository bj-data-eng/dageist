//! The replies that are expected of the worker, and the reservations that let one be read.

use super::{
    BlockProgress, DocumentReadPhase, ExpectedBlock, ExpectedReply, OpenedDocument, OpenedReply,
    PreparedRequest, ReplyExpectations, ReplyOpening, ReplyReservation, ReplyScope,
};
use crate::failure::{ProtocolViolation, WorkerFailure};
use crate::request::{CALL_CAPACITY, CallState};
use dageist_engine_contract::wire::{
    Epoch, TransferRole, WireDocumentTurn, WireOperation, WireTableRef,
};
use std::collections::HashMap;
use std::sync::Arc;

impl BlockProgress {
    pub(super) fn record(&self, expected: usize, received: usize) {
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

impl ReplyExpectations {
    #[cfg(test)]
    pub(super) fn reserve(
        &self,
        scope: ReplyScope,
        state: Arc<CallState>,
        operation: &WireOperation,
    ) -> Result<ReplyReservation, WorkerFailure> {
        self.reserve_with_document(scope, state, operation, None, None)
    }

    pub(super) fn reserve_with_document(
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
                    projection_width: (matches!(table, WireTableRef::WorkingWindow(_))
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

    pub(super) fn open(&self, scope: ReplyScope) -> Result<OpenedReply, WorkerFailure> {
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

    pub(super) fn child_reply_role(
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

    pub(super) fn document_for_walk(
        &self,
        scope: ReplyScope,
    ) -> Result<Arc<PreparedRequest>, WorkerFailure> {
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

    pub(super) fn any_claimed_opening(&self) -> Result<bool, WorkerFailure> {
        let expected = self
            .0
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?;
        Ok(expected
            .values()
            .any(|expected| expected.opening.is_some() && expected.state.may_have_written()))
    }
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
