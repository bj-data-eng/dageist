use super::{ErrorKind, ErrorView};

/// The kind that follows `kind` in the list the view's contract gives, or `None` after the
/// last. A list cannot be checked against the enum it lists, which Rust does not let a
/// program enumerate, so this names every variant: adding one does not compile until it has
/// a place here, and the test below walks the chain and expects it to be `ErrorKind::ALL`.
/// The walk reaches only the kinds linked from the first, so add a new kind inside or at the
/// end of the chain.
const fn next_kind(kind: ErrorKind) -> Option<ErrorKind> {
    match kind {
        ErrorKind::NoSuchStep => Some(ErrorKind::NotRun),
        ErrorKind::NotRun => Some(ErrorKind::Refused),
        ErrorKind::Refused => Some(ErrorKind::Limit),
        ErrorKind::Limit => Some(ErrorKind::Stale),
        ErrorKind::Stale => Some(ErrorKind::UnknownName),
        ErrorKind::UnknownName => Some(ErrorKind::Failed),
        ErrorKind::Failed => Some(ErrorKind::EngineStopped),
        ErrorKind::EngineStopped => Some(ErrorKind::EngineOutOfMemory),
        ErrorKind::EngineOutOfMemory => Some(ErrorKind::EnginePanicked),
        ErrorKind::EnginePanicked => Some(ErrorKind::EngineUnavailable),
        ErrorKind::EngineUnavailable => None,
    }
}

#[test]
fn an_ended_engine_and_an_engine_that_cannot_start_have_their_own_error_kinds() {
    use dageist_engine_client::WorkerFailure;
    use dageist_engine_contract::polars::QueryError;
    use dageist_engine_contract::{EngineError, StaleHandle};

    for error in [
        EngineError::from(WorkerFailure::Exited {
            status: None,
            stderr: Vec::new(),
        }),
        EngineError::from(WorkerFailure::GenerationRetired),
        EngineError::from(WorkerFailure::ReleaseDeadline),
        EngineError::stale_handle("engine handle", StaleHandle::Frame),
    ] {
        let view = ErrorView::from(&error);
        assert_eq!(view.kind, ErrorKind::EngineStopped);
        assert_eq!(view.message, error.to_string());
        assert_eq!(
            ErrorView::from(QueryError::Rejected(error)).kind,
            ErrorKind::Failed
        );
    }

    let ran_out = EngineError::out_of_memory("engine subprocess", WorkerFailure::GenerationRetired);
    let view = ErrorView::from(&ran_out);
    assert_eq!(view.kind, ErrorKind::EngineOutOfMemory);
    assert_eq!(view.message, ran_out.to_string());
    assert_eq!(
        serde_json::to_value(&view).unwrap()["kind"],
        "engineOutOfMemory"
    );

    for error in [
        EngineError::from(WorkerFailure::Compatibility),
        EngineError::from(WorkerFailure::QuestionsUnavailable),
        EngineError::unavailable("engine subprocess", WorkerFailure::TablesUnavailable),
    ] {
        let view = ErrorView::from(&error);
        assert_eq!(view.kind, ErrorKind::EngineUnavailable);
        assert_eq!(view.message, error.to_string());
    }

    for error in [
        EngineError::cancelled("engine request"),
        EngineError::deadline_exceeded("engine request"),
        EngineError::request("engine handle", "no such table"),
        EngineError::from(WorkerFailure::Unexpected("a reply")),
    ] {
        let view = ErrorView::from(&error);
        assert_eq!(view.kind, ErrorKind::Failed);
        assert_eq!(view.message, error.to_string());
    }
}

#[test]
fn a_panic_of_polars_has_its_own_error_kind_and_carries_what_polars_said() {
    use dageist_editor::document::RunError;
    use dageist_engine_contract::{EngineError, PolarsPanic};

    let panicked = || {
        EngineError::panicked(PolarsPanic::new(
            "cannot get ref Float64 from Boolean",
            Some("vendor/polars/crates/polars-core/src/series/mod.rs:10:5"),
        ))
    };
    let view = ErrorView::from(&panicked());
    assert_eq!(
        serde_json::to_value(&view).unwrap()["kind"],
        "enginePanicked"
    );
    assert!(view.message.contains("Polars panicked"), "{}", view.message);
    assert!(
        view.message.contains("cannot get ref Float64 from Boolean"),
        "{}",
        view.message
    );
    let run = ErrorView::from(RunError::Engine(panicked()));
    assert_eq!(
        serde_json::to_value(&run).unwrap()["kind"],
        "enginePanicked"
    );
}

#[test]
fn a_refusal_past_an_engine_limit_has_the_limit_kind_however_it_arrives() {
    use dageist_engine_contract::limits;
    use dageist_engine_contract::polars::QueryError;

    let refusal = limits::check_block_rows(limits::MAX_BLOCK_ROWS + 1).unwrap_err();
    let message = "a block holds at most 10000 rows";
    for view in [
        ErrorView::from(&refusal),
        ErrorView::from(refusal),
        ErrorView::from(QueryError::Rejected(
            limits::check_block_rows(limits::MAX_BLOCK_ROWS + 1).unwrap_err(),
        )),
    ] {
        assert_eq!(view, ErrorView::of(ErrorKind::Limit, message));
    }
}

#[test]
fn the_list_of_error_kinds_is_every_kind_in_order() {
    let mut walked = vec![ErrorKind::NoSuchStep];
    while let Some(following) = next_kind(walked[walked.len() - 1]) {
        // More than the list has, so a chain that loops fails and does not hang.
        assert!(walked.len() < 64, "the chain does not end");
        walked.push(following);
    }
    assert_eq!(walked, ErrorKind::ALL);
}
