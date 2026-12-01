//! A single ordinary lookup slot belonging to a live document walk.

use std::collections::HashSet;
use std::time::Instant;

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    Epoch, RequestId, StreamId, WireContinuation, WireControl, WireDocumentTurn, WireOperation,
    WireReply,
};

use super::WorkerError;
use super::dispatch::reply;
use super::document::{Conversation, NamedFrames};
use super::operations::{MAX_QUESTIONS, PlanLookup};
use super::output::capped_direct_frame;
use super::transport::{FirstWriteClaim, LookupOutput, WriteCommand, WriteExpiry};

pub(super) struct ActiveDocument {
    pub(super) conversation: Conversation,
    named_frames: NamedFrames,
    lookup: Option<Lookup>,
    parked: Option<Action>,
    last_answer: Option<(WireDocumentTurn, Instant)>,
    input_streams: HashSet<StreamId>,
    stop: PlanStop,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlanStop {
    Running,
    Draining,
    Woken,
}

struct LookupRequest {
    turn: WireDocumentTurn,
    id: RequestId,
    cutoff: Instant,
}

struct Lookup {
    request: LookupRequest,
    phase: LookupPhase,
}

enum LookupPhase {
    Computing,
    Ready {
        control: WireControl,
        exceeds_direct_limit: bool,
    },
    Writing(FirstWriteClaim),
}

enum Action {
    Lookup(LookupRequest, PlanLookup),
    Decision {
        continuation: WireContinuation,
        received: Instant,
        cutoff: Instant,
    },
}

impl ActiveDocument {
    pub(super) fn new(conversation: Conversation, named_frames: NamedFrames) -> Self {
        Self {
            conversation,
            named_frames,
            lookup: None,
            parked: None,
            last_answer: None,
            input_streams: HashSet::new(),
            stop: PlanStop::Running,
        }
    }

    pub(super) fn stop_plan(&mut self) {
        self.stop = PlanStop::Draining;
        self.parked
            .take_if(|action| matches!(action, Action::Decision { .. }));
        self.advance_stop();
    }

    pub(super) fn is_stopping(&self) -> bool {
        self.stop != PlanStop::Running
    }

    pub(super) fn has_owned_turn_work(&self) -> bool {
        self.conversation.has_turn() || self.lookup.is_some() || self.parked.is_some()
    }

    fn advance_stop(&mut self) {
        if !self.is_stopping() {
            return;
        }
        self.conversation.close_stopped_turn();
        if self.stop == PlanStop::Draining && self.lookup.is_none() && self.parked.is_none() {
            self.conversation.wake_plan_stop();
            self.stop = PlanStop::Woken;
        }
    }

    fn require_running(&self) -> Result<(), WorkerError> {
        if self.is_stopping() {
            return Err(WorkerError::Protocol("document action after Plan stop"));
        }
        Ok(())
    }

    pub(super) fn lookup(
        &mut self,
        operation: WireOperation,
        turn: WireDocumentTurn,
        id: RequestId,
        received: Instant,
        cutoff: Instant,
    ) -> Result<(), WorkerError> {
        self.validate_lookup_opening(turn.ordinal, received)?;
        let operation = match operation {
            WireOperation::Schema { frame } => {
                self.named_frames
                    .schema(frame)
                    .ok_or(WorkerError::Protocol(
                        "schema lookup has no admitted named frame",
                    ))?
            }
            WireOperation::AskBatch(questions) if questions.len() <= MAX_QUESTIONS => {
                PlanLookup::AskBatch(questions)
            }
            WireOperation::AskBatch(_) => {
                return Err(WorkerError::Protocol("AskBatch has too many questions"));
            }
            _ => return Err(WorkerError::Protocol("unsupported document lookup")),
        };
        let request = LookupRequest { turn, id, cutoff };
        if self.lookup.is_some() || !self.conversation.walk_acknowledged() {
            return self.park(Action::Lookup(request, operation));
        }
        self.start_lookup(request, operation)
    }

    pub(super) fn validate_lookup_opening(
        &self,
        ordinal: u64,
        received: Instant,
    ) -> Result<(), WorkerError> {
        self.require_running()?;
        self.conversation.lookup_turn(ordinal, received)?;
        self.after_last_answer(ordinal, received)?;
        if self.lookup.is_some() {
            self.after_answer_started(received)?;
        }
        self.ensure_unparked()
    }

    pub(super) fn validate_decision_opening(
        &self,
        ordinal: u64,
        received: Instant,
    ) -> Result<(), WorkerError> {
        self.require_running()?;
        self.after_last_answer(ordinal, received)?;
        self.conversation
            .validate_decision_turn(ordinal, received)?;
        if self.lookup.is_some() || self.parked.is_some() {
            self.after_answer_started(received)?;
            self.ensure_unparked()?;
        }
        Ok(())
    }

    pub(super) fn retain_input_stream(&mut self, stream: StreamId) -> Result<(), WorkerError> {
        // The optional opening and one decision per authored turn bound
        // the stream history of this Plan.
        if !self.input_streams.insert(stream) {
            return Err(WorkerError::Protocol("document decision stream was reused"));
        }
        Ok(())
    }

    pub(super) fn decide(
        &mut self,
        continuation: WireContinuation,
        policy: TimeZonePolicy,
        received: Instant,
        cutoff: Instant,
    ) -> Result<(), WorkerError> {
        self.require_running()?;
        self.after_last_answer(continuation.ordinal, received)?;
        if self.lookup.is_none() && self.parked.is_none() {
            return self
                .conversation
                .decide(continuation, policy, received, cutoff);
        }
        self.conversation
            .lookup_turn(continuation.ordinal, received)?;
        self.after_answer_started(received)?;
        self.park(Action::Decision {
            continuation,
            received,
            cutoff,
        })
    }

    fn park(&mut self, action: Action) -> Result<(), WorkerError> {
        self.ensure_unparked()?;
        self.parked = Some(action);
        Ok(())
    }

    fn ensure_unparked(&self) -> Result<(), WorkerError> {
        if self.parked.is_some() {
            return Err(WorkerError::Protocol(
                "a document action already awaits a write receipt",
            ));
        }
        Ok(())
    }

    fn after_last_answer(&self, ordinal: u64, received: Instant) -> Result<(), WorkerError> {
        // The reader can have recorded a premature action before an answer's
        // first physical write, even if its event arrives after the write receipt.
        if self
            .last_answer
            .is_some_and(|(turn, first)| turn.ordinal == ordinal && received < first)
        {
            return Err(WorkerError::Protocol(
                "document action before the lookup answer write",
            ));
        }
        Ok(())
    }

    fn after_answer_started(&self, received: Instant) -> Result<(), WorkerError> {
        if self.lookup.as_ref().is_some_and(|lookup| {
            matches!(&lookup.phase, LookupPhase::Writing(claim)
                if claim.first().is_some_and(|first| received >= first))
        }) {
            Ok(())
        } else {
            Err(WorkerError::Protocol(
                "document action before the lookup answer write",
            ))
        }
    }

    fn start_lookup(
        &mut self,
        request: LookupRequest,
        operation: PlanLookup,
    ) -> Result<(), WorkerError> {
        if Instant::now() < request.cutoff {
            self.conversation
                .send_lookup(request.id, request.cutoff, operation)?;
        }
        self.lookup = Some(Lookup {
            request,
            phase: LookupPhase::Computing,
        });
        Ok(())
    }

    fn resume(&mut self, policy: TimeZonePolicy) -> Result<(), WorkerError> {
        match self.parked.take() {
            Some(Action::Lookup(request, operation)) => self.start_lookup(request, operation),
            Some(Action::Decision {
                continuation,
                received,
                cutoff,
            }) => self
                .conversation
                .decide(continuation, policy, received, cutoff),
            None => Ok(()),
        }
    }

    pub(super) fn acknowledged_walk(
        &mut self,
        ordinal: u64,
        live: bool,
        policy: TimeZonePolicy,
    ) -> Result<(), WorkerError> {
        self.conversation.acknowledged(ordinal, live)?;
        if live {
            self.resume(policy)?;
            self.advance_stop();
        }
        Ok(())
    }

    pub(super) fn answered_lookup(
        &mut self,
        epoch: Epoch,
        turn: WireDocumentTurn,
        id: RequestId,
        answer: WireReply,
    ) -> Result<(), WorkerError> {
        let Some(lookup) = self.lookup.as_mut().filter(|lookup| {
            lookup.request.turn == turn
                && lookup.request.id == id
                && matches!(lookup.phase, LookupPhase::Computing)
        }) else {
            return Err(WorkerError::Protocol(
                "unexpected native document lookup answer",
            ));
        };
        lookup.phase = LookupPhase::Ready {
            control: reply(epoch, id, answer)?,
            exceeds_direct_limit: false,
        };
        Ok(())
    }

    pub(super) fn publish_lookup(
        &mut self,
        direct_only: bool,
    ) -> Result<Option<WriteCommand>, WorkerError> {
        let Some(lookup) = self.lookup.as_mut() else {
            return Ok(None);
        };
        let LookupPhase::Ready {
            control,
            exceeds_direct_limit,
        } = &mut lookup.phase
        else {
            return Ok(None);
        };
        let direct = if direct_only {
            if *exceeds_direct_limit {
                return Ok(None);
            }
            let Some(frame) = capped_direct_frame(control.encode())? else {
                // The queued answer is immutable. Its direct fit can only be
                // rejected once, regardless of how many Arrow gaps remain.
                *exceeds_direct_limit = true;
                return Ok(None);
            };
            Some(frame)
        } else {
            None
        };
        let claim = FirstWriteClaim::new(lookup.request.cutoff);
        let LookupPhase::Ready { control, .. } =
            std::mem::replace(&mut lookup.phase, LookupPhase::Writing(claim.clone()))
        else {
            unreachable!("selected ready lookup")
        };
        let output = match direct {
            Some(frame) => LookupOutput::Direct(frame),
            None => LookupOutput::Control(control),
        };
        Ok(Some(WriteCommand::Lookup {
            turn: lookup.request.turn,
            id: lookup.request.id,
            output,
            claim,
        }))
    }

    pub(super) fn acknowledged_lookup(
        &mut self,
        turn: WireDocumentTurn,
        id: RequestId,
        policy: TimeZonePolicy,
    ) -> Result<(), WorkerError> {
        let first = self
            .lookup
            .as_ref()
            .and_then(|lookup| {
                if lookup.request.turn != turn || lookup.request.id != id {
                    return None;
                }
                match &lookup.phase {
                    LookupPhase::Writing(claim) => claim.first(),
                    _ => None,
                }
            })
            .ok_or(WorkerError::Protocol(
                "no document lookup owns the answer receipt",
            ))?;
        self.last_answer = Some((turn, first));
        self.lookup = None;
        self.resume(policy)?;
        self.advance_stop();
        Ok(())
    }

    pub(super) fn lookup_write_begun(&self) -> bool {
        self.lookup.as_ref().is_some_and(|lookup| {
            matches!(&lookup.phase, LookupPhase::Writing(claim)
                if matches!(claim.expire(false), WriteExpiry::Begun))
        })
    }

    pub(super) fn lookup_cutoff(&self) -> Option<Instant> {
        let active = self.lookup.as_ref().and_then(|lookup| {
            let flushed =
                matches!(&lookup.phase, LookupPhase::Writing(claim) if claim.flushed_in_time());
            (!flushed).then_some(lookup.request.cutoff)
        });
        let parked = match &self.parked {
            Some(Action::Lookup(request, _)) => Some(request.cutoff),
            _ => None,
        };
        active.into_iter().chain(parked).min()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{TryRecvError, sync_channel};
    use std::time::Duration;

    use dageist_engine_contract::wire::{WireDecision, WireSchema, WireStepId, WireWalkTurn};
    use dageist_engine_contract::{Schema, StepId};

    use super::*;
    use crate::engine_worker::document::GateCommand;

    #[test]
    fn arrow_gaps_remember_only_lookup_replies_that_do_not_fit() {
        use dageist_engine_contract::wire::{ControlBody, FrameKind, WireQueryAnswer, WireResult};

        let epoch = Epoch::new(1).unwrap();
        let turn = WireDocumentTurn {
            request: RequestId::new(1).unwrap(),
            ordinal: 0,
        };
        let id = RequestId::new(2).unwrap();
        let cutoff = Instant::now() + Duration::from_secs(10);
        let (sender, _native) = sync_channel(1);
        let mut document = ActiveDocument::new(Conversation::new(sender), NamedFrames::default());
        let computing = || Lookup {
            request: LookupRequest { turn, id, cutoff },
            phase: LookupPhase::Computing,
        };
        document.lookup = Some(computing());
        let large = "s".repeat(FrameKind::Control.payload_limit());
        document
            .answered_lookup(
                epoch,
                turn,
                id,
                WireReply::AskBatch(vec![WireQueryAnswer::PatternGroups(WireResult::Value(
                    vec![large],
                ))]),
            )
            .unwrap();
        assert!(matches!(
            document.lookup.as_ref().map(|lookup| &lookup.phase),
            Some(LookupPhase::Ready {
                exceeds_direct_limit: false,
                ..
            })
        ));
        for _ in 0..2 {
            assert!(document.publish_lookup(true).unwrap().is_none());
            assert!(matches!(
                document.lookup.as_ref().map(|lookup| &lookup.phase),
                Some(LookupPhase::Ready {
                    exceeds_direct_limit: true,
                    ..
                })
            ));
        }
        let selected = document.publish_lookup(false).unwrap().unwrap();
        assert!(matches!(
            selected,
            WriteCommand::Lookup { output: LookupOutput::Control(control), .. }
                if matches!(control.body(), ControlBody::Reply(WireReply::AskBatch(_)))
        ));

        document.lookup = Some(computing());
        document
            .answered_lookup(epoch, turn, id, WireReply::AskBatch(Vec::new()))
            .unwrap();
        let Some(WriteCommand::Lookup {
            output: LookupOutput::Direct(frame),
            ..
        }) = document.publish_lookup(true).unwrap()
        else {
            panic!("the Arrow gap must carry the already-encoded direct frame");
        };
        let small = WireControl::decode(&frame).unwrap();
        assert_eq!(small.request_id(), Some(id));
        assert!(
            matches!(small.into_body(), ControlBody::Reply(WireReply::AskBatch(answers)) if answers.is_empty())
        );
    }

    #[test]
    fn an_acknowledged_answer_still_bounds_received_times_for_the_same_turn() {
        let epoch = Epoch::new(1).unwrap();
        let turn = WireDocumentTurn {
            request: RequestId::new(1).unwrap(),
            ordinal: 0,
        };
        let id = RequestId::new(2).unwrap();
        let cutoff = Instant::now() + Duration::from_secs(10);
        let (sender, native) = sync_channel(1);
        let mut document = ActiveDocument::new(Conversation::new(sender), NamedFrames::default());
        document
            .conversation
            .queue(WireWalkTurn {
                index: 0,
                id: WireStepId::from_model(&StepId::new("first").unwrap()),
                ordinal: turn.ordinal,
                schema: WireSchema::from_model(&Schema::default()).unwrap(),
            })
            .unwrap();
        let WriteCommand::Walk { claim, .. } = document
            .conversation
            .publish(epoch, turn.request, cutoff)
            .unwrap()
        else {
            panic!("expected the document walk output");
        };
        assert!(claim.try_begin());
        document
            .acknowledged_walk(turn.ordinal, true, TimeZonePolicy::Validate)
            .unwrap();
        document
            .lookup(
                WireOperation::AskBatch(Vec::new()),
                turn,
                id,
                Instant::now(),
                cutoff,
            )
            .unwrap();
        assert!(
            matches!(native.try_recv(), Ok(GateCommand::Lookup { id: issued, .. }) if issued == id)
        );

        document
            .answered_lookup(epoch, turn, id, WireReply::AskBatch(Vec::new()))
            .unwrap();
        let WriteCommand::Lookup { claim, .. } = document.publish_lookup(false).unwrap().unwrap()
        else {
            panic!("expected the child lookup output");
        };
        assert!(claim.try_begin());
        document
            .acknowledged_lookup(turn, id, TimeZonePolicy::Validate)
            .unwrap();
        assert_eq!(document.last_answer, Some((turn, claim.first().unwrap())));

        // Choose exact timestamps after the Walk to isolate the answer fence
        // regardless of the host clock's granularity between physical claims.
        let stale = Instant::now();
        let first = stale + Duration::from_millis(1);
        document.last_answer = Some((turn, first));
        let next = RequestId::new(3).unwrap();
        assert!(matches!(
            document.lookup(
                WireOperation::AskBatch(Vec::new()),
                turn,
                next,
                stale,
                cutoff
            ),
            Err(WorkerError::Protocol(
                "document action before the lookup answer write"
            ))
        ));
        let decision = WireContinuation {
            remaining_ms: 1_000,
            ordinal: turn.ordinal,
            decision: WireDecision::Stop {},
        };
        assert!(matches!(
            document.decide(decision, TimeZonePolicy::Validate, stale, cutoff),
            Err(WorkerError::Protocol(
                "document action before the lookup answer write"
            ))
        ));
        assert!(matches!(native.try_recv(), Err(TryRecvError::Empty)));

        assert!(document.after_last_answer(turn.ordinal + 1, stale).is_ok());
        document
            .lookup(
                WireOperation::AskBatch(Vec::new()),
                turn,
                next,
                first,
                cutoff,
            )
            .unwrap();
        assert!(
            matches!(native.try_recv(), Ok(GateCommand::Lookup { id: issued, .. }) if issued == next)
        );
    }
}
