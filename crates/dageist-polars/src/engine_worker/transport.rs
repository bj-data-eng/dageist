//! The worker's blocking, bounded frame I/O.

use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use dageist_engine_contract::Block;

use dageist_engine_contract::wire::{
    ChunkAddress, ChunkError, ControlError, ControlPacket, ControlTransfer, Epoch, FrameKind,
    FrameProgress, FrameReader, ModelError, RequestId, StreamId, TransferError, WireBlockStream,
    WireChunk, WireControl, WireFrame, WireReply, WireResult,
};

use super::{Event, Lifecycle, WorkerError, dispatch::publication::reply, send_event};

fn read_frame(
    reader: &mut impl Read,
    expected: FrameKind,
) -> Result<Option<(WireFrame, Instant)>, WorkerError> {
    let mut frame = FrameReader::new();
    loop {
        match reader.read(&mut frame.buffer()[..1]) {
            Ok(0) => return Ok(None),
            Ok(count) => {
                frame.advance(count).map_err(WorkerError::Frame)?;
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(WorkerError::Io("reading stdin", error)),
        }
    }
    let rest = frame.buffer();
    let length = rest.len();
    reader
        .read_exact(rest)
        .map_err(|error| WorkerError::Io("reading the control header", error))?;
    let header = match frame.advance(length).map_err(WorkerError::Frame)? {
        FrameProgress::Header(header) => header,
        FrameProgress::Pending | FrameProgress::Frame(_) => {
            return Err(WorkerError::Protocol("a complete frame header"));
        }
    };
    if header.kind() != expected {
        return Err(match expected {
            FrameKind::Control => WorkerError::Control(ControlError::WrongKind),
            FrameKind::BinaryChunk => {
                WorkerError::Transfer(TransferError::Chunk(ChunkError::WrongKind))
            }
        });
    }
    let payload = frame.buffer();
    let length = payload.len();
    reader
        .read_exact(payload)
        .map_err(|error| WorkerError::Io("reading the control payload", error))?;
    let received = Instant::now();
    match frame.advance(length).map_err(WorkerError::Frame)? {
        FrameProgress::Frame(frame) => Ok(Some((frame, received))),
        FrameProgress::Pending | FrameProgress::Header(_) => {
            Err(WorkerError::Protocol("a complete frame payload"))
        }
    }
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

#[derive(Clone)]
pub(super) struct FirstWriteClaim {
    deadline: Instant,
    progress: Arc<Mutex<WriteProgress>>,
}

#[derive(Clone, Copy)]
enum WriteProgress {
    Waiting,
    Withheld,
    Begun {
        first: Instant,
        flushed: Option<Instant>,
    },
}

#[derive(PartialEq, Eq)]
pub(super) enum WriteExpiry {
    Withheld,
    Begun,
    Flushed,
}

impl FirstWriteClaim {
    pub(super) fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            progress: Arc::new(Mutex::new(WriteProgress::Waiting)),
        }
    }

    fn progress(&self) -> MutexGuard<'_, WriteProgress> {
        self.progress.lock().expect("the terminal write claim")
    }

    pub(super) fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }

    pub(super) fn first(&self) -> Option<Instant> {
        match *self.progress() {
            WriteProgress::Begun { first, .. } => Some(first),
            _ => None,
        }
    }

    fn may_prepare(&self) -> bool {
        let mut progress = self.progress();
        if matches!(*progress, WriteProgress::Waiting) && self.expired() {
            *progress = WriteProgress::Withheld;
        }
        matches!(*progress, WriteProgress::Waiting)
    }

    pub(super) fn try_begin(&self) -> bool {
        let mut progress = self.progress();
        if !matches!(*progress, WriteProgress::Waiting) {
            return false;
        }
        let now = Instant::now();
        if now >= self.deadline {
            *progress = WriteProgress::Withheld;
            return false;
        }
        *progress = WriteProgress::Begun {
            first: now,
            flushed: None,
        };
        true
    }

    fn flush_completed(&self) {
        if let WriteProgress::Begun { flushed, .. } = &mut *self.progress() {
            *flushed = Some(Instant::now());
        }
    }

    pub(super) fn flushed_in_time(&self) -> bool {
        matches!(*self.progress(), WriteProgress::Begun { flushed: Some(at), .. } if at < self.deadline)
    }

    pub(super) fn expire(&self, must_settle: bool) -> WriteExpiry {
        let mut progress = self.progress();
        match *progress {
            WriteProgress::Waiting | WriteProgress::Withheld => {
                *progress = WriteProgress::Withheld;
                WriteExpiry::Withheld
            }
            WriteProgress::Begun {
                flushed: Some(at), ..
            } if !must_settle && at < self.deadline => WriteExpiry::Flushed,
            WriteProgress::Begun { .. } => WriteExpiry::Begun,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteStatus {
    Flushed,
    InputClosed,
    ExpiredBeforeStart,
    ExpiredAfterStart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteScope {
    Connection,
    Request(RequestId),
    Walk(dageist_engine_contract::wire::WireDocumentTurn),
    Lookup {
        turn: dageist_engine_contract::wire::WireDocumentTurn,
        id: RequestId,
    },
}

pub(super) enum WriteCommand {
    Direct {
        id: RequestId,
        frame: WireFrame,
        first_write: Option<FirstWriteClaim>,
    },
    Walk {
        scope: dageist_engine_contract::wire::WireDocumentTurn,
        control: WireControl,
        claim: FirstWriteClaim,
    },
    Lookup {
        turn: dageist_engine_contract::wire::WireDocumentTurn,
        id: RequestId,
        output: LookupOutput,
        claim: FirstWriteClaim,
    },
    Packet {
        id: RequestId,
        packet: ControlPacket,
        first_write: Option<FirstWriteClaim>,
    },
    Control(WireControl, Option<FirstWriteClaim>),
    Block(BlockPacket, Option<FirstWriteClaim>),
    AdvanceArrow(RequestId),
}

pub(super) enum LookupOutput {
    Direct(WireFrame),
    Control(WireControl),
}

impl WriteCommand {
    pub(super) fn write(
        self,
        writer: &mut impl Write,
        lifecycle: &Lifecycle,
    ) -> Result<WriteStatus, WorkerError> {
        let first_write = match &self {
            Self::Direct { first_write, .. }
            | Self::Packet { first_write, .. }
            | Self::Control(_, first_write) => first_write.clone(),
            Self::Walk { claim, .. } | Self::Lookup { claim, .. } => Some(claim.clone()),
            Self::Block(..) | Self::AdvanceArrow(_) => {
                return Err(WorkerError::Protocol(
                    "Arrow output needs its writer cursor",
                ));
            }
        };
        if first_write
            .as_ref()
            .is_some_and(|claim| !claim.may_prepare())
        {
            return Ok(WriteStatus::ExpiredBeforeStart);
        }
        match self {
            Self::Direct { frame, .. }
            | Self::Lookup {
                output: LookupOutput::Direct(frame),
                ..
            } => write_direct(writer, &frame, lifecycle, first_write.as_ref()),
            Self::Lookup {
                turn,
                id,
                output: LookupOutput::Control(control),
                ..
            } => {
                let stream = StreamId::new(id.get()).expect("a nonzero child stream");
                let packet = ControlPacket::encode_child_reply(&control, stream, turn)
                    .map_err(WorkerError::Transfer)?;
                drop(control);
                write_packet(writer, packet, lifecycle, first_write.as_ref(), true)
            }
            Self::Packet { packet, .. } => {
                write_packet(writer, packet, lifecycle, first_write.as_ref(), false)
            }
            Self::Control(control, _) => {
                let packet = encode_control(&control)?;
                drop(control);
                write_packet(writer, packet, lifecycle, first_write.as_ref(), false)
            }
            Self::Walk { scope, control, .. } => {
                let stream = walk_stream(scope)?;
                let packet =
                    ControlPacket::encode(&control, stream).map_err(WorkerError::Transfer)?;
                drop(control);
                write_packet(writer, packet, lifecycle, first_write.as_ref(), true)
            }
            Self::Block(..) | Self::AdvanceArrow(_) => unreachable!("handled before control write"),
        }
    }

    pub(super) fn scope(&self) -> WriteScope {
        match self {
            Self::Direct { id, .. } | Self::Packet { id, .. } => WriteScope::Request(*id),
            Self::Walk { scope, .. } => WriteScope::Walk(*scope),
            Self::Lookup { turn, id, .. } => WriteScope::Lookup {
                turn: *turn,
                id: *id,
            },
            Self::Control(control, _) => control
                .request_id()
                .map_or(WriteScope::Connection, WriteScope::Request),
            Self::Block(packet, _) => WriteScope::Request(packet.address.request()),
            Self::AdvanceArrow(id) => WriteScope::Request(*id),
        }
    }
}

pub(super) struct BlockPacket {
    header: WireControl,
    address: ChunkAddress,
    ipc: Vec<u8>,
}

impl BlockPacket {
    pub(super) fn first_is_final(&self) -> bool {
        self.ipc.len() <= WireChunk::data_limit()
    }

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
        description.checked_length().map_err(WorkerError::Model)?;
        let header = reply(epoch, id, WireReply::Block(WireResult::Value(description)))?;
        Ok(Self {
            header,
            address: ChunkAddress::new(epoch, id, stream, 0),
            ipc: block.into_ipc(),
        })
    }

    fn open(
        self,
        writer: &mut impl Write,
        lifecycle: &Lifecycle,
        first_write: Option<FirstWriteClaim>,
    ) -> Result<ArrowProgress, WorkerError> {
        if first_write
            .as_ref()
            .is_some_and(|claim| !claim.may_prepare())
        {
            return Ok(ArrowProgress::Written(WriteStatus::ExpiredBeforeStart));
        }
        let header = self.header.encode().map_err(WorkerError::Control)?;
        let Some(_writing) = lifecycle.start_write() else {
            return Ok(ArrowProgress::Written(WriteStatus::InputClosed));
        };
        if first_write.as_ref().is_some_and(|claim| !claim.try_begin()) {
            return Ok(ArrowProgress::Written(WriteStatus::ExpiredBeforeStart));
        }
        write_frame(writer, &header)?;
        ArrowCursor {
            address: self.address,
            ipc: self.ipc,
            offset: 0,
            first_write,
        }
        .write_chunk(writer)
    }
}

struct ArrowCursor {
    address: ChunkAddress,
    ipc: Vec<u8>,
    offset: usize,
    first_write: Option<FirstWriteClaim>,
}

impl ArrowCursor {
    fn advance(
        self,
        writer: &mut impl Write,
        lifecycle: &Lifecycle,
    ) -> Result<ArrowProgress, WorkerError> {
        let Some(_writing) = lifecycle.start_write() else {
            return Ok(ArrowProgress::Written(WriteStatus::InputClosed));
        };
        self.write_chunk(writer)
    }

    fn write_chunk(mut self, writer: &mut impl Write) -> Result<ArrowProgress, WorkerError> {
        let end = self.offset + (self.ipc.len() - self.offset).min(WireChunk::data_limit());
        // The representation check includes the largest legal final ordinal.
        let ordinal = u32::try_from(self.offset / WireChunk::data_limit())
            .expect("validated block chunk ordinal");
        let chunk = WireChunk::encode(
            ChunkAddress::new(
                self.address.epoch(),
                self.address.request(),
                self.address.stream(),
                ordinal,
            ),
            &self.ipc[self.offset..end],
        )
        .map_err(TransferError::Chunk)
        .map_err(WorkerError::Transfer)?;
        if self
            .first_write
            .as_ref()
            .is_some_and(FirstWriteClaim::expired)
        {
            return Ok(ArrowProgress::Written(WriteStatus::ExpiredAfterStart));
        }
        write_frame(writer, &chunk)?;
        self.offset = end;
        if self.offset == self.ipc.len() {
            finish_write(self.first_write.as_ref());
            return Ok(ArrowProgress::Written(WriteStatus::Flushed));
        }
        Ok(ArrowProgress::Boundary(self))
    }
}

enum ArrowProgress {
    Boundary(ArrowCursor),
    Written(WriteStatus),
}

#[derive(Default)]
pub(super) struct Writer {
    arrow: Option<ArrowCursor>,
}

impl Writer {
    pub(super) fn handle(
        &mut self,
        command: WriteCommand,
        writer: &mut impl Write,
        lifecycle: &Lifecycle,
    ) -> Event {
        let scope = command.scope();
        let progress = match command {
            WriteCommand::Block(packet, first_write) => {
                if self.arrow.is_some() {
                    Err(WorkerError::Protocol("another Arrow reply is already open"))
                } else {
                    packet.open(writer, lifecycle, first_write)
                }
            }
            WriteCommand::AdvanceArrow(id) => match self.arrow.take() {
                Some(cursor) if cursor.address.request() == id => cursor.advance(writer, lifecycle),
                _ => Err(WorkerError::Protocol("Arrow advance has the wrong scope")),
            },
            WriteCommand::Control(..)
            | WriteCommand::Walk { .. }
            | WriteCommand::Packet { .. }
            | WriteCommand::Lookup {
                output: LookupOutput::Control(_),
                ..
            } if self.arrow.is_some() => Err(WorkerError::Protocol(
                "cannot open a control packet while Arrow is active",
            )),
            command => command.write(writer, lifecycle).map(ArrowProgress::Written),
        };
        match progress {
            Ok(ArrowProgress::Boundary(cursor)) => {
                let id = cursor.address.request();
                let next_is_final = cursor.ipc.len() - cursor.offset <= WireChunk::data_limit();
                self.arrow = Some(cursor);
                Event::ArrowBoundary { id, next_is_final }
            }
            Ok(ArrowProgress::Written(status)) => Event::Written {
                scope,
                written: Ok(status),
            },
            Err(error) => Event::Written {
                scope,
                written: Err(error),
            },
        }
    }
}

pub(super) fn run_writer(
    writer: &mut impl Write,
    commands: Receiver<WriteCommand>,
    events: &SyncSender<Event>,
    lifecycle: &Lifecycle,
) {
    let mut output = Writer::default();
    while let Ok(command) = commands.recv() {
        let event = output.handle(command, writer, lifecycle);
        let keep_writing = matches!(
            event,
            Event::ArrowBoundary { .. }
                | Event::Written {
                    written: Ok(WriteStatus::Flushed
                        | WriteStatus::ExpiredBeforeStart
                        | WriteStatus::ExpiredAfterStart),
                    ..
                }
        );
        if !send_event(events, event) || !keep_writing {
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
    Ok(
        write_packet(writer, encode_control(control)?, lifecycle, None, false)?
            == WriteStatus::Flushed,
    )
}

fn encode_control(control: &WireControl) -> Result<ControlPacket, WorkerError> {
    let stream =
        StreamId::new(control.request_id().map_or(1, RequestId::get)).expect("a nonzero stream ID");
    ControlPacket::encode(control, stream).map_err(WorkerError::Transfer)
}

fn walk_stream(
    scope: dageist_engine_contract::wire::WireDocumentTurn,
) -> Result<StreamId, WorkerError> {
    // The ordinary terminal uses the parent request ID as its stream. Skip
    // that identity while mapping each successive Walk ordinal.
    scope
        .ordinal
        .checked_add(1)
        .and_then(|at| at.checked_add(u64::from(at >= scope.request.get())))
        .and_then(StreamId::new)
        .ok_or(WorkerError::Protocol(
            "document walk stream identity exhausted",
        ))
}

fn write_direct(
    writer: &mut impl Write,
    frame: &WireFrame,
    lifecycle: &Lifecycle,
    first_write: Option<&FirstWriteClaim>,
) -> Result<WriteStatus, WorkerError> {
    let Some(_writing) = lifecycle.start_write() else {
        return Ok(WriteStatus::InputClosed);
    };
    if first_write.is_some_and(|claim| !claim.try_begin()) {
        return Ok(WriteStatus::ExpiredBeforeStart);
    }
    write_frame(writer, frame)?;
    finish_write(first_write);
    Ok(WriteStatus::Flushed)
}

fn write_packet(
    writer: &mut impl Write,
    mut packet: ControlPacket,
    lifecycle: &Lifecycle,
    first_write: Option<&FirstWriteClaim>,
    check_stream_cutoff: bool,
) -> Result<WriteStatus, WorkerError> {
    let Some(_writing) = lifecycle.start_write() else {
        return Ok(WriteStatus::InputClosed);
    };
    let mut waiting = first_write;
    while let Some(frame) = packet.next_frame().map_err(WorkerError::Transfer)? {
        if let Some(claim) = waiting.take() {
            if !claim.try_begin() {
                return Ok(WriteStatus::ExpiredBeforeStart);
            }
        } else if check_stream_cutoff && first_write.is_some_and(FirstWriteClaim::expired) {
            return Ok(WriteStatus::ExpiredAfterStart);
        }
        write_frame(writer, &frame)?;
    }
    finish_write(first_write);
    Ok(WriteStatus::Flushed)
}

fn finish_write(first_write: Option<&FirstWriteClaim>) {
    if let Some(claim) = first_write {
        claim.flush_completed();
    }
}

fn write_frame(writer: &mut impl Write, frame: &WireFrame) -> Result<(), WorkerError> {
    writer
        .write_all(&frame.header().encode())
        .and_then(|()| writer.write_all(frame.payload()))
        .and_then(|()| writer.flush())
        .map_err(|error| WorkerError::Io("writing stdout", error))
}
