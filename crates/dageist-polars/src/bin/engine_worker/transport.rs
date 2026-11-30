//! The worker's blocking, bounded control-frame I/O.

use std::io::{self, Read, Write};
use std::time::Instant;

use dageist_engine_contract::wire::{FRAME_HEADER_LEN, FrameHeader, FrameKind, WireControl};

use super::{Lifecycle, WorkerError};

pub(super) fn read_control(
    reader: &mut impl Read,
) -> Result<Option<(WireControl, Instant)>, WorkerError> {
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
    if header.kind() != FrameKind::Control {
        return Err(WorkerError::Protocol("expected a control frame"));
    }
    let mut payload = vec![0; header.payload_len()];
    reader
        .read_exact(&mut payload)
        .map_err(|error| WorkerError::Io("reading the control payload", error))?;
    let received = Instant::now();
    let frame = header.finish(payload).map_err(WorkerError::Frame)?;
    WireControl::decode(&frame)
        .map(|control| Some((control, received)))
        .map_err(WorkerError::Control)
}

pub(super) fn write_control(
    writer: &mut impl Write,
    control: &WireControl,
    lifecycle: &Lifecycle,
) -> Result<bool, WorkerError> {
    let frame = control.encode().map_err(WorkerError::Control)?;
    let Some(_writing) = lifecycle.start_write() else {
        return Ok(false);
    };
    writer
        .write_all(&frame.header().encode())
        .and_then(|()| writer.write_all(frame.payload()))
        .and_then(|()| writer.flush())
        .map_err(|error| WorkerError::Io("writing stdout", error))?;
    Ok(true)
}
