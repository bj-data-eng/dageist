//! Selects the stock subprocess for both host jobs.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure, WorkerLaunch, WorkerReadiness};
use dageist_engine_contract::wire::Capability;
use dageist_engine_contract::{EngineError, RequestContext, time_zone_policy};

use crate::graph::Workspace;
use crate::sample_table::ErrorView;

pub(crate) fn stock_launch(cache: &Path) -> Result<WorkerLaunch, EngineError> {
    #[cfg(not(feature = "embedded-polars"))]
    let configured = std::env::var_os("DAGEIST_POLARS_ENGINE");
    #[cfg(feature = "embedded-polars")]
    let configured = None;
    stock_launch_with(cache, configured)
}

fn stock_launch_with(
    cache: &Path,
    configured: Option<OsString>,
) -> Result<WorkerLaunch, EngineError> {
    let executable = development_worker(configured, std::env::current_exe)?;
    Ok(WorkerLaunch {
        executable,
        arguments: Vec::new(),
        spill_root: cache.join("engine-spill"),
        compatibility: dageist_catalog::compatibility_digest(),
        time_zone_policy: time_zone_policy(),
    })
}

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
    let host = current_exe()
        .map_err(|error| EngineError::io("find the running host executable", error))?;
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

fn measure_worker(host: &Path) -> Option<PathBuf> {
    let target = host.parent()?.parent()?;
    Some(target.join("measure").join(format!(
        "dageist-polars-engine{}",
        std::env::consts::EXE_SUFFIX,
    )))
}

pub(crate) fn start_worker(launch: WorkerLaunch) -> Result<Arc<EngineClient>, EngineError> {
    let client = EngineClient::new(launch)?;
    require_host_capabilities(&client.readiness(&startup_context())?)?;
    Ok(Arc::new(client))
}

fn startup_context() -> RequestContext {
    RequestContext::new(Some(Instant::now() + Duration::from_secs(5)))
}

fn require_host_capabilities(ready: &WorkerReadiness) -> Result<(), EngineError> {
    for (capability, missing) in [
        (Capability::Questions, WorkerFailure::QuestionsUnavailable),
        (Capability::Frames, WorkerFailure::FramesUnavailable),
        (Capability::Tables, WorkerFailure::TablesUnavailable),
        (Capability::Documents, WorkerFailure::DocumentsUnavailable),
    ] {
        if !ready.welcome.capabilities.contains(&capability) {
            return Err(WorkerFailure::Correlated {
                epoch: ready.epoch,
                request: None,
                cause: Arc::new(missing),
            }
            .into());
        }
    }
    Ok(())
}

pub(crate) fn retry_engine_view(worker: &EngineClient) -> Result<(), ErrorView> {
    worker
        .retry(&startup_context())
        .and_then(|ready| require_host_capabilities(&ready))
        .map_err(|error| ErrorView::from(error).with_context("retrying the engine"))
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
        let launch = stock_launch(&std::env::temp_dir()).expect("the release stock launch");
        assert_eq!(launch.executable, std::env::current_exe().unwrap());
        assert_eq!(launch.arguments, ["engine", "polars"].map(OsString::from));
    }

    #[cfg(not(feature = "embedded-polars"))]
    #[test]
    fn the_development_host_launches_the_external_stock_worker() {
        let launch = stock_launch(&std::env::temp_dir());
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
    fn the_stock_launch_adopts_the_process_time_zone_policy() {
        let expected = if std::env::var("POLARS_IGNORE_TIMEZONE_PARSE_ERROR").as_deref() == Ok("1")
        {
            TimeZonePolicy::Bypass
        } else {
            TimeZonePolicy::Validate
        };
        let launch = stock_launch_with(&std::env::temp_dir(), None)
            .expect("the test executable has a profile ancestor");
        assert_eq!(launch.time_zone_policy, expected);
    }
}
