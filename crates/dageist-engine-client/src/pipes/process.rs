//! The worker process: starting it, the diagnostics of how it ended and closing it.

use super::reader::read_replies;
use super::writer::write_frames;
use super::{Incoming, Pipes, PreparedRequest, ReplyExpectations, ReplyReservation, WorkerWriter};
use crate::WorkerLaunch;
use crate::failure::WorkerFailure;
use crate::request::CallState;
use dageist_engine_contract::EnvironmentChange;
use dageist_engine_contract::wire::Epoch;
use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::{ChildStderr, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

const STDERR_CAP: usize = 64 * 1024;
const EXIT_DIAGNOSTIC_BUDGET: Duration = Duration::from_millis(50);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

impl Pipes {
    pub(crate) fn spawn(launch: &WorkerLaunch, epoch: Epoch) -> Result<Self, WorkerFailure> {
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
            .kill_on_drop(true);

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        for change in &launch.environment {
            match change {
                EnvironmentChange::Set { name, value } => command.env(name, value),
                EnvironmentChange::Remove { name } => command.env_remove(name),
            };
        }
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
        let expected_replies = ReplyExpectations::default();
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_CAP)));
        let stop_writes = Arc::new(AtomicBool::new(false));
        Ok(Self {
            child,
            stdout: read,
            stdout_eof: None,
            stdin: write,
            reader: tokio::spawn(read_replies(
                stdout,
                controls,
                expected_replies.clone(),
                epoch,
            )),
            expected_replies,
            writer: tokio::spawn(write_frames(
                stdin,
                write_requests,
                Arc::clone(&stop_writes),
            )),
            stop_writes,
            stderr: Some(tokio::spawn(drain_stderr(stderr, Arc::clone(&stderr_tail)))),
            stderr_tail,
        })
    }

    /// The operating system's identity of the worker, while it runs.
    pub(crate) fn process_id(&self) -> Option<u32> {
        self.child.id()
    }

    pub(crate) fn writer(&self) -> WorkerWriter {
        WorkerWriter(self.stdin.clone())
    }

    pub(crate) fn expect_reply(
        &self,
        request: &Arc<PreparedRequest>,
        state: Arc<CallState>,
    ) -> Result<ReplyReservation, WorkerFailure> {
        let document = request.document.is_some().then(|| Arc::clone(request));
        self.expected_replies.reserve_with_document(
            request.scope(),
            state,
            request.operation(),
            document,
            request.parent(),
        )
    }

    pub(crate) fn stdout_closed(&self) -> bool {
        self.stdout_eof.is_some()
    }

    pub(crate) async fn receive(&mut self) -> Result<Incoming, WorkerFailure> {
        loop {
            if let Some(result) = self.receive_event().await {
                return result;
            }
        }
    }

    // A new EOF returns immediately so the actor stops dispatching before it
    // polls any other ready event. Subsequent reads share the diagnostic cutoff.
    pub(crate) async fn receive_event(&mut self) -> Option<Result<Incoming, WorkerFailure>> {
        let Some(deadline) = self.stdout_eof else {
            if let Some(frame) = self.stdout.recv().await {
                return Some(frame);
            }
            self.stdout_eof = Some(tokio::time::Instant::now() + EXIT_DIAGNOSTIC_BUDGET);
            self.stop_writes.store(true, Ordering::Release);
            return None;
        };
        let status = match tokio::time::timeout_at(deadline, self.child.wait()).await {
            Ok(Ok(status)) => Some(status),
            Ok(Err(error)) => return Some(Err(WorkerFailure::Cleanup(error))),
            Err(_) => None,
        };
        finish_diagnostics(&mut self.stderr, deadline).await;
        let stderr = self
            .stderr_tail
            .lock()
            .map(|tail| tail.iter().copied().collect())
            .unwrap_or_default();
        Some(Err(WorkerFailure::Exited { status, stderr }))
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
        let deadline = self
            .stdout_eof
            .unwrap_or_else(|| tokio::time::Instant::now() + EXIT_DIAGNOSTIC_BUDGET);
        finish_diagnostics(&mut self.stderr, deadline).await;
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
