//! The controlled worker: the worker's side of the protocol, misbehaving as its scenario says.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::process;

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    Capability, CompatibilityDigest, ControlBody, Epoch, FRAME_HEADER_LEN, FrameKind,
    PROTOCOL_VERSION, RequestId, StreamId, Welcome, WireControl, WireFrame, WireOperation,
    WireQuery, WireQueryAnswer, WireReply, WireRequest, WireResult,
};

use crate::scenarios::pure_cache::{Case, REPLACEMENT_BUILD};
use crate::scenarios::*;
mod documents;
mod frames;
mod memory;
mod panic;
mod protocol_fuzz;
mod pure_cache;
mod wire;

use self::{documents::*, frames::*, memory::*, panic::*, wire::*};

pub(crate) fn worker(scenario: &str, root: &Path) {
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
    let terminal_fixture = matches!(scenario, "exit-twice" | MEMORY_BEFORE_REPLACEMENT_EXIT)
        && fs::read_to_string(root.join("launches"))
            .unwrap()
            .lines()
            .count()
            <= 2;

    if scenario == "environment" {
        // The client launches the worker in the environment its caller has and sets and removes
        // nothing of its own, whatever the policy it holds the worker to.
        for (variable, inherited) in INHERITED_ENV {
            assert_eq!(
                env::var_os(variable).as_deref(),
                Some(OsStr::new(inherited)),
                "the client changed {variable}"
            );
        }
        assert!(root.join("spill").is_dir());
    }
    if scenario == "environment-supplied" {
        // The changes the launch supplies reach the worker in order, and only the names they
        // mention differ from what the launching process has.
        let seen = |variable: &str| env::var_os(variable);
        assert_eq!(
            seen("DAGEIST_TEST_SUPPLIED").as_deref(),
            Some(OsStr::new("second"))
        );
        assert_eq!(seen(DROPPED_ENV.0), None);
        assert_eq!(
            seen("POLARS_TEMP_DIR").as_deref(),
            Some(OsStr::new("supplied spill root"))
        );
        assert_eq!(seen("POLARS_VERBOSE"), None);
        for (variable, inherited) in INHERITED_ENV {
            if !matches!(variable, "POLARS_TEMP_DIR" | "POLARS_VERBOSE") {
                assert_eq!(seen(variable).as_deref(), Some(OsStr::new(inherited)));
            }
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
    let cache = Case::from_scenario(scenario);
    if cache == Some(Case::Rebuilt) && !first {
        welcome.build = REPLACEMENT_BUILD;
    }
    let frame_fixture = scenario.starts_with("frame-");
    if frame_fixture {
        welcome.capabilities.push(Capability::Frames);
    }
    if scenario.starts_with("frame-document-") {
        welcome.capabilities.push(Capability::Documents);
    }
    if scenario.starts_with("frame-table-") {
        welcome.capabilities.push(Capability::Tables);
    }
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

    if let Some(cache) = cache {
        pure_cache::serve(&mut input, &mut output, root, epoch, cache, first);
        return;
    }
    if scenario == "frame-document-held-cancellation" {
        serve_held_document_cancellation(&mut input, &mut output, root, epoch, first);
        return;
    }
    if let Some(case) = [
        MultipartDecideFixture::Report,
        MultipartDecideFixture::Deadline,
        MultipartDecideFixture::WrongStream,
    ]
    .into_iter()
    .find(|case| case.scenario() == scenario)
    {
        serve_multipart_decide_fixture(&mut input, &mut output, root, epoch, case);
        return;
    }
    if let Some(case) = [
        MultipartCastLiteralFixture::Report,
        MultipartCastLiteralFixture::Deadline,
        MultipartCastLiteralFixture::WrongStream,
    ]
    .into_iter()
    .find(|case| case.scenario() == scenario)
    {
        serve_multipart_cast_literal_fixture(&mut input, &mut output, root, epoch, case);
        return;
    }
    if scenario == "frame-document-multipart-lookup" {
        serve_multipart_lookup_fixture(&mut input, &mut output, root, epoch);
        return;
    }
    if scenario == "frame-document-multipart-terminal" {
        serve_multipart_terminal_fixture(&mut input, &mut output, root, epoch);
        return;
    }
    if matches!(
        scenario,
        "frame-document-multipart-walk" | "frame-document-parked-walk-stop"
    ) {
        let stopping = scenario == "frame-document-parked-walk-stop";
        serve_multipart_walk_fixture(&mut input, &mut output, root, epoch, stopping);
        return;
    }
    if scenario == "frame-document-children" {
        serve_document_child_fixture(&mut input, &mut output, root, epoch);
        return;
    }
    if let Some(case) = CooperativeSchemaResolutionFixture::ALL
        .into_iter()
        .find(|case| case.name() == scenario)
    {
        serve_cooperative_schema_resolution_fixture(&mut input, &mut output, root, epoch, case);
        return;
    }
    if let Some(case) = WorkingDocumentFixture::ALL
        .into_iter()
        .find(|case| case.case() == scenario)
    {
        serve_working_document(&mut input, &mut output, epoch, case);
        return;
    }
    if scenario.starts_with("frame-document-") {
        serve_document_schema_resolution_fixture(
            &mut input,
            &mut output,
            epoch,
            SchemaResolutionFixture::from_name(scenario),
        );
        return;
    }
    if scenario == PANIC_BESIDE_QUESTION {
        serve_panic_fixture(&mut input, &mut output, root, epoch, first);
        return;
    }
    if scenario == MEMORY_SILENT {
        serve_silent_memory_fixture(&mut input, &mut output, root, epoch);
        return;
    }
    if let Some(held) = match scenario {
        MEMORY_BESIDE_QUESTION => Some(1),
        MEMORY_SATURATED => Some(CALL_SLOTS),
        _ => None,
    } {
        serve_memory_fixture(&mut input, &mut output, root, epoch, held);
        return;
    }
    if matches!(scenario, "held-request" | "frame-stop-queued") {
        serve_held_opening_fixture(
            &mut input,
            &mut output,
            root,
            epoch,
            scenario == "frame-stop-queued",
        );
        return;
    }
    if scenario == "frame-overlap-release" {
        serve_overlap_release_fixture(&mut input, &mut output, root, epoch);
        return;
    }
    if scenario == "frame-nine-after-settle" {
        serve_settled_credit_fixture(&mut input, &mut output, root, epoch);
        return;
    }

    if first
        && matches!(
            scenario,
            "parallel-earliest-deadline" | "frame-parallel-native-retirement"
        )
    {
        serve_parallel_retirement_fixture(
            &mut input,
            &mut output,
            root,
            epoch,
            scenario == "frame-parallel-native-retirement",
        );
        return;
    }
    if frame_fixture && scenario != "frame-parallel-native-retirement" {
        serve_frame_fixture(&mut input, &mut output, root, epoch, scenario);
        return;
    }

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
                        operation: WireOperation::Ask(WireQuery::ParseDate {
                            date: String::new(),
                        }),
                    })),
                    "stream-early-wrong-answer" => Some(ControlBody::Reply(WireReply::Ask(
                        WireQueryAnswer::CheckPattern(WireResult::Value(())),
                    ))),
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
        if matches!(
            control.body(),
            ControlBody::Request(request) if matches!(request.operation, WireOperation::Memory)
        ) {
            send_control(
                &mut output,
                epoch,
                Some(id),
                ControlBody::Reply(WireReply::Memory(MEMORY)),
            );
            continue;
        }
        let ControlBody::Request(request) = control.into_body() else {
            panic!("client sent a message other than Request after Welcome");
        };
        assert_eq!(request.parent_document, None);
        assert!((1..=CALL_BUDGET.as_millis() as u64).contains(&request.remaining_ms));
        let WireOperation::Ask(WireQuery::ParseDate { date: string }) = &request.operation else {
            panic!("expected questions operation");
        };
        if scenario == "stream-ceiling" {
            assert!(string == "ordinary query after oversized control");
        }
        let reply = ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
            WireResult::Value(format!("{}:{string}", id.get())),
        )));
        if first && scenario == "abort" {
            process::abort();
        }
        if terminal_fixture || (first && scenario == "exit-then-stall") {
            process::exit(if first { 41 } else { 42 });
        }
        if first && scenario == "duplicate-reply" && id.get() == 2 {
            assert_eq!(string, "break pipe");
            send_control(
                &mut output,
                epoch,
                RequestId::new(1),
                ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
                    WireResult::Value("1:completed earlier".into()),
                ))),
            );
            continue;
        }
        if id.get() == 1 && (first || scenario == "exit-then-stall") {
            fs::write(epoch_marker(root, "request", epoch), []).unwrap();
            match scenario {
                "generated-protocol" => {
                    protocol_fuzz::respond(&mut output, root, epoch, id, string, reply);
                    continue;
                }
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
                "stall" | "exit-then-stall" => wait_for_path(&epoch_marker(root, "release", epoch)),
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
    if scenario == "healthy" {
        fs::write(epoch_marker(root, "stdin-eof", epoch), []).unwrap();
    }
}

// The lookups from a scenario name to its fixture belong to the worker alone: the tests name
// each fixture directly.

impl Case {
    fn from_scenario(scenario: &str) -> Option<Self> {
        [
            Self::Repeated,
            Self::Rebuilt,
            Self::SameBuild,
            Self::ParentTurn,
            Self::CancelledTurn,
        ]
        .into_iter()
        .find(|case| case.scenario() == scenario)
    }
}

impl SchemaResolutionFixture {
    fn from_name(name: &str) -> Self {
        [
            Self::Complete,
            Self::Stop,
            Self::Empty,
            Self::Refusal,
            Self::Rejected,
            Self::Deadline,
            Self::EngineDecision,
            Self::BeforeWalk,
            Self::AfterAllow,
            Self::RefusalThenValid,
            Self::AfterEngine,
        ]
        .into_iter()
        .find(|case| case.name() == name)
        .expect("known direct document fixture")
    }
}

impl CooperativeSchemaResolutionFixture {
    const ALL: [Self; 4] = [
        Self::HeldLookup,
        Self::HeldCastLiteral,
        Self::LateDecision,
        Self::Engine,
    ];
}

impl WorkingDocumentFixture {
    const ALL: [Self; 5] = [
        Self::CountedZero,
        Self::CountedFailure,
        Self::PreviewPrefix,
        Self::PreviewRefusal,
        Self::PreviewStop,
    ];
}
