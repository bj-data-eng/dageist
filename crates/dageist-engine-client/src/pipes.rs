use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    ChunkError, ControlBody, ControlError, ControlPacket, ControlTransfer, Epoch, FRAME_HEADER_LEN,
    FrameHeader, FrameKind, RequestId, StreamId, TransferError, TransferRole, WireBlockStream,
    WireControl, WireFrame, WireOperation, WireReply, WireRequest, WireResult, WireTableRef,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::WorkerLaunch;
use crate::block_stream::{BlockAssembly, ReceivedBlock};
use crate::failure::{Failure, WorkerFailure};
use crate::request::{CallState, WriteClaim};

const STDERR_CAP: usize = 64 * 1024;
const EXIT_DIAGNOSTIC_BUDGET: Duration = Duration::from_millis(50);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const POLARS_LOUD_ENV: [&str; 5] = [
    "POLARS_VERBOSE",
    "POLARS_VERBOSE_SENSITIVE",
    "POLARS_LOG_CONCURRENCY",
    "POLARS_LOG_METRICS",
    "POLARS_OOC_LOG_METRICS",
];
const TIME_ZONE_ENV: &str = "POLARS_IGNORE_TIMEZONE_PARSE_ERROR";

pub(crate) struct Pipes {
    child: Child,
    stdout: mpsc::Receiver<Result<Incoming, WorkerFailure>>,
    expected_reply: ReplyExpectation,
    stdin: mpsc::Sender<Write>,
    stderr_tail: Arc<Mutex<VecDeque<u8>>>,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
    stderr: Option<JoinHandle<()>>,
}

pub(crate) enum Incoming {
    Control(WireControl),
    Block(ReceivedBlock),
}

struct ExpectedReply {
    epoch: Epoch,
    id: RequestId,
    state: Arc<CallState>,
    block: Option<ExpectedBlock>,
}

struct ExpectedBlock {
    row_limit: u64,
    projection_width: Option<usize>,
    progress: Arc<BlockProgress>,
}

#[derive(Default)]
struct BlockProgress(Mutex<Option<(usize, usize)>>);

impl BlockProgress {
    fn record(&self, expected: usize, received: usize) {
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

type ReplyExpectation = Arc<Mutex<Option<ExpectedReply>>>;

pub(crate) struct ReplyReservation {
    expected: ReplyExpectation,
    block: Option<Arc<BlockProgress>>,
}

impl ReplyReservation {
    pub(crate) fn unfinished_block(&self) -> Option<(usize, usize)> {
        self.block.as_ref()?.unfinished()
    }
}

impl Drop for ReplyReservation {
    fn drop(&mut self) {
        if let Ok(mut expected) = self.expected.lock() {
            expected.take();
        }
    }
}

pub(crate) enum Outgoing {
    Control(WireControl),
    WorkingRowsSignal {
        epoch: Epoch,
        id: RequestId,
        state: Arc<CallState>,
        signal: WorkingRowsSignal,
    },
    Operation {
        epoch: Epoch,
        id: RequestId,
        operation: Box<WireOperation>,
        state: Arc<CallState>,
    },
}

pub(crate) enum WorkingRowsSignal {
    Stop,
    Settle,
}

pub(crate) enum WriteReceipt {
    Control,
    Operation(Box<WireOperation>),
    Stopped,
}

type WriteOutcome = Result<WriteReceipt, Failure>;

struct Write {
    outgoing: Outgoing,
    completion: oneshot::Sender<WriteOutcome>,
}

#[derive(Clone)]
pub(crate) struct WorkerWriter(mpsc::Sender<Write>);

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

impl Pipes {
    pub(crate) fn spawn(launch: &WorkerLaunch) -> Result<Self, WorkerFailure> {
        let mut spill = std::fs::DirBuilder::new();
        spill.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            spill.mode(0o700);
        }
        spill
            .create(&launch.spill_root)
            .map_err(|error| WorkerFailure::Io("create worker spill cache", error))?;

        let mut command = Command::new(&launch.executable);
        command
            .args(&launch.arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("POLARS_TEMP_DIR", &launch.spill_root)
            .env("POLARS_OOC_SPILL_DIR", &launch.spill_root)
            .kill_on_drop(true);
        for variable in POLARS_LOUD_ENV {
            command.env_remove(variable);
        }
        match launch.time_zone_policy {
            TimeZonePolicy::Validate => command.env_remove(TIME_ZONE_ENV),
            TimeZonePolicy::Bypass => command.env(TIME_ZONE_ENV, "1"),
        };
        let mut child = command
            .spawn()
            .map_err(|error| WorkerFailure::Io("launch engine worker", error))?;
        let stdout = child
            .stdout
            .take()
            .ok_or(WorkerFailure::Unexpected("piped worker output"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or(WorkerFailure::Unexpected("piped worker input"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or(WorkerFailure::Unexpected("piped worker diagnostics"))?;
        let (write, write_requests) = mpsc::channel(1);
        let (controls, read) = mpsc::channel(1);
        let expected_reply = Arc::new(Mutex::new(None));
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_CAP)));
        Ok(Self {
            child,
            stdout: read,
            stdin: write,
            reader: tokio::spawn(read_replies(stdout, controls, Arc::clone(&expected_reply))),
            expected_reply,
            writer: tokio::spawn(write_frames(stdin, write_requests)),
            stderr: Some(tokio::spawn(drain_stderr(stderr, Arc::clone(&stderr_tail)))),
            stderr_tail,
        })
    }

    pub(crate) fn writer(&self) -> WorkerWriter {
        WorkerWriter(self.stdin.clone())
    }

    pub(crate) fn expect_reply(
        &self,
        epoch: Epoch,
        id: RequestId,
        state: Arc<CallState>,
        operation: &WireOperation,
    ) -> Result<ReplyReservation, WorkerFailure> {
        let mut expected = self
            .expected_reply
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?;
        if expected.is_some() {
            return Err(WorkerFailure::Unexpected(
                "one active worker reply reservation",
            ));
        }
        let block = match operation {
            WireOperation::Block {
                table,
                length,
                columns,
                ..
            } => Some(ExpectedBlock {
                row_limit: *length,
                // Stored reads use lazy Polars expressions that can expand column selectors.
                projection_width: (matches!(table, WireTableRef::Window(_)) && !columns.is_empty())
                    .then_some(columns.len()),
                progress: Arc::new(BlockProgress::default()),
            }),
            _ => None,
        };
        let reservation = ReplyReservation {
            expected: Arc::clone(&self.expected_reply),
            block: block.as_ref().map(|block| Arc::clone(&block.progress)),
        };
        *expected = Some(ExpectedReply {
            epoch,
            id,
            state,
            block,
        });
        Ok(reservation)
    }

    pub(crate) async fn receive(&mut self) -> Result<Incoming, WorkerFailure> {
        match self.stdout.recv().await {
            Some(frame) => frame,
            None => {
                let deadline = tokio::time::Instant::now() + EXIT_DIAGNOSTIC_BUDGET;
                let status = match tokio::time::timeout_at(deadline, self.child.wait()).await {
                    Ok(status) => Some(status.map_err(WorkerFailure::Cleanup)?),
                    Err(_) => None,
                };
                if status.is_some() {
                    finish_diagnostics(&mut self.stderr, deadline).await;
                }
                let stderr = self
                    .stderr_tail
                    .lock()
                    .map(|tail| tail.iter().copied().collect())
                    .unwrap_or_default();
                Err(WorkerFailure::Exited { status, stderr })
            }
        }
    }

    pub(crate) async fn close(mut self, graceful: bool) -> Result<(), WorkerFailure> {
        self.writer.abort();
        let _ = self.writer.await;
        let reaped = if graceful {
            match tokio::time::timeout(SHUTDOWN_GRACE, self.child.wait()).await {
                Ok(status) => status.map(|_| ()),
                Err(_) => self.child.kill().await,
            }
        } else {
            self.child.kill().await
        };
        self.reader.abort();
        let _ = self.reader.await;
        finish_diagnostics(
            &mut self.stderr,
            tokio::time::Instant::now() + EXIT_DIAGNOSTIC_BUDGET,
        )
        .await;
        reaped.map_err(WorkerFailure::Cleanup)
    }
}

async fn finish_diagnostics(task: &mut Option<JoinHandle<()>>, deadline: tokio::time::Instant) {
    if let Some(handle) = task.as_mut()
        && tokio::time::timeout_at(deadline, &mut *handle)
            .await
            .is_err()
    {
        handle.abort();
        let _ = handle.await;
    }
    *task = None;
}

async fn read_replies(
    mut input: ChildStdout,
    output: mpsc::Sender<Result<Incoming, WorkerFailure>>,
    expected_reply: ReplyExpectation,
) {
    loop {
        let reply = match read_reply(&mut input, &expected_reply).await {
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

async fn read_reply(
    input: &mut (impl AsyncRead + Unpin),
    expected_reply: &ReplyExpectation,
) -> Result<Option<Incoming>, WorkerFailure> {
    let Some(frame) = read_frame(input, ExpectedFrame::Control).await? else {
        return Ok(None);
    };
    let control = WireControl::decode(&frame).map_err(WorkerFailure::Control)?;
    let Some(id) = control.request_id() else {
        return Ok(Some(Incoming::Control(control)));
    };
    let expected = expected_reply
        .lock()
        .map_err(|_| WorkerFailure::Unexpected("worker reply reservation lock"))?
        .take_if(|expected| expected.epoch == control.epoch() && expected.id == id);
    let Some(expected) = expected.filter(|expected| expected.state.may_have_written()) else {
        return Err(WorkerFailure::Unexpected(
            "reply for the active worker request",
        ));
    };
    if let ControlBody::Reply(WireReply::Block(WireResult::Value(metadata))) = control.body() {
        let block = expected.block.ok_or(WorkerFailure::Unexpected(
            "block reply for the active block request",
        ))?;
        return read_block(input, expected.epoch, expected.id, *metadata, block)
            .await
            .map(|block| Some(Incoming::Block(block)));
    }
    let ControlBody::Transfer(metadata) = control.body() else {
        return Ok(Some(Incoming::Control(control)));
    };
    let mut transfer =
        ControlTransfer::new(expected.epoch, expected.id, *metadata, TransferRole::Reply)
            .map_err(WorkerFailure::Transfer)?;
    loop {
        let Some(frame) = read_frame(input, ExpectedFrame::ControlChunk).await? else {
            transfer.finish().map_err(WorkerFailure::Transfer)?;
            return Ok(None);
        };
        if let Some(control) = transfer.push(&frame).map_err(WorkerFailure::Transfer)? {
            if matches!(
                control.body(),
                ControlBody::Reply(WireReply::Block(WireResult::Value(_)))
            ) {
                return Err(WorkerFailure::Unexpected("direct block reply header"));
            }
            return Ok(Some(Incoming::Control(control)));
        }
    }
}

async fn read_block(
    input: &mut (impl AsyncRead + Unpin),
    epoch: Epoch,
    id: RequestId,
    metadata: WireBlockStream,
    expected: ExpectedBlock,
) -> Result<ReceivedBlock, WorkerFailure> {
    let mut assembly = BlockAssembly::new(
        epoch,
        id,
        metadata,
        expected.row_limit,
        expected.projection_width,
    )?;
    let length = assembly.length();
    expected.progress.record(length, 0);
    while assembly.received() < length {
        match read_frame(input, ExpectedFrame::BlockChunk).await {
            Ok(Some(frame)) => assembly.push(&frame)?,
            Ok(None) => return Err(assembly.incomplete(None)),
            Err(error @ WorkerFailure::Io(..)) => {
                return Err(assembly.incomplete(Some(Arc::new(error))));
            }
            Err(error) => return Err(error),
        }
        expected.progress.record(length, assembly.received());
    }
    assembly.finish()
}

enum ExpectedFrame {
    Control,
    ControlChunk,
    BlockChunk,
}

async fn read_frame(
    input: &mut (impl AsyncRead + Unpin),
    expected: ExpectedFrame,
) -> Result<Option<WireFrame>, WorkerFailure> {
    let mut header = [0_u8; FRAME_HEADER_LEN];
    if input
        .read(&mut header[..1])
        .await
        .map_err(|error| WorkerFailure::Io("read worker frame", error))?
        == 0
    {
        return Ok(None);
    }
    input
        .read_exact(&mut header[1..])
        .await
        .map_err(|error| WorkerFailure::Io("read worker frame header", error))?;
    let header = FrameHeader::decode(header).map_err(WorkerFailure::Frame)?;
    let kind = match expected {
        ExpectedFrame::Control => FrameKind::Control,
        ExpectedFrame::ControlChunk | ExpectedFrame::BlockChunk => FrameKind::BinaryChunk,
    };
    if header.kind() != kind {
        return Err(match expected {
            ExpectedFrame::Control => WorkerFailure::Control(ControlError::WrongKind),
            ExpectedFrame::ControlChunk => {
                WorkerFailure::Transfer(TransferError::Chunk(ChunkError::WrongKind))
            }
            ExpectedFrame::BlockChunk => WorkerFailure::BlockChunk(ChunkError::WrongKind),
        });
    }
    let mut payload = vec![0; header.payload_len()];
    input
        .read_exact(&mut payload)
        .await
        .map_err(|error| WorkerFailure::Io("read worker frame payload", error))?;
    header
        .finish(payload)
        .map(Some)
        .map_err(WorkerFailure::Frame)
}

async fn write_frames(mut output: ChildStdin, mut requests: mpsc::Receiver<Write>) {
    while let Some(request) = requests.recv().await {
        let result = write_frame(&mut output, request.outgoing).await;
        let pipe_failed = matches!(&result, Err(Failure::Backend(error)) if
            matches!(error.as_ref(), WorkerFailure::Io(..)));
        let _ = request.completion.send(result);
        if pipe_failed {
            break;
        }
    }
}

async fn write_frame(output: &mut ChildStdin, outgoing: Outgoing) -> WriteOutcome {
    let (control, state, stream) = match outgoing {
        Outgoing::Control(control) => (control, None, StreamId::new(1)),
        Outgoing::WorkingRowsSignal {
            epoch,
            id,
            state,
            signal,
        } => {
            let body = match signal {
                WorkingRowsSignal::Stop => ControlBody::StopWorkingRows {},
                WorkingRowsSignal::Settle => ControlBody::SettleWorkingRows {},
            };
            let frame = WireControl::new(epoch, Some(id), body)
                .and_then(|control| control.encode())
                .map_err(WorkerFailure::Control)?;
            if let Some(failure) = state.failure() {
                return Err(failure);
            }
            if !state.may_have_written() {
                return Err(WorkerFailure::Unexpected("a written working rows request").into());
            }
            write_wire_frame(output, &frame).await?;
            return Ok(WriteReceipt::Control);
        }
        Outgoing::Operation {
            epoch,
            id,
            operation,
            state,
        } => {
            if let Some(failure) = state.failure() {
                return Err(failure);
            }
            if state.stopped_before_write() {
                return Ok(WriteReceipt::Stopped);
            }
            let control = WireControl::new(
                epoch,
                Some(id),
                ControlBody::Request(WireRequest {
                    remaining_ms: 0,
                    parent_document: None,
                    operation: *operation,
                }),
            )
            .map_err(WorkerFailure::Control)?;
            (control, Some(state), StreamId::new(id.get()))
        }
    };
    let stream = stream.ok_or(WorkerFailure::IdentityExhausted)?;
    let mut packet = match &state {
        Some(state) => ControlPacket::encode_request(&control, stream, || state.remaining_ms()),
        None => ControlPacket::encode(&control, stream),
    }
    .map_err(WorkerFailure::Encode)?;
    if let Some(state) = state
        && matches!(state.claim(packet.stream_id())?, WriteClaim::Stopped)
    {
        return Ok(WriteReceipt::Stopped);
    }
    while let Some(frame) = packet.next_frame().map_err(WorkerFailure::Encode)? {
        write_wire_frame(output, &frame).await?;
    }
    Ok(match control.into_body() {
        ControlBody::Request(request) => WriteReceipt::Operation(Box::new(request.operation)),
        _ => WriteReceipt::Control,
    })
}

async fn write_wire_frame(output: &mut ChildStdin, frame: &WireFrame) -> Result<(), WorkerFailure> {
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

async fn drain_stderr(mut stderr: ChildStderr, tail: Arc<Mutex<VecDeque<u8>>>) {
    let mut buffer = [0_u8; 8 * 1024];
    while let Ok(read) = stderr.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        let Ok(mut tail) = tail.lock() else { break };
        let overflow = (tail.len() + read).saturating_sub(STDERR_CAP);
        tail.drain(..overflow);
        tail.extend(&buffer[..read]);
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;
    use std::task::Poll;

    use dageist_engine_contract::wire::{CompatibilityDigest, Hello, PROTOCOL_VERSION};

    use super::*;

    #[tokio::test]
    async fn writer_waits_for_an_occupied_command_slot() {
        let hello = || {
            Outgoing::Control(
                WireControl::new(
                    Epoch::new(1).unwrap(),
                    None,
                    ControlBody::Hello(Hello {
                        version: PROTOCOL_VERSION,
                        compatibility: CompatibilityDigest::from_bytes([0; 32]),
                        time_zone_policy: TimeZonePolicy::Validate,
                    }),
                )
                .unwrap(),
            )
        };
        let (mailbox, mut commands) = mpsc::channel(1);
        let (completion, abandoned) = oneshot::channel();
        mailbox
            .send(Write {
                outgoing: hello(),
                completion,
            })
            .await
            .ok()
            .unwrap();
        drop(abandoned);

        let next = WorkerWriter(mailbox).send(hello());
        tokio::pin!(next);
        poll_fn(|context| {
            assert!(next.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;

        drop(commands.recv().await.unwrap());
        let release = async {
            let command = commands.recv().await.unwrap();
            assert!(command.completion.send(Ok(WriteReceipt::Control)).is_ok());
        };
        let (written, ()) = tokio::join!(next, release);
        assert!(matches!(written.unwrap(), WriteReceipt::Control));
    }
    #[tokio::test]
    async fn block_header_cannot_start_assembly_without_a_claimed_block_request() {
        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let metadata = WireBlockStream::new(StreamId::new(2).unwrap(), 10, 1, 1, Duration::ZERO);
        let header = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Reply(WireReply::Block(WireResult::Value(metadata))),
        )
        .unwrap()
        .encode()
        .unwrap();

        for (claimed, expects_block, message) in [
            (false, true, "reply for the active worker request"),
            (true, false, "block reply for the active block request"),
        ] {
            let state = Arc::new(CallState::new(
                std::time::Instant::now() + Duration::from_secs(5),
            ));
            if claimed {
                state.claim(None).unwrap();
            }
            let progress = Arc::new(BlockProgress::default());
            let block = expects_block.then(|| ExpectedBlock {
                row_limit: 1,
                projection_width: Some(1),
                progress: Arc::clone(&progress),
            });
            let expectation = Arc::new(Mutex::new(Some(ExpectedReply {
                epoch,
                id,
                state,
                block,
            })));
            let (mut sender, mut reader) = tokio::io::duplex(1024);
            sender.write_all(&header.header().encode()).await.unwrap();
            sender.write_all(header.payload()).await.unwrap();
            let result = tokio::time::timeout(
                Duration::from_secs(1),
                read_reply(&mut reader, &expectation),
            )
            .await
            .expect("the unclaimed header must fail before reading a body");
            assert!(matches!(result, Err(WorkerFailure::Unexpected(actual)) if actual == message));
            assert!(progress.unfinished().is_none());
        }
    }

    #[tokio::test]
    async fn direct_reply_requires_the_first_write_claim_before_publication() {
        let epoch = Epoch::new(1).unwrap();
        let id = RequestId::new(1).unwrap();
        let frame = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Reply(dageist_engine_contract::wire::WireReply::AskBatch(
                Vec::new(),
            )),
        )
        .unwrap()
        .encode()
        .unwrap();
        for claimed in [false, true] {
            let state = Arc::new(CallState::new(
                std::time::Instant::now() + Duration::from_secs(5),
            ));
            if claimed {
                state.claim(None).unwrap();
            }
            let expectation = Arc::new(Mutex::new(Some(ExpectedReply {
                epoch,
                id,
                state,
                block: None,
            })));
            let (mut sender, mut reader) = tokio::io::duplex(1024);
            sender.write_all(&frame.header().encode()).await.unwrap();
            sender.write_all(frame.payload()).await.unwrap();
            let result = read_reply(&mut reader, &expectation).await;
            if claimed {
                assert!(
                    matches!(result, Ok(Some(Incoming::Control(control))) if control.request_id() == Some(id))
                );
            } else {
                assert!(matches!(
                    result,
                    Err(WorkerFailure::Unexpected(
                        "reply for the active worker request"
                    ))
                ));
            }
            assert!(expectation.lock().unwrap().is_none());
        }
    }
}
