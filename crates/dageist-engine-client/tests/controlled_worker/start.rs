//! Starting, replacing and stopping the worker, and the faults of its output.

use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::process::{self, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, ProtocolViolation, WorkerFailure};
use dageist_engine_contract::polars::LocalPolarsQuestions;
use dageist_engine_contract::wire::{Capability, Epoch, PROTOCOL_VERSION, RequestId};
use dageist_engine_contract::{EngineError, EnvironmentChange, RequestContext, TimeZonePolicy};

use crate::scenarios::*;
use crate::support::*;

#[test]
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
    assert_eq!(parse_date(&client, "first"), "1:first");
    assert_eq!(parse_date(&client, "second"), "2:second");
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches[0].epoch, initial.epoch);
    assert!(epoch_marker(&fixture.0, "stdin-eof", initial.epoch).is_file());
    assert_exited(&fixture, &launches[0]);
}

#[test]
#[ignore = "waits a minute for the worker to close on idle"]
fn healthy_idle_reaps_and_reopens() {
    let fixture = Fixture::new();
    let client = fixture.client("healthy", TimeZonePolicy::Validate);
    let first = ready(&client);
    let request_started = Instant::now();
    assert_eq!(parse_date(&client, "before idle"), "1:before idle");

    let idle_budget = Duration::from_secs(60);
    wait_for_path_until(
        &epoch_marker(&fixture.0, "stdin-eof", first.epoch),
        request_started + idle_budget + MARKER_BUDGET,
    );
    assert!(request_started.elapsed() >= idle_budget);
    wait_for_worker_exit(&fixture, first.epoch);
    assert_eq!(fixture.launches().len(), 1, "an idle close stays stopped");

    assert_eq!(parse_date(&client, "after idle"), "1:after idle");
    let next = ready(&client);
    assert!(next.epoch.get() > first.epoch.get());
    assert_eq!(parse_date(&client, "same new worker"), "2:same new worker");
    let launches = fixture.launches();
    assert_eq!(launches.len(), 2);
    assert_eq!(launches[0].epoch, first.epoch);
    assert_eq!(launches[1].epoch, next.epoch);
    assert_exited(&fixture, &launches[0]);

    client.shutdown().unwrap();
    assert!(epoch_marker(&fixture.0, "stdin-eof", next.epoch).is_file());
    assert_exited(&fixture, &launches[1]);
}

/// Marks the one test process that runs [`worker_environment_is_the_hosts`] with the inherited
/// variables set.
const ENVIRONMENT_CHILD: &str = "DAGEIST_CONTROLLED_ENVIRONMENT_CHILD";

#[test]
fn a_launch_that_supplies_no_environment_leaves_the_workers_as_the_hosts() {
    if env::var_os(ENVIRONMENT_CHILD).is_some() {
        worker_environment_is_the_hosts();
        return;
    }
    // The variables belong to a whole process, so this test runs itself alone in a child process
    // that inherits them, and the other tests keep their own environment.
    let this = module_path!()
        .split_once("::")
        .map_or_else(String::new, |(_, module)| format!("{module}::"))
        + "a_launch_that_supplies_no_environment_leaves_the_workers_as_the_hosts";
    let mut command = Command::new(env::current_exe().expect("test executable"));
    command
        .args(["--exact", &this, "--test-threads=1"])
        .env(ENVIRONMENT_CHILD, "1")
        .stdin(Stdio::null());
    command.env(DROPPED_ENV.0, DROPPED_ENV.1);
    for (variable, value) in INHERITED_ENV {
        command.env(variable, value);
    }
    let output = command.output().expect("environment test process");
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && report.contains("1 passed"),
        "the environment child did not pass its one test:\n{report}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// What the launch of the `environment-supplied` scenario supplies, in order, over the variables
/// the launching process has, and what the worker sees of each name it changes. The second change
/// to the first name overrides the first, and the others change or hide a variable the launching
/// process has.
fn supplied_environment() -> Vec<EnvironmentChange> {
    vec![
        EnvironmentChange::set("DAGEIST_TEST_SUPPLIED", "first"),
        EnvironmentChange::set("DAGEIST_TEST_SUPPLIED", "second"),
        EnvironmentChange::remove(DROPPED_ENV.0),
        EnvironmentChange::set("POLARS_TEMP_DIR", "supplied spill root"),
        EnvironmentChange::remove("POLARS_VERBOSE"),
    ]
}

fn worker_environment_is_the_hosts() {
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        let fixture = Fixture::new();
        let client = fixture.client("environment", policy);
        assert_eq!(ready(&client).welcome.time_zone_policy, policy);
        assert_eq!(
            parse_date(&client, "environment checked"),
            "1:environment checked"
        );
        client.shutdown().unwrap();
    }
    let fixture = Fixture::new();
    let client = EngineClient::new(fixture.launch_changing(
        "environment-supplied",
        TimeZonePolicy::Validate,
        supplied_environment(),
    ))
    .expect("create client");
    ready(&client);
    client.shutdown().unwrap();
    for (variable, value) in INHERITED_ENV {
        assert_eq!(env::var_os(variable).as_deref(), Some(OsStr::new(value)));
    }
}

#[test]
fn terminal_incompatibilities() {
    for scenario in ["version", "compatibility", "policy", "no-questions"] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        for error in [
            client.readiness(&context(CALL_BUDGET)).unwrap_err(),
            client.readiness(&context(CALL_BUDGET)).unwrap_err(),
            client.retry(&context(CALL_BUDGET)).unwrap_err(),
        ] {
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

#[test]
fn transient_bad_welcome() {
    let fixture = Fixture::new();
    let client = fixture.client("wrong-welcome-epoch", TimeZonePolicy::Validate);
    let error = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    let failure = worker_failure(&error);
    assert!(matches!(failure.underlying(), WorkerFailure::Protocol(_)));
    let original = fixture.launches()[0].epoch;
    assert_eq!(failure.correlation(), Some((original, None)));
    assert_eq!(failure.retired_epoch(), None);
    check_cold_latch(&fixture, &client, original, &error);
}

#[test]
fn required_capabilities_precede_the_first_operation() {
    let fixture = Fixture::new();
    let client = EngineClient::with_required_capabilities(
        fixture.launch("healthy", TimeZonePolicy::Validate),
        &[
            Capability::Frames,
            Capability::Tables,
            Capability::Documents,
        ],
    )
    .expect("create a host client");
    let operation = question_failure(client.parse_date(&context(CALL_BUDGET), "unadmitted"));
    let ready = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    let retry = client.retry(&context(CALL_BUDGET)).unwrap_err();
    let launch = fixture.launches().pop().unwrap();
    for error in [operation, ready, retry] {
        let failure = worker_failure(&error);
        assert!(matches!(
            failure.underlying(),
            WorkerFailure::FramesUnavailable
        ));
        assert_eq!(failure.correlation(), Some((launch.epoch, None)));
    }
    assert!(!epoch_marker(&fixture.0, "request", launch.epoch).exists());
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    assert_exited(&fixture, &launch);
}

#[test]
fn corrupt_output_retires_generation() {
    for scenario in [
        "wrong-epoch",
        "wrong-id",
        "wrong-role",
        "duplicate-reply",
        "malformed",
        "stray-bytes",
        "truncated",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        if scenario == "duplicate-reply" {
            assert_eq!(
                parse_date(&client, "completed earlier"),
                "1:completed earlier"
            );
        }
        let error = question_failure(client.parse_date(&context(CALL_BUDGET), "break pipe"));
        let failure = worker_failure(&error);
        let request_id = match scenario {
            "wrong-epoch" | "wrong-id" | "duplicate-reply" | "malformed" => None,
            _ => RequestId::new(1),
        };
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, request_id)),
            "{scenario}"
        );
        assert!(
            match (scenario, failure.underlying()) {
                (
                    "wrong-epoch" | "wrong-id" | "duplicate-reply",
                    WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply),
                )
                | ("wrong-role", WorkerFailure::Protocol(_))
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

#[test]
fn retired_epoch_preserves_the_truncated_reply() {
    let fixture = Fixture::new();
    let client = fixture.client("truncated", TimeZonePolicy::Validate);
    let original = ready(&client);
    let error = question_failure(client.parse_date(&context(CALL_BUDGET), "one admitted request"));
    let failure = worker_failure(&error);
    let correlation = Some((original.epoch, RequestId::new(1)));
    assert_eq!(failure.retired_epoch(), Some(original.epoch));
    assert_eq!(failure.correlation(), correlation);
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::Io(_, error) if error.kind() == io::ErrorKind::UnexpectedEof
    ));

    let source = failure
        .source()
        .and_then(|source| source.downcast_ref::<WorkerFailure>())
        .expect("retirement retains the underlying worker fault as a typed source");
    assert_eq!(
        source.correlation(),
        correlation,
        "retirement preserves the original correlated fault as its source"
    );
    assert_eq!(failure.to_string(), source.to_string());
    assert_eq!(error.to_string(), format!("engine subprocess: {source}"));
    check_replacement(&fixture, &client, original.epoch);
}

#[test]
fn replacement_failure_is_terminal() {
    let fixture = Fixture::new();
    let client = fixture.client("exit-twice", TimeZonePolicy::Validate);
    let epochs = exhaust_replacement(&client);
    assert_terminal_launches(&fixture, &client, epochs);
}

fn exhaust_replacement(client: &EngineClient) -> [Epoch; 2] {
    let original = ready(client);
    let first = question_failure(client.parse_date(&context(CALL_BUDGET), "original request"));
    assert_first_request_exit(&first, 41, original.epoch);

    let replacement = ready_after_retirement(client);
    assert_ne!(replacement.epoch, original.epoch);
    let second = question_failure(client.parse_date(&context(CALL_BUDGET), "replacement request"));
    assert_first_request_exit(&second, 42, replacement.epoch);

    let readiness = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    assert_first_request_exit(&readiness, 42, replacement.epoch);
    let question = question_failure(client.parse_date(&context(CALL_BUDGET), "later request"));
    assert_first_request_exit(&question, 42, replacement.epoch);

    [original.epoch, replacement.epoch]
}

#[test]
fn explicit_retry_recovers_after_automatic_replacement_stops() {
    let fixture = Fixture::new();
    let client = fixture.client("exit-twice", TimeZonePolicy::Validate);
    let epochs = exhaust_replacement(&client);
    let launches = fixture.launches();
    assert_eq!(
        launches
            .iter()
            .map(|launch| launch.epoch)
            .collect::<Vec<_>>(),
        epochs
    );
    for launch in &launches {
        assert_exited(&fixture, launch);
    }

    let cancelled = context(CALL_BUDGET);
    cancelled.cancel();
    assert!(client.retry(&cancelled).unwrap_err().is_cancelled());
    let expired = RequestContext::new(Instant::now());
    assert!(client.retry(&expired).unwrap_err().is_deadline_exceeded());
    assert_eq!(fixture.launches().len(), 2);

    let go = std::sync::Barrier::new(3);
    let replacement = thread::scope(|scope| {
        let retry = || {
            go.wait();
            client
                .retry(&context(CALL_BUDGET))
                .expect("an explicit replacement")
        };
        let first = scope.spawn(retry);
        let second = scope.spawn(retry);
        go.wait();
        let first = first.join().unwrap();
        assert_eq!(second.join().unwrap().epoch, first.epoch);
        first
    });
    assert!(!epochs.contains(&replacement.epoch));
    assert_eq!(
        client.retry(&context(CALL_BUDGET)).unwrap().epoch,
        replacement.epoch,
        "explicit retry leaves a healthy worker in place"
    );
    assert_eq!(
        parse_date(&client, "after explicit retry"),
        "1:after explicit retry"
    );
    let launches = fixture.launches();
    assert_eq!(launches.len(), 3);
    assert_eq!(launches[2].epoch, replacement.epoch);
    client.shutdown().unwrap();
    assert_exited(&fixture, &launches[2]);
}

#[test]
fn replacement_cancellation_retires_its_generation() {
    let fixture = Fixture::new();
    let client = fixture.client("exit-then-stall", TimeZonePolicy::Validate);
    let original = ready(&client);
    let first = question_failure(client.parse_date(&context(CALL_BUDGET), "original request"));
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
    assert_eq!(failure.retired_epoch(), Some(replacement.epoch));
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
    assert_eq!(failure.retired_epoch(), Some(epoch));
    assert_eq!(failure.correlation(), Some((epoch, RequestId::new(1))));
    let WorkerFailure::Exited { status, .. } = failure.underlying() else {
        panic!("expected worker exit: {error:?}");
    };
    assert_eq!(
        status.as_ref().and_then(process::ExitStatus::code),
        Some(expected)
    );
}

#[test]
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
    check_cold_latch(&fixture, &client, original, &error);
}

#[test]
fn sent_cancellation_reaps() {
    let fixture = Fixture::new();
    let client = fixture.client("stall", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = cancel_sent_question(&fixture, &client, initial.epoch);
    assert!(error.is_cancelled() && error.source().is_none());
    check_replacement(&fixture, &client, initial.epoch);
}

fn cancel_sent_question(fixture: &Fixture, client: &EngineClient, epoch: Epoch) -> EngineError {
    let request = context(CALL_BUDGET);
    thread::scope(|scope| {
        let active = scope.spawn(|| client.parse_date(&request, "in worker"));
        fixture.wait_for_request(epoch);
        request.cancel();
        question_failure(active.join().unwrap())
    })
}

#[test]
fn sent_deadline_reaps() {
    let fixture = Fixture::new();
    let client = fixture.client("partial-reply", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = question_failure(client.parse_date(&context(Duration::from_secs(2)), "in worker"));
    assert!(error.is_deadline_exceeded() && error.source().is_none());
    assert!(epoch_marker(&fixture.0, "request", initial.epoch).exists());
    assert!(epoch_marker(&fixture.0, "partial", initial.epoch).exists());
    check_replacement(&fixture, &client, initial.epoch);
}

#[test]
fn unsent_deadline_leaves_worker_healthy() {
    let fixture = Fixture::new();
    let client = fixture.client("held-request", TimeZonePolicy::Validate);
    let initial = ready(&client);
    thread::scope(|scope| {
        let active = scope.spawn(|| parse_date(&client, &large_string()));
        wait_for_path(&epoch_marker(&fixture.0, "held-opening", initial.epoch));
        let error =
            question_failure(client.parse_date(&context(Duration::from_millis(150)), "unsent"));
        assert!(error.is_deadline_exceeded());
        fs::write(
            epoch_marker(&fixture.0, "resume-opening", initial.epoch),
            [],
        )
        .unwrap();
        assert_eq!(active.join().unwrap(), "1:held");
    });
    assert_eq!(parse_date(&client, "after expiry"), "2:after expiry");
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn stderr_is_drained_and_bounded() {
    let fixture = Fixture::new();
    let client = fixture.client("stderr", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let error = question_failure(client.parse_date(&context(CALL_BUDGET), "write stderr"));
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

fn check_cold_latch(
    fixture: &Fixture,
    client: &EngineClient,
    original: Epoch,
    startup: &EngineError,
) {
    let readiness = client
        .readiness(&context(CALL_BUDGET))
        .expect_err("ordinary readiness must observe the initial startup failure");
    let operation =
        question_failure(client.parse_date(&context(CALL_BUDGET), "blocked before Welcome"));
    for error in [readiness, operation] {
        assert_eq!(error.to_string(), startup.to_string());
        assert_eq!(worker_failure(&error).correlation(), Some((original, None)));
    }
    let memory = client.memory(&context(CALL_BUDGET));
    assert!(memory.machine.value.total.get() > 0);
    assert!(memory.worker.is_none(), "the failed worker is absent");
    assert_eq!(fixture.launches().len(), 1);
    let retried = client
        .retry(&context(CALL_BUDGET))
        .expect("explicit retry verifies a new Welcome");
    assert_ne!(retried.epoch, original);
    check_replacement(fixture, client, original);
}
