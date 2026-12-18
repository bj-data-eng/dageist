//! How the client ends a worker for a panic of Polars, an abort or a hang: each is a typed failure
//! of the call that set it off, the next request is answered by the next worker, and a call that
//! failed is asked again only when its caller asks again. A panic is the one that leaves the calls
//! beside it unfailed: it is answered, so what ran beside it is asked of the next worker.

use std::fs;
use std::thread;
use std::time::Duration;

use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::polars::LocalPolarsQuestions as _;
use dageist_engine_contract::wire::Epoch;

use crate::scenarios::*;
use crate::support::{
    Fixture, check_replacement, context, parse_date, question_failure, ready,
    ready_after_retirement, worker_failure,
};

/// What a generation of the worker was asked, in the order it was asked.
fn asked(fixture: &Fixture, epoch: Epoch) -> Vec<String> {
    fs::read_to_string(epoch_marker(&fixture.0, "questions", epoch))
        .map(|lines| lines.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

#[test]
fn a_panic_of_polars_fails_its_question_and_the_question_beside_it_is_asked_of_the_next_worker() {
    let fixture = Fixture::new();
    let client = fixture.client(PANIC_BESIDE_QUESTION, TimeZonePolicy::Validate);
    let original = ready(&client);

    thread::scope(|scope| {
        let beside = scope.spawn(|| client.parse_date(&context(CALL_BUDGET), "beside"));
        fixture.wait_for_request(original.epoch);
        let error = question_failure(client.parse_date(&context(CALL_BUDGET), PANIC_QUESTION));
        assert!(error.is_panicked(), "the failure is a panic: {error:?}");
        assert!(!error.is_worth_asking_again());
        let said = error.to_string();
        assert!(said.contains("Polars panicked"), "{said}");
        assert!(said.contains(PANIC_MESSAGE), "{said}");
        assert!(said.contains(PANIC_LOCATION), "{said}");
        assert_eq!(
            beside
                .join()
                .unwrap()
                .expect("the question beside the panic is answered"),
            "1:beside",
            "the next worker is asked it first"
        );
    });

    let launches = fixture.launches();
    assert_eq!(launches.len(), 2);
    let replacement = ready_after_retirement(&client);
    assert_eq!(replacement.epoch, launches[1].epoch);
    assert_ne!(replacement.epoch, original.epoch);
    assert_eq!(
        asked(&fixture, original.epoch),
        ["beside", PANIC_QUESTION],
        "the first worker was asked both"
    );
    assert_eq!(
        asked(&fixture, replacement.epoch),
        ["beside"],
        "the question that panicked is not asked of the next worker by the client"
    );

    assert_eq!(
        parse_date(&client, PANIC_QUESTION),
        "2:the question that panics",
        "its caller asks it again, and the next worker answers"
    );
    assert_eq!(
        asked(&fixture, replacement.epoch),
        ["beside", PANIC_QUESTION]
    );
    client.shutdown().unwrap();
}

#[test]
fn a_worker_that_aborts_ends_as_a_typed_failure_and_the_next_request_is_answered() {
    let fixture = Fixture::new();
    let client = fixture.client("abort", TimeZonePolicy::Validate);
    let original = ready(&client);

    let error = question_failure(client.parse_date(&context(CALL_BUDGET), "aborts"));
    assert!(error.is_engine_ended(), "{error:?}");
    assert!(!error.is_panicked());
    let failure = worker_failure(&error);
    assert_eq!(failure.retired_epoch(), Some(original.epoch));
    let WorkerFailure::Exited { status, .. } = failure.underlying() else {
        panic!("expected the end of the worker: {error:?}");
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            status.as_ref().and_then(ExitStatusExt::signal),
            Some(6),
            "the worker was ended by SIGABRT"
        );
    }
    #[cfg(not(unix))]
    assert!(status.is_some_and(|status| !status.success()));

    // The next request is answered first by the next worker: the question that aborted was not
    // asked of it again.
    check_replacement(&fixture, &client, original.epoch);
}

#[test]
fn a_worker_that_does_not_answer_ends_as_a_typed_deadline_and_the_next_request_is_answered() {
    let fixture = Fixture::new();
    let client = fixture.client("stall", TimeZonePolicy::Validate);
    let original = ready(&client);

    let error = question_failure(
        client.parse_date(&context(Duration::from_millis(300)), "does not answer"),
    );
    assert!(error.is_deadline_exceeded(), "{error:?}");
    assert!(!error.is_panicked());

    check_replacement(&fixture, &client, original.epoch);
}
