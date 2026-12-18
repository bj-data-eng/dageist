use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::Instant;

use crate::InProcessEngine;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    ControlBody, Epoch, ModelError, RequestId, StreamId, WireContinuation, WireControl,
    WireDecision, WireDocumentMode, WireDocumentRequest, WireDocumentTurn, WireHandle, WireInput,
    WireStepId, WireWalkTurn,
};
use dageist_engine_contract::{
    AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, DocumentRuns, EngineError,
    Frame, InputBinding, Inputs, OperationResult, RequestContext, StepDecision, StepId,
    TimeZonePolicy, WalkTurn, WorkingRows,
};

use super::operations::{SchemaResolutionLookup, StopSignal};
use super::resources::Resources;
use super::transport::{FirstWriteClaim, WriteCommand, WriteExpiry};
use super::{Event, WorkerError, input_bindings, send_event};

pub(super) struct Execution {
    pub(super) opening_stream: Option<StreamId>,
    bindings: Result<(Source, Inputs), EngineError>,
    named_frames: NamedFrames,
    steps: Vec<StepId>,
    schema_resolution_stop: Option<StopSignal>,
    port: Option<Port>,
}

enum Source {
    SchemaResolution(Frame),
    Counted(WorkingRows),
    Preview { rows: WorkingRows, limit: usize },
}

struct Port {
    parent: RequestId,
    events: SyncSender<Event>,
    commands: Receiver<GateCommand>,
}

impl Execution {
    pub(super) fn admit(
        request: WireDocumentRequest,
        resources: &Resources,
    ) -> Result<Self, WorkerError> {
        let steps = request
            .steps
            .into_iter()
            .map(WireStepId::into_model)
            .collect::<Result<Vec<_>, _>>()
            .map_err(WorkerError::Model)?;
        let named = request
            .inputs
            .0
            .iter()
            .filter_map(|binding| match binding {
                WireInput::Table { name, frame, .. } => Some((*frame, name.clone())),
                _ => None,
            })
            .collect::<Vec<_>>();
        let grants_rows = matches!(request.mode, WireDocumentMode::Preview { .. });
        let (source, schema_resolution_stop) = match request.mode {
            WireDocumentMode::SchemaResolution { source } => (
                resources.frame(source)?.map(Source::SchemaResolution),
                Some(StopSignal::default()),
            ),
            WireDocumentMode::Counted { source } => {
                (resources.working_rows(source)?.map(Source::Counted), None)
            }
            WireDocumentMode::Preview { source, limit } => {
                let limit = usize::try_from(limit).map_err(|_| {
                    WorkerError::Model(ModelError::Invalid {
                        field: "document preview limit",
                        detail: "does not fit the receiving platform".to_owned(),
                    })
                })?;
                (
                    resources
                        .working_rows(source)?
                        .map(|rows| Source::Preview { rows, limit }),
                    None,
                )
            }
        };
        let inputs = input_bindings::admit(request.inputs, resources)?;
        let inputs = inputs.map_err(EngineError::backend);
        // A document can make a frame, and a preview can make working rows, so it is refused as
        // a request for either would be. A plan and a counted document make a frame at the most.
        let room = resources.admit_lease().and_then(|()| {
            if grants_rows {
                resources.admit_working_rows()
            } else {
                Ok(())
            }
        });
        let bindings = room
            .and(source)
            .and_then(|source| inputs.map(|inputs| (source, inputs)));
        let named_frames = match &bindings {
            Ok((_, inputs)) => NamedFrames::admitted(named, inputs)?,
            Err(_) => NamedFrames::default(),
        };
        Ok(Self {
            opening_stream: None,
            bindings,
            named_frames,
            steps,
            schema_resolution_stop,
            port: None,
        })
    }

    pub(super) fn requires_native(&self) -> bool {
        self.bindings.is_ok() && !self.stopped()
    }

    pub(super) fn schema_resolution_stop(&self) -> Option<&StopSignal> {
        self.schema_resolution_stop.as_ref()
    }

    fn stopped(&self) -> bool {
        self.schema_resolution_stop()
            .is_some_and(StopSignal::requested)
    }

    pub(super) fn take_named_frames(&mut self) -> NamedFrames {
        std::mem::take(&mut self.named_frames)
    }

    pub(super) fn connect(
        &mut self,
        parent: RequestId,
        events: SyncSender<Event>,
        commands: Receiver<GateCommand>,
    ) {
        self.port = Some(Port {
            parent,
            events,
            commands,
        });
    }

    pub(super) fn execute(
        self,
        engine: &InProcessEngine,
        context: &RequestContext,
        policy: TimeZonePolicy,
    ) -> OperationResult<Option<DocumentExecution>> {
        if self.stopped() {
            return Ok(None);
        }
        let (source, inputs) = self.bindings.map_err(QueryError::Rejected)?;
        let stopped = || {
            self.schema_resolution_stop
                .as_ref()
                .is_some_and(StopSignal::requested)
        };
        let mode = match &source {
            Source::SchemaResolution(source) => DocumentMode::SchemaResolution {
                source,
                stop: &stopped,
            },
            Source::Counted(source) => DocumentMode::Counted(source),
            Source::Preview { rows, limit } => DocumentMode::Preview {
                source: rows,
                limit: *limit,
            },
        };
        let slots: Vec<_> = self.steps.iter().map(|_| OnceCell::new()).collect();
        let mut gate = Gate {
            port: self.port.expect("an admitted document has a worker port"),
            steps: &self.steps,
            slots: &slots,
            engine,
            context,
            policy,
            deadline: context.deadline(),
        };
        engine.execute_document(context, &inputs, mode, &self.steps, &mut gate)
    }
}

#[derive(Default)]
pub(super) struct NamedFrames(HashMap<WireHandle, Frame>);

impl NamedFrames {
    fn admitted(names: Vec<(WireHandle, String)>, inputs: &Inputs) -> Result<Self, WorkerError> {
        let frames = names
            .into_iter()
            .map(|(handle, name)| {
                let Some(InputBinding::Table(frame)) = inputs.get(&name) else {
                    return Err(WorkerError::Protocol("admitted named frame is absent"));
                };
                Ok((handle, frame.clone()))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self(frames))
    }

    pub(super) fn schema(&self, handle: WireHandle) -> Option<SchemaResolutionLookup> {
        self.0
            .get(&handle)
            .cloned()
            .map(SchemaResolutionLookup::Schema)
    }
}

pub(super) enum GateCommand {
    Decide(Decision),
    SchemaResolutionStopped,
    Lookup {
        id: RequestId,
        cutoff: Instant,
        operation: SchemaResolutionLookup,
    },
}

pub(super) enum Decision {
    Allow(OwnedAdmission),
    Stop,
    Engine(EngineError),
}

pub(super) struct OwnedAdmission {
    call: Call,
    methods: Vec<Call>,
    unjudged: bool,
}

struct Gate<'doc> {
    port: Port,
    steps: &'doc [StepId],
    slots: &'doc [OnceCell<OwnedAdmission>],
    engine: &'doc InProcessEngine,
    context: &'doc RequestContext,
    policy: TimeZonePolicy,
    deadline: Instant,
}

impl<'doc> DocumentGate<'doc> for Gate<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        let observation = WireWalkTurn::from_model(&turn).map_err(EngineError::backend)?;
        let scope = WireDocumentTurn {
            request: self.port.parent,
            ordinal: observation.ordinal,
        };
        if !send_event(
            &self.port.events,
            Event::WalkReady {
                parent: self.port.parent,
                observation,
            },
        ) {
            return Err(EngineError::cancelled("document walk"));
        }
        match self.wait_for_decision(scope)? {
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
                    methods: &admitted.methods,
                    unjudged: admitted.unjudged,
                }))
            }
            Decision::Stop => Ok(StepDecision::Stop),
            Decision::Engine(error) => Err(error),
        }
    }
}

impl Gate<'_> {
    fn wait_for_decision(&self, scope: WireDocumentTurn) -> Result<Decision, EngineError> {
        loop {
            let command = self
                .port
                .commands
                .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| match error {
                    RecvTimeoutError::Timeout => EngineError::deadline_exceeded("document walk"),
                    RecvTimeoutError::Disconnected => EngineError::cancelled("document walk"),
                })?;
            match command {
                GateCommand::Decide(decision) => return Ok(decision),
                // The native schema resolution checks the stop flag before using this decision.
                GateCommand::SchemaResolutionStopped => return Ok(Decision::Stop),
                GateCommand::Lookup {
                    id,
                    cutoff,
                    operation,
                } => {
                    self.context.check()?;
                    let context = RequestContext::new(cutoff.min(self.deadline));
                    let answer = operation.answer(self.engine, &context, self.policy);
                    if !send_event(
                        &self.port.events,
                        Event::LookupAnswered { scope, id, answer },
                    ) {
                        return Err(EngineError::cancelled("document lookup"));
                    }
                }
            }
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
    decisions: SyncSender<GateCommand>,
    turn: Option<Turn>,
    next_ordinal: u64,
}

impl Conversation {
    pub(super) fn new(decisions: SyncSender<GateCommand>) -> Self {
        Self {
            decisions,
            turn: None,
            next_ordinal: 0,
        }
    }

    pub(super) fn close_stopped_turn(&mut self) {
        if let Some(Turn::Writing { decision, .. }) = &mut self.turn {
            *decision = None;
        } else {
            self.turn = None;
        }
    }

    pub(super) fn wake_schema_resolution_stop(&self) {
        // The dispatcher waits for any admitted lookup reply. A queued decision
        // already wakes the gate, and a closed gate has finished.
        let _ = self
            .decisions
            .try_send(GateCommand::SchemaResolutionStopped);
    }

    pub(super) fn send_lookup(
        &self,
        id: RequestId,
        cutoff: Instant,
        operation: SchemaResolutionLookup,
    ) -> Result<(), WorkerError> {
        self.decisions
            .try_send(GateCommand::Lookup {
                id,
                cutoff,
                operation,
            })
            .map_err(|_| WorkerError::Protocol("document lookup port is unavailable"))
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

    pub(super) fn expire_walk_write(&self) -> Option<WriteExpiry> {
        self.walk_claim().map(|claim| claim.expire(false))
    }

    fn walk_claim(&self) -> Option<&FirstWriteClaim> {
        match &self.turn {
            Some(Turn::Writing { claim, .. }) => Some(claim),
            _ => None,
        }
    }

    pub(super) fn walk_acknowledged(&self) -> bool {
        matches!(self.turn, Some(Turn::Waiting { .. }))
    }

    pub(super) fn lookup_turn(&self, ordinal: u64, received: Instant) -> Result<(), WorkerError> {
        let address = self.claimed_walk(received).ok_or(WorkerError::Protocol(
            "lookup before the document walk write",
        ))?;
        if self.decision_parked() {
            return Err(WorkerError::Protocol("lookup after the document decision"));
        }
        if address.ordinal != ordinal {
            return Err(WorkerError::Protocol("document lookup has the wrong turn"));
        }
        Ok(())
    }

    fn claimed_walk(&self, received: Instant) -> Option<&WalkAddress> {
        let (address, first) = match self.turn.as_ref()? {
            Turn::Queued(_) => return None,
            Turn::Writing { address, claim, .. } => (address, claim.first()?),
            Turn::Waiting { address, first } => (address, *first),
        };
        // A read can be queued before the first physical claim even if the
        // dispatcher sees it after acknowledgement.
        (received >= first).then_some(address)
    }

    fn decision_parked(&self) -> bool {
        matches!(
            self.turn,
            Some(Turn::Writing {
                decision: Some(_),
                ..
            })
        )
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
        let control = WireControl::new(epoch, Some(parent), ControlBody::Walk(observation))
            .map_err(WorkerError::Control)?;
        let claim = FirstWriteClaim::new(deadline);
        self.turn = Some(Turn::Writing {
            address,
            claim: claim.clone(),
            decision: None,
        });
        Ok(WriteCommand::Walk {
            scope,
            control,
            claim,
        })
    }

    pub(super) fn validate_decision_turn(
        &self,
        ordinal: u64,
        received: Instant,
    ) -> Result<(), WorkerError> {
        self.decision_address(ordinal, received).map(|_| ())
    }

    fn decision_address(
        &self,
        ordinal: u64,
        received: Instant,
    ) -> Result<&WalkAddress, WorkerError> {
        let address = self.claimed_walk(received).ok_or(WorkerError::Protocol(
            "decision before the document walk write",
        ))?;
        if self.decision_parked() {
            return Err(WorkerError::Protocol("duplicate document decision"));
        }
        if address.ordinal != ordinal {
            return Err(WorkerError::Protocol(
                "document decision has the wrong turn",
            ));
        }
        Ok(address)
    }

    pub(super) fn decide(
        &mut self,
        continuation: WireContinuation,
        policy: TimeZonePolicy,
        received: Instant,
        cutoff: Instant,
    ) -> Result<(), WorkerError> {
        let address = self.decision_address(continuation.ordinal, received)?;
        let decision = match continuation.decision {
            WireDecision::Allow {
                index,
                id,
                call,
                methods,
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
                let methods = methods
                    .into_iter()
                    .map(|method| method.into_model(policy))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(WorkerError::Model)?;
                Decision::Allow(OwnedAdmission {
                    call,
                    methods,
                    unjudged,
                })
            }
            WireDecision::Stop {} => Decision::Stop,
            WireDecision::Engine { error } => Decision::Engine(error.into_model()),
        };
        if Instant::now() >= cutoff {
            return Ok(());
        }
        if let Some(Turn::Writing {
            decision: parked, ..
        }) = &mut self.turn
        {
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
            .try_send(GateCommand::Decide(decision))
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
    fn only_admitted_named_frames_survive_as_schema_lookup_pins() {
        use dageist_engine_contract::HandleOwner;
        use dageist_engine_contract::wire::{HandleKind, WireInputs};

        use super::super::resources::Resource;

        let epoch = Epoch::new(3).unwrap();
        let mut resources = Resources::new(epoch);
        let owner = HandleOwner::new();
        let mut issue = |payload: &'static str| {
            let handle = resources.next_handle(HandleKind::Frame).unwrap();
            resources
                .publish(
                    handle,
                    Resource::Frame(Frame::with_payload(&owner, payload)),
                )
                .unwrap();
            handle
        };
        let source = issue("source");
        let lookup = issue("lookup");
        let unrelated = issue("unrelated");
        let mut plan = Execution::admit(
            WireDocumentRequest {
                mode: WireDocumentMode::SchemaResolution { source },
                steps: Vec::new(),
                inputs: WireInputs(vec![WireInput::Table {
                    name: "lookup".into(),
                    node: "Lookup".into(),
                    frame: lookup,
                }]),
            },
            &resources,
        )
        .unwrap();
        let pins = plan.take_named_frames();
        resources.release(&[lookup]).unwrap();
        assert!(resources.frame(lookup).unwrap().is_err());
        let Some(SchemaResolutionLookup::Schema(frame)) = pins.schema(lookup) else {
            panic!("an admitted table remains available to its own schema resolution");
        };
        assert_eq!(frame.payload::<&str>(&owner).unwrap(), &"lookup");
        assert!(pins.schema(source).is_none());
        assert!(resources.frame(unrelated).unwrap().is_ok());
        assert!(pins.schema(unrelated).is_none());
        let foreign = WireHandle::new(Epoch::new(4).unwrap(), lookup.token(), HandleKind::Frame);
        assert!(pins.schema(foreign).is_none());
    }

    #[test]
    fn only_a_preview_waits_on_the_live_byte_limit_for_the_working_rows_it_grants() {
        use dageist_engine_contract::wire::{HandleKind, WireInputs};
        use dageist_engine_contract::{HandleOwner, WorkingRows};

        use super::super::resources::Resource;

        const MOST: usize = 1024 * 1024 * 1024;
        const PER_SET: usize = 128 * 1024 * 1024;
        let mut resources = Resources::new(Epoch::new(3).unwrap());
        let owner = HandleOwner::new();
        let mut issue = |resource: Resource, kind| {
            let handle = resources.next_handle(kind).unwrap();
            resources.publish(handle, resource).unwrap();
            handle
        };
        let frame = issue(
            Resource::Frame(Frame::with_payload(&owner, ())),
            HandleKind::Frame,
        );
        // The rows already live leave less than one worst-case set of room.
        let rows = issue(
            Resource::WorkingRows(WorkingRows::with_payload(&owner, (), MOST - PER_SET + 1)),
            HandleKind::WorkingRows,
        );
        let admitted = |mode| {
            Execution::admit(
                WireDocumentRequest {
                    mode,
                    steps: Vec::new(),
                    inputs: WireInputs(Vec::new()),
                },
                &resources,
            )
            .unwrap()
            .requires_native()
        };
        assert!(admitted(WireDocumentMode::Counted { source: rows }));
        assert!(admitted(WireDocumentMode::SchemaResolution {
            source: frame
        }));
        assert!(!admitted(WireDocumentMode::Preview {
            source: rows,
            limit: 10
        }));
    }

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
                schema: WireSchema::from_model(&Schema::try_from_columns(Vec::new()).unwrap())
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
        assert!(matches!(
            conversation.lookup_turn(0, Instant::now()),
            Err(WorkerError::Protocol(
                "lookup before the document walk write"
            ))
        ));
        assert!(claim.try_begin());
        let first = claim.first().unwrap();
        let before_first = first - Duration::from_nanos(1);
        assert!(!conversation.walk_acknowledged());
        assert!(matches!(
            conversation.lookup_turn(0, before_first),
            Err(WorkerError::Protocol(
                "lookup before the document walk write"
            ))
        ));
        assert!(conversation.lookup_turn(0, first).is_ok());
        assert!(matches!(
            conversation.lookup_turn(1, first),
            Err(WorkerError::Protocol("document lookup has the wrong turn"))
        ));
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
        assert!(matches!(
            conversation.lookup_turn(0, first),
            Err(WorkerError::Protocol("lookup after the document decision"))
        ));
        conversation.acknowledged(scope.ordinal, true).unwrap();
        assert!(matches!(
            decisions.try_recv(),
            Ok(GateCommand::Decide(Decision::Stop))
        ));
        assert!(!conversation.has_turn());
        conversation
            .queue(WireWalkTurn {
                index: 1,
                id: WireStepId::from_model(&StepId::new("second").unwrap()),
                ordinal: 1,
                schema: WireSchema::from_model(&Schema::try_from_columns(Vec::new()).unwrap())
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
        assert!(conversation.walk_acknowledged());
        assert!(conversation.lookup_turn(1, first).is_ok());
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
        assert!(matches!(
            decisions.try_recv(),
            Ok(GateCommand::Decide(Decision::Stop))
        ));
    }
}
