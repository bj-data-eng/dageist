use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    ControlBody, Epoch, FRAME_HEADER_LEN, FrameHeader, RequestId, WireControl, WireFrame,
    WireOperation, WireRequest,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::WorkerLaunch;
use crate::failure::{Failure, WorkerFailure};
use crate::request::CallState;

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
    stdout: mpsc::Receiver<Result<WireFrame, WorkerFailure>>,
    stdin: mpsc::Sender<Write>,
    stderr_tail: Arc<Mutex<VecDeque<u8>>>,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
    stderr: Option<JoinHandle<()>>,
}

pub(crate) enum Outgoing {
    Hello(WireControl),
    Question {
        epoch: Epoch,
        id: RequestId,
        operation: Box<WireOperation>,
        state: Arc<CallState>,
    },
}

struct Write {
    outgoing: Outgoing,
    completion: oneshot::Sender<Result<Option<Box<WireOperation>>, Failure>>,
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
        let (frames, read) = mpsc::channel(1);
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_CAP)));
        Ok(Self {
            child,
            stdout: read,
            stdin: write,
            reader: tokio::spawn(read_frames(stdout, frames)),
            writer: tokio::spawn(write_frames(stdin, write_requests)),
            stderr: Some(tokio::spawn(drain_stderr(stderr, Arc::clone(&stderr_tail)))),
            stderr_tail,
        })
    }

    pub(crate) async fn send(
        &self,
        outgoing: Outgoing,
    ) -> Result<Option<Box<WireOperation>>, Failure> {
        let (completion, written) = oneshot::channel();
        self.stdin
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

    pub(crate) async fn receive(&mut self) -> Result<WireControl, WorkerFailure> {
        match self.stdout.recv().await {
            Some(frame) => WireControl::decode(&frame?).map_err(WorkerFailure::Control),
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

async fn read_frames(
    mut input: ChildStdout,
    output: mpsc::Sender<Result<WireFrame, WorkerFailure>>,
) {
    loop {
        let frame = match read_frame(&mut input).await {
            Ok(Some(frame)) => Ok(frame),
            Ok(None) => break,
            Err(error) => {
                let _ = output.send(Err(error)).await;
                break;
            }
        };
        if output.send(frame).await.is_err() {
            break;
        }
    }
}

async fn read_frame(input: &mut ChildStdout) -> Result<Option<WireFrame>, WorkerFailure> {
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

async fn write_frame(
    output: &mut ChildStdin,
    outgoing: Outgoing,
) -> Result<Option<Box<WireOperation>>, Failure> {
    let (control, state) = match outgoing {
        Outgoing::Hello(control) => (control, None),
        Outgoing::Question {
            epoch,
            id,
            operation,
            state,
        } => {
            if let Some(failure) = state.failure() {
                return Err(failure);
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
            (control, Some(state))
        }
    };
    let frame = match &state {
        Some(state) => control.encode_request_with_budget(|| state.remaining_ms()),
        None => control.encode(),
    }
    .map_err(WorkerFailure::Control)?;
    if let Some(state) = state {
        state.claim()?;
    }
    let write = async {
        output.write_all(&frame.header().encode()).await?;
        output.write_all(frame.payload()).await?;
        output.flush().await
    };
    write
        .await
        .map_err(|error| WorkerFailure::Io("write worker frame", error))?;
    Ok(match control.into_body() {
        ControlBody::Request(request) => Some(Box::new(request.operation)),
        _ => None,
    })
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
