//! Reading the frames of the worker into replies.

use super::{
    ActiveBlock, ExpectedBlock, ExpectedFrame, FrameReadError, Incoming, PreparedRequest,
    ReplyExpectations, ReplyOpening, ReplyReader, ReplyScope,
};
use crate::block_stream::BlockAssembly;
use crate::failure::{ProtocolViolation, WorkerFailure};
use dageist_engine_contract::wire::{
    ChunkError, ControlBody, ControlError, ControlTransfer, Epoch, FrameError, FrameKind,
    FrameProgress, FrameReader, ModelError, TransferError, TransferRole, WireBlockStream,
    WireControl, WireFrame, WireReply, WireResult,
};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::ChildStdout;
use tokio::sync::mpsc;

pub(super) async fn read_replies(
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
pub(super) async fn read_reply(
    input: &mut (impl AsyncRead + Unpin),
    expected_replies: &ReplyExpectations,
    epoch: Epoch,
) -> Result<Option<Incoming>, WorkerFailure> {
    ReplyReader::new(input, expected_replies, epoch)
        .next_reply()
        .await
}

impl<'a, Input: AsyncRead + Unpin> ReplyReader<'a, Input> {
    pub(super) fn new(
        input: &'a mut Input,
        expected_replies: &'a ReplyExpectations,
        epoch: Epoch,
    ) -> Self {
        Self {
            input,
            expected_replies,
            epoch,
            block: None,
        }
    }

    pub(super) async fn next_reply(&mut self) -> Result<Option<Incoming>, WorkerFailure> {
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
    pub(super) fn fault(self, error: WorkerFailure) -> WorkerFailure {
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

impl From<WorkerFailure> for FrameReadError {
    fn from(error: WorkerFailure) -> Self {
        Self::Other(error)
    }
}

impl FrameReadError {
    pub(super) fn into_failure(self) -> WorkerFailure {
        match self {
            Self::Other(error) => error,
            Self::PayloadIo { error, .. } => WorkerFailure::Io("read worker frame payload", error),
        }
    }
}

pub(super) async fn read_frame(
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
