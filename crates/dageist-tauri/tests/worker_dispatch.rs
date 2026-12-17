//! The internal engine entry is dispatched by the real host executable.

use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const HOST: &str = env!("CARGO_BIN_EXE_dageist");
const WAIT: Duration = Duration::from_secs(10);

fn invoke(arguments: &[&str], override_path: Option<&Path>) -> (ExitStatus, String) {
    let mut command = Command::new(HOST);
    command
        .args(arguments)
        .env_clear()
        // Block access to real app folders even if the executable takes the wrong job.
        .env("HOME", HOST)
        .env("APPDATA", HOST)
        .env("LOCALAPPDATA", HOST)
        .env("XDG_DATA_HOME", HOST)
        .env("XDG_CACHE_HOME", HOST)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(path) = override_path {
        command.env("DAGEIST_POLARS_ENGINE", path);
    }
    let mut child = command.spawn().expect("start the tested host");
    let stderr = child.stderr.take().expect("capture host stderr");
    let (sent, received) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = stderr.take(8192).read_to_end(&mut bytes);
        let _ = sent.send(read.map(|_| String::from_utf8_lossy(&bytes).into_owned()));
    });

    let deadline = Instant::now() + WAIT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::park_timeout(Duration::from_millis(5)),
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("host arguments {arguments:?} did not exit in time: {outcome:?}");
            }
        }
    };
    let stderr = received
        .recv_timeout(WAIT)
        .expect("host closes its diagnostics")
        .expect("read bounded host diagnostics");
    (status, stderr)
}

#[cfg(feature = "embedded-polars")]
#[test]
fn exact_engine_polars_enters_the_embedded_worker_before_usage() {
    // The stock worker exits successfully on clean stdin EOF before Hello.
    let (status, stderr) = invoke(&["engine", "polars"], None);
    assert!(
        status.success(),
        "the embedded worker must accept stdin EOF: {stderr}"
    );
    assert!(stderr.is_empty(), "{stderr}");
}

#[cfg(not(feature = "embedded-polars"))]
#[test]
fn exact_engine_polars_names_the_external_worker_when_embedding_is_off() {
    let host = Path::new(HOST);
    let default_path = host
        .ancestors()
        .nth(2)
        .unwrap()
        .join("measure")
        .join(format!(
            "dageist-polars-engine{}",
            std::env::consts::EXE_SUFFIX
        ));
    let override_path = host.join("test-worker-override");

    for (configured, expected) in [
        (None, &default_path),
        (Some(override_path.as_path()), &override_path),
    ] {
        let (status, stderr) = invoke(&["engine", "polars"], configured);
        assert!(!status.success());
        assert!(
            stderr.contains(expected.to_string_lossy().as_ref()),
            "{stderr}"
        );
        assert!(stderr.contains("DAGEIST_POLARS_ENGINE"), "{stderr}");
        assert!(!stderr.contains("usage: dageist"), "{stderr}");
    }
}

#[cfg(not(feature = "embedded-polars"))]
#[test]
fn desktop_and_bridge_refuse_a_relative_worker_override() {
    let relative_paths = [
        Path::new("worker.exe"),
        #[cfg(windows)]
        Path::new(r"C:worker.exe"),
        #[cfg(windows)]
        Path::new(r"\worker.exe"),
    ];
    for arguments in [&[][..], &["bridge", "--port", "0"][..]] {
        for path in relative_paths {
            let (status, stderr) = invoke(arguments, Some(path));
            assert_eq!(status.code(), Some(1), "{arguments:?}, {path:?}: {stderr}");
            assert!(
                stderr.contains("DAGEIST_POLARS_ENGINE must be an absolute path"),
                "{arguments:?}, {path:?}: {stderr}"
            );
        }
    }
}

#[test]
fn other_internal_spellings_and_invalid_bridge_arguments_use_ordinary_usage() {
    let malformed: &[&[&str]] = &[
        &["engine"],
        &["engine", "Polars"],
        &["Engine", "polars"],
        &["engine", "polars", "extra"],
        &["bridge", "--port"],
    ];
    for &arguments in malformed {
        let (status, stderr) = invoke(arguments, None);
        assert_eq!(status.code(), Some(2), "{arguments:?}: {stderr}");
        assert!(stderr.contains("usage: dageist"), "{arguments:?}: {stderr}");
    }
}
