//! Publishing the answer to a request, in the order its writer is to write it.

use super::super::operations::StopSignal;
use super::super::output::{DirectCandidate, DirectChoice, ReadyReply};
use super::super::transport::{FirstWriteClaim, WriteCommand, WriteScope};
use super::super::{WorkerError, operations};
use super::{
    ArrowOutput, Connection, DeadlineAction, Pending, Phase, Publication, RequestRecord,
    SettlementScope, WritingDeadline,
};
use dageist_engine_contract::wire::{
    ControlBody, Epoch, ModelError, RequestId, StoppableCall, WireControl, WireDocumentTurn,
    WireReply,
};
use std::sync::mpsc::SyncSender;
use std::time::Instant;

impl Connection {
    pub(super) fn answered_lookup(
        &mut self,
        turn: WireDocumentTurn,
        id: RequestId,
        answer: Result<WireReply, ModelError>,
    ) -> Result<(), WorkerError> {
        let Some(RequestRecord {
            phase: Phase::Active { ready: None, .. },
            document: Some(document),
            ..
        }) = self.requests.get_mut(&turn.request)
        else {
            return Err(WorkerError::Protocol(
                "no active document owns the lookup answer",
            ));
        };
        document.answered_lookup(self.epoch, turn, id, answer.map_err(WorkerError::Model)?)
    }

    pub(super) fn answered(
        &mut self,
        id: RequestId,
        answer: Result<operations::Outcome, ModelError>,
        now: Instant,
    ) -> Result<Option<WireControl>, WorkerError> {
        let cutoff = self.requests.get(&id).map(RequestRecord::cutoff);
        let Some(RequestRecord {
            phase: Phase::Active { ready, stop, .. },
            document,
            ..
        }) = self.requests.get_mut(&id)
        else {
            if self
                .requests
                .values()
                .any(|record| matches!(record.phase, Phase::Active { ready: None, .. }))
            {
                return Err(WorkerError::Protocol(
                    "native answer has the wrong request ID",
                ));
            }
            return Err(WorkerError::Protocol("unexpected native answer"));
        };
        if ready.is_some() {
            return Err(WorkerError::Protocol("unexpected native answer"));
        }
        // A panic of Polars answers its request and ends the worker, whatever the deadline.
        let answer = match answer {
            Ok(operations::Outcome::Panicked(panicked)) => {
                return reply(self.epoch, id, panicked).map(Some);
            }
            other => other,
        };
        if let Ok(outcome) = &answer
            && let Some(retiring) = outcome.working_rows_retirement()
        {
            return reply(self.epoch, id, retiring).map(Some);
        }
        if cutoff.is_some_and(|deadline| now >= deadline) {
            let DeadlineAction::Retire(notice) = self.expired(id)? else {
                unreachable!("a native result has no flushed reply");
            };
            return Ok(notice);
        }
        if let Ok(outcome) = &answer {
            if let Some(retiring) = outcome.document_retirement() {
                return reply(self.epoch, id, retiring).map(Some);
            }
            let stopped = outcome.is_cooperatively_stopped_schema_resolution();
            if stopped && !(document.is_some() && stop.as_ref().is_some_and(StopSignal::requested))
            {
                return Err(WorkerError::Protocol(
                    "schema resolution stopped without a matching request",
                ));
            }
            if document.as_ref().is_some_and(|document| {
                document.has_owned_turn_work() && !(stopped && document.is_stopping())
            }) {
                return Err(WorkerError::Protocol(
                    "document answered with an active walk",
                ));
            }
        }
        *ready = Some(Box::new(ReadyReply::new(
            self.epoch,
            id,
            answer.map_err(WorkerError::Model)?,
        )?));
        Ok(None)
    }

    pub(super) fn publish_ready(
        &mut self,
        writes: &SyncSender<WriteCommand>,
    ) -> Result<Publication, WorkerError> {
        if self.writer.is_some() {
            return Ok(Publication::None);
        }
        if let Some(arrow) = &self.arrow {
            let id = arrow.id;
            if arrow.offer_direct {
                let direct = self.publish_direct(writes)?;
                if !matches!(direct, Publication::None) {
                    self.arrow
                        .as_mut()
                        .expect("the open Arrow reply")
                        .offer_direct = false;
                    return Ok(direct);
                }
            }
            self.writer = Some(send_write(writes, WriteCommand::AdvanceArrow(id))?);
            return Ok(Publication::Started);
        }
        if self.publish_lookup(writes)? {
            return Ok(Publication::Started);
        }
        let id = self
            .requests
            .iter()
            .filter(|(_, record)| {
                record.terminal_ready()
                    || record
                        .document
                        .as_ref()
                        .is_some_and(|document| document.conversation.queued())
            })
            .map(|(&id, _)| id)
            .min_by_key(|id| id.get());
        let Some(id) = id else {
            return Ok(Publication::None);
        };
        let record = self.requests.get_mut(&id).expect("selected live request");
        if let Some(document) = record
            .document
            .as_mut()
            .filter(|document| document.conversation.queued())
        {
            let command = document
                .conversation
                .publish(self.epoch, id, record.deadline)?;
            self.writer = Some(send_write(writes, command)?);
            return Ok(Publication::Started);
        }
        let claim = FirstWriteClaim::new(self.requests[&id].deadline);
        self.publish_reply(id, claim, None, writes)
    }

    fn publish_lookup(&mut self, writes: &SyncSender<WriteCommand>) -> Result<bool, WorkerError> {
        let direct_only = self.arrow.is_some();
        for document in self
            .requests
            .values_mut()
            .filter_map(|record| record.document.as_mut())
        {
            if let Some(command) = document.publish_lookup(direct_only)? {
                self.writer = Some(send_write(writes, command)?);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn publish_direct(
        &mut self,
        writes: &SyncSender<WriteCommand>,
    ) -> Result<Publication, WorkerError> {
        if self.publish_lookup(writes)? {
            return Ok(Publication::Started);
        }
        let mut ready_ids: Vec<_> = self
            .requests
            .iter()
            .filter(|(_, record)| record.terminal_ready())
            .map(|(&id, _)| id)
            .collect();
        ready_ids.sort_unstable_by_key(|id| id.get());
        for id in ready_ids {
            let record = &self.requests[&id];
            let Phase::Active {
                ready: Some(ready), ..
            } = &record.phase
            else {
                unreachable!("selected ready output");
            };
            let claim = FirstWriteClaim::new(record.deadline);
            match ready.preview_direct(&self.resources, Some(&claim))? {
                DirectChoice::Fits(direct) => {
                    return self.publish_reply(id, claim, Some(direct), writes);
                }
                DirectChoice::Deferred => {}
                DirectChoice::Expired => {
                    let DeadlineAction::Retire(Some(notice)) = self.expired(id)? else {
                        unreachable!("an unpublished reply has a typed terminal");
                    };
                    return Ok(Publication::Expired(notice));
                }
            }
        }
        Ok(Publication::None)
    }

    fn publish_reply(
        &mut self,
        id: RequestId,
        claim: FirstWriteClaim,
        direct: Option<DirectCandidate>,
        writes: &SyncSender<WriteCommand>,
    ) -> Result<Publication, WorkerError> {
        let record = self.requests.remove(&id).expect("the selected request");
        let Phase::Active {
            stop,
            ready: Some(ready),
            expired,
        } = record.phase
        else {
            unreachable!("selected native output");
        };
        if claim.expired() {
            return reply(self.epoch, id, expired).map(Publication::Expired);
        }
        let command = match direct {
            Some(direct) => {
                Some((*ready).commit_direct(&mut self.resources, direct, Some(claim.clone()))?)
            }
            None => (*ready).select(&mut self.resources, Some(claim.clone()))?,
        };
        let Some(command) = command else {
            return reply(self.epoch, id, expired).map(Publication::Expired);
        };
        if let WriteCommand::Block(packet, _) = &command {
            self.arrow = Some(ArrowOutput {
                id,
                next_is_final: packet.first_is_final(),
                offer_direct: false,
            });
        }
        let settlement = stop.map(|stop| SettlementScope {
            kind: if record.document.is_some() {
                StoppableCall::SchemaResolution
            } else {
                StoppableCall::WorkingRows
            },
            stop,
            first_write: claim.clone(),
        });
        self.writer = Some(send_write(writes, command)?);
        self.requests.insert(
            id,
            RequestRecord {
                deadline: record.deadline,
                document: None,
                phase: Phase::Writing {
                    deadline: Some(WritingDeadline { claim, expired }),
                    settlement,
                },
            },
        );
        Ok(Publication::Started)
    }

    pub(super) fn ready(&mut self) -> Option<Pending> {
        if self.writer == Some(WriteScope::Connection) {
            return None;
        }
        let id = self
            .requests
            .iter()
            .filter(|(_, record)| matches!(record.phase, Phase::Queued(_)))
            .map(|(&id, _)| id)
            .min_by_key(|id| id.get())?;
        let RequestRecord {
            deadline,
            phase: Phase::Queued(operation),
            ..
        } = self.requests.remove(&id).expect("the queued request")
        else {
            unreachable!("selected queued input");
        };
        Some(Pending {
            id,
            deadline,
            operation,
        })
    }
}

pub(in crate::engine_worker) fn reply(
    epoch: Epoch,
    id: RequestId,
    reply: WireReply,
) -> Result<WireControl, WorkerError> {
    WireControl::new(epoch, Some(id), ControlBody::Reply(reply)).map_err(WorkerError::Control)
}

pub(in crate::engine_worker) fn send_control(
    writes: &SyncSender<WriteCommand>,
    control: WireControl,
) -> Result<WriteScope, WorkerError> {
    send_write(writes, WriteCommand::Control(control, None))
}

pub(super) fn send_write(
    writes: &SyncSender<WriteCommand>,
    command: WriteCommand,
) -> Result<WriteScope, WorkerError> {
    let scope = command.scope();
    writes
        .try_send(command)
        .map_err(|_| WorkerError::Protocol("stdout writer is unavailable"))?;
    Ok(scope)
}
