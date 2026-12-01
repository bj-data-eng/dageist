//! Working rows: their stop, retirement and settlement.

use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure};
use dageist_engine_contract::polars::LocalPolarsQuestions;
use dageist_engine_contract::wire::{Epoch, RequestId};
use dageist_engine_contract::{EngineError, RequestContext, TimeZonePolicy};

use crate::scenarios::*;
use crate::support::*;

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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

#[test]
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
