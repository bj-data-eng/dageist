//! What the host's tests share: reading the frame a block of a table travels in.
//!
//! A block is a frame: four bytes that say how long its header is (big-endian),
//! the header as JSON, and then the block's Arrow IPC stream to the end. The
//! reader here is written from that description, not from the code that writes
//! a frame.

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::TimeZonePolicy;
use serde_json::Value;

/// The origin of the application's local page for a mock IPC request.
pub(crate) fn invoke_origin() -> tauri::Url {
    let origin = if cfg!(any(windows, target_os = "android")) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    origin.parse().expect("the application origin is a URL")
}

/// A supervised engine launched under `policy`, as the host launches its worker. Its worker is
/// started on demand and no test here asks it for anything, so it reports the policy it was
/// launched under and is never started.
pub(crate) fn engine_under(policy: TimeZonePolicy) -> EngineClient {
    let scratch = std::env::temp_dir().join("dageist-engine-under-policy");
    EngineClient::new(WorkerLaunch {
        executable: scratch.join("unlaunched-worker"),
        arguments: Vec::new(),
        environment: Vec::new(),
        spill_root: scratch,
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

/// Runs the test `name` of this executable again, with `peer` set in its environment, in a process
/// whose Tauri runtime has one executor worker, and fails unless it passes within `limit`.
///
/// Tauri's runtime is global to a process, so the test that holds a worker busy runs in a process
/// of its own, where no other test can have started the runtime first.
///
/// # Panics
///
/// When the process fails or is still running after `limit`.
pub(crate) fn in_a_single_executor_process(name: &str, peer: &str, limit: std::time::Duration) {
    in_a_test_process(name, limit, |command| {
        command.env(peer, "1").env("TOKIO_WORKER_THREADS", "1");
    });
}

/// Repeats the named test in a child with its own environment and bounds its lifetime.
pub(crate) fn in_a_test_process(
    name: &str,
    limit: std::time::Duration,
    configure: impl FnOnce(&mut std::process::Command),
) {
    use std::process::{Command, Stdio};
    use std::time::Instant;

    let mut command = Command::new(std::env::current_exe().expect("the host test executable"));
    command.args(["--exact", name, "--nocapture"]);
    configure(&mut command);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the isolated Tauri test");
    let deadline = Instant::now() + limit;
    loop {
        if child
            .try_wait()
            .expect("check the isolated Tauri test")
            .is_some()
        {
            break;
        }
        if Instant::now() >= deadline {
            child.kill().expect("terminate the timed-out Tauri test");
            child.wait().expect("reap the timed-out Tauri test");
            panic!("the isolated Tauri test {name} did not finish within {limit:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let reply = child
        .wait_with_output()
        .expect("the isolated Tauri test output");
    assert!(
        reply.status.success(),
        "the isolated Tauri test {name} failed:\n{}\n{}",
        String::from_utf8_lossy(&reply.stdout),
        String::from_utf8_lossy(&reply.stderr),
    );
    assert!(String::from_utf8_lossy(&reply.stdout).contains("1 passed; 0 failed"));
}
