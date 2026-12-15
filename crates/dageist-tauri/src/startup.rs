//! Selects the engine subprocess for both host jobs and enters embedded worker mode.

use dageist_engine_contract::polars::worker_environment;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::wire::Capability;
use dageist_engine_contract::{
    EngineError, EngineSettings, MachinePercent, RequestContext, TimeZonePolicy,
};

use crate::budget::Work;
use crate::failure::{ErrorKind, ErrorView};
use crate::graph::workspace::Workspace;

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

/// The share of the machine's memory the streaming engine spills to disk to stay within.
///
/// Polars' own default is 80 percent, which suits a process that has the machine to itself. The
/// engine here shares it with the window, the rest of the system and the files it caches, so it
/// starts to spill once it holds half. It is under [`MEMORY_STOP_SHARE`], so that a query the
/// engine can keep within its budget by spilling is never the one that is stopped.
const SPILL_BUDGET_SHARE: MachinePercent = percent(50);

/// The share of the machine's memory the worker stops at, where a query has run past anything
/// spilling can hold and would take the machine with it.
///
/// A quarter of the machine is left to the window, the system and the cache of its files, which is
/// room to keep working after the stop. The 25 points between the budget and the stop are what the
/// in-memory engine may allocate that spilling does not bound. Polars counts what the worker
/// allocates to within a few megabytes for each thread, which is small beside either.
const MEMORY_STOP_SHARE: MachinePercent = percent(75);

/// `percent` percent of the machine's memory, checked as the program is built.
const fn percent(percent: u8) -> MachinePercent {
    match MachinePercent::new(percent) {
        Ok(share) => share,
        Err(_) => panic!("a share of the machine's memory is from 1 to 100 percent"),
    }
}

/// The resources the host gives its engine worker, chosen once, at its start, for the window and
/// the bridge alike: the worker's own default number of threads, a budget past which the engine
/// spills to disk and a memory past which the worker stops.
///
/// The stop is what keeps a query that runs away from taking the machine: the worker ends, the
/// view says the engine ran out of memory, and Retry starts it again.
pub(crate) fn engine_settings() -> EngineSettings {
    EngineSettings::new()
        .with_spill_budget(SPILL_BUDGET_SHARE)
        .with_memory_stop(MEMORY_STOP_SHARE)
}

/// The launch of the stock worker under `policy`, the time zone policy the host chose once, at
/// its start, and `settings`, the resources it chose with it. The worker is held to the policy
/// when it is welcomed, and the editor's questions are answered under it by the engine the
/// launch makes, so that both resolve time zones alike.
pub(crate) fn stock_launch(
    cache: &Path,
    policy: TimeZonePolicy,
    settings: &EngineSettings,
) -> Result<WorkerLaunch, EngineError> {
    #[cfg(feature = "embedded-polars")]
    {
        let executable = std::env::current_exe().map_err(host_executable_error)?;
        Ok(worker_launch(
            cache,
            executable,
            WORKER_ARGUMENTS.map(OsString::from).into(),
            policy,
            settings,
        ))
    }
    #[cfg(not(feature = "embedded-polars"))]
    {
        stock_launch_with(
            cache,
            std::env::var_os(DEVELOPMENT_WORKER_OVERRIDE),
            policy,
            settings,
        )
    }
}

#[cfg(any(test, not(feature = "embedded-polars")))]
fn stock_launch_with(
    cache: &Path,
    configured: Option<OsString>,
    policy: TimeZonePolicy,
    settings: &EngineSettings,
) -> Result<WorkerLaunch, EngineError> {
    let executable = development_worker(configured, std::env::current_exe)?;
    Ok(worker_launch(
        cache,
        executable,
        Vec::new(),
        policy,
        settings,
    ))
}

fn worker_launch(
    cache: &Path,
    executable: PathBuf,
    arguments: Vec<OsString>,
    policy: TimeZonePolicy,
    settings: &EngineSettings,
) -> WorkerLaunch {
    let spill_root = cache.join("engine-spill");
    WorkerLaunch {
        executable,
        arguments,
        environment: worker_environment(&spill_root, policy, settings),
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
        view.with_context("engine restart failed")
    })
}

#[tauri::command]
pub(crate) async fn retry_engine(workspace: tauri::State<'_, Workspace>) -> Result<(), ErrorView> {
    let worker = Arc::clone(workspace.supervised_engine()?);
    tauri::async_runtime::spawn_blocking(move || retry_engine_view(&worker))
        .await
        .map_err(|error| ErrorView::new(format!("engine restart failed: {error}")))?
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
            message.starts_with("engine restart failed: ") && message.contains("deadline exceeded"),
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
        let launch = stock_launch(
            &std::env::temp_dir(),
            TimeZonePolicy::Validate,
            &engine_settings(),
        )
        .expect("the release stock launch");
        assert_eq!(launch.executable, std::env::current_exe().unwrap());
        assert_eq!(launch.arguments, ["engine", "polars"].map(OsString::from));
    }

    #[cfg(not(feature = "embedded-polars"))]
    #[test]
    fn the_development_host_launches_the_external_stock_worker() {
        let launch = stock_launch(
            &std::env::temp_dir(),
            TimeZonePolicy::Validate,
            &engine_settings(),
        );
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
    fn the_host_stops_a_worker_at_three_quarters_of_the_machine_above_its_spill_budget() {
        use dageist_engine_contract::MemoryAmount;

        let settings = engine_settings();
        let Some(MemoryAmount::Share(stop)) = settings.memory_stop() else {
            panic!("the host stops its worker at a share of the machine's memory");
        };
        let Some(MemoryAmount::Share(budget)) = settings.spill_budget() else {
            panic!("the host sets the engine's spill budget as a share of the machine's memory");
        };
        assert_eq!(stop.get(), 75);
        // A query the engine can keep within its budget by spilling is never stopped for it.
        assert!(budget.get() < stop.get());
        // The worker keeps the number of threads Polars chooses for the machine.
        assert!(settings.threads().is_none());
    }

    #[test]
    fn the_stock_launch_carries_the_policy_the_host_chose_and_its_worker_environment() {
        for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
            let settings = engine_settings();
            let launch = stock_launch_with(&std::env::temp_dir(), None, policy, &settings)
                .expect("the test executable has a profile ancestor");
            assert_eq!(launch.time_zone_policy, policy);
            // The window and the bridge start the worker through this launch, so the environment
            // it carries is the one the worker sees: the spill cache, no diagnostics and the
            // policy's bypass.
            assert_eq!(
                launch.environment,
                worker_environment(&launch.spill_root, policy, &settings)
            );
            assert!(!launch.environment.is_empty());
        }
    }
}
