use std::io::Read as _;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use dageist_engine_contract::wire::{
    Hello, RequestId, WireOperation, WireQuery, WireQueryAnswer, WireReply, WireRequest, WireResult,
};

use super::{
    dispatch::Pending,
    frames::Frames,
    operations::{MAX_QUESTIONS, Operation},
};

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
    assert!(matches!(
        negotiate(
            request(greeting, 1, 2_000, None, vec![]),
            compatibility,
            policy
        ),
        Err(WorkerError::Protocol("first control must be Hello"))
    ));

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
        let (actual_epoch, control, mismatch) = negotiate(
            hello(greeting, version, digest, offered_policy),
            compatibility,
            policy,
        )
        .expect("valid Hello shape");
        assert_eq!(actual_epoch, greeting);
        assert_eq!(mismatch, expected);
        assert_eq!(control.epoch(), greeting);
        assert_eq!(control.request_id(), None);
        let ControlBody::Welcome(welcome) = control.into_body() else {
            panic!("expected Welcome first");
        };
        assert_eq!(welcome.version, PROTOCOL_VERSION);
        assert_eq!(welcome.compatibility, compatibility);
        assert_eq!(welcome.time_zone_policy, policy);
        assert_eq!(
            welcome.capabilities,
            [Capability::Questions, Capability::Frames]
        );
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
            Pending::accept(control, now, live, 1, &Frames::new(live)),
            Err(WorkerError::Protocol(reason)) if reason == expected
        ));
    }
    let max = (0..MAX_QUESTIONS).map(|_| question()).collect();
    let pending = Pending::accept(
        request(live, 2, 1_000, None, max),
        now,
        live,
        1,
        &Frames::new(live),
    )
    .unwrap();
    assert_eq!(pending.deadline, now + Duration::from_secs(1));
    assert!(
        matches!(pending.operation, Operation::AskBatch(questions) if questions.len() == MAX_QUESTIONS)
    );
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
    serve_to_buffer(live, &events, &event_tx, &job_tx, &lifecycle, &mut output);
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
    serve_to_buffer(live, &events, &event_tx, &job_tx, &lifecycle, &mut output);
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
    serve_to_buffer(live, &events, &event_tx, &job_tx, &lifecycle, &mut output);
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

fn serve_to_buffer(
    epoch: Epoch,
    events: &Receiver<Event>,
    sender: &SyncSender<Event>,
    jobs: &SyncSender<operations::Job>,
    lifecycle: &Lifecycle,
    output: &mut Vec<u8>,
) {
    thread::scope(|threads| {
        let (writes, written) = mpsc::sync_channel(1);
        threads.spawn(move || transport::run_writer(output, written, sender, lifecycle));
        dispatch::serve(epoch, events, jobs, lifecycle, &writes, false).unwrap();
    });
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
        let reply = dispatch::reply(
            epoch(1),
            RequestId::new(1).expect("a request"),
            WireReply::AskBatch(vec![answer]),
        )
        .expect("a reply");
        transport::write_control(&mut io::stdout().lock(), &reply, &lifecycle)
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

mod streams {
    use std::io::{BufRead as _, BufReader};
    use std::process::ChildStdin;

    use dageist_engine_contract::LiteralValue;
    use dageist_engine_contract::wire::{
        ControlPacket, ControlStream, FrameKind, HandleKind, NativePath, StreamId, WireFileFormat,
        WireFrame, WireHandle, WireLiteralValue,
    };

    use super::*;

    const BEGIN: &[u8] = b"dageist worker stream test wire\n";

    struct Peer {
        child: Option<Child>,
        stdin: Option<ChildStdin>,
        messages: Receiver<Option<WireControl>>,
    }

    impl Peer {
        fn spawn(test: &str) -> Self {
            let mut child = test_child(test);
            let stdin = child.stdin.take();
            let mut stdout = BufReader::new(child.stdout.take().expect("child stdout"));
            let (sender, messages) = mpsc::sync_channel(4);
            thread::spawn(move || {
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match stdout.read_until(b'\n', &mut line) {
                        Ok(0) | Err(_) => return,
                        Ok(_) if line == BEGIN => break,
                        Ok(_) => {}
                    }
                }
                while let Ok(Some((control, _))) = transport::read_control(&mut stdout) {
                    if sender.send(Some(control)).is_err() {
                        return;
                    }
                }
                let _ = sender.send(None);
            });
            Self {
                child: Some(child),
                stdin,
                messages,
            }
        }

        fn send(&mut self, bytes: &[u8]) {
            self.stdin
                .as_mut()
                .expect("open stdin")
                .write_all(bytes)
                .expect("write to worker");
        }

        fn frame(&mut self, frame: &WireFrame) {
            self.send(&frame.header().encode());
            self.send(frame.payload());
        }

        fn control(&mut self, control: &WireControl) {
            self.frame(&control.encode().expect("a direct control"));
        }

        fn receive(&self) -> WireControl {
            self.messages
                .recv_timeout(Duration::from_secs(5))
                .expect("worker answer before the test timeout")
                .expect("worker answer before EOF")
        }

        fn start(&mut self, live: Epoch) {
            self.control(&hello(
                live,
                PROTOCOL_VERSION,
                dageist_catalog::compatibility_digest(),
                time_zone_policy(),
            ));
            let welcome = self.receive();
            assert_eq!(welcome.epoch(), live);
            assert!(matches!(welcome.into_body(), ControlBody::Welcome(_)));
        }

        fn finish(mut self) -> Output {
            // The caller controls whether stdin is still held open during wait.
            wait_for_test_child(self.child.take().expect("owned worker"))
        }
    }

    impl Drop for Peer {
        fn drop(&mut self) {
            if let Some(child) = &mut self.child {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn begin_body() {
        let mut output = io::stdout().lock();
        output.write_all(b"\n").expect("start test wire marker");
        output.write_all(BEGIN).expect("test wire marker");
        output.flush().expect("flush test wire marker");
    }

    fn large_request(live: Epoch, id: u64, remaining_ms: u64, stream: StreamId) -> ControlPacket {
        let value = LiteralValue::String("g".repeat(8 * 1024 * 1024));
        let query = WireQuery::LiteralDtype {
            value: WireLiteralValue::from_model(&value),
        };
        let control = request(live, id, remaining_ms, None, vec![query]);
        let packet = ControlPacket::encode(&control, stream).expect("bounded packet");
        assert_eq!(packet.stream_id(), Some(stream));
        packet
    }

    #[test]
    fn rejects_wrong_kind_header_before_reading_a_direct_control_body() {
        wrong_kind_header(
            "engine_worker::tests::streams::rejects_wrong_kind_header_before_reading_a_direct_control_body",
            false,
        );
    }

    #[test]
    fn rejects_wrong_kind_header_before_reading_a_granted_transfer_body() {
        wrong_kind_header(
            "engine_worker::tests::streams::rejects_wrong_kind_header_before_reading_a_granted_transfer_body",
            true,
        );
    }

    fn wrong_kind_header(test: &str, receiving: bool) {
        if child_is(test) {
            begin_body();
            exit_worker(run());
        }

        let live = epoch(35);
        let mut peer = Peer::spawn(test);
        peer.start(live);
        let (wrong, diagnostic) = if receiving {
            let declaration = WireControl::new(
                live,
                RequestId::new(1),
                ControlBody::Transfer(ControlStream {
                    stream: StreamId::new(1).expect("a stream"),
                    length: u64::try_from(FrameKind::Control.payload_limit()).unwrap() + 1,
                    remaining_ms: Some(30_000),
                }),
            )
            .expect("a valid transfer declaration");
            peer.control(&declaration);
            (
                request(live, 2, 30_000, None, vec![])
                    .encode()
                    .expect("a control frame"),
                "a chunk requires a binary frame",
            )
        } else {
            (
                WireFrame::new(FrameKind::BinaryChunk, vec![0]).expect("a binary frame"),
                "a control message requires a control frame",
            )
        };

        assert!(wrong.header().payload_len() > 0);
        peer.send(&wrong.header().encode());
        assert!(peer.stdin.is_some());
        let output = peer.finish();
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains(diagnostic));
    }

    #[test]
    fn expires_partial_chunk_without_waiting_for_stdin_eof() {
        const TEST: &str =
            "engine_worker::tests::streams::expires_partial_chunk_without_waiting_for_stdin_eof";
        if child_is(TEST) {
            begin_body();
            exit_worker(run());
        }
        let live = epoch(31);
        let stream = StreamId::new(9).expect("nonzero stream ID");
        let mut packet = large_request(live, 5, 100, stream);
        let declaration = packet.next_frame().unwrap().expect("the declaration");
        let chunk = packet.next_frame().unwrap().expect("the first chunk");
        assert_eq!(chunk.header().kind(), FrameKind::BinaryChunk);
        let mut peer = Peer::spawn(TEST);
        peer.start(live);
        peer.frame(&declaration);
        let header = chunk.header().encode();
        peer.send(&header[..header.len() / 2]);

        let notice = peer.receive();
        assert_eq!(notice.epoch(), live);
        assert_eq!(notice.request_id(), RequestId::new(5));
        assert!(matches!(
            notice.into_body(),
            ControlBody::TransferExpired { stream: id } if id == stream
        ));
        assert!(peer.stdin.is_some());
        let output = peer.finish();
        assert!(output.status.success());
    }

    #[test]
    fn boundary_eof_during_a_declared_transfer_fails_before_native_dispatch() {
        const TEST: &str = "engine_worker::tests::streams::boundary_eof_during_a_declared_transfer_fails_before_native_dispatch";
        if child_is(TEST) {
            begin_body();
            exit_worker(run());
        }
        let live = epoch(32);
        let stream = StreamId::new(19).expect("nonzero stream ID");
        let mut packet = large_request(live, 3, 10_000, stream);
        let mut peer = Peer::spawn(TEST);
        peer.start(live);
        peer.frame(&packet.next_frame().unwrap().expect("the declaration"));
        drop(peer.stdin.take().expect("owned pipe"));
        assert!(
            peer.messages
                .recv_timeout(Duration::from_secs(5))
                .expect("worker closes stdout")
                .is_none()
        );
        let output = peer.finish();
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("control transfer"));
    }

    #[test]
    fn admits_one_next_transfer_before_the_previous_reply_ack() {
        const TEST: &str =
            "engine_worker::tests::streams::admits_one_next_transfer_before_the_previous_reply_ack";
        let live = epoch(33);
        if child_is(TEST) {
            begin_body();
            exit_worker(delayed_ack_connection(live, |event| {
                matches!(event, Event::Reassembled(_))
            }));
        }
        let mut peer = Peer::spawn(TEST);
        peer.control(&request(live, 1, 5_000, None, vec![question()]));
        let reply = peer.receive();
        assert_eq!(reply.request_id(), RequestId::new(1));
        assert!(matches!(
            reply.into_body(),
            ControlBody::Reply(WireReply::AskBatch(answers)) if matches!(answers.as_slice(),
                [WireQueryAnswer::ReadDate(WireResult::Value(value))] if value == "2026-03-03")
        ));

        let stream = StreamId::new(20).expect("nonzero stream ID");
        let mut packet = large_request(live, 2, 5_000, stream);
        while let Some(frame) = packet.next_frame().expect("bounded packet frames") {
            peer.frame(&frame);
        }
        let reply = peer.receive();
        assert_eq!(reply.epoch(), live);
        assert_eq!(reply.request_id(), RequestId::new(2));
        assert!(matches!(
            reply.into_body(),
            ControlBody::Reply(WireReply::AskBatch(answers)) if matches!(answers.as_slice(),
                [WireQueryAnswer::LiteralDtype(WireResult::Value(Some(_)))])
        ));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn a_frame_admitted_before_writer_ack_survives_a_release() {
        const TEST: &str =
            "engine_worker::tests::streams::a_frame_admitted_before_writer_ack_survives_a_release";
        let live = epoch(36);
        if child_is(TEST) {
            begin_body();
            exit_worker(delayed_ack_connection(live, |event| {
                matches!(
                    event,
                    Event::Received(control, _) if matches!(control.body(), ControlBody::Release(_))
                )
            }));
        }

        let mut peer = Peer::spawn(TEST);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/corpus/timing/documents.parquet");
        let scan = || WireOperation::Scan {
            path: NativePath::from_path(&path).expect("native fixture path"),
            format: WireFileFormat::Parquet,
        };
        peer.control(&operation_request(live, 1, scan()));
        let handle = scan_handle(peer.receive(), live, 1);

        // The test writer withholds the first reply's acknowledgement until
        // both this Schema and the following Release are queued in that order.
        peer.control(&operation_request(
            live,
            2,
            WireOperation::Schema { frame: handle },
        ));
        peer.control(&release(live, vec![handle, handle]));
        let schema_reply = peer.receive();
        assert_eq!(schema_reply.epoch(), live);
        assert_eq!(schema_reply.request_id(), RequestId::new(2));
        let ControlBody::Reply(WireReply::Schema(WireResult::Value(schema))) =
            schema_reply.into_body()
        else {
            panic!("the admitted frame should remain pinned through Release");
        };
        assert!(
            schema
                .into_model()
                .expect("ordered schema")
                .get("document_id")
                .is_some()
        );

        peer.control(&operation_request(
            live,
            3,
            WireOperation::Columns { frame: handle },
        ));
        assert_missing_frame(peer.receive(), live, 3);

        peer.control(&release(live, vec![handle]));
        peer.control(&operation_request(live, 4, scan()));
        let replacement = scan_handle(peer.receive(), live, 4);
        assert!(replacement.token() > handle.token());

        let never_issued = WireHandle::new(
            live,
            std::num::NonZeroU64::new(replacement.token().get() + 1).expect("another token"),
            HandleKind::Frame,
        );
        peer.control(&operation_request(
            live,
            5,
            WireOperation::Columns {
                frame: never_issued,
            },
        ));
        assert_missing_frame(peer.receive(), live, 5);

        peer.control(&request(live, 6, 5_000, None, vec![question()]));
        let followup = peer.receive();
        assert_eq!(followup.epoch(), live);
        assert_eq!(followup.request_id(), RequestId::new(6));
        assert!(matches!(
            followup.into_body(),
            ControlBody::Reply(WireReply::AskBatch(_))
        ));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    fn operation_request(epoch: Epoch, id: u64, operation: WireOperation) -> WireControl {
        WireControl::new(
            epoch,
            RequestId::new(id),
            ControlBody::Request(WireRequest {
                remaining_ms: 5_000,
                parent_document: None,
                operation,
            }),
        )
        .expect("an addressed operation")
    }

    fn release(epoch: Epoch, handles: Vec<WireHandle>) -> WireControl {
        WireControl::new(epoch, None, ControlBody::Release(handles)).expect("a release batch")
    }

    fn scan_handle(control: WireControl, epoch: Epoch, id: u64) -> WireHandle {
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), RequestId::new(id));
        let ControlBody::Reply(WireReply::Scan(WireResult::Value(handle))) = control.into_body()
        else {
            panic!("expected a frame from the fixture scan");
        };
        assert_eq!(handle.epoch(), epoch);
        assert_eq!(handle.kind(), HandleKind::Frame);
        handle
    }

    fn assert_missing_frame(control: WireControl, epoch: Epoch, id: u64) {
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), RequestId::new(id));
        let ControlBody::Reply(WireReply::Columns(WireResult::Rejected(error))) =
            control.into_body()
        else {
            panic!("expected a typed rejection for an invalid frame token");
        };
        assert!(
            error
                .into_model()
                .to_string()
                .contains("unknown or released frame token")
        );
    }

    fn delayed_ack_connection(live: Epoch, unblock: fn(&Event) -> bool) -> Result<(), WorkerError> {
        let lifecycle = Arc::new(Lifecycle::default());
        let (events, incoming) = mpsc::sync_channel(EVENT_CAPACITY);
        let (read_events, read_incoming) = mpsc::sync_channel(EVENT_CAPACITY);
        let (release, delay) = mpsc::sync_channel(1);

        let reader_lifecycle = Arc::clone(&lifecycle);
        thread::spawn(move || read_stdin(&read_events, &reader_lifecycle));
        let relay_events = events.clone();
        thread::spawn(move || {
            for event in read_incoming {
                let ready = unblock(&event);
                if relay_events.send(event).is_err() {
                    return;
                }
                if ready {
                    // Queue the triggering input before letting the writer
                    // queue the acknowledgement for its preceding reply.
                    let _ = release.try_send(());
                }
            }
        });

        let (writes, write_rx) = mpsc::sync_channel::<WireControl>(1);
        let write_events = events.clone();
        let write_lifecycle = Arc::clone(&lifecycle);
        thread::spawn(move || {
            let mut stdout = io::stdout().lock();
            for control in write_rx {
                let result = transport::write_control(&mut stdout, &control, &write_lifecycle);
                if control.request_id() == RequestId::new(1) && matches!(result, Ok(true)) {
                    delay
                        .recv_timeout(Duration::from_secs(5))
                        .expect("read the next input before acknowledging");
                }
                if !send_event(&write_events, &write_lifecycle, Event::Written(result)) {
                    return;
                }
            }
        });

        let (jobs, job_rx) = mpsc::sync_channel(1);
        let work_lifecycle = Arc::clone(&lifecycle);
        let native = thread::spawn(move || {
            operations::run(job_rx, &events, &work_lifecycle, time_zone_policy())
        });
        let result = dispatch::serve(live, &incoming, &jobs, &lifecycle, &writes, false);
        drop(jobs);
        native.join().expect("native questions stop");
        terminal_result(&lifecycle, result)
    }
}
