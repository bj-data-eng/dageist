//! The tests' side of the harness: fixture directories, launches and the checks they share.

use dageist_engine_contract::EnvironmentChange;
use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure, WorkerLaunch, WorkerReadiness};
use dageist_engine_contract::polars::{LocalPolarsQuestions, QueryError};
use dageist_engine_contract::wire::{Epoch, FrameKind};
use dageist_engine_contract::{EngineError, FileFormat, Frame, RequestContext, TimeZonePolicy};

use crate::scenarios::*;

/// The controlled worker binary Cargo builds beside these tests.
const WORKER: &str = env!("CARGO_BIN_EXE_dageist-engine-client-controlled-worker");

pub(crate) const STDERR_LIMIT: usize = 64 * 1024;

pub(crate) struct LaunchRecord {
    pub(crate) epoch: Epoch,
    #[cfg(unix)]
    pub(crate) pid: u32,
}

pub(crate) struct Fixture(pub(crate) PathBuf);

impl Fixture {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("dageist-worker-{}-{number}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create worker fixture: {error}"),
            }
        }
    }

    pub(crate) fn client(&self, scenario: &str, time_zone_policy: TimeZonePolicy) -> EngineClient {
        EngineClient::new(self.launch(scenario, time_zone_policy)).expect("create client")
    }

    pub(crate) fn launch(&self, scenario: &str, time_zone_policy: TimeZonePolicy) -> WorkerLaunch {
        self.launch_changing(scenario, time_zone_policy, Vec::new())
    }

    /// A launch whose host changes the worker's environment as `environment` lists.
    pub(crate) fn launch_changing(
        &self,
        scenario: &str,
        time_zone_policy: TimeZonePolicy,
        environment: Vec<EnvironmentChange>,
    ) -> WorkerLaunch {
        WorkerLaunch {
            executable: PathBuf::from(WORKER),
            arguments: vec![OsString::from(scenario), self.0.as_os_str().to_owned()],
            environment,
            spill_root: self.0.join("spill"),
            compatibility: COMPATIBILITY,
            time_zone_policy,
        }
    }

    pub(crate) fn launches(&self) -> Vec<LaunchRecord> {
        fs::read_to_string(self.0.join("launches"))
            .expect("worker launch records")
            .lines()
            .map(|line| {
                let (epoch, _pid) = line.split_once(' ').expect("worker epoch and pid");
                LaunchRecord {
                    epoch: Epoch::new(epoch.parse().expect("numeric epoch"))
                        .expect("nonzero epoch"),
                    #[cfg(unix)]
                    pid: _pid.parse().expect("worker pid"),
                }
            })
            .collect()
    }

    pub(crate) fn wait_for_request(&self, epoch: Epoch) {
        wait_for_path(&epoch_marker(&self.0, "request", epoch));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn context(budget: Duration) -> RequestContext {
    RequestContext::new(Instant::now() + budget)
}

pub(crate) fn ready(client: &EngineClient) -> WorkerReadiness {
    client
        .readiness(&context(CALL_BUDGET))
        .expect("worker readiness")
}

pub(crate) fn parse_date(client: &EngineClient, string: &str) -> String {
    client
        .parse_date(&context(CALL_BUDGET), string)
        .expect("date reply")
}

pub(crate) fn question_failure<E: std::fmt::Debug, T: std::fmt::Debug>(
    result: Result<T, QueryError<E>>,
) -> EngineError {
    let Err(QueryError::Engine(error)) = result else {
        panic!("expected an operational failure, got {result:?}");
    };
    error
}

pub(crate) fn question_rejection<E: std::fmt::Debug, T: std::fmt::Debug>(
    result: Result<T, QueryError<E>>,
) -> E {
    let Err(QueryError::Rejected(error)) = result else {
        panic!("expected a rejection, got {result:?}");
    };
    error
}

pub(crate) fn worker_failure(error: &EngineError) -> &WorkerFailure {
    let source = error.source().expect("worker error source");
    source
        .downcast_ref::<WorkerFailure>()
        .or_else(|| source.downcast_ref::<Arc<WorkerFailure>>().map(Arc::as_ref))
        .expect("typed worker failure")
}

pub(crate) fn large_string() -> String {
    let mut string = "x".repeat(FrameKind::Control.payload_limit());
    string.push_str(" end of controlled streamed text");
    string
}

pub(crate) fn assert_stale_handle(error: &EngineError, epoch: Epoch, kind: &str) {
    assert!(
        error.source().is_some(),
        "stale {kind} must carry the retired worker epoch: {error:?}"
    );
    let failure = worker_failure(error);
    assert_eq!(failure.retired_epoch(), Some(epoch));
    assert_eq!(failure.correlation(), Some((epoch, None)));
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::GenerationRetired
    ));
}

pub(crate) fn scan_fixture(client: &EngineClient) -> Frame {
    client
        .scan(
            &context(CALL_BUDGET),
            Path::new(FRAME_PATH),
            FileFormat::Parquet,
        )
        .unwrap()
}

pub(crate) fn wait_for_worker_exit(fixture: &Fixture, epoch: Epoch) {
    let lease = worker_lease(fixture, epoch);
    let deadline = Instant::now() + MARKER_BUDGET;
    while !lease_is_free(&lease) {
        assert!(
            Instant::now() < deadline,
            "worker did not release epoch {epoch:?}"
        );
        thread::park_timeout(Duration::from_millis(5));
    }
}

pub(crate) fn check_replacement(fixture: &Fixture, client: &EngineClient, original: Epoch) {
    let replacement = ready_after_retirement(client);
    assert_ne!(replacement.epoch, original);
    assert_eq!(
        parse_date(client, "healthy replacement"),
        "1:healthy replacement"
    );
    let launches = fixture.launches();
    assert_eq!(launches.len(), 2);
    assert_eq!(launches[0].epoch, original);
    assert_eq!(launches[1].epoch, replacement.epoch);
    assert_exited(fixture, &launches[0]);
    client.shutdown().unwrap();
    assert_exited(fixture, &launches[1]);
}

pub(crate) fn ready_after_retirement(client: &EngineClient) -> WorkerReadiness {
    let request = context(CALL_BUDGET);
    // A call can finish while the supervisor is still failing queued work from its epoch.
    loop {
        match client.readiness(&request) {
            Ok(replacement) => return replacement,
            Err(error)
                if matches!(
                    worker_failure(&error).underlying(),
                    WorkerFailure::GenerationRetired
                ) => {}
            Err(error) => panic!("restarting worker: {error}"),
        }
    }
}

/// Probes the lease a worker holds until it exits, and gives it straight back.
///
/// Tests run in parallel in one process, and a child that another test forks inherits an open
/// lease until it execs; dropping the file would then leave the lock held, so it is released
/// explicitly.
pub(crate) fn lease_is_free(lease: &File) -> bool {
    if lease.try_lock().is_err() {
        return false;
    }
    lease.unlock().expect("release the probed worker lease");
    true
}

pub(crate) fn assert_exited(fixture: &Fixture, launch: &LaunchRecord) {
    let lease = worker_lease(fixture, launch.epoch);
    assert!(lease_is_free(&lease), "worker exited and dropped its lease");
    #[cfg(unix)]
    {
        let pid = launch.pid;
        let output = process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .expect("inspect the former child process");
        assert!(
            output.stderr.is_empty() && output.stdout.is_empty(),
            "worker {pid} is still present"
        );
    }
}

pub(crate) fn worker_lease(fixture: &Fixture, epoch: Epoch) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(epoch_marker(&fixture.0, "lease", epoch))
        .expect("worker lease path")
}
