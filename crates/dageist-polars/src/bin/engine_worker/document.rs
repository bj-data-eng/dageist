use std::cell::OnceCell;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::Instant;

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    ControlBody, Epoch, RequestId, WireContinuation, WireControl, WireDecision, WireDocumentMode,
    WireDocumentRequest, WireDocumentTurn, WireStepId, WireWalkTurn,
};
use dageist_engine_contract::{
    AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, Engine, EngineError, Frame,
    Inputs, OperationResult, RequestContext, StepDecision, StepId, TimeZonePolicy, WalkTurn,
};
use dageist_polars::InProcessEngine;

use super::resources::Resources;
use super::transport::{FirstWriteClaim, WriteCommand};
use super::{Event, WorkerError, input_bindings, send_event};

pub(super) struct Plan {
    bindings: Result<(Frame, Inputs), EngineError>,
    steps: Vec<StepId>,
    port: Option<Port>,
}

struct Port {
    parent: RequestId,
    events: SyncSender<Event>,
    decisions: Receiver<Decision>,
}

impl Plan {
    pub(super) fn admit(
        request: WireDocumentRequest,
        resources: &Resources,
    ) -> Result<Self, WorkerError> {
        let WireDocumentMode::Plan { source } = request.mode else {
            return Err(WorkerError::Protocol("only document Plan is available"));
        };
        let steps = request
            .steps
            .into_iter()
            .map(WireStepId::into_model)
            .collect::<Result<Vec<_>, _>>()
            .map_err(WorkerError::Model)?;
        let frame = resources.frame(source)?;
        let inputs = input_bindings::admit(request.inputs, resources)?;
        let inputs = inputs.map_err(EngineError::backend);
        Ok(Self {
            bindings: frame.and_then(|frame| inputs.map(|inputs| (frame, inputs))),
            steps,
            port: None,
        })
    }

    pub(super) fn requires_native(&self) -> bool {
        self.bindings.is_ok()
    }

    pub(super) fn connect(
        &mut self,
        parent: RequestId,
        events: SyncSender<Event>,
        decisions: Receiver<Decision>,
    ) {
        self.port = Some(Port {
            parent,
            events,
            decisions,
        });
    }

    pub(super) fn execute(
        self,
        engine: &InProcessEngine,
        context: &RequestContext,
    ) -> OperationResult<Option<DocumentExecution>> {
        let (source, inputs) = self.bindings.map_err(QueryError::Rejected)?;
        let slots: Vec<_> = self.steps.iter().map(|_| OnceCell::new()).collect();
        let mut gate = Gate {
            port: self.port.expect("an admitted Plan has a worker port"),
            steps: &self.steps,
            slots: &slots,
            deadline: context
                .deadline()
                .expect("a native operation has a deadline"),
        };
        engine.execute_document(
            context,
            &inputs,
            DocumentMode::Plan {
                source: &source,
                stop: &|| false,
            },
            &self.steps,
            &mut gate,
        )
    }
}

pub(super) enum Decision {
    Allow(OwnedAdmission),
    Stop,
    Engine(EngineError),
}

pub(super) struct OwnedAdmission {
    call: Call,
    links: Vec<Call>,
    unjudged: bool,
}

struct Gate<'doc> {
    port: Port,
    steps: &'doc [StepId],
    slots: &'doc [OnceCell<OwnedAdmission>],
    deadline: Instant,
}

impl<'doc> DocumentGate<'doc> for Gate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        let observation = WireWalkTurn::from_model(&turn).map_err(EngineError::backend)?;
        if !send_event(
            &self.port.events,
            Event::WalkReady {
                parent: self.port.parent,
                observation,
            },
        ) {
            return Err(EngineError::cancelled("document walk"));
        }
        let decision = self
            .port
            .decisions
            .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
            .map_err(|error| match error {
                RecvTimeoutError::Timeout => EngineError::deadline_exceeded("document walk"),
                RecvTimeoutError::Disconnected => EngineError::cancelled("document walk"),
            })?;
        match decision {
            Decision::Allow(admission) => {
                let slots = self.slots;
                let steps = self.steps;
                let Some(slot) = slots.get(turn.index) else {
                    return Err(EngineError::request(
                        "document walk",
                        "the walk turned beyond the document",
                    ));
                };
                slot.set(admission).map_err(|_| {
                    EngineError::request("document walk", "the walk already retained this step")
                })?;
                let admitted = slot.get().expect("the retained step is present");
                Ok(StepDecision::Allow(AllowedStep {
                    index: turn.index,
                    id: &steps[turn.index],
                    ordinal: turn.ordinal,
                    call: &admitted.call,
                    links: &admitted.links,
                    unjudged: admitted.unjudged,
                }))
            }
            Decision::Stop => Ok(StepDecision::Stop),
            Decision::Engine(error) => Err(error),
        }
    }
}

struct WalkAddress {
    ordinal: u64,
    index: u64,
    step: WireStepId,
}

enum Turn {
    Queued(WireWalkTurn),
    Writing {
        address: WalkAddress,
        claim: FirstWriteClaim,
        decision: Option<Decision>,
    },
    Waiting {
        address: WalkAddress,
        first: Instant,
    },
}

pub(super) struct Conversation {
    decisions: SyncSender<Decision>,
    turn: Option<Turn>,
    next_ordinal: u64,
}

impl Conversation {
    pub(super) fn new(decisions: SyncSender<Decision>) -> Self {
        Self {
            decisions,
            turn: None,
            next_ordinal: 0,
        }
    }

    pub(super) fn queue(&mut self, observation: WireWalkTurn) -> Result<(), WorkerError> {
        if self.turn.is_some() || observation.ordinal != self.next_ordinal {
            return Err(WorkerError::Protocol(
                "unexpected native document walk turn",
            ));
        }
        self.turn = Some(Turn::Queued(observation));
        Ok(())
    }

    pub(super) fn queued(&self) -> bool {
        matches!(self.turn, Some(Turn::Queued(_)))
    }

    pub(super) fn has_turn(&self) -> bool {
        self.turn.is_some()
    }

    pub(super) fn publish(
        &mut self,
        epoch: Epoch,
        parent: RequestId,
        deadline: Instant,
    ) -> Result<WriteCommand, WorkerError> {
        let Some(Turn::Queued(observation)) = self.turn.take() else {
            return Err(WorkerError::Protocol("no queued document walk"));
        };
        let address = WalkAddress {
            ordinal: observation.ordinal,
            index: observation.index,
            step: observation.id.clone(),
        };
        let scope = WireDocumentTurn {
            request: parent,
            ordinal: address.ordinal,
        };
        let frame = WireControl::new(epoch, Some(parent), ControlBody::Walk(observation))
            .and_then(|control| control.encode())
            .map_err(WorkerError::Control)?;
        let claim = FirstWriteClaim::new(deadline);
        self.turn = Some(Turn::Writing {
            address,
            claim: claim.clone(),
            decision: None,
        });
        Ok(WriteCommand::Walk {
            scope,
            frame,
            claim,
        })
    }

    pub(super) fn decide(
        &mut self,
        continuation: WireContinuation,
        policy: TimeZonePolicy,
        received: Instant,
        cutoff: Instant,
    ) -> Result<(), WorkerError> {
        let (address, first, parked) = match &mut self.turn {
            Some(Turn::Writing {
                address,
                claim,
                decision,
            }) => (&*address, claim.first(), Some(decision)),
            Some(Turn::Waiting { address, first }) => (&*address, Some(*first), None),
            _ => {
                return Err(WorkerError::Protocol(
                    "decision before the document walk write",
                ));
            }
        };
        // A read may have been enqueued before the writer's first physical
        // claim, even when the dispatcher observes it after acknowledgement.
        if first.is_none_or(|first| received < first) {
            return Err(WorkerError::Protocol(
                "decision before the document walk write",
            ));
        }
        if parked.as_ref().is_some_and(|decision| decision.is_some()) {
            return Err(WorkerError::Protocol("duplicate document decision"));
        }
        if address.ordinal != continuation.ordinal {
            return Err(WorkerError::Protocol(
                "document decision has the wrong turn",
            ));
        }
        let decision = match continuation.decision {
            WireDecision::Allow {
                index,
                id,
                call,
                links,
                unjudged,
                ..
            } => {
                if index != address.index || id != address.step {
                    return Err(WorkerError::Protocol(
                        "document decision has the wrong step",
                    ));
                }
                if Instant::now() >= cutoff {
                    return Ok(());
                }
                let call = call.into_model(policy).map_err(WorkerError::Model)?;
                let links = links
                    .into_iter()
                    .map(|link| link.into_model(policy))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(WorkerError::Model)?;
                Decision::Allow(OwnedAdmission {
                    call,
                    links,
                    unjudged,
                })
            }
            WireDecision::Stop {} => Decision::Stop,
            WireDecision::Engine { error } => Decision::Engine(error.into_model()),
        };
        if Instant::now() >= cutoff {
            return Ok(());
        }
        if let Some(parked) = parked {
            *parked = Some(decision);
            Ok(())
        } else {
            self.resume(decision)
        }
    }

    pub(super) fn acknowledged(&mut self, ordinal: u64, live: bool) -> Result<(), WorkerError> {
        let Some(Turn::Writing {
            address,
            claim,
            decision,
        }) = self.turn.take()
        else {
            return Err(WorkerError::Protocol("no document walk owns the write"));
        };
        if address.ordinal != ordinal {
            return Err(WorkerError::Protocol(
                "document walk receipt has the wrong turn",
            ));
        }
        if let Some(decision) = decision.filter(|_| live) {
            self.resume(decision)
        } else {
            let first = claim.first().ok_or(WorkerError::Protocol(
                "document walk receipt has no first claim",
            ))?;
            self.turn = Some(Turn::Waiting { address, first });
            Ok(())
        }
    }

    fn resume(&mut self, decision: Decision) -> Result<(), WorkerError> {
        self.next_ordinal = self
            .next_ordinal
            .checked_add(1)
            .ok_or(WorkerError::Protocol("document walk ordinal exhausted"))?;
        self.turn = None;
        self.decisions
            .try_send(decision)
            .map_err(|_| WorkerError::Protocol("document decision port is unavailable"))
    }
}
#[cfg(test)]
mod tests {
    use std::sync::mpsc::{TryRecvError, sync_channel};
    use std::time::Duration;

    use dageist_engine_contract::Schema;
    use dageist_engine_contract::wire::WireSchema;

    use super::*;

    #[test]
    fn a_decision_waits_for_its_own_walk_claim_and_acknowledgement() {
        let (sender, decisions) = sync_channel(1);
        let mut conversation = Conversation::new(sender);
        let step = WireStepId::from_model(&StepId::new("first").unwrap());
        conversation
            .queue(WireWalkTurn {
                index: 0,
                id: step,
                ordinal: 0,
                schema: WireSchema::from_model(&Schema::try_from_fields(Vec::new()).unwrap())
                    .unwrap(),
            })
            .unwrap();
        let parent = RequestId::new(4).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let WriteCommand::Walk { scope, claim, .. } = conversation
            .publish(Epoch::new(3).unwrap(), parent, deadline)
            .unwrap()
        else {
            panic!("the turn must produce a scoped Walk command");
        };
        assert_eq!(
            scope,
            WireDocumentTurn {
                request: parent,
                ordinal: 0
            }
        );
        let decision = |ordinal| WireContinuation {
            ordinal,
            remaining_ms: 5_000,
            decision: WireDecision::Stop {},
        };
        let policy = TimeZonePolicy::Validate;
        assert!(matches!(
            conversation.decide(decision(0), policy, Instant::now(), deadline),
            Err(WorkerError::Protocol(
                "decision before the document walk write"
            ))
        ));
        assert!(claim.try_begin());
        let before_first = claim.first().unwrap() - Duration::from_nanos(1);
        assert!(matches!(
            conversation.decide(decision(0), policy, before_first, deadline),
            Err(WorkerError::Protocol(
                "decision before the document walk write"
            ))
        ));
        assert!(matches!(
            conversation.decide(decision(1), policy, Instant::now(), deadline),
            Err(WorkerError::Protocol(
                "document decision has the wrong turn"
            ))
        ));
        conversation
            .decide(decision(0), policy, Instant::now(), deadline)
            .unwrap();
        assert!(matches!(decisions.try_recv(), Err(TryRecvError::Empty)));
        assert!(matches!(
            conversation.decide(decision(0), policy, Instant::now(), deadline),
            Err(WorkerError::Protocol("duplicate document decision"))
        ));
        conversation.acknowledged(scope.ordinal, true).unwrap();
        assert!(matches!(decisions.try_recv(), Ok(Decision::Stop)));
        assert!(!conversation.has_turn());
        conversation
            .queue(WireWalkTurn {
                index: 1,
                id: WireStepId::from_model(&StepId::new("second").unwrap()),
                ordinal: 1,
                schema: WireSchema::from_model(&Schema::try_from_fields(Vec::new()).unwrap())
                    .unwrap(),
            })
            .unwrap();
        let WriteCommand::Walk { scope, claim, .. } = conversation
            .publish(Epoch::new(3).unwrap(), parent, deadline)
            .unwrap()
        else {
            panic!("the second turn must be a Walk");
        };
        assert!(claim.try_begin());
        let first = claim.first().unwrap();
        conversation.acknowledged(scope.ordinal, true).unwrap();
        assert!(matches!(
            conversation.decide(
                decision(1),
                policy,
                first - Duration::from_nanos(1),
                deadline
            ),
            Err(WorkerError::Protocol(
                "decision before the document walk write"
            ))
        ));
        assert!(matches!(decisions.try_recv(), Err(TryRecvError::Empty)));
        conversation
            .decide(decision(1), policy, first, deadline)
            .unwrap();
        assert!(matches!(decisions.try_recv(), Ok(Decision::Stop)));
    }
}
