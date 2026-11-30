use std::io::Read as _;
use std::process::{Child, Command, Output, Stdio};

use dageist_engine_contract::wire::{Hello, WireRequest, WireResult};

use super::*;

const CHILD_BODY: &str = "DAGEIST_WORKER_UNIT_BODY";

fn epoch(id: u64) -> Epoch {
    Epoch::new(id).expect("a nonzero epoch")
}

fn hello(
    epoch: Epoch,
    version: u16,
    compatibility: CompatibilityDigest,
    time_zone_policy: TimeZonePolicy,
) -> WireControl {
    WireControl::new(
        epoch,
        None,
        ControlBody::Hello(Hello {
            version,
            compatibility,
            time_zone_policy,
        }),
    )
    .expect("a connection-level Hello")
}

fn request(
    epoch: Epoch,
    id: u64,
    remaining_ms: u64,
    parent_document: Option<RequestId>,
    questions: Vec<WireQuery>,
) -> WireControl {
    WireControl::new(
        epoch,
        RequestId::new(id),
        ControlBody::Request(WireRequest {
            remaining_ms,
            parent_document,
            operation: WireOperation::AskBatch(questions),
        }),
    )
    .expect("a request")
}

fn question() -> WireQuery {
    WireQuery::ReadDate {
        text: "2026-03-03".to_owned(),
    }
}

#[test]
fn clean_eof_is_distinct_from_short_and_corrupt_frames() {
    assert!(
        transport::read_control(&mut [].as_slice())
            .unwrap()
            .is_none()
    );
    let hello = hello(
        epoch(1),
        PROTOCOL_VERSION,
        CompatibilityDigest::from_bytes([0; 32]),
        TimeZonePolicy::Validate,
    );
    let mut bytes = Vec::new();
    assert!(transport::write_control(&mut bytes, &hello, &Lifecycle::default()).unwrap());
    for limit in [
        1,
        dageist_engine_contract::wire::FRAME_HEADER_LEN,
        bytes.len() - 1,
    ] {
        assert!(matches!(
            transport::read_control(&mut &bytes[..limit]),
            Err(WorkerError::Io(_, error)) if error.kind() == io::ErrorKind::UnexpectedEof
        ));
    }
    let (found, _) = transport::read_control(&mut bytes.as_slice())
        .unwrap()
        .unwrap();
    assert!(matches!(found.body(), ControlBody::Hello(_)));

    *bytes.last_mut().unwrap() ^= 1;
    assert!(matches!(
        transport::read_control(&mut bytes.as_slice()),
        Err(WorkerError::Frame(_))
    ));
}

#[test]
fn only_hello_can_negotiate_and_incompatibility_reports_actual_identity() {
    let compatibility = CompatibilityDigest::from_bytes([1; 32]);
    let policy = TimeZonePolicy::Validate;
    let greeting = epoch(7);
    let mut output = Vec::new();
    assert!(matches!(
        negotiate(
            request(greeting, 1, 2_000, None, vec![]),
            &mut output,
            &Lifecycle::default(),
            compatibility,
            policy
        ),
        Err(WorkerError::Protocol("first control must be Hello"))
    ));
    assert!(output.is_empty());

    for (version, digest, offered_policy, expected) in [
        (PROTOCOL_VERSION, compatibility, policy, None),
        (
            PROTOCOL_VERSION + 1,
            compatibility,
            policy,
            Some("incompatible negotiation version"),
        ),
        (
            PROTOCOL_VERSION,
            CompatibilityDigest::from_bytes([2; 32]),
            policy,
            Some("incompatible engine compatibility digest"),
        ),
        (
            PROTOCOL_VERSION,
            compatibility,
            TimeZonePolicy::Bypass,
            Some("incompatible timezone policy"),
        ),
    ] {
        let mut output = Vec::new();
        let result = negotiate(
            hello(greeting, version, digest, offered_policy),
            &mut output,
            &Lifecycle::default(),
            compatibility,
            policy,
        );
        match expected {
            Some(expected) => {
                assert!(matches!(result, Err(WorkerError::Protocol(reason)) if reason == expected))
            }
            None => assert_eq!(result.unwrap(), Some(greeting)),
        }
        let mut output = output.as_slice();
        let (control, _) = transport::read_control(&mut output)
            .unwrap()
            .expect("Welcome");
        assert_eq!(control.epoch(), greeting);
        assert_eq!(control.request_id(), None);
        let ControlBody::Welcome(welcome) = control.into_body() else {
            panic!("expected Welcome first");
        };
        assert_eq!(welcome.version, PROTOCOL_VERSION);
        assert_eq!(welcome.compatibility, compatibility);
        assert_eq!(welcome.time_zone_policy, policy);
        assert_eq!(welcome.capabilities, [Capability::Questions]);
        assert!(transport::read_control(&mut output).unwrap().is_none());
    }
}

#[test]
fn admission_checks_epoch_increasing_ids_parent_and_batch_bound() {
    let live = epoch(3);
    let now = Instant::now();
    let invalid = [
        (
            request(epoch(4), 2, 1_000, None, vec![]),
            "control has the wrong epoch",
        ),
        (
            request(live, 1, 1_000, None, vec![]),
            "request IDs must increase",
        ),
        (
            request(live, 2, 1_000, RequestId::new(1), vec![]),
            "document requests are unavailable",
        ),
        (
            request(
                live,
                2,
                1_000,
                None,
                (0..=MAX_QUESTIONS).map(|_| question()).collect(),
            ),
            "AskBatch has too many questions",
        ),
    ];
    for (control, expected) in invalid {
        assert!(matches!(
            Pending::accept(control, now, live, 1),
            Err(WorkerError::Protocol(reason)) if reason == expected
        ));
    }
    let max = (0..MAX_QUESTIONS).map(|_| question()).collect();
    let pending = Pending::accept(request(live, 2, 1_000, None, max), now, live, 1).unwrap();
    assert_eq!(pending.deadline, now + Duration::from_secs(1));
    assert_eq!(pending.questions.len(), MAX_QUESTIONS);
}

#[test]
fn healthy_empty_batch_and_idle_eof_never_start_the_native_lane() {
    let live = epoch(3);
    let (event_tx, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let (job_tx, jobs) = mpsc::sync_channel(1);
    event_tx
        .send(Event::Received(
            request(live, 1, 2_000, None, vec![]),
            Instant::now(),
        ))
        .unwrap();
    event_tx.send(Event::InputEnded).unwrap();
    let mut output = Vec::new();
    let lifecycle = Lifecycle::default();
    serve(live, &events, &job_tx, &lifecycle, &mut output).unwrap();
    assert!(!lifecycle.native_running());
    assert!(jobs.try_recv().is_err());
    let (reply, _) = transport::read_control(&mut output.as_slice())
        .unwrap()
        .expect("empty reply");
    assert_eq!(reply.request_id(), RequestId::new(1));
    assert!(
        matches!(reply.into_body(), ControlBody::Reply(WireReply::AskBatch(answers)) if answers.is_empty())
    );
}

#[test]
fn zero_budget_returns_typed_deadline_before_starting_native_work() {
    let live = epoch(3);
    let (event_tx, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let (job_tx, jobs) = mpsc::sync_channel(1);
    event_tx
        .send(Event::Received(
            request(live, 1, 0, None, vec![question()]),
            Instant::now(),
        ))
        .unwrap();
    let mut output = Vec::new();
    let lifecycle = Lifecycle::default();
    serve(live, &events, &job_tx, &lifecycle, &mut output).unwrap();
    assert!(!lifecycle.native_running());
    assert!(jobs.try_recv().is_err());
    assert_deadline_reply(&output);
}

#[test]
fn a_local_deadline_retires_a_job_that_has_not_returned() {
    let live = epoch(3);
    let (event_tx, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let (job_tx, jobs) = mpsc::sync_channel(1);
    let lifecycle = Lifecycle::default();
    let mut output = Vec::new();
    let frame = request(live, 1, 1_000, None, vec![question()]);
    event_tx
        .send(Event::Received(frame, Instant::now()))
        .unwrap();
    serve(live, &events, &job_tx, &lifecycle, &mut output).unwrap();
    let dispatched = jobs.try_recv().expect("the native job was dispatched");
    assert!(
        dispatched
            .context
            .check()
            .unwrap_err()
            .is_deadline_exceeded()
    );
    assert!(lifecycle.native_running());
    assert_deadline_reply(&output);
}

fn assert_deadline_reply(bytes: &[u8]) {
    let (reply, _) = transport::read_control(&mut &*bytes)
        .unwrap()
        .expect("deadline reply");
    assert_eq!(reply.epoch(), epoch(3));
    assert_eq!(reply.request_id(), RequestId::new(1));
    let ControlBody::Reply(WireReply::AskBatch(answers)) = reply.into_body() else {
        panic!("expected a question reply");
    };
    let [WireQueryAnswer::ReadDate(WireResult::Engine(error))] = answers.as_slice() else {
        panic!("expected a typed deadline for the request");
    };
    assert!(error.clone().into_model().is_deadline_exceeded());
    assert_eq!(
        error.clone().into_model().to_string(),
        "engine request: deadline exceeded"
    );
}

#[test]
fn worker_panic_terminates_even_inside_catch_unwind() {
    const TEST: &str = "engine_worker::tests::worker_panic_terminates_even_inside_catch_unwind";
    if child_is(TEST) {
        install_panic_hook();
        let _ = std::panic::catch_unwind(|| panic!("deliberate worker panic"));
        panic!("worker panic survived");
    }
    let output = wait_for_test_child(test_child(TEST));
    assert_eq!(output.status.code(), Some(PANIC_EXIT_STATUS));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("deliberate worker panic"));
    assert!(!stderr.contains("worker panic survived"));
}

#[test]
fn closing_the_real_stdin_pipe_during_native_work_exits_the_child() {
    const TEST: &str =
        "engine_worker::tests::closing_the_real_stdin_pipe_during_native_work_exits_the_child";
    if child_is(TEST) {
        let lifecycle = Lifecycle::default();
        assert!(lifecycle.start_native());
        let (events, _received) = mpsc::sync_channel(EVENT_CAPACITY);
        // The child's stdout is the libtest harness. The stdin path is the real worker reader.
        read_stdin(&events, &lifecycle);
        panic!("active stdin EOF returned");
    }
    let mut child = test_child(TEST);
    drop(child.stdin.take().expect("owned pipe to close"));
    let output = wait_for_test_child(child);
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("active stdin EOF returned"));
}

#[test]
fn closing_stdin_retires_a_worker_blocked_in_a_real_stdout_reply() {
    const TEST: &str =
        "engine_worker::tests::closing_stdin_retires_a_worker_blocked_in_a_real_stdout_reply";
    const MARKER: &str = "dageist-stdout-backpressure-control";
    if child_is(TEST) {
        let lifecycle = Arc::new(Lifecycle::default());
        let (events, _received) = mpsc::sync_channel(EVENT_CAPACITY);
        let read_lifecycle = lifecycle.clone();
        thread::spawn(move || read_stdin(&events, &read_lifecycle));
        let answer = WireQueryAnswer::PatternGroups(WireResult::Value(vec![format!(
            "{MARKER}{}",
            "x".repeat(7 * 1024 * 1024),
        )]));
        write_reply(
            &mut io::stdout().lock(),
            &lifecycle,
            epoch(1),
            RequestId::new(1).expect("a request"),
            vec![answer],
        )
        .expect("the reader kept stdout open");
        panic!("stalled stdout write completed");
    }

    for truncated in [false, true] {
        let mut child = test_child(TEST);
        let mut stdout = child.stdout.take().expect("owned stdout pipe");
        let (started_tx, started_rx) = mpsc::sync_channel(1);
        let prefix_reader = thread::spawn(move || {
            let mut prefix = [0; 4096];
            let began_reply = stdout.read_exact(&mut prefix).is_ok()
                && prefix
                    .windows(MARKER.len())
                    .any(|part| part == MARKER.as_bytes());
            let _ = started_tx.send((stdout, began_reply));
        });
        let Ok((undrained_stdout, true)) = started_rx.recv_timeout(Duration::from_secs(5)) else {
            let _ = child.kill();
            let _ = child.wait();
            prefix_reader.join().expect("prefix reader exits");
            panic!("the child did not start writing its large reply");
        };
        prefix_reader.join().expect("prefix reader exits");
        let mut stdin = child.stdin.take().expect("owned stdin pipe");
        if truncated {
            let header = hello(
                epoch(1),
                PROTOCOL_VERSION,
                CompatibilityDigest::from_bytes([0; 32]),
                TimeZonePolicy::Validate,
            )
            .encode()
            .expect("a valid inbound frame")
            .header()
            .encode();
            stdin
                .write_all(&header[..header.len() - 1])
                .expect("a partial header");
        }
        drop(stdin);
        let output = wait_for_test_child_with_budget(child, Duration::from_secs(2));
        // Keep the read end open so the write stayed blocked until the worker retired.
        drop(undrained_stdout);
        assert_eq!(output.status.code(), Some(if truncated { 1 } else { 0 }));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(stderr.contains("reading the control header"), truncated);
        assert!(!stderr.contains("stalled stdout write completed"));
    }
}

fn child_is(name: &str) -> bool {
    std::env::var(CHILD_BODY).as_deref() == Ok(name)
}

fn test_child(name: &str) -> Child {
    Command::new(std::env::current_exe().expect("the test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads", "1"])
        .env(CHILD_BODY, name)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("test child starts")
}

fn wait_for_test_child(child: Child) -> Output {
    wait_for_test_child_with_budget(child, Duration::from_secs(5))
}

fn wait_for_test_child_with_budget(mut child: Child, budget: Duration) -> Output {
    let deadline = Instant::now() + budget;
    while Instant::now() < deadline {
        if child.try_wait().expect("test child status").is_some() {
            return child.wait_with_output().expect("test child output");
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("worker test child exceeded {budget:?}");
}
