//! Documents in `SchemaResolution` mode: borrowed gates, terminals, held gates and cooperative
//! stops.

use std::cell::Cell;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerFailure};
use dageist_engine_contract::LiteralValue;
use dageist_engine_contract::polars::{LocalPolarsQuestions, QueryError};
use dageist_engine_contract::wire::{Capability, Epoch, ModelError, RequestId};
use dageist_engine_contract::{
    Dtype, EngineError, Field, Inputs, RequestContext, Scalar, ScalarValue, Schema, TimeZonePolicy,
};

use dageist_engine_contract::{
    AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, InputLiteral, NamedArgument,
    NativeOutcome, RunCause, StepDecision, StepId, StepRows, Value, WalkTurn,
};

use dageist_engine_contract::DocumentDtype;

use crate::scenarios::*;
use crate::support::*;

struct BorrowedSchemaResolutionGate<'a> {
    steps: &'a [StepId; 2],
    calls: &'a [Call; 2],
    schema: &'a Schema,
    request: &'a RequestContext,
    caller: thread::ThreadId,
    visits: Rc<Cell<usize>>,
    scenario: SchemaResolutionFixture,
    /// The policy the worker was launched under, which every walk turn is held to.
    policy: TimeZonePolicy,
}

impl<'doc> DocumentGate<'doc> for BorrowedSchemaResolutionGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        let index = self.visits.get();
        assert_eq!((turn.index, turn.ordinal), (index, index));
        assert_eq!(turn.id, &self.steps[index]);
        assert_eq!(turn.schema, self.schema);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!(turn.questions.time_zone_policy(), self.policy);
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
        if index == 1 && self.scenario == SchemaResolutionFixture::Stop {
            return Ok(StepDecision::Stop);
        }
        Ok(StepDecision::Allow(AllowedStep {
            index,
            ordinal: index,
            id: &self.steps[index],
            call: &self.calls[index],
            methods: &[],
            unjudged: false,
        }))
    }
}

#[test]
fn portable_schema_resolution_uses_the_borrowed_gate_and_exact_parent() {
    verify_document_schema_resolution(SchemaResolutionFixture::Complete);
    verify_document_schema_resolution(SchemaResolutionFixture::Stop);
}

#[test]
fn portable_schema_resolution_checks_terminal_authority() {
    for scenario in [
        SchemaResolutionFixture::BeforeWalk,
        SchemaResolutionFixture::AfterAllow,
        SchemaResolutionFixture::RefusalThenValid,
        SchemaResolutionFixture::AfterEngine,
        SchemaResolutionFixture::Empty,
        SchemaResolutionFixture::Refusal,
        SchemaResolutionFixture::Rejected,
        SchemaResolutionFixture::Deadline,
        SchemaResolutionFixture::EngineDecision,
    ] {
        verify_document_schema_resolution(scenario);
    }
}

#[test]
fn the_client_and_every_walk_turn_report_the_policy_the_worker_was_launched_under() {
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        verify_document_schema_resolution_under(SchemaResolutionFixture::Complete, policy);
        let fixture = Fixture::new();
        let client = fixture.client(SchemaResolutionFixture::Complete.name(), policy);
        assert_eq!(client.time_zone_policy(), policy);
        client.shutdown().unwrap();
    }
}

fn verify_document_schema_resolution(scenario: SchemaResolutionFixture) {
    verify_document_schema_resolution_under(scenario, TimeZonePolicy::Validate);
}

fn verify_document_schema_resolution_under(
    scenario: SchemaResolutionFixture,
    policy: TimeZonePolicy,
) {
    let fixture = Fixture::new();
    let client = fixture.client(scenario.name(), policy);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let source = scan_fixture(&client);
    let source_schema = Schema::try_from_columns(vec![Field::new("a", Dtype::Int64)]).unwrap();
    let steps = [
        StepId::new("head").unwrap(),
        StepId::new("reverse").unwrap(),
    ];
    let calls = [
        Call::from_parts(
            "LazyFrame.head",
            vec![NamedArgument::new("n", Value::Integer(2))],
        ),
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
    let mut gate = BorrowedSchemaResolutionGate {
        steps: &steps,
        calls: &calls,
        schema: &source_schema,
        request: &request,
        caller: thread::current().id(),
        visits: Rc::clone(&visits),
        scenario,
        policy,
    };
    let report = client.execute_document(
        &request,
        &inputs,
        DocumentMode::SchemaResolution {
            source: &source,
            stop: &|| false,
        },
        if scenario == SchemaResolutionFixture::Empty {
            &[]
        } else {
            &steps
        },
        &mut gate,
    );
    let expected_visits = match scenario {
        SchemaResolutionFixture::Complete
        | SchemaResolutionFixture::Stop
        | SchemaResolutionFixture::RefusalThenValid => 2,
        SchemaResolutionFixture::Empty
        | SchemaResolutionFixture::BeforeWalk
        | SchemaResolutionFixture::Rejected
        | SchemaResolutionFixture::Deadline => 0,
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
    if scenario == SchemaResolutionFixture::Deadline {
        assert!(question_failure(report).is_deadline_exceeded());
        wait_for_worker_exit(&fixture, hello.epoch);
        client.shutdown().unwrap();
        assert_eq!(fixture.launches().len(), 1);
        return;
    }

    let output = match (scenario, report) {
        (SchemaResolutionFixture::Rejected, Err(QueryError::Rejected(error))) => {
            assert_eq!(error.to_string(), "fixture plan: rejected source");
            None
        }
        (SchemaResolutionFixture::EngineDecision, Err(QueryError::Engine(error))) => {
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
                SchemaResolutionFixture::Complete => 2,
                SchemaResolutionFixture::Stop | SchemaResolutionFixture::Refusal => 1,
                SchemaResolutionFixture::Empty => 0,
                _ => panic!("unexpected Report for {scenario:?}"),
            };
            assert_eq!(observed.len(), expected_observations);
            for (index, step) in observed.into_iter().enumerate() {
                assert_eq!((step.index, &step.id), (index, &steps[index]));
                assert!(step.expressions.is_empty());
                assert!(matches!(step.rows, StepRows::NotCounted));
                if scenario == SchemaResolutionFixture::Refusal {
                    let NativeOutcome::Refused(refusal) = step.outcome else {
                        panic!("the final native refusal must remain in the report");
                    };
                    assert_eq!(refusal.location().step_id(), Some(&steps[0]));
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
            methods: &[],
            unjudged: false,
        }))
    }
}

#[test]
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
    let call = Call::from_parts(
        "LazyFrame.head",
        vec![NamedArgument::new("n", Value::Integer(2))],
    );
    let source_schema = Schema::try_from_columns(vec![Field::new("amount", Dtype::Int64)]).unwrap();
    let lookup_schema = Schema::try_from_columns(vec![Field::new("code", Dtype::String)]).unwrap();
    let mut inputs = Inputs::new();
    inputs.add_frame("lookup", "Lookup", &lookup).unwrap();

    thread::scope(|scope| {
        let client = &client;
        let _shutdown = ShutdownOnExit(client);
        let held: Vec<_> = (0..7)
            .map(|index| {
                scope.spawn(move || {
                    let string = format!("held-for-child-{index}");
                    let answer = client
                        .parse_date(&context(MARKER_BUDGET * 2), &string)
                        .unwrap();
                    assert_eq!(answer, string);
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
                DocumentMode::SchemaResolution {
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
            panic!("the resumed schema resolution publishes its normal output");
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
            methods: &[],
            unjudged: false,
        }))
    }
}

#[test]
fn cancelling_a_held_document_gate_reaps_the_original_worker() {
    let fixture = Fixture::new();
    let client = fixture.client("frame-document-held-cancellation", TimeZonePolicy::Validate);
    let original = ready(&client).epoch;
    let source = scan_fixture(&client);
    let steps = [StepId::new("head").unwrap()];
    let call = Call::from_parts(
        "LazyFrame.head",
        vec![NamedArgument::new("n", Value::Integer(2))],
    );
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
            assert!(Instant::now() < request.deadline());
            request.cancel();

            let lease = worker_lease(fixture, original);
            let until = Instant::now() + CALL_BUDGET;
            let replacement = loop {
                if lease_is_free(&lease) {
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
            DocumentMode::SchemaResolution {
                source: &source,
                stop: &|| false,
            },
            &steps,
            &mut gate,
        ));
        cancel.join().unwrap();
        assert!(visited.get());
        assert!(error.is_cancelled());
        assert!(Instant::now() < request.deadline());
        let replacement = gate
            .replacement_while_held
            .expect("cancellation must reap the first worker before the editor gate returns");
        assert_eq!(ready(client).epoch, replacement);
        assert_eq!(
            parse_date(client, "fresh after the gate"),
            "1:fresh after the gate"
        );
        assert!(!epoch_marker(&fixture.0, "unexpected-held-gate-action", original).exists());
        assert_eq!(fixture.launches().len(), 2);
        client.shutdown().unwrap();
        wait_for_worker_exit(fixture, replacement);
    });
}

struct CooperativeSchemaResolutionGate<'a> {
    scenario: CooperativeSchemaResolutionFixture,
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    should_stop: Rc<Cell<bool>>,
    seen: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for CooperativeSchemaResolutionGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert_eq!(turn.schema, &cooperative_schema_resolution_source_schema());
        assert!(
            !self.seen.replace(true),
            "the schema resolution runs its gate once"
        );

        match self.scenario {
            CooperativeSchemaResolutionFixture::HeldLookup => assert_eq!(
                turn.input_facts.table_schema("lookup")?,
                Some(cooperative_schema_resolution_lookup_schema()),
                "the already admitted child completes with its original typed value"
            ),
            CooperativeSchemaResolutionFixture::HeldCastLiteral => {
                let dtype = DocumentDtype::new(Dtype::String, TimeZonePolicy::Validate).unwrap();
                let literal = LiteralValue::String(COOPERATIVE_CAST_LITERAL.to_owned());
                let received =
                    turn.questions
                        .engine
                        .cast_literal(turn.questions.request, &literal, &dtype);
                let received = match received {
                    Ok(received) => received,
                    Err(QueryError::Engine(error)) => return Err(error),
                    Err(QueryError::Rejected(error)) => {
                        panic!("the admitted cast literal question was rejected: {error}");
                    }
                };
                assert_eq!(received.dtype(), &Dtype::String);
                assert_eq!(
                    received.value(),
                    &ScalarValue::String(COOPERATIVE_CAST_LITERAL.to_owned())
                );
            }
            CooperativeSchemaResolutionFixture::LateDecision => self.should_stop.set(true),
            CooperativeSchemaResolutionFixture::Engine => {
                return Err(cooperative_schema_resolution_gate_error());
            }
        }

        Ok(StepDecision::Allow(AllowedStep {
            index: 0,
            ordinal: 0,
            id: self.step,
            call: self.call,
            methods: &[],
            unjudged: false,
        }))
    }
}

fn cooperative_schema_resolution_settles(scenario: CooperativeSchemaResolutionFixture) {
    let fixture = Fixture::new();
    let client = fixture.client(scenario.name(), TimeZonePolicy::Validate);
    let hello = ready(&client);
    assert!(hello.welcome.capabilities.contains(&Capability::Documents));
    let source = scan_fixture(&client);
    let steps = [StepId::new("head").unwrap()];
    let call = Call::from_parts(
        "LazyFrame.head",
        vec![NamedArgument::new("n", Value::Integer(2))],
    );
    let held_child = scenario.holds_a_child();
    let lookup =
        (scenario == CooperativeSchemaResolutionFixture::HeldLookup).then(|| scan_fixture(&client));
    let mut inputs = Inputs::new();
    if let Some(lookup) = &lookup {
        inputs.add_frame("lookup", "Lookup", lookup).unwrap();
    }
    let original = context(CALL_BUDGET);
    let should_stop = Rc::new(Cell::new(false));
    let seen = Rc::new(Cell::new(false));
    let child_open = epoch_marker(&fixture.0, "schema-resolution-stop-child-open", hello.epoch);
    let stop_now = epoch_marker(&fixture.0, "schema-resolution-stop-now", hello.epoch);
    let observed_settle = epoch_marker(&fixture.0, "schema-resolution-stop-settled", hello.epoch);

    thread::scope(|scope| {
        let sibling = held_child.then(|| {
            scope.spawn(|| {
                wait_for_path(&child_open);
                client.schema(&context(CALL_BUDGET), &source).unwrap()
            })
        });
        let mut gate = CooperativeSchemaResolutionGate {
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
            DocumentMode::SchemaResolution {
                source: &source,
                stop: &|| should_stop.get() || (held_child && stop_now.is_file()),
            },
            &steps,
            &mut gate,
        );
        assert!(seen.get());
        if scenario == CooperativeSchemaResolutionFixture::Engine {
            let error = question_failure(result);
            assert!(error.is_invalid_request());
            assert_eq!(
                error.to_string(),
                cooperative_schema_resolution_gate_error().to_string()
            );
        } else {
            let result = result.expect("an exact cooperative plan stop returns ordinary None");
            assert!(
                result.is_none(),
                "cooperative stop produces no report or lease"
            );
        }
        assert!(!original.is_cancelled());
        assert!(Instant::now() < original.deadline());
        if let Some(sibling) = sibling {
            assert_eq!(
                sibling.join().unwrap(),
                cooperative_schema_resolution_source_schema()
            );
        }

        assert_eq!(
            client.schema(&context(CALL_BUDGET), &source).unwrap(),
            cooperative_schema_resolution_source_schema(),
            "the pre-existing lease still serves on the settled worker"
        );
        assert!(
            observed_settle.is_file(),
            "the exact plan settlement preceded the follow-up"
        );
        assert_eq!(ready(&client).epoch, hello.epoch);
        client.shutdown().unwrap();
    });
    assert_eq!(fixture.launches().len(), 1);
    wait_for_worker_exit(&fixture, hello.epoch);
}

#[test]
fn a_stopped_schema_resolution_settles_while_its_lookup_is_held() {
    cooperative_schema_resolution_settles(CooperativeSchemaResolutionFixture::HeldLookup);
}

#[test]
fn a_stopped_schema_resolution_settles_while_its_cast_literal_is_held() {
    cooperative_schema_resolution_settles(CooperativeSchemaResolutionFixture::HeldCastLiteral);
}

#[test]
fn a_stopped_schema_resolution_settles_after_a_late_decision() {
    cooperative_schema_resolution_settles(CooperativeSchemaResolutionFixture::LateDecision);
}

#[test]
fn a_stopped_schema_resolution_settles_after_an_engine_failure() {
    cooperative_schema_resolution_settles(CooperativeSchemaResolutionFixture::Engine);
}
