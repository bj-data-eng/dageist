//! The worker's blocking, bounded frame I/O.

use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use dageist_engine_contract::Block;

use dageist_engine_contract::wire::{
    ChunkAddress, ChunkError, ControlError, ControlPacket, ControlTransfer, Epoch,
    FRAME_HEADER_LEN, FrameHeader, FrameKind, ModelError, RequestId, StreamId, TransferError,
    WireBlockStream, WireChunk, WireControl, WireFrame, WireReply, WireResult,
};

use super::{Event, Lifecycle, WorkerError, dispatch::reply, send_event};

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

pub(super) type FirstWriteClaim = Arc<OnceLock<Instant>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteScope {
    Connection,
    Request(RequestId),
}

pub(super) enum WriteCommand {
    Direct {
        id: RequestId,
        frame: WireFrame,
        first_write: Option<FirstWriteClaim>,
    },
    Control(WireControl, Option<FirstWriteClaim>),
    Block(BlockPacket),
}

impl WriteCommand {
    pub(super) fn write(
        self,
        writer: &mut impl Write,
        lifecycle: &Lifecycle,
    ) -> Result<bool, WorkerError> {
        match self {
            Self::Direct {
                frame, first_write, ..
            } => write_direct(writer, &frame, lifecycle, first_write),
            Self::Control(control, first_write) => {
                let packet = encode_control(&control)?;
                drop(control);
                write_packet(writer, packet, lifecycle, first_write)
            }
            Self::Block(packet) => packet.write(writer, lifecycle),
        }
    }

    pub(super) fn scope(&self) -> WriteScope {
        match self {
            Self::Direct { id, .. } => WriteScope::Request(*id),
            Self::Control(control, _) => control
                .request_id()
                .map_or(WriteScope::Connection, WriteScope::Request),
            Self::Block(packet) => WriteScope::Request(packet.address.request()),
        }
    }
}

pub(super) struct BlockPacket {
    header: WireControl,
    address: ChunkAddress,
    ipc: Vec<u8>,
}

impl BlockPacket {
    pub(super) fn new(
        epoch: Epoch,
        id: RequestId,
        block: Block,
        build_duration: Duration,
    ) -> Result<Self, WorkerError> {
        let stream = StreamId::new(id.get()).expect("a nonzero request ID");
        let length = u64::try_from(block.ipc().len()).map_err(|_| {
            WorkerError::Model(ModelError::Invalid {
                field: "block stream length",
                detail: "does not fit the wire length".to_owned(),
            })
        })?;
        let description = WireBlockStream::new(
            stream,
            length,
            block.rows(),
            block.columns(),
            build_duration,
        );
        description.length_usize().map_err(WorkerError::Model)?;
        let header = reply(epoch, id, WireReply::Block(WireResult::Value(description)))?;
        Ok(Self {
            header,
            address: ChunkAddress::new(epoch, id, stream, 0),
            ipc: block.into_ipc(),
        })
    }

    fn write(self, writer: &mut impl Write, lifecycle: &Lifecycle) -> Result<bool, WorkerError> {
        let header = self.header.encode().map_err(WorkerError::Control)?;
        let Some(_writing) = lifecycle.start_write() else {
            return Ok(false);
        };
        write_frame(writer, &header)?;
        let address = self.address;
        for (ordinal, bytes) in self.ipc.chunks(WireChunk::data_limit()).enumerate() {
            // The length check includes the largest representable chunk ordinal.
            let ordinal = u32::try_from(ordinal).expect("validated block chunk ordinal");
            let chunk = WireChunk::encode(
                ChunkAddress::new(
                    address.epoch(),
                    address.request(),
                    address.stream(),
                    ordinal,
                ),
                bytes,
            )
            .map_err(TransferError::Chunk)
            .map_err(WorkerError::Transfer)?;
            write_frame(writer, &chunk)?;
        }
        Ok(true)
    }
}

pub(super) fn run_writer(
    writer: &mut impl Write,
    commands: Receiver<WriteCommand>,
    events: &SyncSender<Event>,
    lifecycle: &Lifecycle,
) {
    while let Ok(command) = commands.recv() {
        let scope = command.scope();
        let written = command.write(writer, lifecycle);
        let keep_writing = matches!(written, Ok(true));
        if !send_event(events, lifecycle, Event::Written { scope, written }) || !keep_writing {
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
    write_packet(writer, encode_control(control)?, lifecycle, None)
}

fn encode_control(control: &WireControl) -> Result<ControlPacket, WorkerError> {
    let stream =
        StreamId::new(control.request_id().map_or(1, RequestId::get)).expect("a nonzero stream ID");
    ControlPacket::encode(control, stream).map_err(WorkerError::Transfer)
}

fn write_direct(
    writer: &mut impl Write,
    frame: &WireFrame,
    lifecycle: &Lifecycle,
    first_write: Option<FirstWriteClaim>,
) -> Result<bool, WorkerError> {
    let Some(_writing) = lifecycle.start_write() else {
        return Ok(false);
    };
    claim_first_write(first_write);
    write_frame(writer, frame)?;
    Ok(true)
}

fn write_packet(
    writer: &mut impl Write,
    mut packet: ControlPacket,
    lifecycle: &Lifecycle,
    mut first_write: Option<FirstWriteClaim>,
) -> Result<bool, WorkerError> {
    let Some(_writing) = lifecycle.start_write() else {
        return Ok(false);
    };
    while let Some(frame) = packet.next_frame().map_err(WorkerError::Transfer)? {
        claim_first_write(first_write.take());
        write_frame(writer, &frame)?;
    }
    Ok(true)
}

fn claim_first_write(first_write: Option<FirstWriteClaim>) {
    if let Some(first_write) = first_write {
        let _ = first_write.get_or_init(Instant::now);
    }
}

fn write_frame(writer: &mut impl Write, frame: &WireFrame) -> Result<(), WorkerError> {
    writer
        .write_all(&frame.header().encode())
        .and_then(|()| writer.write_all(frame.payload()))
        .and_then(|()| writer.flush())
        .map_err(|error| WorkerError::Io("writing stdout", error))
}
