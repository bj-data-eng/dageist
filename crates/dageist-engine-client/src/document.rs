use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::time::Instant;

use dageist_engine_contract::polars::{
    DateReadError, DurationError, DurationUse, LiteralError, MomentDtype, PatternError,
    PolarsQuestions, QueryError, QuestionContext, RangeCount, RangeError, RangeRequest,
};
use dageist_engine_contract::wire::{
    WireContinuation, WireDecision, WireDocumentMode, WireDocumentRequest, WireOperation,
    WireStepId, WireWalkTurn,
};
use dageist_engine_contract::{
    DocumentDtype, DocumentExecution, DocumentGate, DocumentMode, Dtype, EngineError, InputBinding,
    InputFacts, InputLiteral, Inputs, LiteralValue, OperationResult, RequestContext, Scalar,
    Schema, StepDecision, StepId, WalkTurn,
};

use crate::EngineClient;
use crate::failure::{Failure, WorkerFailure};
use crate::inputs::{encode_inputs, prepare_inputs};
use crate::pipes::ReplyScope;
use crate::request::{CallState, DEFAULT_BUDGET, Demand, InputPin, Response, acquire, enqueue};

pub(crate) struct DocumentPort {
    pub(crate) walks: SyncSender<ObservedWalk>,
    pub(crate) decisions: Receiver<Decision>,
}

pub(crate) struct ObservedWalk {
    pub(crate) scope: ReplyScope,
    pub(crate) index: usize,
    pub(crate) ordinal: u64,
    pub(crate) id: StepId,
    pub(crate) schema: Schema,
}

impl ObservedWalk {
    pub(crate) fn decode(scope: ReplyScope, wire: WireWalkTurn) -> Result<Self, WorkerFailure> {
        let index = usize::try_from(wire.index)
            .map_err(|_| WorkerFailure::Unexpected("document step index representable locally"))?;
        Ok(Self {
            scope,
            index,
            ordinal: wire.ordinal,
            id: wire.id.into_model().map_err(WorkerFailure::Model)?,
            schema: wire.schema.into_model().map_err(WorkerFailure::Model)?,
        })
    }
}

pub(crate) struct Decision {
    pub(crate) scope: ReplyScope,
    pub(crate) ordinal: u64,
    pub(crate) body: Result<WireDecision, Failure>,
}

impl Decision {
    pub(crate) fn into_continuation(self) -> Result<WireContinuation, Failure> {
        Ok(WireContinuation {
            remaining_ms: 0,
            ordinal: self.ordinal,
            decision: self.body?,
        })
    }
}

struct CallerPort {
    state: Arc<CallState>,
    decisions: Option<SyncSender<Decision>>,
}

impl CallerPort {
    fn send(&self, decision: Decision) -> Result<(), ()> {
        self.decisions
            .as_ref()
            .expect("the live caller's document port")
            .try_send(decision)
            .map_err(|_| ())?;
        self.state.wake_actor();
        Ok(())
    }
}

impl Drop for CallerPort {
    fn drop(&mut self) {
        drop(self.decisions.take());
        self.state.wake_actor();
    }
}

impl EngineClient {
    /// Executes a document with the editor gate borrowed on the calling thread.
    ///
    /// # Errors
    ///
    /// Returns an input or execution rejection, a caller cancellation or deadline, or a worker
    /// connection failure.
    pub fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        let DocumentMode::Plan { source, stop } = mode else {
            return Err(QueryError::Engine(unsupported(
                "the requested Document mode",
            )));
        };
        if stop() {
            return Ok(None);
        }
        request.check()?;
        let deadline = request
            .deadline()
            .unwrap_or_else(|| Instant::now() + DEFAULT_BUDGET);
        let prepared: OperationResult<_> = (|| {
            Ok((
                self.frames.wire_handle(source)?,
                prepare_inputs(&self.frames, inputs)?,
            ))
        })();
        request.check()?;
        let (handle, bindings) = prepared?;
        let state = Arc::new(CallState::new(deadline));
        let permit = acquire(self, request, &state, None)?
            .expect("a direct Plan has no queued cooperative stop");
        let (bindings, mut pins) = encode_inputs(bindings)
            .map_err(WorkerFailure::Model)
            .map_err(EngineError::from)?;
        pins.push(InputPin::Frame {
            _lease: source.clone(),
        });

        let (walks, incoming) = mpsc::sync_channel(1);
        let (decisions, responses) = mpsc::sync_channel(1);
        let port = CallerPort {
            state: Arc::clone(&state),
            decisions: Some(decisions),
        };
        let demand = Demand::document(
            WireOperation::Document(WireDocumentRequest {
                mode: WireDocumentMode::Plan { source: handle },
                steps: steps.iter().map(WireStepId::from_model).collect(),
                inputs: bindings,
            }),
            pins,
            DocumentPort {
                walks,
                decisions: responses,
            },
        );
        state.check_caller(request).map_err(EngineError::from)?;
        let terminal = enqueue(self, &state, demand, permit).map_err(EngineError::from)?;
        run_gate(request, inputs, &port, incoming, terminal, gate)
    }
}

fn run_gate<'doc>(
    request: &RequestContext,
    inputs: &Inputs,
    caller: &CallerPort,
    walks: Receiver<ObservedWalk>,
    terminal: Receiver<Result<Response, Failure>>,
    gate: &mut dyn DocumentGate<'doc>,
) -> OperationResult<Option<DocumentExecution>> {
    let facts = PlanFacts(inputs);
    let questions = QuestionContext::new(&NoPlanQuestions, request);
    loop {
        caller
            .state
            .check_caller(request)
            .map_err(EngineError::from)?;
        match terminal.try_recv() {
            Ok(response) => return terminal_document(request, &caller.state, response),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(QueryError::Engine(WorkerFailure::Shutdown.into()));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        match walks.recv_timeout(caller.state.wait_interval()) {
            Ok(walk) => {
                caller
                    .state
                    .check_caller(request)
                    .map_err(EngineError::from)?;
                let decision = gate.decide(WalkTurn {
                    index: walk.index,
                    id: &walk.id,
                    ordinal: walk.index,
                    schema: &walk.schema,
                    input_facts: &facts,
                    questions,
                });
                caller
                    .state
                    .check_caller(request)
                    .map_err(EngineError::from)?;
                let decision = match decision {
                    Ok(StepDecision::Allow(step))
                        if step.index != walk.index
                            || step.ordinal != walk.index
                            || *step.id != walk.id =>
                    {
                        Err(EngineError::request(
                            "executing the document",
                            "allowed calls do not match the walk turn",
                        ))
                    }
                    other => other,
                };
                let body = WireDecision::from_model(&decision)
                    .map_err(|error| WorkerFailure::Model(error).into());
                if caller
                    .send(Decision {
                        scope: walk.scope,
                        ordinal: walk.ordinal,
                        body,
                    })
                    .is_err()
                {
                    // The actor owns the terminal cause if it closed the turn meanwhile.
                    return wait_document(request, &caller.state, &terminal);
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                return wait_document(request, &caller.state, &terminal);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn wait_document(
    request: &RequestContext,
    state: &CallState,
    terminal: &Receiver<Result<Response, Failure>>,
) -> OperationResult<Option<DocumentExecution>> {
    loop {
        state.check_caller(request).map_err(EngineError::from)?;
        match terminal.recv_timeout(state.wait_interval()) {
            Ok(response) => return terminal_document(request, state, response),
            Err(RecvTimeoutError::Disconnected) => {
                return Err(QueryError::Engine(WorkerFailure::Shutdown.into()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn terminal_document(
    request: &RequestContext,
    state: &CallState,
    response: Result<Response, Failure>,
) -> OperationResult<Option<DocumentExecution>> {
    state.check_caller(request).map_err(EngineError::from)?;
    match response.map_err(EngineError::from)? {
        Response::Document(result) => result,
        _ => Err(QueryError::Engine(
            WorkerFailure::Unexpected("reply for the document plan").into(),
        )),
    }
}

fn unsupported(feature: &'static str) -> EngineError {
    EngineError::request(
        "executing the document",
        format!("{feature} is unavailable"),
    )
}

struct PlanFacts<'a>(&'a Inputs);

impl InputFacts for PlanFacts<'_> {
    fn literal(&self, name: &str) -> Option<InputLiteral<'_>> {
        self.0.literal_fact(name)
    }

    fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError> {
        if matches!(self.0.get(name), Some(InputBinding::Table(_))) {
            return Err(unsupported("a document table schema question"));
        }
        Ok(None)
    }
}

struct NoPlanQuestions;

fn no_question<T, E>(request: &RequestContext) -> Result<T, QueryError<E>> {
    request.check()?;
    Err(unsupported("a document engine question").into())
}

impl PolarsQuestions for NoPlanQuestions {
    fn literal_dtype(
        &self,
        request: &RequestContext,
        _: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        no_question(request)
    }

    fn typed_literal(
        &self,
        request: &RequestContext,
        _: &LiteralValue,
        _: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        no_question(request)
    }

    fn read_date(
        &self,
        request: &RequestContext,
        _: &str,
    ) -> Result<String, QueryError<DateReadError>> {
        no_question(request)
    }

    fn check_pattern(
        &self,
        request: &RequestContext,
        _: &str,
    ) -> Result<(), QueryError<PatternError>> {
        no_question(request)
    }

    fn pattern_groups(
        &self,
        request: &RequestContext,
        _: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        no_question(request)
    }

    fn check_duration(
        &self,
        request: &RequestContext,
        _: &str,
        _: DurationUse,
        _: &MomentDtype,
    ) -> Result<(), QueryError<DurationError>> {
        no_question(request)
    }

    fn range_count(
        &self,
        request: &RequestContext,
        _: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        no_question(request)
    }
}
