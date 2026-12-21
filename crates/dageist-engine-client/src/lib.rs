//! A blocking client for a supervised Dageist engine process.
//!
//! The desktop and the bridge share one client. The worker serves the pure questions, source scans,
//! working rows, input descriptions, sample generation, table reads and document transactions. The
//! host launches the worker as an executable with [`WorkerLaunch`].
//! The frames of the protocol are in the `dageist-engine-contract` crate. The module `supervisor`
//! owns the process and the calls on it.
//!
//! # Handles
//!
//! A scan or a materialization returns a handle. A handle is an opaque lease on a native resource
//! of the worker. The client ties every clone of a handle to one lease. When the last clone drops,
//! the client will queue a release of the epoch and the token of the handle. The client keeps
//! releases apart from calls, so calls at capacity cannot discard a release.
//!
//! A request keeps the leases of its inputs until it ends, so a release for them waits for that
//! end. The worker keeps the data of an input while a request that holds a lease on it runs. A
//! release that names an epoch that has ended is discarded. A new worker starts with an empty
//! registry and a new epoch, so a handle of a retired worker is stale.
//!
//! # Pipes
//!
//! The worker reserves stdout for frames. The client drains stderr into a diagnostic tail of 64 KiB
//! for each epoch. The host supplies the environment that a worker starts in, as `WorkerLaunch`
//! says.
//!
//! # Stop and cancellation
//!
//! The waits of a blocking caller are in `request.rs`. A cancellation and a stop mean different
//! things. A stop is cooperative: it returns the work done so far and leaves the worker available.
//! A cancellation is not cooperative. The module `supervisor` says when a cancellation retires the
//! generation of the worker. A stop predicate is an opaque function of the caller that the engine
//! traits of the contract carry. The caller that passes one polls it, because nothing can wake the
//! call when the predicate turns true.
//!
//! # Pure answers
//!
//! The client caches bounded pure answers by the exact typed question and the verified build of the
//! worker. The cache keeps an ordinary rejection of a question and drops an engine failure.

#![forbid(unsafe_code)]
#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]

mod block_stream;
mod document;
mod engine;
mod failure;
mod frames;
mod inputs;
mod memory;
mod pipes;
mod pure_answers;
mod questions;
mod reply;
mod request;
mod supervisor;
mod tables;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use dageist_engine_contract::wire::{CompatibilityDigest, Epoch, Welcome};
use dageist_engine_contract::{EngineError, EnvironmentChange, RequestContext, TimeZonePolicy};
use tokio::sync::{Semaphore, mpsc, watch};

use failure::Failure;
pub use failure::{ProtocolViolation, RetiredGeneration, WorkerFailure};
use frames::FrameLeases;
pub use memory::{MachineMemory, MemoryReading, Reading, WorkerMemory};
use request::{Command, Demand, Response, call};

/// The executable and application-owned configuration for an engine worker.
#[derive(Clone, Debug)]
pub struct WorkerLaunch {
    /// Absolute path to the executable to launch.
    pub executable: PathBuf,
    /// Arguments passed directly to the executable.
    pub arguments: Vec<OsString>,
    /// Absolute path to the application's private spill cache, which the client creates, with
    /// access for its owner only, before it launches the worker.
    pub spill_root: PathBuf,
    /// The changes the host makes to the environment the worker inherits, in order.
    ///
    /// The client makes no change of its own: it names no variable of any engine, so what points
    /// the worker at its spill cache or turns its diagnostics off is the host's to supply. The
    /// policy below is checked against the worker's own when it is welcomed.
    pub environment: Vec<EnvironmentChange>,
    /// Compatibility digest computed by the application's composition root.
    pub compatibility: CompatibilityDigest,
    /// Policy to apply and verify when exchanging authored or runtime dtypes.
    pub time_zone_policy: TimeZonePolicy,
}

/// Identity and features reported by a successfully negotiated worker.
#[derive(Clone, Debug)]
pub struct WorkerReadiness {
    /// Generation owned by this running worker.
    pub epoch: Epoch,
    /// Version, compatibility and capabilities verified at startup.
    pub welcome: Welcome,
}

/// Blocking access to one supervised worker.
///
/// The worker starts on demand. Calls share a bounded queue and the supervisor
/// reaps a failed worker before admitting work to its replacement.
#[derive(Debug)]
pub struct EngineClient {
    commands: mpsc::Sender<Command>,
    /// Where the question of the worker's memory goes, apart from the calls: it is not one of
    /// them, and so it neither takes one of their slots nor waits in their queue.
    probes: mpsc::Sender<Command>,
    frames: Arc<FrameLeases>,
    capacity: Arc<Semaphore>,
    /// The one question of the worker's memory that may be open at a time.
    probe_slot: Arc<Semaphore>,
    shutdown: watch::Sender<bool>,
    retry_attempt: watch::Receiver<Arc<()>>,
    thread: Mutex<Option<JoinHandle<Result<(), Failure>>>>,
    /// The policy the worker was launched under, which the editor's questions are answered under.
    time_zone_policy: TimeZonePolicy,
    meter: memory::Meter,
}

impl EngineClient {
    /// Create the supervisor with the supplied worker configuration.
    /// A failed first handshake stays latched until an explicit retry, if supported.
    ///
    /// # Errors
    ///
    /// Returns a request error for a relative executable or spill path, or an
    /// engine error if the supervisor runtime or thread cannot be created.
    pub fn new(launch: WorkerLaunch) -> Result<Self, EngineError> {
        Self::with_required_capabilities(launch, &[])
    }

    /// Create a supervisor that verifies additional capabilities before accepting Welcome.
    ///
    /// The first failed handshake is retained for ordinary calls. An explicit retry is
    /// required to try a recoverable startup failure again. A successfully welcomed
    /// worker retains the usual automatic replacement behavior.
    ///
    /// # Errors
    ///
    /// Returns a request error for a relative executable or spill path, or an engine error
    /// if the supervisor runtime or thread cannot be created.
    pub fn with_required_capabilities(
        launch: WorkerLaunch,
        required_capabilities: &[dageist_engine_contract::wire::Capability],
    ) -> Result<Self, EngineError> {
        if !launch.executable.is_absolute() || !launch.spill_root.is_absolute() {
            return Err(EngineError::request(
                "engine worker configuration",
                "the executable and spill cache paths must be absolute",
            ));
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| WorkerFailure::Io("create engine supervisor runtime", error))
            .map_err(Failure::from)?;
        let (commands, inbox) = mpsc::channel(request::CALL_CAPACITY);
        let (probes, probe_inbox) = mpsc::channel(request::PROBE_CAPACITY);
        let (shutdown, stop) = watch::channel(false);
        let (attempt, retry_attempt) = watch::channel(Arc::new(()));
        let frames = Arc::new(FrameLeases::new());
        let worker_frames = Arc::clone(&frames);
        let required_capabilities = required_capabilities.to_vec();
        let time_zone_policy = launch.time_zone_policy;
        let thread = std::thread::Builder::new()
            .name("dageist-engine-supervisor".into())
            .spawn(move || {
                runtime.block_on(supervisor::run(
                    launch,
                    inbox,
                    probe_inbox,
                    stop,
                    worker_frames,
                    attempt,
                    &required_capabilities,
                ))
            })
            .map_err(|error| WorkerFailure::Io("start engine supervisor thread", error))
            .map_err(Failure::from)?;
        Ok(Self {
            commands,
            probes,
            frames,
            capacity: Arc::new(Semaphore::new(request::CALL_CAPACITY)),
            probe_slot: Arc::new(Semaphore::new(request::PROBE_CAPACITY)),
            shutdown,
            retry_attempt,
            thread: Mutex::new(Some(thread)),
            time_zone_policy,
            meter: memory::Meter::new(),
        })
    }

    /// Wait for a worker to complete its verified handshake.
    ///
    /// # Errors
    ///
    /// Returns a typed failure if the caller stops waiting, the worker fails to
    /// start, or its handshake is incompatible with the application.
    pub fn readiness(&self, context: &RequestContext) -> Result<WorkerReadiness, EngineError> {
        match call(self, context, || Ok(Demand::Ready))? {
            Response::Ready(ready) => Ok(ready),
            _ => Err(WorkerFailure::Unexpected("readiness response").into()),
        }
    }

    /// Explicitly retries a failed cold handshake or a stopped replacement.
    ///
    /// A ready worker stays in place. A retryable terminal failure gives
    /// this group of callers one replacement attempt.
    ///
    /// # Errors
    ///
    /// Returns a typed request or startup failure if the worker cannot be reached.
    pub fn retry(&self, context: &RequestContext) -> Result<WorkerReadiness, EngineError> {
        let observed = Arc::clone(&self.retry_attempt.borrow());
        match call(self, context, || Ok(Demand::retry(observed, context)))? {
            Response::Ready(ready) => Ok(ready),
            _ => Err(WorkerFailure::Unexpected("readiness response").into()),
        }
    }

    /// Close the worker's input, allow its exit, and reap it.
    ///
    /// # Errors
    ///
    /// Returns an engine error if the supervisor cannot finish cleanup.
    pub fn shutdown(&self) -> Result<(), EngineError> {
        self.shutdown.send_replace(true);
        // A caller that waits for a slot is woken by the closing, and finds the shutdown.
        self.capacity.close();
        let mut thread = self
            .thread
            .lock()
            .map_err(|_| WorkerFailure::Unexpected("supervisor shutdown lock"))?;
        if let Some(thread) = thread.take() {
            thread
                .join()
                .map_err(|_| WorkerFailure::Unexpected("supervisor thread exit"))??;
        }
        Ok(())
    }
}

impl Drop for EngineClient {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
