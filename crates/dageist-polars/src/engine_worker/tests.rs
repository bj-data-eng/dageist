use std::io::{Read, Write};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use dageist_engine_contract::wire::{
    Hello, RequestId, StoppableCall, TransferRole, WireDocumentTurn, WireOperation, WireQuery,
    WireQueryAnswer, WireReply, WireRequest, WireResult,
};

use super::{dispatch::Pending, operations::Operation, resources::Resources};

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
    question: WireQuery,
) -> WireControl {
    WireControl::new(
        epoch,
        RequestId::new(id),
        ControlBody::Request(WireRequest {
            remaining_ms,
            parent_document: parent_document.map(|request| WireDocumentTurn {
                request,
                ordinal: 0,
            }),
            operation: WireOperation::Ask(question),
        }),
    )
    .expect("a request")
}

/// A request that needs no native work: the worker answers it itself.
fn inline_request(epoch: Epoch, id: u64, remaining_ms: u64) -> WireControl {
    WireControl::new(
        epoch,
        RequestId::new(id),
        ControlBody::Request(WireRequest {
            remaining_ms,
            parent_document: None,
            operation: WireOperation::Memory,
        }),
    )
    .expect("a request")
}

fn question() -> WireQuery {
    WireQuery::ParseDate {
        date: "2026-03-03".to_owned(),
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
        negotiate(inline_request(greeting, 1, 2_000), compatibility, policy),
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
            [
                Capability::Questions,
                Capability::Frames,
                Capability::Tables,
                Capability::Documents
            ]
        );
    }
}

#[test]
fn admission_checks_epoch_increasing_ids_and_parent() {
    let live = epoch(3);
    let now = Instant::now();
    let invalid = [
        (
            inline_request(epoch(4), 2, 1_000),
            "control has the wrong epoch",
        ),
        (inline_request(live, 1, 1_000), "request IDs must increase"),
        (
            request(live, 2, 1_000, RequestId::new(1), question()),
            "document requests are unavailable",
        ),
    ];
    for (control, expected) in invalid {
        assert!(matches!(
            Pending::accept(control, now, live, 1, &Resources::new(live)),
            Err(WorkerError::Protocol(reason)) if reason == expected
        ));
    }
    let pending = Pending::accept(
        request(live, 2, 1_000, None, question()),
        now,
        live,
        1,
        &Resources::new(live),
    )
    .unwrap();
    assert_eq!(pending.deadline, now + Duration::from_secs(1));
    assert!(matches!(
        pending.operation,
        Operation::Ask(WireQuery::ParseDate { .. })
    ));
}

#[test]
fn a_memory_request_and_idle_eof_never_start_the_native_lane() {
    let live = epoch(3);
    let (event_tx, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let (job_tx, jobs) = mpsc::sync_channel(1);
    event_tx
        .send(Event::Received(
            inline_request(live, 1, 2_000),
            Instant::now(),
            ResumeInput::detached(),
        ))
        .unwrap();
    event_tx.send(Event::InputEnded).unwrap();
    let mut output = Vec::new();
    let lifecycle = Arc::new(Lifecycle::default());
    serve_to_buffer(live, &events, &event_tx, &job_tx, &lifecycle, &mut output);
    assert!(!lifecycle.native_running());
    assert!(jobs.try_recv().is_err());
    let (reply, _) = transport::read_control(&mut output.as_slice())
        .unwrap()
        .expect("memory reply");
    assert_eq!(reply.request_id(), RequestId::new(1));
    assert!(matches!(
        reply.into_body(),
        ControlBody::Reply(WireReply::Memory(_))
    ));
}

#[test]
fn zero_budget_returns_typed_deadline_before_starting_native_work() {
    let live = epoch(3);
    let (event_tx, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let (job_tx, jobs) = mpsc::sync_channel(1);
    event_tx
        .send(Event::Received(
            request(live, 1, 0, None, question()),
            Instant::now(),
            ResumeInput::detached(),
        ))
        .unwrap();
    let mut output = Vec::new();
    let lifecycle = Arc::new(Lifecycle::default());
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
    let lifecycle = Arc::new(Lifecycle::default());
    let mut output = Vec::new();
    let frame = request(live, 1, 1_000, None, question());
    event_tx
        .send(Event::Received(
            frame,
            Instant::now(),
            ResumeInput::detached(),
        ))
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
    assert_eq!(dispatched.permit.request_id(), RequestId::new(1).unwrap());
    assert!(lifecycle.native_running());
    drop(dispatched);
    assert!(!lifecycle.native_running());
    assert_deadline_reply(&output);
}

/// A request for the worker's memory, which the worker answers itself.
fn memory_request(epoch: Epoch, id: u64) -> WireControl {
    WireControl::new(
        epoch,
        RequestId::new(id),
        ControlBody::Request(WireRequest {
            remaining_ms: 5_000,
            parent_document: None,
            operation: WireOperation::Memory,
        }),
    )
    .expect("a request")
}

#[test]
fn a_memory_request_is_answered_while_a_native_job_has_not_returned() {
    let live = epoch(3);
    let (event_tx, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let (job_tx, jobs) = mpsc::sync_channel(1);
    let lifecycle = Arc::new(Lifecycle::default());
    let mut output = Vec::new();
    // The first request is a native job that the test never runs, so that it holds its lane until
    // its deadline ends it. The memory is asked of the worker after it, in the same turn.
    for control in [
        request(live, 1, 500, None, question()),
        memory_request(live, 2),
    ] {
        event_tx
            .send(Event::Received(
                control,
                Instant::now(),
                ResumeInput::detached(),
            ))
            .unwrap();
    }

    serve_to_buffer(live, &events, &event_tx, &job_tx, &lifecycle, &mut output);

    let dispatched = jobs.try_recv().expect("the native job was dispatched");
    assert_eq!(dispatched.permit.request_id(), RequestId::new(1).unwrap());
    assert!(
        jobs.try_recv().is_err(),
        "the memory request took a native lane"
    );
    let mut written = output.as_slice();
    let (first, _) = transport::read_control(&mut written)
        .unwrap()
        .expect("the first reply");
    assert_eq!(first.request_id(), RequestId::new(2));
    assert!(matches!(
        first.into_body(),
        ControlBody::Reply(WireReply::Memory(_))
    ));
    let (second, _) = transport::read_control(&mut written)
        .unwrap()
        .expect("the deadline of the job that was held");
    assert_eq!(second.request_id(), RequestId::new(1));
    assert!(matches!(
        second.into_body(),
        ControlBody::Reply(WireReply::Ask(_))
    ));
}

fn serve_to_buffer(
    epoch: Epoch,
    events: &Receiver<Event>,
    sender: &SyncSender<Event>,
    jobs: &SyncSender<operations::Job>,
    lifecycle: &Arc<Lifecycle>,
    output: &mut Vec<u8>,
) {
    thread::scope(|threads| {
        let (writes, written) = mpsc::sync_channel(1);
        threads.spawn(move || transport::run_writer(output, written, sender, lifecycle));
        dispatch::serve(
            epoch,
            events,
            |job| {
                jobs.try_send(job)
                    .map_err(|_| WorkerError::Protocol("native test lane unavailable"))
            },
            lifecycle,
            &writes,
            false,
            None,
        )
        .unwrap();
    });
}

fn assert_deadline_reply(bytes: &[u8]) {
    let (reply, _) = transport::read_control(&mut &*bytes)
        .unwrap()
        .expect("deadline reply");
    assert_eq!(reply.epoch(), epoch(3));
    assert_eq!(reply.request_id(), RequestId::new(1));
    let ControlBody::Reply(WireReply::Ask(answer)) = reply.into_body() else {
        panic!("expected a question reply");
    };
    let WireQueryAnswer::ParseDate(WireResult::Engine(error)) = &answer else {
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
        panics::install_hook();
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
        let lifecycle = Arc::new(Lifecycle::default());
        let _permit = lifecycle
            .start_native(RequestId::new(1).unwrap())
            .unwrap()
            .expect("the native request owns its permit");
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
        let reply = dispatch::publication::reply(
            epoch(1),
            RequestId::new(1).expect("a request"),
            WireReply::Ask(answer),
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

fn test_command(name: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().expect("the test executable"));
    command
        .args(["--exact", name, "--nocapture", "--test-threads", "1"])
        .env(CHILD_BODY, name)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn test_child(name: &str) -> Child {
    test_command(name).spawn().expect("test child starts")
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
    use dageist_engine_contract::{
        DocumentRuns, FrameRows, FrameScans, Previews, SampleTables, StoredTables,
    };
    use std::io::{BufRead as _, BufReader};
    use std::process::ChildStdin;

    use dageist_engine_contract::wire::{
        ChunkAddress, ControlPacket, ControlStream, FRAME_HEADER_LEN, FrameHeader, FrameKind,
        HandleKind, NativePath, StreamId, WireChunk, WireFileFormat, WireFrame, WireHandle,
        WireInput, WireInputError, WireInputs, WireListOrigin, WireLiteralValue, WireScalar,
        WireTableRef,
    };
    use dageist_engine_contract::{
        Dtype, InputKind, LiteralValue, Origin, Scalar, ScalarValue, TimeZonePolicy,
    };

    use super::*;

    const BEGIN: &[u8] = b"dageist worker stream test wire\n";

    fn read_peer_frame(reader: &mut impl Read) -> Option<WireFrame> {
        let mut bytes = [0; FRAME_HEADER_LEN];
        reader.read_exact(&mut bytes).ok()?;
        let header = FrameHeader::decode(bytes).ok()?;
        let mut payload = vec![0; header.payload_len()];
        reader.read_exact(&mut payload).ok()?;
        header.finish(payload).ok()
    }

    struct Peer {
        child: Option<Child>,
        stdin: Option<ChildStdin>,
        messages: Receiver<Option<WireFrame>>,
    }

    impl Peer {
        fn spawn(test: &str) -> Self {
            Self::from_child(test_child(test))
        }

        fn spawn_with_checkpoints(test: &str, gates: &CheckpointLocks) -> Self {
            let child = test_command(test)
                .env(CheckpointLocks::ENV, &gates.0)
                .spawn()
                .expect("test child starts with checkpoint locks");
            Self::from_child(child)
        }

        fn from_child(mut child: Child) -> Self {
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
                while let Some(frame) = read_peer_frame(&mut stdout) {
                    if sender.send(Some(frame)).is_err() {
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
            WireControl::decode(&self.receive_frame()).expect("a direct worker control")
        }

        fn receive_frame(&self) -> WireFrame {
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
        let control = request(live, id, remaining_ms, None, query);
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
                    role: TransferRole::Request,
                }),
            )
            .expect("a valid transfer declaration");
            peer.control(&declaration);
            (
                inline_request(live, 2, 30_000)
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
                matches!(event, Event::Reassembled(..))
            }));
        }
        let mut peer = Peer::spawn(TEST);
        peer.control(&request(live, 1, 5_000, None, question()));
        let reply = peer.receive();
        assert_eq!(reply.request_id(), RequestId::new(1));
        assert!(matches!(
            reply.into_body(),
            ControlBody::Reply(WireReply::Ask(
                WireQueryAnswer::ParseDate(WireResult::Value(value))
            )) if value == "2026-03-03"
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
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::LiteralDtype(
                WireResult::Value(Some(_))
            )))
        ));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn native_schema_resolution_emits_its_first_walk_after_a_real_scan() {
        use dageist_engine_contract::wire::{
            WireContinuation, WireDecision, WireDocumentExecution, WireDocumentMode,
            WireDocumentRequest, WireStepId,
        };
        use dageist_engine_contract::{Field, Schema, StepId};

        const TEST: &str = "engine_worker::tests::streams::native_schema_resolution_emits_its_first_walk_after_a_real_scan";
        let live = epoch(57);
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_observers(
                live,
                None,
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        let source = three_row_source();
        let expected_schema =
            Schema::try_from_columns(vec![Field::new("a", Dtype::Int64)]).unwrap();

        let mut peer = Peer::spawn(TEST);
        let frame = scan_checkpoint_source(&mut peer, live, &source);

        let plan = 2;
        let first_step = StepId::new("first").unwrap();
        peer.control(&operation_request(
            live,
            plan,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source: frame },
                steps: vec![WireStepId::from_model(&first_step)],
                inputs: WireInputs(Vec::new()),
            }),
        ));
        let first = peer
            .messages
            .recv_timeout(Duration::from_secs(5))
            .expect(
                "the native schema resolution reaches the first Walk before the fixture timeout",
            )
            .expect("the native schema resolution emits its first Walk before EOF");
        let first = WireControl::decode(&first).unwrap();
        assert_eq!(first.epoch(), live);
        assert_eq!(first.request_id(), RequestId::new(plan));
        let ControlBody::Walk(first) = first.into_body() else {
            panic!("expected the first actual native schema resolution Walk");
        };
        assert_eq!((first.index, first.ordinal), (0, 0));
        assert_eq!(first.id.into_model().unwrap(), first_step);
        assert_eq!(first.schema.into_model().unwrap(), expected_schema);

        peer.control(
            &WireControl::new(
                live,
                RequestId::new(plan),
                ControlBody::Decide(WireContinuation {
                    remaining_ms: 5_000,
                    ordinal: 0,
                    decision: WireDecision::Stop {},
                }),
            )
            .unwrap(),
        );
        let result = peer.receive();
        assert_eq!(result.epoch(), live);
        assert_eq!(result.request_id(), RequestId::new(plan));
        let ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source,
                steps,
                output,
            },
        )))) = result.into_body()
        else {
            panic!("editor Stop must return the ordinary schema resolution report");
        };
        assert_eq!(source.into_model().unwrap(), expected_schema);
        assert!(steps.is_empty());
        assert!(output.is_none());
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn native_schema_resolution_sends_the_ordered_large_schema_as_a_walk_packet() {
        use crate::InProcessEngine;
        use dageist_engine_contract::wire::{
            TransferRole, WireCall, WireContinuation, WireDecision, WireDocumentExecution,
            WireDocumentMode, WireDocumentRequest, WireNativeOutcome, WireStepId, WireWalkTurn,
        };
        use dageist_engine_contract::{
            Call, DocumentExecution, DocumentGate, DocumentMode, EngineError, FileFormat, Inputs,
            NamedArgument, RequestContext, Schema, StepDecision, StepId, Value, WalkTurn,
        };

        const TEST: &str = "engine_worker::tests::streams::native_schema_resolution_sends_the_ordered_large_schema_as_a_walk_packet";
        let live = epoch(60);
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_observers(
                live,
                None,
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        struct StopAtWideSchema<'a> {
            epoch: Epoch,
            parent: RequestId,
            step: &'a StepId,
            schema: &'a Schema,
            saw_walk: bool,
        }

        impl<'doc> DocumentGate<'doc> for StopAtWideSchema<'_> {
            fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
                assert!(!self.saw_walk);
                self.saw_walk = true;
                assert_eq!((turn.index, turn.ordinal), (0, 0));
                assert_eq!(turn.id, self.step);
                assert_eq!(turn.schema, self.schema);
                let walk = WireControl::new(
                    self.epoch,
                    Some(self.parent),
                    ControlBody::Walk(WireWalkTurn::from_model(&turn).unwrap()),
                )
                .unwrap();
                assert!(matches!(
                    walk.encode(),
                    Err(ControlError::PayloadLimit { limit, .. })
                        if limit == FrameKind::Control.payload_limit()
                ));
                Ok(StepDecision::Stop)
            }
        }

        let (source, expected) = wide_schema_resolution_source();

        let parent = RequestId::new(2).unwrap();
        let step = StepId::new("wide-schema").unwrap();
        {
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(60));
            let scanned = engine
                .scan(&request, &source.0, FileFormat::Parquet)
                .unwrap();
            let mut gate = StopAtWideSchema {
                epoch: live,
                parent,
                step: &step,
                schema: &expected,
                saw_walk: false,
            };
            let Some(DocumentExecution::Report {
                source,
                steps,
                output,
            }) = engine
                .execute_document(
                    &request,
                    &Inputs::default(),
                    DocumentMode::SchemaResolution {
                        source: &scanned,
                        stop: &|| false,
                    },
                    std::slice::from_ref(&step),
                    &mut gate,
                )
                .unwrap()
            else {
                panic!("expected the stopped in-process schema resolution report");
            };
            assert!(gate.saw_walk);
            assert_eq!(source, expected);
            assert!(steps.is_empty());
            assert!(output.is_none());
        }

        let next = StepId::new("still-wide").unwrap();
        let mut peer = Peer::spawn(TEST);
        let frame = scan_checkpoint_source(&mut peer, live, &source);
        peer.control(
            &WireControl::new(
                live,
                Some(parent),
                ControlBody::Request(WireRequest {
                    remaining_ms: 30_000,
                    parent_document: None,
                    operation: WireOperation::Document(WireDocumentRequest {
                        mode: WireDocumentMode::SchemaResolution { source: frame },
                        steps: [&step, &next]
                            .into_iter()
                            .map(WireStepId::from_model)
                            .collect(),
                        inputs: WireInputs(Vec::new()),
                    }),
                }),
            )
            .unwrap(),
        );

        let receive_packet = |peer: &Peer, role: TransferRole| {
            let read = || {
                peer.messages
                    .recv_timeout(Duration::from_secs(15))
                    .expect("the native schema resolution packet frame arrives before the fixture deadline")
                    .expect("the native schema resolution emits the packet before EOF")
            };
            let announced = WireControl::decode(&read()).unwrap();
            assert_eq!(announced.epoch(), live);
            assert_eq!(announced.request_id(), Some(parent));
            let ControlBody::Transfer(metadata) = announced.into_body() else {
                panic!("expected a multipart schema resolution control");
            };
            assert_eq!(metadata.role, role);
            assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
            let mut packet = ControlTransfer::new(live, parent, metadata, role).unwrap();
            loop {
                if let Some(control) = packet.push(&read()).unwrap() {
                    return (metadata.stream, control);
                }
            }
        };
        let first_call = Call::from_parts(
            "LazyFrame.head",
            vec![NamedArgument::new("n", Value::Integer(1))],
        );
        let mut streams = Vec::new();
        for (ordinal, step) in [(0, &step), (1, &next)] {
            let (stream, walk) = receive_packet(&peer, TransferRole::Walk { ordinal });
            streams.push(stream);
            let ControlBody::Walk(walk) = walk.into_body() else {
                panic!("expected the reassembled native schema resolution Walk");
            };
            assert_eq!((walk.index, walk.ordinal), (ordinal, ordinal));
            assert_eq!(&walk.id.into_model().unwrap(), step);
            assert_eq!(walk.schema.into_model().unwrap(), expected);

            let decision = if ordinal == 0 {
                WireDecision::Allow {
                    index: ordinal,
                    id: WireStepId::from_model(step),
                    ordinal,
                    call: WireCall::from_model(&first_call).unwrap(),
                    methods: Vec::new(),
                    unjudged: false,
                }
            } else {
                WireDecision::Stop {}
            };
            peer.control(
                &WireControl::new(
                    live,
                    Some(parent),
                    ControlBody::Decide(WireContinuation {
                        remaining_ms: 15_000,
                        ordinal,
                        decision,
                    }),
                )
                .unwrap(),
            );
        }
        // The terminal report also carries the full source schema. All three
        // packets share the parent request, and their stream IDs differ.
        let (terminal, report) = receive_packet(&peer, TransferRole::Reply);
        streams.push(terminal);
        assert_eq!(
            streams
                .into_iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            3
        );
        let ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source,
                steps,
                output,
            },
        )))) = report.into_body()
        else {
            panic!("expected the stopped worker schema resolution report");
        };
        assert_eq!(source.into_model().unwrap(), expected);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].index, 0);
        assert_eq!(steps[0].id.clone().into_model().unwrap(), step);
        assert!(matches!(steps[0].outcome, WireNativeOutcome::Valid { .. }));
        assert!(output.is_none());
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    fn wide_schema_resolution_source() -> (SourceCopy, dageist_engine_contract::Schema) {
        use dageist_engine_contract::{Field, Schema};
        use polars::prelude::{DataFrame, IntoColumn, NamedFrom, ParquetWriter, Series};

        // A valid Parquet schema just above the wire boundary, using one ordinary row.
        let padding = "s".repeat(FrameKind::Control.payload_limit() / 32);
        let names: Vec<_> = (0..32)
            .map(|index| format!("f{index:02}-{padding}"))
            .collect();
        let expected = Schema::try_from_columns(
            std::iter::once(Field::new("n", Dtype::Int64))
                .chain(
                    names
                        .iter()
                        .map(|name| Field::new(name.as_str(), Dtype::String)),
                )
                .collect(),
        )
        .unwrap();
        let columns = std::iter::once(Series::new("n".into(), [7_i64]).into_column())
            .chain(
                names
                    .iter()
                    .map(|name| Series::new(name.as_str().into(), ["sample"]).into_column()),
            )
            .collect();
        let source = SourceCopy::new();
        ParquetWriter::new(std::fs::File::create(&source.0).unwrap())
            .finish(&mut DataFrame::new(1, columns).unwrap())
            .unwrap();
        (source, expected)
    }

    #[test]
    fn a_started_walk_packet_retires_at_its_original_cutoff() {
        use dageist_engine_contract::StepId;
        use dageist_engine_contract::wire::{
            TransferRole, WireDocumentMode, WireDocumentRequest, WireDocumentTurn, WireStepId,
        };

        const TEST: &str =
            "engine_worker::tests::streams::a_started_walk_packet_retires_at_its_original_cutoff";
        let live = epoch(61);
        let parent = RequestId::new(2).unwrap();
        let turn = WireDocumentTurn {
            request: parent,
            ordinal: 0,
        };
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_writer(
                live,
                None,
                operations::NativePool::enable_document_schema_resolutions,
                move |writer, stdout, command, lifecycle| {
                    if command.scope() == transport::WriteScope::Walk(turn) {
                        writer.handle(
                            command,
                            &mut HoldAfterFirstFrame {
                                output: stdout,
                                header_flushed: false,
                            },
                            lifecycle,
                        )
                    } else {
                        writer.handle(command, stdout, lifecycle)
                    }
                },
            ));
        }

        let (source, _) = wide_schema_resolution_source();
        let mut peer = Peer::spawn(TEST);
        let frame = scan_checkpoint_source(&mut peer, live, &source);
        peer.control(
            &WireControl::new(
                live,
                Some(parent),
                ControlBody::Request(WireRequest {
                    remaining_ms: 4_000,
                    parent_document: None,
                    operation: WireOperation::Document(WireDocumentRequest {
                        mode: WireDocumentMode::SchemaResolution { source: frame },
                        steps: vec![WireStepId::from_model(&StepId::new("held-walk").unwrap())],
                        inputs: WireInputs(Vec::new()),
                    }),
                }),
            )
            .unwrap(),
        );
        let announced = peer.receive();
        assert_eq!(announced.epoch(), live);
        assert_eq!(announced.request_id(), Some(parent));
        let ControlBody::Transfer(metadata) = announced.into_body() else {
            panic!("expected the real Walk to start writing its packet");
        };
        assert_eq!(metadata.role, TransferRole::Walk { ordinal: 0 });
        assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
        assert!(
            peer.messages
                .recv_timeout(Duration::from_secs(6))
                .expect("the worker enforces the schema resolution cutoff with a held writer")
                .is_none()
        );
        // The peer keeps stdin open; neither EOF nor a portable-client timer
        // can retire this worker. No stale body or second terminal was read.
        assert!(peer.finish().status.success());
    }

    #[test]
    fn native_schema_resolution_consumes_the_large_utf8_decision_before_resolving_the_schema() {
        use crate::InProcessEngine;
        use dageist_engine_contract::wire::{
            TransferRole, WireCall, WireContinuation, WireDecision, WireDocumentExecution,
            WireDocumentMode, WireDocumentRequest, WireNativeOutcome, WireStepId,
        };
        use dageist_engine_contract::{
            AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, EngineError,
            Expression, Field, FileFormat, Inputs, NamedArgument, RequestContext, Root, Schema,
            StepDecision, StepId, Value, WalkTurn,
        };

        const TEST: &str = "engine_worker::tests::streams::native_schema_resolution_consumes_the_large_utf8_decision_before_resolving_the_schema";
        let live = epoch(62);
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_observers(
                live,
                None,
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        struct LiteralGate<'doc> {
            step: &'doc StepId,
            schema: &'doc Schema,
            call: &'doc Call,
            saw_walk: bool,
        }

        impl<'doc> DocumentGate<'doc> for LiteralGate<'doc> {
            fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
                assert!(!self.saw_walk);
                self.saw_walk = true;
                assert_eq!((turn.index, turn.ordinal), (0, 0));
                assert_eq!(turn.id, self.step);
                assert_eq!(turn.schema, self.schema);
                Ok(StepDecision::Allow(AllowedStep {
                    index: 0,
                    id: self.step,
                    ordinal: 0,
                    call: self.call,
                    methods: &[],
                    unjudged: false,
                }))
            }
        }

        // The strings have equal lengths and differ only in their last UTF-8 byte.
        let repeated = "λ".repeat(FrameKind::Control.payload_limit() / 2);
        let literal = format!("{repeated}é");
        let unequal = format!("{repeated}ê");
        assert_eq!(literal.len(), unequal.len());
        assert_ne!(literal.as_bytes().last(), unequal.as_bytes().last());
        let source = SourceCopy::new();
        let mut rows = polars::df!["text" => [literal.as_str(), unequal.as_str()]].unwrap();
        polars::prelude::ParquetWriter::new(std::fs::File::create(&source.0).unwrap())
            .finish(&mut rows)
            .unwrap();
        drop(rows);
        drop(repeated);
        drop(unequal);

        let rhs = Value::Expression(Expression::from_parts(
            Root::Call(Call::from_parts(
                "polars.lit",
                vec![NamedArgument::new("value", Value::String(literal))],
            )),
            Vec::new(),
        ));
        let comparison = Value::Expression(Expression::from_parts(
            Root::Call(Call::from_parts(
                "polars.col",
                vec![NamedArgument::new(
                    "name",
                    Value::Columns(vec!["text".to_owned()]),
                )],
            )),
            vec![Call::from_parts(
                "Expr.eq",
                vec![NamedArgument::new("other", rhs)],
            )],
        ));
        let call = Call::from_parts(
            "LazyFrame.select",
            vec![NamedArgument::new("exprs", Value::List(vec![comparison]))],
        );
        let step = StepId::new("literal-equality").unwrap();
        let schema = Schema::try_from_columns(vec![Field::new("text", Dtype::String)]).unwrap();
        {
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(60));
            let scanned = engine
                .scan(&request, &source.0, FileFormat::Parquet)
                .unwrap();
            let mut gate = LiteralGate {
                step: &step,
                schema: &schema,
                call: &call,
                saw_walk: false,
            };
            let Some(DocumentExecution::Report {
                source,
                steps,
                output: Some(output),
            }) = engine
                .execute_document(
                    &request,
                    &Inputs::default(),
                    DocumentMode::SchemaResolution {
                        source: &scanned,
                        stop: &|| false,
                    },
                    std::slice::from_ref(&step),
                    &mut gate,
                )
                .unwrap()
            else {
                panic!("expected an ordinary native schema resolution with the equality output");
            };
            assert!(gate.saw_walk);
            assert_eq!(source, schema);
            assert_eq!(steps.len(), 1);
            let rows = engine
                .working_rows(&request, &output, 2, &|| false)
                .unwrap()
                .unwrap();
            let native = engine.working_rows_native(&rows).unwrap();
            let values = native.column("text").unwrap().bool().unwrap();
            assert_eq!(values.iter().collect::<Vec<_>>(), [Some(true), Some(false)]);
        }

        let mut peer = Peer::spawn(TEST);
        let frame = scan_checkpoint_source(&mut peer, live, &source);
        let parent = RequestId::new(2).unwrap();
        peer.control(
            &WireControl::new(
                live,
                Some(parent),
                ControlBody::Request(WireRequest {
                    remaining_ms: 30_000,
                    parent_document: None,
                    operation: WireOperation::Document(WireDocumentRequest {
                        mode: WireDocumentMode::SchemaResolution { source: frame },
                        steps: vec![WireStepId::from_model(&step)],
                        inputs: WireInputs(Vec::new()),
                    }),
                }),
            )
            .unwrap(),
        );
        let first = peer.receive();
        assert_eq!(first.epoch(), live);
        assert_eq!(first.request_id(), Some(parent));
        let ControlBody::Walk(walk) = first.into_body() else {
            panic!("expected the small, direct native schema resolution Walk");
        };
        assert_eq!((walk.index, walk.ordinal), (0, 0));
        assert_eq!(walk.id.into_model().unwrap(), step);
        assert_eq!(walk.schema.into_model().unwrap(), schema);

        let decision = WireControl::new(
            live,
            Some(parent),
            ControlBody::Decide(WireContinuation {
                remaining_ms: 15_000,
                ordinal: 0,
                decision: WireDecision::Allow {
                    index: 0,
                    id: WireStepId::from_model(&step),
                    ordinal: 0,
                    call: WireCall::from_model(&call).unwrap(),
                    methods: Vec::new(),
                    unjudged: false,
                },
            }),
        )
        .unwrap();
        let stream = StreamId::new(44).unwrap();
        let mut packet = ControlPacket::encode(&decision, stream).unwrap();
        assert_eq!(packet.stream_id(), Some(stream));
        let announcement = packet.next_frame().unwrap().unwrap();
        let announced = WireControl::decode(&announcement).unwrap();
        assert_eq!(announced.epoch(), live);
        assert_eq!(announced.request_id(), Some(parent));
        let ControlBody::Transfer(metadata) = announced.into_body() else {
            panic!("expected a multipart Decide declaration");
        };
        assert_eq!(metadata.role, TransferRole::Decide { ordinal: 0 });
        assert_eq!(metadata.remaining_ms, Some(15_000));
        assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
        peer.frame(&announcement);
        while let Some(chunk) = packet.next_frame().unwrap() {
            let stdin = peer.stdin.as_mut().unwrap();
            stdin
                .write_all(&chunk.header().encode())
                .and_then(|()| stdin.write_all(chunk.payload()))
                .expect("the admitted native schema resolution accepts each large Decide chunk");
        }

        let terminal = peer.receive();
        assert_eq!(terminal.epoch(), live);
        assert_eq!(terminal.request_id(), Some(parent));
        let ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source,
                steps,
                output: Some(output),
            },
        )))) = terminal.into_body()
        else {
            panic!(
                "expected the same native schema resolution to return its literal-equality frame"
            );
        };
        assert_eq!(source.into_model().unwrap(), schema);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].index, 0);
        assert_eq!(steps[0].id.clone().into_model().unwrap(), step);
        assert!(matches!(steps[0].outcome, WireNativeOutcome::Valid { .. }));
        assert_eq!(output.kind(), HandleKind::Frame);

        peer.control(&operation_request(
            live,
            3,
            WireOperation::WorkingRows {
                frame: output,
                rows: 2,
            },
        ));
        let materialized = peer.receive();
        assert_eq!(materialized.request_id(), RequestId::new(3));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
            materialized.into_body()
        else {
            panic!("expected the worker to collect the literal-equality schema resolution");
        };
        peer.control(&settle(live, 3));
        peer.control(&operation_request(
            live,
            4,
            WireOperation::RenderPreview { rows: rows.handle },
        ));
        let preview = peer.receive();
        assert_eq!(preview.request_id(), RequestId::new(4));
        let ControlBody::Reply(WireReply::RenderPreview(WireResult::Value(preview))) =
            preview.into_body()
        else {
            panic!("expected the boolean schema resolution preview");
        };
        let preview = preview.into_model().unwrap();
        assert_eq!(preview.columns()[0].name(), "text");
        assert_eq!(
            preview.rows(),
            &[
                vec![Some("true".to_owned())],
                vec![Some("false".to_owned())]
            ]
        );
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn cooperative_schema_resolution_stop_preserves_an_active_sibling_and_a_frame_lease() {
        use dageist_engine_contract::StepId;
        use dageist_engine_contract::wire::{WireDocumentMode, WireDocumentRequest, WireStepId};

        const TEST: &str = "engine_worker::tests::streams::cooperative_schema_resolution_stop_preserves_an_active_sibling_and_a_frame_lease";
        const WALK_REQUEST: u64 = 3;
        const SIBLING: u64 = 4;
        const SIBLING_ENTERED: &str = "the sibling collection reached its native checkpoint";
        let live = epoch(71);
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_observers(live, None, |native| {
                native.enable_document_schema_resolutions();
                native.observe_working_rows(|id, _| {
                    if id.get() == SIBLING {
                        let gate = CheckpointLocks::open_in_child(id);
                        diagnostic(format_args!("{SIBLING_ENTERED}"));
                        gate.lock()
                            .expect("release the sibling collection checkpoint");
                    }
                });
            }));
        }

        let source = three_row_source();
        let gates = CheckpointLocks::new(&source);
        let sibling_gate = gates.hold(SIBLING);
        let mut peer = Peer::spawn_with_checkpoints(TEST, &gates);
        let frame = scan_checkpoint_source(&mut peer, live, &source);
        peer.control(&operation_request(
            live,
            2,
            WireOperation::Scan {
                path: NativePath::from_path(&source.0).unwrap(),
                format: WireFileFormat::Parquet,
            },
        ));
        let retained = scan_handle(peer.receive(), live, 2);
        assert_ne!(retained.token(), frame.token());

        let step = StepId::new("first").unwrap();
        peer.control(&operation_request(
            live,
            WALK_REQUEST,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source: frame },
                steps: vec![WireStepId::from_model(&step)],
                inputs: WireInputs(Vec::new()),
            }),
        ));
        let walk = peer.receive();
        assert_eq!(walk.epoch(), live);
        assert_eq!(walk.request_id(), RequestId::new(WALK_REQUEST));
        let ControlBody::Walk(walk) = walk.into_body() else {
            panic!("the real schema resolution must reach its first Walk");
        };
        assert_eq!((walk.index, walk.ordinal), (0, 0));
        assert_eq!(walk.id.into_model().unwrap(), step);
        assert_eq!(
            walk.schema.into_model().unwrap().get("a"),
            Some(&Dtype::Int64)
        );

        peer.control(&checkpoint_collection(live, SIBLING, retained));
        await_stderr(&mut peer, SIBLING_ENTERED);
        peer.control(
            &WireControl::new(
                live,
                RequestId::new(WALK_REQUEST),
                ControlBody::Stop {
                    call: StoppableCall::SchemaResolution,
                },
            )
            .unwrap(),
        );
        let stopped = peer
            .messages
            .recv_timeout(Duration::from_secs(5))
            .expect("a cooperative schema resolution stop can complete while the sibling is held")
            .expect("the stopped schema resolution emits its successful None before EOF");
        let stopped = WireControl::decode(&stopped).unwrap();
        assert_eq!(stopped.epoch(), live);
        assert_eq!(stopped.request_id(), RequestId::new(WALK_REQUEST));
        assert!(matches!(
            stopped.into_body(),
            ControlBody::Reply(WireReply::Document(WireResult::Value(None)))
        ));
        peer.control(
            &WireControl::new(
                live,
                RequestId::new(WALK_REQUEST),
                ControlBody::Settle {
                    call: StoppableCall::SchemaResolution,
                },
            )
            .unwrap(),
        );

        drop(sibling_gate);
        assert_native_working_window_and_settle(&mut peer, live, SIBLING);
        peer.control(&operation_request(
            live,
            5,
            WireOperation::Schema { frame: retained },
        ));
        let schema = peer.receive();
        assert_eq!(schema.epoch(), live);
        assert_eq!(schema.request_id(), RequestId::new(5));
        let ControlBody::Reply(WireReply::Schema(WireResult::Value(schema))) = schema.into_body()
        else {
            panic!("the earlier Frame lease must remain live in the same worker");
        };
        assert_eq!(schema.into_model().unwrap().get("a"), Some(&Dtype::Int64));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn native_schema_resolution_runs_two_exact_walks_and_publishes_nonempty_rows() {
        use dageist_engine_contract::wire::{
            WireCall, WireContinuation, WireDecision, WireDocumentExecution, WireDocumentMode,
            WireDocumentRequest, WireDocumentTurn, WireNativeOutcome, WireStepId,
        };
        use dageist_engine_contract::{Call, NamedArgument, StepId, Value};

        const TEST: &str = "engine_worker::tests::streams::native_schema_resolution_runs_two_exact_walks_and_publishes_nonempty_rows";
        let live = epoch(58);
        let parent = RequestId::new(2).unwrap();
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Walk(WireDocumentTurn {
                    request: parent,
                    ordinal: 0,
                }),
                release_on: |event| matches!(event, Event::Received(control, ..) if matches!(control.body(), ControlBody::Decide(continuation) if continuation.ordinal == 0)),
            };
            exit_worker(connection_with_observers(
                live,
                Some(held),
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        let source = three_row_source();
        let mut peer = Peer::spawn(TEST);
        let frame = scan_checkpoint_source(&mut peer, live, &source);
        let steps = [
            StepId::new("head").unwrap(),
            StepId::new("reverse").unwrap(),
        ];
        peer.control(&operation_request(
            live,
            parent.get(),
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source: frame },
                steps: steps.iter().map(WireStepId::from_model).collect(),
                inputs: WireInputs(Vec::new()),
            }),
        ));

        let calls = [
            Call::from_parts(
                "LazyFrame.head",
                vec![NamedArgument::new("n", Value::Integer(2))],
            ),
            Call::from_parts("LazyFrame.reverse", Vec::new()),
        ];
        for (index, (step, call)) in steps.iter().zip(calls).enumerate() {
            let ordinal = u64::try_from(index).unwrap();
            let observed = peer.receive();
            assert_eq!(observed.epoch(), live);
            assert_eq!(observed.request_id(), Some(parent));
            let ControlBody::Walk(turn) = observed.into_body() else {
                panic!("expected the next exact native schema resolution Walk");
            };
            assert_eq!((turn.index, turn.ordinal), (ordinal, ordinal));
            assert_eq!(&turn.id.into_model().unwrap(), step);
            assert_eq!(
                turn.schema.into_model().unwrap().get("a"),
                Some(&Dtype::Int64)
            );
            peer.control(
                &WireControl::new(
                    live,
                    Some(parent),
                    ControlBody::Decide(WireContinuation {
                        ordinal,
                        remaining_ms: 5_000,
                        decision: WireDecision::Allow {
                            index: ordinal,
                            id: WireStepId::from_model(step),
                            ordinal,
                            call: WireCall::from_model(&call).unwrap(),
                            methods: Vec::new(),
                            unjudged: false,
                        },
                    }),
                )
                .unwrap(),
            );
        }

        let result = peer.receive();
        assert_eq!(result.epoch(), live);
        assert_eq!(result.request_id(), Some(parent));
        let ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source,
                steps: observed,
                output: Some(output),
            },
        )))) = result.into_body()
        else {
            panic!("expected the native schema resolution report and Frame lease");
        };
        assert_eq!(source.into_model().unwrap().get("a"), Some(&Dtype::Int64));
        assert_eq!(observed.len(), 2);
        for (index, (observed, expected)) in observed.into_iter().zip(steps).enumerate() {
            assert_eq!(observed.index, u64::try_from(index).unwrap());
            assert_eq!(observed.id.into_model().unwrap(), expected);
            assert!(matches!(observed.outcome, WireNativeOutcome::Valid { .. }));
        }
        assert_eq!(output.epoch(), live);
        assert_eq!(output.kind(), HandleKind::Frame);

        peer.control(&operation_request(
            live,
            3,
            WireOperation::WorkingRows {
                frame: output,
                rows: 10,
            },
        ));
        let materialized = peer.receive();
        assert_eq!(materialized.request_id(), RequestId::new(3));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
            materialized.into_body()
        else {
            panic!("expected collected rows from the granted schema resolution frame");
        };
        peer.control(&settle(live, 3));
        peer.control(&operation_request(
            live,
            4,
            WireOperation::RenderPreview { rows: rows.handle },
        ));
        let preview = peer.receive();
        assert_eq!(preview.request_id(), RequestId::new(4));
        let ControlBody::Reply(WireReply::RenderPreview(WireResult::Value(preview))) =
            preview.into_body()
        else {
            panic!("expected a preview of the native schema resolution output");
        };
        assert_eq!(
            preview.into_model().unwrap().rows(),
            &[vec![Some("2".to_owned())], vec![Some("1".to_owned())]]
        );
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    mod document_modes {
        use super::*;

        use dageist_engine_contract::wire::{
            WireCall, WireContinuation, WireDecision, WireDocumentExecution, WireDocumentMode,
            WireDocumentRequest, WireStepId,
        };
        use dageist_engine_contract::{
            Call, Change, ColumnChange, ColumnValues, Counted, Expression, Field, FirstValues,
            NamedArgument, NativeOutcome, Preview, Root, Schema, StepId, StepRows, Value,
        };

        fn collect(
            peer: &mut Peer,
            live: Epoch,
            id: u64,
            frame: WireHandle,
            limit: u64,
        ) -> WireHandle {
            peer.control(&operation_request(
                live,
                id,
                WireOperation::WorkingRows { frame, rows: limit },
            ));
            let reply = peer.receive();
            assert_eq!(
                (reply.epoch(), reply.request_id()),
                (live, RequestId::new(id))
            );
            let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
                reply.into_body()
            else {
                panic!("expected a present native working window");
            };
            assert_eq!(
                (rows.handle.epoch(), rows.handle.kind()),
                (live, HandleKind::WorkingRows)
            );
            peer.control(&settle(live, id));
            rows.handle
        }

        fn render(peer: &mut Peer, live: Epoch, id: u64, rows: WireHandle) -> Preview {
            peer.control(&operation_request(
                live,
                id,
                WireOperation::RenderPreview { rows },
            ));
            let reply = peer.receive();
            assert_eq!(
                (reply.epoch(), reply.request_id()),
                (live, RequestId::new(id))
            );
            let ControlBody::Reply(WireReply::RenderPreview(WireResult::Value(preview))) =
                reply.into_body()
            else {
                panic!("expected the rendered rows from this generation");
            };
            preview.into_model().unwrap()
        }

        fn document(
            peer: &mut Peer,
            live: Epoch,
            parent: u64,
            mode: WireDocumentMode,
            steps: &[(&StepId, &Call, &Schema)],
        ) -> WireDocumentExecution {
            peer.control(&operation_request(
                live,
                parent,
                WireOperation::Document(WireDocumentRequest {
                    mode,
                    steps: steps
                        .iter()
                        .map(|(id, _, _)| WireStepId::from_model(id))
                        .collect(),
                    inputs: WireInputs(Vec::new()),
                }),
            ));
            let request = RequestId::new(parent);
            for (index, (step, call, schema)) in steps.iter().enumerate() {
                let observed = peer.receive();
                assert_eq!((observed.epoch(), observed.request_id()), (live, request));
                let ControlBody::Walk(turn) = observed.into_body() else {
                    panic!("expected the next exact native document Walk");
                };
                let ordinal = u64::try_from(index).unwrap();
                assert_eq!((turn.index, turn.ordinal), (ordinal, ordinal));
                assert_eq!(&turn.id.into_model().unwrap(), *step);
                assert_eq!(&turn.schema.into_model().unwrap(), *schema);
                peer.control(
                    &WireControl::new(
                        live,
                        request,
                        ControlBody::Decide(WireContinuation {
                            ordinal,
                            remaining_ms: 5_000,
                            decision: WireDecision::Allow {
                                index: ordinal,
                                id: WireStepId::from_model(step),
                                ordinal,
                                call: WireCall::from_model(call).unwrap(),
                                methods: Vec::new(),
                                unjudged: false,
                            },
                        }),
                    )
                    .unwrap(),
                );
            }
            let terminal = peer.receive();
            assert_eq!((terminal.epoch(), terminal.request_id()), (live, request));
            let ControlBody::Reply(WireReply::Document(WireResult::Value(Some(result)))) =
                terminal.into_body()
            else {
                panic!("expected the selected native document result");
            };
            result
        }

        fn cells(preview: &Preview) -> Vec<Vec<Option<&str>>> {
            preview
                .rows()
                .iter()
                .map(|row| row.iter().map(Option::as_deref).collect())
                .collect()
        }

        fn launch(test: &str, live: Epoch) -> (SourceCopy, Peer, WireHandle) {
            if child_is(test) {
                begin_body();
                exit_worker(connection_with_observers(
                    live,
                    None,
                    operations::NativePool::enable_document_schema_resolutions,
                ));
            }
            let source = three_row_source();
            let mut peer = Peer::spawn(test);
            let frame = scan_checkpoint_source(&mut peer, live, &source);
            (source, peer, frame)
        }

        fn copy_column() -> (StepId, Call, Schema, Schema) {
            let before = Schema::try_from_columns(vec![Field::new("a", Dtype::Int64)]).unwrap();
            let after = Schema::try_from_columns(vec![
                Field::new("a", Dtype::Int64),
                Field::new("b", Dtype::Int64),
            ])
            .unwrap();
            let column = Call::from_parts(
                "polars.col",
                vec![NamedArgument::new("name", Value::Columns(vec!["a".into()]))],
            );
            let add = Call::from_parts(
                "LazyFrame.with_columns",
                vec![NamedArgument::new(
                    "named_exprs",
                    Value::Pairs(vec![(
                        Value::Columns(vec!["b".into()]),
                        Value::Expression(Expression::from_parts(Root::Call(column), Vec::new())),
                    )]),
                )],
            );
            (StepId::new("add-copy").unwrap(), add, before, after)
        }

        fn assert_int64_columns(preview: &Preview, fields: &[&str]) {
            let actual: Vec<_> = preview
                .columns()
                .iter()
                .map(|field| (field.name(), field.dtype()))
                .collect();
            let expected: Vec<_> = fields.iter().map(|&name| (name, "Int64")).collect();
            assert_eq!(actual, expected);
        }

        fn assert_source(preview: &Preview, count: usize) {
            assert_int64_columns(preview, &["a"]);
            let expected = [vec![Some("1")], vec![Some("2")], vec![Some("3")]];
            assert_eq!(cells(preview).as_slice(), &expected[..count]);
        }

        #[test]
        fn native_counted_keeps_ordered_nonempty_and_zero_row_observations() {
            const TEST: &str = "engine_worker::tests::streams::document_modes::native_counted_keeps_ordered_nonempty_and_zero_row_observations";
            let live = epoch(72);
            let (_source, mut peer, frame) = launch(TEST, live);
            let full = collect(&mut peer, live, 2, frame, 10);
            let empty = collect(&mut peer, live, 3, frame, 0);
            assert_source(&render(&mut peer, live, 4, full), 3);
            assert_source(&render(&mut peer, live, 5, empty), 0);

            let (copy, add, before, after) = copy_column();
            let tail = StepId::new("keep-tail").unwrap();
            let last = Call::from_parts(
                "LazyFrame.tail",
                vec![NamedArgument::new("n", Value::Integer(2))],
            );
            let steps = [(&copy, &add, &before), (&tail, &last, &after)];
            for (first, source, count) in [(6, full, 3), (9, empty, 0)] {
                let WireDocumentExecution::Report {
                    source,
                    steps: seen,
                    output: Some(output),
                } = document(
                    &mut peer,
                    live,
                    first,
                    WireDocumentMode::Counted { source },
                    &steps,
                )
                else {
                    panic!("Counted issued a typed Report with a Frame");
                };
                assert_eq!(source.into_model().unwrap(), before);
                assert_eq!((output.epoch(), output.kind()), (live, HandleKind::Frame));
                assert_eq!(seen.len(), 2);
                for (index, seen) in seen.into_iter().enumerate() {
                    let observed = seen.into_model().unwrap();
                    assert_eq!((observed.index, &observed.id), (index, steps[index].0));
                    let NativeOutcome::Valid { schema, changes } = observed.outcome else {
                        panic!("both admitted steps plan on the typed source");
                    };
                    assert_eq!(schema, after);
                    let StepRows::Counted(counted) = observed.rows else {
                        panic!("the accepted step must count even with zero source rows");
                    };
                    if index == 0 {
                        assert_eq!(changes, [ColumnChange::new("b".into(), Change::Added)]);
                        let shown = ["1", "2", "3"][..count]
                            .iter()
                            .map(|s| Some((*s).to_owned()))
                            .collect();
                        let first = ColumnValues::new("b".into(), FirstValues::new(shown, 0));
                        assert_eq!(counted, Counted::new(count, count, vec![first]));
                    } else {
                        assert!(changes.is_empty());
                        assert_eq!(counted, Counted::new(count, count.min(2), Vec::new()));
                    }
                }
                let rows = collect(&mut peer, live, first + 1, output, 10);
                let preview = render(&mut peer, live, first + 2, rows);
                assert_int64_columns(&preview, &["a", "b"]);
                let tail_cells = [vec![Some("2"), Some("2")], vec![Some("3"), Some("3")]];
                assert_eq!(cells(&preview).as_slice(), &tail_cells[..count.min(2)]);
            }
            drop(peer.stdin.take());
            assert!(peer.finish().status.success());
        }

        #[test]
        fn native_preview_grants_selected_prefix_rows() {
            const TEST: &str = "engine_worker::tests::streams::document_modes::native_preview_grants_selected_prefix_rows";
            let live = epoch(73);
            let (_source, mut peer, frame) = launch(TEST, live);
            let full = collect(&mut peer, live, 2, frame, 10);
            assert_source(&render(&mut peer, live, 3, full), 3);
            let (copy, add, before, _) = copy_column();
            let WireDocumentExecution::Preview {
                rows: Some(rows),
                refusal: None,
            } = document(
                &mut peer,
                live,
                4,
                WireDocumentMode::Preview {
                    source: full,
                    limit: 2,
                },
                &[(&copy, &add, &before)],
            )
            else {
                panic!("Preview issued only a working-row lease for the selected prefix");
            };
            assert_eq!(
                (rows.handle.epoch(), rows.handle.kind()),
                (live, HandleKind::WorkingRows)
            );
            let preview = render(&mut peer, live, 5, rows.handle);
            assert_int64_columns(&preview, &["a", "b"]);
            assert_eq!(
                cells(&preview),
                [vec![Some("1"), Some("1")], vec![Some("2"), Some("2")]]
            );
            drop(peer.stdin.take());
            assert!(peer.finish().status.success());
        }
    }

    fn three_row_source() -> SourceCopy {
        let source = SourceCopy::new();
        let mut rows = polars::df!["a" => [1_i64, 2, 3]].unwrap();
        let file = std::fs::File::create(&source.0).unwrap();
        polars::prelude::ParquetWriter::new(file)
            .finish(&mut rows)
            .unwrap();
        source
    }

    #[test]
    fn a_multipart_schema_resolution_reserves_its_actual_opening_stream() {
        use dageist_engine_contract::StepId;
        use dageist_engine_contract::wire::{
            TransferRole, WireContinuation, WireDecision, WireDocumentExecution, WireDocumentMode,
            WireDocumentRequest, WireStepId,
        };

        const TEST: &str = "engine_worker::tests::streams::a_multipart_schema_resolution_reserves_its_actual_opening_stream";
        let live = epoch(65);
        let parent = RequestId::new(2).unwrap();
        let opening_stream = StreamId::new(44).unwrap();
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_observers(
                live,
                None,
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        // A compatible peer can choose a stream independently of the
        // request ID. The bounded receiver also accepts a one-chunk packet.
        let packet = |control: WireControl, role: TransferRole, stream, remaining_ms| {
            let frame = control.encode().unwrap();
            let declaration = WireControl::new(
                live,
                Some(parent),
                ControlBody::Transfer(ControlStream {
                    stream,
                    role,
                    length: u64::try_from(frame.payload().len()).unwrap(),
                    remaining_ms: Some(remaining_ms),
                }),
            )
            .unwrap();
            let body =
                WireChunk::encode(ChunkAddress::new(live, parent, stream, 0), frame.payload())
                    .unwrap();
            (declaration, body)
        };

        let source = three_row_source();
        let step = StepId::new("opening-stream").unwrap();
        let fresh_stream = StreamId::new(17).unwrap();
        for stream in [fresh_stream, opening_stream] {
            let mut peer = Peer::spawn(TEST);
            let frame = scan_checkpoint_source(&mut peer, live, &source);
            let request = operation_request(
                live,
                parent.get(),
                WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::SchemaResolution { source: frame },
                    steps: vec![WireStepId::from_model(&step)],
                    inputs: WireInputs(Vec::new()),
                }),
            );
            let (declaration, body) = packet(request, TransferRole::Request, opening_stream, 5_000);
            peer.control(&declaration);
            peer.frame(&body);
            let walk = peer.receive();
            assert_eq!(walk.epoch(), live);
            assert_eq!(walk.request_id(), Some(parent));
            let ControlBody::Walk(walk) = walk.into_body() else {
                panic!("the multipart schema resolution must reach its real native Walk");
            };
            assert_eq!(walk.ordinal, 0);
            assert_eq!(walk.id.into_model().unwrap(), step);

            let decide = WireControl::new(
                live,
                Some(parent),
                ControlBody::Decide(WireContinuation {
                    remaining_ms: 1_000,
                    ordinal: 0,
                    decision: WireDecision::Stop {},
                }),
            )
            .unwrap();
            let (declaration, body) =
                packet(decide, TransferRole::Decide { ordinal: 0 }, stream, 1_000);
            peer.control(&declaration);
            if stream == fresh_stream {
                peer.frame(&body);
                let terminal = peer.receive();
                assert_eq!(terminal.epoch(), live);
                assert_eq!(terminal.request_id(), Some(parent));
                assert!(matches!(terminal.into_body(),
                    ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
                        WireDocumentExecution::Report { steps, output: None, .. }
                    )))) if steps.is_empty()
                ));
                drop(peer.stdin.take());
                assert!(peer.finish().status.success());
            } else {
                assert!(
                    peer.messages
                        .recv_timeout(Duration::from_secs(4))
                        .unwrap()
                        .is_none(),
                    "reused opening stream must be rejected before reading its Decide body"
                );
                let output = peer.finish();
                assert_eq!(output.status.code(), Some(1));
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("document decision stream was reused")
                );
            }
        }
    }

    #[test]
    fn native_schema_resolution_streams_the_complete_admitted_named_schema() {
        use crate::{InProcessEngine, PolarsSession};
        use dageist_engine_contract::wire::{
            TransferRole, WireCall, WireContinuation, WireDecision, WireDocumentExecution,
            WireDocumentMode, WireDocumentRequest, WireDocumentTurn, WireNativeOutcome, WireStepId,
        };
        use dageist_engine_contract::{
            AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, EngineError, Field,
            FileFormat, Inputs, NamedArgument, RequestContext, Schema, StepDecision, StepId, Value,
            WalkTurn,
        };

        const TEST: &str = "engine_worker::tests::streams::native_schema_resolution_streams_the_complete_admitted_named_schema";
        const WALK_REQUEST: u64 = 3;
        const SCHEMA_CHILD: u64 = 4;
        let live = epoch(63);
        let parent = WireDocumentTurn {
            request: RequestId::new(WALK_REQUEST).unwrap(),
            ordinal: 0,
        };
        let child = RequestId::new(SCHEMA_CHILD).unwrap();
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Lookup {
                    turn: parent,
                    id: child,
                },
                release_on: |event| {
                    matches!(event, Event::Received(control, ..)
                        if control.epoch() == epoch(63)
                        && control.request_id() == RequestId::new(WALK_REQUEST)
                        && matches!(control.body(), ControlBody::Decide(decision)
                            if decision.ordinal == 0))
                },
            };
            exit_worker(connection_with_observers(
                live,
                Some(held),
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        struct NamedSchemaGate<'doc> {
            step: &'doc StepId,
            source: &'doc Schema,
            named: &'doc Schema,
            call: &'doc Call,
            saw_turn: bool,
        }

        impl<'doc> DocumentGate<'doc> for NamedSchemaGate<'doc> {
            fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
                assert!(!self.saw_turn);
                assert_eq!((turn.index, turn.ordinal), (0, 0));
                assert_eq!(turn.id, self.step);
                assert_eq!(turn.schema, self.source);
                assert_eq!(
                    turn.input_facts.table_schema("lookup")?.as_ref(),
                    Some(self.named)
                );
                self.saw_turn = true;
                Ok(StepDecision::Allow(AllowedStep {
                    index: 0,
                    id: self.step,
                    ordinal: 0,
                    call: self.call,
                    methods: &[],
                    unjudged: false,
                }))
            }
        }

        let main_source = three_row_source();
        let (lookup_source, expected_named) = wide_schema_resolution_source();
        let expected_source =
            Schema::try_from_columns(vec![Field::new("a", Dtype::Int64)]).unwrap();
        let step = StepId::new("lookup-head").unwrap();
        let call = Call::from_parts(
            "LazyFrame.head",
            vec![NamedArgument::new("n", Value::Integer(2))],
        );
        let expected_rows = [vec![Some("1".to_owned())], vec![Some("2".to_owned())]];

        // Establish the local result through the same name and ordinary schema resolution gate.
        // Both local handles belong to the one adapter in this Polars session.
        {
            let _session = PolarsSession::start();
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(60));
            let source = engine
                .scan(&request, &main_source.0, FileFormat::Parquet)
                .unwrap();
            let lookup = engine
                .scan(&request, &lookup_source.0, FileFormat::Parquet)
                .unwrap();
            let mut inputs = Inputs::default();
            inputs.add_frame("lookup", "lookup-node", &lookup).unwrap();
            let mut gate = NamedSchemaGate {
                step: &step,
                source: &expected_source,
                named: &expected_named,
                call: &call,
                saw_turn: false,
            };
            let Some(DocumentExecution::Report {
                source,
                steps,
                output: Some(output),
            }) = engine
                .execute_document(
                    &request,
                    &inputs,
                    DocumentMode::SchemaResolution {
                        source: &source,
                        stop: &|| false,
                    },
                    std::slice::from_ref(&step),
                    &mut gate,
                )
                .unwrap()
            else {
                panic!("expected the in-process schema resolution to finish normally");
            };
            assert!(gate.saw_turn);
            assert_eq!(source, expected_source);
            assert_eq!(steps.len(), 1);
            let rows = engine
                .working_rows(&request, &output, 10, &|| false)
                .unwrap()
                .unwrap();
            let preview = engine.render_preview(&request, &rows).unwrap();
            assert_eq!(preview.rows(), &expected_rows);
        }

        let mut peer = Peer::spawn(TEST);
        let source = scan_checkpoint_source(&mut peer, live, &main_source);
        peer.control(&operation_request(
            live,
            2,
            WireOperation::Scan {
                path: NativePath::from_path(&lookup_source.0).unwrap(),
                format: WireFileFormat::Parquet,
            },
        ));
        let lookup = scan_handle(peer.receive(), live, 2);
        let plan = WireControl::new(
            live,
            Some(parent.request),
            ControlBody::Request(WireRequest {
                remaining_ms: 30_000,
                parent_document: None,
                operation: WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::SchemaResolution { source },
                    steps: vec![WireStepId::from_model(&step)],
                    inputs: WireInputs(vec![WireInput::Table {
                        name: "lookup".to_owned(),
                        node: "lookup-node".to_owned(),
                        frame: lookup,
                    }]),
                }),
            }),
        )
        .unwrap();
        peer.control(&plan);
        let walk = peer.receive();
        assert_eq!(walk.epoch(), live);
        assert_eq!(walk.request_id(), Some(parent.request));
        let ControlBody::Walk(walk) = walk.into_body() else {
            panic!("expected the real schema resolution's small direct Walk");
        };
        assert_eq!((walk.index, walk.ordinal), (0, parent.ordinal));
        assert_eq!(walk.id.into_model().unwrap(), step);
        assert_eq!(walk.schema.into_model().unwrap(), expected_source);
        // The schema resolution has admitted the named input. The child uses its private pin.
        peer.control(&release(live, vec![lookup]));

        let request = WireControl::new(
            live,
            Some(child),
            ControlBody::Request(WireRequest {
                remaining_ms: 15_000,
                parent_document: Some(parent),
                operation: WireOperation::Schema { frame: lookup },
            }),
        )
        .unwrap();
        peer.control(&request);
        let announced = peer.receive();
        assert_eq!(announced.epoch(), live);
        assert_eq!(announced.request_id(), Some(child));
        let ControlBody::Transfer(metadata) = announced.into_body() else {
            panic!("the ordinary named Schema child must produce a multipart reply");
        };
        let role = TransferRole::ChildReply { parent };
        assert_eq!(metadata.role, role);
        assert_eq!(metadata.remaining_ms, None);
        assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
        let mut transfer = ControlTransfer::new(live, child, metadata, role).unwrap();
        let reply = loop {
            if let Some(control) = transfer.push(&peer.receive_frame()).unwrap() {
                break control;
            }
        };
        let ControlBody::Reply(WireReply::Schema(WireResult::Value(schema))) = reply.into_body()
        else {
            panic!("expected the checked named Schema result from the same worker");
        };
        assert_eq!(schema.into_model().unwrap(), expected_named);

        // This exact Decide releases the held local lookup receipt. It follows the
        // complete physical answer and must continue the already admitted schema resolution.
        let decision = WireControl::new(
            live,
            Some(parent.request),
            ControlBody::Decide(WireContinuation {
                remaining_ms: 15_000,
                ordinal: parent.ordinal,
                decision: WireDecision::Allow {
                    index: 0,
                    id: WireStepId::from_model(&step),
                    ordinal: parent.ordinal,
                    call: WireCall::from_model(&call).unwrap(),
                    methods: Vec::new(),
                    unjudged: false,
                },
            }),
        )
        .unwrap();
        peer.control(&decision);
        let report = peer.receive();
        assert_eq!(report.epoch(), live);
        assert_eq!(report.request_id(), Some(parent.request));
        let ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source,
                steps,
                output: Some(output),
            },
        )))) = report.into_body()
        else {
            panic!("expected normal schema resolution completion in the same worker");
        };
        assert_eq!(source.into_model().unwrap(), expected_source);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].index, 0);
        assert_eq!(steps[0].id.clone().into_model().unwrap(), step);
        assert!(matches!(steps[0].outcome, WireNativeOutcome::Valid { .. }));
        assert_eq!(output.epoch(), live);
        assert_eq!(output.kind(), HandleKind::Frame);

        peer.control(&operation_request(
            live,
            5,
            WireOperation::WorkingRows {
                frame: output,
                rows: 10,
            },
        ));
        let materialized = peer.receive();
        assert_eq!(materialized.request_id(), RequestId::new(5));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
            materialized.into_body()
        else {
            panic!("expected actual native output rows");
        };
        peer.control(&settle(live, 5));
        peer.control(&operation_request(
            live,
            6,
            WireOperation::RenderPreview { rows: rows.handle },
        ));
        let preview = peer.receive();
        assert_eq!(preview.request_id(), RequestId::new(6));
        let ControlBody::Reply(WireReply::RenderPreview(WireResult::Value(preview))) =
            preview.into_body()
        else {
            panic!("expected the normal native schema resolution preview");
        };
        assert_eq!(preview.into_model().unwrap().rows(), &expected_rows);
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn native_schema_resolution_streams_a_large_cast_literal_lookup_in_both_directions() {
        use crate::{InProcessEngine, PolarsSession};
        use dageist_engine_contract::wire::{
            TransferRole, WireCall, WireContinuation, WireDecision, WireDocumentDtype,
            WireDocumentExecution, WireDocumentMode, WireDocumentRequest, WireDocumentTurn,
            WireNativeOutcome, WireStepId,
        };
        use dageist_engine_contract::{
            AllowedStep, Call, DocumentDtype, DocumentExecution, DocumentGate, DocumentMode,
            EngineError, Field, FileFormat, Inputs, NamedArgument, RequestContext, Schema,
            StepDecision, StepId, Value, WalkTurn,
        };

        const TEST: &str = "engine_worker::tests::streams::native_schema_resolution_streams_a_large_cast_literal_lookup_in_both_directions";
        const WALK_REQUEST: u64 = 2;
        const ASK_CHILD: u64 = 3;
        const SUFFIX: &str = "é:checked-end";
        let live = epoch(64);
        let parent = WireDocumentTurn {
            request: RequestId::new(WALK_REQUEST).unwrap(),
            ordinal: 0,
        };
        let child = RequestId::new(ASK_CHILD).unwrap();
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Walk(parent),
                release_on: |event| {
                    matches!(event, Event::Announced(control, ..)
                    if control.epoch() == epoch(64)
                    && control.request_id() == RequestId::new(ASK_CHILD)
                    && matches!(control.body(), ControlBody::Transfer(metadata)
                        if metadata.role == TransferRole::ChildRequest { parent: WireDocumentTurn {
                            request: RequestId::new(WALK_REQUEST).unwrap(),
                            ordinal: 0,
                        }}))
                },
            };
            exit_worker(connection_with_observers(
                live,
                Some(held),
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        struct LiteralGate<'doc> {
            step: &'doc StepId,
            schema: &'doc Schema,
            call: &'doc Call,
            dtype: &'doc DocumentDtype,
            literal: &'doc LiteralValue,
            asked: bool,
        }

        impl<'doc> DocumentGate<'doc> for LiteralGate<'doc> {
            fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
                assert!(!self.asked);
                assert_eq!((turn.index, turn.ordinal), (0, 0));
                assert_eq!(turn.id, self.step);
                assert_eq!(turn.schema, self.schema);
                let answer = turn
                    .questions
                    .engine
                    .cast_literal(turn.questions.request, self.literal, self.dtype)
                    .expect("native Polars accepts the authored cast literal");
                let LiteralValue::String(expected) = self.literal else {
                    unreachable!("this fixture has one String literal");
                };
                assert_eq!(answer.dtype(), &Dtype::String);
                assert!(matches!(answer.value(), ScalarValue::String(string)
                    if string == expected && string.ends_with(SUFFIX)));
                self.asked = true;
                Ok(StepDecision::Allow(AllowedStep {
                    index: 0,
                    id: self.step,
                    ordinal: 0,
                    call: self.call,
                    methods: &[],
                    unjudged: false,
                }))
            }
        }

        let source = three_row_source();
        let schema = Schema::try_from_columns(vec![Field::new("a", Dtype::Int64)]).unwrap();
        let step = StepId::new("literal-head").unwrap();
        let call = Call::from_parts(
            "LazyFrame.head",
            vec![NamedArgument::new("n", Value::Integer(2))],
        );
        let expected_rows = [vec![Some("1".to_owned())], vec![Some("2".to_owned())]];
        let dtype = DocumentDtype::new(Dtype::String, TimeZonePolicy::Validate).unwrap();

        // Lambda contributes two UTF-8 bytes. The final accented and ASCII
        // characters survive the same ordinary cast literal probe.
        let mut string = "λ".repeat(FrameKind::Control.payload_limit() / 2);
        string.push_str(SUFFIX);
        let literal = LiteralValue::String(string);
        {
            let _session = PolarsSession::start();
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(60));
            let frame = engine
                .scan(&request, &source.0, FileFormat::Parquet)
                .unwrap();
            let mut gate = LiteralGate {
                step: &step,
                schema: &schema,
                call: &call,
                dtype: &dtype,
                literal: &literal,
                asked: false,
            };
            let Some(DocumentExecution::Report {
                source,
                steps,
                output: Some(output),
            }) = engine
                .execute_document(
                    &request,
                    &Inputs::default(),
                    DocumentMode::SchemaResolution {
                        source: &frame,
                        stop: &|| false,
                    },
                    std::slice::from_ref(&step),
                    &mut gate,
                )
                .unwrap()
            else {
                panic!(
                    "expected the native schema resolution to finish after its literal question"
                );
            };
            assert!(gate.asked);
            assert_eq!(source, schema);
            assert_eq!(steps.len(), 1);
            let rows = engine
                .working_rows(&request, &output, 10, &|| false)
                .unwrap()
                .unwrap();
            assert_eq!(
                engine.render_preview(&request, &rows).unwrap().rows(),
                &expected_rows
            );
        }

        let mut peer = Peer::spawn(TEST);
        let frame = scan_checkpoint_source(&mut peer, live, &source);
        let plan = WireControl::new(
            live,
            Some(parent.request),
            ControlBody::Request(WireRequest {
                remaining_ms: 30_000,
                parent_document: None,
                operation: WireOperation::Document(WireDocumentRequest {
                    mode: WireDocumentMode::SchemaResolution { source: frame },
                    steps: vec![WireStepId::from_model(&step)],
                    inputs: WireInputs(Vec::new()),
                }),
            }),
        )
        .unwrap();
        peer.control(&plan);
        let observation = peer.receive();
        assert_eq!(observation.epoch(), live);
        assert_eq!(observation.request_id(), Some(parent.request));
        let ControlBody::Walk(walk) = observation.into_body() else {
            panic!("expected an ordinary small schema resolution Walk");
        };
        assert_eq!((walk.index, walk.ordinal), (0, parent.ordinal));
        assert_eq!(walk.id.into_model().unwrap(), step);
        assert_eq!(walk.schema.into_model().unwrap(), schema);

        let request = WireControl::new(
            live,
            Some(child),
            ControlBody::Request(WireRequest {
                remaining_ms: 15_000,
                parent_document: Some(parent),
                operation: WireOperation::Ask(WireQuery::CastLiteral {
                    value: WireLiteralValue::from_model(&literal),
                    dtype: WireDocumentDtype::from_model(&dtype).unwrap(),
                }),
            }),
        )
        .unwrap();
        let stream = StreamId::new(70).unwrap();
        let mut packet = ControlPacket::encode_request(&request, stream, || 15_000).unwrap();
        drop(request);
        assert_eq!(packet.stream_id(), Some(stream));
        let announced = packet.next_frame().unwrap().unwrap();
        let control = WireControl::decode(&announced).unwrap();
        assert_eq!(control.epoch(), live);
        assert_eq!(control.request_id(), Some(child));
        let ControlBody::Transfer(metadata) = control.into_body() else {
            panic!("expected the oversized child request declaration");
        };
        assert_eq!(metadata.role, TransferRole::ChildRequest { parent });
        assert_eq!(metadata.remaining_ms, Some(15_000));
        assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
        peer.frame(&announced);
        while let Some(chunk) = packet.next_frame().unwrap() {
            let stdin = peer.stdin.as_mut().unwrap();
            stdin
                .write_all(&chunk.header().encode())
                .and_then(|()| stdin.write_all(chunk.payload()))
                .expect("the native schema resolution accepts each oversized ChildRequest chunk");
        }

        let answered = peer.receive();
        assert_eq!(answered.epoch(), live);
        assert_eq!(answered.request_id(), Some(child));
        let ControlBody::Transfer(metadata) = answered.into_body() else {
            panic!("the complete cast literal must produce a multipart child reply");
        };
        let role = TransferRole::ChildReply { parent };
        assert_eq!(metadata.role, role);
        assert_eq!(metadata.remaining_ms, None);
        assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
        let mut transfer = ControlTransfer::new(live, child, metadata, role).unwrap();
        let reply = loop {
            if let Some(control) = transfer.push(&peer.receive_frame()).unwrap() {
                break control;
            }
        };
        let ControlBody::Reply(WireReply::Ask(answer)) = reply.into_body() else {
            panic!("expected the ordinary child's typed question answer");
        };
        let WireQueryAnswer::CastLiteral(WireResult::Value(value)) = answer else {
            panic!("expected a successful cast literal");
        };
        let result = value.into_model().unwrap();
        let LiteralValue::String(expected) = literal else {
            unreachable!("this fixture has one String literal");
        };
        assert_eq!(result.dtype(), &Dtype::String);
        assert!(matches!(result.value(), ScalarValue::String(string)
            if string.ends_with(SUFFIX) && string.as_bytes() == expected.as_bytes()));
        drop(result);
        drop(expected);

        peer.control(
            &WireControl::new(
                live,
                Some(parent.request),
                ControlBody::Decide(WireContinuation {
                    remaining_ms: 15_000,
                    ordinal: parent.ordinal,
                    decision: WireDecision::Allow {
                        index: 0,
                        id: WireStepId::from_model(&step),
                        ordinal: parent.ordinal,
                        call: WireCall::from_model(&call).unwrap(),
                        methods: Vec::new(),
                        unjudged: false,
                    },
                }),
            )
            .unwrap(),
        );
        let report = peer.receive();
        assert_eq!(report.epoch(), live);
        assert_eq!(report.request_id(), Some(parent.request));
        let ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source,
                steps,
                output: Some(output),
            },
        )))) = report.into_body()
        else {
            panic!("expected the same schema resolution to finish normally after its large lookup");
        };
        assert_eq!(source.into_model().unwrap(), schema);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].index, 0);
        assert_eq!(steps[0].id.clone().into_model().unwrap(), step);
        assert!(matches!(steps[0].outcome, WireNativeOutcome::Valid { .. }));
        assert_eq!(output.kind(), HandleKind::Frame);

        peer.control(&operation_request(
            live,
            4,
            WireOperation::WorkingRows {
                frame: output,
                rows: 10,
            },
        ));
        let materialized = peer.receive();
        assert_eq!(materialized.request_id(), RequestId::new(4));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
            materialized.into_body()
        else {
            panic!("expected actual native schema resolution output rows");
        };
        peer.control(&settle(live, 4));
        peer.control(&operation_request(
            live,
            5,
            WireOperation::RenderPreview { rows: rows.handle },
        ));
        let preview = peer.receive();
        assert_eq!(preview.request_id(), RequestId::new(5));
        let ControlBody::Reply(WireReply::RenderPreview(WireResult::Value(preview))) =
            preview.into_body()
        else {
            panic!("expected the usual schema resolution preview");
        };
        assert_eq!(preview.into_model().unwrap().rows(), &expected_rows);
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn native_document_schema_pins_the_lookup_and_accepts_the_next_child() {
        use dageist_engine_contract::wire::{
            WireContinuation, WireDecision, WireDocumentExecution, WireDocumentMode,
            WireDocumentRequest, WireDocumentTurn, WireStepId,
        };
        use dageist_engine_contract::{Field, Schema, StepId};

        const TEST: &str = "engine_worker::tests::streams::native_document_schema_pins_the_lookup_and_accepts_the_next_child";
        const WALK_REQUEST: u64 = 3;
        const SCHEMA_CHILD: u64 = 4;
        const ASK_CHILD: u64 = 5;
        let live = epoch(59);
        let parent = WireDocumentTurn {
            request: RequestId::new(WALK_REQUEST).unwrap(),
            ordinal: 0,
        };
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Lookup {
                    turn: parent,
                    id: RequestId::new(SCHEMA_CHILD).unwrap(),
                },
                release_on: |event| {
                    matches!(event, Event::Received(control, ..)
                        if control.epoch() == epoch(59)
                        && control.request_id() == RequestId::new(ASK_CHILD)
                        && matches!(control.body(), ControlBody::Request(request)
                            if request.parent_document == Some(WireDocumentTurn {
                                request: RequestId::new(WALK_REQUEST).unwrap(),
                                ordinal: 0,
                            })
                            && matches!(&request.operation, WireOperation::Ask(_))))
                },
            };
            exit_worker(connection_with_observers(
                live,
                Some(held),
                operations::NativePool::enable_document_schema_resolutions,
            ));
        }

        let main_source = three_row_source();
        let lookup_source = SourceCopy::new();
        let file = std::fs::File::create(&lookup_source.0).unwrap();
        let mut rows = polars::df!["lookup_id" => [1_i64, 2], "label" => ["red", "blue"]].unwrap();
        polars::prelude::ParquetWriter::new(file)
            .finish(&mut rows)
            .unwrap();
        let expected_lookup = Schema::try_from_columns(vec![
            Field::new("lookup_id", Dtype::Int64),
            Field::new("label", Dtype::String),
        ])
        .unwrap();

        let mut peer = Peer::spawn(TEST);
        let source = scan_checkpoint_source(&mut peer, live, &main_source);
        peer.control(&operation_request(
            live,
            2,
            WireOperation::Scan {
                path: NativePath::from_path(&lookup_source.0).unwrap(),
                format: WireFileFormat::Parquet,
            },
        ));
        let lookup = scan_handle(peer.receive(), live, 2);
        let step = StepId::new("lookup-check").unwrap();
        peer.control(&operation_request(
            live,
            WALK_REQUEST,
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source },
                steps: vec![WireStepId::from_model(&step)],
                inputs: WireInputs(vec![WireInput::Table {
                    name: "lookup".to_owned(),
                    node: "lookup-node".to_owned(),
                    frame: lookup,
                }]),
            }),
        ));
        let walk = peer.receive();
        assert_eq!(walk.epoch(), live);
        assert_eq!(walk.request_id(), Some(parent.request));
        let ControlBody::Walk(walk) = walk.into_body() else {
            panic!("the admitted schema resolution must already have produced a real Walk");
        };
        assert_eq!((walk.index, walk.ordinal), (0, parent.ordinal));
        assert_eq!(walk.id.into_model().unwrap(), step);
        assert_eq!(
            walk.schema.into_model().unwrap().get("a"),
            Some(&Dtype::Int64)
        );
        peer.control(&release(live, vec![lookup]));

        let child = |id, operation| {
            WireControl::new(
                live,
                RequestId::new(id),
                ControlBody::Request(WireRequest {
                    remaining_ms: 5_000,
                    parent_document: Some(parent),
                    operation,
                }),
            )
            .unwrap()
        };
        peer.control(&child(
            SCHEMA_CHILD,
            WireOperation::Schema { frame: lookup },
        ));
        let schema_frame = peer
            .messages
            .recv_timeout(Duration::from_secs(5))
            .expect("the named-table Schema child reaches a response before the fixture timeout")
            .expect("the admitted named-table child emits its Schema before EOF");
        let schema = WireControl::decode(&schema_frame).unwrap();
        assert_eq!(schema.epoch(), live);
        assert_eq!(schema.request_id(), RequestId::new(SCHEMA_CHILD));
        let ControlBody::Reply(WireReply::Schema(WireResult::Value(schema))) = schema.into_body()
        else {
            panic!("expected the actual pinned lookup schema");
        };
        assert_eq!(schema.into_model().unwrap(), expected_lookup);

        // The peer has the physical reply but the dispatcher has not received its
        // ACK. The relay releases that ACK only after admitting this exact opening.
        let query = WireQuery::LiteralDtype {
            value: WireLiteralValue::from_model(&LiteralValue::Integer(7)),
        };
        peer.control(&child(ASK_CHILD, WireOperation::Ask(query)));
        let ask = peer.receive();
        assert_eq!(ask.epoch(), live);
        assert_eq!(ask.request_id(), RequestId::new(ASK_CHILD));
        let ControlBody::Reply(WireReply::Ask(answer)) = ask.into_body() else {
            panic!("expected the real child question reply");
        };
        let WireQueryAnswer::LiteralDtype(WireResult::Value(Some(dtype))) = answer else {
            panic!("expected one native literal dtype answer");
        };
        assert_eq!(dtype.into_model().unwrap(), Dtype::Int32);

        peer.control(
            &WireControl::new(
                live,
                Some(parent.request),
                ControlBody::Decide(WireContinuation {
                    remaining_ms: 5_000,
                    ordinal: parent.ordinal,
                    decision: WireDecision::Stop {},
                }),
            )
            .unwrap(),
        );
        let report = peer.receive();
        assert_eq!(report.epoch(), live);
        assert_eq!(report.request_id(), Some(parent.request));
        assert!(matches!(
            report.into_body(),
            ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
                WireDocumentExecution::Report { steps, output: None, .. }
            )))) if steps.is_empty()
        ));

        peer.control(&operation_request(
            live,
            6,
            WireOperation::Schema { frame: lookup },
        ));
        let released = peer.receive();
        assert_eq!(released.epoch(), live);
        assert_eq!(released.request_id(), RequestId::new(6));
        let ControlBody::Reply(WireReply::Schema(WireResult::Rejected(error))) =
            released.into_body()
        else {
            panic!("expected the released frame to be rejected by ordinary Schema");
        };
        assert!(
            error
                .into_model()
                .to_string()
                .contains("unknown or released frame token")
        );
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
                    Event::Received(control, ..) if matches!(control.body(), ControlBody::Release(_))
                )
            }));
        }

        let mut peer = Peer::spawn(TEST);
        let path = dageist_test_support::corpus::timing_table("documents.parquet");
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

        peer.control(&request(live, 6, 5_000, None, question()));
        let followup = peer.receive();
        assert_eq!(followup.epoch(), live);
        assert_eq!(followup.request_id(), RequestId::new(6));
        assert!(matches!(
            followup.into_body(),
            ControlBody::Reply(WireReply::Ask(_))
        ));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn describe_inputs_pins_all_bindings_before_a_prior_ack_and_release() {
        const TEST: &str = "engine_worker::tests::streams::describe_inputs_pins_all_bindings_before_a_prior_ack_and_release";
        let live = epoch(41);
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Request(
                    RequestId::new(2).expect("the connected column request"),
                ),
                release_on: |event| {
                    matches!(event, Event::Received(control, ..)
                    if matches!(control.body(), ControlBody::Release(_)))
                },
            };
            exit_worker(controlled_connection(live, Some(held), |_| {}));
        }

        let source = SourceCopy::new();
        let mut peer = Peer::spawn(TEST);
        peer.control(&operation_request(
            live,
            1,
            WireOperation::Scan {
                path: NativePath::from_path(&source.0).expect("native fixture path"),
                format: WireFileFormat::Parquet,
            },
        ));
        let frame = scan_handle(peer.receive(), live, 1);
        peer.control(&operation_request(
            live,
            2,
            WireOperation::ReadColumn {
                frame,
                column: "document_id".into(),
            },
        ));
        let column = peer.receive();
        assert_eq!(column.epoch(), live);
        assert_eq!(column.request_id(), RequestId::new(2));
        let ControlBody::Reply(WireReply::ReadColumn(WireResult::Value(column))) =
            column.into_body()
        else {
            panic!("expected the fixture's connected document IDs");
        };
        assert_eq!(column.handle.kind(), HandleKind::ConnectedColumn);
        assert!(column.handle.token() > frame.token());
        assert_eq!(column.dtype.into_model().unwrap(), Dtype::String);

        let scalar = Scalar::new(Dtype::String, ScalarValue::String("pinned".into()))
            .expect("a document scalar");
        let table = |name: &str, node: &str| WireInput::Table {
            name: name.into(),
            node: node.into(),
            frame,
        };
        let list = |name: &str, origin| WireInput::List {
            name: name.into(),
            origin,
            column: column.handle,
        };
        let bindings = WireInputs(vec![
            table("z_table", "orders again"),
            list("y_list", WireListOrigin::Parameter),
            WireInput::Value {
                name: "a_value".into(),
                value: WireScalar::from_model(&scalar).unwrap(),
            },
            table("b_table", "orders"),
            list(
                "c_list",
                WireListOrigin::Column {
                    node: "orders".into(),
                    column: "document_id".into(),
                },
            ),
        ]);

        // The relay delivers both events before releasing the previous ack.
        // All aliases must pin their resources while the registry still owns them.
        peer.control(&operation_request(
            live,
            3,
            WireOperation::DescribeInputs(bindings),
        ));
        peer.control(&release(live, vec![column.handle, frame, column.handle]));
        let reply = peer.receive();
        assert_eq!(reply.epoch(), live);
        assert_eq!(reply.request_id(), RequestId::new(3));
        let ControlBody::Reply(WireReply::DescribeInputs(WireResult::Value(described))) =
            reply.into_body()
        else {
            panic!("the admitted mixed input pins must survive Release");
        };
        let described = described
            .into_iter()
            .map(|input| input.into_model().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            described
                .iter()
                .map(|input| input.name())
                .collect::<Vec<_>>(),
            ["a_value", "b_table", "c_list", "y_list", "z_table"],
        );
        assert_eq!(described[0].origin(), &Origin::Parameter);
        assert!(
            matches!(described[0].kind(), InputKind::Value { value: Some(value), .. } if value == "pinned")
        );
        assert_eq!(described[1].origin(), &Origin::Node("orders".into()));
        assert_eq!(described[1].kind(), described[4].kind());
        assert!(matches!(described[1].kind(), InputKind::Table(columns)
            if columns.first().is_some_and(|column| column.name() == "document_id")));
        assert_eq!(
            described[2].origin(),
            &Origin::Column {
                node: "orders".into(),
                column: "document_id".into(),
            }
        );
        assert_eq!(described[2].kind(), described[3].kind());
        assert_eq!(described[3].origin(), &Origin::Parameter);
        assert_eq!(described[4].origin(), &Origin::Node("orders again".into()));

        peer.control(&operation_request(
            live,
            4,
            WireOperation::DescribeInputs(WireInputs(vec![list(
                "released",
                WireListOrigin::Parameter,
            )])),
        ));
        let reply = peer.receive();
        assert_eq!(reply.epoch(), live);
        assert_eq!(reply.request_id(), RequestId::new(4));
        let ControlBody::Reply(WireReply::DescribeInputs(WireResult::Rejected(
            WireInputError::Unreadable { error },
        ))) = reply.into_body()
        else {
            panic!("expected a scoped rejection for the released column");
        };
        assert!(
            error
                .into_model()
                .to_string()
                .contains("unknown or released connected column token")
        );

        peer.control(&operation_request(
            live,
            5,
            WireOperation::ReadColumn {
                frame,
                column: "document_id".into(),
            },
        ));
        let reply = peer.receive();
        assert_eq!(reply.epoch(), live);
        assert_eq!(reply.request_id(), RequestId::new(5));
        let ControlBody::Reply(WireReply::ReadColumn(WireResult::Rejected(
            WireInputError::Unreadable { error },
        ))) = reply.into_body()
        else {
            panic!("expected a scoped rejection for the released frame");
        };
        assert!(
            error
                .into_model()
                .to_string()
                .contains("unknown or released frame token")
        );

        peer.control(&operation_request(
            live,
            6,
            WireOperation::ParseParameter {
                dtype: "Int64".into(),
                text: "17".into(),
            },
        ));
        let reply = peer.receive();
        assert_eq!(reply.epoch(), live);
        assert_eq!(reply.request_id(), RequestId::new(6));
        let ControlBody::Reply(WireReply::ParseParameter(WireResult::Value(value))) =
            reply.into_body()
        else {
            panic!("expected a parameter value on the same epoch");
        };
        assert_eq!(value.into_model().unwrap().dtype(), &Dtype::Int64);
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn table_metadata_pins_each_exact_variant_before_prior_ack_and_release() {
        const TEST: &str = "engine_worker::tests::streams::table_metadata_pins_each_exact_variant_before_prior_ack_and_release";
        let live = epoch(42);
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Request(
                    RequestId::new(1).expect("the initial table open"),
                ),
                release_on: |event| {
                    matches!(event, Event::Received(control, ..)
                    if matches!(control.body(), ControlBody::Release(_)))
                },
            };
            exit_worker(controlled_connection(live, Some(held), |_| {}));
        }

        let directory = TableFixture::new();
        let path = NativePath::from_path(&directory.0).expect("the local table path");
        for as_working_window in [true, false] {
            let mut peer = Peer::spawn(TEST);
            peer.control(&operation_request(
                live,
                1,
                table_open(&path, as_working_window),
            ));
            let table = opened_table(peer.receive(), live, 1, as_working_window);
            let table_ref: fn(WireHandle) -> WireTableRef = if as_working_window {
                WireTableRef::WorkingWindow
            } else {
                WireTableRef::Stored
            };
            let metadata = || WireOperation::TableMetadata {
                table: table_ref(table),
            };

            // Both controls are queued before releasing the previous acknowledgement.
            peer.control(&operation_request(live, 2, metadata()));
            peer.control(&release(live, vec![table, table]));
            let reply = peer.receive();
            assert_eq!(reply.epoch(), live);
            assert_eq!(reply.request_id(), RequestId::new(2));
            let ControlBody::Reply(WireReply::TableMetadata(WireResult::Value(metadata))) =
                reply.into_body()
            else {
                panic!("the admitted table must remain pinned across Release");
            };
            let metadata = metadata.into_model().expect("native table metadata");
            assert_eq!(metadata.height, 7);
            assert_eq!(
                metadata
                    .columns
                    .iter()
                    .map(|column| (column.name.as_str(), column.numeric))
                    .collect::<Vec<_>>(),
                [
                    ("document_id", false),
                    ("timestamp", false),
                    ("step_to", false),
                    ("owner", false),
                    ("row_days", true),
                ],
            );

            peer.control(&operation_request(
                live,
                3,
                WireOperation::TableMetadata {
                    table: table_ref(table),
                },
            ));
            let reply = peer.receive();
            assert_eq!(reply.epoch(), live);
            assert_eq!(reply.request_id(), RequestId::new(3));
            let ControlBody::Reply(WireReply::TableMetadata(WireResult::Rejected(error))) =
                reply.into_body()
            else {
                panic!("a raw released table token must receive a scoped rejection");
            };
            let name = if as_working_window {
                "window table"
            } else {
                "stored table"
            };
            assert!(
                error
                    .into_model()
                    .to_string()
                    .contains(&format!("unknown or released {name} token"))
            );

            // The other table variant remains available on this same connection.
            peer.control(&operation_request(
                live,
                4,
                table_open(&path, !as_working_window),
            ));
            let other = opened_table(peer.receive(), live, 4, !as_working_window);
            assert!(other.token() > table.token());

            // The declared kind fits the wire role but disagrees with the live token.
            let crossed = WireHandle::new(live, other.token(), table.kind());
            peer.control(&operation_request(
                live,
                5,
                WireOperation::TableMetadata {
                    table: table_ref(crossed),
                },
            ));
            let output = peer.finish();
            assert_eq!(output.status.code(), Some(1));
            assert!(String::from_utf8_lossy(&output.stderr).contains("handle kind"));
        }
    }

    #[test]
    fn block_pins_the_table_and_scopes_the_arrow_to_its_reply() {
        use crate::{InProcessEngine, PolarsSession};
        use dageist_engine_contract::polars::QueryError;
        use dageist_engine_contract::{RequestContext, TableRef};

        const TEST: &str =
            "engine_worker::tests::streams::block_pins_the_table_and_scopes_the_arrow_to_its_reply";
        let live = epoch(43);
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Request(
                    RequestId::new(1).expect("the initial table open"),
                ),
                release_on: |event| {
                    matches!(event, Event::Received(control, ..)
                        if matches!(control.body(), ControlBody::Release(_)))
                },
            };
            exit_worker(controlled_connection(live, Some(held), |_| {}));
        }

        let directory = TableFixture::new();
        let path = NativePath::from_path(&directory.0).expect("the local table path");
        let engine = InProcessEngine::new();
        let _session = PolarsSession::start();
        let context = RequestContext::within(std::time::Duration::from_secs(60));
        let columns = [String::from("row_days"), String::from("document_id")];
        let missing = [String::from("missing_block_fixture_column")];
        let native = |table: TableRef<'_>| {
            let block = engine.block(&context, table, 1, 3, &columns).unwrap();
            let Err(QueryError::Rejected(error)) = engine.block(&context, table, 1, 3, &missing)
            else {
                panic!("native Block must reject the missing projection");
            };
            (block, error.to_string())
        };
        for as_working_window in [true, false] {
            let (expected, expected_refusal) = if as_working_window {
                let table = engine
                    .load_keys(&context, &directory.0, "document_id", 99)
                    .unwrap();
                native(TableRef::WorkingWindow(&table))
            } else {
                let table = engine.open_parquet(&context, &directory.0).unwrap();
                native(TableRef::Stored(&table))
            };
            assert_eq!((expected.rows(), expected.columns()), (3, 2));

            let mut peer = Peer::spawn(TEST);
            peer.control(&operation_request(
                live,
                1,
                table_open(&path, as_working_window),
            ));
            let handle = opened_table(peer.receive(), live, 1, as_working_window);
            let table = if as_working_window {
                WireTableRef::WorkingWindow(handle)
            } else {
                WireTableRef::Stored(handle)
            };
            let block = || WireOperation::Block {
                table,
                offset: 1,
                length: 3,
                columns: columns.to_vec(),
            };
            peer.control(&operation_request(live, 2, block()));
            peer.control(&release(live, vec![handle]));
            let id = RequestId::new(2).unwrap();
            let header = peer.receive();
            peer.control(&operation_request(live, 3, block()));
            assert_block_frames(&header, || peer.receive_frame(), live, id, &expected);

            let reply = peer.receive();
            assert_eq!(reply.epoch(), live);
            assert_eq!(reply.request_id(), RequestId::new(3));
            let ControlBody::Reply(WireReply::Block(WireResult::Rejected(error))) =
                reply.into_body()
            else {
                panic!("a released table token must produce a direct, scoped rejection");
            };
            assert!(
                error
                    .into_model()
                    .to_string()
                    .contains("unknown or released")
            );
            peer.control(&operation_request(
                live,
                4,
                table_open(&path, as_working_window),
            ));
            let handle = opened_table(peer.receive(), live, 4, as_working_window);
            let table = if as_working_window {
                WireTableRef::WorkingWindow(handle)
            } else {
                WireTableRef::Stored(handle)
            };
            peer.control(&operation_request(
                live,
                5,
                WireOperation::Block {
                    table,
                    offset: 1,
                    length: 3,
                    columns: missing.to_vec(),
                },
            ));
            let reply = peer.receive();
            assert_eq!(reply.epoch(), live);
            assert_eq!(reply.request_id(), RequestId::new(5));
            let ControlBody::Reply(WireReply::Block(WireResult::Rejected(error))) =
                reply.into_body()
            else {
                panic!("the native Block rejection must be a direct, scoped control");
            };
            assert_eq!(error.into_model().to_string(), expected_refusal);
            drop(peer.stdin.take());
            assert!(peer.finish().status.success());
        }
    }

    #[test]
    fn block_writer_emits_one_ack_after_the_final_binary_frame() {
        use dageist_engine_contract::Block;

        let live = epoch(45);
        let id = RequestId::new(7).unwrap();
        let chunk_limit = WireChunk::data_limit();
        let mut payload = vec![17; chunk_limit];
        payload.extend(std::iter::repeat_n(31, chunk_limit));
        payload.extend_from_slice(&[193, 7, 215]);
        let block = Block::from_ipc(4, 2, payload);
        let build_duration = Duration::from_micros(15);
        let packet = transport::BlockPacket::new(live, id, block.clone(), build_duration).unwrap();
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CheckedSink<'a> {
            bytes: Vec<u8>,
            flushes: &'a AtomicUsize,
        }
        impl Write for CheckedSink<'_> {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.bytes.write(bytes)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.flushes.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        }

        let flushes = AtomicUsize::new(0);
        let (events, outgoing) = mpsc::sync_channel(2);
        let raw = thread::scope(|scope| {
            let (commands, incoming) = mpsc::sync_channel(1);
            let writer_events = &events;
            let observed_flushes = &flushes;
            let writer = scope.spawn(move || {
                let mut sink = CheckedSink {
                    bytes: Vec::new(),
                    flushes: observed_flushes,
                };
                transport::run_writer(&mut sink, incoming, writer_events, &Lifecycle::default());
                sink.bytes
            });
            commands
                .send(transport::WriteCommand::Block(packet, None))
                .unwrap();
            for (complete_frames, final_turn) in [(2, false), (3, true)] {
                assert!(
                    matches!(outgoing.recv_timeout(Duration::from_secs(3)).unwrap(),
                    Event::ArrowBoundary { id: current, next_is_final } if current == id && next_is_final == final_turn)
                );
                assert_eq!(flushes.load(Ordering::Relaxed), complete_frames);
                assert!(matches!(
                    outgoing.try_recv(),
                    Err(mpsc::TryRecvError::Empty)
                ));
                commands
                    .send(transport::WriteCommand::AdvanceArrow(id))
                    .unwrap();
            }
            assert!(
                matches!(outgoing.recv_timeout(Duration::from_secs(3)).unwrap(), Event::Written {
                scope: transport::WriteScope::Request(written_id), written: Ok(transport::WriteStatus::Flushed),
            } if written_id == id)
            );
            assert_eq!(flushes.load(Ordering::Relaxed), 4);
            drop(commands);
            writer.join().unwrap()
        });
        assert!(matches!(
            outgoing.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        let mut bytes = raw.as_slice();
        let header = WireControl::decode(&read_peer_frame(&mut bytes).unwrap()).unwrap();
        let description = assert_block_frames(
            &header,
            || read_peer_frame(&mut bytes).unwrap(),
            live,
            id,
            &block,
        );
        assert_eq!(description.build_duration(), build_duration);
        assert!(bytes.is_empty());
    }

    #[test]
    fn one_ready_direct_per_arrow_turn_and_each_terminal_has_its_own_ack() {
        use std::io::{self, Write};
        use std::sync::mpsc::Receiver;
        use std::sync::{Arc, mpsc};
        use std::thread;
        use std::time::{Duration, Instant};

        use dageist_engine_contract::wire::{
            ControlBody, ControlTransfer, FrameKind, NativePath, RequestId, TransferRole,
            WireChunk, WireControl, WireEngineError, WireFrame, WireOperation, WireQuery,
            WireQueryAnswer, WireReply, WireRequest, WireResult, WireTableMetadata, WireTableRef,
        };
        use dageist_engine_contract::{Block, EngineError, HandleOwner, ParquetTable};

        let (_, test) = concat!(
            module_path!(),
            "::one_ready_direct_per_arrow_turn_and_each_terminal_has_its_own_ack"
        )
        .split_once("::")
        .expect("the unit test path is prefixed by the crate name");
        const WAIT: Duration = Duration::from_secs(3);
        const COMPLETED: &str = "dageist writer interleave fixture completed";
        if !child_is(test) {
            let result = wait_for_test_child_with_budget(test_child(test), Duration::from_secs(8));
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(
                String::from_utf8_lossy(&result.stdout)
                    .lines()
                    .any(|line| line == COMPLETED),
                "the intended child fixture did not run to completion"
            );
            return;
        }

        enum Observation {
            Frame(WireFrame),
            Ack(RequestId),
        }

        struct HeldSink {
            pending: Vec<u8>,
            observed: mpsc::SyncSender<Observation>,
            release: Receiver<()>,
            block_id: RequestId,
        }

        impl Write for HeldSink {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.pending.write(bytes)
            }

            fn flush(&mut self) -> io::Result<()> {
                if self.pending.is_empty() {
                    return Ok(());
                }
                let mut bytes = std::io::Cursor::new(std::mem::take(&mut self.pending));
                let frame = read_peer_frame(&mut bytes).expect("one fully framed flush");
                assert_eq!(
                    usize::try_from(bytes.position()).unwrap(),
                    bytes.get_ref().len()
                );
                let first_body_frame = frame.header().kind() == FrameKind::BinaryChunk
                    && WireChunk::decode(&frame).is_ok_and(|chunk| {
                        chunk.address().request() == self.block_id && chunk.address().ordinal() == 0
                    });
                self.observed.send(Observation::Frame(frame)).unwrap();
                if first_body_frame {
                    self.release
                        .recv_timeout(WAIT)
                        .expect("ready replies were staged");
                }
                Ok(())
            }
        }

        let live = epoch(46);
        let [grant, block_id, large, b, c, d] =
            [1, 2, 3, 4, 5, 6].map(|id| RequestId::new(id).unwrap());
        let limit = WireChunk::data_limit();
        let mut bytes = vec![17; limit];
        bytes.extend(std::iter::repeat_n(31, limit));
        bytes.extend_from_slice(&[193, 7, 215]);
        let expected = Block::from_ipc(4, 2, bytes);
        let build_duration = Duration::from_micros(15);
        let observations = thread::scope(|scope| {
            let lifecycle = Arc::new(Lifecycle::default());
            let (events, incoming) = mpsc::sync_channel(EVENT_CAPACITY);
            let (writes, writer_input) = mpsc::sync_channel(1);
            let (writer_events, writer_output) = mpsc::sync_channel(EVENT_CAPACITY);
            let (observed, observations) = mpsc::sync_channel(32);
            let (resume, release) = mpsc::sync_channel(1);
            let (jobs, accepted) = mpsc::sync_channel::<operations::Job>(8);

            let writer_observer = observed.clone();
            let writer_lifecycle = lifecycle.clone();
            let writer = scope.spawn(move || {
                let mut sink = HeldSink {
                    pending: Vec::new(),
                    observed: writer_observer,
                    release,
                    block_id,
                };
                transport::run_writer(&mut sink, writer_input, &writer_events, &writer_lifecycle);
            });
            let forwarded = events.clone();
            let relay = scope.spawn(move || {
                while let Ok(event) = writer_output.recv() {
                    if let Event::Written {
                        scope: transport::WriteScope::Request(id),
                        written,
                        ..
                    } = &event
                    {
                        assert!(matches!(written, Ok(transport::WriteStatus::Flushed)));
                        observed.send(Observation::Ack(*id)).unwrap();
                    }
                    if forwarded.send(event).is_err() {
                        break;
                    }
                }
            });
            let dispatcher = scope.spawn(move || {
                dispatch::serve(
                    live,
                    &incoming,
                    |job| {
                        jobs.send(job).expect("the test completes admitted jobs");
                        Ok(())
                    },
                    &lifecycle,
                    &writes,
                    false,
                    None,
                )
            });

            let submit = |id, operation| {
                let control = WireControl::new(
                    live,
                    Some(id),
                    ControlBody::Request(WireRequest {
                        remaining_ms: 12_000,
                        parent_document: None,
                        operation,
                    }),
                )
                .unwrap();
                let (resume, processed) = mpsc::sync_channel(1);
                events
                    .send(Event::Received(
                        control,
                        Instant::now(),
                        ResumeInput(resume),
                    ))
                    .unwrap();
                processed
                    .recv_timeout(WAIT)
                    .expect("the dispatcher processes the opening");
            };
            let complete = |id, answer| {
                let job = accepted
                    .recv_timeout(WAIT)
                    .expect("a real dispatcher admission");
                assert_eq!(job.permit.request_id(), id);
                drop(job);
                events
                    .send(Event::Answered {
                        id,
                        answer: Ok(answer),
                    })
                    .unwrap();
            };
            let receive = || {
                observations
                    .recv_timeout(WAIT)
                    .expect("a writer observation")
            };

            submit(
                grant,
                WireOperation::OpenParquet {
                    directory: NativePath::from_path(std::path::Path::new("writer-fixture"))
                        .unwrap(),
                },
            );
            complete(
                grant,
                operations::Outcome::OpenedParquet(Ok(ParquetTable::with_payload(
                    &HandleOwner::new(),
                    (),
                ))),
            );
            let Observation::Frame(frame) = receive() else {
                panic!("the table grant flushes before its ACK");
            };
            let control = WireControl::decode(&frame).unwrap();
            assert_eq!((control.epoch(), control.request_id()), (live, Some(grant)));
            let ControlBody::Reply(WireReply::OpenParquet(WireResult::Value(table))) =
                control.into_body()
            else {
                panic!("the Dispatcher must mint a Stored table");
            };
            assert!(matches!(receive(), Observation::Ack(id) if id == grant));

            submit(
                block_id,
                WireOperation::Block {
                    table: WireTableRef::Stored(table),
                    offset: 0,
                    length: 4,
                    columns: vec!["a".to_owned(), "b".to_owned()],
                },
            );
            submit(
                large,
                WireOperation::Ask(WireQuery::PatternGroups {
                    pattern: "(x)".to_owned(),
                }),
            );
            for id in [b, c, d] {
                submit(
                    id,
                    WireOperation::TableMetadata {
                        table: WireTableRef::Stored(table),
                    },
                );
            }
            complete(
                block_id,
                operations::Outcome::Block {
                    block: expected.clone(),
                    build_duration,
                },
            );

            let header = receive();
            let first_chunk = receive();
            assert!(
                matches!(&header, Observation::Frame(frame) if frame.header().kind() == FrameKind::Control)
            );
            assert!(
                matches!(&first_chunk, Observation::Frame(frame) if frame.header().kind() == FrameKind::BinaryChunk)
            );
            let large_string = "x".repeat(FrameKind::Control.payload_limit());
            complete(
                large,
                operations::Outcome::Reply(WireReply::Ask(WireQueryAnswer::PatternGroups(
                    WireResult::Value(vec![large_string]),
                ))),
            );
            for id in [b, c, d] {
                let outcome = if id == c {
                    WireResult::Rejected(WireEngineError::from_model(&EngineError::request(
                        "fixture metadata",
                        "refused",
                    )))
                } else {
                    WireResult::Value(WireTableMetadata {
                        height: id.get(),
                        columns: vec![],
                    })
                };
                complete(
                    id,
                    operations::Outcome::Reply(WireReply::TableMetadata(outcome)),
                );
            }
            // All four Answered sends have finished before the writer can report its boundary.
            resume.send(()).unwrap();

            let mut captured = vec![header, first_chunk];
            let mut acks = 0;
            while acks < 5 {
                let observation = receive();
                acks += usize::from(matches!(&observation, Observation::Ack(_)));
                captured.push(observation);
            }
            events.send(Event::InputEnded).unwrap();
            dispatcher.join().unwrap().unwrap();
            writer.join().unwrap();
            relay.join().unwrap();
            captured.extend(observations.try_iter());
            captured
        });

        let mut frames = Vec::new();
        let mut acks = Vec::new();
        for observation in observations {
            match observation {
                Observation::Frame(frame) => frames.push(frame),
                Observation::Ack(id) => acks.push((id, frames.len())),
            }
        }
        assert_eq!(acks.len(), 5);
        let ack_after = |id, flush| {
            let mut recorded = acks.iter().filter(|&&(seen, _)| seen == id);
            let (_, visible_frames) = recorded.next().expect("one ACK for the exact request");
            assert!(
                *visible_frames >= flush,
                "ACK precedes that request's terminal flush"
            );
            assert!(recorded.next().is_none());
        };

        let mut frames = frames.into_iter();
        let header = WireControl::decode(&frames.next().unwrap()).unwrap();
        let chunk_zero = frames.next().unwrap();
        let check_direct = |control: WireControl| {
            assert_eq!(control.epoch(), live);
            let id = control.request_id().unwrap();
            assert!([b, c, d].contains(&id));
            let ControlBody::Reply(WireReply::TableMetadata(result)) = control.into_body() else {
                panic!("the direct turn keeps its exact operation");
            };
            match result {
                WireResult::Rejected(error) if id == c => {
                    assert!(error.into_model().is_invalid_request())
                }
                WireResult::Value(metadata) if id != c => assert_eq!(metadata.height, id.get()),
                _ => panic!("unexpected direct terminal for this scope"),
            }
            id
        };
        let first_frame = frames.next().expect("direct before chunk one");
        assert_eq!(
            first_frame.header().kind(),
            FrameKind::Control,
            "a ready direct reply must take a turn before Arrow chunk one"
        );
        let first = check_direct(WireControl::decode(&first_frame).unwrap());
        let chunk_one = frames.next().unwrap();
        let second = check_direct(
            WireControl::decode(&frames.next().expect("direct before chunk two")).unwrap(),
        );
        let chunk_two = frames.next().unwrap();
        assert_ne!(first, second);
        let mut arrow_chunks = [chunk_zero, chunk_one, chunk_two].into_iter();
        let metadata = assert_block_frames(
            &header,
            || arrow_chunks.next().unwrap(),
            live,
            block_id,
            &expected,
        );
        assert_eq!(metadata.build_duration(), build_duration);
        assert!(arrow_chunks.next().is_none());
        ack_after(first, 3);
        ack_after(second, 5);
        ack_after(block_id, 6);
        let order = |id| acks.iter().position(|&(seen, _)| seen == id).unwrap();
        assert!(order(first) < order(block_id));
        assert!(order(second) < order(block_id));

        let mut flushed = 6;
        let mut remaining_direct = false;
        let mut saw_large = false;
        while let Some(wire) = frames.next() {
            flushed += 1;
            let control = WireControl::decode(&wire)
                .expect("the delayed outputs start at a control boundary");
            if let ControlBody::Transfer(metadata) = control.body() {
                assert!(!saw_large);
                assert_eq!((control.epoch(), control.request_id()), (live, Some(large)));
                let mut transfer =
                    ControlTransfer::new(live, large, *metadata, TransferRole::Reply).unwrap();
                loop {
                    flushed += 1;
                    let chunk = frames
                        .next()
                        .expect("the delayed large output is contiguous");
                    if let Some(reply) = transfer.push(&chunk).unwrap() {
                        assert_eq!((reply.epoch(), reply.request_id()), (live, Some(large)));
                        assert!(matches!(
                            reply.into_body(),
                            ControlBody::Reply(WireReply::Ask(_))
                        ));
                        break;
                    }
                }
                saw_large = true;
                ack_after(large, flushed);
            } else {
                let last = check_direct(control);
                assert!(!remaining_direct && last != first && last != second);
                remaining_direct = true;
                ack_after(last, flushed);
            }
        }
        assert!(saw_large && remaining_direct);
        writeln!(std::io::stdout().lock(), "\n{COMPLETED}")
            .expect("write the tested child completion marker");
    }

    #[test]
    fn a_large_ready_grant_stays_unminted_through_an_arrow_turn() {
        use dageist_engine_contract::wire::{
            ControlTransfer, NativePath, TransferRole, WireFileFormat, WireTableRef,
        };
        use dageist_engine_contract::{
            Block, ConnectedColumn, Dtype, Frame, HandleOwner, ParquetTable,
        };

        const WAIT: Duration = Duration::from_secs(3);
        let live = epoch(47);
        let [frame_id, stored_id, arrow, large, small] =
            [1, 2, 3, 4, 5].map(|id| RequestId::new(id).unwrap());
        let owner = HandleOwner::new();
        thread::scope(|scope| {
            let lifecycle = Arc::new(Lifecycle::default());
            let dispatcher_lifecycle = lifecycle.clone();
            let (events, inbox) = mpsc::sync_channel(EVENT_CAPACITY);
            let (writes, selected) = mpsc::sync_channel(1);
            let (jobs, admitted) = mpsc::sync_channel::<operations::Job>(8);
            let dispatcher = scope.spawn(move || {
                dispatch::serve(
                    live,
                    &inbox,
                    |job| {
                        jobs.send(job).unwrap();
                        Ok(())
                    },
                    &dispatcher_lifecycle,
                    &writes,
                    false,
                    None,
                )
            });
            let submit = |id, operation| {
                let control = WireControl::new(
                    live,
                    Some(id),
                    ControlBody::Request(WireRequest {
                        remaining_ms: 12_000,
                        parent_document: None,
                        operation,
                    }),
                )
                .unwrap();
                let (resume, processed) = mpsc::sync_channel(1);
                events
                    .send(Event::Received(
                        control,
                        Instant::now(),
                        ResumeInput(resume),
                    ))
                    .unwrap();
                processed.recv_timeout(WAIT).unwrap();
            };
            let complete = |id, answer| {
                let job = admitted.recv_timeout(WAIT).unwrap();
                assert_eq!(job.permit.request_id(), id);
                drop(job);
                events
                    .send(Event::Answered {
                        id,
                        answer: Ok(answer),
                    })
                    .unwrap();
            };
            let acknowledge = |event: Event, expected_id| {
                assert!(matches!(&event, Event::Written {
                    scope: transport::WriteScope::Request(id), written: Ok(transport::WriteStatus::Flushed), ..
                } if *id == expected_id));
                events.send(event).unwrap();
            };
            let mut writer = transport::Writer::default();
            let mut selected_output = || {
                let command = selected.recv_timeout(WAIT).unwrap();
                let mut bytes = Vec::new();
                let receipt = writer.handle(command, &mut bytes, &lifecycle);
                (receipt, std::io::Cursor::new(bytes))
            };
            let path = || NativePath::from_path(std::path::Path::new("grant-fixture")).unwrap();
            let scan = || WireOperation::Scan {
                path: path(),
                format: WireFileFormat::Parquet,
            };

            submit(frame_id, scan());
            complete(
                frame_id,
                operations::Outcome::Scanned(Ok(Frame::with_payload(&owner, ()))),
            );
            let (receipt, mut bytes) = selected_output();
            let control = WireControl::decode(&read_peer_frame(&mut bytes).unwrap()).unwrap();
            let ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))) = control.into_body()
            else {
                panic!("expected the input Frame grant");
            };
            assert_eq!(frame.token().get(), 1);
            acknowledge(receipt, frame_id);

            submit(stored_id, WireOperation::OpenParquet { directory: path() });
            complete(
                stored_id,
                operations::Outcome::OpenedParquet(Ok(ParquetTable::with_payload(&owner, ()))),
            );
            let (receipt, mut bytes) = selected_output();
            let control = WireControl::decode(&read_peer_frame(&mut bytes).unwrap()).unwrap();
            let ControlBody::Reply(WireReply::OpenParquet(WireResult::Value(table))) =
                control.into_body()
            else {
                panic!("expected the input Stored table grant");
            };
            assert_eq!(table.token().get(), 2);
            acknowledge(receipt, stored_id);

            submit(
                arrow,
                WireOperation::Block {
                    table: WireTableRef::Stored(table),
                    offset: 0,
                    length: 1,
                    columns: vec![],
                },
            );
            complete(
                arrow,
                operations::Outcome::Block {
                    block: Block::from_ipc(1, 1, vec![42; WireChunk::data_limit() + 1]),
                    build_duration: Duration::ZERO,
                },
            );
            let (boundary, mut bytes) = selected_output();
            assert!(
                matches!(&boundary, Event::ArrowBoundary { id, next_is_final: true } if *id == arrow)
            );
            let header = WireControl::decode(&read_peer_frame(&mut bytes).unwrap()).unwrap();
            assert_eq!(header.request_id(), Some(arrow));
            let first = read_peer_frame(&mut bytes).unwrap();
            assert_eq!(WireChunk::decode(&first).unwrap().address().ordinal(), 0);
            assert!(read_peer_frame(&mut bytes).is_none());

            submit(
                large,
                WireOperation::ReadColumn {
                    frame,
                    column: "a".to_owned(),
                },
            );
            submit(small, scan());
            let display_len = FrameKind::Control.payload_limit();
            complete(
                large,
                operations::Outcome::Connected(Ok(ConnectedColumn::with_payload(
                    &owner,
                    (),
                    Dtype::Unclassified {
                        name: "large".to_owned(),
                        display: "x".repeat(display_len),
                    },
                ))),
            );
            complete(
                small,
                operations::Outcome::Scanned(Ok(Frame::with_payload(&owner, ()))),
            );
            events.send(boundary).unwrap();

            let (receipt, mut bytes) = selected_output();
            let reply = WireControl::decode(&read_peer_frame(&mut bytes).unwrap()).unwrap();
            assert_eq!((reply.epoch(), reply.request_id()), (live, Some(small)));
            let ControlBody::Reply(WireReply::Scan(WireResult::Value(next_frame))) =
                reply.into_body()
            else {
                panic!("the small Scan should take the only direct turn");
            };
            assert_eq!(next_frame.token().get(), 3);
            assert!(read_peer_frame(&mut bytes).is_none());
            acknowledge(receipt, small);

            let (receipt, mut bytes) = selected_output();
            let final_chunk = read_peer_frame(&mut bytes).unwrap();
            let actual = WireChunk::decode(&final_chunk).unwrap();
            assert_eq!(
                (
                    actual.address().request(),
                    actual.address().ordinal(),
                    actual.bytes()
                ),
                (arrow, 1, &[42][..])
            );
            assert!(read_peer_frame(&mut bytes).is_none());
            acknowledge(receipt, arrow);

            let (receipt, mut bytes) = selected_output();
            let announced = WireControl::decode(&read_peer_frame(&mut bytes).unwrap()).unwrap();
            assert_eq!(
                (announced.epoch(), announced.request_id()),
                (live, Some(large))
            );
            let ControlBody::Transfer(metadata) = announced.into_body() else {
                panic!("the large grant waits and transfers as one body");
            };
            let mut transfer =
                ControlTransfer::new(live, large, metadata, TransferRole::Reply).unwrap();
            let reply = loop {
                let chunk = read_peer_frame(&mut bytes).expect("the large grant is contiguous");
                if let Some(reply) = transfer.push(&chunk).unwrap() {
                    break reply;
                }
            };
            assert!(read_peer_frame(&mut bytes).is_none());
            let ControlBody::Reply(WireReply::ReadColumn(WireResult::Value(column))) =
                reply.into_body()
            else {
                panic!("the delayed grant keeps its column role");
            };
            assert_eq!(column.handle.token().get(), 4);
            let Dtype::Unclassified { name, display } = column.dtype.into_model().unwrap() else {
                panic!("the delayed grant keeps its dtype");
            };
            assert_eq!(name, "large");
            assert_eq!(display.len(), display_len);
            assert!(display.as_bytes().iter().all(|&byte| byte == b'x'));
            acknowledge(receipt, large);
            events.send(Event::InputEnded).unwrap();
            dispatcher.join().unwrap().unwrap();
        });
    }

    fn assert_block_frames(
        header: &WireControl,
        mut next: impl FnMut() -> WireFrame,
        epoch: Epoch,
        id: RequestId,
        expected: &dageist_engine_contract::Block,
    ) -> dageist_engine_contract::wire::WireBlockStream {
        assert_eq!(header.epoch(), epoch);
        assert_eq!(header.request_id(), Some(id));
        let ControlBody::Reply(WireReply::Block(WireResult::Value(description))) = header.body()
        else {
            panic!("expected a direct Arrow block header");
        };
        assert_eq!(description.length_usize().unwrap(), expected.ipc().len());
        assert_eq!(
            (description.rows(), description.columns()),
            (expected.rows(), expected.columns())
        );
        for (ordinal, bytes) in expected.ipc().chunks(WireChunk::data_limit()).enumerate() {
            let frame = next();
            assert_eq!(frame.header().kind(), FrameKind::BinaryChunk);
            let chunk = WireChunk::decode(&frame).unwrap();
            assert_eq!(
                chunk.address(),
                ChunkAddress::new(
                    epoch,
                    id,
                    description.stream(),
                    u32::try_from(ordinal).unwrap()
                )
            );
            assert_eq!(chunk.bytes(), bytes);
        }
        *description
    }

    #[test]
    fn ordinary_started_block_deadline_retires_without_a_second_terminal() {
        const TEST: &str = "engine_worker::tests::streams::ordinary_started_block_deadline_retires_without_a_second_terminal";
        let epoch = epoch(59);
        let id = RequestId::new(2).unwrap();
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_writer(
                epoch,
                None,
                |_| {},
                move |writer, stdout, command, lifecycle| {
                    if matches!(&command, transport::WriteCommand::Block(..))
                        && command.scope() == transport::WriteScope::Request(id)
                    {
                        writer.handle(
                            command,
                            &mut HoldAfterFirstFrame {
                                output: stdout,
                                header_flushed: false,
                            },
                            lifecycle,
                        )
                    } else {
                        writer.handle(command, stdout, lifecycle)
                    }
                },
            ));
        }

        let directory = TableFixture::new();
        let path = NativePath::from_path(&directory.0).unwrap();
        let mut peer = Peer::spawn(TEST);
        peer.control(&operation_request(epoch, 1, table_open(&path, false)));
        let table = opened_table(peer.receive(), epoch, 1, false);
        let block = WireControl::new(
            epoch,
            Some(id),
            ControlBody::Request(WireRequest {
                remaining_ms: 1_000,
                parent_document: None,
                operation: WireOperation::Block {
                    table: WireTableRef::Stored(table),
                    offset: 0,
                    length: 3,
                    columns: Vec::new(),
                },
            }),
        )
        .unwrap();
        peer.control(&block);
        let opened = peer.receive();
        assert_eq!(opened.epoch(), epoch);
        assert_eq!(opened.request_id(), Some(id));
        let ControlBody::Reply(WireReply::Block(WireResult::Value(metadata))) = opened.into_body()
        else {
            panic!("the real native Block must start a successful Arrow output");
        };
        assert_eq!(metadata.rows(), 3);
        assert!(metadata.length() > 0);
        assert!(
            peer.messages
                .recv_timeout(Duration::from_secs(4))
                .expect("the worker must enforce the original output deadline")
                .is_none()
        );
        // Peer retains stdin until the child has exited. No portable client timer is involved.
        assert!(peer.finish().status.success());
    }

    struct HoldAfterFirstFrame<W> {
        output: W,
        header_flushed: bool,
    }

    impl<W: Write> Write for HoldAfterFirstFrame<W> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.header_flushed {
                loop {
                    thread::park();
                }
            }
            self.output.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.output.flush()?;
            self.header_flushed = true;
            Ok(())
        }
    }

    fn table_open(path: &NativePath, as_working_window: bool) -> WireOperation {
        if as_working_window {
            WireOperation::LoadKeys {
                directory: path.clone(),
                key_column: "document_id".into(),
                keys: 99,
            }
        } else {
            WireOperation::OpenParquet {
                directory: path.clone(),
            }
        }
    }

    fn opened_table(
        control: WireControl,
        epoch: Epoch,
        id: u64,
        as_working_window: bool,
    ) -> WireHandle {
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), RequestId::new(id));
        let handle = match (as_working_window, control.into_body()) {
            (true, ControlBody::Reply(WireReply::LoadKeys(WireResult::Value(handle))))
            | (false, ControlBody::Reply(WireReply::OpenParquet(WireResult::Value(handle)))) => {
                handle
            }
            _ => panic!("expected the corresponding native table success"),
        };
        assert_eq!(handle.epoch(), epoch);
        assert_eq!(
            handle.kind(),
            if as_working_window {
                HandleKind::Table
            } else {
                HandleKind::ParquetTable
            }
        );
        handle
    }

    struct TableFixture(std::path::PathBuf);

    impl TableFixture {
        fn new() -> Self {
            let source = SourceCopy::new();
            let directory = source.0.with_extension("published");
            std::fs::create_dir(&directory).expect("an owned table directory");
            let directory = Self(directory);
            std::fs::rename(&source.0, directory.0.join("part-00.parquet"))
                .expect("publish the owned fixture copy");
            directory
        }
    }

    impl Drop for TableFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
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

    #[test]
    fn working_rows_stop_while_a_prior_ack_is_held_skips_collection() {
        check_working_rows_stop(
            "engine_worker::tests::streams::working_rows_stop_while_a_prior_ack_is_held_skips_collection",
            true,
        );
    }

    #[test]
    fn working_rows_stop_after_native_admission_skips_the_existing_checkpoint() {
        check_working_rows_stop(
            "engine_worker::tests::streams::working_rows_stop_after_native_admission_skips_the_existing_checkpoint",
            false,
        );
    }

    const ACTIVE_STOP_MARKER: &str = "test: working rows admitted before collection";

    fn check_working_rows_stop(test: &str, ready: bool) {
        let live = epoch(if ready { 37 } else { 38 });
        if child_is(test) {
            begin_body();
            let held = ready.then_some(HeldAck {
                scope: transport::WriteScope::Request(RequestId::new(1).unwrap()),
                release_on: |event| matches!(event, Event::Received(control, ..) if matches!(control.body(), ControlBody::Stop { call: StoppableCall::WorkingRows })),
            });
            exit_worker(controlled_connection(
                live,
                held,
                hold_first_working_rows_for_stop,
            ));
        }

        let source = SourceCopy::new();
        let mut peer = Peer::spawn(test);
        peer.control(&operation_request(
            live,
            1,
            WireOperation::Scan {
                path: NativePath::from_path(&source.0).expect("native fixture path"),
                format: WireFileFormat::Parquet,
            },
        ));
        let frame = scan_handle(peer.receive(), live, 1);
        std::fs::remove_file(&source.0).expect("remove only the owned lazy source");

        let working = || WireOperation::WorkingRows { frame, rows: 5 };
        peer.control(&operation_request(live, 2, working()));
        await_stderr(&mut peer, ACTIVE_STOP_MARKER);
        peer.control(&stop(live, 2));
        let stopped = peer.receive();
        assert_eq!(stopped.epoch(), live);
        assert_eq!(stopped.request_id(), RequestId::new(2));
        assert!(matches!(
            stopped.into_body(),
            ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(None)))
        ));

        peer.control(&settle(live, 2));
        peer.control(&operation_request(live, 3, working()));
        let collected = peer.receive();
        assert_eq!(collected.epoch(), live);
        assert_eq!(collected.request_id(), RequestId::new(3));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Rejected(error))) =
            collected.into_body()
        else {
            panic!("without a stop the removed source must fail native collection");
        };
        assert!(
            error
                .into_model()
                .to_string()
                .starts_with("collecting the working rows:")
        );

        // One exact late signal for the completed no-stop request is harmless.
        peer.control(&stop(live, 3));
        peer.control(&settle(live, 3));
        peer.control(&request(live, 4, 5_000, None, question()));
        let followup = peer.receive();
        assert_eq!(followup.epoch(), live);
        assert_eq!(followup.request_id(), RequestId::new(4));
        assert!(matches!(
            followup.into_body(),
            ControlBody::Reply(WireReply::Ask(
                WireQueryAnswer::ParseDate(WireResult::Value(value))
            )) if value == "2026-03-03"
        ));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn working_rows_settlement_admits_next_request_before_ack_and_closes_late_stop() {
        const TEST: &str = "engine_worker::tests::streams::working_rows_settlement_admits_next_request_before_ack_and_closes_late_stop";
        let live = epoch(39);
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Request(
                    RequestId::new(3).expect("the second working rows request"),
                ),
                release_on: |event| {
                    matches!(event, Event::Received(control, ..)
                    if control.request_id() == RequestId::new(4)
                        && matches!(control.body(), ControlBody::Request(_)))
                },
            };
            exit_worker(controlled_connection(live, Some(held), |_| {}));
        }

        let source = SourceCopy::new();
        let mut peer = Peer::spawn(TEST);
        peer.control(&operation_request(
            live,
            1,
            WireOperation::Scan {
                path: NativePath::from_path(&source.0).expect("native fixture path"),
                format: WireFileFormat::Parquet,
            },
        ));
        let frame = scan_handle(peer.receive(), live, 1);
        for id in [2, 3] {
            peer.control(&operation_request(
                live,
                id,
                WireOperation::WorkingRows { frame, rows: 2 },
            ));
            let result = peer.receive();
            assert_eq!(result.epoch(), live);
            assert_eq!(result.request_id(), RequestId::new(id));
            assert!(matches!(
                result.into_body(),
                ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(_))))
            ));
            // A matching late stop is harmless until this exact scope settles.
            peer.control(&stop(live, id));
            peer.control(&settle(live, id));
        }

        // The relay queues settlement and the next request before releasing request 3's ACK.
        peer.control(&inline_request(live, 4, 5_000));
        let followup = peer.receive();
        assert_eq!(followup.epoch(), live);
        assert_eq!(followup.request_id(), RequestId::new(4));
        assert!(matches!(
            followup.into_body(),
            ControlBody::Reply(WireReply::Memory(_))
        ));
        peer.control(&stop(live, 3));
        let output = peer.finish();
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("stop does not name an admitted working rows request")
        );
    }

    #[test]
    fn working_rows_unsettled_and_retiring_terminals_close_without_a_second_reply() {
        const TEST: &str = "engine_worker::tests::streams::working_rows_unsettled_and_retiring_terminals_close_without_a_second_reply";
        let live = epoch(46);
        if child_is(TEST) {
            begin_body();
            exit_worker(controlled_connection(live, None, |job| {
                if matches!(
                    job.operation,
                    operations::Operation::WorkingRows { rows: 2, .. }
                ) {
                    job.context.cancel();
                }
            }));
        }

        let unused = WireHandle::new(live, std::num::NonZeroU64::MIN, HandleKind::Frame);
        // A typed rejection keeps its settlement scope. Expiry and cancellation retire directly.
        for (rows, remaining_ms) in [(1, 350), (1, 0), (2, 5_000)] {
            let mut peer = Peer::spawn(TEST);
            peer.control(
                &WireControl::new(
                    live,
                    RequestId::new(1),
                    ControlBody::Request(WireRequest {
                        remaining_ms,
                        parent_document: None,
                        operation: WireOperation::WorkingRows {
                            frame: unused,
                            rows,
                        },
                    }),
                )
                .unwrap(),
            );
            let terminal = peer.receive();
            assert_eq!(terminal.epoch(), live);
            assert_eq!(terminal.request_id(), RequestId::new(1));
            match (rows, remaining_ms, terminal.into_body()) {
                (1, 350, ControlBody::Reply(WireReply::WorkingRows(WireResult::Rejected(_)))) => {}
                (1, 0, ControlBody::Reply(WireReply::WorkingRows(WireResult::Engine(error)))) => {
                    assert!(error.into_model().is_deadline_exceeded());
                }
                (2, _, ControlBody::Reply(WireReply::WorkingRows(WireResult::Engine(error)))) => {
                    assert!(error.into_model().is_cancelled());
                }
                _ => panic!("expected the corresponding typed WorkingRows terminal"),
            }
            assert!(
                peer.messages
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .is_none()
            );
            assert!(peer.finish().status.success());
        }
    }

    #[test]
    fn held_sample_allows_later_working_rows_to_finish_in_same_epoch() {
        use std::fs::{self, OpenOptions};
        use std::path::PathBuf;

        use dageist_engine_contract::wire::WireSampleSpec;

        const TEST: &str = "engine_worker::tests::streams::held_sample_allows_later_working_rows_to_finish_in_same_epoch";
        const SAMPLE_STARTED: &str = "overlap sample entered native runner";
        const SCAN: u64 = 1;
        const SAMPLE: u64 = 2;
        const ROWS: u64 = 3;

        struct SampleRoot(PathBuf);

        impl Drop for SampleRoot {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        let live = epoch(47);
        if child_is(TEST) {
            begin_body();
            exit_worker(controlled_connection(live, None, |job| {
                if matches!(&job.operation, operations::Operation::GenerateSample { .. }) {
                    diagnostic(format_args!("{SAMPLE_STARTED}"));
                }
            }));
        }

        let source = SourceCopy::new();
        let root = source.0.with_extension("sample-output");
        fs::create_dir(&root).expect("create an owned sample fixture directory");
        let root = SampleRoot(root);
        let destination = root.0.join("generated");
        let partial = root.0.join("generated.partial");
        let lock_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(root.0.join("generated.lock"))
            .expect("create the generation lock file");
        lock_file.try_lock().expect("hold the destination lock");

        let mut peer = Peer::spawn(TEST);
        peer.control(&operation_request(
            live,
            SCAN,
            WireOperation::Scan {
                path: NativePath::from_path(&source.0).expect("native source path"),
                format: WireFileFormat::Parquet,
            },
        ));
        let frame = scan_handle(peer.receive(), live, SCAN);

        let sample = WireControl::new(
            live,
            RequestId::new(SAMPLE),
            ControlBody::Request(WireRequest {
                // The earlier job outlives both bounded fixture waits before lock release.
                remaining_ms: 20_000,
                parent_document: None,
                operation: WireOperation::GenerateSample {
                    directory: NativePath::from_path(&destination)
                        .expect("native sample destination"),
                    spec: WireSampleSpec {
                        keys: 2,
                        filler_columns: 0,
                    },
                },
            }),
        )
        .expect("an addressed sample generation request");
        peer.control(&sample);
        await_stderr(&mut peer, SAMPLE_STARTED);
        assert!(!destination.try_exists().expect("inspect the destination"));
        assert!(!partial.try_exists().expect("inspect the partial directory"));

        peer.control(&operation_request(
            live,
            ROWS,
            WireOperation::WorkingRows { frame, rows: 2 },
        ));
        let later = peer.receive();
        assert_eq!(later.epoch(), live);
        assert_eq!(later.request_id(), RequestId::new(ROWS));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
            later.into_body()
        else {
            panic!("the later native collection must complete while the sample lock is held");
        };
        assert_eq!(rows.handle.kind(), HandleKind::WorkingRows);
        assert!(
            rows.estimated_bytes > 0,
            "collect a nonempty Parquet working window"
        );
        peer.control(&settle(live, ROWS));
        assert!(!destination.try_exists().expect("inspect the destination"));
        assert!(!partial.try_exists().expect("inspect the partial directory"));
        drop(lock_file);

        let earlier = peer.receive();
        assert_eq!(earlier.epoch(), live);
        assert_eq!(earlier.request_id(), RequestId::new(SAMPLE));
        let ControlBody::Reply(WireReply::GenerateSample(WireResult::Value(paths))) =
            earlier.into_body()
        else {
            panic!("sample generation must complete after the destination lock is released");
        };
        let [path]: [NativePath; 1] = paths.try_into().expect("two keys produce one sample part");
        let path = path.into_path().expect("the native sample path");
        assert_eq!(path, destination.join("documents-0000.parquet"));
        assert!(path.is_file());
        assert!(!partial.try_exists().expect("inspect the partial directory"));

        peer.control(&release(live, vec![rows.handle, frame]));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn full_credit_accepts_the_next_opening_after_the_held_settled_reply_ack() {
        const TEST: &str = "engine_worker::tests::streams::full_credit_accepts_the_next_opening_after_the_held_settled_reply_ack";
        const SCAN: u64 = 1;
        const HELD: u64 = 2;
        const CREDIT_LIMIT: u64 = 8;
        const NEXT: u64 = HELD + CREDIT_LIMIT;

        let live = epoch(48);
        if child_is(TEST) {
            begin_body();
            let held = HeldAck {
                scope: transport::WriteScope::Request(
                    RequestId::new(HELD).expect("the held working rows request"),
                ),
                release_on: |event| {
                    // This received opening is enqueued before the relay unblocks the ACK.
                    matches!(event, Event::Received(control, ..)
                        if control.request_id() == RequestId::new(NEXT)
                            && matches!(control.body(), ControlBody::Request(_)))
                },
            };
            exit_worker(controlled_connection(live, Some(held), |_| {}));
        }

        let source = SourceCopy::new();
        let mut peer = Peer::spawn(TEST);
        peer.control(&operation_request(
            live,
            SCAN,
            WireOperation::Scan {
                path: NativePath::from_path(&source.0).expect("native source path"),
                format: WireFileFormat::Parquet,
            },
        ));
        let frame = scan_handle(peer.receive(), live, SCAN);
        peer.control(&operation_request(
            live,
            HELD,
            WireOperation::WorkingRows { frame, rows: 2 },
        ));
        let first = peer.receive();
        assert_eq!(first.epoch(), live);
        assert_eq!(first.request_id(), RequestId::new(HELD));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(held_rows)))) =
            first.into_body()
        else {
            panic!("the first working rows reply must be visible while its local ACK is held");
        };
        assert!(held_rows.estimated_bytes > 0);
        peer.control(&settle(live, HELD));

        // The writer cannot acknowledge any of these seven requests behind HELD.
        for id in HELD + 1..NEXT {
            peer.control(&request(live, id, 5_000, None, question()));
        }
        peer.control(&operation_request(
            live,
            NEXT,
            WireOperation::WorkingRows { frame, rows: 2 },
        ));

        let mut replies = Vec::new();
        let mut handles = vec![held_rows.handle, frame];
        for _ in HELD + 1..=NEXT {
            let terminal = peer.receive();
            assert_eq!(terminal.epoch(), live);
            let id = terminal
                .request_id()
                .expect("addressed terminal reply")
                .get();
            replies.push(id);
            if id == NEXT {
                let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
                    terminal.into_body()
                else {
                    panic!("the pending opening must run when the held reply frees credit");
                };
                assert_eq!(rows.estimated_bytes, held_rows.estimated_bytes);
                handles.push(rows.handle);
                peer.control(&settle(live, NEXT));
            } else {
                assert!(matches!(
                    terminal.into_body(),
                    ControlBody::Reply(WireReply::Ask(_))
                ));
            }
        }
        replies.sort_unstable();
        assert_eq!(replies, (HELD + 1..=NEXT).collect::<Vec<_>>());

        peer.control(&release(live, handles));
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn a_later_collection_completes_while_the_first_is_in_its_native_checkpoint() {
        const TEST: &str = "engine_worker::tests::streams::a_later_collection_completes_while_the_first_is_in_its_native_checkpoint";
        const FIRST: u64 = 2;
        const LATER: u64 = 3;
        const FIRST_ENTERED: &str = "first collection reached its native checkpoint";
        let live = epoch(49);
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_observers(live, None, |native| {
                native.observe_working_rows(|id, _| {
                    if id.get() == FIRST {
                        let gate = CheckpointLocks::open_in_child(id);
                        diagnostic(format_args!("{FIRST_ENTERED}"));
                        gate.lock()
                            .expect("release the first collection checkpoint");
                    }
                });
            }));
        }

        let source = SourceCopy::new();
        let gates = CheckpointLocks::new(&source);
        let first_gate = gates.hold(FIRST);
        let mut peer = Peer::spawn_with_checkpoints(TEST, &gates);
        let frame = scan_checkpoint_source(&mut peer, live, &source);

        peer.control(&checkpoint_collection(live, FIRST, frame));
        await_stderr(&mut peer, FIRST_ENTERED);
        peer.control(&checkpoint_collection(live, LATER, frame));
        assert_native_working_window_and_settle(&mut peer, live, LATER);

        drop(first_gate);
        assert_native_working_window_and_settle(&mut peer, live, FIRST);
        drop(peer.stdin.take());
        assert!(peer.finish().status.success());
    }

    #[test]
    fn native_cancellation_retires_another_live_collection_without_its_reply() {
        use std::sync::atomic::{AtomicU8, Ordering};

        const TEST: &str = "engine_worker::tests::streams::native_cancellation_retires_another_live_collection_without_its_reply";
        const CANCEL: u64 = 2;
        const OTHER: u64 = 3;
        const BOTH_ENTERED: &str = "both collections reached their native checkpoints";
        static ARRIVED: AtomicU8 = AtomicU8::new(0);
        let live = epoch(50);
        if child_is(TEST) {
            begin_body();
            exit_worker(connection_with_observers(live, None, |native| {
                native.observe_working_rows(|id, request| {
                    let bit = match id.get() {
                        CANCEL => 1,
                        OTHER => 2,
                        _ => panic!("unexpected checkpoint request {id:?}"),
                    };
                    let gate = CheckpointLocks::open_in_child(id);
                    let arrived = ARRIVED.fetch_or(bit, Ordering::AcqRel);
                    if arrived != 3 && (arrived | bit) == 3 {
                        diagnostic(format_args!("{BOTH_ENTERED}"));
                    }
                    gate.lock().expect("release a native collection checkpoint");
                    if id.get() == CANCEL {
                        request.cancel();
                    }
                });
            }));
        }

        let source = SourceCopy::new();
        let gates = CheckpointLocks::new(&source);
        let cancel_gate = gates.hold(CANCEL);
        let other_gate = gates.hold(OTHER);
        let mut peer = Peer::spawn_with_checkpoints(TEST, &gates);
        let frame = scan_checkpoint_source(&mut peer, live, &source);

        peer.control(&checkpoint_collection(live, CANCEL, frame));
        peer.control(&checkpoint_collection(live, OTHER, frame));
        await_stderr(&mut peer, BOTH_ENTERED);
        drop(cancel_gate);

        let reply = peer.receive();
        assert_eq!(reply.epoch(), live);
        assert_eq!(reply.request_id(), RequestId::new(CANCEL));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Engine(error))) =
            reply.into_body()
        else {
            panic!("the exact cancelled collection must retire with its typed error");
        };
        let error = error.into_model();
        assert!(error.is_cancelled());
        assert_eq!(error.to_string(), "engine request: cancelled");
        assert!(
            peer.messages
                .recv_timeout(Duration::from_secs(5))
                .expect("the cancelled worker closes its output")
                .is_none(),
            "the other live collection must have no terminal reply"
        );

        // The connection must retire without a Settle, an input EOF, or release of OTHER.
        assert!(peer.finish().status.success());
        drop(other_gate);
    }

    fn scan_checkpoint_source(peer: &mut Peer, live: Epoch, source: &SourceCopy) -> WireHandle {
        const SCAN: u64 = 1;
        peer.control(&operation_request(
            live,
            SCAN,
            WireOperation::Scan {
                path: NativePath::from_path(&source.0).expect("native source path"),
                format: WireFileFormat::Parquet,
            },
        ));
        scan_handle(peer.receive(), live, SCAN)
    }

    fn checkpoint_collection(live: Epoch, id: u64, frame: WireHandle) -> WireControl {
        WireControl::new(
            live,
            RequestId::new(id),
            ControlBody::Request(WireRequest {
                // Gate release and cancellation, rather than deadline, decide this outcome.
                remaining_ms: 30_000,
                parent_document: None,
                operation: WireOperation::WorkingRows { frame, rows: 2 },
            }),
        )
        .expect("an addressed collection request")
    }

    fn assert_native_working_window_and_settle(peer: &mut Peer, live: Epoch, id: u64) {
        let reply = peer.receive();
        assert_eq!(reply.epoch(), live);
        assert_eq!(reply.request_id(), RequestId::new(id));
        let ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(rows)))) =
            reply.into_body()
        else {
            panic!("expected a successfully collected native working window");
        };
        assert!(
            rows.estimated_bytes > 0,
            "collect a nonempty Parquet working window"
        );
        peer.control(&settle(live, id));
    }

    struct CheckpointLocks(std::path::PathBuf);

    impl CheckpointLocks {
        const ENV: &str = "DAGEIST_TEST_WORKER_CHECKPOINT_LOCKS";

        fn new(source: &SourceCopy) -> Self {
            let directory = source.0.with_extension("native-checkpoints");
            std::fs::create_dir(&directory).expect("create a private checkpoint directory");
            Self(directory)
        }

        fn hold(&self, id: u64) -> std::fs::File {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(self.0.join(id.to_string()))
                .expect("create a private checkpoint lock");
            file.try_lock().expect("hold the checkpoint lock");
            file
        }

        fn open_in_child(id: RequestId) -> std::fs::File {
            let directory = std::path::PathBuf::from(
                std::env::var_os(Self::ENV).expect("worker checkpoint directory"),
            );
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(directory.join(id.get().to_string()))
                .expect("open the existing checkpoint lock")
        }
    }

    impl Drop for CheckpointLocks {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn settle(epoch: Epoch, id: u64) -> WireControl {
        WireControl::new(
            epoch,
            RequestId::new(id),
            ControlBody::Settle {
                call: StoppableCall::WorkingRows,
            },
        )
        .expect("an addressed settlement")
    }

    fn stop(epoch: Epoch, id: u64) -> WireControl {
        WireControl::new(
            epoch,
            RequestId::new(id),
            ControlBody::Stop {
                call: StoppableCall::WorkingRows,
            },
        )
        .expect("an addressed cooperative stop")
    }

    fn hold_first_working_rows_for_stop(job: &operations::Job) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static FIRST: AtomicBool = AtomicBool::new(true);
        if let Some(stop) = job.operation.stop()
            && FIRST.swap(false, Ordering::Relaxed)
        {
            diagnostic(format_args!("{ACTIVE_STOP_MARKER}"));
            let deadline = Instant::now() + Duration::from_secs(4);
            while !stop.requested() {
                assert!(
                    Instant::now() < deadline,
                    "cooperative stop did not reach admitted work"
                );
                thread::sleep(Duration::from_millis(2));
            }
        }
    }

    fn await_stderr(peer: &mut Peer, marker: &'static str) {
        let stderr = peer
            .child
            .as_mut()
            .expect("owned worker")
            .stderr
            .take()
            .expect("owned stderr pipe");
        let (progress, seen) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut stderr = BufReader::new(stderr);
            let mut line = Vec::new();
            let mut announced = false;
            loop {
                line.clear();
                match stderr.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) if !announced && String::from_utf8_lossy(&line).contains(marker) => {
                        announced = true;
                        let _ = progress.send(());
                    }
                    Ok(_) => {}
                }
            }
        });
        seen.recv_timeout(Duration::from_secs(5))
            .expect("the native lane admitted working rows");
    }

    struct SourceCopy(std::path::PathBuf);

    impl SourceCopy {
        fn new() -> Self {
            use std::time::{SystemTime, UNIX_EPOCH};
            let path = std::env::temp_dir().join(format!(
                "dageist-worker-stop-{}-{}.parquet",
                process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .expect("time after epoch")
                    .as_nanos(),
            ));
            let fixture = dageist_test_support::corpus::timing_table("documents.parquet");
            std::fs::copy(fixture, &path).expect("an owned copy of the fixture");
            Self(path)
        }
    }

    impl Drop for SourceCopy {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn delayed_ack_connection(live: Epoch, unblock: fn(&Event) -> bool) -> Result<(), WorkerError> {
        let held = HeldAck {
            scope: transport::WriteScope::Request(RequestId::new(1).expect("the first request")),
            release_on: unblock,
        };
        controlled_connection(live, Some(held), |_| {})
    }

    #[derive(Clone, Copy)]
    struct HeldAck {
        scope: transport::WriteScope,
        release_on: fn(&Event) -> bool,
    }

    fn controlled_connection(
        live: Epoch,
        held: Option<HeldAck>,
        before_native: fn(&operations::Job),
    ) -> Result<(), WorkerError> {
        connection_with_observers(live, held, |native| native.observe_jobs(before_native))
    }

    fn connection_with_observers(
        live: Epoch,
        held: Option<HeldAck>,
        configure_native: impl FnOnce(&mut operations::NativePool),
    ) -> Result<(), WorkerError> {
        connection_with_writer(
            live,
            held,
            configure_native,
            |writer, stdout, command, lifecycle| writer.handle(command, stdout, lifecycle),
        )
    }

    fn connection_with_writer(
        live: Epoch,
        held: Option<HeldAck>,
        configure_native: impl FnOnce(&mut operations::NativePool),
        mut write: impl FnMut(
            &mut transport::Writer,
            &mut io::StdoutLock<'_>,
            transport::WriteCommand,
            &Lifecycle,
        ) -> Event
        + Send
        + 'static,
    ) -> Result<(), WorkerError> {
        let lifecycle = Arc::new(Lifecycle::default());
        let (events, incoming) = mpsc::sync_channel(EVENT_CAPACITY);
        let (read_events, read_incoming) = mpsc::sync_channel(EVENT_CAPACITY);
        let (release, delay) = mpsc::sync_channel(1);

        let reader_lifecycle = Arc::clone(&lifecycle);
        thread::spawn(move || read_stdin(&read_events, &reader_lifecycle));
        let relay_events = events.clone();
        thread::spawn(move || {
            for event in read_incoming {
                let ready = held.is_some_and(|held| (held.release_on)(&event));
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

        let (writes, write_rx) = mpsc::sync_channel::<transport::WriteCommand>(1);
        let write_events = events.clone();
        let write_lifecycle = Arc::clone(&lifecycle);
        thread::spawn(move || {
            let mut stdout = io::stdout().lock();
            let mut writer = transport::Writer::default();
            for command in write_rx {
                let event = write(&mut writer, &mut stdout, command, &write_lifecycle);
                if held.is_some_and(|held| {
                    matches!(&event,
                    Event::Written { scope, written: Ok(transport::WriteStatus::Flushed) }
                    if *scope == held.scope)
                }) {
                    delay
                        .recv_timeout(Duration::from_secs(5))
                        .expect("read the next input before acknowledging");
                }
                let keeps_writing = matches!(
                    &event,
                    Event::ArrowBoundary { .. }
                        | Event::Written {
                            written: Ok(transport::WriteStatus::Flushed
                                | transport::WriteStatus::ExpiredBeforeStart
                                | transport::WriteStatus::ExpiredAfterStart),
                            ..
                        }
                );
                if !send_event(&write_events, event) || !keeps_writing {
                    return;
                }
            }
        });
        let mut native = operations::NativePool::new(events, time_zone_policy());
        configure_native(&mut native);
        let document_policy = native.document_policy();
        let result = dispatch::serve(
            live,
            &incoming,
            |job| native.launch(job),
            &lifecycle,
            &writes,
            false,
            document_policy,
        );
        drop(incoming);
        if lifecycle.native_running() {
            exit_worker(terminal_result(&lifecycle, result));
        }
        native.join()?;
        terminal_result(&lifecycle, result)
    }
}
