use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};

use dageist_engine_contract::polars::{QueryError, QuestionContext};
use dageist_engine_contract::wire::{
    ModelError, WireDecision, WireDocumentMode, WireDocumentRequest, WireHandle, WireOperation,
    WireQuery, WireStepId, WireWalkTurn,
};
use dageist_engine_contract::{
    CancelHook, DocumentExecution, DocumentGate, DocumentMode, EngineError, InputBinding,
    InputFacts, InputLiteral, Inputs, OperationResult, RequestContext, Schema, StepDecision,
    StepId, TimeZonePolicy, WalkTurn,
};

use crate::EngineClient;
use crate::failure::{Failure, WorkerFailure};
use crate::frames::FrameLeases;
use crate::inputs::{encode_inputs, prepare_inputs};
use crate::pipes::ReplyScope;
use crate::questions::{Answer, question_answer};
use crate::reply::{Reply, reply_channel};
use crate::request::{CallState, Demand, InputPin, Response, acquire, enqueue};

pub(crate) struct DocumentPort {
    pub(crate) walks: Reply<ObservedWalk>,
    pub(crate) actions: Receiver<DocumentAction>,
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

pub(crate) struct DocumentAction {
    pub(crate) scope: ReplyScope,
    pub(crate) ordinal: u64,
    pub(crate) action: TurnAction,
}

pub(crate) enum TurnAction {
    Decide(Result<WireDecision, Failure>),
    Child(ChildRequest),
}

pub(crate) struct ChildRequest {
    pub(crate) operation: ChildOperation,
    pub(crate) reply: Reply<Result<Response, EngineError>>,
}

pub(crate) enum ChildOperation {
    Schema { name: String, frame: WireHandle },
    Question(WireQuery),
}

struct CallerPort<'a> {
    /// The policy the worker runs under, which the walks of this document are held to.
    policy: TimeZonePolicy,
    state: Arc<CallState>,
    actions: Option<SyncSender<DocumentAction>>,
    stop: Option<&'a dyn Fn() -> bool>,
}

impl CallerPort<'_> {
    fn observe(&self, request: &RequestContext) -> Result<(), Failure> {
        self.state.observe_caller(request, self.stop)
    }

    /// Parks until an answer, a walk, the end of a channel or the cancellation wakes the caller.
    ///
    /// Only a stop predicate, which is an opaque function of the caller, is looked at again.
    fn wait(&self) {
        self.state.wait(self.stop.is_some());
    }

    fn send(&self, action: DocumentAction) -> Result<(), ()> {
        self.actions
            .as_ref()
            .expect("the live caller's document port")
            .try_send(action)
            .map_err(|_| ())?;
        self.state.wake_actor();
        Ok(())
    }
}

impl Drop for CallerPort<'_> {
    fn drop(&mut self) {
        drop(self.actions.take());
        self.state.wake_actor();
    }
}

impl EngineClient {
    /// Executes a document on a worker that advertises `Documents`.
    ///
    /// Returns `Ok(None)` if the Plan stops cooperatively.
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
        let stop = match &mode {
            DocumentMode::Plan { stop, .. } => Some(*stop),
            _ => None,
        };
        if stop.is_some_and(|stop| stop()) {
            return Ok(None);
        }
        request.check()?;
        let deadline = request.deadline();
        let prepared: OperationResult<_> = (|| {
            let (mode, source_pin) = self.prepare_document_source(&mode)?;
            Ok((mode, source_pin, prepare_inputs(&self.frames, inputs)?))
        })();
        request.check()?;
        let (mode, source_pin, bindings) = prepared?;
        let state = Arc::new(CallState::document(
            deadline,
            request.cancellation_observer(),
        ));
        let _cancellation = latch_on_cancel(request, &state);
        let Some(permit) = acquire(self, request, &state, stop)? else {
            return Ok(None);
        };
        let (bindings, mut pins) = encode_inputs(bindings)
            .map_err(WorkerFailure::Model)
            .map_err(EngineError::from)?;
        pins.push(source_pin);

        let (walks, incoming) = reply_channel();
        let (actions, responses) = mpsc::sync_channel(1);
        let caller = CallerPort {
            policy: self.time_zone_policy,
            state: Arc::clone(&state),
            actions: Some(actions),
            stop,
        };
        let demand = Demand::document(
            WireOperation::Document(WireDocumentRequest {
                mode,
                steps: steps.iter().map(WireStepId::from_model).collect(),
                inputs: bindings,
            }),
            pins,
            DocumentPort {
                walks,
                actions: responses,
            },
        );
        caller.observe(request).map_err(EngineError::from)?;
        if state.stopped_before_write() {
            return Ok(None);
        }
        let terminal = enqueue(self, &state, demand, permit).map_err(EngineError::from)?;
        run_gate(
            request,
            inputs,
            &self.frames,
            &caller,
            incoming,
            terminal,
            gate,
        )
    }

    fn prepare_document_source(
        &self,
        mode: &DocumentMode<'_>,
    ) -> OperationResult<(WireDocumentMode, InputPin)> {
        let (source, preview_limit) = match mode {
            DocumentMode::Plan { source, .. } => {
                return Ok((
                    WireDocumentMode::Plan {
                        source: self.frames.wire_handle(source)?,
                    },
                    InputPin::Frame {
                        _lease: (*source).clone(),
                    },
                ));
            }
            DocumentMode::Counted(source) => (source, None),
            DocumentMode::Preview { source, limit } => (source, Some(limit)),
        };
        let handle = self.frames.rows_handle(source)?;
        let prepared = match preview_limit {
            None => WireDocumentMode::Counted { source: handle },
            Some(limit) => WireDocumentMode::Preview {
                source: handle,
                limit: u64::try_from(*limit).map_err(|_| {
                    EngineError::request(
                        "executing the document",
                        "preview limit exceeds wire size",
                    )
                })?,
            },
        };
        Ok((
            prepared,
            InputPin::WorkingRows {
                _lease: (*source).clone(),
            },
        ))
    }
}

/// Latches the cancellation of the request into the call and wakes its caller, while the guard
/// is held, so that neither the actor nor the caller has to look at the request again and again.
fn latch_on_cancel(request: &RequestContext, state: &Arc<CallState>) -> CancelHook {
    let call = Arc::downgrade(state);
    let waiter = std::thread::current();
    request.cancellation_observer().on_cancel(move || {
        if let Some(call) = call.upgrade() {
            call.observe_cancellation();
        }
        waiter.unpark();
    })
}

fn run_gate<'doc>(
    request: &RequestContext,
    inputs: &Inputs,
    frames: &FrameLeases,
    caller: &CallerPort<'_>,
    walks: Receiver<ObservedWalk>,
    terminal: Receiver<Result<Response, Failure>>,
    gate: &mut dyn DocumentGate<'doc>,
) -> OperationResult<Option<DocumentExecution>> {
    loop {
        caller.observe(request).map_err(EngineError::from)?;
        if caller.state.stopped_before_write() {
            return Ok(None);
        }
        match terminal.try_recv() {
            Ok(response) => return terminal_document(request, &caller.state, response),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(QueryError::Engine(WorkerFailure::Shutdown.into()));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        match walks.try_recv() {
            Ok(walk) => {
                caller.observe(request).map_err(EngineError::from)?;
                if caller.state.stop_requested() {
                    continue;
                }
                let turn = HostedTurn {
                    caller,
                    request,
                    scope: walk.scope,
                    ordinal: walk.ordinal,
                };
                let facts = PlanFacts {
                    inputs,
                    frames,
                    turn: &turn,
                };
                let questions = QuestionContext::new(&turn, request);
                let decision = gate.decide(WalkTurn {
                    index: walk.index,
                    id: &walk.id,
                    ordinal: walk.index,
                    schema: &walk.schema,
                    input_facts: &facts,
                    questions,
                });
                caller.observe(request).map_err(EngineError::from)?;
                if caller.state.stop_requested() {
                    continue;
                }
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
                caller.observe(request).map_err(EngineError::from)?;
                if caller.state.stop_requested() {
                    continue;
                }
                if caller
                    .send(DocumentAction {
                        scope: walk.scope,
                        ordinal: walk.ordinal,
                        action: TurnAction::Decide(body),
                    })
                    .is_err()
                {
                    // The actor owns the terminal cause if it closed the turn meanwhile.
                    return wait_document(request, caller, &terminal);
                }
            }
            Err(TryRecvError::Disconnected) => {
                return wait_document(request, caller, &terminal);
            }
            Err(TryRecvError::Empty) => caller.wait(),
        }
    }
}

fn wait_document(
    request: &RequestContext,
    caller: &CallerPort<'_>,
    terminal: &Receiver<Result<Response, Failure>>,
) -> OperationResult<Option<DocumentExecution>> {
    loop {
        caller.observe(request).map_err(EngineError::from)?;
        match terminal.try_recv() {
            Ok(response) => return terminal_document(request, &caller.state, response),
            Err(TryRecvError::Disconnected) => {
                return Err(QueryError::Engine(WorkerFailure::Shutdown.into()));
            }
            Err(TryRecvError::Empty) => caller.wait(),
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

pub(crate) fn stopped_plan_child() -> EngineError {
    EngineError::request("executing the document", "the plan was stopped")
}

struct PlanFacts<'a> {
    inputs: &'a Inputs,
    frames: &'a FrameLeases,
    turn: &'a HostedTurn<'a>,
}

impl InputFacts for PlanFacts<'_> {
    fn literal(&self, name: &str) -> Option<InputLiteral<'_>> {
        self.inputs.literal_fact(name)
    }

    fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError> {
        let Some(InputBinding::Table(frame)) = self.inputs.get(name) else {
            return Ok(None);
        };
        self.turn.request.check()?;
        let frame = self.frames.wire_handle(frame);
        self.turn.request.check()?;
        let frame = match frame {
            Ok(frame) => frame,
            Err(QueryError::Rejected(_)) => return Ok(None),
            Err(QueryError::Engine(error)) => return Err(error),
        };
        match self.turn.child(
            self.turn.request,
            ChildOperation::Schema {
                name: name.to_owned(),
                frame,
            },
        )? {
            Response::Schema(Ok(schema)) => Ok(Some(schema)),
            Response::Schema(Err(QueryError::Rejected(_))) => Ok(None),
            Response::Schema(Err(QueryError::Engine(error))) => Err(error),
            _ => Err(WorkerFailure::Unexpected("reply for the document table schema").into()),
        }
    }
}

pub(crate) struct HostedTurn<'a> {
    caller: &'a CallerPort<'a>,
    request: &'a RequestContext,
    scope: ReplyScope,
    ordinal: u64,
}

impl HostedTurn<'_> {
    pub(crate) const fn policy(&self) -> TimeZonePolicy {
        self.caller.policy
    }

    fn child(
        &self,
        context: &RequestContext,
        operation: ChildOperation,
    ) -> Result<Response, EngineError> {
        if !std::ptr::eq(context, self.request) {
            return Err(EngineError::request(
                "executing the document",
                "a question must use the request for its document turn",
            ));
        }
        self.caller.observe(context)?;
        if self.caller.state.stop_requested() {
            return Err(stopped_plan_child());
        }
        let (reply, result) = reply_channel();
        self.caller
            .send(DocumentAction {
                scope: self.scope,
                ordinal: self.ordinal,
                action: TurnAction::Child(ChildRequest { operation, reply }),
            })
            .map_err(|()| WorkerFailure::Unexpected("active document question turn"))?;
        loop {
            self.caller.observe(context)?;
            match result.try_recv() {
                Ok(result) => {
                    self.caller.state.check_caller(context)?;
                    return result;
                }
                Err(TryRecvError::Empty) => self.caller.wait(),
                Err(TryRecvError::Disconnected) => return Err(WorkerFailure::Shutdown.into()),
            }
        }
    }

    pub(crate) fn question<E>(
        &self,
        context: &RequestContext,
        query: impl FnOnce() -> Result<WireQuery, ModelError>,
    ) -> Result<Answer, QueryError<E>> {
        self.caller
            .state
            .check_caller(context)
            .map_err(EngineError::from)?;
        let query = query()
            .map_err(WorkerFailure::Model)
            .map_err(EngineError::from)?;
        let response = self.child(context, ChildOperation::Question(query))?;
        question_answer(response).map_err(QueryError::Engine)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn cancelling_the_request_latches_it_into_the_call_without_either_side_looking() {
        let request = RequestContext::within(Duration::from_secs(60));
        let state = Arc::new(CallState::document(
            Instant::now() + Duration::from_secs(60),
            request.cancellation_observer(),
        ));
        let latch = latch_on_cancel(&request, &state);
        assert!(state.failure().is_none());
        request.cancel();
        assert!(matches!(state.failure(), Some(Failure::Cancelled)));
        drop(latch);
    }

    #[test]
    fn the_hook_of_a_finished_call_does_not_keep_the_call_alive() {
        let request = RequestContext::within(Duration::from_secs(60));
        let state = Arc::new(CallState::document(
            Instant::now() + Duration::from_secs(60),
            request.cancellation_observer(),
        ));
        let latch = latch_on_cancel(&request, &state);
        let weak = Arc::downgrade(&state);
        drop(state);
        assert!(weak.upgrade().is_none());
        request.cancel();
        drop(latch);
    }
}
