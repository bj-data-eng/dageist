//! What a reply may be to the call it answers.

use crate::failure::{Failure, ProtocolViolation, WorkerFailure};
use crate::frames::FrameLeases;
use crate::pipes::{Incoming, PreparedRequest};
use crate::pure_answers::{QuestionKey, QuestionReply};
use crate::questions::Answer;
use crate::request::{CallState, Response};
use dageist_engine_contract::wire::{ControlBody, WireOperation, WireReply};
use std::sync::Arc;

pub(super) fn decode_call_reply(
    incoming: Incoming,
    request: &PreparedRequest,
    state: &CallState,
    frames: &Arc<FrameLeases>,
    last_frame_token: &mut u64,
    question_key: Option<&QuestionKey>,
) -> Result<(Response, bool), Failure> {
    validate_request_reply(&incoming, request, state)?;
    let control = match incoming {
        Incoming::Control(control) => control,
        Incoming::Block { block, .. } => {
            return Ok((Response::Block(Ok(block.into_model())), false));
        }
    };
    let ControlBody::Reply(reply) = control.into_body() else {
        return Err(WorkerFailure::Protocol(ProtocolViolation::NotAReply).into());
    };
    match reply {
        WireReply::Ask(answer) => {
            let captured = question_key.and_then(|key| key.capture(&answer));
            let (answer, retire) = Answer::decode(answer).map_err(WorkerFailure::Model)?;
            let reply = QuestionReply::new(answer, captured);
            Ok((Response::Question(Box::new(reply)), retire))
        }
        reply => frames
            .decode_reply(reply, request.scope().epoch, last_frame_token)
            .map_err(Into::into),
    }
}

fn validate_request_reply(
    reply: &Incoming,
    request: &PreparedRequest,
    state: &CallState,
) -> Result<(), Failure> {
    let scope = request.scope();
    match reply {
        Incoming::Control(control) => {
            if let Some(id) = control.request_id()
                && (control.epoch(), id) != (scope.epoch, scope.id)
            {
                return Err(WorkerFailure::Protocol(ProtocolViolation::UnrequestedReply).into());
            }
            if let ControlBody::Reply(reply) = control.body() {
                reply
                    .validate_for(request.operation())
                    .map_err(WorkerFailure::Model)?;
                return Ok(());
            }
            check_response_role(reply, request, state)
        }
        Incoming::Block { epoch, id, .. }
            if (*epoch, *id) == (scope.epoch, scope.id)
                && matches!(request.operation(), WireOperation::Block { .. }) =>
        {
            Ok(())
        }
        Incoming::Block { .. } => {
            Err(WorkerFailure::Protocol(ProtocolViolation::BlockReplyForOtherRequest).into())
        }
    }
}

fn check_response_role(
    reply: &Incoming,
    request: &PreparedRequest,
    state: &CallState,
) -> Result<(), Failure> {
    let Incoming::Control(control) = reply else {
        return Ok(());
    };
    match control.body() {
        ControlBody::TransferExpired { stream } => {
            if request.active_outgoing_stream(state.sent_stream())? != Some(*stream) {
                return Err(
                    WorkerFailure::Protocol(ProtocolViolation::ExpiryForUnwrittenStream).into(),
                );
            }
            Err(Failure::Deadline)
        }
        ControlBody::Reply(_) => Ok(()),
        _ => Err(WorkerFailure::Protocol(ProtocolViolation::NotAReply).into()),
    }
}
