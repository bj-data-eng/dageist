//! The memory the window shows: what the machine uses, and what the engine worker holds.
//!
//! The view polls this command at a steady interval while it shows the figures, and stops when
//! nothing does. Each answer reads the machine and the worker afresh, so the host keeps no state
//! between two answers. The figures are written here, as strings, so that the view formats none.
//!
//! The reading never waits behind a query: the machine's memory and the worker's size come from
//! the system, and the worker's own count is asked of it as a probe that is answered beside the
//! work. See [the explanation](../../../docs/explanation.md#how-the-memory-is-read).

use std::sync::Arc;

use dageist_engine_client::{EngineClient, MemoryReading, WorkerMemory};
use dageist_engine_contract::Bytes;
use serde::Serialize;

use crate::budget::Work;
use crate::failure::ErrorView;
use crate::figures;
use crate::graph::workspace::Workspace;

/// The memory of the machine and of the engine worker, as the view shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    /// What the machine uses of the memory the application may use.
    machine: MachineView,
    /// The engine worker, while one is running.
    engine: Option<EngineView>,
}

/// The machine's memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineView {
    /// The memory in use, as a size.
    used: String,
    /// The memory the application may use, as a size.
    total: String,
    /// What is in use, in whole percent of the total.
    percent: u8,
}

/// The engine worker's memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineView {
    /// The worker process's size in physical memory, which the system's task manager shows. The
    /// system may not say.
    size: Option<String>,
    /// What the engine counts as its own, which is less than the size while the worker holds
    /// memory it freed and has not given back. It is missing when the worker did not answer
    /// in time, or while an earlier question of its memory has no answer yet.
    counted: Option<String>,
    /// The memory past which the engine stops, where one is set.
    limit: Option<String>,
}

impl MemoryView {
    /// The memory of `reading`, written as strings.
    fn of(reading: &MemoryReading) -> Self {
        let machine = &reading.machine.value;
        Self {
            machine: MachineView {
                used: as_size(machine.used),
                total: as_size(machine.total),
                percent: percent(machine.used, machine.total),
            },
            engine: reading.worker.as_ref().map(EngineView::of),
        }
    }
}

impl EngineView {
    fn of(worker: &WorkerMemory) -> Self {
        Self {
            size: worker.resident.map(|resident| as_size(resident.value)),
            counted: worker
                .engine
                .map(|engine| as_size(engine.value.allocated())),
            limit: worker
                .engine
                .and_then(|engine| engine.value.stop_at())
                .map(as_size),
        }
    }
}

/// `bytes` as a size.
fn as_size(bytes: Bytes) -> String {
    figures::size(usize::try_from(bytes.get()).unwrap_or(usize::MAX))
}

/// `part` of `whole`, in whole percent, rounded down and never above 100. Of a whole of zero, the
/// share is 0.
fn percent(part: Bytes, whole: Bytes) -> u8 {
    if whole.get() == 0 {
        return 0;
    }
    let share = u128::from(part.get()) * 100 / u128::from(whole.get());
    u8::try_from(share.min(100)).unwrap_or(100)
}

/// The memory now, of the machine and of the worker of `worker`.
pub(crate) fn memory_view(worker: &EngineClient) -> MemoryView {
    MemoryView::of(&worker.memory(&Work::Memory.request()))
}

/// The worker to read the memory of.
fn reading_source(workspace: &Workspace) -> Result<&Arc<EngineClient>, ErrorView> {
    workspace
        .worker()
        .ok_or_else(|| ErrorView::new("reading the memory: the workspace has no supervised worker"))
}

/// The view's reading of the memory of the machine and of the engine worker.
pub(crate) fn engine_memory_view(workspace: &Workspace) -> Result<MemoryView, ErrorView> {
    Ok(memory_view(reading_source(workspace)?))
}

#[tauri::command]
pub(crate) async fn engine_memory(
    workspace: tauri::State<'_, Workspace>,
) -> Result<MemoryView, ErrorView> {
    let worker = Arc::clone(reading_source(&workspace)?);
    tauri::async_runtime::spawn_blocking(move || memory_view(&worker))
        .await
        .map_err(|error| ErrorView::new(format!("reading the memory: {error}")))
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use dageist_engine_client::{MachineMemory, Reading};
    use dageist_engine_contract::EngineMemory;
    use serde_json::{Value, json};

    use super::*;

    const GIGABYTE: u64 = 1 << 30;
    const MEGABYTE: u64 = 1 << 20;
    const REFRESH: &str = "DAGEIST_REFRESH_MEMORY";

    fn taken<T>(value: T) -> Reading<T> {
        Reading {
            value,
            taken: SystemTime::UNIX_EPOCH,
        }
    }

    /// A sixteen-gigabyte machine of which nine and a half are used.
    fn machine() -> Reading<MachineMemory> {
        taken(MachineMemory {
            total: Bytes::new(16 * GIGABYTE),
            used: Bytes::new(9 * GIGABYTE + GIGABYTE / 2),
        })
    }

    fn worker(resident: Option<u64>, engine: Option<EngineMemory>) -> MemoryReading {
        MemoryReading {
            machine: machine(),
            worker: Some(WorkerMemory {
                resident: resident.map(|bytes| taken(Bytes::new(bytes))),
                engine: engine.map(taken),
            }),
        }
    }

    /// Readings of a worker that holds a table, of a worker that did not answer at once, of a
    /// worker with no limit and of no worker.
    fn views() -> Value {
        let limit = Some(Bytes::new(12 * GIGABYTE));
        let held = worker(
            Some(1_536 * MEGABYTE),
            Some(EngineMemory::new(Bytes::new(1_200 * MEGABYTE), limit)),
        );
        let busy = worker(Some(2 * GIGABYTE), None);
        let unlimited = worker(
            Some(300 * MEGABYTE),
            Some(EngineMemory::new(Bytes::new(256 * MEGABYTE), None)),
        );
        let stopped = MemoryReading {
            machine: machine(),
            worker: None,
        };
        let view = |reading: &MemoryReading| {
            serde_json::to_value(MemoryView::of(reading)).expect("a view serializes")
        };
        json!({
            "holding": view(&held),
            "busy": view(&busy),
            "unlimited": view(&unlimited),
            "stopped": view(&stopped),
        })
    }

    #[test]
    fn the_memory_is_written_as_strings_with_the_machines_share_in_integer_percent() {
        let views = views();
        assert_eq!(
            views["holding"],
            json!({
                "machine": { "used": "9.5 GB", "total": "16.0 GB", "percent": 59 },
                "engine": { "size": "1.5 GB", "counted": "1.2 GB", "limit": "12.0 GB" },
            })
        );
    }

    #[test]
    fn a_worker_that_did_not_answer_has_a_size_and_no_count_or_limit() {
        assert_eq!(
            views()["busy"]["engine"],
            json!({ "size": "2.0 GB", "counted": null, "limit": null })
        );
    }

    #[test]
    fn a_worker_with_no_limit_is_shown_with_none() {
        assert_eq!(
            views()["unlimited"]["engine"],
            json!({ "size": "300.0 MB", "counted": "256.0 MB", "limit": null })
        );
    }

    #[test]
    fn with_no_worker_running_the_view_holds_the_machine_alone() {
        assert_eq!(views()["stopped"]["engine"], Value::Null);
    }

    #[test]
    fn a_share_is_rounded_down_and_never_above_a_hundred_or_below_zero() {
        let whole = Bytes::new(3);
        assert_eq!(percent(Bytes::new(1), whole), 33);
        assert_eq!(percent(Bytes::new(3), whole), 100);
        assert_eq!(percent(Bytes::new(7), whole), 100);
        assert_eq!(percent(Bytes::new(5), Bytes::new(0)), 0);
        assert_eq!(percent(Bytes::new(u64::MAX), Bytes::new(1)), 100);
    }

    #[test]
    fn the_snapshot_is_what_the_host_reports() {
        crate::snapshot::check(
            "memory.json",
            &views(),
            REFRESH,
            "cargo test --offline --locked -p dageist-tauri \
             memory::tests::the_snapshot_is_what_the_host_reports",
        );
    }
}
