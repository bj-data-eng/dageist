//! The worker's blocking, bounded frame I/O.

use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::Instant;

use dageist_engine_contract::wire::{
    ChunkError, ControlError, ControlPacket, ControlTransfer, FRAME_HEADER_LEN, FrameHeader,
    FrameKind, RequestId, StreamId, TransferError, WireControl, WireFrame,
};

use super::{Event, Lifecycle, WorkerError, send_event};

fn read_frame(
    reader: &mut impl Read,
    expected: FrameKind,
) -> Result<Option<(WireFrame, Instant)>, WorkerError> {
    let mut bytes = [0; FRAME_HEADER_LEN];
    loop {
        match reader.read(&mut bytes[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(WorkerError::Io("reading stdin", error)),
        }
    }
    reader
        .read_exact(&mut bytes[1..])
        .map_err(|error| WorkerError::Io("reading the control header", error))?;
    let header = FrameHeader::decode(bytes).map_err(WorkerError::Frame)?;
    if header.kind() != expected {
        return Err(match expected {
            FrameKind::Control => WorkerError::Control(ControlError::WrongKind),
            FrameKind::BinaryChunk => {
                WorkerError::Transfer(TransferError::Chunk(ChunkError::WrongKind))
            }
        });
    }
    let mut payload = vec![0; header.payload_len()];
    reader
        .read_exact(&mut payload)
        .map_err(|error| WorkerError::Io("reading the control payload", error))?;
    let received = Instant::now();
    let frame = header.finish(payload).map_err(WorkerError::Frame)?;
    Ok(Some((frame, received)))
}

pub(super) fn read_control(
    reader: &mut impl Read,
) -> Result<Option<(WireControl, Instant)>, WorkerError> {
    read_frame(reader, FrameKind::Control)?
        .map(|(frame, received)| {
            WireControl::decode(&frame)
                .map(|control| (control, received))
                .map_err(WorkerError::Control)
        })
        .transpose()
}

pub(super) fn read_transfer(
    reader: &mut impl Read,
    mut transfer: ControlTransfer,
) -> Result<WireControl, WorkerError> {
    loop {
        let Some((frame, _)) = read_frame(reader, FrameKind::BinaryChunk)? else {
            transfer.finish().map_err(WorkerError::Transfer)?;
            return Err(WorkerError::Protocol(
                "stdin ended inside a control transfer",
            ));
        };
        if let Some(control) = transfer.push(&frame).map_err(WorkerError::Transfer)? {
            return Ok(control);
        }
    }
}

pub(super) fn run_writer(
    writer: &mut impl Write,
    controls: Receiver<WireControl>,
    events: &SyncSender<Event>,
    lifecycle: &Lifecycle,
) {
    while let Ok(control) = controls.recv() {
        let packet = encode_control(&control);
        drop(control);
        let result = packet.and_then(|packet| write_packet(writer, packet, lifecycle));
        let written = matches!(result, Ok(true));
        if !send_event(events, lifecycle, Event::Written(result)) || !written {
            return;
        }
    }
}

#[cfg(test)]
pub(super) fn write_control(
    writer: &mut impl Write,
    control: &WireControl,
    lifecycle: &Lifecycle,
) -> Result<bool, WorkerError> {
    write_packet(writer, encode_control(control)?, lifecycle)
}

fn encode_control(control: &WireControl) -> Result<ControlPacket, WorkerError> {
    let stream =
        StreamId::new(control.request_id().map_or(1, RequestId::get)).expect("a nonzero stream ID");
    ControlPacket::encode(control, stream).map_err(WorkerError::Transfer)
}

fn write_packet(
    writer: &mut impl Write,
    mut packet: ControlPacket,
    lifecycle: &Lifecycle,
) -> Result<bool, WorkerError> {
    let Some(_writing) = lifecycle.start_write() else {
        return Ok(false);
    };
    while let Some(frame) = packet.next_frame().map_err(WorkerError::Transfer)? {
        writer
            .write_all(&frame.header().encode())
            .and_then(|()| writer.write_all(frame.payload()))
            .and_then(|()| writer.flush())
            .map_err(|error| WorkerError::Io("writing stdout", error))?;
    }
    Ok(true)
}
