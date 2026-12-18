//! Working documents and the mode each one keeps.

use std::cell::Cell;
use std::rc::Rc;
use std::thread;
use std::time::Instant;

use dageist_engine_contract::{
    AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, EngineError, Inputs,
    NativeOutcome, RequestContext, RunCause, StepDecision, StepId, StepRows, TimeZonePolicy,
    WalkTurn,
};

use crate::scenarios::*;
use crate::support::*;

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
            methods: &[],
            unjudged: false,
        }))
    }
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
    let (steps, calls) = case.steps_and_calls();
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
                    assert_eq!(changes[0].name(), "timestamp");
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
            assert_eq!(refusal.location(), expected.location());
            assert!(matches!(refusal.cause(), RunCause::SchemaResolution(_)));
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
    assert!(Instant::now() < request.deadline());
    assert_eq!(ready(&client).epoch, epoch);
    client.shutdown().unwrap();
    assert_eq!(fixture.launches().len(), 1);
}

#[test]
fn a_counted_zero_working_document_preserves_its_mode() {
    a_working_document_preserves_its_mode(WorkingDocumentFixture::CountedZero);
}

#[test]
fn a_counted_failure_working_document_preserves_its_mode() {
    a_working_document_preserves_its_mode(WorkingDocumentFixture::CountedFailure);
}

#[test]
fn a_preview_prefix_working_document_preserves_its_mode() {
    a_working_document_preserves_its_mode(WorkingDocumentFixture::PreviewPrefix);
}

#[test]
fn a_preview_refusal_working_document_preserves_its_mode() {
    a_working_document_preserves_its_mode(WorkingDocumentFixture::PreviewRefusal);
}

#[test]
fn a_preview_stop_working_document_preserves_its_mode() {
    a_working_document_preserves_its_mode(WorkingDocumentFixture::PreviewStop);
}
