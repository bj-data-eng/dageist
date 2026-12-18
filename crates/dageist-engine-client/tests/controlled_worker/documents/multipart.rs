//! Document walks, decisions and lookups whose messages the client sends and receives in parts.

use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_client::{ProtocolViolation, WorkerFailure};
use dageist_engine_contract::LiteralValue;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{Capability, Epoch, FrameKind, RequestId};
use dageist_engine_contract::{
    Dtype, EngineError, Field, Inputs, RequestContext, ScalarValue, Schema, TimeZonePolicy,
};

use dageist_engine_contract::{
    AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, Location, NamedArgument,
    NativeOutcome, StepDecision, StepId, StepRows, Value, WalkTurn,
};

use dageist_engine_contract::{Resolution, Segment};

use dageist_engine_contract::DocumentDtype;

use crate::scenarios::*;
use crate::support::*;

fn assert_multipart_walk_column(field: &Field) {
    assert_eq!(field.dtype(), &Dtype::Int64);
    let prefix = field
        .name()
        .strip_suffix(MULTIPART_WALK_COLUMN_TAIL)
        .expect("the large field retains its authenticated final bytes");
    assert_eq!(prefix.len(), multipart_walk_column_prefix_len());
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
        let [field] = turn.schema.columns() else {
            panic!("expected one large-schema field");
        };
        assert_multipart_walk_column(field);
        assert!(!self.visited.replace(true));

        // A small typed terminal isolates peer-to-client Walk reassembly from
        // the separately owned streamed Document report support.
        Err(EngineError::request(
            "multipart Walk fixture",
            "schema reached the borrowed gate",
        ))
    }
}

#[test]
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
                if lease_is_free(&lease) {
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
            DocumentMode::SchemaResolution {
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
        parse_date(&client, "ordinary request after multipart Walk"),
        "3:ordinary request after multipart Walk"
    );
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
}

#[test]
fn a_stopped_schema_resolution_drains_its_multipart_walk() {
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
            DocumentMode::SchemaResolution {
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
        .expect("the announced Walk drains under the original schema resolution's Stop");
    assert!(result.is_none() && !visited.get());
    assert!(released.is_file());
    assert!(Instant::now() < request.deadline());
    assert_eq!(
        parse_date(&client, "ordinary request after multipart Walk"),
        "3:ordinary request after multipart Walk"
    );
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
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
            let [wide, amount] = turn.schema.columns() else {
                panic!("the source Walk has its two fields, in order");
            };
            assert_multipart_walk_column(wide);
            assert_eq!(amount, &self.narrow.columns()[0]);
        } else {
            assert_eq!(turn.schema, self.narrow);
        }
        self.visited.set(index + 1);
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
    let calls = multipart_terminal_schema_resolution_calls();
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
                if lease_is_free(&lease) {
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
            DocumentMode::SchemaResolution {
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
        panic!("the complete schema resolution returns its ordered report and Frame grant");
    };
    let [wide, amount] = reported.columns() else {
        panic!("the report retains the complete original schema");
    };
    assert_multipart_walk_column(wide);
    assert_eq!(amount, &narrow.columns()[0]);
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
        column.location(),
        &Location::of_step(0, Some(steps[0].clone()))
            .then(Segment::Parameter("exprs".to_owned()))
            .then(Segment::Item(0)),
    );
    assert!(matches!(column.root(), Resolution::Dtype(Dtype::Int64)));
    assert!(column.methods().is_empty() && second.expressions.is_empty());
    assert_eq!(
        client.schema(&context(CALL_BUDGET), &output).unwrap(),
        narrow
    );
    assert_eq!(ready(&client).epoch, epoch);
    assert_eq!(fixture.launches().len(), 1);
    client.shutdown().unwrap();
    wait_for_worker_exit(&fixture, epoch);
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
        let [field] = turn.schema.columns() else {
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
            methods: &[],
            unjudged: false,
        }))
    }
}

#[test]
fn a_multipart_decide_sends_the_full_authored_utf8_selection() {
    check_multipart_decide(MultipartDecideFixture::Report);
}

#[test]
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
        DocumentMode::SchemaResolution {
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
        assert!(Instant::now() < request.deadline());
        if case == MultipartDecideFixture::Deadline {
            assert!(error.is_deadline_exceeded());
        } else {
            let failure = worker_failure(&error);
            assert_eq!(failure.correlation(), Some((epoch, RequestId::new(2))));
            assert!(matches!(
                failure.underlying(),
                WorkerFailure::Protocol(ProtocolViolation::ExpiryForUnwrittenStream)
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
    }) = result
        .expect("the peer reads the full multipart Decide and completes this schema resolution")
    else {
        panic!("expected the complete schema resolution with its output Frame");
    };
    let [original] = actual.columns() else {
        panic!("the terminal preserves the original field");
    };
    assert_eq!(original.dtype(), &Dtype::Int64);
    assert!(original.name().as_bytes() == name.as_bytes());
    let [step] = observed.as_slice() else {
        panic!("the report contains the one authored admission");
    };
    assert_eq!((step.index, &step.id), (0, &steps[0]));
    assert!(matches!(step.rows, StepRows::NotCounted));
    let narrow = Schema::try_from_columns(vec![Field::new("kept", Dtype::Int64)]).unwrap();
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
        let [field] = lookup.columns() else {
            panic!("expected the large lookup field");
        };
        assert_multipart_walk_column(field);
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
            methods: &[],
            unjudged: false,
        }))
    }
}

#[test]
fn a_multipart_named_lookup_returns_to_the_original_schema_resolution_gate() {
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
    let call = Call::from_parts(
        "LazyFrame.head",
        vec![NamedArgument::new("n", Value::Integer(2))],
    );
    let request = context(MARKER_BUDGET * 2);
    let visited = Rc::new(Cell::new(false));

    let result = thread::scope(|scope| {
        let fixture = &fixture;
        let send_last = scope.spawn(move || {
            let held = epoch_marker(&fixture.0, "lookup-held-last", epoch);
            let lease = worker_lease(fixture, epoch);
            let deadline = Instant::now() + MARKER_BUDGET;
            while !held.exists() {
                if lease_is_free(&lease) {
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
            DocumentMode::SchemaResolution {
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
    }) = result
        .expect("the borrowed gate finishes its schema resolution after the complete child reply")
    else {
        panic!("expected the exact schema resolution report and output");
    };
    let narrow = amount_schema();
    assert_eq!(original, narrow);
    let [step] = observed.as_slice() else {
        panic!("the source schema resolution has one admitted step");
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

struct MultipartCastLiteralGate<'a> {
    caller: thread::ThreadId,
    request: &'a RequestContext,
    step: &'a StepId,
    call: &'a Call,
    literal: &'a LiteralValue,
    queried: Rc<Cell<bool>>,
}

impl<'doc> DocumentGate<'doc> for MultipartCastLiteralGate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        assert_eq!(thread::current().id(), self.caller);
        assert!(std::ptr::eq(turn.questions.request, self.request));
        assert_eq!((turn.index, turn.ordinal, turn.id), (0, 0, self.step));
        assert_eq!(turn.schema, &amount_schema());
        let lookup = turn
            .input_facts
            .table_schema("lookup")?
            .expect("the named lookup is available");
        assert_eq!(lookup, cast_literal_lookup_schema());
        let dtype = DocumentDtype::new(
            lookup
                .get("category")
                .expect("the lookup's string column")
                .clone(),
            TimeZonePolicy::Validate,
        )
        .unwrap();
        assert!(!self.queried.replace(true));
        let result = turn
            .questions
            .engine
            .cast_literal(turn.questions.request, self.literal, &dtype)
            .map_err(|error| match error {
                QueryError::Engine(error) => error,
                QueryError::Rejected(error) => {
                    EngineError::request("cast literal fixture", error.to_string())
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
            methods: &[],
            unjudged: false,
        }))
    }
}

#[test]
fn a_hosted_cast_literal_round_trips_its_oversized_value() {
    check_multipart_cast_literal(MultipartCastLiteralFixture::Report);
}

#[test]
fn an_expiry_must_match_the_active_multipart_child() {
    check_multipart_cast_literal(MultipartCastLiteralFixture::Deadline);
    check_multipart_cast_literal(MultipartCastLiteralFixture::WrongStream);
}

fn check_multipart_cast_literal(case: MultipartCastLiteralFixture) {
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
    let call = Call::from_parts(
        "LazyFrame.head",
        vec![NamedArgument::new("n", Value::Integer(2))],
    );
    let request = context(MARKER_BUDGET * 2);
    let literal = oversized_cast_literal();
    let queried = Rc::new(Cell::new(false));

    let result = client.execute_document(
        &request,
        &inputs,
        DocumentMode::SchemaResolution {
            source: &source,
            stop: &|| false,
        },
        &steps,
        &mut MultipartCastLiteralGate {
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
        "the real gate reaches its cast literal after the named Schema"
    );
    if case != MultipartCastLiteralFixture::Report {
        let error = question_failure(result);
        assert!(epoch_marker(&fixture.0, "multipart-child-body-started", epoch).exists());
        assert!(Instant::now() < request.deadline());
        if case == MultipartCastLiteralFixture::Deadline {
            assert!(error.is_deadline_exceeded());
        } else {
            let failure = worker_failure(&error);
            assert_eq!(failure.correlation(), Some((epoch, RequestId::new(5))));
            assert!(matches!(
                failure.underlying(),
                WorkerFailure::Protocol(ProtocolViolation::ExpiryForUnwrittenStream)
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
    }) = result
        .expect("the oversized child request and result complete the ordinary schema resolution")
    else {
        panic!("expected the ordinary schema resolution report and Frame");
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
