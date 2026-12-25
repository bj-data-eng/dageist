//! Ready native results and dispatcher-owned reply publication.

use std::cell::Cell;
use std::time::Duration;

use dageist_engine_contract::limits::Limit;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    ControlError, Epoch, HandleKind, RequestId, TransferError, WireConnectedColumn, WireControl,
    WireDocumentExecution, WireEngineError, WireFrame, WireHandle, WireInputError, WireReply,
    WireResult, WireStepRefusal, WireWorkingRows,
};
use dageist_engine_contract::{Block, DocumentExecution, EngineError, Frame, WorkingRows};

use super::WorkerError;
use super::dispatch::publication::reply;
use super::operations::Outcome;
use super::resources::{PinnedTable, Resource, Resources};
use super::transport::{BlockPacket, FirstWriteClaim, WriteCommand};

pub(super) struct ReadyReply {
    epoch: Epoch,
    id: RequestId,
    body: ReadyBody,
    exceeds_direct_limit: Cell<bool>,
}

enum ReadyBody {
    Control(WireControl),
    Grant(Grant),
    DocumentReport {
        source: dageist_engine_contract::wire::WireSchema,
        steps: Vec<dageist_engine_contract::wire::WireNativeStep>,
        output: Option<dageist_engine_contract::Frame>,
    },
    Block {
        block: Block,
        build_duration: Duration,
    },
}

enum Grant {
    Operation(Resource),
    /// The frame of an empty table, which its own reply names.
    EmptyFrame(Frame),
    /// The frame of a reader's file, which its own reply names.
    ReadFile(Frame),
    Preview {
        rows: WorkingRows,
        refusal: Option<WireStepRefusal>,
    },
}

impl Grant {
    fn kind(&self) -> HandleKind {
        match self {
            Self::Operation(resource) => resource.kind(),
            Self::EmptyFrame(_) | Self::ReadFile(_) => HandleKind::Frame,
            Self::Preview { .. } => HandleKind::WorkingRows,
        }
    }

    fn into_resource(self) -> Resource {
        match self {
            Self::Operation(resource) => resource,
            Self::EmptyFrame(frame) | Self::ReadFile(frame) => Resource::Frame(frame),
            Self::Preview { rows, .. } => Resource::WorkingRows(rows),
        }
    }

    fn control(
        &self,
        epoch: Epoch,
        id: RequestId,
        handle: WireHandle,
    ) -> Result<WireControl, WorkerError> {
        match self {
            Self::Operation(resource) => grant_control(epoch, id, handle, resource),
            Self::EmptyFrame(_) => {
                reply(epoch, id, WireReply::EmptyFrame(WireResult::Value(handle)))
            }
            Self::ReadFile(_) => reply(epoch, id, WireReply::ReadFile(WireResult::Value(handle))),
            Self::Preview { rows, refusal } => {
                let rows = WireWorkingRows::from_model(handle, rows).map_err(WorkerError::Model)?;
                reply(epoch, id, preview(Some(rows), refusal.clone()))
            }
        }
    }
}

fn preview(rows: Option<WireWorkingRows>, refusal: Option<WireStepRefusal>) -> WireReply {
    WireReply::Document(WireResult::Value(Some(WireDocumentExecution::Preview {
        rows,
        refusal,
    })))
}

pub(super) struct DirectCandidate {
    frame: WireFrame,
    grant: Option<WireHandle>,
}

pub(super) enum DirectChoice {
    Fits(DirectCandidate),
    Deferred,
    Expired,
}

pub(super) fn capped_direct_frame(
    encoded: Result<WireFrame, ControlError>,
) -> Result<Option<WireFrame>, WorkerError> {
    match encoded {
        Ok(frame) => Ok(Some(frame)),
        Err(ControlError::PayloadLimit { .. }) => Ok(None),
        Err(error) => Err(WorkerError::Transfer(TransferError::Control(error))),
    }
}

impl ReadyReply {
    pub(super) fn new(epoch: Epoch, id: RequestId, outcome: Outcome) -> Result<Self, WorkerError> {
        let control = |body| reply(epoch, id, body).map(ReadyBody::Control);
        let body = match outcome {
            Outcome::Reply(body) | Outcome::Panicked(body) => control(body)?,
            Outcome::Document(result) => match result {
                Ok(Some(DocumentExecution::Report {
                    source,
                    steps,
                    output,
                })) => {
                    let source = dageist_engine_contract::wire::WireSchema::from_model(&source)
                        .map_err(WorkerError::Model)?;
                    let steps = steps
                        .iter()
                        .map(dageist_engine_contract::wire::WireNativeStep::from_model)
                        .collect::<Result<_, _>>()
                        .map_err(WorkerError::Model)?;
                    ReadyBody::DocumentReport {
                        source,
                        steps,
                        output,
                    }
                }
                Ok(Some(DocumentExecution::Preview { rows, refusal })) => {
                    let refusal = refusal
                        .as_ref()
                        .map(WireStepRefusal::from_model)
                        .transpose()
                        .map_err(WorkerError::Model)?;
                    match rows.map(within_lease_bytes) {
                        Some(Ok(rows)) => ReadyBody::Grant(Grant::Preview { rows, refusal }),
                        Some(Err(error)) => control(WireReply::Document(WireResult::Rejected(
                            WireEngineError::from_model(&error),
                        )))?,
                        None => control(preview(None, refusal))?,
                    }
                }
                Ok(None) => control(WireReply::Document(WireResult::Value(None)))?,
                Err(QueryError::Rejected(error)) => control(WireReply::Document(
                    WireResult::Rejected(WireEngineError::from_model(&error)),
                ))?,
                Err(QueryError::Engine(error)) => control(WireReply::Document(
                    WireResult::Engine(WireEngineError::from_model(&error)),
                ))?,
            },
            Outcome::Scanned(result) => resource_reply(
                result,
                Resource::Frame,
                |body| control(WireReply::Scan(body)),
                WireEngineError::from_model,
            )?,
            Outcome::EmptyFrame(result) => match result {
                Ok(frame) => ReadyBody::Grant(Grant::EmptyFrame(frame)),
                Err(QueryError::Rejected(error)) => control(WireReply::EmptyFrame(
                    WireResult::Rejected(WireEngineError::from_model(&error)),
                ))?,
                Err(QueryError::Engine(error)) => control(WireReply::EmptyFrame(
                    WireResult::Engine(WireEngineError::from_model(&error)),
                ))?,
            },
            Outcome::Read(result) => match result {
                Ok(frame) => ReadyBody::Grant(Grant::ReadFile(frame)),
                Err(QueryError::Rejected(error)) => control(WireReply::ReadFile(
                    WireResult::Rejected(WireEngineError::from_model(&error)),
                ))?,
                Err(QueryError::Engine(error)) => control(WireReply::ReadFile(
                    WireResult::Engine(WireEngineError::from_model(&error)),
                ))?,
            },
            Outcome::Materialized(result) => match result.transpose() {
                Some(result) => resource_reply(
                    result.and_then(|rows| within_lease_bytes(rows).map_err(QueryError::Rejected)),
                    Resource::WorkingRows,
                    |body| control(WireReply::WorkingRows(body)),
                    WireEngineError::from_model,
                )?,
                None => control(WireReply::WorkingRows(WireResult::Value(None)))?,
            },
            Outcome::Connected(result) => resource_reply(
                result,
                Resource::ConnectedColumn,
                |body| control(WireReply::ReadColumn(body)),
                WireInputError::from_model,
            )?,
            Outcome::LoadedKeys(result) => resource_reply(
                result,
                |table| Resource::Table(PinnedTable::WorkingWindow(table)),
                |body| control(WireReply::LoadKeys(body)),
                WireEngineError::from_model,
            )?,
            Outcome::OpenedParquet(result) => resource_reply(
                result,
                |table| Resource::Table(PinnedTable::Stored(table)),
                |body| control(WireReply::OpenParquet(body)),
                WireEngineError::from_model,
            )?,
            Outcome::Block {
                block,
                build_duration,
            } => match Limit::BlockBytes.check(block.ipc().len() as u64) {
                Ok(()) => ReadyBody::Block {
                    block,
                    build_duration,
                },
                Err(error) => control(WireReply::Block(WireResult::Rejected(
                    WireEngineError::from_model(&error),
                )))?,
            },
        };
        Ok(Self {
            epoch,
            id,
            body,
            exceeds_direct_limit: Cell::new(false),
        })
    }

    fn direct_candidate(
        &self,
        resources: &Resources,
    ) -> Result<Option<DirectCandidate>, WorkerError> {
        if self.exceeds_direct_limit.get() {
            if let ReadyBody::Grant(resource) = &self.body {
                let _ = resources.next_handle(resource.kind())?;
            }
            return Ok(None);
        }
        let (encoded, grant) = match &self.body {
            ReadyBody::Control(control) => (control.encode(), None),
            ReadyBody::Grant(resource) => {
                let handle = resources.next_handle(resource.kind())?;
                (
                    resource.control(self.epoch, self.id, handle)?.encode(),
                    Some(handle),
                )
            }
            ReadyBody::Block { .. } | ReadyBody::DocumentReport { .. } => return Ok(None),
        };
        let frame = capped_direct_frame(encoded)?;
        if frame.is_none() {
            // The reply is immutable, and a later prospective token cannot
            // occupy fewer decimal digits in its encoding.
            self.exceeds_direct_limit.set(true);
        }
        Ok(frame.map(|frame| DirectCandidate { frame, grant }))
    }

    pub(super) fn preview_direct(
        &self,
        resources: &Resources,
        first_write: Option<&FirstWriteClaim>,
    ) -> Result<DirectChoice, WorkerError> {
        let expired = || first_write.is_some_and(FirstWriteClaim::expired);
        if expired() {
            return Ok(DirectChoice::Expired);
        }
        let direct = self.direct_candidate(resources)?;
        if expired() {
            return Ok(DirectChoice::Expired);
        }
        Ok(direct.map_or(DirectChoice::Deferred, DirectChoice::Fits))
    }

    pub(super) fn commit_direct(
        self,
        resources: &mut Resources,
        direct: DirectCandidate,
        first_write: Option<FirstWriteClaim>,
    ) -> Result<WriteCommand, WorkerError> {
        if let ReadyBody::Grant(resource) = self.body {
            let handle = direct
                .grant
                .expect("a direct resource candidate has its token");
            resources.publish(handle, resource.into_resource())?;
        }
        Ok(WriteCommand::Direct {
            id: self.id,
            frame: direct.frame,
            first_write,
        })
    }

    pub(super) fn select(
        self,
        resources: &mut Resources,
        first_write: Option<FirstWriteClaim>,
    ) -> Result<Option<WriteCommand>, WorkerError> {
        let expired = || first_write.as_ref().is_some_and(FirstWriteClaim::expired);
        match self.preview_direct(resources, first_write.as_ref())? {
            DirectChoice::Fits(direct) => {
                return self.commit_direct(resources, direct, first_write).map(Some);
            }
            DirectChoice::Expired => return Ok(None),
            DirectChoice::Deferred => {}
        }
        let command = match self.body {
            ReadyBody::Control(control) => WriteCommand::Control(control, first_write),
            ReadyBody::Grant(resource) => {
                let handle = resources.next_handle(resource.kind())?;
                let control = resource.control(self.epoch, self.id, handle)?;
                if expired() {
                    return Ok(None);
                }
                resources.publish(handle, resource.into_resource())?;
                WriteCommand::Control(control, first_write)
            }
            ReadyBody::DocumentReport {
                source,
                steps,
                output,
            } => {
                let resource = output.map(Resource::Frame);
                let handle = resource
                    .as_ref()
                    .map(|resource| resources.next_handle(resource.kind()))
                    .transpose()?;
                let body = WireDocumentExecution::Report {
                    source,
                    steps,
                    output: handle,
                };
                let control = reply(
                    self.epoch,
                    self.id,
                    WireReply::Document(WireResult::Value(Some(body))),
                )?;
                let stream = dageist_engine_contract::wire::StreamId::new(self.id.get())
                    .expect("a nonzero stream");
                let packet = dageist_engine_contract::wire::ControlPacket::encode(&control, stream)
                    .map_err(WorkerError::Transfer)?;
                if expired() {
                    return Ok(None);
                }
                if let Some(resource) = resource {
                    resources.publish(handle.expect("a document output has a token"), resource)?;
                }
                WriteCommand::Packet {
                    id: self.id,
                    packet,
                    first_write,
                }
            }
            ReadyBody::Block {
                block,
                build_duration,
            } => WriteCommand::Block(
                BlockPacket::new(self.epoch, self.id, block, build_duration)?,
                first_write,
            ),
        };
        Ok(Some(command))
    }
}

/// Refuses working rows that hold more than one set of them may.
fn within_lease_bytes(rows: WorkingRows) -> Result<WorkingRows, EngineError> {
    Limit::WorkingRowsBytes.check(rows.estimated_bytes() as u64)?;
    Ok(rows)
}

fn resource_reply<T, E, W, R>(
    result: Result<T, QueryError<E>>,
    resource: impl FnOnce(T) -> Resource,
    control: impl FnOnce(WireResult<W, R>) -> Result<ReadyBody, WorkerError>,
    rejected: impl FnOnce(&E) -> R,
) -> Result<ReadyBody, WorkerError> {
    match result {
        Ok(value) => Ok(ReadyBody::Grant(Grant::Operation(resource(value)))),
        Err(QueryError::Rejected(error)) => control(WireResult::Rejected(rejected(&error))),
        Err(QueryError::Engine(error)) => {
            control(WireResult::Engine(WireEngineError::from_model(&error)))
        }
    }
}

fn grant_control(
    epoch: Epoch,
    id: RequestId,
    handle: WireHandle,
    resource: &Resource,
) -> Result<WireControl, WorkerError> {
    let body = match resource {
        Resource::Frame(_) => WireReply::Scan(WireResult::Value(handle)),
        Resource::WorkingRows(rows) => {
            let grant = WireWorkingRows::from_model(handle, rows).map_err(WorkerError::Model)?;
            WireReply::WorkingRows(WireResult::Value(Some(grant)))
        }
        Resource::ConnectedColumn(column) => {
            let grant =
                WireConnectedColumn::from_model(handle, column).map_err(WorkerError::Model)?;
            WireReply::ReadColumn(WireResult::Value(grant))
        }
        Resource::Table(PinnedTable::WorkingWindow(_)) => {
            WireReply::LoadKeys(WireResult::Value(handle))
        }
        Resource::Table(PinnedTable::Stored(_)) => {
            WireReply::OpenParquet(WireResult::Value(handle))
        }
    };
    reply(epoch, id, body)
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::wire::{ControlBody, ControlPacket, FrameKind, StreamId};
    use dageist_engine_contract::{ConnectedColumn, Dtype, HandleOwner};

    use super::*;

    fn scan(epoch: Epoch, id: u64, owner: &HandleOwner, value: &'static str) -> ReadyReply {
        ReadyReply::new(
            epoch,
            RequestId::new(id).unwrap(),
            Outcome::Scanned(Ok(Frame::with_payload(owner, value))),
        )
        .unwrap()
    }

    fn selected_frame(command: WriteCommand, id: u64) -> WireHandle {
        let WriteCommand::Direct {
            id: command_id,
            frame,
            first_write: None,
        } = command
        else {
            panic!("a scan grant must fit directly");
        };
        let control = WireControl::decode(&frame).unwrap();
        assert_eq!(Some(command_id), RequestId::new(id));
        assert_eq!(control.request_id(), Some(command_id));
        let ControlBody::Reply(WireReply::Scan(WireResult::Value(handle))) = control.into_body()
        else {
            panic!("expected the selected scan grant");
        };
        handle
    }

    #[test]
    fn ready_and_previewed_handles_follow_publication_order() {
        let epoch = Epoch::new(1).unwrap();
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let first = scan(epoch, 1, &owner, "first");
        let second = scan(epoch, 2, &owner, "second");
        let previewed = first
            .direct_candidate(&resources)
            .unwrap()
            .unwrap()
            .grant
            .unwrap();
        assert_eq!(previewed.token().get(), 1);
        assert!(resources.frame(previewed).unwrap().is_err());
        assert!(resources.release(&[previewed]).is_err());

        let selected_second =
            selected_frame(second.select(&mut resources, None).unwrap().unwrap(), 2);
        assert_eq!(selected_second, previewed);
        assert!(
            resources
                .publish(
                    previewed,
                    Resource::Frame(Frame::with_payload(&owner, "stale"))
                )
                .is_err()
        );
        let selected_first =
            selected_frame(first.select(&mut resources, None).unwrap().unwrap(), 1);
        assert_eq!(selected_first.token().get(), 2);
        let second = resources.frame(selected_second).unwrap().unwrap();
        let first = resources.frame(selected_first).unwrap().unwrap();
        assert_eq!(second.payload::<&str>(&owner).unwrap(), &"second");
        assert_eq!(first.payload::<&str>(&owner).unwrap(), &"first");
    }

    #[test]
    fn an_expired_ready_grant_is_not_selected_or_minted() {
        use std::time::Instant;

        use dageist_engine_contract::wire::HandleKind;

        let epoch = Epoch::new(1).unwrap();
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let prospective = resources.next_handle(HandleKind::Frame).unwrap();
        let claim = FirstWriteClaim::new(Instant::now());
        assert!(
            scan(epoch, 1, &owner, "expired")
                .select(&mut resources, Some(claim))
                .unwrap()
                .is_none()
        );
        assert_eq!(
            resources.next_handle(HandleKind::Frame).unwrap(),
            prospective
        );
        assert!(resources.frame(prospective).unwrap().is_err());
    }

    fn reply_of(command: WriteCommand) -> WireReply {
        let WriteCommand::Direct { frame, .. } = command else {
            panic!("the reply is small enough to be written directly");
        };
        let ControlBody::Reply(reply) = WireControl::decode(&frame).unwrap().into_body() else {
            panic!("the write is a reply");
        };
        reply
    }

    #[test]
    fn working_rows_past_the_lease_byte_limit_are_refused_and_no_lease_is_made() {
        const MOST: usize = 128 * 1024 * 1024;
        let epoch = Epoch::new(1).unwrap();
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let ready = |bytes| {
            ReadyReply::new(
                epoch,
                RequestId::new(1).unwrap(),
                Outcome::Materialized(Ok(Some(WorkingRows::with_payload(&owner, (), bytes)))),
            )
            .unwrap()
        };

        let past = ready(MOST + 1)
            .select(&mut resources, None)
            .unwrap()
            .unwrap();
        let WireReply::WorkingRows(WireResult::Rejected(error)) = reply_of(past) else {
            panic!("working rows past the limit must be refused");
        };
        assert!(error.into_model().to_string().contains("working rows"));
        assert!(
            resources
                .working_rows(WireHandle::new(
                    epoch,
                    std::num::NonZeroU64::new(1).unwrap(),
                    HandleKind::WorkingRows
                ))
                .unwrap()
                .is_err()
        );

        let at = ready(MOST).select(&mut resources, None).unwrap().unwrap();
        assert!(matches!(
            reply_of(at),
            WireReply::WorkingRows(WireResult::Value(Some(_)))
        ));
    }

    #[test]
    fn a_block_past_the_byte_limit_is_refused_instead_of_streamed() {
        const MOST: usize = 256 * 1024 * 1024;
        let epoch = Epoch::new(1).unwrap();
        let mut resources = Resources::new(epoch);
        let ready = |bytes| {
            ReadyReply::new(
                epoch,
                RequestId::new(1).unwrap(),
                Outcome::Block {
                    block: Block::from_ipc(1, 1, vec![0; bytes]),
                    build_duration: Duration::ZERO,
                },
            )
            .unwrap()
        };

        let past = ready(MOST + 1)
            .select(&mut resources, None)
            .unwrap()
            .unwrap();
        let WireReply::Block(WireResult::Rejected(error)) = reply_of(past) else {
            panic!("a block past the limit must be refused");
        };
        assert!(error.into_model().to_string().contains("block"));

        let at = ready(MOST).select(&mut resources, None).unwrap().unwrap();
        assert!(matches!(at, WriteCommand::Block(..)));
    }

    #[test]
    fn direct_eligibility_uses_the_exact_prospective_token_width() {
        let epoch = Epoch::new(1).unwrap();
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        for id in 1..=8 {
            let handle = selected_frame(
                scan(epoch, id, &owner, "existing")
                    .select(&mut resources, None)
                    .unwrap()
                    .unwrap(),
                id,
            );
            resources.release(&[handle]).unwrap();
        }

        let column = |display_len| {
            ReadyReply::new(
                epoch,
                RequestId::new(11).unwrap(),
                Outcome::Connected(Ok(ConnectedColumn::with_payload(
                    &owner,
                    (),
                    Dtype::Unclassified {
                        name: "test".into(),
                        display: "x".repeat(display_len),
                    },
                ))),
            )
            .unwrap()
        };
        let overhead = column(0)
            .direct_candidate(&resources)
            .unwrap()
            .unwrap()
            .frame
            .payload()
            .len();
        let direct_limit = FrameKind::Control.payload_limit();
        let large = column(direct_limit - overhead);
        let boundary = large.direct_candidate(&resources).unwrap().unwrap();
        assert_eq!(boundary.frame.payload().len(), direct_limit);
        assert!(!large.exceeds_direct_limit.get());
        let candidate_nine = boundary.grant.unwrap();
        assert_eq!(candidate_nine.token().get(), 9);
        assert!(resources.release(&[candidate_nine]).is_err());
        drop(boundary);

        let other = scan(epoch, 12, &owner, "first selected");
        let ninth = selected_frame(other.select(&mut resources, None).unwrap().unwrap(), 12);
        assert_eq!(ninth.token().get(), 9);
        assert!(large.direct_candidate(&resources).unwrap().is_none());
        assert!(large.exceeds_direct_limit.get());
        assert!(large.direct_candidate(&resources).unwrap().is_none());
        let candidate_ten = resources.next_handle(candidate_nine.kind()).unwrap();
        assert_eq!(candidate_ten.token().get(), 10);
        assert!(resources.release(&[candidate_ten]).is_err());

        let WriteCommand::Control(control, None) =
            large.select(&mut resources, None).unwrap().unwrap()
        else {
            panic!("the ten-digit-boundary grant needs the contiguous control route");
        };
        let ControlBody::Reply(WireReply::ReadColumn(WireResult::Value(grant))) = control.body()
        else {
            panic!("expected the selected column grant");
        };
        assert_eq!(grant.handle, candidate_ten);
        assert_eq!(
            control.encode_payload(direct_limit + 1).unwrap().len(),
            direct_limit + 1
        );
        assert!(
            ControlPacket::encode(&control, StreamId::new(11).unwrap())
                .unwrap()
                .stream_id()
                .is_some()
        );
        resources.release(&[candidate_ten]).unwrap();
    }
}
