//! What the host's tests share: reading the frame a block of a table travels in.
//!
//! A block is a frame: four bytes that say how long its header is (big-endian),
//! the header as JSON, and then the block's Arrow IPC stream to the end. The
//! reader here is written from that description, not from the code that writes
//! a frame.

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::TimeZonePolicy;
use serde_json::Value;

/// A supervised engine launched under `policy`, as the host launches its worker. Its worker is
/// started on demand and no test here asks it for anything, so it reports the policy it was
/// launched under and is never started.
pub(crate) fn engine_under(policy: TimeZonePolicy) -> EngineClient {
    EngineClient::new(WorkerLaunch {
        executable: std::path::PathBuf::from("/nonexistent/dageist-engine"),
        arguments: Vec::new(),
        environment: Vec::new(),
        spill_root: std::env::temp_dir().join("dageist-engine-under-policy"),
        compatibility: dageist_catalog::compatibility_digest(),
        time_zone_policy: policy,
    })
    .expect("a supervisor that has started no worker")
}

/// Splits the frame `bytes` into its header and its Arrow bytes.
///
/// # Panics
///
/// When `bytes` is not a frame.
pub(crate) fn split_block(bytes: &[u8]) -> (Value, &[u8]) {
    let length = bytes
        .first_chunk::<4>()
        .map(|length| u32::from_be_bytes(*length))
        .expect("a frame starts with the length of its header");
    let length = usize::try_from(length).expect("a length fits in memory");
    let header = bytes.get(4..4 + length).unwrap_or_else(|| {
        panic!(
            "not a frame: its header is {length} bytes of {}",
            bytes.len()
        )
    });
    let header = serde_json::from_slice(header).expect("a frame's header is JSON");
    (header, &bytes[4 + length..])
}

/// The adapter that owns native handles shared by the host's fixtures.
pub(crate) fn fixture_engine() -> &'static std::sync::Arc<dageist_polars::InProcessEngine> {
    use std::sync::{Arc, LazyLock};

    static ENGINE: LazyLock<Arc<dageist_polars::InProcessEngine>> =
        LazyLock::new(|| Arc::new(dageist_polars::InProcessEngine::new()));
    &ENGINE
}
