//! A reading of memory against a controlled worker: it is answered while a question is held
//! unanswered, it has a slot of its own when every slot for a call is in use, it starts no worker,
//! it does not keep an idle worker alive, a worker that does not answer it is not retired for that,
//! and it does not prove a replacement.

use std::fs;
use std::process;
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::polars::LocalPolarsQuestions;
use dageist_engine_contract::wire::Epoch;
use dageist_engine_contract::{Bytes, EngineError, EngineMemory, TimeZonePolicy};

use crate::scenarios::{
    CALL_BUDGET, CALL_SLOTS, MARKER_BUDGET, MEMORY_BEFORE_REPLACEMENT_EXIT, MEMORY_BESIDE_QUESTION,
    MEMORY_SATURATED, MEMORY_SILENT, epoch_marker, wait_for_path, wait_for_path_until,
};
use crate::support::{
    Fixture, assert_exited, context, parse_date, question_failure, ready, ready_after_retirement,
    worker_failure,
};

/// How long a reading may take while the worker holds questions: far under what a held question
/// takes, which the test ends when it has the reading.
const PROMPT: Duration = Duration::from_secs(5);

fn expected() -> EngineMemory {
    EngineMemory::new(Bytes::new(12_582_912), Some(Bytes::new(6_000_000_000)))
}

#[test]
fn a_reading_is_answered_while_a_question_is_held_in_the_worker() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_BESIDE_QUESTION, TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    thread::scope(|scope| {
        let held = scope.spawn(|| parse_date(&client, "held"));
        wait_for_path(&epoch_marker(&fixture.0, "held", epoch));

        let started = Instant::now();
        let reading = client.memory(&context(PROMPT));
        assert!(
            started.elapsed() < PROMPT,
            "the reading waited for the question"
        );
        assert!(
            !held.is_finished(),
            "the question was answered before it was released"
        );
        let worker = reading.worker.expect("a running worker");
        let engine = worker.engine.expect("the worker answered");
        assert_eq!(engine.value, expected());
        assert!(engine.taken >= reading.machine.taken);
        let resident = worker.resident.expect("the system knows the worker");
        assert!(resident.value.get() > 0);
        assert!(reading.machine.value.total.get() >= reading.machine.value.used.get());
        assert!(reading.machine.value.used.get() > 0);

        fs::write(epoch_marker(&fixture.0, "release", epoch), []).unwrap();
        assert_eq!(held.join().unwrap(), "1:held");
    });
    assert_eq!(parse_date(&client, "after"), "3:after");
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn a_reading_has_a_slot_of_its_own_when_every_slot_holds_a_question() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_SATURATED, TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    thread::scope(|scope| {
        let client = &client;
        let held: Vec<_> = (0..CALL_SLOTS)
            .map(|number| scope.spawn(move || parse_date(client, &format!("held {number}"))))
            .collect();
        wait_for_path(&epoch_marker(&fixture.0, "held", epoch));

        let started = Instant::now();
        let reading = client.memory(&context(PROMPT));
        assert!(started.elapsed() < PROMPT, "the reading waited for a slot");
        let worker = reading.worker.expect("a running worker");
        let engine = worker.engine.expect("the reading has a slot of its own");
        assert_eq!(engine.value, expected());
        assert!(worker.resident.is_some());

        fs::write(epoch_marker(&fixture.0, "release", epoch), []).unwrap();
        for (number, question) in held.into_iter().enumerate() {
            let answer = question.join().unwrap();
            assert!(answer.ends_with(&format!(":held {number}")), "{answer}");
        }
    });
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn a_reading_with_no_worker_running_reports_the_machine_and_starts_none() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_BESIDE_QUESTION, TimeZonePolicy::Validate);

    let reading = client.memory(&context(PROMPT));

    assert!(reading.worker.is_none());
    assert!(reading.machine.value.total.get() > 0);
    assert!(
        !fixture.0.join("launches").exists(),
        "asking for a reading started a worker"
    );
    client.shutdown().unwrap();
}

/// How often a view that shows the memory asks for it.
const POLL: Duration = Duration::from_secs(1);

#[test]
#[ignore = "polls for more than a minute for the worker to close on idle"]
fn a_view_that_polls_the_memory_does_not_keep_an_idle_worker_alive() {
    let fixture = Fixture::new();
    let client = fixture.client("healthy", TimeZonePolicy::Validate);
    let first = ready(&client);
    let work_ended = Instant::now();
    assert_eq!(parse_date(&client, "before idle"), "1:before idle");

    // The worker has the minute of idleness from its last work, and every second a reading is
    // asked of it throughout.
    let idle_budget = Duration::from_secs(60);
    let closed = epoch_marker(&fixture.0, "stdin-eof", first.epoch);
    let give_up = work_ended + idle_budget + MARKER_BUDGET;
    while !closed.is_file() {
        assert!(
            Instant::now() < give_up,
            "polling kept the worker from retiring"
        );
        let reading = client.memory(&context(PROMPT));
        if closed.is_file() {
            break;
        }
        assert!(reading.machine.value.total.get() > 0);
        thread::sleep(POLL);
    }
    assert!(
        work_ended.elapsed() >= idle_budget,
        "the worker retired before its idle budget"
    );
    let launches = fixture.launches();
    assert_eq!(launches.len(), 1, "an idle close stays stopped");
    assert_exited(&fixture, &launches[0]);
    assert!(client.memory(&context(PROMPT)).worker.is_none());
    assert_eq!(fixture.launches().len(), 1, "asking started a worker");
    client.shutdown().unwrap();
}

/// How long a reading waits for a worker that does not answer it.
const IMPATIENT: Duration = Duration::from_millis(300);

#[test]
fn a_reading_in_flight_drops_the_worker_once_it_is_retired() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_SILENT, TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;

    thread::scope(|scope| {
        let pending = scope.spawn(|| client.memory(&context(CALL_BUDGET)));
        wait_for_path(&epoch_marker(&fixture.0, "memory-asked", epoch));
        assert!(!pending.is_finished(), "the worker still holds the reading");

        client.shutdown().expect("the observed worker is reaped");
        let reading = pending.join().expect("the reading returns");
        assert!(reading.machine.value.total.get() > 0);
        assert!(reading.worker.is_none(), "{reading:?}");
    });
}

#[test]
fn a_reading_asked_while_one_is_unanswered_reports_no_count_at_once() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_SILENT, TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;

    let first = client.memory(&context(IMPATIENT));
    let worker = first.worker.expect("a running worker");
    assert!(worker.engine.is_none(), "the worker did not answer");
    wait_for_path(&epoch_marker(&fixture.0, "memory-asked", epoch));

    let started = Instant::now();
    let second = client.memory(&context(PROMPT));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the reading waited for the one that was not answered"
    );
    let worker = second.worker.expect("a running worker");
    assert!(worker.engine.is_none());
    assert!(
        worker.resident.is_some(),
        "the system's reading needs no worker"
    );
    assert!(
        !epoch_marker(&fixture.0, "memory-asked-again", epoch).exists(),
        "a second question went to a worker that holds one"
    );

    // The worker is not at fault for a reading it was not asked in time.
    assert_eq!(parse_date(&client, "after"), "2:after");
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
#[ignore = "waits past the thirty seconds the client once kept a reading for"]
fn a_worker_that_does_not_answer_a_reading_is_not_retired_for_it() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_SILENT, TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    let asked = Instant::now();
    assert!(
        client
            .memory(&context(IMPATIENT))
            .worker
            .expect("a running worker")
            .engine
            .is_none()
    );
    wait_for_path_until(
        &epoch_marker(&fixture.0, "memory-asked", epoch),
        Instant::now() + MARKER_BUDGET,
    );

    thread::sleep(Duration::from_secs(33).saturating_sub(asked.elapsed()));

    assert_eq!(parse_date(&client, "after"), "2:after");
    assert_eq!(
        ready(&client).epoch,
        epoch,
        "the reading retired the worker"
    );
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn a_late_answer_to_a_reading_that_was_given_up_is_dropped() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_SILENT, TimeZonePolicy::Validate);
    let epoch = ready(&client).epoch;
    assert!(
        client
            .memory(&context(IMPATIENT))
            .worker
            .expect("a running worker")
            .engine
            .is_none()
    );
    wait_for_path(&epoch_marker(&fixture.0, "memory-asked", epoch));

    // The worker answers the reading before the question that follows it.
    fs::write(epoch_marker(&fixture.0, "release", epoch), []).unwrap();
    assert_eq!(parse_date(&client, "after"), "2:after");
    assert_eq!(ready(&client).epoch, epoch);

    // The slot is free again and the next reading is not the late one.
    let again = client.memory(&context(IMPATIENT));
    assert!(again.worker.expect("a running worker").engine.is_none());
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
}

#[test]
fn a_reading_does_not_prove_a_replacement() {
    let fixture = Fixture::new();
    let client = fixture.client(MEMORY_BEFORE_REPLACEMENT_EXIT, TimeZonePolicy::Validate);
    let original = ready(&client);
    let first = question_failure(client.parse_date(&context(CALL_BUDGET), "original request"));
    assert_exit(&first, 41, original.epoch);

    let replacement = ready_after_retirement(&client);
    assert_ne!(replacement.epoch, original.epoch);
    let reading = client.memory(&context(PROMPT));
    let engine = reading.worker.expect("a running worker").engine;
    assert_eq!(engine.expect("the replacement answered").value, expected());

    // The replacement has done no work, so it ending at its first question is the end of the
    // automatic replacements: the next call is refused, not given a third worker.
    let second = question_failure(client.parse_date(&context(CALL_BUDGET), "replacement request"));
    assert_exit(&second, 42, replacement.epoch);
    let readiness = client.readiness(&context(CALL_BUDGET));
    assert!(
        readiness.is_err(),
        "the reading made the replacement count as proven"
    );
    assert_eq!(fixture.launches().len(), 2, "a third worker was started");
    client.shutdown().unwrap();
}

fn assert_exit(error: &EngineError, expected: i32, epoch: Epoch) {
    let failure = worker_failure(error);
    assert_eq!(failure.retired_epoch(), Some(epoch));
    let WorkerFailure::Exited { status, .. } = failure.underlying() else {
        panic!("expected worker exit: {error:?}");
    };
    assert_eq!(
        status.as_ref().and_then(process::ExitStatus::code),
        Some(expected)
    );
}
