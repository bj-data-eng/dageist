use std::cell::Cell;
use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure, WorkerLaunch, WorkerReadiness};
use dageist_engine_contract::LiteralValue;
use dageist_engine_contract::polars::{LocalPolarsQuestions, QueryError};
use dageist_engine_contract::wire::WireDocumentTurn;
use dageist_engine_contract::wire::{
    BuildIdentity, Capability, ChunkAddress, ChunkError, CompatibilityDigest, ControlBody,
    ControlPacket, ControlStream, ControlTransfer, Epoch, FRAME_HEADER_LEN, FrameError,
    FrameHeader, FrameKind, HandleKind, ModelError, PROTOCOL_VERSION, RequestId, StreamId,
    TransferError, TransferRole, Welcome, WireBlockStream, WireChunk, WireColumnDescription,
    WireColumnInfo, WireConnectedColumn, WireControl, WireDtype, WireEngineError, WireFileFormat,
    WireFirstValues, WireFrame, WireHandle, WireInput, WireInputDescription, WireInputKind,
    WireInputs, WireListOrigin, WireOperation, WireOrigin, WirePreview, WireQuery, WireQueryAnswer,
    WireReply, WireRequest, WireResult, WireScalar, WireSchema, WireTableMetadata, WireTableRef,
    WireWorkingRows,
};
use dageist_engine_contract::wire::{
    WireDecision, WireDocumentExecution, WireDocumentMode, WireNativeOutcome, WireNativeStep,
    WireStepId, WireStepRefusal, WireStepRows, WireWalkTurn,
};
use dageist_engine_contract::{
    ColumnDescription, ColumnInfo, ConnectedColumn, Dtype, Engine, EngineError, Field, FileFormat,
    FirstValues, Frame, HandleError, HandleOwner, InputDescription, InputError, InputKind, Inputs,
    ListOrigin, Origin, ParquetTable, RequestContext, Scalar, ScalarValue, Schema, Table,
    TableMetadata, TableRef, TimeZonePolicy,
};

use dageist_engine_contract::{
    AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, Given, InputLiteral,
    NativeOutcome, Place, RunCause, StepDecision, StepId, StepRefusal, StepRows, Value, WalkTurn,
};

use dageist_engine_contract::{
    Expression, ExpressionDtypes, NativeStep, Resolution, Segment, Start,
};

use dageist_engine_contract::DocumentDtype;

#[path = "controlled_worker/protocol_fuzz.rs"]
mod protocol_fuzz;
#[path = "controlled_worker/pure_cache.rs"]
mod pure_cache;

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
const FRAME_PATH: &str = "controlled dataframe.parquet";
const REJECTED_FRAME_PATH: &str = "refused controlled dataframe.parquet";
const FIXTURE_PARAMETER: &str = "170141183460469231731687303715884105727";
const WINDOW_DIRECTORY: &str = "controlled window cache";
const STORED_DIRECTORY: &str = "controlled stored cache";
const TABLE_KEY_COLUMN: &str = "source_key";
const TABLE_KEYS: u32 = 7;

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
        Some(flag) if flag == "--generated-protocol" => protocol_fuzz::run(),
        Some(flag) if flag == "--direct-document-children" => {
            a_live_document_borrows_one_child_credit_for_editor_questions()
        }
        Some(flag) if flag == "--cancel-held-document-gate" => {
            cancelling_a_held_document_gate_reaps_the_original_worker()
        }
        Some(flag) if flag == "--multipart-document-walk" => {
            a_multipart_walk_reaches_its_exact_borrowed_gate()
        }
        Some(flag) if flag == "--multipart-walk-plan-stop" => {
            a_stopped_plan_drains_its_multipart_walk()
        }
        Some(flag) if flag == "--multipart-document-decide" => {
            a_multipart_decide_sends_the_full_authored_utf8_selection()
        }
        Some(flag) if flag == "--multipart-document-decide-expiry" => {
            an_expiry_must_match_the_active_multipart_decide()
        }
        Some(flag) if flag == "--multipart-document-terminal" => {
            a_multipart_document_terminal_preserves_the_ordered_report_and_output()
        }
        Some(flag) if flag == "--multipart-document-typed-literal" => {
            a_hosted_typed_literal_round_trips_its_oversized_value()
        }
        Some(flag) if flag == "--multipart-document-child-expiry" => {
            an_expiry_must_match_the_active_multipart_child()
        }
        Some(flag) if flag == "--multipart-document-lookup" => {
            a_multipart_named_lookup_returns_to_the_original_plan_gate()
        }
        Some(flag) if flag == "--working-document-modes" => {
            if let Some(case) = arguments.next() {
                let case = WorkingDocumentFixture::ALL
                    .into_iter()
                    .find(|candidate| case == candidate.case())
                    .expect("known working document mode");
                a_working_document_preserves_its_mode(case);
            } else {
                for case in WorkingDocumentFixture::ALL {
                    a_working_document_preserves_its_mode(case);
                }
            }
        }
        Some(flag) if flag == "--cooperative-document-plan" => {
            if let Some(case) = arguments.next() {
                let scenario = CooperativePlanFixture::ALL
                    .into_iter()
                    .find(|scenario| case == scenario.name())
                    .expect("known cooperative Plan fixture");
                cooperative_plan_settles(scenario);
            } else {
                for scenario in CooperativePlanFixture::ALL {
                    cooperative_plan_settles(scenario);
                }
            }
        }
        Some(flag) if flag == "--direct-document-plan" => {
            portable_plan_uses_the_borrowed_gate_and_exact_parent()
        }
        Some(flag) if flag == "--direct-document-terminals" => {
            if let Some(scenario) = arguments.next() {
                verify_document_plan(PlanFixture::from_name(scenario.to_str().unwrap()));
            } else {
                portable_plan_checks_terminal_authority();
            }
        }
        Some(flag) if flag == "--parallel-retirement" => {
            later_active_deadline_retires_earlier_request();
            native_retirement_stays_with_its_exact_claim();
        }
        Some(flag) if flag == "--nine-after-settle" => {
            eight_public_openings_hold_the_ninth_until_settle()
        }
        Some(flag) if flag == "--release-during-overlap" => frame_release_during_overlap(),
        Some(flag) if flag == "--mixed-arrow-direct-grant" => {
            mixed_arrow_waits_for_a_later_public_frame_grant()
        }
        Some(flag) if flag == "--reply-correlation" => corrupt_output_retires_generation(),
        Some(flag) if flag == "--pure-cache-repeat" => {
            pure_cache::repeated_answers_do_not_cross_the_wire()
        }
        Some(flag) if flag == "--pure-cache-rebuilt" => {
            pure_cache::rebuilt_worker_asks_the_same_question_again()
        }
        Some(flag) if flag == "--pure-cache-same-build" => {
            pure_cache::a_new_epoch_of_the_same_build_reuses_the_answer()
        }
        Some(flag) if flag == "--pure-cache-parent-turn" => {
            pure_cache::nested_hit_still_requires_the_active_parent_turn()
        }
        Some(flag) if flag == "--pure-cache-cancelled-turn" => {
            pure_cache::cancelled_parent_cannot_use_a_warm_answer()
        }
        Some(flag) if flag == "--healthy-eof" => healthy_requests(),
        Some(flag) if flag == "--healthy-idle" => healthy_idle_reaps_and_reopens(),
        Some(flag) if flag == "--parked-frame-idle" => {
            parked_frame_allows_real_idle_and_rejects_a_new_generation()
        }
        Some(flag) if flag == "--retired-epoch" => retired_epoch_preserves_the_truncated_reply(),
        Some(flag) if flag == "--explicit-retry" => {
            replacement_failure_is_terminal();
            explicit_retry_recovers_after_automatic_replacement_stops();
            terminal_incompatibilities();
        }
        Some(flag) if flag == "--stale-frame" => stale_frame_use_and_drop_never_restart_worker(),
        Some(flag) if flag == "--stale-working-rows" => stale_working_rows_never_restart_worker(),
        Some(flag) if flag == "--stale-column" => stale_connected_inputs_never_restart_worker(),
        Some(flag) if flag == "--stale-tables" => stale_tables_never_restart_worker(),
        Some(flag) if flag == "--queued-working-stop" => working_rows_stop_while_queued(),
        Some(flag) if flag == "--unsent-held-opening" => unsent_deadline_leaves_worker_healthy(),
        Some(flag) if flag == "--early-wrong-answer" => {
            blocked_request_validates_exact_early_answer()
        }
        Some(flag) if flag == "--early-duplicate-column-grant" => {
            blocked_request_checks_handle_grant_order_before_write_receipt()
        }
        Some(flag) if flag == "--cold-bad-welcome" => transient_bad_welcome(),
        Some(flag) if flag == "--cold-silent-startup" => silent_startup_is_bounded(),
        Some(flag) if flag == "--cold-startup" => {
            transient_bad_welcome();
            silent_startup_is_bounded();
            required_capabilities_precede_the_first_operation();
        }
        None => {
            a_hosted_typed_literal_round_trips_its_oversized_value();
            an_expiry_must_match_the_active_multipart_child();
            for case in WorkingDocumentFixture::ALL {
                a_working_document_preserves_its_mode(case);
            }
            for scenario in CooperativePlanFixture::ALL {
                cooperative_plan_settles(scenario);
            }
            a_multipart_named_lookup_returns_to_the_original_plan_gate();
            a_multipart_decide_sends_the_full_authored_utf8_selection();
            an_expiry_must_match_the_active_multipart_decide();
            a_multipart_document_terminal_preserves_the_ordered_report_and_output();
            a_multipart_walk_reaches_its_exact_borrowed_gate();
            a_stopped_plan_drains_its_multipart_walk();
            cancelling_a_held_document_gate_reaps_the_original_worker();
            portable_plan_uses_the_borrowed_gate_and_exact_parent();
            a_live_document_borrows_one_child_credit_for_editor_questions();
            portable_plan_checks_terminal_authority();
            healthy_requests();
            pure_cache::repeated_answers_do_not_cross_the_wire();
            pure_cache::rebuilt_worker_asks_the_same_question_again();
            pure_cache::a_new_epoch_of_the_same_build_reuses_the_answer();
            pure_cache::nested_hit_still_requires_the_active_parent_turn();
            pure_cache::cancelled_parent_cannot_use_a_warm_answer();
            inherited_environment_controls();
            terminal_incompatibilities();
            transient_bad_welcome();
            required_capabilities_precede_the_first_operation();
            corrupt_output_retires_generation();
            retired_epoch_preserves_the_truncated_reply();
            protocol_fuzz::run();
            replacement_failure_is_terminal();
            explicit_retry_recovers_after_automatic_replacement_stops();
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
            blocked_request_validates_exact_early_answer();
            blocked_request_checks_handle_grant_order_before_write_receipt();
            frame_operations_and_last_clone_release();
            frame_release_during_overlap();
            frame_capability_is_required();
            foreign_frame_never_starts_worker();
            invalid_frame_replies_retire_generation();
            stale_frame_use_and_drop_never_restart_worker();
            stale_working_rows_never_restart_worker();
            working_rows_stop_before_write();
            working_rows_stop_while_queued();
            working_rows_stop_across_checkpoint();
            eight_public_openings_hold_the_ninth_until_settle();
            later_active_deadline_retires_earlier_request();
            native_retirement_stays_with_its_exact_claim();
            ordinary_working_rows_settle_before_followup();
            retiring_working_rows_keep_their_terminal_cause();
            hard_stop_on_sent_working_rows_omits_settlement();
            connected_inputs_preserve_order_and_lease();
            malformed_input_descriptions_retire_generation();
            foreign_connected_inputs_never_start_worker();
            stale_connected_inputs_never_restart_worker();
            table_reads_preserve_roles_and_release_last_clones();
            table_capability_is_required();
            foreign_tables_never_start_worker();
            stale_tables_never_restart_worker();
            malformed_table_grants_retire_generation();
            block_reads_preserve_roles_and_chunk_bytes();
            mixed_arrow_waits_for_a_later_public_frame_grant();
            partial_blocks_observe_context_stop();
            malformed_block_streams_retire_generation();
            unsolicited_block_does_not_claim_a_reply();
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
        EngineClient::new(self.launch(scenario, time_zone_policy)).expect("create client")
    }

    fn launch(&self, scenario: &str, time_zone_policy: TimeZonePolicy) -> WorkerLaunch {
        WorkerLaunch {
            executable: env::current_exe().expect("test executable"),
            arguments: vec![
                OsString::from(CHILD),
                OsString::from(scenario),
                self.0.as_os_str().to_owned(),
            ],
            spill_root: self.0.join("spill"),
            compatibility: COMPATIBILITY,
            time_zone_policy,
        }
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

fn question_rejection<E: std::fmt::Debug, T: std::fmt::Debug>(
    result: Result<T, QueryError<E>>,
) -> E {
    let Err(QueryError::Rejected(error)) = result else {
        panic!("expected a rejection, got {result:?}");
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
    assert!(epoch_marker(&fixture.0, "stdin-eof", initial.epoch).is_file());
    assert_exited(&fixture, &launches[0]);
}

fn healthy_idle_reaps_and_reopens() {
    let fixture = Fixture::new();
    let client = fixture.client("healthy", TimeZonePolicy::Validate);
    let first = ready(&client);
    let request_started = Instant::now();
    assert_eq!(read_date(&client, "before idle"), "1:before idle");

    let idle_budget = Duration::from_secs(60);
    wait_for_path_until(
        &epoch_marker(&fixture.0, "stdin-eof", first.epoch),
        request_started + idle_budget + MARKER_BUDGET,
    );
    assert!(request_started.elapsed() >= idle_budget);
    wait_for_worker_exit(&fixture, first.epoch);
    assert_eq!(fixture.launches().len(), 1, "an idle close stays stopped");

    assert_eq!(read_date(&client, "after idle"), "1:after idle");
    let next = ready(&client);
    assert!(next.epoch.get() > first.epoch.get());
    assert_eq!(read_date(&client, "same new worker"), "2:same new worker");
    let launches = fixture.launches();
    assert_eq!(launches.len(), 2);
    assert_eq!(launches[0].epoch, first.epoch);
    assert_eq!(launches[1].epoch, next.epoch);
    assert_exited(&fixture, &launches[0]);

    client.shutdown().unwrap();
    assert!(epoch_marker(&fixture.0, "stdin-eof", next.epoch).is_file());
    assert_exited(&fixture, &launches[1]);
}

fn parked_frame_allows_real_idle_and_rejects_a_new_generation() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-cache-idle", TimeZonePolicy::Validate);
    let cache = client.frame_cache().unwrap();
    assert!(cache.current_generation().is_none());
    assert!(!fixture.0.join("launches").exists());

    let first = ready(&client);
    let frame = scan_fixture(&client);
    let generation = cache.current_generation().unwrap();
    let parked = cache.park_frame(&generation, &frame).unwrap();
    let held_since = Instant::now();
    drop(frame);

    let idle_budget = Duration::from_secs(60);
    wait_for_path_until(
        &epoch_marker(&fixture.0, "stdin-eof", first.epoch),
        held_since + idle_budget + MARKER_BUDGET,
    );
    assert!(held_since.elapsed() >= idle_budget);
    wait_for_worker_exit(&fixture, first.epoch);
    assert_eq!(
        fs::read_to_string(epoch_marker(&fixture.0, "stdin-eof", first.epoch)).unwrap(),
        "1",
        "the real worker saw stdin EOF with the passive token still live"
    );
    assert!(cache.current_generation().is_none());
    assert!(cache.restore_frame(&generation, &parked).is_none());
    let mut publish = || panic!("cleanly retired generation cannot publish");
    assert!(
        !cache
            .with_current_generation(&generation, &mut publish)
            .unwrap()
    );
    assert_eq!(fixture.launches().len(), 1);

    let current = scan_fixture(&client);
    let next = ready(&client);
    let replacement = cache.current_generation().unwrap();
    assert!(next.epoch.get() > first.epoch.get());
    assert_ne!(replacement, generation);
    assert!(cache.restore_frame(&replacement, &parked).is_none());
    assert!(cache.restore_frame(&generation, &parked).is_none());
    drop(parked);
    assert!(client.schema(&context(CALL_BUDGET), &current).is_ok());
    assert!(!fixture.0.join("frame-releases").exists());
    drop(current);
    wait_for_path(&epoch_marker(&fixture.0, "release-observed", next.epoch));
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "1\n"
    );
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 2);
    assert_exited(&fixture, &launches[0]);
    assert_exited(&fixture, &launches[1]);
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

fn transient_bad_welcome() {
    let fixture = Fixture::new();
    let client = fixture.client("wrong-welcome-epoch", TimeZonePolicy::Validate);
    let error = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    let failure = worker_failure(&error);
    assert!(matches!(failure.underlying(), WorkerFailure::Unexpected(_)));
    let original = fixture.launches()[0].epoch;
    assert_eq!(failure.correlation(), Some((original, None)));
    assert_eq!(failure.retired_epoch(), None);
    check_cold_latch(&fixture, &client, original, &error);
}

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
    let operation = question_failure(client.read_date(&context(CALL_BUDGET), "unadmitted"));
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
                read_date(&client, "completed earlier"),
                "1:completed earlier"
            );
        }
        let error = question_failure(client.read_date(&context(CALL_BUDGET), "break pipe"));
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
                    WorkerFailure::Unexpected("reply for the active worker request"),
                )
                | ("wrong-role", WorkerFailure::Unexpected(_))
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

fn retired_epoch_preserves_the_truncated_reply() {
    let fixture = Fixture::new();
    let client = fixture.client("truncated", TimeZonePolicy::Validate);
    let original = ready(&client);
    let error = question_failure(client.read_date(&context(CALL_BUDGET), "one admitted request"));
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

fn replacement_failure_is_terminal() {
    let fixture = Fixture::new();
    let client = fixture.client("exit-twice", TimeZonePolicy::Validate);
    let epochs = exhaust_replacement(&client);
    assert_terminal_launches(&fixture, &client, epochs);
}

fn exhaust_replacement(client: &EngineClient) -> [Epoch; 2] {
    let original = ready(client);
    let first = question_failure(client.read_date(&context(CALL_BUDGET), "original request"));
    assert_first_request_exit(&first, 41, original.epoch);

    let replacement = ready_after_retirement(client);
    assert_ne!(replacement.epoch, original.epoch);
    let second = question_failure(client.read_date(&context(CALL_BUDGET), "replacement request"));
    assert_first_request_exit(&second, 42, replacement.epoch);

    let readiness = client.readiness(&context(CALL_BUDGET)).unwrap_err();
    assert_first_request_exit(&readiness, 42, replacement.epoch);
    let question = question_failure(client.read_date(&context(CALL_BUDGET), "later request"));
    assert_first_request_exit(&question, 42, replacement.epoch);

    [original.epoch, replacement.epoch]
}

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
    let expired = RequestContext::new(Some(Instant::now()));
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
        read_date(&client, "after explicit retry"),
        "1:after explicit retry"
    );
    let launches = fixture.launches();
    assert_eq!(launches.len(), 3);
    assert_eq!(launches[2].epoch, replacement.epoch);
    client.shutdown().unwrap();
    assert_exited(&fixture, &launches[2]);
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
    assert!(error.is_deadline_exceeded() && error.source().is_none());
    assert!(epoch_marker(&fixture.0, "request", initial.epoch).exists());
    assert!(epoch_marker(&fixture.0, "partial", initial.epoch).exists());
    check_replacement(&fixture, &client, initial.epoch);
}

fn unsent_deadline_leaves_worker_healthy() {
    let fixture = Fixture::new();
    let client = fixture.client("held-request", TimeZonePolicy::Validate);
    let initial = ready(&client);
    thread::scope(|scope| {
        let active = scope.spawn(|| read_date(&client, &large_text()));
        wait_for_path(&epoch_marker(&fixture.0, "held-opening", initial.epoch));
        let error =
            question_failure(client.read_date(&context(Duration::from_millis(150)), "unsent"));
        assert!(error.is_deadline_exceeded());
        fs::write(
            epoch_marker(&fixture.0, "resume-opening", initial.epoch),
            [],
        )
        .unwrap();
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
    let failure = worker_failure(&error);
    assert!(matches!(failure.underlying(), WorkerFailure::Encode(_)));
    assert_eq!(failure.retired_epoch(), None);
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
        let request_id = if scenario == "stream-scope" {
            None
        } else {
            RequestId::new(1)
        };
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, request_id)),
            "{scenario}"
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

fn blocked_request_validates_exact_early_answer() {
    let fixture = Fixture::new();
    let client = fixture.client("stream-early-wrong-answer", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let request = context(CALL_BUDGET);
    let error = question_failure(client.read_date(&request, &large_text()));

    assert!(
        !error.is_deadline_exceeded(),
        "a malformed reply must fail while the request writer is blocked"
    );
    let failure = worker_failure(&error);
    assert_eq!(
        failure.correlation(),
        Some((initial.epoch, RequestId::new(1)))
    );
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::Model(ModelError::Shape {
            model: "question answer",
            expected: "the requested question",
        })
    ));
    assert!(Instant::now() < request.deadline().unwrap());
    assert!(epoch_marker(&fixture.0, "response-before-drain", initial.epoch).exists());
    assert!(!epoch_marker(&fixture.0, "received-transfer", initial.epoch).exists());
    check_replacement(&fixture, &client, initial.epoch);
}

fn blocked_request_checks_handle_grant_order_before_write_receipt() {
    let fixture = Fixture::new();
    let client = fixture.client(
        "frame-early-duplicate-column-grant",
        TimeZonePolicy::Validate,
    );
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let column = large_text();
    let request = context(Duration::from_secs(5));

    let error = question_failure(client.read_column(&request, &frame, &column));
    let expired = error.is_deadline_exceeded();
    if expired {
        assert!(
            epoch_marker(&fixture.0, "duplicate-column-grant-flushed", initial.epoch).exists(),
            "the worker must flush its reply while the request body is held"
        );
    }
    assert!(
        !expired,
        "the duplicate grant must be rejected while the request writer is blocked"
    );
    let failure = worker_failure(&error);
    assert_eq!(
        failure.correlation(),
        Some((initial.epoch, RequestId::new(2)))
    );
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::Unexpected("new connected column handle token")
    ));
    wait_for_worker_exit(&fixture, initial.epoch);
}

fn large_text() -> String {
    let mut text = "x".repeat(FrameKind::Control.payload_limit());
    text.push_str(" end of controlled streamed text");
    text
}

fn frame_release_during_overlap() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-overlap-release", TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    let marker = |name| epoch_marker(&fixture.0, name, epoch);
    let frame = scan_fixture(&client);

    thread::scope(|scope| {
        let anchor = scope.spawn(|| read_date(&client, "held release anchor"));
        wait_for_path(&marker("release-anchor-open"));
        let progress = scope.spawn(|| read_date(&client, "release progress"));
        wait_for_path(&marker("release-progress-open"));
        assert!(!anchor.is_finished());
        assert!(!progress.is_finished());

        drop(frame);
        wait_for_path(&marker("overlap-release-observed"));
        assert_eq!(progress.join().unwrap(), "3:release progress");
        assert_eq!(read_date(&client, "later overlap"), "4:later overlap");
        assert!(!anchor.is_finished());
        fs::write(marker("release-answer-anchor"), []).unwrap();
        assert_eq!(anchor.join().unwrap(), "2:held release anchor");
    });

    assert_eq!(ready(&client).epoch, epoch);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
}

fn frame_operations_and_last_clone_release() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    assert_eq!(
        initial.welcome.capabilities,
        [Capability::Questions, Capability::Frames]
    );
    let rejected = question_rejection(client.scan(
        &context(CALL_BUDGET),
        Path::new(REJECTED_FRAME_PATH),
        FileFormat::Parquet,
    ));
    assert!(rejected.is_invalid_request() && rejected.source().is_none());

    let original = scan_fixture(&client);
    let retained = original.clone();
    drop(original);
    let schema = client.schema(&context(CALL_BUDGET), &retained).unwrap();
    let fields: Vec<_> = schema
        .fields()
        .iter()
        .map(|field| (field.name(), field.dtype()))
        .collect();
    let list = Dtype::List(Box::new(Dtype::Date));
    assert_eq!(fields, [("z", &Dtype::UInt16), ("a", &list)]);
    let columns = client.columns(&context(CALL_BUDGET), &retained).unwrap();
    let words: Vec<_> = columns
        .iter()
        .map(|column| (column.name(), column.dtype()))
        .collect();
    assert_eq!(words, [("z", "u16"), ("a", "list[date]")]);
    assert!(!fixture.0.join("frame-releases").exists());
    assert_eq!(fixture.launches().len(), 1);

    let cache = client.frame_cache().unwrap();
    let generation = cache.current_generation().unwrap();
    let parked = cache.park_frame(&generation, &retained).unwrap();
    drop(retained);
    let restored = cache.restore_frame(&generation, &parked).unwrap();
    drop(parked);
    assert_eq!(
        client.schema(&context(CALL_BUDGET), &restored).unwrap(),
        schema
    );
    assert!(!fixture.0.join("frame-releases").exists());

    let mut published = 0;
    assert!(
        cache
            .with_current_generation(&generation, &mut || published += 1)
            .unwrap()
    );
    assert_eq!(published, 1);
    drop(restored);
    wait_for_path(&epoch_marker(&fixture.0, "release-observed", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "1\n"
    );
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].epoch, initial.epoch);
    assert_exited(&fixture, &launches[0]);
}

fn frame_capability_is_required() {
    let fixture = Fixture::new();
    let client = fixture.client("healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    assert_eq!(initial.welcome.capabilities, [Capability::Questions]);
    let error = question_failure(client.scan(
        &context(CALL_BUDGET),
        Path::new(FRAME_PATH),
        FileFormat::Parquet,
    ));
    let failure = worker_failure(&error);
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::FramesUnavailable
    ));
    assert_eq!(failure.retired_epoch(), None);
    assert_eq!(
        read_date(&client, "healthy questions"),
        "1:healthy questions"
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

fn foreign_frame_never_starts_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-healthy", TimeZonePolicy::Validate);
    let foreign = Frame::with_payload(&HandleOwner::new(), ());
    let errors = [
        question_rejection(client.schema(&context(CALL_BUDGET), &foreign)),
        question_rejection(client.columns(&context(CALL_BUDGET), &foreign)),
    ];
    for error in errors {
        assert!(matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<HandleError>()),
            Some(HandleError::ForeignOwner)
        ));
    }
    drop(foreign);
    client.shutdown().unwrap();
    assert!(!fixture.0.join("launches").exists());
}

fn invalid_frame_replies_retire_generation() {
    for scenario in [
        "frame-wrong-kind",
        "frame-wrong-epoch",
        "frame-duplicate-token",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let prior = (scenario == "frame-duplicate-token").then(|| scan_fixture(&client));
        let error = question_failure(client.scan(
            &context(CALL_BUDGET),
            Path::new(FRAME_PATH),
            FileFormat::Parquet,
        ));
        let failure = worker_failure(&error);
        let sent_id = if prior.is_some() { 2 } else { 1 };
        assert!(
            matches!(
                (scenario, failure.underlying()),
                ("frame-wrong-kind", WorkerFailure::Model(_))
                    | (
                        "frame-wrong-epoch",
                        WorkerFailure::Unexpected("frame handle from the active epoch")
                    )
                    | (
                        "frame-duplicate-token",
                        WorkerFailure::Unexpected("new frame handle token")
                    )
            ),
            "{scenario}: {failure:?}"
        );
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(sent_id)))
        );
        drop(prior);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

fn stale_frame_use_and_drop_never_restart_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-stale", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let cache = client.frame_cache().unwrap();
    let generation = cache.current_generation().unwrap();
    let parked = cache.park_frame(&generation, &frame).unwrap();
    let bad_reply = question_failure(client.schema(&context(CALL_BUDGET), &frame));
    let failed = worker_failure(&bad_reply);
    assert!(matches!(failed.underlying(), WorkerFailure::Unexpected(_)));
    assert_eq!(failed.correlation(), Some((initial.epoch, None)));
    wait_for_worker_exit(&fixture, initial.epoch);

    let stale_schema = question_failure(client.schema(&context(CALL_BUDGET), &frame));
    let stale_columns = question_failure(client.columns(&context(CALL_BUDGET), &frame));
    assert_stale_handle(&stale_schema, initial.epoch, "frame");
    assert_stale_handle(&stale_columns, initial.epoch, "frame");
    assert!(cache.current_generation().is_none());
    assert!(cache.restore_frame(&generation, &parked).is_none());
    let error = cache
        .with_current_generation(&generation, &mut || panic!("retired generation published"))
        .unwrap_err();
    assert_stale_handle(&error, initial.epoch, "frame cache");
    drop((frame, parked));
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
    assert!(!fixture.0.join("frame-releases").exists());
}

fn stale_working_rows_never_restart_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-stale", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let rows = client
        .working_rows(&context(CALL_BUDGET), &frame, 3, &|| false)
        .unwrap()
        .unwrap();
    let preview = client.render_preview(&context(CALL_BUDGET), &rows).unwrap();
    assert_eq!(preview.rows().len(), 2);

    let cause = question_failure(client.schema(&context(CALL_BUDGET), &frame));
    let failure = worker_failure(&cause);
    assert!(matches!(failure.underlying(), WorkerFailure::Unexpected(_)));
    assert_eq!(failure.correlation(), Some((initial.epoch, None)));
    assert_eq!(failure.retired_epoch(), Some(initial.epoch));
    let stale = question_failure(client.render_preview(&context(CALL_BUDGET), &rows));
    assert_stale_handle(&stale, initial.epoch, "working rows");
    drop((rows, frame));
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
    assert!(!fixture.0.join("frame-releases").exists());
}

fn assert_stale_handle(error: &EngineError, epoch: Epoch, kind: &str) {
    assert!(
        error.source().is_some(),
        "stale {kind} must carry the retired worker epoch: {error:?}"
    );
    let failure = worker_failure(error);
    assert_eq!(failure.retired_epoch(), Some(epoch));
    assert_eq!(failure.correlation(), Some((epoch, None)));
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::GenerationRetired
    ));
}

fn working_rows_stop_before_write() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-stop-local", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let request = context(CALL_BUDGET);
    let calls = Cell::new(0);
    let stop = || {
        calls.set(calls.get() + 1);
        true
    };
    assert!(
        client
            .working_rows(&request, &frame, 3, &stop)
            .unwrap()
            .is_none()
    );
    assert!(calls.get() > 0);

    let cancelled_request = context(CALL_BUDGET);
    let cancel_and_stop = || {
        cancelled_request.cancel();
        true
    };
    let error =
        question_failure(client.working_rows(&cancelled_request, &frame, 3, &cancel_and_stop));
    assert!(cancelled_request.is_cancelled());
    assert!(error.is_cancelled());

    // The fake does not admit WorkingRows in this mode. A real round trip also
    // detects unexpected request bytes left behind by either return.
    assert_eq!(
        client
            .schema(&context(CALL_BUDGET), &frame)
            .unwrap()
            .fields()
            .len(),
        2
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert!(!epoch_marker(&fixture.0, "unexpected-working-settle", initial.epoch).exists());
    assert!(!epoch_marker(&fixture.0, "unexpected-working-stop", initial.epoch).exists());
    let trace = working_rows_trace(&fixture.0);
    let operations: Vec<_> = trace
        .lines()
        .map(|line| line.split_once(' ').unwrap().1)
        .collect();
    assert_eq!(operations, ["scan", "schema"]);
    assert_eq!(fixture.launches().len(), 1);
}

fn working_rows_stop_while_queued() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-stop-queued", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    thread::scope(|scope| {
        let active = scope.spawn(|| read_date(&client, &large_text()));
        wait_for_path(&epoch_marker(&fixture.0, "held-opening", initial.epoch));
        let calls = Cell::new(0);
        let stop = || {
            let poll = calls.get() + 1;
            calls.set(poll);
            // This fixture has a free command permit. The two pre-enqueue polls
            // stay false. The third poll is in the receive loop after try_send.
            poll >= 3
        };
        let result = client.working_rows(&context(CALL_BUDGET), &frame, 3, &stop);
        fs::write(
            epoch_marker(&fixture.0, "resume-opening", initial.epoch),
            [],
        )
        .unwrap();
        assert!(result.unwrap().is_none());
        assert_eq!(calls.get(), 3);
        assert_eq!(active.join().unwrap(), "2:held");
    });
    assert_eq!(
        client.columns(&context(CALL_BUDGET), &frame).unwrap().len(),
        2
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert!(!epoch_marker(&fixture.0, "unexpected-working-settle", initial.epoch).exists());
    assert_eq!(fixture.launches().len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("queued-stop-requests")).unwrap(),
        "1 scan\n2 held transfer\n3 columns\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "1\n"
    );
    assert!(!epoch_marker(&fixture.0, "unexpected-working-stop", initial.epoch).exists());
}

fn working_rows_stop_across_checkpoint() {
    for (scenario, marker, expect_rows) in [
        ("frame-stop-active", "before-working-checkpoint", false),
        ("frame-stop-late", "after-working-checkpoint", true),
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let frame = scan_fixture(&client);
        let path = epoch_marker(&fixture.0, marker, initial.epoch);
        let calling_thread = thread::current().id();
        let calls = Rc::new(Cell::new((0, 0)));
        let callback_calls = Rc::clone(&calls);
        let stop = move || {
            assert_eq!(thread::current().id(), calling_thread);
            let (before, after) = callback_calls.get();
            let observed = path.exists();
            callback_calls.set(if observed {
                (before, after + 1)
            } else {
                (before + 1, after)
            });
            observed
        };
        let request = context(CALL_BUDGET);
        let rows = client.working_rows(&request, &frame, 3, &stop).unwrap();
        let (before, after) = calls.get();
        assert!(
            before > 0 && after > 0,
            "callback must observe the transition on the caller"
        );
        assert_eq!(
            fs::read_to_string(epoch_marker(
                &fixture.0,
                "working-stop-observed",
                initial.epoch
            ))
            .unwrap(),
            "2\n"
        );
        assert_eq!(rows.is_some(), expect_rows);
        if let Some(rows) = rows {
            assert_eq!(rows.estimated_bytes(), 4_096);
            let retained = rows.clone();
            drop(rows);
            let preview = client
                .render_preview(&context(CALL_BUDGET), &retained)
                .unwrap();
            let columns: Vec<_> = preview
                .columns()
                .iter()
                .map(|column| (column.name(), column.dtype()))
                .collect();
            assert_eq!(columns, [("z", "u16"), ("a", "list[date]")]);
            assert_eq!(
                preview.rows(),
                &[
                    vec![Some("7".to_owned()), None],
                    vec![Some("21".to_owned()), Some("[2026-01-01]".to_owned())],
                ]
            );
            assert!(!epoch_marker(&fixture.0, "released-2", initial.epoch).exists());
            drop(retained);
            wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
        } else {
            // An extra StopWorkingRows would arrive before this round trip and
            // the fake rejects that control outside the matching request.
            assert_eq!(
                client
                    .schema(&context(CALL_BUDGET), &frame)
                    .unwrap()
                    .fields()
                    .len(),
                2
            );
        }
        assert_eq!(ready(&client).epoch, initial.epoch);
        drop(frame);
        wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
        client.shutdown().unwrap();
        assert!(!epoch_marker(&fixture.0, "unexpected-working-stop", initial.epoch).exists());
        let released = fs::read_to_string(fixture.0.join("frame-releases")).unwrap();
        assert_eq!(released, if expect_rows { "2\n1\n" } else { "1\n" });
        let followup = if expect_rows { "preview" } else { "schema" };
        assert_eq!(
            working_rows_trace(&fixture.0),
            format!("1 scan\n2 working\n2 stop\n2 reply\n2 settle\n3 {followup}\n")
        );
        assert_eq!(fixture.launches().len(), 1);
    }
}

fn ordinary_working_rows_settle_before_followup() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-stop-ordinary", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let rows = client
        .working_rows(&context(CALL_BUDGET), &frame, 3, &|| false)
        .unwrap()
        .unwrap();
    assert_eq!(rows.estimated_bytes(), 4_096);
    let rejection =
        question_rejection(client.working_rows(&context(CALL_BUDGET), &frame, 2, &|| false));
    assert!(rejection.is_invalid_request());
    assert_eq!(
        client
            .schema(&context(CALL_BUDGET), &frame)
            .unwrap()
            .fields()
            .len(),
        2
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(rows);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(
        working_rows_trace(&fixture.0),
        "1 scan\n2 working\n2 reply\n2 settle\n3 working\n3 reply\n3 settle\n4 schema\n"
    );
    assert_eq!(fixture.launches().len(), 1);
}

fn retiring_working_rows_keep_their_terminal_cause() {
    for (scenario, expected) in [
        (
            "frame-stop-peer-cancel",
            EngineError::cancelled("fixture WorkingRows"),
        ),
        (
            "frame-stop-peer-deadline",
            EngineError::deadline_exceeded("fixture WorkingRows"),
        ),
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let frame = scan_fixture(&client);
        let request = context(CALL_BUDGET);
        let error = question_failure(client.working_rows(&request, &frame, 3, &|| false));
        assert_eq!(error.is_cancelled(), expected.is_cancelled());
        assert_eq!(
            error.is_deadline_exceeded(),
            expected.is_deadline_exceeded()
        );
        assert_eq!(error.to_string(), expected.to_string());
        assert!(!request.is_cancelled());
        assert!(Instant::now() < request.deadline().unwrap());
        wait_for_worker_exit(&fixture, initial.epoch);
        drop(frame);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
        assert_eq!(
            working_rows_trace(&fixture.0),
            "1 scan\n2 working\n2 retiring reply\n"
        );
    }
}

fn hard_stop_on_sent_working_rows_omits_settlement() {
    for cancel in [true, false] {
        let fixture = Fixture::new();
        let client = fixture.client("frame-stop-caller-retire", TimeZonePolicy::Validate);
        let initial = ready(&client);
        let frame = scan_fixture(&client);
        let request = context(if cancel {
            CALL_BUDGET
        } else {
            Duration::from_secs(2)
        });
        thread::scope(|scope| {
            let active = scope.spawn(|| client.working_rows(&request, &frame, 3, &|| false));
            wait_for_path(&epoch_marker(&fixture.0, "held-working", initial.epoch));
            assert!(Instant::now() < request.deadline().unwrap());
            if cancel {
                request.cancel();
            }
            let error = question_failure(active.join().unwrap());
            if cancel {
                assert!(error.is_cancelled());
            } else {
                assert!(error.is_deadline_exceeded());
            }
        });
        wait_for_worker_exit(&fixture, initial.epoch);
        drop(frame);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
        assert_eq!(working_rows_trace(&fixture.0), "1 scan\n2 working\n");
    }
}

fn working_rows_trace(root: &Path) -> String {
    fs::read_to_string(root.join("working-rows-trace")).unwrap()
}

fn connected_inputs_preserve_order_and_lease() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-inputs-ordered", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let (frame, column, inputs) = mixed_inputs(&client);
    let retained = column.clone();
    drop(column);

    let described = client
        .describe_inputs(&context(CALL_BUDGET), &inputs)
        .unwrap();
    let values = FirstValues::new(vec![Some("7".to_owned()), None], 2);
    assert_eq!(
        described,
        [
            InputDescription::new(
                "a_value",
                Origin::Parameter,
                InputKind::Value {
                    dtype: "i128".to_owned(),
                    value: Some(FIXTURE_PARAMETER.to_owned()),
                }
            ),
            InputDescription::new(
                "m_column",
                Origin::Column {
                    node: "source-node".to_owned(),
                    column: "z".to_owned(),
                },
                InputKind::List {
                    dtype: "u16".to_owned(),
                    values: values.clone()
                }
            ),
            InputDescription::new(
                "n_alias",
                Origin::Parameter,
                InputKind::List {
                    dtype: "u16".to_owned(),
                    values,
                }
            ),
            InputDescription::new(
                "z_table",
                Origin::Node("source-node".to_owned()),
                InputKind::Table(vec![
                    ColumnDescription::new("z".to_owned(), "u16".to_owned()),
                    ColumnDescription::new("a".to_owned(), "list[date]".to_owned()),
                ])
            ),
        ]
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(inputs);
    assert!(!epoch_marker(&fixture.0, "released-2", initial.epoch).exists());
    drop(retained);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "2\n1\n"
    );
}

fn malformed_input_descriptions_retire_generation() {
    for scenario in [
        "frame-inputs-disordered",
        "frame-inputs-wrong-origin",
        "frame-inputs-wrong-role",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let (frame, column, inputs) = mixed_inputs(&client);
        let error = question_failure(client.describe_inputs(&context(CALL_BUDGET), &inputs));
        let failure = worker_failure(&error);
        assert!(
            matches!(failure.underlying(), WorkerFailure::Model(_)),
            "{scenario}: {failure:?}"
        );
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(4)))
        );
        drop((inputs, column, frame));
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

fn foreign_connected_inputs_never_start_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-inputs-ordered", TimeZonePolicy::Validate);
    let foreign_owner = HandleOwner::new();
    let frame = Frame::with_payload(&foreign_owner, ());
    let column = ConnectedColumn::with_payload(&foreign_owner, (), Dtype::UInt16);
    let (table, list) = named_handles(&frame, column);
    for error in [
        question_rejection(client.read_column(&context(CALL_BUDGET), &frame, "z")),
        question_rejection(client.describe_inputs(&context(CALL_BUDGET), &table)),
        question_rejection(client.describe_inputs(&context(CALL_BUDGET), &list)),
    ] {
        let InputError::Unreadable(error) = error else {
            panic!("expected foreign ownership rejection: {error:?}");
        };
        assert!(matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<HandleError>()),
            Some(HandleError::ForeignOwner)
        ));
    }
    drop((table, list, frame));
    client.shutdown().unwrap();
    assert!(!fixture.0.join("launches").exists());
}

fn stale_connected_inputs_never_restart_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-inputs-stale", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let frame = scan_fixture(&client);
    let column = client
        .read_column(&context(CALL_BUDGET), &frame, "z")
        .unwrap();
    let (table, list) = named_handles(&frame, column);
    let error = question_failure(client.schema(&context(CALL_BUDGET), &frame));
    let fault = worker_failure(&error);
    assert!(matches!(fault.underlying(), WorkerFailure::Unexpected(_)));
    assert_eq!(fault.correlation(), Some((initial.epoch, None)));
    wait_for_worker_exit(&fixture, initial.epoch);

    let stale_column = question_failure(client.describe_inputs(&context(CALL_BUDGET), &list));
    assert_stale_handle(&stale_column, initial.epoch, "connected column");
    for error in [
        question_failure(client.read_column(&context(CALL_BUDGET), &frame, "z")),
        question_failure(client.describe_inputs(&context(CALL_BUDGET), &table)),
    ] {
        assert_stale_handle(&error, initial.epoch, "connected frame");
    }
    drop((table, list, frame));
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
    assert!(!fixture.0.join("frame-releases").exists());
}

fn mixed_inputs(client: &EngineClient) -> (Frame, ConnectedColumn, Inputs) {
    let frame = scan_fixture(client);
    let column = client
        .read_column(&context(CALL_BUDGET), &frame, "z")
        .unwrap();
    assert_eq!(column.dtype(), &Dtype::UInt16);
    let scalar = client
        .read_parameter(&context(CALL_BUDGET), "Int128", FIXTURE_PARAMETER)
        .unwrap();
    assert_eq!(scalar.dtype(), &Dtype::Int128);
    assert_eq!(scalar.value(), &ScalarValue::Integer(i128::MAX));
    let mut inputs = Inputs::new();
    inputs.add_frame("z_table", "source-node", &frame).unwrap();
    inputs
        .add_list("n_alias", ListOrigin::Parameter, column.clone())
        .unwrap();
    inputs
        .add_column("m_column", "source-node", "z", column.clone())
        .unwrap();
    inputs.add_parameter("a_value", scalar).unwrap();
    (frame, column, inputs)
}

fn named_handles(frame: &Frame, column: ConnectedColumn) -> (Inputs, Inputs) {
    let mut table = Inputs::new();
    table.add_frame("table", "source-node", frame).unwrap();
    let mut list = Inputs::new();
    list.add_column("list", "source-node", "z", column).unwrap();
    (table, list)
}

fn table_reads_preserve_roles_and_release_last_clones() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    assert_eq!(
        initial.welcome.capabilities,
        [
            Capability::Questions,
            Capability::Frames,
            Capability::Tables
        ]
    );
    let frame = scan_fixture(&client);
    let refusal = question_rejection(client.load_keys(
        &context(CALL_BUDGET),
        Path::new(WINDOW_DIRECTORY),
        "missing_key",
        TABLE_KEYS,
    ));
    assert!(refusal.is_invalid_request());

    let window = load_fixture_window(&client);
    let stored = open_fixture_stored(&client);
    let retained_window = window.clone();
    let retained_stored = stored.clone();
    drop((window, stored));
    let window_metadata = client
        .table_metadata(&context(CALL_BUDGET), TableRef::Window(&retained_window))
        .unwrap();
    assert_eq!(
        window_metadata,
        TableMetadata {
            height: 4,
            columns: vec![
                ColumnInfo {
                    name: "z".to_owned(),
                    data_type: "str".to_owned(),
                    numeric: false
                },
                ColumnInfo {
                    name: "a".to_owned(),
                    data_type: "i64".to_owned(),
                    numeric: true
                },
            ],
        }
    );
    let stored_metadata = client
        .table_metadata(&context(CALL_BUDGET), TableRef::Stored(&retained_stored))
        .unwrap();
    assert_eq!(
        stored_metadata,
        TableMetadata {
            height: 41,
            columns: vec![
                ColumnInfo {
                    name: "z".to_owned(),
                    data_type: "u64".to_owned(),
                    numeric: true
                },
                ColumnInfo {
                    name: "a".to_owned(),
                    data_type: "bool".to_owned(),
                    numeric: false
                },
                ColumnInfo {
                    name: "dates".to_owned(),
                    data_type: "date".to_owned(),
                    numeric: false
                },
            ],
        }
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    assert!(!fixture.0.join("frame-releases").exists());
    drop(retained_window);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    drop(retained_stored);
    wait_for_path(&epoch_marker(&fixture.0, "released-3", initial.epoch));
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "2\n3\n1\n"
    );
}

fn table_capability_is_required() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    for error in [
        question_failure(client.load_keys(
            &context(CALL_BUDGET),
            Path::new(WINDOW_DIRECTORY),
            TABLE_KEY_COLUMN,
            TABLE_KEYS,
        )),
        question_failure(client.open_parquet(&context(CALL_BUDGET), Path::new(STORED_DIRECTORY))),
    ] {
        assert!(matches!(
            worker_failure(&error).underlying(),
            WorkerFailure::TablesUnavailable
        ));
    }
    let frame = scan_fixture(&client);
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
}

fn foreign_tables_never_start_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-healthy", TimeZonePolicy::Validate);
    let owner = HandleOwner::new();
    let window = Table::with_payload(&owner, ());
    let stored = ParquetTable::with_payload(&owner, ());
    for table in [TableRef::Window(&window), TableRef::Stored(&stored)] {
        let error = question_rejection(client.table_metadata(&context(CALL_BUDGET), table));
        assert!(matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<HandleError>()),
            Some(HandleError::ForeignOwner)
        ));
    }
    drop((window, stored));
    client.shutdown().unwrap();
    assert!(!fixture.0.join("launches").exists());
}

fn stale_tables_never_restart_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-stale", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let window = load_fixture_window(&client);
    let stored = open_fixture_stored(&client);
    let error =
        question_failure(client.table_metadata(&context(CALL_BUDGET), TableRef::Window(&window)));
    let failure = worker_failure(&error);
    assert!(matches!(failure.underlying(), WorkerFailure::Unexpected(_)));
    assert_eq!(failure.correlation(), Some((initial.epoch, None)));
    wait_for_worker_exit(&fixture, initial.epoch);
    for table in [TableRef::Window(&window), TableRef::Stored(&stored)] {
        let error = question_failure(client.table_metadata(&context(CALL_BUDGET), table));
        assert_stale_handle(&error, initial.epoch, "table");
    }
    drop((window, stored));
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
    assert!(!fixture.0.join("frame-releases").exists());
}

fn malformed_table_grants_retire_generation() {
    for scenario in [
        "frame-table-window-wrong-kind",
        "frame-table-stored-wrong-kind",
        "frame-table-wrong-operation",
        "frame-table-stored-reused",
        "frame-table-window-lower",
        "frame-table-stored-wrong-epoch",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let frame = (scenario == "frame-table-window-lower").then(|| scan_fixture(&client));
        let prior_stored =
            (scenario == "frame-table-window-lower").then(|| open_fixture_stored(&client));
        let prior_window =
            (scenario == "frame-table-stored-reused").then(|| load_fixture_window(&client));
        let error = if matches!(
            scenario,
            "frame-table-window-wrong-kind"
                | "frame-table-wrong-operation"
                | "frame-table-window-lower"
        ) {
            question_failure(client.load_keys(
                &context(CALL_BUDGET),
                Path::new(WINDOW_DIRECTORY),
                TABLE_KEY_COLUMN,
                TABLE_KEYS,
            ))
        } else {
            question_failure(
                client.open_parquet(&context(CALL_BUDGET), Path::new(STORED_DIRECTORY)),
            )
        };
        let failure = worker_failure(&error);
        assert!(
            matches!(
                (scenario, failure.underlying()),
                (
                    "frame-table-window-wrong-kind" | "frame-table-stored-wrong-kind",
                    WorkerFailure::Model(_)
                ) | (
                    "frame-table-wrong-operation",
                    WorkerFailure::Model(ModelError::Shape { .. })
                ) | (
                    "frame-table-stored-reused",
                    WorkerFailure::Unexpected("new stored table handle token")
                ) | (
                    "frame-table-window-lower",
                    WorkerFailure::Unexpected("new window table handle token")
                ) | (
                    "frame-table-stored-wrong-epoch",
                    WorkerFailure::Unexpected("stored table handle from the active epoch")
                )
            ),
            "{scenario}: {failure:?}"
        );
        let sent_id = match scenario {
            "frame-table-window-lower" => 3,
            "frame-table-stored-reused" => 2,
            _ => 1,
        };
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, RequestId::new(sent_id)))
        );
        wait_for_worker_exit(&fixture, initial.epoch);
        drop((frame, prior_stored, prior_window));
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

fn block_reads_preserve_roles_and_chunk_bytes() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-block-healthy", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let window = load_fixture_window(&client);
    let stored = open_fixture_stored(&client);
    let block = client
        .block(
            &context(CALL_BUDGET),
            TableRef::Window(&window),
            7,
            3,
            &block_projection(),
        )
        .unwrap();
    assert_eq!((block.rows(), block.columns()), (2, 2));
    assert_block_bytes(block.ipc(), 0xc3);
    let block = client
        .block(&context(CALL_BUDGET), TableRef::Stored(&stored), 0, 9, &[])
        .unwrap();
    assert_eq!((block.rows(), block.columns()), (4, 3));
    assert_block_bytes(block.ipc(), 0x6a);
    assert_eq!(
        client
            .table_metadata(&context(CALL_BUDGET), TableRef::Window(&window))
            .unwrap()
            .height,
        4
    );
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(window);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    drop(stored);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
    assert_eq!(
        fs::read_to_string(fixture.0.join("frame-releases")).unwrap(),
        "1\n2\n"
    );
}

const MIXED_BLOCK_SCENARIO: &str = "frame-table-block-mixed-direct";
const MIXED_BLOCK_PREFIX: &str = "mixed-block-first-chunk";
const MIXED_FRAME_RETURNED: &str = "mixed-frame-returned-with-block-pending";

fn mixed_arrow_waits_for_a_later_public_frame_grant() {
    struct CancelBlockOnExit<'a>(&'a RequestContext);

    impl Drop for CancelBlockOnExit<'_> {
        fn drop(&mut self) {
            self.0.cancel();
        }
    }

    let fixture = Fixture::new();
    let client = fixture.client(MIXED_BLOCK_SCENARIO, TimeZonePolicy::Validate);
    let initial = ready(&client);
    let window = load_fixture_window(&client);
    let request = context(MARKER_BUDGET + CALL_BUDGET);
    let (frame, block) = thread::scope(|scope| {
        let _cancel_on_exit = CancelBlockOnExit(&request);
        let block = scope.spawn(|| {
            client.block(
                &request,
                TableRef::Window(&window),
                7,
                3,
                &block_projection(),
            )
        });
        wait_for_path(&epoch_marker(&fixture.0, MIXED_BLOCK_PREFIX, initial.epoch));

        let frame = scan_fixture(&client);
        assert!(
            !block.is_finished(),
            "the direct Frame grant must return while the Arrow body is incomplete"
        );
        fs::write(
            epoch_marker(&fixture.0, MIXED_FRAME_RETURNED, initial.epoch),
            [],
        )
        .unwrap();
        (frame, block.join().unwrap().unwrap())
    });

    assert_eq!((block.rows(), block.columns()), (2, 2));
    assert_block_bytes(block.ipc(), 0xc3);
    assert_eq!(ready(&client).epoch, initial.epoch);
    drop(frame);
    wait_for_path(&epoch_marker(&fixture.0, "released-2", initial.epoch));
    drop(window);
    wait_for_path(&epoch_marker(&fixture.0, "released-1", initial.epoch));
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_eq!(launches[0].epoch, initial.epoch);
    assert_exited(&fixture, &launches[0]);
}

fn assert_block_bytes(bytes: &[u8], first_byte: u8) {
    assert_eq!(bytes.len(), 1_125_000);
    let (first, second) = bytes.split_at(900_000);
    assert!(first.iter().all(|&byte| byte == first_byte));
    assert!(second.iter().all(|&byte| byte == !first_byte));
}

fn partial_blocks_observe_context_stop() {
    for cancel in [true, false] {
        let fixture = Fixture::new();
        let client = fixture.client("frame-table-block-held", TimeZonePolicy::Validate);
        let initial = ready(&client);
        let window = load_fixture_window(&client);
        let budget = if cancel {
            CALL_BUDGET
        } else {
            Duration::from_secs(2)
        };
        let request = context(budget);
        thread::scope(|scope| {
            let active = scope.spawn(|| {
                client.block(
                    &request,
                    TableRef::Window(&window),
                    7,
                    3,
                    &block_projection(),
                )
            });
            wait_for_path(&epoch_marker(&fixture.0, "partial-block", initial.epoch));
            assert!(Instant::now() < request.deadline().unwrap());
            if cancel {
                request.cancel();
            }
            let error = question_failure(active.join().unwrap());
            if cancel {
                assert!(error.is_cancelled());
            } else {
                assert!(error.is_deadline_exceeded());
            }
        });
        wait_for_worker_exit(&fixture, initial.epoch);
        drop(window);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

fn malformed_block_streams_retire_generation() {
    for scenario in [
        "frame-table-block-wrong-request",
        "frame-table-block-wrong-body-epoch",
        "frame-table-block-wrong-stream",
        "frame-table-block-wrong-order",
        "frame-table-block-wrong-kind",
        "frame-table-block-overrun",
        "frame-table-block-underrun",
        "frame-table-block-truncated",
        "frame-table-block-wrong-rows",
        "frame-table-block-wrong-columns",
        "frame-table-block-json",
        "frame-table-block-wrong-operation",
    ] {
        let fixture = Fixture::new();
        let client = fixture.client(scenario, TimeZonePolicy::Validate);
        let initial = ready(&client);
        let window = load_fixture_window(&client);
        let request = context(CALL_BUDGET);
        let error = if scenario == "frame-table-block-wrong-operation" {
            question_failure(client.table_metadata(&request, TableRef::Window(&window)))
        } else {
            question_failure(client.block(
                &request,
                TableRef::Window(&window),
                7,
                3,
                &block_projection(),
            ))
        };
        let failure = worker_failure(&error);
        let request_id = if scenario == "frame-table-block-wrong-request" {
            None
        } else {
            RequestId::new(2)
        };
        assert_eq!(
            failure.correlation(),
            Some((initial.epoch, request_id)),
            "{scenario}"
        );
        assert!(
            matches!(
                (scenario, failure.underlying()),
                (
                    "frame-table-block-wrong-request",
                    WorkerFailure::Unexpected("reply for the active worker request")
                ) | (
                    "frame-table-block-wrong-operation",
                    WorkerFailure::Unexpected("block reply for the active block request")
                ) | (
                    "frame-table-block-json",
                    WorkerFailure::Unexpected("direct block reply header")
                ) | (
                    "frame-table-block-wrong-rows" | "frame-table-block-wrong-columns",
                    WorkerFailure::Model(ModelError::Shape {
                        model: "block dimensions",
                        ..
                    })
                ) | (
                    "frame-table-block-wrong-stream"
                        | "frame-table-block-wrong-order"
                        | "frame-table-block-wrong-body-epoch",
                    WorkerFailure::Unexpected("next addressed block chunk")
                ) | (
                    "frame-table-block-wrong-kind",
                    WorkerFailure::BlockChunk(ChunkError::WrongKind)
                ) | (
                    "frame-table-block-overrun",
                    WorkerFailure::BlockOverrun {
                        expected: 3,
                        attempted: 4
                    }
                ) | (
                    "frame-table-block-underrun",
                    WorkerFailure::BlockIncomplete {
                        expected: 8,
                        received: 4,
                        cause: None
                    }
                ) | (
                    "frame-table-block-truncated",
                    WorkerFailure::BlockIncomplete {
                        expected: 8,
                        received: 0,
                        cause: Some(_)
                    }
                )
            ),
            "{scenario}: {failure:?}"
        );
        assert!(
            Instant::now() < request.deadline().unwrap(),
            "{scenario}: caller deadline is still live"
        );
        wait_for_worker_exit(&fixture, initial.epoch);
        drop(window);
        client.shutdown().unwrap();
        let launches = fixture.launches();
        assert_eq!(launches.len(), 1);
        assert_exited(&fixture, &launches[0]);
    }
}

fn unsolicited_block_does_not_claim_a_reply() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-table-block-unsolicited", TimeZonePolicy::Validate);
    let initial = ready(&client);
    let window = load_fixture_window(&client);
    fs::write(
        epoch_marker(&fixture.0, "send-unsolicited-block", initial.epoch),
        [],
    )
    .unwrap();
    wait_for_worker_exit(&fixture, initial.epoch);
    let error =
        question_failure(client.table_metadata(&context(CALL_BUDGET), TableRef::Window(&window)));
    assert_stale_handle(&error, initial.epoch, "table");
    drop(window);
    client.shutdown().unwrap();
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1);
    assert_exited(&fixture, &launches[0]);
}

fn block_projection() -> [String; 2] {
    ["a".to_owned(), "z".to_owned()]
}

fn load_fixture_window(client: &EngineClient) -> Table {
    client
        .load_keys(
            &context(CALL_BUDGET),
            Path::new(WINDOW_DIRECTORY),
            TABLE_KEY_COLUMN,
            TABLE_KEYS,
        )
        .unwrap()
}

fn open_fixture_stored(client: &EngineClient) -> ParquetTable {
    client
        .open_parquet(&context(CALL_BUDGET), Path::new(STORED_DIRECTORY))
        .unwrap()
}

fn eight_public_openings_hold_the_ninth_until_settle() {
    struct ShutdownOnExit<'a>(&'a EngineClient);

    impl Drop for ShutdownOnExit<'_> {
        fn drop(&mut self) {
            let _ = self.0.shutdown();
        }
    }

    let fixture = Fixture::new();
    let client = fixture.client("frame-nine-after-settle", TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    let frame = scan_fixture(&client);
    let marker = |name| epoch_marker(&fixture.0, name, epoch);
    let budget = MARKER_BUDGET * 2;
    let cancelled = context(budget);

    thread::scope(|scope| {
        let client = &client;
        let frame = &frame;
        let _shutdown = ShutdownOnExit(client);
        let first = scope.spawn(move || client.working_rows(&context(budget), frame, 1, &|| false));
        wait_for_path(&marker("credit-first-open"));

        let held: Vec<_> = (0..7)
            .map(|index| {
                scope.spawn(move || {
                    let text = format!("credit-held-{index}");
                    let answer = client
                        .read_date(&context(budget), &text)
                        .expect("held date reply");
                    assert_eq!(answer, text);
                })
            })
            .collect();
        wait_for_path(&marker("credit-eight-open"));

        let (entered, queued) = std::sync::mpsc::sync_channel(1);
        let cancelled_context = &cancelled;
        let cancelled_call = scope.spawn(move || {
            client.working_rows(cancelled_context, frame, 8, &|| {
                let _ = entered.try_send(());
                false
            })
        });
        queued
            .recv_timeout(MARKER_BUDGET)
            .expect("queued caller reached admission");
        cancelled.cancel();
        assert!(question_failure(cancelled_call.join().unwrap()).is_cancelled());
        assert!(!first.is_finished() && held.iter().all(|call| !call.is_finished()));

        let (entered, ninth_entered) = std::sync::mpsc::sync_channel(1);
        let ninth = scope.spawn(move || {
            client.working_rows(&context(budget), frame, 9, &|| {
                let _ = entered.try_send(());
                false
            })
        });
        ninth_entered
            .recv_timeout(MARKER_BUDGET)
            .expect("ninth public caller reached admission");
        assert!(!first.is_finished());
        assert!(!ninth.is_finished());
        assert!(held.iter().all(|call| !call.is_finished()));

        fs::write(marker("credit-answer-first"), []).unwrap();
        wait_for_path(&marker("credit-ninth-open"));
        assert!(first.join().unwrap().unwrap().is_none());
        assert!(ninth.join().unwrap().unwrap().is_none());
        assert!(
            held.iter().all(|call| !call.is_finished()),
            "seven held calls must still be unanswered after the ninth settles"
        );

        fs::write(marker("credit-answer-rest"), []).unwrap();
        for call in held {
            call.join().unwrap();
        }
        assert_eq!(ready(client).epoch, epoch);
        client.shutdown().unwrap();
    });

    assert_eq!(fixture.launches().len(), 1);
    wait_for_worker_exit(&fixture, epoch);
}

fn later_active_deadline_retires_earlier_request() {
    let fixture = Fixture::new();
    let client = fixture.client("parallel-earliest-deadline", TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    let long = context(CALL_BUDGET);
    thread::scope(|scope| {
        let earlier = scope.spawn(|| client.read_date(&long, "earlier held request"));
        wait_for_path(&epoch_marker(&fixture.0, "parallel-earlier-open", epoch));
        let deadline = Instant::now() + Duration::from_secs(2);
        let client = &client;
        let later = scope.spawn(move || {
            client.read_date(
                &RequestContext::new(Some(deadline)),
                "later deadline request",
            )
        });
        wait_for_path(&epoch_marker(&fixture.0, "parallel-later-open", epoch));
        assert!(Instant::now() < deadline && !earlier.is_finished());
        assert!(question_failure(later.join().unwrap()).is_deadline_exceeded());
        assert_parallel_retirement(question_failure(earlier.join().unwrap()), epoch, 2);
        assert!(
            Instant::now() < long.deadline().unwrap(),
            "the earlier deadline is still live"
        );
    });
    check_replacement(&fixture, &client, epoch);
}

fn native_retirement_stays_with_its_exact_claim() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-parallel-native-retirement", TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    let frame = scan_fixture(&client);
    let earlier_request = context(CALL_BUDGET);
    let later_request = context(CALL_BUDGET);
    thread::scope(|scope| {
        let earlier = scope.spawn(|| client.read_date(&earlier_request, "earlier held request"));
        wait_for_path(&epoch_marker(&fixture.0, "parallel-earlier-open", epoch));
        let later = scope.spawn(|| client.working_rows(&later_request, &frame, 3, &|| false));
        wait_for_path(&epoch_marker(&fixture.0, "parallel-later-open", epoch));
        assert!(!earlier.is_finished() && !later.is_finished());
        fs::write(
            epoch_marker(&fixture.0, "parallel-publish-retirement", epoch),
            [],
        )
        .unwrap();
        let error = question_failure(later.join().unwrap());
        assert!(error.is_cancelled());
        assert_eq!(
            error.to_string(),
            EngineError::cancelled("fixture exact WorkingRows").to_string()
        );
        assert!(!later_request.is_cancelled());
        assert!(Instant::now() < later_request.deadline().unwrap());
        assert_parallel_retirement(question_failure(earlier.join().unwrap()), epoch, 3);
        assert!(Instant::now() < earlier_request.deadline().unwrap());
    });
    wait_for_worker_exit(&fixture, epoch);
    assert_eq!(working_rows_trace(&fixture.0), "3 retiring reply\n");
    let stale = question_failure(client.working_rows(&context(CALL_BUDGET), &frame, 1, &|| false));
    assert_stale_handle(&stale, epoch, "frame");
    assert_eq!(fixture.launches().len(), 1);
    drop(frame);
    check_replacement(&fixture, &client, epoch);
}

fn assert_parallel_retirement(error: EngineError, epoch: Epoch, initiating_request: u64) {
    let failure = worker_failure(&error);
    assert_eq!(failure.retired_epoch(), Some(epoch));
    assert!(matches!(
        failure.underlying(),
        WorkerFailure::GenerationRetired
    ));
    assert_eq!(
        failure.correlation(),
        Some((epoch, RequestId::new(initiating_request)))
    );
}

struct BorrowedPlanGate<'a> {
    steps: &'a [StepId; 2],
    calls: &'a [Call; 2],
    schema: &'a Schema,
    request: &'a RequestContext,
    caller: thread::ThreadId,
    visits: Rc<Cell<usize>>,
    scenario: PlanFixture,
}

impl<'doc> DocumentGate<'doc> for BorrowedPlanGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        let index = self.visits.get();
        assert_eq!((turn.index, turn.ordinal), (index, index));
        assert_eq!(turn.id, &self.steps[index]);
        assert_eq!(turn.schema, self.schema);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!(
            turn.input_facts.literal("limit"),
            Some(InputLiteral::Value(&Dtype::Int64))
        );
        assert!(turn.input_facts.table_schema("missing")?.is_none());
        self.visits.set(index + 1);

        if index == 0 && self.scenario.gate_engine() {
            return Err(EngineError::request(
                "fixture editor",
                "gate engine failure",
            ));
        }
        if index == 1 && self.scenario == PlanFixture::Stop {
            return Ok(StepDecision::Stop);
        }
        Ok(StepDecision::Allow(AllowedStep {
            index,
            ordinal: index,
            id: &self.steps[index],
            call: &self.calls[index],
            links: &[],
            unjudged: false,
        }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlanFixture {
    Complete,
    Stop,
    Empty,
    Refusal,
    Rejected,
    Deadline,
    EngineDecision,
    BeforeWalk,
    AfterAllow,
    RefusalThenValid,
    AfterEngine,
}

impl PlanFixture {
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

    fn name(self) -> &'static str {
        match self {
            Self::Complete => "frame-document-plan",
            Self::Stop => "frame-document-editor-stop",
            Self::Empty => "frame-document-empty",
            Self::Refusal => "frame-document-refusal",
            Self::Rejected => "frame-document-rejected",
            Self::Deadline => "frame-document-deadline",
            Self::EngineDecision => "frame-document-gate-engine",
            Self::BeforeWalk => "frame-document-premature-report",
            Self::AfterAllow => "frame-document-truncated-report",
            Self::RefusalThenValid => "frame-document-after-refusal",
            Self::AfterEngine => "frame-document-report-after-engine",
        }
    }

    fn malformed(self) -> bool {
        matches!(
            self,
            Self::BeforeWalk | Self::AfterAllow | Self::RefusalThenValid | Self::AfterEngine
        )
    }

    fn gate_engine(self) -> bool {
        matches!(self, Self::EngineDecision | Self::AfterEngine)
    }

    fn produces_output(self) -> bool {
        matches!(self, Self::Complete | Self::Empty)
    }
}

fn portable_plan_uses_the_borrowed_gate_and_exact_parent() {
    verify_document_plan(PlanFixture::Complete);
    verify_document_plan(PlanFixture::Stop);
}

fn portable_plan_checks_terminal_authority() {
    for scenario in [
        PlanFixture::BeforeWalk,
        PlanFixture::AfterAllow,
        PlanFixture::RefusalThenValid,
        PlanFixture::AfterEngine,
        PlanFixture::Empty,
        PlanFixture::Refusal,
        PlanFixture::Rejected,
        PlanFixture::Deadline,
        PlanFixture::EngineDecision,
    ] {
        verify_document_plan(scenario);
    }
}

fn verify_document_plan(scenario: PlanFixture) {
    let fixture = Fixture::new();
    let client = fixture.client(scenario.name(), TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let source = scan_fixture(&client);
    let source_schema = Schema::try_from_fields(vec![Field::new("a", Dtype::Int64)]).unwrap();
    let steps = [
        StepId::new("head").unwrap(),
        StepId::new("reverse").unwrap(),
    ];
    let calls = [
        Call::from_parts("LazyFrame.head", vec![Given::new("n", Value::Integer(2))]),
        Call::from_parts("LazyFrame.reverse", vec![]),
    ];
    let mut inputs = Inputs::new();
    inputs
        .add_parameter(
            "limit",
            Scalar::new(Dtype::Int64, ScalarValue::Integer(2)).unwrap(),
        )
        .unwrap();
    let request = context(CALL_BUDGET);
    let visits = Rc::new(Cell::new(0));
    let mut gate = BorrowedPlanGate {
        steps: &steps,
        calls: &calls,
        schema: &source_schema,
        request: &request,
        caller: thread::current().id(),
        visits: Rc::clone(&visits),
        scenario,
    };
    let report = client.execute_document(
        &request,
        &inputs,
        DocumentMode::Plan {
            source: &source,
            stop: &|| false,
        },
        if scenario == PlanFixture::Empty {
            &[]
        } else {
            &steps
        },
        &mut gate,
    );
    let expected_visits = match scenario {
        PlanFixture::Complete | PlanFixture::Stop | PlanFixture::RefusalThenValid => 2,
        PlanFixture::Empty
        | PlanFixture::BeforeWalk
        | PlanFixture::Rejected
        | PlanFixture::Deadline => 0,
        _ => 1,
    };
    assert_eq!(visits.get(), expected_visits, "{scenario:?}");
    if scenario.malformed() {
        let error = question_failure(report);
        let failure = worker_failure(&error);
        assert_eq!(
            failure.correlation(),
            Some((hello.epoch, RequestId::new(2)))
        );
        assert!(matches!(
            failure.underlying(),
            WorkerFailure::Model(ModelError::Shape {
                model: "document report",
                ..
            })
        ));
        wait_for_worker_exit(&fixture, hello.epoch);
        client.shutdown().unwrap();
        assert_eq!(fixture.launches().len(), 1);
        return;
    }
    if scenario == PlanFixture::Deadline {
        assert!(question_failure(report).is_deadline_exceeded());
        wait_for_worker_exit(&fixture, hello.epoch);
        client.shutdown().unwrap();
        assert_eq!(fixture.launches().len(), 1);
        return;
    }

    let output = match (scenario, report) {
        (PlanFixture::Rejected, Err(QueryError::Rejected(error))) => {
            assert_eq!(error.to_string(), "fixture plan: rejected source");
            None
        }
        (PlanFixture::EngineDecision, Err(QueryError::Engine(error))) => {
            assert_eq!(error.to_string(), "fixture editor: gate engine failure");
            None
        }
        (
            scenario,
            Ok(Some(DocumentExecution::Report {
                source: reported_schema,
                steps: observed,
                output,
            })),
        ) => {
            assert_eq!(reported_schema, source_schema);
            let expected_observations = match scenario {
                PlanFixture::Complete => 2,
                PlanFixture::Stop | PlanFixture::Refusal => 1,
                PlanFixture::Empty => 0,
                _ => panic!("unexpected Report for {scenario:?}"),
            };
            assert_eq!(observed.len(), expected_observations);
            for (index, step) in observed.into_iter().enumerate() {
                assert_eq!((step.index, &step.id), (index, &steps[index]));
                assert!(step.expressions.is_empty());
                assert!(matches!(step.rows, StepRows::NotCounted));
                if scenario == PlanFixture::Refusal {
                    let NativeOutcome::Refused(refusal) = step.outcome else {
                        panic!("the final native refusal must remain in the report");
                    };
                    assert_eq!(refusal.place().step_id(), Some(&steps[0]));
                    assert!(
                        matches!(refusal.cause(), RunCause::UnknownTable(name) if name == "absent")
                    );
                } else {
                    assert!(
                        matches!(step.outcome, NativeOutcome::Valid { schema, changes }
                        if schema == source_schema && changes.is_empty())
                    );
                }
            }
            assert_eq!(output.is_some(), scenario.produces_output());
            output
        }
        (scenario, report) => panic!("unexpected {scenario:?} terminal {report:?}"),
    };
    let followup = output.as_ref().unwrap_or(&source);
    assert_eq!(
        client.schema(&context(CALL_BUDGET), followup).unwrap(),
        source_schema
    );
    assert_eq!(ready(&client).epoch, hello.epoch);
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
    wait_for_worker_exit(&fixture, hello.epoch);
}

struct ScopedChildGate<'a> {
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    lookup: &'a Schema,
    visited: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for ScopedChildGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert!(!self.visited.replace(true));
        assert!(turn.input_facts.table_schema("unbound")?.is_none());

        let found = turn.input_facts.table_schema("lookup")?;
        assert_eq!(found.as_ref(), Some(self.lookup));
        let inferred = turn
            .questions
            .engine
            .literal_dtype(turn.questions.request, &LiteralValue::Integer(7))
            .expect("the literal question returns to the same borrowed gate");
        assert_eq!(inferred, Some(Dtype::Int32));

        Ok(StepDecision::Allow(AllowedStep {
            index: 0,
            id: self.step,
            ordinal: 0,
            call: self.call,
            links: &[],
            unjudged: false,
        }))
    }
}

fn a_live_document_borrows_one_child_credit_for_editor_questions() {
    struct ShutdownOnExit<'a>(&'a EngineClient);

    impl Drop for ShutdownOnExit<'_> {
        fn drop(&mut self) {
            let _ = self.0.shutdown();
        }
    }

    let fixture = Fixture::new();
    let client = fixture.client("frame-document-children", TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let source = scan_fixture(&client);
    let lookup = scan_fixture(&client);
    let steps = [StepId::new("head").unwrap()];
    let call = Call::from_parts("LazyFrame.head", vec![Given::new("n", Value::Integer(2))]);
    let source_schema = Schema::try_from_fields(vec![Field::new("amount", Dtype::Int64)]).unwrap();
    let lookup_schema = Schema::try_from_fields(vec![Field::new("code", Dtype::String)]).unwrap();
    let mut inputs = Inputs::new();
    inputs.add_frame("lookup", "Lookup", &lookup).unwrap();

    thread::scope(|scope| {
        let client = &client;
        let _shutdown = ShutdownOnExit(client);
        let held: Vec<_> = (0..7)
            .map(|index| {
                scope.spawn(move || {
                    let text = format!("held-for-child-{index}");
                    let answer = client
                        .read_date(&context(MARKER_BUDGET * 2), &text)
                        .unwrap();
                    assert_eq!(answer, text);
                })
            })
            .collect();
        wait_for_path(&epoch_marker(
            &fixture.0,
            "document-seven-held",
            hello.epoch,
        ));

        let request = context(MARKER_BUDGET);
        let visited = Rc::new(Cell::new(false));
        let report = client
            .execute_document(
                &request,
                &inputs,
                DocumentMode::Plan {
                    source: &source,
                    stop: &|| false,
                },
                &steps,
                &mut ScopedChildGate {
                    caller: thread::current().id(),
                    request: &request,
                    step: &steps[0],
                    call: &call,
                    lookup: &lookup_schema,
                    visited: Rc::clone(&visited),
                },
            )
            .expect("a parent's two children progress with all eight public credits held");
        assert!(visited.get());

        let Some(DocumentExecution::Report {
            source: reported,
            steps: observed,
            output: Some(output),
        }) = report
        else {
            panic!("the resumed Plan publishes its normal output");
        };
        assert_eq!(reported, source_schema);
        let [observed] = observed.as_slice() else {
            panic!("only the admitted step was run");
        };
        assert_eq!((observed.index, &observed.id), (0, &steps[0]));
        assert!(matches!(
            &observed.outcome,
            NativeOutcome::Valid { schema, changes } if schema == &source_schema && changes.is_empty()
        ));
        assert!(held.iter().all(|call| !call.is_finished()));
        assert_eq!(
            client.schema(&context(CALL_BUDGET), &output).unwrap(),
            source_schema
        );
        for call in held {
            call.join().unwrap();
        }
        assert_eq!(ready(client).epoch, hello.epoch);
        client.shutdown().unwrap();
    });
    assert_eq!(fixture.launches().len(), 1);
    wait_for_worker_exit(&fixture, hello.epoch);
}

struct HeldCancellationGate<'a> {
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    caller: thread::ThreadId,
    entered: std::sync::mpsc::SyncSender<()>,
    release: std::sync::mpsc::Receiver<Option<Epoch>>,
    visited: Rc<Cell<bool>>,
    replacement_while_held: Option<Epoch>,
}

impl<'doc> DocumentGate<'doc> for HeldCancellationGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert!(!self.visited.replace(true));
        self.entered.send(()).unwrap();
        self.replacement_while_held = self
            .release
            .recv_timeout(MARKER_BUDGET)
            .expect("the cancellation owner releases the borrowed gate");

        // The gate itself gives a normal Allow. Cancellation owns the outcome
        // and must discard this late action against the retired parent.
        Ok(StepDecision::Allow(AllowedStep {
            index: 0,
            id: self.step,
            ordinal: 0,
            call: self.call,
            links: &[],
            unjudged: false,
        }))
    }
}

fn cancelling_a_held_document_gate_reaps_the_original_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-document-held-cancellation", TimeZonePolicy::Validate);
    let original = ready(&client).epoch;
    let source = scan_fixture(&client);
    let steps = [StepId::new("head").unwrap()];
    let call = Call::from_parts("LazyFrame.head", vec![Given::new("n", Value::Integer(2))]);
    let request = context(MARKER_BUDGET * 2);
    let launch = fixture.launches().into_iter().next().unwrap();
    assert_eq!(launch.epoch, original);
    let visited = Rc::new(Cell::new(false));

    thread::scope(|scope| {
        let (entered, gate_entered) = std::sync::mpsc::sync_channel(1);
        let (release, resume) = std::sync::mpsc::sync_channel(1);
        let client = &client;
        let fixture = &fixture;
        let request = &request;
        let cancel = scope.spawn(move || {
            gate_entered
                .recv_timeout(MARKER_BUDGET)
                .expect("the caller must reach a real held editor gate");
            assert!(Instant::now() < request.deadline().unwrap());
            request.cancel();

            let lease = worker_lease(fixture, original);
            let until = Instant::now() + CALL_BUDGET;
            let replacement = loop {
                if lease.try_lock().is_ok() {
                    // Readiness cannot verify a replacement until the supervisor
                    // has reaped the old process. The gate remains held here.
                    drop(lease);
                    let replacement = ready_after_retirement(client).epoch;
                    assert_ne!(replacement, original);
                    assert_exited(fixture, &launch);
                    break Some(replacement);
                }
                if Instant::now() >= until {
                    break None;
                }
                thread::park_timeout(Duration::from_millis(5));
            };
            release.send(replacement).unwrap();
        });

        let mut gate = HeldCancellationGate {
            request,
            step: &steps[0],
            call: &call,
            caller: thread::current().id(),
            entered,
            release: resume,
            visited: Rc::clone(&visited),
            replacement_while_held: None,
        };
        let error = question_failure(client.execute_document(
            request,
            &Inputs::new(),
            DocumentMode::Plan {
                source: &source,
                stop: &|| false,
            },
            &steps,
            &mut gate,
        ));
        cancel.join().unwrap();
        assert!(visited.get());
        assert!(error.is_cancelled());
        assert!(Instant::now() < request.deadline().unwrap());
        let replacement = gate
            .replacement_while_held
            .expect("cancellation must reap the first worker before the editor gate returns");
        assert_eq!(ready(client).epoch, replacement);
        assert_eq!(
            read_date(client, "fresh after the gate"),
            "1:fresh after the gate"
        );
        assert!(!epoch_marker(&fixture.0, "unexpected-held-gate-action", original).exists());
        assert_eq!(fixture.launches().len(), 2);
        client.shutdown().unwrap();
        wait_for_worker_exit(fixture, replacement);
    });
}

const MULTIPART_WALK_FIELD_TAIL: &str = "last authenticated column bytes";

fn multipart_walk_field_prefix_len() -> usize {
    FrameKind::Control.payload_limit() + WireChunk::data_limit() / 2
}

fn multipart_walk_field() -> Field {
    let mut name = "x".repeat(multipart_walk_field_prefix_len());
    name.push_str(MULTIPART_WALK_FIELD_TAIL);
    Field::new(name, Dtype::Int64)
}

fn assert_multipart_walk_field(field: &Field) {
    assert_eq!(field.dtype(), &Dtype::Int64);
    let prefix = field
        .name()
        .strip_suffix(MULTIPART_WALK_FIELD_TAIL)
        .expect("the large field retains its authenticated final bytes");
    assert_eq!(prefix.len(), multipart_walk_field_prefix_len());
    assert!(prefix.bytes().all(|byte| byte == b'x'));
}

struct MultipartWalkGate<'a> {
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    final_release: &'a Path,
    visited: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for MultipartWalkGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert!(
            self.final_release.exists(),
            "no gate before the last chunk can be sent"
        );
        let [field] = turn.schema.fields() else {
            panic!("expected one large-schema field");
        };
        assert_multipart_walk_field(field);
        assert!(!self.visited.replace(true));

        // A small typed terminal isolates peer-to-client Walk reassembly from
        // the separately owned streamed Document report support.
        Err(EngineError::request(
            "multipart Walk fixture",
            "schema reached the borrowed gate",
        ))
    }
}

fn a_multipart_walk_reaches_its_exact_borrowed_gate() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-document-multipart-walk", TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let epoch = hello.epoch;
    let source = scan_fixture(&client);
    let steps = [StepId::new("wide").unwrap()];
    let request = context(MARKER_BUDGET * 2);
    let visited = Rc::new(Cell::new(false));
    let partial = epoch_marker(&fixture.0, "walk-held-last", epoch);
    let release = epoch_marker(&fixture.0, "walk-release-last", epoch);

    thread::scope(|scope| {
        let fixture = &fixture;
        let release = &release;
        let send_last = scope.spawn(move || {
            let lease = worker_lease(fixture, epoch);
            let deadline = Instant::now() + MARKER_BUDGET;
            while !partial.exists() {
                // A normal behavior RED may retire the old peer after the
                // declaration, before it can finish sending the prefix.
                if lease.try_lock().is_ok() {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "peer did not reach its withheld last chunk"
                );
                thread::park_timeout(Duration::from_millis(5));
            }
            fs::write(release, []).unwrap();
        });
        let result = client.execute_document(
            &request,
            &Inputs::new(),
            DocumentMode::Plan {
                source: &source,
                stop: &|| false,
            },
            &steps,
            &mut MultipartWalkGate {
                caller: thread::current().id(),
                request: &request,
                step: &steps[0],
                final_release: release,
                visited: Rc::clone(&visited),
            },
        );
        send_last.join().unwrap();
        let error = question_failure(result);
        assert_eq!(
            error.to_string(),
            "multipart Walk fixture: schema reached the borrowed gate"
        );
        assert!(visited.get());
    });
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(
        read_date(&client, "ordinary request after multipart Walk"),
        "3:ordinary request after multipart Walk"
    );
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
}

fn a_stopped_plan_drains_its_multipart_walk() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-document-parked-walk-stop", TimeZonePolicy::Validate);
    let hello = ready(&client);
    let epoch = hello.epoch;
    let source = scan_fixture(&client);
    let steps = [StepId::new("wide").unwrap()];
    let request = context(MARKER_BUDGET * 2);
    let partial = epoch_marker(&fixture.0, "walk-held-last", epoch);
    let released = epoch_marker(&fixture.0, "walk-stop-released", epoch);
    let visited = Rc::new(Cell::new(false));

    let result = client
        .execute_document(
            &request,
            &Inputs::new(),
            DocumentMode::Plan {
                source: &source,
                stop: &|| partial.is_file(),
            },
            &steps,
            &mut MultipartWalkGate {
                caller: thread::current().id(),
                request: &request,
                step: &steps[0],
                final_release: &released,
                visited: Rc::clone(&visited),
            },
        )
        .expect("the announced Walk drains under the original Plan's Stop");
    assert!(result.is_none() && !visited.get());
    assert!(released.is_file());
    assert!(Instant::now() < request.deadline().unwrap());
    assert_eq!(
        read_date(&client, "ordinary request after multipart Walk"),
        "3:ordinary request after multipart Walk"
    );
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
}

fn amount_schema() -> Schema {
    Schema::try_from_fields(vec![Field::new("amount", Dtype::Int64)]).unwrap()
}

fn multipart_terminal_plan_calls() -> [Call; 2] {
    let col = Start::Call(Call::from_parts(
        "polars.col",
        vec![Given::new(
            "name",
            Value::Columns(vec!["amount".to_owned()]),
        )],
    ));
    [
        Call::from_parts(
            "LazyFrame.select",
            vec![Given::new(
                "exprs",
                Value::Many(vec![Value::Expression(Expression::from_parts(col, vec![]))]),
            )],
        ),
        Call::from_parts("LazyFrame.reverse", vec![]),
    ]
}

struct MultipartTerminalGate<'a> {
    caller: thread::ThreadId,
    request: &'a RequestContext,
    steps: &'a [StepId; 2],
    calls: &'a [Call; 2],
    narrow: &'a Schema,
    visited: Rc<Cell<usize>>,
}

impl<'doc> DocumentGate<'doc> for MultipartTerminalGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        let index = self.visited.get();
        assert_eq!(
            (turn.index, turn.ordinal, turn.id),
            (index, index, &self.steps[index])
        );
        if index == 0 {
            let [wide, amount] = turn.schema.fields() else {
                panic!("the source Walk has its two fields, in order");
            };
            assert_multipart_walk_field(wide);
            assert_eq!(amount, &self.narrow.fields()[0]);
        } else {
            assert_eq!(turn.schema, self.narrow);
        }
        self.visited.set(index + 1);
        Ok(StepDecision::Allow(AllowedStep {
            index,
            ordinal: index,
            id: &self.steps[index],
            call: &self.calls[index],
            links: &[],
            unjudged: false,
        }))
    }
}

fn a_multipart_document_terminal_preserves_the_ordered_report_and_output() {
    let fixture = Fixture::new();
    let client = fixture.client(
        "frame-document-multipart-terminal",
        TimeZonePolicy::Validate,
    );
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let epoch = hello.epoch;
    let source = scan_fixture(&client);
    let steps = ["select", "reverse-after-multipart"].map(|step| StepId::new(step).unwrap());
    let calls = multipart_terminal_plan_calls();
    let request = context(MARKER_BUDGET * 2);
    let visited = Rc::new(Cell::new(0));
    let narrow = amount_schema();

    let result = thread::scope(|scope| {
        let fixture = &fixture;
        let send_last = scope.spawn(move || {
            let held = epoch_marker(&fixture.0, "terminal-held-last", epoch);
            let lease = worker_lease(fixture, epoch);
            let deadline = Instant::now() + MARKER_BUDGET;
            while !held.exists() {
                if lease.try_lock().is_ok() {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "peer did not reach the last terminal chunk"
                );
                thread::park_timeout(Duration::from_millis(5));
            }
            fs::write(epoch_marker(&fixture.0, "terminal-release-last", epoch), []).unwrap();
        });
        let result = client.execute_document(
            &request,
            &Inputs::new(),
            DocumentMode::Plan {
                source: &source,
                stop: &|| false,
            },
            &steps,
            &mut MultipartTerminalGate {
                caller: thread::current().id(),
                request: &request,
                steps: &steps,
                calls: &calls,
                narrow: &narrow,
                visited: Rc::clone(&visited),
            },
        );
        send_last.join().unwrap();
        result
    });
    assert_eq!(visited.get(), 2);
    let Some(DocumentExecution::Report {
        source: reported,
        steps: observed,
        output: Some(output),
    }) = result.expect("the exact terminal report follows both accepted Walk turns")
    else {
        panic!("the complete Plan returns its ordered report and Frame grant");
    };
    let [wide, amount] = reported.fields() else {
        panic!("the report retains the complete original schema");
    };
    assert_multipart_walk_field(wide);
    assert_eq!(amount, &narrow.fields()[0]);
    let [first, second] = observed.as_slice() else {
        panic!("the report preserves both admitted observations");
    };
    for (index, step) in [first, second].into_iter().enumerate() {
        assert_eq!((step.index, &step.id), (index, &steps[index]));
        assert!(matches!(step.rows, StepRows::NotCounted));
        assert!(
            matches!(&step.outcome, NativeOutcome::Valid { schema, changes } if schema == &narrow && changes.is_empty())
        );
    }
    let [column] = first.expressions.as_slice() else {
        panic!("the report preserves the selected column's typed observation");
    };
    assert_eq!(
        column.place(),
        &Place::of_step(0, Some(steps[0].clone()))
            .then(Segment::Parameter("exprs".to_owned()))
            .then(Segment::Item(0)),
    );
    assert!(matches!(column.start(), Resolution::Dtype(Dtype::Int64)));
    assert!(column.links().is_empty() && second.expressions.is_empty());
    assert_eq!(
        client.schema(&context(CALL_BUDGET), &output).unwrap(),
        narrow
    );
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
}

fn multipart_selected_column() -> String {
    const UNIT: &str = "δ-färg-列-";
    let count = (FrameKind::Control.payload_limit() + WireChunk::data_limit() / 2) / UNIT.len() + 1;
    let mut name = UNIT.repeat(count);
    name.push_str("-nämn-slut-列");
    name
}

fn multipart_select_call(name: &str) -> Call {
    let col = Start::Call(Call::from_parts(
        "polars.col",
        vec![Given::new("name", Value::Columns(vec![name.to_owned()]))],
    ));
    let alias = Call::from_parts(
        "Expr.alias",
        vec![Given::new("name", Value::String("kept".to_owned()))],
    );
    Call::from_parts(
        "LazyFrame.select",
        vec![Given::new(
            "exprs",
            Value::Many(vec![Value::Expression(Expression::from_parts(
                col,
                vec![alias],
            ))]),
        )],
    )
}

struct MultipartDecideGate<'a> {
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    name: &'a str,
    visited: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for MultipartDecideGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        let [field] = turn.schema.fields() else {
            panic!("the Walk exposes the single authored column");
        };
        assert_eq!(field.dtype(), &Dtype::Int64);
        assert!(field.name().as_bytes() == self.name.as_bytes());
        assert!(!self.visited.replace(true));
        Ok(StepDecision::Allow(AllowedStep {
            index: 0,
            ordinal: 0,
            id: self.step,
            call: self.call,
            links: &[],
            unjudged: false,
        }))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MultipartDecideFixture {
    Report,
    Deadline,
    WrongStream,
}

impl MultipartDecideFixture {
    fn scenario(self) -> &'static str {
        match self {
            Self::Report => "frame-document-multipart-decide",
            Self::Deadline => "frame-document-multipart-decide-expiry",
            Self::WrongStream => "frame-document-multipart-decide-wrong-stream",
        }
    }
}

fn a_multipart_decide_sends_the_full_authored_utf8_selection() {
    check_multipart_decide(MultipartDecideFixture::Report);
}

fn an_expiry_must_match_the_active_multipart_decide() {
    check_multipart_decide(MultipartDecideFixture::Deadline);
    check_multipart_decide(MultipartDecideFixture::WrongStream);
}

fn check_multipart_decide(case: MultipartDecideFixture) {
    let fixture = Fixture::new();
    let client = fixture.client(case.scenario(), TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let epoch = hello.epoch;
    let source = scan_fixture(&client);
    let steps = [StepId::new("large-select").unwrap()];
    let name = multipart_selected_column();
    assert!(name.len() > FrameKind::Control.payload_limit());
    let call = multipart_select_call(&name);
    let request = context(MARKER_BUDGET * 2);
    let visited = Rc::new(Cell::new(false));
    let result = client.execute_document(
        &request,
        &Inputs::new(),
        DocumentMode::Plan {
            source: &source,
            stop: &|| false,
        },
        &steps,
        &mut MultipartDecideGate {
            caller: thread::current().id(),
            request: &request,
            step: &steps[0],
            call: &call,
            name: &name,
            visited: Rc::clone(&visited),
        },
    );
    assert!(
        visited.get(),
        "the real borrowed gate first receives the multipart Walk"
    );
    if case != MultipartDecideFixture::Report {
        let error = question_failure(result);
        assert!(epoch_marker(&fixture.0, "multipart-decide-body-started", epoch).exists());
        assert!(Instant::now() < request.deadline().unwrap());
        if case == MultipartDecideFixture::Deadline {
            assert!(error.is_deadline_exceeded());
        } else {
            let failure = worker_failure(&error);
            assert_eq!(failure.correlation(), Some((epoch, RequestId::new(2))));
            assert!(matches!(
                failure.underlying(),
                WorkerFailure::Unexpected("expiry for the written request stream")
            ));
        }
        wait_for_worker_exit(&fixture, epoch);
        assert_eq!(fixture.launches().len(), 1);
        client.shutdown().unwrap();
        return;
    }

    let Some(DocumentExecution::Report {
        source: actual,
        steps: observed,
        output: Some(output),
    }) = result.expect("the peer reads the full multipart Decide and completes this Plan")
    else {
        panic!("expected the complete Plan with its output Frame");
    };
    let [original] = actual.fields() else {
        panic!("the terminal preserves the original field");
    };
    assert_eq!(original.dtype(), &Dtype::Int64);
    assert!(original.name().as_bytes() == name.as_bytes());
    let [step] = observed.as_slice() else {
        panic!("the report contains the one authored admission");
    };
    assert_eq!((step.index, &step.id), (0, &steps[0]));
    assert!(matches!(step.rows, StepRows::NotCounted));
    let narrow = Schema::try_from_fields(vec![Field::new("kept", Dtype::Int64)]).unwrap();
    assert!(matches!(&step.outcome, NativeOutcome::Valid { schema, .. } if schema == &narrow));
    assert_eq!(
        client.schema(&context(CALL_BUDGET), &output).unwrap(),
        narrow
    );
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
}

struct MultipartLookupGate<'a> {
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    fixture: &'a Path,
    epoch: Epoch,
    visited: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for MultipartLookupGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert_eq!(turn.schema, &amount_schema());
        assert!(!self.visited.replace(true));
        fs::write(epoch_marker(self.fixture, "lookup-entered", self.epoch), []).unwrap();
        let lookup = turn
            .input_facts
            .table_schema("lookup")?
            .expect("the exact named lookup has its native schema");
        assert!(epoch_marker(self.fixture, "lookup-release-last", self.epoch).exists());
        let [field] = lookup.fields() else {
            panic!("expected the large lookup field");
        };
        assert_multipart_walk_field(field);
        fs::write(
            epoch_marker(self.fixture, "lookup-observed", self.epoch),
            [],
        )
        .unwrap();
        Ok(StepDecision::Allow(AllowedStep {
            index: 0,
            ordinal: 0,
            id: self.step,
            call: self.call,
            links: &[],
            unjudged: false,
        }))
    }
}

fn a_multipart_named_lookup_returns_to_the_original_plan_gate() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-document-multipart-lookup", TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let epoch = hello.epoch;
    let source = scan_fixture(&client);
    let lookup = scan_fixture(&client);
    let mut inputs = Inputs::new();
    inputs.add_frame("lookup", "Lookup", &lookup).unwrap();
    let steps = [StepId::new("head").unwrap()];
    let call = Call::from_parts("LazyFrame.head", vec![Given::new("n", Value::Integer(2))]);
    let request = context(MARKER_BUDGET * 2);
    let visited = Rc::new(Cell::new(false));

    let result = thread::scope(|scope| {
        let fixture = &fixture;
        let send_last = scope.spawn(move || {
            let held = epoch_marker(&fixture.0, "lookup-held-last", epoch);
            let lease = worker_lease(fixture, epoch);
            let deadline = Instant::now() + MARKER_BUDGET;
            while !held.exists() {
                if lease.try_lock().is_ok() {
                    // The direct-only baseline retires on the declaration.
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "lookup did not reach its final-chunk barrier"
                );
                thread::park_timeout(Duration::from_millis(5));
            }
            assert!(epoch_marker(&fixture.0, "lookup-entered", epoch).exists());
            assert!(!epoch_marker(&fixture.0, "lookup-observed", epoch).exists());
            fs::write(epoch_marker(&fixture.0, "lookup-release-last", epoch), []).unwrap();
        });
        let result = client.execute_document(
            &request,
            &inputs,
            DocumentMode::Plan {
                source: &source,
                stop: &|| false,
            },
            &steps,
            &mut MultipartLookupGate {
                caller: thread::current().id(),
                request: &request,
                step: &steps[0],
                call: &call,
                fixture: &fixture.0,
                epoch,
                visited: Rc::clone(&visited),
            },
        );
        send_last.join().unwrap();
        result
    });
    assert!(visited.get());
    let Some(DocumentExecution::Report {
        source: original,
        steps: observed,
        output: Some(output),
    }) = result.expect("the borrowed gate finishes its Plan after the complete child reply")
    else {
        panic!("expected the exact Plan report and output");
    };
    let narrow = amount_schema();
    assert_eq!(original, narrow);
    let [step] = observed.as_slice() else {
        panic!("the source Plan has one admitted step");
    };
    assert_eq!((step.index, &step.id), (0, &steps[0]));
    assert!(matches!(step.rows, StepRows::NotCounted));
    assert!(matches!(&step.outcome, NativeOutcome::Valid { schema, .. } if schema == &narrow));
    assert!(epoch_marker(&fixture.0, "lookup-observed", epoch).exists());
    assert_eq!(
        client.schema(&context(CALL_BUDGET), &output).unwrap(),
        narrow
    );
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
}

fn oversized_typed_literal() -> LiteralValue {
    const UNIT: &str = "χαίρε — 列 — café — ";
    let repeats =
        (FrameKind::Control.payload_limit() + WireChunk::data_limit() / 2) / UNIT.len() + 1;
    let mut text = UNIT.repeat(repeats);
    text.push_str("last typed literal bytes: λ芬\n\"end\"");
    LiteralValue::String(text)
}

fn typed_lookup_schema() -> Schema {
    Schema::try_from_fields(vec![Field::new("category", Dtype::String)]).unwrap()
}

struct MultipartTypedLiteralGate<'a> {
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    literal: &'a LiteralValue,
    queried: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for MultipartTypedLiteralGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert_eq!(turn.schema, &amount_schema());
        let lookup = turn
            .input_facts
            .table_schema("lookup")?
            .expect("the named lookup is available");
        assert_eq!(lookup, typed_lookup_schema());
        let dtype = DocumentDtype::new(
            lookup
                .get("category")
                .expect("the lookup's string column")
                .clone(),
        )
        .unwrap();
        assert!(!self.queried.replace(true));
        let result = turn
            .questions
            .engine
            .typed_literal(turn.questions.request, self.literal, &dtype)
            .map_err(|error| match error {
                QueryError::Engine(error) => error,
                QueryError::Rejected(error) => {
                    EngineError::request("typed literal fixture", error.to_string())
                }
            })?;
        assert_eq!(result.dtype(), &Dtype::String);
        let (ScalarValue::String(returned), LiteralValue::String(expected)) =
            (result.value(), self.literal)
        else {
            panic!("the authored String remains a typed string");
        };
        assert!(
            returned.as_bytes() == expected.as_bytes(),
            "the exact complete typed UTF-8 value returns"
        );
        Ok(StepDecision::Allow(AllowedStep {
            index: 0,
            ordinal: 0,
            id: self.step,
            call: self.call,
            links: &[],
            unjudged: false,
        }))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MultipartTypedChildFixture {
    Report,
    Deadline,
    WrongStream,
}

impl MultipartTypedChildFixture {
    fn scenario(self) -> &'static str {
        match self {
            Self::Report => "frame-document-multipart-literal",
            Self::Deadline => "frame-document-multipart-child-expiry",
            Self::WrongStream => "frame-document-multipart-child-wrong-stream",
        }
    }
}

fn a_hosted_typed_literal_round_trips_its_oversized_value() {
    check_multipart_typed_child(MultipartTypedChildFixture::Report);
}

fn an_expiry_must_match_the_active_multipart_child() {
    check_multipart_typed_child(MultipartTypedChildFixture::Deadline);
    check_multipart_typed_child(MultipartTypedChildFixture::WrongStream);
}

fn check_multipart_typed_child(case: MultipartTypedChildFixture) {
    let fixture = Fixture::new();
    let client = fixture.client(case.scenario(), TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let epoch = hello.epoch;
    let source = scan_fixture(&client);
    let lookup = scan_fixture(&client);
    let mut inputs = Inputs::new();
    inputs.add_frame("lookup", "Lookup", &lookup).unwrap();
    let steps = [StepId::new("literal-head").unwrap()];
    let call = Call::from_parts("LazyFrame.head", vec![Given::new("n", Value::Integer(2))]);
    let request = context(MARKER_BUDGET * 2);
    let literal = oversized_typed_literal();
    let queried = Rc::new(Cell::new(false));

    let result = client.execute_document(
        &request,
        &inputs,
        DocumentMode::Plan {
            source: &source,
            stop: &|| false,
        },
        &steps,
        &mut MultipartTypedLiteralGate {
            caller: thread::current().id(),
            request: &request,
            step: &steps[0],
            call: &call,
            literal: &literal,
            queried: Rc::clone(&queried),
        },
    );
    assert!(
        queried.get(),
        "the real gate reaches its typed literal after the named Schema"
    );
    if case != MultipartTypedChildFixture::Report {
        let error = question_failure(result);
        assert!(epoch_marker(&fixture.0, "multipart-child-body-started", epoch).exists());
        assert!(Instant::now() < request.deadline().unwrap());
        if case == MultipartTypedChildFixture::Deadline {
            assert!(error.is_deadline_exceeded());
        } else {
            let failure = worker_failure(&error);
            assert_eq!(failure.correlation(), Some((epoch, RequestId::new(5))));
            assert!(matches!(
                failure.underlying(),
                WorkerFailure::Unexpected("expiry for the written request stream")
            ));
        }
        wait_for_worker_exit(&fixture, epoch);
        assert_eq!(fixture.launches().len(), 1);
        client.shutdown().unwrap();
        return;
    }

    let Some(DocumentExecution::Report {
        source: reported,
        steps: observed,
        output: Some(output),
    }) = result.expect("the oversized child request and result complete the ordinary Plan")
    else {
        panic!("expected the ordinary Plan report and Frame");
    };
    let schema = amount_schema();
    assert_eq!(reported, schema);
    let [step] = observed.as_slice() else {
        panic!("the report contains the one admitted step");
    };
    assert_eq!((step.index, &step.id), (0, &steps[0]));
    assert!(matches!(step.rows, StepRows::NotCounted));
    assert!(
        matches!(&step.outcome, NativeOutcome::Valid { schema: output, .. } if output == &schema)
    );
    assert_eq!(
        client.schema(&context(CALL_BUDGET), &output).unwrap(),
        schema
    );
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
}

fn scan_fixture(client: &EngineClient) -> Frame {
    client
        .scan(
            &context(CALL_BUDGET),
            Path::new(FRAME_PATH),
            FileFormat::Parquet,
        )
        .unwrap()
}

fn wait_for_worker_exit(fixture: &Fixture, epoch: Epoch) {
    let lease = worker_lease(fixture, epoch);
    let deadline = Instant::now() + MARKER_BUDGET;
    while lease.try_lock().is_err() {
        assert!(
            Instant::now() < deadline,
            "worker did not release epoch {epoch:?}"
        );
        thread::park_timeout(Duration::from_millis(5));
    }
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
        question_failure(client.read_date(&context(CALL_BUDGET), "blocked before Welcome"));
    for error in [readiness, operation] {
        assert_eq!(error.to_string(), startup.to_string());
        assert_eq!(worker_failure(&error).correlation(), Some((original, None)));
    }
    assert_eq!(fixture.launches().len(), 1);
    let retried = client
        .retry(&context(CALL_BUDGET))
        .expect("explicit retry verifies a new Welcome");
    assert_ne!(retried.epoch, original);
    check_replacement(fixture, client, original);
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
    let lease = worker_lease(fixture, launch.epoch);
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

fn worker_lease(fixture: &Fixture, epoch: Epoch) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(epoch_marker(&fixture.0, "lease", epoch))
        .expect("worker lease path")
}

fn epoch_marker(root: &Path, marker: &str, epoch: Epoch) -> PathBuf {
    root.join(format!("{marker}-{}", epoch.get()))
}

fn wait_for_path(path: &Path) {
    wait_for_path_until(path, Instant::now() + MARKER_BUDGET);
}

fn wait_for_path_until(path: &Path, deadline: Instant) {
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
    let terminal_fixture = scenario == "exit-twice"
        && fs::read_to_string(root.join("launches"))
            .unwrap()
            .lines()
            .count()
            <= 2;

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
    let cache = pure_cache::Case::from_scenario(scenario);
    if cache == Some(pure_cache::Case::Rebuilt) && !first {
        welcome.build = pure_cache::REPLACEMENT_BUILD;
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
        MultipartTypedChildFixture::Report,
        MultipartTypedChildFixture::Deadline,
        MultipartTypedChildFixture::WrongStream,
    ]
    .into_iter()
    .find(|case| case.scenario() == scenario)
    {
        serve_multipart_typed_literal_fixture(&mut input, &mut output, root, epoch, case);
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
    if let Some(case) = CooperativePlanFixture::ALL
        .into_iter()
        .find(|case| case.name() == scenario)
    {
        serve_cooperative_plan_fixture(&mut input, &mut output, root, epoch, case);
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
        serve_document_plan_fixture(
            &mut input,
            &mut output,
            epoch,
            PlanFixture::from_name(scenario),
        );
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
                        operation: WireOperation::AskBatch(vec![]),
                    })),
                    "stream-early-wrong-answer" => {
                        Some(ControlBody::Reply(WireReply::AskBatch(vec![
                            WireQueryAnswer::CheckPattern(WireResult::Value(())),
                        ])))
                    }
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
        if terminal_fixture || (first && scenario == "exit-then-stall") {
            process::exit(if first { 41 } else { 42 });
        }
        if first && scenario == "duplicate-reply" && id.get() == 2 {
            assert_eq!(text, "break pipe");
            send_control(
                &mut output,
                epoch,
                RequestId::new(1),
                ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
                    WireResult::Value("1:completed earlier".into()),
                )])),
            );
            continue;
        }
        if id.get() == 1 && (first || scenario == "exit-then-stall") {
            fs::write(epoch_marker(root, "request", epoch), []).unwrap();
            match scenario {
                "generated-protocol" => {
                    protocol_fuzz::respond(&mut output, root, epoch, id, text, reply);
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

fn read_request_opening(input: &mut impl Read, epoch: Epoch, number: u64) -> WireOperation {
    let control = read_control(input).expect("public request opening");
    assert_eq!(control.epoch(), epoch);
    assert_eq!(control.request_id().map(RequestId::get), Some(number));
    let ControlBody::Request(request) = control.into_body() else {
        panic!("expected the public request opening {number}");
    };
    assert!(request.parent_document.is_none());
    assert!(request.remaining_ms > 0);
    request.operation
}

fn serve_parallel_retirement_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    native: bool,
) {
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    if native {
        assert!(matches!(
            read_request_opening(input, epoch, 1),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(1),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let first = if native { 2 } else { 1 };
    let WireOperation::AskBatch(questions) = read_request_opening(input, epoch, first) else {
        panic!("the earlier request stays pending");
    };
    assert!(
        matches!(questions.as_slice(), [WireQuery::ReadDate { text }] if text == "earlier held request")
    );
    fs::write(epoch_marker(root, "parallel-earlier-open", epoch), []).unwrap();
    let initiating = RequestId::new(first + 1).unwrap();
    let later = read_request_opening(input, epoch, initiating.get());
    if native {
        assert!(
            matches!(later, WireOperation::WorkingRows { frame: found, rows: 3 } if found == frame)
        );
    } else {
        assert!(matches!(later, WireOperation::AskBatch(questions)
            if matches!(questions.as_slice(), [WireQuery::ReadDate { text }] if text == "later deadline request")));
    }
    fs::write(epoch_marker(root, "parallel-later-open", epoch), []).unwrap();
    if native {
        wait_for_path(&epoch_marker(root, "parallel-publish-retirement", epoch));
        record_working_rows_event(root, initiating, "retiring reply");
        send_control(
            output,
            epoch,
            Some(initiating),
            ControlBody::Reply(WireReply::WorkingRows(WireResult::Engine(
                WireEngineError::from_model(&EngineError::cancelled("fixture exact WorkingRows")),
            ))),
        );
        observe_retiring_working_rows_input(input, root, initiating);
    } else {
        wait_for_path(&epoch_marker(root, "parallel-release", epoch));
    }
}

fn serve_held_opening_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    queued_stop: bool,
) {
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    if queued_stop {
        assert!(matches!(
            read_request_opening(input, epoch, 1),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(1),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let number = if queued_stop { 2 } else { 1 };
    let id = RequestId::new(number).unwrap();
    let control = read_control(input).expect("large opening announcement");
    assert_eq!((control.epoch(), control.request_id()), (epoch, Some(id)));
    let ControlBody::Transfer(metadata) = control.into_body() else {
        panic!("expected an actual large opening");
    };
    let (header, first_byte) = observe_started_request_chunk(input, metadata);
    fs::write(epoch_marker(root, "held-opening", epoch), []).unwrap();
    wait_for_path(&epoch_marker(root, "resume-opening", epoch));

    let mut payload = vec![0; header.payload_len()];
    payload[0] = first_byte;
    input.read_exact(&mut payload[1..]).unwrap();
    let mut transfer = ControlTransfer::new(epoch, id, metadata, TransferRole::Request).unwrap();
    assert!(
        transfer
            .push(&header.finish(payload).unwrap())
            .unwrap()
            .is_none()
    );
    let control = read_transfer_tail(input, &mut transfer);
    let ControlBody::Request(request) = control.into_body() else {
        panic!("completed large question");
    };
    let WireOperation::AskBatch(questions) = request.operation else {
        panic!("expected only the held question");
    };
    assert!(
        matches!(questions.as_slice(), [WireQuery::ReadDate { text }]
        if text.len() > FrameKind::Control.payload_limit() && text.ends_with(" end of controlled streamed text"))
    );
    send_control(
        output,
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
            WireResult::Value(format!("{number}:held")),
        )])),
    );

    let next = RequestId::new(number + 1).unwrap();
    let operation = read_request_opening(input, epoch, next.get());
    if queued_stop {
        assert!(matches!(operation, WireOperation::Columns { frame: found } if found == frame));
        send_control(
            output,
            epoch,
            Some(next),
            ControlBody::Reply(WireReply::Columns(WireResult::Value(fixture_columns()))),
        );
        let released = read_control(input).expect("the original frame is released");
        assert_eq!((released.epoch(), released.request_id()), (epoch, None));
        assert!(
            matches!(released.into_body(), ControlBody::Release(handles) if handles == [frame])
        );
        fs::write(
            root.join("queued-stop-requests"),
            "1 scan\n2 held transfer\n3 columns\n",
        )
        .unwrap();
        fs::write(root.join("frame-releases"), "1\n").unwrap();
        fs::write(epoch_marker(root, "released-1", epoch), []).unwrap();
    } else {
        assert!(matches!(operation, WireOperation::AskBatch(questions)
            if matches!(questions.as_slice(), [WireQuery::ReadDate { text }] if text == "after expiry")));
        send_control(
            output,
            epoch,
            Some(next),
            ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
                WireResult::Value("2:after expiry".to_owned()),
            )])),
        );
    }
    assert!(
        read_control(input).is_none(),
        "no stopped or expired request was written"
    );
}

fn serve_overlap_release_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    let marker = |name| epoch_marker(root, name, epoch);
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
    );

    let expect_date = |input: &mut _, number, expected: &str| {
        let WireOperation::AskBatch(questions) = read_request_opening(input, epoch, number) else {
            panic!("expected a date question at {number}");
        };
        assert!(matches!(
            questions.as_slice(),
            [WireQuery::ReadDate { text }] if text == expected
        ));
    };
    let send_date = |output: &mut _, number, text: &str| {
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
                WireResult::Value(format!("{number}:{text}")),
            )])),
        );
    };
    expect_date(input, 2, "held release anchor");
    fs::write(marker("release-anchor-open"), []).unwrap();
    expect_date(input, 3, "release progress");
    fs::write(marker("release-progress-open"), []).unwrap();

    let release = read_control(input).expect("release while requests remain active");
    assert_eq!(release.epoch(), epoch);
    assert_eq!(release.request_id(), None);
    assert!(matches!(release.into_body(), ControlBody::Release(handles) if handles == [frame]));
    fs::write(marker("overlap-release-observed"), []).unwrap();

    send_date(output, 3, "release progress");
    expect_date(input, 4, "later overlap");
    send_date(output, 4, "later overlap");
    wait_for_path(&marker("release-answer-anchor"));
    send_date(output, 2, "held release anchor");
    assert!(read_control(input).is_none());
}

fn serve_settled_credit_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    let marker = |name| epoch_marker(root, name, epoch);
    let scan = RequestId::new(1).unwrap();
    assert!(matches!(
        read_request_opening(input, epoch, scan.get()),
        WireOperation::Scan { .. }
    ));
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        Some(scan),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
    );

    let first = RequestId::new(2).unwrap();
    assert!(matches!(
        read_request_opening(input, epoch, first.get()),
        WireOperation::WorkingRows { frame: found, rows: 1 } if found == frame
    ));
    fs::write(marker("credit-first-open"), []).unwrap();
    let mut held = BTreeMap::new();
    for number in 3..=9 {
        let WireOperation::AskBatch(questions) = read_request_opening(input, epoch, number) else {
            panic!("expected a held question at {number}");
        };
        let [WireQuery::ReadDate { text }] = questions.as_slice() else {
            panic!("expected exactly one date question at {number}");
        };
        assert!(
            held.insert(text.clone(), RequestId::new(number).unwrap())
                .is_none()
        );
    }
    for index in 0..7 {
        assert!(held.contains_key(&format!("credit-held-{index}")));
    }
    fs::write(marker("credit-eight-open"), []).unwrap();
    wait_for_path(&marker("credit-answer-first"));

    let answer_and_settle = |input: &mut _, output: &mut _, id| {
        send_control(
            output,
            epoch,
            Some(id),
            ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(None))),
        );
        assert!(matches!(
            read_working_rows_control(input, epoch, id),
            ControlBody::SettleWorkingRows {}
        ));
    };
    // The next frame must be the first request's settlement. A ninth opening
    // arriving before this complete frame fails the exact epoch and ID check.
    answer_and_settle(input, output, first);

    let ninth = RequestId::new(10).unwrap();
    assert!(matches!(
        read_request_opening(input, epoch, ninth.get()),
        WireOperation::WorkingRows { frame: found, rows: 9 } if found == frame
    ));
    fs::write(marker("credit-ninth-open"), []).unwrap();
    answer_and_settle(input, output, ninth);
    wait_for_path(&marker("credit-answer-rest"));

    for (text, id) in held {
        let reply = WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(WireResult::Value(text))]);
        send_control(output, epoch, Some(id), ControlBody::Reply(reply));
    }
    assert!(
        read_control(input).is_none(),
        "the client should now shut down"
    );
}

fn serve_frame_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    scenario: &str,
) {
    let mut next_request = 1;
    let mut next_token = 1;
    let mut live = BTreeMap::new();
    while let Some(control) = read_control(input) {
        assert_eq!(control.epoch(), epoch);
        let request_id = control.request_id();
        match control.into_body() {
            ControlBody::Release(handles) => {
                assert!(request_id.is_none());
                assert!(!handles.is_empty());
                let mut records = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(root.join("frame-releases"))
                    .unwrap();
                for handle in handles {
                    let token = active_resource_token(handle, epoch, handle.kind(), &live);
                    assert_eq!(live.remove(&token), Some(handle.kind()));
                    writeln!(records, "{token}").unwrap();
                    fs::write(epoch_marker(root, &format!("released-{token}"), epoch), []).unwrap();
                }
                drop(records);
                fs::write(epoch_marker(root, "release-observed", epoch), []).unwrap();
            }
            ControlBody::Transfer(metadata) if scenario == "frame-early-duplicate-column-grant" => {
                let id = request_id.expect("correlated column request");
                assert_eq!(id.get(), 2);
                assert_eq!(next_token, 2, "the preceding scan must issue token 1");
                let _ = observe_started_request_chunk(input, metadata);
                let handle = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::ConnectedColumn);
                let reply = WireReply::ReadColumn(WireResult::Value(WireConnectedColumn {
                    handle,
                    dtype: WireDtype::from_model(&Dtype::UInt16).unwrap(),
                }));
                send_control(output, epoch, Some(id), ControlBody::Reply(reply));
                fs::write(
                    epoch_marker(root, "duplicate-column-grant-flushed", epoch),
                    [],
                )
                .unwrap();
                wait_for_path(&epoch_marker(root, "release", epoch));
                return;
            }
            ControlBody::Request(request) => {
                let id = request_id.expect("correlated frame request");
                if scenario == "frame-stop-local" {
                    assert!(
                        id.get() >= next_request,
                        "never reuse an earlier request ID"
                    );
                    next_request = id.get();
                }
                assert_eq!(id.get(), next_request);
                next_request += 1;
                assert!(request.parent_document.is_none());
                assert!(request.remaining_ms > 0);
                if scenario.starts_with("frame-stop-") {
                    let event = match &request.operation {
                        WireOperation::Scan { .. } => "scan",
                        WireOperation::Schema { .. } => "schema",
                        WireOperation::Columns { .. } => "columns",
                        WireOperation::WorkingRows { .. } => "working",
                        WireOperation::RenderPreview { .. } => "preview",
                        _ => panic!("unexpected working-rows fixture operation"),
                    };
                    record_working_rows_event(root, id, event);
                }
                let reply = match request.operation {
                    WireOperation::Scan { path, format } => {
                        assert_eq!(format, WireFileFormat::Parquet);
                        let path = path.into_path().unwrap();
                        if path == Path::new(REJECTED_FRAME_PATH) {
                            let rejected = EngineError::request("fixture scan", "path rejected");
                            WireReply::Scan(WireResult::Rejected(WireEngineError::from_model(
                                &rejected,
                            )))
                        } else {
                            assert_eq!(path, Path::new(FRAME_PATH));
                            let token = if scenario == "frame-duplicate-token" {
                                1
                            } else {
                                next_token
                            };
                            next_token += 1;
                            live.insert(token, HandleKind::Frame);
                            let handle_epoch = if scenario == "frame-wrong-epoch" {
                                Epoch::new(epoch.get() + 1).unwrap()
                            } else {
                                epoch
                            };
                            let kind = if scenario == "frame-wrong-kind" {
                                HandleKind::Table
                            } else {
                                HandleKind::Frame
                            };
                            let handle = WireHandle::new(
                                handle_epoch,
                                NonZeroU64::new(token).unwrap(),
                                kind,
                            );
                            WireReply::Scan(WireResult::Value(handle))
                        }
                    }
                    WireOperation::Schema { frame } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        let schema = Schema::try_from_fields(vec![
                            Field::new("z", Dtype::UInt16),
                            Field::new("a", Dtype::List(Box::new(Dtype::Date))),
                        ])
                        .unwrap();
                        WireReply::Schema(WireResult::Value(
                            WireSchema::from_model(&schema).unwrap(),
                        ))
                    }
                    WireOperation::Columns { frame } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        WireReply::Columns(WireResult::Value(fixture_columns()))
                    }
                    WireOperation::WorkingRows { frame, rows } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        if scenario == "frame-stop-caller-retire" {
                            assert_eq!(rows, 3);
                            fs::write(epoch_marker(root, "held-working", epoch), []).unwrap();
                            observe_retiring_working_rows_input(input, root, id);
                            return;
                        }
                        if matches!(scenario, "frame-stop-active" | "frame-stop-late") {
                            let checkpoint = if scenario == "frame-stop-active" {
                                "before-working-checkpoint"
                            } else {
                                "after-working-checkpoint"
                            };
                            fs::write(epoch_marker(root, checkpoint, epoch), []).unwrap();
                            assert!(matches!(
                                read_working_rows_control(input, epoch, id),
                                ControlBody::StopWorkingRows {}
                            ));
                            record_working_rows_event(root, id, "stop");
                            fs::write(
                                epoch_marker(root, "working-stop-observed", epoch),
                                format!("{}\n", id.get()),
                            )
                            .unwrap();
                        }
                        let reply = match (scenario, rows) {
                            ("frame-stop-active", 3) => WireResult::Value(None),
                            ("frame-stale" | "frame-stop-late" | "frame-stop-ordinary", 3) => {
                                let token = NonZeroU64::new(next_token).unwrap();
                                next_token += 1;
                                assert!(
                                    live.insert(token.get(), HandleKind::WorkingRows).is_none()
                                );
                                WireResult::Value(Some(WireWorkingRows {
                                    handle: WireHandle::new(epoch, token, HandleKind::WorkingRows),
                                    estimated_bytes: 4_096,
                                }))
                            }
                            ("frame-stop-ordinary", 2) => {
                                WireResult::Rejected(WireEngineError::from_model(
                                    &EngineError::request("fixture WorkingRows", "window rejected"),
                                ))
                            }
                            ("frame-stop-peer-cancel", 3) => {
                                WireResult::Engine(WireEngineError::from_model(
                                    &EngineError::cancelled("fixture WorkingRows"),
                                ))
                            }
                            ("frame-stop-peer-deadline", 3) => {
                                WireResult::Engine(WireEngineError::from_model(
                                    &EngineError::deadline_exceeded("fixture WorkingRows"),
                                ))
                            }
                            _ => panic!("unexpected working-rows bytes in {scenario}"),
                        };
                        let retiring = matches!(&reply, WireResult::Engine(_));
                        let event = if retiring { "retiring reply" } else { "reply" };
                        record_working_rows_event(root, id, event);
                        send_control(
                            output,
                            epoch,
                            Some(id),
                            ControlBody::Reply(WireReply::WorkingRows(reply)),
                        );
                        if retiring {
                            observe_retiring_working_rows_input(input, root, id);
                            return;
                        }
                        assert!(matches!(
                            read_working_rows_control(input, epoch, id),
                            ControlBody::SettleWorkingRows {}
                        ));
                        record_working_rows_event(root, id, "settle");
                        continue;
                    }
                    WireOperation::RenderPreview { rows } => {
                        active_resource_token(rows, epoch, HandleKind::WorkingRows, &live);
                        WireReply::RenderPreview(WireResult::Value(WirePreview {
                            columns: fixture_columns(),
                            rows: vec![
                                vec![Some("7".to_owned()), None],
                                vec![Some("21".to_owned()), Some("[2026-01-01]".to_owned())],
                            ],
                        }))
                    }
                    WireOperation::ReadColumn { frame, column } => {
                        active_resource_token(frame, epoch, HandleKind::Frame, &live);
                        assert_eq!(column, "z");
                        let token = NonZeroU64::new(next_token).unwrap();
                        next_token += 1;
                        assert!(
                            live.insert(token.get(), HandleKind::ConnectedColumn)
                                .is_none()
                        );
                        WireReply::ReadColumn(WireResult::Value(WireConnectedColumn {
                            handle: WireHandle::new(epoch, token, HandleKind::ConnectedColumn),
                            dtype: WireDtype::from_model(&Dtype::UInt16).unwrap(),
                        }))
                    }
                    WireOperation::ReadParameter { dtype, text } => {
                        assert_eq!(dtype, "Int128");
                        assert_eq!(text, FIXTURE_PARAMETER);
                        let parameter =
                            Scalar::new(Dtype::Int128, ScalarValue::Integer(i128::MAX)).unwrap();
                        WireReply::ReadParameter(WireResult::Value(
                            WireScalar::from_model(&parameter).unwrap(),
                        ))
                    }
                    WireOperation::DescribeInputs(inputs) => WireReply::DescribeInputs(
                        WireResult::Value(fixture_describe_inputs(inputs, epoch, &live, scenario)),
                    ),
                    WireOperation::LoadKeys {
                        directory,
                        key_column,
                        keys,
                    } => {
                        assert_eq!(directory.into_path().unwrap(), Path::new(WINDOW_DIRECTORY));
                        assert_eq!(keys, TABLE_KEYS);
                        if key_column == "missing_key" {
                            let error = EngineError::request("fixture table", "missing key");
                            WireReply::LoadKeys(WireResult::Rejected(WireEngineError::from_model(
                                &error,
                            )))
                        } else {
                            assert_eq!(key_column, TABLE_KEY_COLUMN);
                            let token = if scenario == "frame-table-window-lower" {
                                1
                            } else {
                                next_token
                            };
                            next_token += 1;
                            let kind = if matches!(
                                scenario,
                                "frame-table-window-wrong-kind" | "frame-table-wrong-operation"
                            ) {
                                HandleKind::ParquetTable
                            } else {
                                HandleKind::Table
                            };
                            live.insert(token, kind);
                            let granted = WireResult::Value(WireHandle::new(
                                epoch,
                                NonZeroU64::new(token).unwrap(),
                                kind,
                            ));
                            if scenario == "frame-table-wrong-operation" {
                                WireReply::OpenParquet(granted)
                            } else {
                                WireReply::LoadKeys(granted)
                            }
                        }
                    }
                    WireOperation::OpenParquet { directory } => {
                        assert_eq!(directory.into_path().unwrap(), Path::new(STORED_DIRECTORY));
                        let token = if scenario == "frame-table-stored-reused" {
                            1
                        } else {
                            next_token
                        };
                        next_token += 1;
                        let kind = if scenario == "frame-table-stored-wrong-kind" {
                            HandleKind::Table
                        } else {
                            HandleKind::ParquetTable
                        };
                        let grant_epoch = if scenario == "frame-table-stored-wrong-epoch" {
                            Epoch::new(epoch.get() + 1).unwrap()
                        } else {
                            epoch
                        };
                        live.insert(token, kind);
                        WireReply::OpenParquet(WireResult::Value(WireHandle::new(
                            grant_epoch,
                            NonZeroU64::new(token).unwrap(),
                            kind,
                        )))
                    }
                    WireOperation::TableMetadata { table } => {
                        let metadata = table_fixture_metadata(table, epoch, &live);
                        if scenario == "frame-table-block-wrong-operation" {
                            send_control(output, epoch, Some(id), block_fixture_header(8, 2, 2));
                            wait_for_path(&epoch_marker(root, "release", epoch));
                            return;
                        }
                        WireReply::TableMetadata(WireResult::Value(metadata))
                    }
                    WireOperation::Block {
                        table,
                        offset,
                        length,
                        columns,
                    } => {
                        let dimensions =
                            block_fixture_dimensions(table, offset, length, &columns, epoch, &live);
                        if scenario == MIXED_BLOCK_SCENARIO {
                            assert_eq!(id.get(), 2);
                            let token = NonZeroU64::new(next_token).unwrap();
                            let frame = WireHandle::new(epoch, token, HandleKind::Frame);
                            assert!(live.insert(token.get(), HandleKind::Frame).is_none());
                            next_token += 1;
                            write_mixed_fixture_block(input, output, root, id, frame, dimensions);
                            next_request += 1;
                            continue;
                        }
                        if scenario == "frame-table-block-healthy" {
                            write_fixture_block(output, epoch, id, dimensions);
                            continue;
                        }
                        write_faulty_block(output, root, epoch, id, scenario);
                        return;
                    }

                    _ => panic!("unexpected frame fixture operation"),
                };
                if matches!(
                    (scenario, &reply),
                    ("frame-stale" | "frame-inputs-stale", WireReply::Schema(_))
                        | ("frame-table-stale", WireReply::TableMetadata(_))
                ) {
                    let wrong_request = RequestId::new(id.get() + 1).unwrap();
                    send_control(
                        output,
                        epoch,
                        Some(wrong_request),
                        ControlBody::Reply(reply),
                    );
                    wait_for_path(&epoch_marker(root, "release", epoch));
                    return;
                }
                send_control(output, epoch, Some(id), ControlBody::Reply(reply));
                if scenario == "frame-table-block-unsolicited" {
                    wait_for_path(&epoch_marker(root, "send-unsolicited-block", epoch));
                    send_control(
                        output,
                        epoch,
                        RequestId::new(id.get() + 1),
                        block_fixture_header(8, 2, 2),
                    );
                    wait_for_path(&epoch_marker(root, "release", epoch));
                    return;
                }
            }
            ControlBody::StopWorkingRows {} => {
                fs::write(epoch_marker(root, "unexpected-working-stop", epoch), []).unwrap();
                if let Some(id) = request_id {
                    record_working_rows_event(root, id, "unexpected stop");
                }
                panic!("stop outside its active working-rows request");
            }
            ControlBody::SettleWorkingRows {} => {
                fs::write(epoch_marker(root, "unexpected-working-settle", epoch), []).unwrap();
                if let Some(id) = request_id {
                    record_working_rows_event(root, id, "unexpected settle");
                }
                panic!("settlement outside its active working-rows request");
            }
            _ => panic!("unexpected frame fixture control"),
        }
    }
    if scenario == "frame-cache-idle" {
        fs::write(
            epoch_marker(root, "stdin-eof", epoch),
            live.len().to_string(),
        )
        .unwrap();
    }
}

fn record_working_rows_event(root: &Path, id: RequestId, event: &str) {
    let mut trace = OpenOptions::new()
        .append(true)
        .create(true)
        .open(root.join("working-rows-trace"))
        .unwrap();
    writeln!(trace, "{} {event}", id.get()).unwrap();
}

fn read_working_rows_control(input: &mut impl Read, epoch: Epoch, id: RequestId) -> ControlBody {
    let notice = read_control(input).expect("control for the active working-rows request");
    assert_eq!(notice.epoch(), epoch);
    assert_eq!(notice.request_id(), Some(id));
    notice.into_body()
}

fn observe_retiring_working_rows_input(input: &mut impl Read, root: &Path, id: RequestId) {
    if input
        .read(&mut [0])
        .expect("look for input after retiring working rows")
        != 0
    {
        record_working_rows_event(root, id, "unexpected after retirement");
    }
}

fn block_fixture_dimensions(
    table: WireTableRef,
    offset: u64,
    length: u64,
    columns: &[String],
    epoch: Epoch,
    live: &BTreeMap<u64, HandleKind>,
) -> (usize, usize, u8) {
    match table {
        WireTableRef::Window(handle) => {
            active_resource_token(handle, epoch, HandleKind::Table, live);
            assert_eq!((offset, length), (7, 3));
            assert_eq!(columns, &["a", "z"]);
            (2, 2, 0xc3)
        }
        WireTableRef::Stored(handle) => {
            active_resource_token(handle, epoch, HandleKind::ParquetTable, live);
            assert_eq!((offset, length), (0, 9));
            assert!(columns.is_empty());
            (4, 3, 0x6a)
        }
    }
}

fn block_fixture_stream() -> StreamId {
    StreamId::new(0xb10c).unwrap()
}

fn block_fixture_header(length: u64, rows: usize, columns: usize) -> ControlBody {
    ControlBody::Reply(WireReply::Block(WireResult::Value(WireBlockStream::new(
        block_fixture_stream(),
        length,
        rows,
        columns,
        Duration::from_nanos(321),
    ))))
}

fn write_mixed_fixture_block(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    block: RequestId,
    frame: WireHandle,
    (rows, columns, first_byte): (usize, usize, u8),
) {
    let epoch = frame.epoch();
    let stream = block_fixture_stream();
    send_control(
        output,
        epoch,
        Some(block),
        block_fixture_header(1_125_000, rows, columns),
    );
    let first = WireChunk::encode(
        ChunkAddress::new(epoch, block, stream, 0),
        &vec![first_byte; 900_000],
    )
    .unwrap();
    write_frame(output, &first);
    fs::write(epoch_marker(root, MIXED_BLOCK_PREFIX, epoch), []).unwrap();

    let next = block.get() + 1;
    let WireOperation::Scan { path, format } = read_request_opening(input, epoch, next) else {
        panic!("the later opening must be a native frame scan");
    };
    assert_eq!(path.into_path().unwrap(), Path::new(FRAME_PATH));
    assert_eq!(format, WireFileFormat::Parquet);
    send_control(
        output,
        epoch,
        RequestId::new(next),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
    );

    wait_for_path(&epoch_marker(root, MIXED_FRAME_RETURNED, epoch));
    let last = WireChunk::encode(
        ChunkAddress::new(epoch, block, stream, 1),
        &vec![!first_byte; 225_000],
    )
    .unwrap();
    write_frame(output, &last);
}

fn write_fixture_block(
    output: &mut impl Write,
    epoch: Epoch,
    request: RequestId,
    (rows, columns, first_byte): (usize, usize, u8),
) {
    send_control(
        output,
        epoch,
        Some(request),
        block_fixture_header(1_125_000, rows, columns),
    );
    for (ordinal, length, byte) in [(0, 900_000, first_byte), (1, 225_000, !first_byte)] {
        let address = ChunkAddress::new(epoch, request, block_fixture_stream(), ordinal);
        let frame = WireChunk::encode(address, &vec![byte; length]).unwrap();
        write_frame(output, &frame);
    }
}

fn write_faulty_block(
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    scenario: &str,
) {
    let expected_length = if scenario == "frame-table-block-overrun" {
        3
    } else {
        8
    };
    let rows = if scenario == "frame-table-block-wrong-rows" {
        4
    } else {
        2
    };
    let columns = if scenario == "frame-table-block-wrong-columns" {
        3
    } else {
        2
    };
    let reply = block_fixture_header(expected_length, rows, columns);
    if scenario == "frame-table-block-json" {
        hide_block_header_in_transfer(output, epoch, request, reply);
        wait_for_path(&epoch_marker(root, "release", epoch));
        return;
    }
    let reply_id = if scenario == "frame-table-block-wrong-request" {
        RequestId::new(request.get() + 1).unwrap()
    } else {
        request
    };
    send_control(output, epoch, Some(reply_id), reply);
    match scenario {
        "frame-table-block-wrong-request"
        | "frame-table-block-wrong-rows"
        | "frame-table-block-wrong-columns" => {}
        "frame-table-block-wrong-kind" => {
            let control =
                WireControl::new(epoch, Some(request), block_fixture_header(8, 2, 2)).unwrap();
            let frame = control.encode().unwrap();
            assert!(frame.header().payload_len() > 0);
            output.write_all(&frame.header().encode()).unwrap();
            output.flush().unwrap();
        }
        _ => {
            let body_epoch = if scenario == "frame-table-block-wrong-body-epoch" {
                Epoch::new(epoch.get() + 1).unwrap()
            } else {
                epoch
            };
            let stream = if scenario == "frame-table-block-wrong-stream" {
                StreamId::new(block_fixture_stream().get() + 1).unwrap()
            } else {
                block_fixture_stream()
            };
            let ordinal = u32::from(scenario == "frame-table-block-wrong-order");
            let address = ChunkAddress::new(body_epoch, request, stream, ordinal);
            let frame = WireChunk::encode(address, b"data").unwrap();
            if scenario == "frame-table-block-truncated" {
                output.write_all(&frame.header().encode()).unwrap();
                output.write_all(&frame.payload()[..1]).unwrap();
                output.flush().unwrap();
                return;
            }
            write_frame(output, &frame);
            if scenario == "frame-table-block-underrun" {
                return;
            }
            if scenario == "frame-table-block-held" {
                fs::write(epoch_marker(root, "partial-block", epoch), []).unwrap();
            }
        }
    }
    wait_for_path(&epoch_marker(root, "release", epoch));
}

fn hide_block_header_in_transfer(
    output: &mut impl Write,
    epoch: Epoch,
    request: RequestId,
    reply: ControlBody,
) {
    let control = WireControl::new(epoch, Some(request), reply).unwrap();
    let mut json = control.encode().unwrap().payload().to_vec();
    // A direct Block result is small. JSON whitespace makes the same success
    // syntactically valid as a large transferred control, without changing it.
    json.resize(FrameKind::Control.payload_limit() + 1, b' ');
    let stream = StreamId::new(0xce).unwrap();
    send_control(
        output,
        epoch,
        Some(request),
        ControlBody::Transfer(ControlStream {
            stream,
            length: u64::try_from(json.len()).unwrap(),
            remaining_ms: None,
            role: TransferRole::Reply,
        }),
    );
    let reference = WireChunk::encode(ChunkAddress::new(epoch, request, stream, 0), b" ").unwrap();
    let capacity = FrameKind::BinaryChunk.payload_limit() - (reference.payload().len() - 1);
    for (ordinal, bytes) in json.chunks(capacity).enumerate() {
        let address = ChunkAddress::new(epoch, request, stream, u32::try_from(ordinal).unwrap());
        let frame = WireChunk::encode(address, bytes).unwrap();
        write_frame(output, &frame);
    }
}

fn table_fixture_metadata(
    table: WireTableRef,
    epoch: Epoch,
    live: &BTreeMap<u64, HandleKind>,
) -> WireTableMetadata {
    let (height, columns): (u64, &[(&str, &str, bool)]) = match table {
        WireTableRef::Window(handle) => {
            active_resource_token(handle, epoch, HandleKind::Table, live);
            (4, &[("z", "str", false), ("a", "i64", true)])
        }
        WireTableRef::Stored(handle) => {
            active_resource_token(handle, epoch, HandleKind::ParquetTable, live);
            (
                41,
                &[
                    ("z", "u64", true),
                    ("a", "bool", false),
                    ("dates", "date", false),
                ],
            )
        }
    };
    WireTableMetadata {
        height,
        columns: columns
            .iter()
            .map(|&(name, data_type, numeric)| WireColumnInfo {
                name: name.to_owned(),
                data_type: data_type.to_owned(),
                numeric,
            })
            .collect(),
    }
}

fn fixture_describe_inputs(
    inputs: WireInputs,
    epoch: Epoch,
    live: &BTreeMap<u64, HandleKind>,
    scenario: &str,
) -> Vec<WireInputDescription> {
    let [parameter, list, alias, table]: [WireInput; 4] = inputs.0.try_into().unwrap();
    let WireInput::Value { name, value } = parameter else {
        panic!("expected the parameter first");
    };
    assert_eq!(name, "a_value");
    let value = value.into_model().unwrap();
    assert_eq!(value.dtype(), &Dtype::Int128);
    assert_eq!(value.value(), &ScalarValue::Integer(i128::MAX));
    let WireInput::List {
        name,
        origin: WireListOrigin::Column {
            node,
            column: field,
        },
        column,
    } = list
    else {
        panic!("expected the connected column before its alias");
    };
    assert_eq!(
        (name.as_str(), node.as_str(), field.as_str()),
        ("m_column", "source-node", "z")
    );
    assert_eq!(
        active_resource_token(column, epoch, HandleKind::ConnectedColumn, live),
        2
    );
    let WireInput::List {
        name,
        origin: WireListOrigin::Parameter,
        column: alias,
    } = alias
    else {
        panic!("expected a parameter-origin alias of the same list");
    };
    assert_eq!(name, "n_alias");
    assert_eq!(alias, column);
    let WireInput::Table { name, node, frame } = table else {
        panic!("expected the table last");
    };
    assert_eq!((name.as_str(), node.as_str()), ("z_table", "source-node"));
    assert_eq!(
        active_resource_token(frame, epoch, HandleKind::Frame, live),
        1
    );

    let list_kind = || WireInputKind::List {
        dtype: "u16".to_owned(),
        values: WireFirstValues {
            shown: vec![Some("7".to_owned()), None],
            more: 2,
        },
    };
    let mut reply = vec![
        WireInputDescription {
            name: "a_value".to_owned(),
            origin: WireOrigin::Parameter,
            kind: WireInputKind::Value {
                dtype: "i128".to_owned(),
                value: Some(FIXTURE_PARAMETER.to_owned()),
            },
        },
        WireInputDescription {
            name: "m_column".to_owned(),
            origin: WireOrigin::Column {
                node: "source-node".to_owned(),
                column: "z".to_owned(),
            },
            kind: list_kind(),
        },
        WireInputDescription {
            name: "n_alias".to_owned(),
            origin: WireOrigin::Parameter,
            kind: list_kind(),
        },
        WireInputDescription {
            name: "z_table".to_owned(),
            origin: WireOrigin::Node("source-node".to_owned()),
            kind: WireInputKind::Table(fixture_columns()),
        },
    ];
    match scenario {
        "frame-inputs-disordered" => reply.swap(0, 1),
        "frame-inputs-wrong-origin" => {
            reply[3].origin = WireOrigin::Node("another-node".to_owned())
        }
        "frame-inputs-wrong-role" => reply[0].kind = list_kind(),
        _ => {}
    }
    reply
}

fn fixture_columns() -> Vec<WireColumnDescription> {
    [("z", "u16"), ("a", "list[date]")]
        .into_iter()
        .map(|(name, dtype)| WireColumnDescription {
            name: name.to_owned(),
            dtype: dtype.to_owned(),
        })
        .collect()
}

fn active_resource_token(
    handle: WireHandle,
    epoch: Epoch,
    kind: HandleKind,
    live: &BTreeMap<u64, HandleKind>,
) -> u64 {
    assert_eq!(handle.epoch(), epoch);
    assert_eq!(handle.kind(), kind);
    let token = handle.token().get();
    assert_eq!(
        live.get(&token),
        Some(&kind),
        "unknown or released token {token}"
    );
    token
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
    read_transfer_tail(input, &mut transfer)
}

fn read_transfer_tail(input: &mut impl Read, transfer: &mut ControlTransfer) -> WireControl {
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
    let _ = observe_started_request_chunk(input, metadata);
    fs::write(epoch_marker(root, "response-before-drain", epoch), []).unwrap();
    send_control(output, epoch, Some(request), response);
    wait_for_path(&epoch_marker(root, "release", epoch));
}

fn observe_started_request_chunk(
    input: &mut impl Read,
    metadata: ControlStream,
) -> (FrameHeader, u8) {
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
    let mut first_byte = [0];
    input
        .read_exact(&mut first_byte)
        .expect("request chunk body has begun");
    (header, first_byte[0])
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
        role: TransferRole::Reply,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CooperativePlanFixture {
    HeldLookup,
    HeldTypedQuestion,
    LateDecision,
    Engine,
}

impl CooperativePlanFixture {
    const ALL: [Self; 4] = [
        Self::HeldLookup,
        Self::HeldTypedQuestion,
        Self::LateDecision,
        Self::Engine,
    ];

    fn holds_a_child(self) -> bool {
        matches!(self, Self::HeldLookup | Self::HeldTypedQuestion)
    }

    fn name(self) -> &'static str {
        match self {
            Self::HeldLookup => "frame-document-plan-stop-held-lookup",
            Self::HeldTypedQuestion => "frame-document-plan-stop-held-typed-question",
            Self::LateDecision => "frame-document-plan-stop-late-decision",
            Self::Engine => "frame-document-plan-stop-engine",
        }
    }
}

struct CooperativePlanGate<'a> {
    scenario: CooperativePlanFixture,
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    should_stop: Rc<Cell<bool>>,
    seen: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for CooperativePlanGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert_eq!(turn.schema, &cooperative_plan_source_schema());
        assert!(!self.seen.replace(true), "the Plan runs its gate once");

        match self.scenario {
            CooperativePlanFixture::HeldLookup => assert_eq!(
                turn.input_facts.table_schema("lookup")?,
                Some(cooperative_plan_lookup_schema()),
                "the already admitted child completes with its original typed value"
            ),
            CooperativePlanFixture::HeldTypedQuestion => {
                let dtype = DocumentDtype::new(Dtype::String).unwrap();
                let literal = LiteralValue::String(COOPERATIVE_TYPED_TEXT.to_owned());
                let received =
                    turn.questions
                        .engine
                        .typed_literal(turn.questions.request, &literal, &dtype);
                let received = match received {
                    Ok(received) => received,
                    Err(QueryError::Engine(error)) => return Err(error),
                    Err(QueryError::Rejected(error)) => {
                        panic!("the admitted typed question was rejected: {error}");
                    }
                };
                assert_eq!(received.dtype(), &Dtype::String);
                assert_eq!(
                    received.value(),
                    &ScalarValue::String(COOPERATIVE_TYPED_TEXT.to_owned())
                );
            }
            CooperativePlanFixture::LateDecision => self.should_stop.set(true),
            CooperativePlanFixture::Engine => return Err(cooperative_plan_gate_error()),
        }

        Ok(StepDecision::Allow(AllowedStep {
            index: 0,
            ordinal: 0,
            id: self.step,
            call: self.call,
            links: &[],
            unjudged: false,
        }))
    }
}

const COOPERATIVE_TYPED_TEXT: &str = "held typed literal é";

fn cooperative_plan_gate_error() -> EngineError {
    EngineError::request("fixture Plan editor", "ordinary gate error")
}

fn cooperative_plan_source_schema() -> Schema {
    Schema::try_from_fields(vec![Field::new("amount", Dtype::Int64)]).unwrap()
}

fn cooperative_plan_lookup_schema() -> Schema {
    Schema::try_from_fields(vec![Field::new("code", Dtype::String)]).unwrap()
}

fn cooperative_plan_settles(scenario: CooperativePlanFixture) {
    let fixture = Fixture::new();
    let client = fixture.client(scenario.name(), TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let source = scan_fixture(&client);
    let steps = [StepId::new("head").unwrap()];
    let call = Call::from_parts("LazyFrame.head", vec![Given::new("n", Value::Integer(2))]);
    let held_child = scenario.holds_a_child();
    let lookup = (scenario == CooperativePlanFixture::HeldLookup).then(|| scan_fixture(&client));
    let mut inputs = Inputs::new();
    if let Some(lookup) = &lookup {
        inputs.add_frame("lookup", "Lookup", lookup).unwrap();
    }
    let original = context(CALL_BUDGET);
    let should_stop = Rc::new(Cell::new(false));
    let seen = Rc::new(Cell::new(false));
    let child_open = epoch_marker(&fixture.0, "plan-stop-child-open", hello.epoch);
    let stop_now = epoch_marker(&fixture.0, "plan-stop-now", hello.epoch);
    let observed_settle = epoch_marker(&fixture.0, "plan-stop-settled", hello.epoch);

    thread::scope(|scope| {
        let sibling = held_child.then(|| {
            scope.spawn(|| {
                wait_for_path(&child_open);
                client.schema(&context(CALL_BUDGET), &source).unwrap()
            })
        });
        let mut gate = CooperativePlanGate {
            scenario,
            caller: thread::current().id(),
            request: &original,
            step: &steps[0],
            call: &call,
            should_stop: Rc::clone(&should_stop),
            seen: Rc::clone(&seen),
        };
        let result = client.execute_document(
            &original,
            &inputs,
            DocumentMode::Plan {
                source: &source,
                stop: &|| should_stop.get() || (held_child && stop_now.is_file()),
            },
            &steps,
            &mut gate,
        );
        assert!(seen.get());
        if scenario == CooperativePlanFixture::Engine {
            let error = question_failure(result);
            assert!(error.is_invalid_request());
            assert_eq!(error.to_string(), cooperative_plan_gate_error().to_string());
        } else {
            let result = result.expect("an exact cooperative StopPlan returns ordinary None");
            assert!(
                result.is_none(),
                "cooperative stop produces no report or lease"
            );
        }
        assert!(!original.is_cancelled());
        assert!(Instant::now() < original.deadline().unwrap());
        if let Some(sibling) = sibling {
            assert_eq!(sibling.join().unwrap(), cooperative_plan_source_schema());
        }

        assert_eq!(
            client.schema(&context(CALL_BUDGET), &source).unwrap(),
            cooperative_plan_source_schema(),
            "the pre-existing lease still serves on the settled worker"
        );
        assert!(
            observed_settle.is_file(),
            "the exact SettlePlan preceded the follow-up"
        );
        assert_eq!(ready(&client).epoch, hello.epoch);
        client.shutdown().unwrap();
    });
    assert_eq!(fixture.launches().len(), 1);
    wait_for_worker_exit(&fixture, hello.epoch);
}

fn serve_cooperative_plan_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    scenario: CooperativePlanFixture,
) {
    let held_lookup = scenario == CooperativePlanFixture::HeldLookup;
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let lookup = if held_lookup {
        assert!(matches!(
            read_request_opening(input, epoch, 2),
            WireOperation::Scan { .. }
        ));
        let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
        send_control(
            output,
            epoch,
            RequestId::new(2),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(lookup))),
        );
        Some(lookup)
    } else {
        None
    };
    let parent = RequestId::new(if held_lookup { 3 } else { 2 }).unwrap();
    let child_number = parent.get() + 1;
    let sibling_number = parent.get() + 2;
    let opening = read_control(input).expect("the exact document opening");
    assert_eq!(
        (opening.epoch(), opening.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Request(plan) = opening.into_body() else {
        panic!("the caller opens a top-level Plan");
    };
    assert!(plan.parent_document.is_none());
    assert!(plan.remaining_ms > 0 && u128::from(plan.remaining_ms) <= CALL_BUDGET.as_millis());
    let WireOperation::Document(document) = plan.operation else {
        panic!("the caller opens a Plan");
    };
    assert_eq!(document.mode, WireDocumentMode::Plan { source });
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(document.steps.as_slice(), std::slice::from_ref(&step));
    if let Some(lookup) = lookup {
        assert!(matches!(document.inputs.0.as_slice(),
            [WireInput::Table { name, node, frame }] if name == "lookup" && node == "Lookup" && *frame == lookup));
    } else {
        assert!(document.inputs.0.is_empty());
    }

    let source_schema = WireSchema::from_model(&cooperative_plan_source_schema()).unwrap();
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step,
            index: 0,
            ordinal: 0,
            schema: source_schema.clone(),
        }),
    );

    let child_reply = if scenario.holds_a_child() {
        let child = read_control(input).expect("the borrowed gate's admitted child");
        assert_eq!(
            (child.epoch(), child.request_id()),
            (epoch, RequestId::new(child_number))
        );
        let ControlBody::Request(child) = child.into_body() else {
            panic!("the child opens as its own exact request");
        };
        assert_eq!(
            child.parent_document,
            Some(WireDocumentTurn {
                request: parent,
                ordinal: 0
            })
        );
        assert!(child.remaining_ms > 0 && child.remaining_ms <= plan.remaining_ms);
        let reply = if let Some(lookup) = lookup {
            assert!(matches!(child.operation, WireOperation::Schema { frame } if frame == lookup));
            WireReply::Schema(WireResult::Value(
                WireSchema::from_model(&cooperative_plan_lookup_schema()).unwrap(),
            ))
        } else {
            let WireOperation::AskBatch(queries) = child.operation else {
                panic!("the held typed question opens as a named AskBatch child");
            };
            let [WireQuery::TypedLiteral { value, dtype }] = queries.as_slice() else {
                panic!("the child owns one exact typed literal question");
            };
            assert_eq!(
                value.clone().into_model().unwrap(),
                LiteralValue::String(COOPERATIVE_TYPED_TEXT.to_owned()),
            );
            assert_eq!(
                dtype.clone().into_model(TimeZonePolicy::Validate).unwrap(),
                DocumentDtype::new(Dtype::String).unwrap()
            );
            let value = Scalar::new(
                Dtype::String,
                ScalarValue::String(COOPERATIVE_TYPED_TEXT.to_owned()),
            )
            .unwrap();
            WireReply::AskBatch(vec![WireQueryAnswer::TypedLiteral(WireResult::Value(
                WireScalar::from_model(&value).unwrap(),
            ))])
        };
        fs::write(epoch_marker(root, "plan-stop-child-open", epoch), []).unwrap();
        assert!(matches!(
            read_request_opening(input, epoch, sibling_number),
            WireOperation::Schema { frame } if frame == source
        ));
        fs::write(epoch_marker(root, "plan-stop-now", epoch), []).unwrap();
        Some(reply)
    } else {
        None
    };

    let action = read_control(input).expect("the active Plan's next control");
    assert_eq!((action.epoch(), action.request_id()), (epoch, Some(parent)));
    let terminal = match (scenario, action.into_body()) {
        (CooperativePlanFixture::Engine, ControlBody::Decide(decide)) => {
            assert_eq!(decide.ordinal, 0);
            assert!(decide.remaining_ms > 0 && decide.remaining_ms <= plan.remaining_ms);
            let WireDecision::Engine { error } = decide.decision else {
                panic!("the ordinary gate error crosses the exact Decide");
            };
            assert_eq!(
                error.clone().into_model().to_string(),
                cooperative_plan_gate_error().to_string()
            );
            WireResult::Engine(error)
        }
        (CooperativePlanFixture::LateDecision, ControlBody::Decide(decide)) => {
            // The baseline forwards the invalid late action. Return an attributable result
            // so the focused test fails at that behavior rather than at peer exit.
            assert_eq!(decide.ordinal, 0);
            assert!(matches!(decide.decision, WireDecision::Allow { .. }));
            send_control(
                output,
                epoch,
                Some(parent),
                ControlBody::Reply(WireReply::Document(WireResult::Engine(
                    WireEngineError::from_model(&EngineError::request(
                        "fixture Plan editor",
                        "late Decide escaped after cooperative stop",
                    )),
                ))),
            );
            return;
        }
        (
            CooperativePlanFixture::HeldLookup
            | CooperativePlanFixture::HeldTypedQuestion
            | CooperativePlanFixture::LateDecision,
            ControlBody::StopPlan {},
        ) => WireResult::Value(None),
        (_, other) => panic!("unexpected exact Plan control {other:?}"),
    };
    if let Some(reply) = child_reply {
        send_control(
            output,
            epoch,
            RequestId::new(child_number),
            ControlBody::Reply(reply),
        );
    }
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(terminal)),
    );
    expect_plan_settle(input, epoch, parent);
    fs::write(epoch_marker(root, "plan-stop-settled", epoch), []).unwrap();

    if scenario.holds_a_child() {
        send_control(
            output,
            epoch,
            RequestId::new(sibling_number),
            ControlBody::Reply(WireReply::Schema(WireResult::Value(source_schema.clone()))),
        );
    }
    let followup = parent.get() + if scenario.holds_a_child() { 3 } else { 1 };
    assert!(matches!(
        read_request_opening(input, epoch, followup),
        WireOperation::Schema { frame } if frame == source
    ));
    send_control(
        output,
        epoch,
        RequestId::new(followup),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(source_schema))),
    );
    assert!(read_control(input).is_none());
}

fn serve_document_plan_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    epoch: Epoch,
    scenario: PlanFixture,
) {
    let mut read = |id| {
        let control = read_control(input).expect("next exact Plan control");
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), RequestId::new(id));
        control.into_body()
    };
    let ControlBody::Request(scan) = read(1) else {
        panic!("expected the source scan");
    };
    assert!(scan.parent_document.is_none());
    assert!(matches!(scan.operation, WireOperation::Scan { .. }));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );

    let ControlBody::Request(plan) = read(2) else {
        panic!("expected one top-level Plan parent");
    };
    assert!(plan.parent_document.is_none());
    let mut budget = plan.remaining_ms;
    assert!(budget > 0 && u128::from(budget) <= CALL_BUDGET.as_millis());
    let WireOperation::Document(document) = plan.operation else {
        panic!("expected the document operation");
    };
    assert_eq!(document.mode, WireDocumentMode::Plan { source });
    let steps = if scenario == PlanFixture::Empty {
        &[][..]
    } else {
        &["head", "reverse"][..]
    };
    assert_eq!(document.steps.len(), steps.len());
    for (actual, expected) in document.steps.into_iter().zip(steps) {
        assert_eq!(actual.into_model().unwrap().as_str(), *expected);
    }
    let [WireInput::Value { name, value }] = document.inputs.0.as_slice() else {
        panic!("expected the typed Plan binding");
    };
    assert_eq!(name, "limit");
    let value = value.clone().into_model().unwrap();
    assert_eq!(value.dtype(), &Dtype::Int64);
    assert!(matches!(value.value(), ScalarValue::Integer(2)));

    let schema = Schema::try_from_fields(vec![Field::new("a", Dtype::Int64)]).unwrap();
    let wire_schema = WireSchema::from_model(&schema).unwrap();
    let mut observed = Vec::new();
    let grant = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    let terminal = match scenario {
        PlanFixture::Deadline => Some(WireResult::Engine(WireEngineError::from_model(
            &EngineError::deadline_exceeded("fixture plan"),
        ))),
        PlanFixture::Rejected => Some(WireResult::Rejected(WireEngineError::from_model(
            &EngineError::request("fixture plan", "rejected source"),
        ))),
        PlanFixture::Empty | PlanFixture::BeforeWalk => {
            Some(WireResult::Value(Some(WireDocumentExecution::Report {
                source: wire_schema.clone(),
                steps: vec![],
                output: (scenario == PlanFixture::Empty).then_some(grant),
            })))
        }
        _ => None,
    };
    let terminal = if let Some(terminal) = terminal {
        terminal
    } else {
        for (ordinal, &name) in (0..).zip(steps) {
            let id = WireStepId::from_model(&StepId::new(name).unwrap());
            send_control(
                output,
                epoch,
                RequestId::new(2),
                ControlBody::Walk(WireWalkTurn {
                    id: id.clone(),
                    index: ordinal,
                    ordinal,
                    schema: wire_schema.clone(),
                }),
            );
            let ControlBody::Decide(decide) = read(2) else {
                panic!("the active Plan expects its next Decide");
            };
            assert_eq!(decide.ordinal, ordinal);
            assert!(decide.remaining_ms > 0 && decide.remaining_ms <= budget);
            budget = decide.remaining_ms;
            if scenario == PlanFixture::Stop && ordinal == 1 {
                assert_eq!(decide.decision, WireDecision::Stop {});
                break;
            }

            if scenario.gate_engine() && ordinal == 0 {
                let WireDecision::Engine { error } = decide.decision else {
                    panic!("expected the editor's engine decision");
                };
                assert_eq!(
                    error.into_model().to_string(),
                    "fixture editor: gate engine failure"
                );
                break;
            }

            let WireDecision::Allow {
                index,
                id: allowed,
                ordinal: continued,
                call,
                links,
                unjudged,
            } = decide.decision
            else {
                panic!("expected the exact admitted Plan turn");
            };
            assert_eq!((index, allowed, continued), (ordinal, id.clone(), ordinal));
            assert!(links.is_empty() && !unjudged);
            let call = call.into_model(TimeZonePolicy::Validate).unwrap();
            if ordinal == 0 {
                assert_eq!(call.entry_id(), "LazyFrame.head");
                assert_eq!(call.arguments().len(), 1);
                assert_eq!(call.argument("n"), Some(&Value::Integer(2)));
            } else {
                assert_eq!(call.entry_id(), "LazyFrame.reverse");
                assert!(call.arguments().is_empty());
            }
            let outcome = if matches!(
                scenario,
                PlanFixture::Refusal | PlanFixture::RefusalThenValid
            ) && ordinal == 0
            {
                let step = id.clone().into_model().unwrap();
                let refusal = StepRefusal::new(
                    Place::of_step(0, Some(step)),
                    RunCause::UnknownTable("absent".to_owned()),
                );
                WireNativeOutcome::Refused {
                    refusal: WireStepRefusal::from_model(&refusal).unwrap(),
                }
            } else {
                WireNativeOutcome::Valid {
                    schema: wire_schema.clone(),
                    changes: vec![],
                }
            };
            observed.push(WireNativeStep {
                index: ordinal,
                id,
                expressions: vec![],
                outcome,
                rows: WireStepRows::NotCounted {},
            });
            if matches!(scenario, PlanFixture::AfterAllow | PlanFixture::Refusal) {
                break;
            }
        }
        if scenario == PlanFixture::EngineDecision {
            WireResult::Engine(WireEngineError::from_model(&EngineError::request(
                "fixture editor",
                "gate engine failure",
            )))
        } else {
            WireResult::Value(Some(WireDocumentExecution::Report {
                source: wire_schema.clone(),
                steps: observed,
                output: (scenario == PlanFixture::Complete).then_some(grant),
            }))
        }
    };
    send_control(
        output,
        epoch,
        RequestId::new(2),
        ControlBody::Reply(WireReply::Document(terminal)),
    );
    if scenario.malformed() || scenario == PlanFixture::Deadline {
        assert!(
            read_control(input).is_none(),
            "a retiring Plan sends no follow-up control"
        );
        return;
    }

    assert!(matches!(read(2), ControlBody::SettlePlan {}));
    let ControlBody::Request(followup) = read(3) else {
        panic!("the ordinary direct Plan terminal must allow a same-epoch schema request");
    };
    let WireOperation::Schema { frame } = followup.operation else {
        panic!("expected the follow-up schema on the proper lease");
    };
    assert_eq!(
        frame,
        if scenario.produces_output() {
            grant
        } else {
            source
        }
    );
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(wire_schema))),
    );
    assert!(
        read_control(input).is_none(),
        "scoped fixture followed by shutdown"
    );
}

fn serve_document_child_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    fn exact_control(input: &mut impl Read, epoch: Epoch, number: u64) -> ControlBody {
        let control = read_control(input).expect("exact direct document fixture control");
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), RequestId::new(number));
        control.into_body()
    }

    fn exact_request(input: &mut impl Read, epoch: Epoch, number: u64) -> WireRequest {
        let ControlBody::Request(request) = exact_control(input, epoch, number) else {
            panic!("expected request {number}");
        };
        assert!(request.remaining_ms > 0);
        request
    }

    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    for (number, handle) in [(1, source), (2, lookup)] {
        let scan = exact_request(input, epoch, number);
        assert!(scan.parent_document.is_none());
        assert!(matches!(scan.operation, WireOperation::Scan { .. }));
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(handle))),
        );
    }
    let mut held = BTreeMap::new();
    for number in 3..=9 {
        let request = exact_request(input, epoch, number);
        assert!(request.parent_document.is_none());
        let WireOperation::AskBatch(queries) = request.operation else {
            panic!("each earlier public holder opens one ordinary question");
        };
        let [WireQuery::ReadDate { text }] = queries.as_slice() else {
            panic!("each holder has its own date question");
        };
        assert!(
            held.insert(text.clone(), RequestId::new(number).unwrap())
                .is_none()
        );
    }
    for index in 0..7 {
        assert!(held.contains_key(&format!("held-for-child-{index}")));
    }
    fs::write(epoch_marker(root, "document-seven-held", epoch), []).unwrap();

    let plan = exact_request(input, epoch, 10);
    assert!(plan.parent_document.is_none());
    assert!(u128::from(plan.remaining_ms) <= MARKER_BUDGET.as_millis());
    let parent = WireDocumentTurn {
        request: RequestId::new(10).unwrap(),
        ordinal: 0,
    };
    let WireOperation::Document(document) = plan.operation else {
        panic!("the eighth public credit belongs to the Plan parent");
    };
    assert_eq!(document.mode, WireDocumentMode::Plan { source });
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(document.steps.as_slice(), std::slice::from_ref(&step));
    assert!(matches!(document.inputs.0.as_slice(),
        [WireInput::Table { name, node, frame }] if name == "lookup" && node == "Lookup" && *frame == lookup));
    let source_schema = Schema::try_from_fields(vec![Field::new("amount", Dtype::Int64)]).unwrap();
    let source_schema = WireSchema::from_model(&source_schema).unwrap();
    send_control(
        output,
        epoch,
        Some(parent.request),
        ControlBody::Walk(WireWalkTurn {
            id: step.clone(),
            index: 0,
            ordinal: 0,
            schema: source_schema.clone(),
        }),
    );

    let opening = read_control(input).expect("the first action from the borrowed gate");
    assert_eq!(opening.epoch(), epoch);
    if opening.request_id() == Some(parent.request) {
        let ControlBody::Decide(decide) = opening.into_body() else {
            panic!("expected the baseline gate's typed decision");
        };
        assert_eq!(decide.ordinal, parent.ordinal);
        let WireDecision::Engine { error } = decide.decision else {
            panic!("the gate declined without a typed engine cause");
        };
        assert_eq!(
            error.clone().into_model().to_string(),
            "executing the document: a document table schema question is unavailable"
        );
        send_control(
            output,
            epoch,
            Some(parent.request),
            ControlBody::Reply(WireReply::Document(WireResult::Engine(error))),
        );
        assert!(
            read_control(input).is_none(),
            "the unsupported Plan returns to its caller"
        );
        return;
    }
    assert_eq!(opening.request_id(), RequestId::new(11));
    let ControlBody::Request(schema) = opening.into_body() else {
        panic!("expected the exact schema child");
    };
    assert!(schema.remaining_ms > 0);
    assert_eq!(schema.parent_document, Some(parent));
    assert!(schema.remaining_ms <= plan.remaining_ms);
    assert!(matches!(schema.operation, WireOperation::Schema { frame } if frame == lookup));
    let lookup_schema = Schema::try_from_fields(vec![Field::new("code", Dtype::String)]).unwrap();
    send_control(
        output,
        epoch,
        RequestId::new(11),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&lookup_schema).unwrap(),
        ))),
    );

    let literal = exact_request(input, epoch, 12);
    assert_eq!(literal.parent_document, Some(parent));
    assert!(literal.remaining_ms <= schema.remaining_ms);
    let WireOperation::AskBatch(queries) = literal.operation else {
        panic!("the literal question is a hosted child");
    };
    let [WireQuery::LiteralDtype { value }] = queries.as_slice() else {
        panic!("expected one exact literal question");
    };
    assert_eq!(
        value.clone().into_model().unwrap(),
        LiteralValue::Integer(7)
    );
    send_control(
        output,
        epoch,
        RequestId::new(12),
        ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::LiteralDtype(
            WireResult::Value(Some(WireDtype::from_model(&Dtype::Int32).unwrap())),
        )])),
    );

    let ControlBody::Decide(decide) = exact_control(input, epoch, 10) else {
        panic!("child completion reopens the same parent turn to Decide");
    };
    assert_eq!(decide.ordinal, parent.ordinal);
    assert!(decide.remaining_ms > 0 && decide.remaining_ms <= literal.remaining_ms);
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        links,
        unjudged,
    } = decide.decision
    else {
        panic!("the gate admits the head step after both hosted answers");
    };
    assert_eq!((index, id, ordinal), (0, step.clone(), 0));
    assert!(links.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    assert_eq!(call.entry_id(), "LazyFrame.head");
    assert_eq!(call.arguments().len(), 1);
    assert_eq!(call.argument("n"), Some(&Value::Integer(2)));

    let grant = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
    let report = WireDocumentExecution::Report {
        source: source_schema.clone(),
        steps: vec![WireNativeStep {
            index: 0,
            id: step,
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: source_schema.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(grant),
    };
    send_control(
        output,
        epoch,
        Some(parent.request),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(report)))),
    );
    expect_plan_settle(input, epoch, parent.request);
    let followup = exact_request(input, epoch, 13);
    assert!(followup.parent_document.is_none());
    assert!(matches!(followup.operation, WireOperation::Schema { frame } if frame == grant));
    send_control(
        output,
        epoch,
        RequestId::new(13),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(source_schema))),
    );
    for (text, id) in held {
        send_control(
            output,
            epoch,
            Some(id),
            ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
                WireResult::Value(text),
            )])),
        );
    }
    while let Some(control) = read_control(input) {
        // The granted output can be released as its final caller clone drops.
        assert_eq!(control.epoch(), epoch);
        assert_eq!(control.request_id(), None);
        assert!(matches!(control.into_body(), ControlBody::Release(handles) if handles == [grant]));
    }
}

fn serve_held_document_cancellation(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    first: bool,
) {
    if !first {
        let operation = read_request_opening(input, epoch, 1);
        assert!(matches!(operation, WireOperation::AskBatch(queries)
            if matches!(queries.as_slice(), [WireQuery::ReadDate { text }] if text == "fresh after the gate")));
        send_control(
            output,
            epoch,
            RequestId::new(1),
            ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
                WireResult::Value("1:fresh after the gate".to_owned()),
            )])),
        );
        assert!(
            read_control(input).is_none(),
            "the replacement receives only fresh work"
        );
        return;
    }

    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let WireOperation::Document(plan) = read_request_opening(input, epoch, 2) else {
        panic!("expected a parent scope for the held gate");
    };
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(plan.mode, WireDocumentMode::Plan { source });
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    let schema = Schema::try_from_fields(vec![Field::new("amount", Dtype::Int64)]).unwrap();
    send_control(
        output,
        epoch,
        RequestId::new(2),
        ControlBody::Walk(WireWalkTurn {
            id: step,
            index: 0,
            ordinal: 0,
            schema: WireSchema::from_model(&schema).unwrap(),
        }),
    );
    // The process holds its lease and waits for a real next frame or closure.
    // It never manufactures a deadline, cancellation terminal, or editor Stop.
    if read_control(input).is_some() {
        fs::write(epoch_marker(root, "unexpected-held-gate-action", epoch), []).unwrap();
        panic!("the held parent emitted an action after cancellation");
    }
}

fn serve_multipart_walk_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    stopping: bool,
) {
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );

    let WireOperation::Document(plan) = read_request_opening(input, epoch, 2) else {
        panic!("expected the claimed Plan parent");
    };
    let step = WireStepId::from_model(&StepId::new("wide").unwrap());
    assert_eq!(plan.mode, WireDocumentMode::Plan { source });
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    assert!(plan.inputs.0.is_empty());
    let parent = RequestId::new(2).unwrap();
    let stream = StreamId::new(71).unwrap();
    let schema = Schema::try_from_fields(vec![multipart_walk_field()]).unwrap();
    let walk = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step,
            index: 0,
            ordinal: 0,
            schema: WireSchema::from_model(&schema).unwrap(),
        }),
    )
    .unwrap();
    let pending = write_multipart_prefix(output, &walk, stream, TransferRole::Walk { ordinal: 0 });
    let tail = MULTIPART_WALK_FIELD_TAIL.as_bytes();
    assert!(
        WireChunk::decode(&pending)
            .unwrap()
            .bytes()
            .windows(tail.len())
            .any(|bytes| bytes == tail)
    );
    fs::write(epoch_marker(root, "walk-held-last", epoch), []).unwrap();
    if stopping {
        let stopped = read_control(input).expect("Stop while the final Walk chunk is held");
        assert_eq!(
            (stopped.epoch(), stopped.request_id()),
            (epoch, Some(parent))
        );
        assert!(matches!(stopped.into_body(), ControlBody::StopPlan {}));
        write_frame(output, &pending);
        fs::write(epoch_marker(root, "walk-stop-released", epoch), []).unwrap();
        send_control(
            output,
            epoch,
            Some(parent),
            ControlBody::Reply(WireReply::Document(WireResult::Value(None))),
        );
    } else {
        wait_for_path(&epoch_marker(root, "walk-release-last", epoch));
        write_frame(output, &pending);

        let decide =
            read_control(input).expect("the caller's exact decision for its reassembled Walk");
        assert_eq!((decide.epoch(), decide.request_id()), (epoch, Some(parent)));
        let ControlBody::Decide(decide) = decide.into_body() else {
            panic!("the caller answers the exact Walk");
        };
        assert_eq!(decide.ordinal, 0);
        assert!(
            decide.remaining_ms > 0
                && u128::from(decide.remaining_ms) <= (MARKER_BUDGET * 2).as_millis()
        );
        let WireDecision::Engine { error } = decide.decision else {
            panic!("expected the caller's authored typed Engine decision");
        };
        assert_eq!(
            error.clone().into_model().to_string(),
            "multipart Walk fixture: schema reached the borrowed gate"
        );
        send_control(
            output,
            epoch,
            Some(parent),
            ControlBody::Reply(WireReply::Document(WireResult::Engine(error))),
        );
    }

    expect_plan_settle(input, epoch, parent);
    let later = read_request_opening(input, epoch, 3);
    assert!(matches!(later, WireOperation::AskBatch(questions) if
        matches!(questions.as_slice(), [WireQuery::ReadDate { text }] if text == "ordinary request after multipart Walk")));
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
            WireResult::Value("3:ordinary request after multipart Walk".to_owned()),
        )])),
    );
    assert!(read_control(input).is_none());
}

fn write_multipart_prefix(
    output: &mut impl Write,
    control: &WireControl,
    stream: StreamId,
    role: TransferRole,
) -> WireFrame {
    let packet = ControlPacket::encode(control, stream).unwrap();
    write_multipart_packet_prefix(output, control, packet, stream, role)
}

fn write_multipart_packet_prefix(
    output: &mut impl Write,
    control: &WireControl,
    mut packet: ControlPacket,
    stream: StreamId,
    role: TransferRole,
) -> WireFrame {
    assert_eq!(packet.stream_id(), Some(stream));
    let announcement = packet.next_frame().unwrap().unwrap();
    let declared = WireControl::decode(&announcement).unwrap();
    assert_eq!(
        (declared.epoch(), declared.request_id()),
        (control.epoch(), control.request_id())
    );
    let ControlBody::Transfer(metadata) = declared.into_body() else {
        panic!("the large control must use an actual transfer");
    };
    assert_eq!(metadata.stream, stream);
    assert_eq!(metadata.role, role);
    assert_eq!(metadata.remaining_ms, None);
    assert!(metadata.length > u64::try_from(FrameKind::Control.payload_limit()).unwrap());
    write_frame(output, &announcement);
    let mut pending = packet.next_frame().unwrap().unwrap();
    let mut count = 0;
    while let Some(next) = packet.next_frame().unwrap() {
        write_frame(output, &pending);
        pending = next;
        count += 1;
    }
    assert!(count > 0);
    pending
}

fn serve_multipart_terminal_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let WireOperation::Document(plan) = read_request_opening(input, epoch, 2) else {
        panic!("expected the claimed Plan parent");
    };
    assert_eq!(plan.mode, WireDocumentMode::Plan { source });
    let steps = ["select", "reverse-after-multipart"].map(|step| StepId::new(step).unwrap());
    assert_eq!(plan.steps, steps.each_ref().map(WireStepId::from_model),);
    assert!(plan.inputs.0.is_empty());
    let parent = RequestId::new(2).unwrap();
    let walk_stream = StreamId::new(71).unwrap();
    let terminal_stream = StreamId::new(parent.get()).unwrap();
    assert_ne!(walk_stream, terminal_stream);
    let narrow = amount_schema();
    let wide =
        Schema::try_from_fields(vec![multipart_walk_field(), narrow.fields()[0].clone()]).unwrap();
    let calls = multipart_terminal_plan_calls();

    for (index, step) in steps.iter().enumerate() {
        let ordinal = u64::try_from(index).unwrap();
        let schema = if index == 0 { &wide } else { &narrow };
        let walk = WireControl::new(
            epoch,
            Some(parent),
            ControlBody::Walk(WireWalkTurn {
                id: WireStepId::from_model(step),
                index: ordinal,
                ordinal,
                schema: WireSchema::from_model(schema).unwrap(),
            }),
        )
        .unwrap();
        if index == 0 {
            let last =
                write_multipart_prefix(output, &walk, walk_stream, TransferRole::Walk { ordinal });
            write_frame(output, &last);
        } else {
            write_frame(output, &walk.encode().unwrap());
        }

        let control = read_control(input).expect("exact Decide for the published Walk");
        assert_eq!(
            (control.epoch(), control.request_id()),
            (epoch, Some(parent))
        );
        let ControlBody::Decide(decide) = control.into_body() else {
            panic!("expected a normal authored Plan decision");
        };
        assert_eq!(decide.ordinal, ordinal);
        assert!(
            decide.remaining_ms > 0
                && u128::from(decide.remaining_ms) <= (MARKER_BUDGET * 2).as_millis()
        );
        let WireDecision::Allow {
            index: reported,
            id,
            ordinal: allowed,
            call,
            links,
            unjudged,
        } = decide.decision
        else {
            panic!("expected Allow for each planned step");
        };
        assert_eq!(
            (reported, id.into_model().unwrap(), allowed),
            (ordinal, step.clone(), ordinal)
        );
        assert_eq!(
            call.into_model(TimeZonePolicy::Validate).unwrap(),
            calls[index]
        );
        assert!(links.is_empty() && !unjudged);
    }

    let output_handle = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    let observed = steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let expressions = if index == 0 {
                vec![ExpressionDtypes::new(
                    Place::of_step(0, Some(step.clone()))
                        .then(Segment::Parameter("exprs".to_owned()))
                        .then(Segment::Item(0)),
                    Resolution::Dtype(Dtype::Int64),
                    vec![],
                )]
            } else {
                vec![]
            };
            WireNativeStep::from_model(&NativeStep {
                index,
                id: step.clone(),
                expressions,
                outcome: NativeOutcome::Valid {
                    schema: narrow.clone(),
                    changes: vec![],
                },
                rows: StepRows::NotCounted,
            })
            .unwrap()
        })
        .collect();
    let control = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(
            WireDocumentExecution::Report {
                source: WireSchema::from_model(&wide).unwrap(),
                steps: observed,
                output: Some(output_handle),
            },
        )))),
    )
    .unwrap();
    let last = write_multipart_prefix(output, &control, terminal_stream, TransferRole::Reply);
    let step_tail = steps[1].as_str().as_bytes();
    assert!(
        WireChunk::decode(&last)
            .unwrap()
            .bytes()
            .windows(step_tail.len())
            .any(|bytes| bytes == step_tail)
    );
    fs::write(epoch_marker(root, "terminal-held-last", epoch), []).unwrap();
    wait_for_path(&epoch_marker(root, "terminal-release-last", epoch));
    write_frame(output, &last);

    expect_plan_settle(input, epoch, parent);
    let later = read_request_opening(input, epoch, 3);
    assert!(matches!(later, WireOperation::Schema { frame } if frame == output_handle));
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&narrow).unwrap(),
        ))),
    );
    assert!(read_control(input).is_none());
}

fn serve_multipart_decide_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    case: MultipartDecideFixture,
) {
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(source))),
    );
    let parent = RequestId::new(2).unwrap();
    let opening = read_control(input).expect("one claimed Plan opening");
    assert_eq!(
        (opening.epoch(), opening.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Request(opening) = opening.into_body() else {
        panic!("expected the exact direct Plan opening");
    };
    assert!(opening.parent_document.is_none());
    assert!(opening.remaining_ms > 0);
    let original_budget = opening.remaining_ms;
    let WireOperation::Document(plan) = opening.operation else {
        panic!("expected the Plan operation");
    };
    assert_eq!(plan.mode, WireDocumentMode::Plan { source });
    assert!(plan.inputs.0.is_empty());
    let step = StepId::new("large-select").unwrap();
    let wire_step = WireStepId::from_model(&step);
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&wire_step));
    let name = multipart_selected_column();
    let wide = Schema::try_from_fields(vec![Field::new(name.clone(), Dtype::Int64)]).unwrap();
    let wide = WireSchema::from_model(&wide).unwrap();
    let walk = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            index: 0,
            ordinal: 0,
            id: wire_step,
            schema: wide.clone(),
        }),
    )
    .unwrap();
    let terminal_stream = StreamId::new(parent.get()).unwrap();
    let walk_frame = write_multipart_prefix(
        output,
        &walk,
        StreamId::new(71).unwrap(),
        TransferRole::Walk { ordinal: 0 },
    );
    write_frame(output, &walk_frame);

    let Some(announcement) = read_control(input) else {
        // A direct-only baseline closes without opening a transfer.
        return;
    };
    assert_eq!(
        (announcement.epoch(), announcement.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Transfer(metadata) = announcement.into_body() else {
        panic!("the authored selection must declare a multipart Decide");
    };
    assert_eq!(metadata.role, TransferRole::Decide { ordinal: 0 });
    assert_ne!(
        metadata.stream, terminal_stream,
        "the parent opening stream ID is reserved"
    );
    assert!(metadata.length > u64::try_from(FrameKind::Control.payload_limit()).unwrap());
    let budget = metadata
        .remaining_ms
        .expect("the Decide carries its remaining budget");
    assert!(budget > 0 && budget <= original_budget);
    if case != MultipartDecideFixture::Report {
        let _ = observe_started_request_chunk(input, metadata);
        fs::write(
            epoch_marker(root, "multipart-decide-body-started", epoch),
            [],
        )
        .unwrap();
        let stream = if case == MultipartDecideFixture::Deadline {
            metadata.stream
        } else {
            terminal_stream
        };
        send_control(
            output,
            epoch,
            Some(parent),
            ControlBody::TransferExpired { stream },
        );
        // Keep the stdin body held until the host retires this process.
        wait_for_path(&epoch_marker(
            root,
            "multipart-decide-unexpected-release",
            epoch,
        ));
        return;
    }

    let mut transfer =
        ControlTransfer::new(epoch, parent, metadata, TransferRole::Decide { ordinal: 0 }).unwrap();
    let mut count = 0;
    let complete = loop {
        let next = read_frame(input).expect("every decision chunk arrives");
        count += 1;
        if let Some(complete) = transfer.push(&next).unwrap() {
            break complete;
        }
    };
    assert!(count > 1);
    let ControlBody::Decide(complete) = complete.into_body() else {
        panic!("the authenticated multipart payload is a Decide");
    };
    assert_eq!((complete.ordinal, complete.remaining_ms), (0, budget));
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        links,
        unjudged,
    } = complete.decision
    else {
        panic!("expected the actual UTF-8 selection admission");
    };
    assert_eq!(
        (index, id.into_model().unwrap(), ordinal),
        (0, step.clone(), 0)
    );
    assert!(links.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    let expected = multipart_select_call(&name);
    assert!(
        call == expected,
        "the exact authored call and all UTF-8 selection bytes arrive"
    );

    let narrow = Schema::try_from_fields(vec![Field::new("kept", Dtype::Int64)]).unwrap();
    let narrow = WireSchema::from_model(&narrow).unwrap();
    let output_handle = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    let report = WireDocumentExecution::Report {
        source: wide,
        steps: vec![WireNativeStep {
            index: 0,
            id: WireStepId::from_model(&step),
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: narrow.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(output_handle),
    };
    let control = WireControl::new(
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(report)))),
    )
    .unwrap();
    let last = write_multipart_prefix(output, &control, terminal_stream, TransferRole::Reply);
    write_frame(output, &last);
    expect_plan_settle(input, epoch, parent);
    let schema = read_request_opening(input, epoch, 3);
    assert!(matches!(schema, WireOperation::Schema { frame } if frame == output_handle));
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(narrow))),
    );
    assert!(read_control(input).is_none());
}

fn serve_multipart_lookup_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    for (number, frame) in [(1, source), (2, lookup)] {
        assert!(matches!(
            read_request_opening(input, epoch, number),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let parent = RequestId::new(3).unwrap();
    let open = read_control(input).expect("an exact parent opening");
    assert_eq!((open.epoch(), open.request_id()), (epoch, Some(parent)));
    let ControlBody::Request(open) = open.into_body() else {
        panic!("expected the Plan Request");
    };
    assert!(open.parent_document.is_none() && open.remaining_ms > 0);
    let WireOperation::Document(plan) = open.operation else {
        panic!("expected the Plan request");
    };
    assert_eq!(plan.mode, WireDocumentMode::Plan { source });
    assert!(
        matches!(&plan.inputs.0[..], [WireInput::Table { name, node, frame }] if
        name == "lookup" && node == "Lookup" && *frame == lookup)
    );
    let step = WireStepId::from_model(&StepId::new("head").unwrap());
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    let narrow = WireSchema::from_model(&amount_schema()).unwrap();
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step.clone(),
            index: 0,
            ordinal: 0,
            schema: narrow.clone(),
        }),
    );

    let child = RequestId::new(4).unwrap();
    let turn = WireDocumentTurn {
        request: parent,
        ordinal: 0,
    };
    let request = read_control(input).expect("the exact Schema child opening");
    assert_eq!(
        (request.epoch(), request.request_id()),
        (epoch, Some(child))
    );
    let ControlBody::Request(request) = request.into_body() else {
        panic!("expected Schema under the exact borrowed turn");
    };
    assert_eq!(request.parent_document, Some(turn));
    assert!(request.remaining_ms > 0 && request.remaining_ms <= open.remaining_ms);
    assert!(matches!(request.operation, WireOperation::Schema { frame } if frame == lookup));
    let wide = Schema::try_from_fields(vec![multipart_walk_field()]).unwrap();
    let reply = WireControl::new(
        epoch,
        Some(child),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&wide).unwrap(),
        ))),
    )
    .unwrap();
    let stream = StreamId::new(43).unwrap();
    let packet = ControlPacket::encode_child_reply(&reply, stream, turn).unwrap();
    let final_frame = write_multipart_packet_prefix(
        output,
        &reply,
        packet,
        stream,
        TransferRole::ChildReply { parent: turn },
    );
    let tail = MULTIPART_WALK_FIELD_TAIL.as_bytes();
    assert!(
        WireChunk::decode(&final_frame)
            .unwrap()
            .bytes()
            .windows(tail.len())
            .any(|bytes| bytes == tail)
    );
    fs::write(epoch_marker(root, "lookup-held-last", epoch), []).unwrap();
    wait_for_path(&epoch_marker(root, "lookup-release-last", epoch));
    write_frame(output, &final_frame);

    let control = read_control(input).expect("the resumed gate answers its own parent");
    assert_eq!(
        (control.epoch(), control.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Decide(decide) = control.into_body() else {
        panic!("expected a normal Decide for the resumed Plan");
    };
    assert_eq!(decide.ordinal, turn.ordinal);
    assert!(decide.remaining_ms > 0 && decide.remaining_ms <= request.remaining_ms);
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        links,
        unjudged,
    } = decide.decision
    else {
        panic!("the completed lookup permits the gate to Allow");
    };
    assert_eq!((index, id, ordinal), (0, step.clone(), 0));
    assert!(links.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    assert_eq!(call.entry_id(), "LazyFrame.head");
    assert_eq!(call.arguments().len(), 1);
    assert_eq!(call.argument("n"), Some(&Value::Integer(2)));

    let grant = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
    let body = WireDocumentExecution::Report {
        source: narrow.clone(),
        steps: vec![WireNativeStep {
            index: 0,
            id: step,
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: narrow.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(grant),
    };
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(body)))),
    );
    expect_plan_settle(input, epoch, parent);
    assert!(
        matches!(read_request_opening(input, epoch, 5), WireOperation::Schema { frame } if frame == grant)
    );
    send_control(
        output,
        epoch,
        RequestId::new(5),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(narrow))),
    );
    assert!(read_control(input).is_none());
}

fn serve_multipart_typed_literal_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    case: MultipartTypedChildFixture,
) {
    let source = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let lookup = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::Frame);
    for (number, frame) in [(1, source), (2, lookup)] {
        assert!(matches!(
            read_request_opening(input, epoch, number),
            WireOperation::Scan { .. }
        ));
        send_control(
            output,
            epoch,
            RequestId::new(number),
            ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
        );
    }
    let parent = RequestId::new(3).unwrap();
    let opening = read_control(input).expect("the exact hosted Plan opening");
    assert_eq!(
        (opening.epoch(), opening.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Request(opening) = opening.into_body() else {
        panic!("expected the top-level Plan request");
    };
    assert!(opening.parent_document.is_none() && opening.remaining_ms > 0);
    let WireOperation::Document(plan) = opening.operation else {
        panic!("expected the document operation");
    };
    assert_eq!(plan.mode, WireDocumentMode::Plan { source });
    let step = WireStepId::from_model(&StepId::new("literal-head").unwrap());
    assert_eq!(plan.steps.as_slice(), std::slice::from_ref(&step));
    assert!(matches!(plan.inputs.0.as_slice(),
        [WireInput::Table { name, node, frame }] if name == "lookup" && node == "Lookup" && *frame == lookup));
    let turn = WireDocumentTurn {
        request: parent,
        ordinal: 0,
    };
    let schema = WireSchema::from_model(&amount_schema()).unwrap();
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Walk(WireWalkTurn {
            id: step.clone(),
            index: 0,
            ordinal: 0,
            schema: schema.clone(),
        }),
    );

    let metadata_lookup = read_control(input).expect("the named lookup opens first");
    assert_eq!(
        (metadata_lookup.epoch(), metadata_lookup.request_id()),
        (epoch, RequestId::new(4))
    );
    let ControlBody::Request(metadata_lookup) = metadata_lookup.into_body() else {
        panic!("expected the exact named Schema child request");
    };
    assert_eq!(metadata_lookup.parent_document, Some(turn));
    assert!(
        metadata_lookup.remaining_ms > 0 && metadata_lookup.remaining_ms <= opening.remaining_ms
    );
    assert!(
        matches!(metadata_lookup.operation, WireOperation::Schema { frame } if frame == lookup)
    );
    send_control(
        output,
        epoch,
        RequestId::new(4),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(
            WireSchema::from_model(&typed_lookup_schema()).unwrap(),
        ))),
    );

    let child = RequestId::new(5).unwrap();
    let Some(opened) = read_control(input) else {
        // Direct-only baseline rejects the large child before opening it.
        return;
    };
    assert_eq!((opened.epoch(), opened.request_id()), (epoch, Some(child)));
    let ControlBody::Transfer(metadata) = opened.into_body() else {
        panic!("expected the multipart TypedLiteral child declaration");
    };
    assert_eq!(metadata.role, TransferRole::ChildRequest { parent: turn });
    let budget = metadata
        .remaining_ms
        .expect("the child samples the original parent budget");
    assert!(budget > 0 && budget <= metadata_lookup.remaining_ms);
    assert!(metadata.length > u64::try_from(FrameKind::Control.payload_limit()).unwrap());
    assert_eq!(metadata.stream, StreamId::new(child.get()).unwrap());
    if case != MultipartTypedChildFixture::Report {
        let _ = observe_started_request_chunk(input, metadata);
        fs::write(
            epoch_marker(root, "multipart-child-body-started", epoch),
            [],
        )
        .unwrap();
        let stream = if case == MultipartTypedChildFixture::Deadline {
            metadata.stream
        } else {
            StreamId::new(4).unwrap()
        };
        send_control(
            output,
            epoch,
            Some(child),
            ControlBody::TransferExpired { stream },
        );
        // Leave remaining stdin unread until the host handles the exact notice.
        wait_for_path(&epoch_marker(
            root,
            "multipart-child-unexpected-release",
            epoch,
        ));
        return;
    }

    let mut transfer = ControlTransfer::new(
        epoch,
        child,
        metadata,
        TransferRole::ChildRequest { parent: turn },
    )
    .unwrap();
    let mut chunks = 0;
    let request = loop {
        let frame = read_frame(input).expect("all consecutive child chunks");
        chunks += 1;
        if let Some(control) = transfer.push(&frame).unwrap() {
            break control;
        }
    };
    assert!(chunks > 1);
    let ControlBody::Request(request) = request.into_body() else {
        panic!("the authenticated child payload is a request");
    };
    assert_eq!(request.parent_document, Some(turn));
    assert_eq!(request.remaining_ms, budget);
    let WireOperation::AskBatch(queries) = request.operation else {
        panic!("expected the hosted typed question");
    };
    let Ok([WireQuery::TypedLiteral { value, dtype }]) = <[WireQuery; 1]>::try_from(queries) else {
        panic!("expected a real typed literal question");
    };
    assert_eq!(
        dtype.into_model(TimeZonePolicy::Validate).unwrap(),
        DocumentDtype::new(Dtype::String).unwrap()
    );
    let LiteralValue::String(received) = value.into_model().unwrap() else {
        panic!("expected the full authored UTF-8 string");
    };
    let LiteralValue::String(expected) = oversized_typed_literal() else {
        unreachable!("fixture string")
    };
    assert!(
        received.as_bytes() == expected.as_bytes(),
        "the complete child literal arrives byte-for-byte"
    );
    drop(expected);
    let answer = Scalar::new(Dtype::String, ScalarValue::String(received)).unwrap();
    let reply = WireControl::new(
        epoch,
        Some(child),
        ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::TypedLiteral(
            WireResult::Value(WireScalar::from_model(&answer).unwrap()),
        )])),
    )
    .unwrap();
    let role = TransferRole::ChildReply { parent: turn };
    let stream = StreamId::new(57).unwrap();
    let packet = ControlPacket::encode_child_reply(&reply, stream, turn).unwrap();
    let last = write_multipart_packet_prefix(output, &reply, packet, stream, role);
    write_frame(output, &last);

    let decision = read_control(input).expect("the completed typed query resumes the same parent");
    assert_eq!(
        (decision.epoch(), decision.request_id()),
        (epoch, Some(parent))
    );
    let ControlBody::Decide(decision) = decision.into_body() else {
        panic!("expected Decide for the parent");
    };
    assert_eq!(decision.ordinal, turn.ordinal);
    assert!(decision.remaining_ms > 0 && decision.remaining_ms <= budget);
    let WireDecision::Allow {
        index,
        id,
        ordinal,
        call,
        links,
        unjudged,
    } = decision.decision
    else {
        panic!("the typed result reaches the borrowed gate and allows its step");
    };
    assert_eq!((index, id, ordinal), (0, step.clone(), 0));
    assert!(links.is_empty() && !unjudged);
    let call = call.into_model(TimeZonePolicy::Validate).unwrap();
    assert_eq!(call.entry_id(), "LazyFrame.head");
    assert_eq!(call.arguments().len(), 1);
    assert_eq!(call.argument("n"), Some(&Value::Integer(2)));

    let grant = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
    let report = WireDocumentExecution::Report {
        source: schema.clone(),
        steps: vec![WireNativeStep {
            index: 0,
            id: step,
            expressions: vec![],
            outcome: WireNativeOutcome::Valid {
                schema: schema.clone(),
                changes: vec![],
            },
            rows: WireStepRows::NotCounted {},
        }],
        output: Some(grant),
    };
    send_control(
        output,
        epoch,
        Some(parent),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(report)))),
    );
    expect_plan_settle(input, epoch, parent);
    assert!(
        matches!(read_request_opening(input, epoch, 6), WireOperation::Schema { frame } if frame == grant)
    );
    send_control(
        output,
        epoch,
        RequestId::new(6),
        ControlBody::Reply(WireReply::Schema(WireResult::Value(schema))),
    );
    assert!(read_control(input).is_none());
}

#[derive(Clone, Copy)]
enum WorkingDocumentFixture {
    CountedZero,
    CountedFailure,
    PreviewPrefix,
    PreviewRefusal,
    PreviewStop,
}

impl WorkingDocumentFixture {
    const ALL: [Self; 5] = [
        Self::CountedZero,
        Self::CountedFailure,
        Self::PreviewPrefix,
        Self::PreviewRefusal,
        Self::PreviewStop,
    ];

    fn case(self) -> &'static str {
        match self {
            Self::CountedZero => "frame-document-counted-zero",
            Self::CountedFailure => "frame-document-counted-failure",
            Self::PreviewPrefix => "frame-document-preview-prefix",
            Self::PreviewRefusal => "frame-document-preview-refusal",
            Self::PreviewStop => "frame-document-preview-editor-stop",
        }
    }

    fn counted(self) -> bool {
        matches!(self, Self::CountedZero | Self::CountedFailure)
    }

    fn source_limit(self) -> u64 {
        if matches!(self, Self::CountedZero) {
            0
        } else {
            3
        }
    }

    fn source_schema(self) -> Schema {
        use dageist_engine_contract::TimeUnit;
        if matches!(self, Self::CountedFailure) {
            Schema::try_from_fields(vec![
                Field::new("moment", Dtype::Datetime(TimeUnit::Microseconds, None)),
                Field::new("bad", Dtype::String),
            ])
            .unwrap()
        } else {
            amount_schema()
        }
    }

    fn plan(self) -> ([StepId; 2], [Call; 2]) {
        let reverse = Call::from_parts("LazyFrame.reverse", vec![]);
        let head = Call::from_parts("LazyFrame.head", vec![Given::new("n", Value::Integer(2))]);
        let column = |name: &str| {
            Start::Call(Call::from_parts(
                "polars.col",
                vec![Given::new("name", Value::Columns(vec![name.to_owned()]))],
            ))
        };
        let (first_id, first_call) = match self {
            Self::CountedFailure => {
                let bad = Expression::from_parts(column("bad"), vec![]);
                let offset = Expression::from_parts(
                    column("moment"),
                    vec![Call::from_parts(
                        "Expr.dt.offset_by",
                        vec![Given::new("by", Value::Expression(bad))],
                    )],
                );
                (
                    "date",
                    Call::from_parts(
                        "LazyFrame.with_columns",
                        vec![Given::new(
                            "exprs",
                            Value::Many(vec![Value::Expression(offset)]),
                        )],
                    ),
                )
            }
            Self::PreviewRefusal => {
                let missing = Expression::from_parts(column("absent"), vec![]);
                (
                    "missing",
                    Call::from_parts(
                        "LazyFrame.select",
                        vec![Given::new(
                            "exprs",
                            Value::Many(vec![Value::Expression(missing)]),
                        )],
                    ),
                )
            }
            _ => ("head", head),
        };
        (
            [
                StepId::new(first_id).unwrap(),
                StepId::new("reverse").unwrap(),
            ],
            [first_call, reverse],
        )
    }

    fn selected_steps(self) -> usize {
        if matches!(self, Self::PreviewPrefix) {
            1
        } else {
            2
        }
    }

    fn visits(self) -> usize {
        if self.counted() { 2 } else { 1 }
    }
}

struct WorkingDocumentGate<'doc> {
    case: WorkingDocumentFixture,
    steps: &'doc [StepId; 2],
    calls: &'doc [Call; 2],
    request: &'doc RequestContext,
    caller: thread::ThreadId,
    seen: Rc<Cell<usize>>,
}

impl<'doc> DocumentGate<'doc> for WorkingDocumentGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        let ordinal = self.seen.get();
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!(
            (turn.index, turn.ordinal, turn.id),
            (ordinal, ordinal, &self.steps[ordinal])
        );
        assert_eq!(turn.schema, &self.case.source_schema());
        self.seen.set(ordinal + 1);
        if matches!(self.case, WorkingDocumentFixture::PreviewStop) {
            return Ok(StepDecision::Stop);
        }
        Ok(StepDecision::Allow(AllowedStep {
            index: ordinal,
            ordinal,
            id: &self.steps[ordinal],
            call: &self.calls[ordinal],
            links: &[],
            unjudged: false,
        }))
    }
}

fn working_document_preview() -> dageist_engine_contract::Preview {
    use dageist_engine_contract::{ColumnDescription, Preview};
    Preview::new(
        vec![ColumnDescription::new("amount".into(), "Int64".into())],
        vec![vec![Some("7".to_owned())]],
    )
}

fn working_document_row_error() -> EngineError {
    EngineError::backend(io::Error::other("cannot parse the duration in column bad"))
}

fn working_document_refusal(step: StepId) -> StepRefusal {
    StepRefusal::new(
        Place::of_step(0, Some(step)).then(Segment::Start),
        RunCause::Polars(Arc::new(EngineError::backend(io::Error::other(
            "column absent was not found",
        )))),
    )
}

fn a_working_document_preserves_its_mode(case: WorkingDocumentFixture) {
    use dageist_engine_contract::Counted;
    let fixture = Fixture::new();
    let client = fixture.client(case.case(), TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    let frame = scan_fixture(&client);
    let source = client
        .working_rows(
            &context(CALL_BUDGET),
            &frame,
            usize::try_from(case.source_limit()).unwrap(),
            &|| false,
        )
        .unwrap()
        .unwrap();
    let request = context(CALL_BUDGET);
    let (steps, calls) = case.plan();
    let seen = Rc::new(Cell::new(0));
    let mut gate = WorkingDocumentGate {
        case,
        steps: &steps,
        calls: &calls,
        request: &request,
        caller: thread::current().id(),
        seen: Rc::clone(&seen),
    };
    let result = client.execute_document(
        &request,
        &Inputs::new(),
        if case.counted() {
            DocumentMode::Counted(&source)
        } else {
            DocumentMode::Preview {
                source: &source,
                limit: 1,
            }
        },
        &steps[..case.selected_steps()],
        &mut gate,
    );
    let result = match result {
        Ok(Some(result)) => result,
        failed => {
            client.shutdown().unwrap();
            panic!(
                "the supported working-row document mode must return a typed terminal: {failed:?}"
            );
        }
    };
    assert_eq!(seen.get(), case.visits());
    match (&result, case) {
        (
            DocumentExecution::Report {
                source,
                steps: observed,
                output: Some(output),
            },
            WorkingDocumentFixture::CountedZero | WorkingDocumentFixture::CountedFailure,
        ) => {
            assert_eq!(*source, case.source_schema());
            assert_eq!(observed.len(), 2);
            for (index, step) in observed.iter().enumerate() {
                assert_eq!((step.index, &step.id), (index, &steps[index]));
                let NativeOutcome::Valid { schema, changes } = &step.outcome else {
                    panic!("row execution cannot turn accepted planning into a refusal");
                };
                assert_eq!(schema, source);
                if matches!(case, WorkingDocumentFixture::CountedFailure) && index == 0 {
                    assert_eq!(changes.len(), 1);
                    assert_eq!(changes[0].name(), "moment");
                } else {
                    assert!(changes.is_empty());
                }
            }
            if matches!(case, WorkingDocumentFixture::CountedZero) {
                for step in observed {
                    assert!(
                        matches!(&step.rows, StepRows::Counted(rows) if *rows == Counted::new(0, 0, vec![]))
                    );
                }
            } else {
                assert!(
                    matches!(&observed[0].rows, StepRows::Failed(error) if error.to_string() == working_document_row_error().to_string())
                );
                assert!(
                    matches!(&observed[1].rows, StepRows::NotReached { failed } if failed == &steps[0])
                );
            }
            assert_eq!(
                client.schema(&context(CALL_BUDGET), output).unwrap(),
                *source
            );
        }
        (
            DocumentExecution::Preview {
                rows: Some(rows),
                refusal: None,
            },
            WorkingDocumentFixture::PreviewPrefix,
        ) => {
            assert_eq!(rows.estimated_bytes(), 512);
            assert_eq!(
                client.render_preview(&context(CALL_BUDGET), rows).unwrap(),
                working_document_preview()
            );
        }
        (
            DocumentExecution::Preview {
                rows: None,
                refusal: Some(refusal),
            },
            WorkingDocumentFixture::PreviewRefusal,
        ) => {
            let expected = working_document_refusal(steps[0].clone());
            assert_eq!(refusal.place(), expected.place());
            assert!(matches!(refusal.cause(), RunCause::Polars(_)));
            assert_eq!(refusal.to_string(), expected.to_string());
            assert_eq!(
                client
                    .render_preview(&context(CALL_BUDGET), &source)
                    .unwrap(),
                working_document_preview()
            );
        }
        (
            DocumentExecution::Preview {
                rows: None,
                refusal: None,
            },
            WorkingDocumentFixture::PreviewStop,
        ) => {
            assert_eq!(
                client
                    .render_preview(&context(CALL_BUDGET), &source)
                    .unwrap(),
                working_document_preview()
            );
        }
        (other, _) => panic!("wrong document outcome {other:?}"),
    }
    assert!(Instant::now() < request.deadline().unwrap());
    assert_eq!(ready(&client).epoch, epoch);
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
}

fn serve_working_document(
    input: &mut impl Read,
    output: &mut impl Write,
    epoch: Epoch,
    case: WorkingDocumentFixture,
) {
    let read = |input: &mut _, id| {
        let control = read_control(input).expect("working-document control");
        assert_eq!(
            (control.epoch(), control.request_id()),
            (epoch, RequestId::new(id))
        );
        control.into_body()
    };
    let frame = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let source = WireHandle::new(epoch, NonZeroU64::new(2).unwrap(), HandleKind::WorkingRows);
    assert!(matches!(
        read_request_opening(input, epoch, 1),
        WireOperation::Scan { .. }
    ));
    send_control(
        output,
        epoch,
        RequestId::new(1),
        ControlBody::Reply(WireReply::Scan(WireResult::Value(frame))),
    );
    assert!(
        matches!(read_request_opening(input, epoch, 2), WireOperation::WorkingRows { frame: actual, rows }
        if actual == frame && rows == case.source_limit())
    );
    send_control(
        output,
        epoch,
        RequestId::new(2),
        ControlBody::Reply(WireReply::WorkingRows(WireResult::Value(Some(
            WireWorkingRows {
                handle: source,
                estimated_bytes: 4096,
            },
        )))),
    );
    assert!(matches!(read(input, 2), ControlBody::SettleWorkingRows {}));

    let Some(parent) = read_control(input) else {
        // Baseline supports working rows and closes after locally refusing the mode.
        return;
    };
    assert_eq!(
        (parent.epoch(), parent.request_id()),
        (epoch, RequestId::new(3))
    );
    let ControlBody::Request(parent) = parent.into_body() else {
        panic!("Counted or Preview opens as its own parent");
    };
    assert!(parent.parent_document.is_none());
    assert!(parent.remaining_ms > 0 && u128::from(parent.remaining_ms) <= CALL_BUDGET.as_millis());
    let WireOperation::Document(document) = parent.operation else {
        panic!("expected the document mode")
    };
    let (steps, calls) = case.plan();
    let ids = steps.each_ref().map(WireStepId::from_model);
    assert_eq!(
        document.mode,
        if case.counted() {
            WireDocumentMode::Counted { source }
        } else {
            WireDocumentMode::Preview { source, limit: 1 }
        }
    );
    assert_eq!(document.steps, ids[..case.selected_steps()]);
    assert!(document.inputs.0.is_empty());

    let schema = WireSchema::from_model(&case.source_schema()).unwrap();
    let mut preceding_budget = parent.remaining_ms;
    for (index, id) in ids.iter().enumerate().take(case.visits()) {
        let ordinal = u64::try_from(index).unwrap();
        send_control(
            output,
            epoch,
            RequestId::new(3),
            ControlBody::Walk(WireWalkTurn {
                index: ordinal,
                ordinal,
                id: id.clone(),
                schema: schema.clone(),
            }),
        );
        let ControlBody::Decide(decide) = read(input, 3) else {
            panic!("expected the exact Decide")
        };
        assert_eq!(decide.ordinal, ordinal);
        assert!(decide.remaining_ms > 0 && decide.remaining_ms <= preceding_budget);
        preceding_budget = decide.remaining_ms;
        if matches!(case, WorkingDocumentFixture::PreviewStop) {
            assert_eq!(decide.decision, WireDecision::Stop {});
        } else {
            let WireDecision::Allow {
                index: decided,
                ordinal: continuation,
                id: step,
                call,
                links,
                unjudged,
            } = decide.decision
            else {
                panic!("expected the application to Allow the observed prefix");
            };
            assert_eq!((decided, continuation, &step), (ordinal, ordinal, id));
            assert!(!unjudged && links.is_empty());
            assert_eq!(
                call.into_model(TimeZonePolicy::Validate).unwrap(),
                calls[index]
            );
        }
    }
    let (terminal, followup_handle) =
        working_document_terminal(case, epoch, source, schema.clone(), &steps, &ids);
    send_control(
        output,
        epoch,
        RequestId::new(3),
        ControlBody::Reply(WireReply::Document(WireResult::Value(Some(terminal)))),
    );
    let reply = if case.counted() {
        assert!(
            matches!(read_request_opening(input, epoch, 4), WireOperation::Schema { frame } if frame == followup_handle)
        );
        WireReply::Schema(WireResult::Value(schema))
    } else {
        assert!(
            matches!(read_request_opening(input, epoch, 4), WireOperation::RenderPreview { rows } if rows == followup_handle)
        );
        WireReply::RenderPreview(WireResult::Value(WirePreview::from_model(
            &working_document_preview(),
        )))
    };
    send_control(output, epoch, RequestId::new(4), ControlBody::Reply(reply));
    assert!(read_control(input).is_none());
}

fn working_document_terminal(
    case: WorkingDocumentFixture,
    epoch: Epoch,
    source: WireHandle,
    schema: WireSchema,
    steps: &[StepId; 2],
    ids: &[WireStepId; 2],
) -> (WireDocumentExecution, WireHandle) {
    if case.counted() {
        let output = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::Frame);
        let steps = ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let failed = matches!(case, WorkingDocumentFixture::CountedFailure);
                let rows = match (failed, index) {
                    (true, 0) => WireStepRows::Failed {
                        error: WireEngineError::from_model(&working_document_row_error()),
                    },
                    (true, _) => WireStepRows::NotReached {
                        failed: ids[0].clone(),
                    },
                    _ => WireStepRows::Counted {
                        received: 0,
                        kept: 0,
                        first: vec![],
                    },
                };
                WireNativeStep {
                    index: u64::try_from(index).unwrap(),
                    id: id.clone(),
                    expressions: vec![],
                    outcome: WireNativeOutcome::Valid {
                        schema: schema.clone(),
                        changes: if failed && index == 0 {
                            vec![dageist_engine_contract::wire::WireColumnChange::Replaced {
                                name: "moment".to_owned(),
                            }]
                        } else {
                            vec![]
                        },
                    },
                    rows,
                }
            })
            .collect();
        (
            WireDocumentExecution::Report {
                source: schema,
                steps,
                output: Some(output),
            },
            output,
        )
    } else {
        let handle = WireHandle::new(epoch, NonZeroU64::new(3).unwrap(), HandleKind::WorkingRows);
        let (rows, refusal, followup) = match case {
            WorkingDocumentFixture::PreviewPrefix => (
                Some(WireWorkingRows {
                    handle,
                    estimated_bytes: 512,
                }),
                None,
                handle,
            ),
            WorkingDocumentFixture::PreviewRefusal => (
                None,
                Some(
                    WireStepRefusal::from_model(&working_document_refusal(steps[0].clone()))
                        .unwrap(),
                ),
                source,
            ),
            _ => (None, None, source),
        };
        (WireDocumentExecution::Preview { rows, refusal }, followup)
    }
}

fn expect_plan_settle(input: &mut impl Read, epoch: Epoch, request: RequestId) {
    let settle = read_control(input).expect("the reusable Plan settles its exact worker scope");
    assert_eq!(
        (settle.epoch(), settle.request_id()),
        (epoch, Some(request))
    );
    assert!(matches!(settle.into_body(), ControlBody::SettlePlan {}));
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
