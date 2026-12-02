//! Selects the engine subprocess for both host jobs and enters embedded worker mode.

use dageist_engine_contract::polars::worker_environment;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::wire::Capability;
use dageist_engine_contract::{EngineError, RequestContext, TimeZonePolicy};

use crate::budget::Work;
use crate::graph::Workspace;
use crate::sample_table::{ErrorKind, ErrorView};

const WORKER_ARGUMENTS: [&str; 2] = ["engine", "polars"];
#[cfg(not(feature = "embedded-polars"))]
const DEVELOPMENT_WORKER_OVERRIDE: &str = "DAGEIST_POLARS_ENGINE";

pub(crate) fn is_worker_invocation(arguments: &[OsString]) -> bool {
    arguments
        .iter()
        .map(OsString::as_os_str)
        .eq(WORKER_ARGUMENTS.map(OsStr::new))
}

pub(crate) fn run_worker_mode() -> ExitCode {
    #[cfg(feature = "embedded-polars")]
    {
        dageist_polars::run_engine_worker()
    }
    #[cfg(not(feature = "embedded-polars"))]
    {
        let configured = std::env::var_os(DEVELOPMENT_WORKER_OVERRIDE);
        match development_worker(configured, std::env::current_exe) {
            Ok(executable) => eprintln!(
                "dageist: this build uses a separate engine worker at {}",
                executable.display()
            ),
            Err(error) => eprintln!("dageist: {error}"),
        }
        eprintln!("dageist: set {DEVELOPMENT_WORKER_OVERRIDE} to an absolute worker path");
        ExitCode::FAILURE
    }
}

/// The launch of the stock worker under `policy`, the time zone policy the host chose once, at
/// its start. The worker is held to it when it is welcomed, and the editor's questions are
/// answered under it by the engine the launch makes, so that both resolve time zones alike.
pub(crate) fn stock_launch(
    cache: &Path,
    policy: TimeZonePolicy,
) -> Result<WorkerLaunch, EngineError> {
    #[cfg(feature = "embedded-polars")]
    {
        let executable = std::env::current_exe().map_err(host_executable_error)?;
        Ok(worker_launch(
            cache,
            executable,
            WORKER_ARGUMENTS.map(OsString::from).into(),
            policy,
        ))
    }
    #[cfg(not(feature = "embedded-polars"))]
    {
        stock_launch_with(cache, std::env::var_os(DEVELOPMENT_WORKER_OVERRIDE), policy)
    }
}

#[cfg(any(test, not(feature = "embedded-polars")))]
fn stock_launch_with(
    cache: &Path,
    configured: Option<OsString>,
    policy: TimeZonePolicy,
) -> Result<WorkerLaunch, EngineError> {
    let executable = development_worker(configured, std::env::current_exe)?;
    Ok(worker_launch(cache, executable, Vec::new(), policy))
}

fn worker_launch(
    cache: &Path,
    executable: PathBuf,
    arguments: Vec<OsString>,
    policy: TimeZonePolicy,
) -> WorkerLaunch {
    let spill_root = cache.join("engine-spill");
    WorkerLaunch {
        executable,
        arguments,
        environment: worker_environment(&spill_root, policy),
        spill_root,
        compatibility: dageist_catalog::compatibility_digest(),
        time_zone_policy: policy,
    }
}

fn host_executable_error(error: io::Error) -> EngineError {
    EngineError::io("find the running host executable", error)
}

#[cfg(any(test, not(feature = "embedded-polars")))]
fn development_worker(
    configured: Option<OsString>,
    current_exe: impl FnOnce() -> io::Result<PathBuf>,
) -> Result<PathBuf, EngineError> {
    if let Some(configured) = configured {
        let path = PathBuf::from(configured);
        return if path.is_absolute() {
            Ok(path)
        } else {
            Err(EngineError::request(
                "find the stock engine worker",
                "DAGEIST_POLARS_ENGINE must be an absolute path",
            ))
        };
    }
    let host = current_exe().map_err(host_executable_error)?;
    measure_worker(&host).ok_or_else(|| {
        EngineError::request(
            "find the stock engine worker",
            format!(
                "{} has no measure profile beside its host profile",
                host.display()
            ),
        )
    })
}

#[cfg(any(test, not(feature = "embedded-polars")))]
fn measure_worker(host: &Path) -> Option<PathBuf> {
    let target = host.parent()?.parent()?;
    Some(target.join("measure").join(format!(
        "dageist-polars-engine{}",
        std::env::consts::EXE_SUFFIX,
    )))
}

pub(crate) fn supervise_worker(launch: WorkerLaunch) -> Result<Arc<EngineClient>, EngineError> {
    EngineClient::with_required_capabilities(
        launch,
        &[
            Capability::Questions,
            Capability::Frames,
            Capability::Tables,
            Capability::Documents,
        ],
    )
    .map(Arc::new)
}

fn startup_context() -> RequestContext {
    Work::Startup.request()
}

pub(crate) fn retry_engine_view(worker: &EngineClient) -> Result<(), ErrorView> {
    retry_engine_within(worker, &startup_context())
}

fn retry_engine_within(worker: &EngineClient, context: &RequestContext) -> Result<(), ErrorView> {
    worker.retry(context).map(drop).map_err(|error| {
        // An engine that did not come up in time has stopped, and asking again can start it.
        let view = if error.is_deadline_exceeded() {
            ErrorView::of(ErrorKind::EngineStopped, error.to_string())
        } else {
            ErrorView::from(error)
        };
        view.with_context("retrying the engine")
    })
}

#[tauri::command]
pub(crate) async fn retry_engine(workspace: tauri::State<'_, Workspace>) -> Result<(), ErrorView> {
    let worker = Arc::clone(workspace.supervised_engine()?);
    tauri::async_runtime::spawn_blocking(move || retry_engine_view(&worker))
        .await
        .map_err(|error| ErrorView::new(format!("retrying the engine: {error}")))?
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::TimeZonePolicy;

    use super::*;

    /// A worker that reads what it is sent and never answers, so that nothing but the caller's
    /// deadline ends a start.
    #[cfg(unix)]
    fn silent_worker(cache: &Path) -> EngineClient {
        EngineClient::new(WorkerLaunch {
            executable: PathBuf::from("/bin/sh"),
            arguments: vec!["-c".into(), "cat > /dev/null".into()],
            environment: Vec::new(),
            spill_root: cache.join("spill"),
            compatibility: dageist_catalog::compatibility_digest(),
            time_zone_policy: TimeZonePolicy::Validate,
        })
        .expect("a supervisor for the silent worker")
    }

    /// A folder the test owns, removed when the test ends, however it ends.
    #[cfg(unix)]
    struct RemovedOnDrop(PathBuf);

    #[cfg(unix)]
    impl Drop for RemovedOnDrop {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_retry_that_runs_out_of_time_is_a_stopped_engine_the_view_can_retry() {
        let cache = RemovedOnDrop(
            std::env::temp_dir().join(format!("dageist-retry-{}", std::process::id())),
        );
        let worker = silent_worker(&cache.0);
        let context = RequestContext::within(std::time::Duration::from_millis(300));

        let error = retry_engine_within(&worker, &context).expect_err("the worker never answers");

        let seen = serde_json::to_value(&error).expect("an error view");
        assert_eq!(seen["kind"], "engineStopped");
        let message = seen["message"].as_str().expect("the words");
        assert!(
            message.starts_with("retrying the engine: ") && message.contains("deadline exceeded"),
            "{message}"
        );
        worker.shutdown().expect("the silent worker is reaped");
    }

    #[test]
    fn the_unbundled_host_selects_the_measure_peer() {
        let target = std::env::temp_dir().join("custom-target");
        let host = target
            .join("debug")
            .join(format!("dageist{}", std::env::consts::EXE_SUFFIX,));
        let worker = target.join("measure").join(format!(
            "dageist-polars-engine{}",
            std::env::consts::EXE_SUFFIX,
        ));
        assert_eq!(measure_worker(&host), Some(worker));
    }

    #[test]
    fn an_absolute_development_worker_overrides_the_measure_peer() {
        let configured = std::env::temp_dir().join("explicit-worker");
        let chosen = development_worker(Some(configured.clone().into_os_string()), || {
            Err(io::Error::other("the host path is unavailable"))
        })
        .expect("the configured worker does not require the host path");
        assert_eq!(chosen, configured);
    }

    #[test]
    fn a_relative_or_empty_development_worker_does_not_select_the_measure_peer() {
        let host = std::env::temp_dir().join("target/debug/dageist");
        for configured in ["relative-worker", ""] {
            let rejected = development_worker(Some(configured.into()), || Ok(host.clone()))
                .expect_err("a configured worker path must be absolute");
            assert!(rejected.is_invalid_request());
            assert!(rejected.to_string().contains("DAGEIST_POLARS_ENGINE"));
        }
    }

    #[cfg(feature = "embedded-polars")]
    #[test]
    fn the_release_host_launches_itself_as_the_stock_worker() {
        let launch = stock_launch(&std::env::temp_dir(), TimeZonePolicy::Validate)
            .expect("the release stock launch");
        assert_eq!(launch.executable, std::env::current_exe().unwrap());
        assert_eq!(launch.arguments, ["engine", "polars"].map(OsString::from));
    }

    #[cfg(not(feature = "embedded-polars"))]
    #[test]
    fn the_development_host_launches_the_external_stock_worker() {
        let launch = stock_launch(&std::env::temp_dir(), TimeZonePolicy::Validate);
        let expected = match std::env::var_os("DAGEIST_POLARS_ENGINE").map(PathBuf::from) {
            Some(path) if path.is_absolute() => path,
            Some(_) => {
                assert!(
                    launch
                        .expect_err("a relative override is invalid")
                        .is_invalid_request()
                );
                return;
            }
            None => std::env::current_exe()
                .unwrap()
                .ancestors()
                .nth(2)
                .unwrap()
                .join("measure")
                .join(format!(
                    "dageist-polars-engine{}",
                    std::env::consts::EXE_SUFFIX
                )),
        };
        let launch = launch.expect("the development stock launch");
        assert_eq!(launch.executable, expected);
        assert!(launch.arguments.is_empty());
    }

    #[test]
    fn the_stock_launch_carries_the_policy_the_host_chose_and_its_worker_environment() {
        for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
            let launch = stock_launch_with(&std::env::temp_dir(), None, policy)
                .expect("the test executable has a profile ancestor");
            assert_eq!(launch.time_zone_policy, policy);
            // The window and the bridge start the worker through this launch, so the environment
            // it carries is the one the worker sees: the spill cache, no diagnostics and the
            // policy's bypass.
            assert_eq!(
                launch.environment,
                worker_environment(&launch.spill_root, policy)
            );
            assert!(!launch.environment.is_empty());
        }
    }
}
