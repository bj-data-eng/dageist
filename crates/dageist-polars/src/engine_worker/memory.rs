//! What the worker says of its own memory when it is asked.

use dageist_engine_contract::{Bytes, EngineMemory};

/// The bytes Polars' allocator counts as allocated in this process, and the bytes past which the
/// worker ends, where it was launched with such a limit.
///
/// The count is read from one shared total, so reading it waits for nothing the native work does.
/// It is the allocator's estimate, which is off by the drift each thread keeps before it adds its
/// allocations to the total.
pub(super) fn report() -> EngineMemory {
    // The limit is read from the environment when Polars' configuration is first touched. A worker
    // asked before it has run anything has not touched it yet, and would answer that it has no
    // limit.
    polars_config::config();
    let stop = polars_config::get_oomkill_threshold_bytes();
    EngineMemory::new(
        Bytes::new(polars_ooc::estimate_memory_usage()),
        (stop != u64::MAX).then_some(Bytes::new(stop)),
    )
}
