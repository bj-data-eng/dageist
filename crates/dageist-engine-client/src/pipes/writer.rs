//! Writing the frames of the requests and the signals to the worker.

use super::document::{decision_stream, document_stopped};
use super::{
    CallSignal, Outgoing, PreparedRequest, WorkerWriter, Write, WriteOutcome, WriteReceipt,
};
use crate::failure::{Failure, WorkerFailure};
use crate::request::{CallState, WriteClaim};
use dageist_engine_contract::wire::{
    ControlBody, ControlPacket, StoppableCall, StreamId, WireControl, WireFrame,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

impl CallSignal {
    fn body(self) -> ControlBody {
        match self {
            Self::Stop(call) => ControlBody::Stop { call },
            Self::Settle(call) => ControlBody::Settle { call },
        }
    }
}

impl WriteReceipt {
    pub(crate) fn require(self, expected: Self, description: &'static str) -> Result<(), Failure> {
        if self == expected {
            return Ok(());
        }
        Err(WorkerFailure::Unexpected(description).into())
    }
}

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

pub(super) async fn write_frames(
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

pub(super) async fn write_frame(
    output: &mut (impl AsyncWrite + Unpin),
    outgoing: Outgoing,
) -> WriteOutcome {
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
            if signal == CallSignal::Stop(StoppableCall::SchemaResolution) {
                request.claim_schema_resolution_stop()?;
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
