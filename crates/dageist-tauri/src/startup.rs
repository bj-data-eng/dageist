//! Selects the stock subprocess for both host jobs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure, WorkerLaunch};
use dageist_engine_contract::wire::Capability;
use dageist_engine_contract::{EngineError, RequestContext, time_zone_policy};

pub(crate) fn stock_launch(cache: &Path) -> Result<WorkerLaunch, EngineError> {
    let host = std::env::current_exe()
        .map_err(|error| EngineError::io("find the running host executable", error))?;
    let executable = measure_worker(&host).ok_or_else(|| {
        EngineError::request(
            "find the stock engine worker",
            format!(
                "{} has no measure profile beside its host profile",
                host.display()
            ),
        )
    })?;
    Ok(WorkerLaunch {
        executable,
        arguments: Vec::new(),
        spill_root: cache.join("engine-spill"),
        compatibility: dageist_catalog::compatibility_digest(),
        time_zone_policy: time_zone_policy(),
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
    let context = RequestContext::new(Some(Instant::now() + Duration::from_secs(5)));
    let ready = client.readiness(&context)?;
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
    Ok(Arc::new(client))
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
    fn the_stock_launch_adopts_the_process_time_zone_policy() {
        let expected = if std::env::var("POLARS_IGNORE_TIMEZONE_PARSE_ERROR").as_deref() == Ok("1")
        {
            TimeZonePolicy::Bypass
        } else {
            TimeZonePolicy::Validate
        };
        let launch = stock_launch(&std::env::temp_dir())
            .expect("the test executable has a profile ancestor");
        assert_eq!(launch.time_zone_policy, expected);
    }
}
