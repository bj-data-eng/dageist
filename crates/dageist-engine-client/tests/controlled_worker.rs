use std::env;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure, WorkerLaunch, WorkerReadiness};
use dageist_engine_contract::polars::{PolarsQuestions, QueryError};
use dageist_engine_contract::wire::{
    BuildIdentity, Capability, ChunkAddress, ChunkError, CompatibilityDigest, ControlBody,
    ControlPacket, ControlStream, ControlTransfer, Epoch, FRAME_HEADER_LEN, FrameError,
    FrameHeader, FrameKind, PROTOCOL_VERSION, RequestId, StreamId, TransferError, TransferRole,
    Welcome, WireChunk, WireControl, WireFrame, WireOperation, WireQuery, WireQueryAnswer,
    WireReply, WireRequest, WireResult,
};
use dageist_engine_contract::{EngineError, RequestContext, TimeZonePolicy};

const CHILD: &str = "--dageist-controlled-child";
const ENV_TEST: &str = "--dageist-controlled-env-test";
const COMPATIBILITY: CompatibilityDigest = CompatibilityDigest::from_bytes([0x4c; 32]);
const BUILD: BuildIdentity = BuildIdentity::from_bytes([0x24; 32]);
const LOUD_ENV: [&str; 5] = [
    "POLARS_VERBOSE",
    "POLARS_VERBOSE_SENSITIVE",
    "POLARS_LOG_CONCURRENCY",
    "POLARS_LOG_METRICS",
    "POLARS_OOC_LOG_METRICS",
];
const ZONE_ENV: &str = "POLARS_IGNORE_TIMEZONE_PARSE_ERROR";
const CALL_BUDGET: Duration = Duration::from_secs(10);
const MARKER_BUDGET: Duration = Duration::from_secs(25);
const STDERR_LIMIT: usize = 64 * 1024;
const STDERR_SUFFIX: &[u8] = b"\0\xffend";

fn main() {
    let mut arguments = env::args_os().skip(1);
    match arguments.next().as_deref() {
        Some(flag) if flag == CHILD => {
            let scenario = arguments.next().expect("worker scenario");
            let root = PathBuf::from(arguments.next().expect("fixture path"));
            assert!(arguments.next().is_none());
            worker(scenario.to_str().expect("ASCII scenario"), &root);
        }
        Some(flag) if flag == ENV_TEST => environment_controls(),
        None => {
            healthy_requests();
            inherited_environment_controls();
            terminal_incompatibilities();
            transient_bad_welcome();
            corrupt_output_retires_generation();
            replacement_failure_is_terminal();
            replacement_cancellation_retires_its_generation();
            silent_startup_is_bounded();
            sent_cancellation_reaps();
            sent_deadline_reaps();
            unsent_deadline_leaves_worker_healthy();
            stderr_is_drained_and_bounded();
            streamed_requests_and_replies();
            oversized_control_is_rejected_before_writing();
            streamed_reply_faults();
            interrupted_streamed_reply();
            blocked_request_checks_early_response_scope();
        }
        Some(other) => panic!("unexpected test argument {other:?}"),
    }
}

struct LaunchRecord {
    epoch: Epoch,
    pid: u32,
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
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

    fn client(&self, scenario: &str, time_zone_policy: TimeZonePolicy) -> EngineClient {
        EngineClient::new(WorkerLaunch {
            executable: env::current_exe().expect("test executable"),
            arguments: vec![
                OsString::from(CHILD),
                OsString::from(scenario),
                self.0.as_os_str().to_owned(),
            ],
            spill_root: self.0.join("spill"),
            compatibility: COMPATIBILITY,
            time_zone_policy,
        })
        .expect("create client")
    }

    fn launches(&self) -> Vec<LaunchRecord> {
        fs::read_to_string(self.0.join("launches"))
            .expect("worker launch records")
            .lines()
            .map(|line| {
                let (epoch, pid) = line.split_once(' ').expect("worker epoch and pid");
                LaunchRecord {
                    epoch: Epoch::new(epoch.parse().expect("numeric epoch"))
                        .expect("nonzero epoch"),
                    pid: pid.parse().expect("worker pid"),
                }
            })
            .collect()
    }

    fn wait_for_request(&self, epoch: Epoch) {
        wait_for_path(&epoch_marker(&self.0, "request", epoch));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn context(budget: Duration) -> RequestContext {
    RequestContext::new(Some(Instant::now() + budget))
}

fn ready(client: &EngineClient) -> WorkerReadiness {
    client
        .readiness(&context(CALL_BUDGET))
        .expect("worker readiness")
}

fn read_date(client: &EngineClient, text: &str) -> String {
    client
        .read_date(&context(CALL_BUDGET), text)
        .expect("date reply")
}

fn question_failure<E: std::fmt::Debug, T: std::fmt::Debug>(
    result: Result<T, QueryError<E>>,
) -> EngineError {
    let Err(QueryError::Engine(error)) = result else {
        panic!("expected an operational failure, got {result:?}");
    };
    error
}

fn worker_failure(error: &EngineError) -> &WorkerFailure {
    let source = error.source().expect("worker error source");
    source
        .downcast_ref::<WorkerFailure>()
        .or_else(|| source.downcast_ref::<Arc<WorkerFailure>>().map(Arc::as_ref))
        .expect("typed worker failure")
}

fn healthy_requests() {
    let fixture = Fixture::new();
    let client = fixture.client("healthy", TimeZonePolicy::Validate);
    assert!(!fixture.0.join("launches").exists(), "startup is lazy");
    let initial = ready(&client);
    assert_eq!(initial.welcome.version, PROTOCOL_VERSION);
    assert_eq!(initial.welcome.compatibility, COMPATIBILITY);
    assert_eq!(initial.welcome.time_zone_policy, TimeZonePolicy::Validate);
    assert_eq!(initial.welcome.capabilities, [Capability::Questions]);
    assert_eq!(initial.welcome.build, BUILD);
    assert_eq!(read_date(&client, "first"), "1:first");
    assert_eq!(read_date(&client, "second"), "2:second");
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches[0].epoch, initial.epoch);
    assert_exited(&fixture, &launches[0]);
}

fn inherited_environment_controls() {
    let mut command = Command::new(env::current_exe().expect("test executable"));
    command
        .arg(ENV_TEST)
        .env(ZONE_ENV, "original policy value")
        .env("POLARS_TEMP_DIR", "original spill root")
        .env("POLARS_OOC_SPILL_DIR", "original out-of-core spill root")
        .stdin(Stdio::null());
    for variable in LOUD_ENV {
        command.env(variable, "1");
    }
    assert!(
        command
            .status()
            .expect("environment test process")
            .success()
    );
}

fn environment_controls() {
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        let fixture = Fixture::new();
        let client = fixture.client("environment", policy);
        assert_eq!(ready(&client).welcome.time_zone_policy, policy);
        assert_eq!(
            read_date(&client, "environment checked"),
            "1:environment checked"
        );
        client.shutdown().unwrap();
    }
    assert_eq!(
        env::var_os(ZONE_ENV).as_deref(),
        Some(OsStr::new("original policy value"))
    );
    assert_eq!(
        env::var_os("POLARS_TEMP_DIR").as_deref(),
        Some(OsStr::new("original spill root"))
    );
    assert_eq!(
        env::var_os("POLARS_OOC_SPILL_DIR").as_deref(),
        Some(OsStr::new("original out-of-core spill root"))
    );
    for variable in LOUD_ENV {
        assert_eq!(env::var_os(variable).as_deref(), Some(OsStr::new("1")));
    }
}

fn terminal_incompatibilities() {
    for scenario in ["version", "compatibility", "policy", "no-questions"] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        for _ in 0..2 {
            let error = client.readiness(&context(CALL_BUDGET)).unwrap_err();
            let failure = worker_failure(&error).underlying();
            assert!(
                matches!(
                    (scenario, failure),
                    ("version", WorkerFailure::Version(version)) if *version == PROTOCOL_VERSION + 1
                ) || matches!(
                    (scenario, failure),
                    ("compatibility", WorkerFailure::Compatibility)
                        | ("policy", WorkerFailure::TimeZonePolicy)
                        | ("no-questions", WorkerFailure::QuestionsUnavailable)
                ),
                "{scenario}: {failure:?}"
            );
        }
        assert_eq!(fixture.launches().len(), 1, "{scenario} is terminal");
        client.shutdown().unwrap();
    }
}

fn transient_bad_welcome() {
    let fixture = Fixture::new();
    let client = fixture.client("wrong-welcome-epoch", TimeZonePolicy::Validate);
    let error = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    let failure = worker_failure(&error);
    assert!(matches!(failure.underlying(), WorkerFailure::Unexpected(_)));
    let original = fixture.launches()[0].epoch;
    assert_eq!(failure.correlation(), Some((original, None)));
    check_replacement(&fixture, &client, original);
}

fn corrupt_output_retires_generation() {
    for scenario in [
        "wrong-epoch",
        "wrong-id",
        "wrong-role",
        "malformed",
        "stray-bytes",
        "truncated",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let error = question_failure(client.read_date(&context(CALL_BUDGET), "break pipe"));
        let failure = worker_failure(&error);
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(1)))
        );
        assert!(
            match (scenario, failure.underlying()) {
                ("wrong-epoch" | "wrong-id" | "wrong-role", WorkerFailure::Unexpected(_))
                | ("malformed", WorkerFailure::Control(_))
                | ("stray-bytes", WorkerFailure::Frame(_)) => true,
                ("truncated", WorkerFailure::Io(_, error)) => {
                    error.kind() == io::ErrorKind::UnexpectedEof
                }
                _ => false,
            },
            "{scenario}: {failure:?}"
        );
        check_replacement(&fixture, &client, initial.epoch);
    }
}

fn replacement_failure_is_terminal() {
    let fixture = Fixture::new();
    let client = fixture.client("exit-twice", TimeZonePolicy::Validate);
    let original = ready(&client);
    let first = question_failure(client.read_date(&context(CALL_BUDGET), "original request"));
    assert_first_request_exit(&first, 41, original.epoch);

    let replacement = ready_after_retirement(&client);
    assert_ne!(replacement.epoch, original.epoch);
    let second = question_failure(client.read_date(&context(CALL_BUDGET), "replacement request"));
    assert_first_request_exit(&second, 42, replacement.epoch);

    let readiness = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    assert_first_request_exit(&readiness, 42, replacement.epoch);
    let question = question_failure(client.read_date(&context(CALL_BUDGET), "later request"));
    assert_first_request_exit(&question, 42, replacement.epoch);

    assert_terminal_launches(&fixture, &client, [original.epoch, replacement.epoch]);
}

fn replacement_cancellation_retires_its_generation() {
    let fixture = Fixture::new();
    let client = fixture.client("exit-then-stall", TimeZonePolicy::Validate);
    let original = ready(&client);
    let first = question_failure(client.read_date(&context(CALL_BUDGET), "original request"));
    assert_first_request_exit(&first, 41, original.epoch);

    let replacement = ready_after_retirement(&client);
    assert_ne!(replacement.epoch, original.epoch);
    let cancelled = cancel_sent_question(&fixture, &client, replacement.epoch);
    assert!(cancelled.is_cancelled());

    let readiness = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    let failure = worker_failure(&readiness);
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::GenerationRetired
    ));
    assert_eq!(
        failure.correlation(),
        Some((replacement.epoch, RequestId::new(1)))
    );

    assert_terminal_launches(&fixture, &client, [original.epoch, replacement.epoch]);
}

fn assert_terminal_launches(fixture: &Fixture, client: &EngineClient, epochs: [Epoch; 2]) {
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), epochs.len());
    for (launch, expected) in launches.iter().zip(epochs) {
        assert_eq!(launch.epoch, expected);
        assert_exited(fixture, launch);
    }
}

fn assert_first_request_exit(error: &EngineError, expected: i32, epoch: Epoch) {
    let failure = worker_failure(error);
    assert_eq!(failure.correlation(), Some((epoch, RequestId::new(1))));
    let WorkerFailure::Exited { status, .. } = failure.underlying() else {
        panic!("expected worker exit: {error:?}");
    };
    assert_eq!(
        status.as_ref().and_then(process::ExitStatus::code),
        Some(expected)
    );
}

fn silent_startup_is_bounded() {
    let fixture = Fixture::new();
    let client = fixture.client("silent-startup", TimeZonePolicy::Validate);
    let error = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    let failure = worker_failure(&error);
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::StartupDeadline
    ));
    let original = fixture.launches()[0].epoch;
    assert_eq!(failure.correlation(), Some((original, None)));
    check_replacement(&fixture, &client, original);
}

fn sent_cancellation_reaps() {
    let fixture = Fixture::new();
    let client = fixture.client("stall", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = cancel_sent_question(&fixture, &client, initial.epoch);
    assert!(error.is_cancelled());
    check_replacement(&fixture, &client, initial.epoch);
}

fn cancel_sent_question(fixture: &Fixture, client: &EngineClient, epoch: Epoch) -> EngineError {
    let request = context(CALL_BUDGET);
    thread::scope(|scope| {
        let active = scope.spawn(|| client.read_date(&request, "in worker"));
        fixture.wait_for_request(epoch);
        request.cancel();
        question_failure(active.join().unwrap())
    })
}

fn sent_deadline_reaps() {
    let fixture = Fixture::new();
    let client = fixture.client("partial-reply", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = question_failure(client.read_date(&context(Duration::from_secs(2)), "in worker"));
    assert!(error.is_deadline_exceeded());
    assert!(epoch_marker(&fixture.0, "request", initial.epoch).exists());
    assert!(epoch_marker(&fixture.0, "partial", initial.epoch).exists());
    check_replacement(&fixture, &client, initial.epoch);
}

fn unsent_deadline_leaves_worker_healthy() {
    let fixture = Fixture::new();
    let client = fixture.client("held-request", TimeZonePolicy::Validate);
    let initial = ready(&client);
    thread::scope(|scope| {
        let active = scope.spawn(|| read_date(&client, "held"));
        fixture.wait_for_request(initial.epoch);
        let error =
            question_failure(client.read_date(&context(Duration::from_millis(150)), "unsent"));
        assert!(error.is_deadline_exceeded());
        fs::write(epoch_marker(&fixture.0, "release", initial.epoch), []).unwrap();
        assert_eq!(active.join().unwrap(), "1:held");
    });
    assert_eq!(read_date(&client, "after expiry"), "2:after expiry");
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

fn stderr_is_drained_and_bounded() {
    let fixture = Fixture::new();
    let client = fixture.client("stderr", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = question_failure(client.read_date(&context(CALL_BUDGET), "write stderr"));
    let failure = worker_failure(&error);
    assert_eq!(
        failure.correlation(),
        Some((initial.epoch, RequestId::new(1)))
    );
    let WorkerFailure::Exited { status, stderr } = failure.underlying() else {
        panic!("expected worker exit: {error:?}");
    };
    assert_eq!(status.as_ref().and_then(|status| status.code()), Some(37));
    assert_eq!(stderr.len(), STDERR_LIMIT);
    let prefix = stderr
        .strip_suffix(STDERR_SUFFIX)
        .expect("final diagnostic bytes");
    assert!(
        prefix.iter().all(|byte| *byte == 0xfe),
        "only the latest bytes are retained"
    );
    check_replacement(&fixture, &client, initial.epoch);
}

fn streamed_requests_and_replies() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-echo", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let text = large_text();
    let answer = read_date(&client, &text);
    assert!(
        answer.strip_prefix("1:") == Some(text.as_str()),
        "large echo differs"
    );
    assert!(epoch_marker(&fixture.0, "received-transfer", initial.epoch).exists());
    assert!(epoch_marker(&fixture.0, "sent-transfer", initial.epoch).exists());
    assert_eq!(
        read_date(&client, "ordinary request again"),
        "2:ordinary request again"
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

fn oversized_control_is_rejected_before_writing() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-ceiling", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = {
        // The literal alone fills 64 MiB, before the JSON envelope and final budget.
        let text = "x".repeat(64 * 1024 * 1024);
        question_failure(client.read_date(&context(Duration::from_secs(15)), &text))
    };
    assert!(matches!(
        worker_failure(&error).underlying(),
        WorkerFailure::Encode(_)
    ));
    let answer = read_date(&client, "ordinary query after oversized control");
    assert!(matches!(
        answer.as_str(),
        "1:ordinary query after oversized control" | "2:ordinary query after oversized control"
    ));
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

fn streamed_reply_faults() {
    for scenario in [
        "stream-scope",
        "stream-role",
        "stream-chunk-kind",
        "stream-ordinal",
        "stream-crc",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let request = context(CALL_BUDGET);
        let error = question_failure(client.read_date(&request, "request a streamed fault"));
        let failure = worker_failure(&error);
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(1)))
        );
        assert!(
            matches!(
                (scenario, failure.underlying()),
                ("stream-scope", WorkerFailure::Unexpected(_))
                    | (
                        "stream-role",
                        WorkerFailure::Transfer(TransferError::BudgetRole(TransferRole::Reply))
                    )
                    | (
                        "stream-ordinal",
                        WorkerFailure::Transfer(TransferError::ChunkAddress { .. })
                    )
                    | (
                        "stream-chunk-kind",
                        WorkerFailure::Transfer(TransferError::Chunk(ChunkError::WrongKind))
                    )
                    | (
                        "stream-crc",
                        WorkerFailure::Frame(FrameError::ChecksumMismatch { .. })
                    )
            ),
            "{scenario}: {failure:?}"
        );
        if scenario == "stream-chunk-kind" {
            assert!(
                Instant::now() < request.deadline().unwrap(),
                "the caller deadline is still live"
            );
        }
        check_replacement(&fixture, &client, initial.epoch);
    }
}

fn interrupted_streamed_reply() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-reply-stall", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let request = context(CALL_BUDGET);
    thread::scope(|scope| {
        let active = scope.spawn(|| client.read_date(&request, "request a partial streamed reply"));
        wait_for_path(&epoch_marker(
            &fixture.0,
            "first-reply-chunk",
            initial.epoch,
        ));
        request.cancel();
        assert!(question_failure(active.join().unwrap()).is_cancelled());
    });
    check_replacement(&fixture, &client, initial.epoch);
}

fn blocked_request_checks_early_response_scope() {
    for scenario in [
        "stream-early-expiry",
        "stream-wrong-expiry",
        "stream-early-wrong-role",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let text = large_text();
        let request = context(CALL_BUDGET);
        let error = question_failure(client.read_date(&request, &text));
        if scenario == "stream-early-expiry" {
            assert!(error.is_deadline_exceeded());
        } else {
            let failure = worker_failure(&error);
            assert!(matches!(failure.underlying(), WorkerFailure::Unexpected(_)));
            assert_eq!(
                failure.correlation(),
                Some((initial.epoch, RequestId::new(1)))
            );
        }
        assert!(!request.is_cancelled());
        assert!(
            Instant::now() < request.deadline().unwrap(),
            "the caller deadline is still live"
        );
        assert!(epoch_marker(&fixture.0, "response-before-drain", initial.epoch).exists());
        assert!(!epoch_marker(&fixture.0, "received-transfer", initial.epoch).exists());
        check_replacement(&fixture, &client, initial.epoch);
    }
}

fn large_text() -> String {
    let mut text = "x".repeat(FrameKind::Control.payload_limit());
    text.push_str(" end of controlled streamed text");
    text
}

fn check_replacement(fixture: &Fixture, client: &EngineClient, original: Epoch) {
    let replacement = ready_after_retirement(client);
    assert_ne!(replacement.epoch, original);
    assert_eq!(
        read_date(client, "healthy replacement"),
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

fn ready_after_retirement(client: &EngineClient) -> WorkerReadiness {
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

fn assert_exited(fixture: &Fixture, launch: &LaunchRecord) {
    let lease = OpenOptions::new()
        .read(true)
        .write(true)
        .open(epoch_marker(&fixture.0, "lease", launch.epoch))
        .expect("worker lease path");
    lease
        .try_lock()
        .expect("worker exited and dropped its lease");
    #[cfg(unix)]
    {
        let pid = launch.pid;
        let output = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .expect("inspect the former child process");
        assert!(
            output.stderr.is_empty() && output.stdout.is_empty(),
            "worker {pid} is still present"
        );
    }
}

fn epoch_marker(root: &Path, marker: &str, epoch: Epoch) -> PathBuf {
    root.join(format!("{marker}-{}", epoch.get()))
}

fn wait_for_path(path: &Path) {
    let deadline = Instant::now() + MARKER_BUDGET;
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "missing worker marker {}",
            path.display()
        );
        thread::park_timeout(Duration::from_millis(5));
    }
}

fn worker(scenario: &str, root: &Path) {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let control = read_control(&mut input).expect("client Hello");
    let epoch = control.epoch();
    assert_eq!(control.request_id(), None);
    let ControlBody::Hello(hello) = control.into_body() else {
        panic!("client did not start with Hello");
    };
    assert_eq!(hello.version, PROTOCOL_VERSION);
    assert_eq!(hello.compatibility, COMPATIBILITY);

    let lease = File::create_new(epoch_marker(root, "lease", epoch)).expect("record epoch lease");
    lease.lock().expect("hold epoch lease");
    let launches = root.join("launches");
    let first = !launches.exists();
    let mut launches = OpenOptions::new()
        .append(true)
        .create(true)
        .open(launches)
        .unwrap();
    writeln!(launches, "{} {}", epoch.get(), process::id()).unwrap();
    drop(launches);

    if scenario == "environment" {
        assert_eq!(
            env::var_os("POLARS_TEMP_DIR").as_deref(),
            Some(root.join("spill").as_os_str())
        );
        assert_eq!(
            env::var_os("POLARS_OOC_SPILL_DIR").as_deref(),
            Some(root.join("spill").as_os_str())
        );
        assert!(root.join("spill").is_dir());
        let expected =
            (hello.time_zone_policy == TimeZonePolicy::Bypass).then_some(OsStr::new("1"));
        assert_eq!(env::var_os(ZONE_ENV).as_deref(), expected);
        for variable in LOUD_ENV {
            assert!(
                env::var_os(variable).is_none(),
                "child inherited {variable}"
            );
        }
    }
    if first && scenario == "silent-startup" {
        wait_for_path(&epoch_marker(root, "release", epoch));
    }
    let mut welcome = Welcome {
        version: PROTOCOL_VERSION,
        compatibility: COMPATIBILITY,
        time_zone_policy: hello.time_zone_policy,
        capabilities: vec![Capability::Questions],
        build: BUILD,
    };
    match scenario {
        "version" => welcome.version += 1,
        "compatibility" => welcome.compatibility = CompatibilityDigest::from_bytes([0x0b; 32]),
        "policy" => welcome.time_zone_policy = TimeZonePolicy::Bypass,
        "no-questions" => welcome.capabilities.clear(),
        _ => {}
    }
    let welcome_epoch = if first && scenario == "wrong-welcome-epoch" {
        Epoch::new(epoch.get() + 1).unwrap()
    } else {
        epoch
    };
    send_control(
        &mut output,
        welcome_epoch,
        None,
        ControlBody::Welcome(welcome),
    );

    let mut next_request = 1;
    while let Some(mut control) = read_control(&mut input) {
        assert_eq!(control.epoch(), epoch);
        let id = control.request_id().expect("correlated request");
        if scenario == "stream-ceiling" {
            assert_eq!(next_request, 1, "only one wire request should arrive");
            assert!(matches!(control.body(), ControlBody::Request(_)));
            assert!(matches!(id.get(), 1 | 2));
            next_request = id.get();
        }
        assert_eq!(id.get(), next_request);
        next_request += 1;
        if let ControlBody::Transfer(metadata) = control.body() {
            if first {
                let early_response = match scenario {
                    "stream-early-expiry" => Some(ControlBody::TransferExpired {
                        stream: metadata.stream,
                    }),
                    "stream-wrong-expiry" => {
                        let different_id = if metadata.stream.get() == 1 { 2 } else { 1 };
                        Some(ControlBody::TransferExpired {
                            stream: StreamId::new(different_id).unwrap(),
                        })
                    }
                    "stream-early-wrong-role" => Some(ControlBody::Request(WireRequest {
                        remaining_ms: metadata.remaining_ms.unwrap(),
                        parent_document: None,
                        operation: WireOperation::AskBatch(vec![]),
                    })),
                    _ => None,
                };
                if let Some(response) = early_response {
                    respond_before_draining_request(
                        &mut input,
                        &mut output,
                        root,
                        epoch,
                        id,
                        *metadata,
                        response,
                    );
                    return;
                }
            }
            control = read_transferred_request(&mut input, epoch, id, *metadata);
            fs::write(epoch_marker(root, "received-transfer", epoch), []).unwrap();
        }
        let ControlBody::Request(request) = control.into_body() else {
            panic!("client sent a message other than Request after Welcome");
        };
        assert_eq!(request.parent_document, None);
        assert!((1..=CALL_BUDGET.as_millis() as u64).contains(&request.remaining_ms));
        let WireOperation::AskBatch(questions) = &request.operation else {
            panic!("expected questions operation");
        };
        let [WireQuery::ReadDate { text }] = questions.as_slice() else {
            panic!("expected one read-date question");
        };
        if scenario == "stream-ceiling" {
            assert!(text == "ordinary query after oversized control");
        }
        let reply = ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
            WireResult::Value(format!("{}:{text}", id.get())),
        )]));
        if scenario == "exit-twice" || (first && scenario == "exit-then-stall") {
            process::exit(if first { 41 } else { 42 });
        }
        if id.get() == 1 && (first || scenario == "exit-then-stall") {
            fs::write(epoch_marker(root, "request", epoch), []).unwrap();
            match scenario {
                "stream-echo" => {
                    write_transferred_reply(&mut output, root, epoch, id, reply);
                    continue;
                }
                "stream-scope" | "stream-role" | "stream-chunk-kind" | "stream-ordinal"
                | "stream-crc" | "stream-reply-stall" => {
                    malformed_reply_transfer(&mut output, root, epoch, id, scenario);
                    return;
                }
                "wrong-epoch" => {
                    send_control(
                        &mut output,
                        Epoch::new(epoch.get() + 1).unwrap(),
                        Some(id),
                        reply,
                    );
                    continue;
                }
                "wrong-id" => {
                    send_control(&mut output, epoch, RequestId::new(id.get() + 1), reply);
                    continue;
                }
                "wrong-role" => {
                    send_control(&mut output, epoch, Some(id), ControlBody::Request(request));
                    continue;
                }
                "stray-bytes" => {
                    output.write_all(&[b'!'; FRAME_HEADER_LEN]).unwrap();
                    output.flush().unwrap();
                    continue;
                }
                "malformed" => {
                    let frame = WireFrame::new(FrameKind::Control, b"{".to_vec()).unwrap();
                    write_frame(&mut output, &frame);
                    continue;
                }
                "truncated" | "partial-reply" => {
                    let frame = WireControl::new(epoch, Some(id), reply)
                        .unwrap()
                        .encode()
                        .unwrap();
                    output.write_all(&frame.header().encode()).unwrap();
                    output.write_all(&frame.payload()[..1]).unwrap();
                    output.flush().unwrap();
                    if scenario == "partial-reply" {
                        fs::write(epoch_marker(root, "partial", epoch), []).unwrap();
                        wait_for_path(&epoch_marker(root, "release", epoch));
                    }
                    return;
                }
                "stall" | "held-request" | "exit-then-stall" => {
                    wait_for_path(&epoch_marker(root, "release", epoch))
                }
                "stderr" => {
                    let mut stderr = io::stderr().lock();
                    stderr
                        .write_all(b"old diagnostics before retained tail\n")
                        .unwrap();
                    let block = [0xfe; 8192];
                    for _ in 0..512 {
                        stderr.write_all(&block).unwrap();
                    }
                    stderr.write_all(STDERR_SUFFIX).unwrap();
                    stderr.flush().unwrap();
                    process::exit(37);
                }
                _ => {}
            }
        }
        send_control(&mut output, epoch, Some(id), reply);
    }
}

fn read_transferred_request(
    input: &mut impl Read,
    epoch: Epoch,
    request: RequestId,
    metadata: ControlStream,
) -> WireControl {
    assert!(metadata.remaining_ms.is_some_and(|ms| ms > 0));
    let mut transfer = ControlTransfer::new(epoch, request, metadata, TransferRole::Request)
        .expect("client request announcement");
    loop {
        let chunk = read_frame(input).expect("complete client transfer");
        if let Some(control) = transfer.push(&chunk).expect("valid request chunk") {
            return control;
        }
    }
}

fn respond_before_draining_request(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    metadata: ControlStream,
    response: ControlBody,
) {
    assert!(metadata.remaining_ms.is_some_and(|ms| ms > 0));
    assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
    // The writer has begun a large chunk. Leave its body and all subsequent chunks unread
    // until the harness observes the result, so the request cannot finish writing first.
    let mut header = [0; FRAME_HEADER_LEN];
    input
        .read_exact(&mut header)
        .expect("started request chunk");
    let header = FrameHeader::decode(header).expect("valid request chunk header");
    assert_eq!(header.kind(), FrameKind::BinaryChunk);
    assert_eq!(header.payload_len(), FrameKind::BinaryChunk.payload_limit());
    input
        .read_exact(&mut [0])
        .expect("request chunk body has begun");
    fs::write(epoch_marker(root, "response-before-drain", epoch), []).unwrap();
    send_control(output, epoch, Some(request), response);
    wait_for_path(&epoch_marker(root, "release", epoch));
}

fn write_transferred_reply(
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    reply: ControlBody,
) {
    let control = WireControl::new(epoch, Some(request), reply).expect("controlled large reply");
    let stream = StreamId::new(0xc2).unwrap();
    let mut packet = ControlPacket::encode(&control, stream).expect("encode large reply");
    assert_eq!(packet.stream_id(), Some(stream));
    fs::write(epoch_marker(root, "sent-transfer", epoch), []).unwrap();
    while let Some(frame) = packet.next_frame().expect("encode reply chunk") {
        write_frame(output, &frame);
    }
}

fn malformed_reply_transfer(
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    scenario: &str,
) {
    let stream = StreamId::new(0xc2).unwrap();
    let announced_request = if scenario == "stream-scope" {
        RequestId::new(request.get() + 1).unwrap()
    } else {
        request
    };
    let metadata = ControlStream {
        stream,
        length: FrameKind::Control.payload_limit() as u64 + 1,
        remaining_ms: (scenario == "stream-role").then_some(1_000),
    };
    send_control(
        output,
        epoch,
        Some(announced_request),
        ControlBody::Transfer(metadata),
    );
    if scenario == "stream-chunk-kind" {
        let reply = ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
            WireResult::Value("body stays unread".to_owned()),
        )]));
        let frame = WireControl::new(epoch, Some(request), reply)
            .unwrap()
            .encode()
            .unwrap();
        assert_eq!(frame.header().kind(), FrameKind::Control);
        assert!(frame.header().payload_len() > 0);
        output.write_all(&frame.header().encode()).unwrap();
        output.flush().unwrap();
    }
    if matches!(
        scenario,
        "stream-ordinal" | "stream-crc" | "stream-reply-stall"
    ) {
        let ordinal = u32::from(scenario == "stream-ordinal");
        let address = ChunkAddress::new(epoch, request, stream, ordinal);
        let reference = WireChunk::encode(address, b"x").unwrap();
        let prefix_len = reference.payload().len() - 1;
        let bytes = vec![b'x'; FrameKind::BinaryChunk.payload_limit() - prefix_len];
        let chunk = WireChunk::encode(address, &bytes).unwrap();
        if scenario == "stream-crc" {
            let mut damaged = chunk.payload().to_vec();
            *damaged.last_mut().unwrap() ^= 1;
            output.write_all(&chunk.header().encode()).unwrap();
            output.write_all(&damaged).unwrap();
            output.flush().unwrap();
        } else {
            write_frame(output, &chunk);
        }
        if scenario == "stream-reply-stall" {
            fs::write(epoch_marker(root, "first-reply-chunk", epoch), []).unwrap();
        }
    }
    // The peer must diagnose invalid metadata without waiting for chunks or EOF.
    wait_for_path(&epoch_marker(root, "release", epoch));
}

fn read_control(input: &mut impl Read) -> Option<WireControl> {
    let frame = read_frame(input)?;
    Some(WireControl::decode(&frame).expect("valid client control frame"))
}

fn read_frame(input: &mut impl Read) -> Option<WireFrame> {
    let mut bytes = [0; FRAME_HEADER_LEN];
    if input.read(&mut bytes[..1]).expect("read frame prefix") == 0 {
        return None;
    }
    input
        .read_exact(&mut bytes[1..])
        .expect("read frame header");
    let header = FrameHeader::decode(bytes).expect("valid client frame header");
    let mut payload = vec![0; header.payload_len()];
    input.read_exact(&mut payload).expect("read frame payload");
    Some(header.finish(payload).expect("complete client frame"))
}

fn send_control(
    output: &mut impl Write,
    epoch: Epoch,
    request: Option<RequestId>,
    body: ControlBody,
) {
    let control = WireControl::new(epoch, request, body).expect("valid test control");
    write_frame(output, &control.encode().expect("serialize test control"));
}

fn write_frame(output: &mut impl Write, frame: &WireFrame) {
    output.write_all(&frame.header().encode()).unwrap();
    output.write_all(frame.payload()).unwrap();
    output.flush().unwrap();
}
