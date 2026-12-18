//! Stopping and settling a request: what its stop, its acknowledgement and its settlement
//! require of the receipts that the writer gives.

use super::super::operations::Operation;
use super::super::transport::{WriteScope, WriteStatus};
use super::super::{ResumeInput, WorkerError};
use super::admission::stop_of;
use super::{Connection, DocumentTransfer, DocumentTransferScope, Pending, Phase, SettlementScope};
use dageist_engine_contract::wire::{
    ControlBody, RequestId, StoppableCall, TransferRole, WireControl,
};
use std::time::Instant;

impl Phase {
    pub(super) fn settlement(&self) -> Option<&SettlementScope> {
        match self {
            Self::Writing {
                settlement: Some(scope),
                ..
            }
            | Self::AwaitingSettlement(scope) => Some(scope),
            _ => None,
        }
    }

    pub(super) fn has_deadline(&self) -> bool {
        match self {
            Self::Writing { deadline: None, .. } => false,
            Self::Writing {
                deadline: Some(deadline),
                settlement: None,
            } => !deadline.claim.flushed_in_time(),
            _ => true,
        }
    }
}

impl DocumentTransferScope {
    pub(super) fn address(&self) -> RequestId {
        self.child.unwrap_or(self.turn.request)
    }

    pub(super) fn role(&self) -> TransferRole {
        match self.child {
            Some(_) => TransferRole::ChildRequest { parent: self.turn },
            None => TransferRole::Decide {
                ordinal: self.turn.ordinal,
            },
        }
    }
}

impl DocumentTransfer {
    pub(super) fn approve(&mut self, receipt: Option<WriteScope>) -> Result<(), WorkerError> {
        if Instant::now() < self.cutoff
            && let Some(approval) = self.approval.take_if(|approval| approval.after == receipt)
        {
            approval
                .send
                .try_send(approval.transfer)
                .map_err(|_| WorkerError::Protocol("transfer receiver closed"))?;
        }
        Ok(())
    }
}

impl Connection {
    pub(super) fn stop_request(
        &mut self,
        control: &WireControl,
        kind: StoppableCall,
    ) -> Result<(), WorkerError> {
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol("stop has the wrong epoch"));
        }
        let id = control
            .request_id()
            .ok_or(WorkerError::Protocol("stop needs a request ID"))?;
        let missing = || {
            WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "stop does not name an admitted working rows request",
                StoppableCall::SchemaResolution => {
                    "stop does not name an admitted schema resolution request"
                }
            })
        };
        let record = self.requests.get_mut(&id).ok_or_else(missing)?;
        let stop = match &record.phase {
            Phase::Queued(operation) => stop_of(kind, operation),
            Phase::Active { stop, .. }
                if record.document.is_some() == (kind == StoppableCall::SchemaResolution) =>
            {
                stop.as_ref()
            }
            Phase::Writing {
                settlement: Some(scope),
                ..
            }
            | Phase::AwaitingSettlement(scope)
                if scope.kind == kind =>
            {
                Some(&scope.stop)
            }
            _ => return Err(missing()),
        };
        let Some(stop) = stop else {
            return Err(WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "only working rows can be stopped",
                StoppableCall::SchemaResolution => "only a schema resolution can be stopped",
            }));
        };
        if !stop.request() {
            return Err(WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "working rows has already received a stop",
                StoppableCall::SchemaResolution => "schema resolution has already received a stop",
            }));
        }
        if let Some(document) = &mut record.document {
            document.stop_schema_resolution();
        }
        Ok(())
    }

    pub(super) fn settle_request(
        &mut self,
        control: &WireControl,
        received: Instant,
        kind: StoppableCall,
    ) -> Result<(), WorkerError> {
        if control.epoch() != self.epoch {
            return Err(WorkerError::Protocol("settlement has the wrong epoch"));
        }
        let missing_scope = || {
            WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => "settlement does not name unsettled working rows",
                StoppableCall::SchemaResolution => {
                    "settlement does not name an unsettled schema resolution"
                }
            })
        };
        let id = control.request_id().ok_or_else(missing_scope)?;
        let record = self.requests.get_mut(&id).ok_or_else(missing_scope)?;
        let scope = record
            .phase
            .settlement()
            .filter(|scope| scope.kind == kind)
            .ok_or_else(missing_scope)?;
        if received >= record.deadline {
            return Err(WorkerError::Protocol(
                "settlement arrived after its request deadline",
            ));
        }
        if !scope
            .first_write
            .first()
            .is_some_and(|claimed| claimed <= received)
        {
            return Err(WorkerError::Protocol(match kind {
                StoppableCall::WorkingRows => {
                    "settlement arrived before the working rows reply write"
                }
                StoppableCall::SchemaResolution => {
                    "settlement arrived before the schema resolution reply write"
                }
            }));
        }
        if let Phase::Writing { settlement, .. } = &mut record.phase {
            *settlement = None;
        } else {
            self.requests.remove(&id);
        }
        Ok(())
    }

    pub(super) fn acknowledge(
        &mut self,
        receipt: WriteScope,
        written: Result<WriteStatus, WorkerError>,
    ) -> Result<bool, WorkerError> {
        let scope = self
            .writer
            .ok_or(WorkerError::Protocol("unexpected stdout acknowledgement"))?;
        check_receipt_scope(scope, receipt)?;
        match written? {
            WriteStatus::Flushed => {}
            WriteStatus::InputClosed | WriteStatus::ExpiredAfterStart => return Ok(false),
            WriteStatus::ExpiredBeforeStart => {
                return Err(WorkerError::Protocol("unexpected skipped stdout reply"));
            }
        }
        if let WriteScope::Walk(turn) = scope {
            let record = self
                .requests
                .get_mut(&turn.request)
                .ok_or(WorkerError::Protocol("no document owns the walk receipt"))?;
            let policy = self
                .document_policy
                .ok_or(WorkerError::Protocol("document requests are unavailable"))?;
            let live = Instant::now() < record.cutoff();
            record
                .document
                .as_mut()
                .ok_or(WorkerError::Protocol("no document owns the walk receipt"))?
                .acknowledged_walk(turn.ordinal, live, policy)?;
        }
        if let WriteScope::Lookup { turn, id } = scope {
            let policy = self
                .document_policy
                .ok_or(WorkerError::Protocol("document requests are unavailable"))?;
            let record = self
                .requests
                .get_mut(&turn.request)
                .ok_or(WorkerError::Protocol("no document owns the lookup receipt"))?;
            let document = record
                .document
                .as_mut()
                .ok_or(WorkerError::Protocol("no document owns the lookup receipt"))?;
            document.acknowledged_lookup(turn, id, policy)?;
        }
        if let WriteScope::Request(id) = scope {
            if let Some(arrow) = self.arrow.as_ref().filter(|arrow| arrow.id == id) {
                if !arrow.next_is_final {
                    return Err(WorkerError::Protocol(
                        "a nonfinal Arrow turn cannot acknowledge the reply",
                    ));
                }
                self.arrow = None;
            }
            let record = self
                .requests
                .get_mut(&id)
                .ok_or(WorkerError::Protocol("no request owns the stdout write"))?;
            let Phase::Writing { settlement, .. } = &mut record.phase else {
                return Err(WorkerError::Protocol("no request owns the stdout write"));
            };
            if let Some(settlement) = settlement.take() {
                record.phase = Phase::AwaitingSettlement(settlement);
            } else {
                self.requests.remove(&id);
            }
        }
        if let Some(transfer) = &mut self.document_transfer {
            transfer.approve(Some(scope))?;
        }
        self.writer = None;
        Ok(true)
    }

    pub(super) fn completed(
        &mut self,
        control: WireControl,
        resume: ResumeInput,
    ) -> Result<(), WorkerError> {
        if let Some(transfer) = self.document_transfer.take() {
            if transfer.approval.is_some() {
                return Err(WorkerError::Protocol(
                    "document transfer body was not approved",
                ));
            }
            if control.epoch() != self.epoch
                || control.request_id() != Some(transfer.scope.address())
            {
                return Err(WorkerError::Protocol(
                    "reassembled document control has the wrong scope",
                ));
            }
            let turn = transfer.scope.turn;
            match (transfer.scope.child, control.body()) {
                (Some(child), ControlBody::Request(request))
                    if request.parent_document == Some(turn) =>
                {
                    let ControlBody::Request(request) = control.into_body() else {
                        unreachable!("checked reassembled lookup");
                    };
                    self.queue_lookup(
                        turn,
                        child,
                        transfer.received,
                        transfer.cutoff,
                        request.operation,
                    )?;
                }
                (None, ControlBody::Decide(decision)) if decision.ordinal == turn.ordinal => {
                    self.decide_document(control, transfer.received)?;
                }
                _ => {
                    return Err(WorkerError::Protocol(
                        "reassembled document control has the wrong scope",
                    ));
                }
            }
            resume.resume();
            return Ok(());
        }
        let Some((id, opening_stream, record)) =
            self.requests
                .iter_mut()
                .find_map(|(&id, record)| match record.phase {
                    Phase::Receiving(stream) => Some((id, stream, record)),
                    _ => None,
                })
        else {
            return Err(WorkerError::Protocol("no transfer is reserved"));
        };
        if control.epoch() != self.epoch || control.request_id() != Some(id) {
            return Err(WorkerError::Protocol(
                "reassembled control has the wrong correlation",
            ));
        }
        let ControlBody::Request(request) = control.into_body() else {
            return Err(WorkerError::Protocol("expected a reassembled request"));
        };
        let mut pending = Pending::from_request(
            id,
            record.deadline,
            request,
            &self.resources,
            self.document_policy.is_some(),
        )?;
        if let Operation::Document(execution) = &mut pending.operation {
            execution.opening_stream = Some(opening_stream);
        }
        record.phase = Phase::Queued(pending.operation);
        resume.resume();
        Ok(())
    }

    pub(super) fn arrow_boundary(
        &mut self,
        id: RequestId,
        next_is_final: bool,
    ) -> Result<(), WorkerError> {
        check_receipt_scope(
            self.writer
                .ok_or(WorkerError::Protocol("unexpected Arrow boundary"))?,
            WriteScope::Request(id),
        )?;
        let Some(arrow) = self
            .arrow
            .as_mut()
            .filter(|arrow| arrow.id == id && !arrow.next_is_final)
        else {
            return Err(WorkerError::Protocol(
                "Arrow boundary has the wrong scope or turn",
            ));
        };
        arrow.next_is_final = next_is_final;
        arrow.offer_direct = true;
        self.writer = None;
        Ok(())
    }
}

pub(super) fn check_receipt_scope(
    expected: WriteScope,
    receipt: WriteScope,
) -> Result<(), WorkerError> {
    if receipt != expected {
        return Err(WorkerError::Protocol(
            "stdout acknowledgement has the wrong scope",
        ));
    }
    Ok(())
}
