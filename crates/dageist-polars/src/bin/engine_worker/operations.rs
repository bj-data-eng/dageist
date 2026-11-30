//! The worker's serial native operation lane.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, SyncSender};

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    ModelError, WireColumnDescription, WireEngineError, WireOperation, WireQuery, WireReply,
    WireResult, WireSchema,
};
use dageist_engine_contract::{
    Engine, EngineError, FileFormat, Frame, OperationResult, RequestContext, TimeZonePolicy,
};
use dageist_polars::{InProcessEngine, PolarsSession};

use super::{Event, Lifecycle, WorkerError, frames::Frames, questions, send_event};

pub(super) const MAX_QUESTIONS: usize = 256;

pub(super) enum Operation {
    AskBatch(Vec<WireQuery>),
    Scan { path: PathBuf, format: FileFormat },
    Schema(Result<Frame, EngineError>),
    Columns(Result<Frame, EngineError>),
}

impl Operation {
    pub(super) fn admit(operation: WireOperation, frames: &Frames) -> Result<Self, WorkerError> {
        match operation {
            WireOperation::AskBatch(questions) => {
                if questions.len() > MAX_QUESTIONS {
                    return Err(WorkerError::Protocol("AskBatch has too many questions"));
                }
                Ok(Self::AskBatch(questions))
            }
            WireOperation::Scan { path, format } => Ok(Self::Scan {
                path: path.into_path().map_err(WorkerError::Model)?,
                format: format.into(),
            }),
            WireOperation::Schema { frame } => Ok(Self::Schema(frames.resolve(frame)?)),
            WireOperation::Columns { frame } => Ok(Self::Columns(frames.resolve(frame)?)),
            _ => Err(WorkerError::Protocol(
                "the worker does not support this operation",
            )),
        }
    }

    pub(super) fn is_empty_batch(&self) -> bool {
        matches!(self, Self::AskBatch(questions) if questions.is_empty())
    }

    fn requires_native(&self) -> bool {
        matches!(
            self,
            Self::AskBatch(_) | Self::Scan { .. } | Self::Schema(Ok(_)) | Self::Columns(Ok(_))
        )
    }

    pub(super) fn expired(&self) -> WireReply {
        match self {
            Self::AskBatch(queries) => WireReply::AskBatch(questions::deadline_answers(queries)),
            Self::Scan { .. } => WireReply::Scan(WireResult::Engine(deadline_error())),
            Self::Schema(_) => WireReply::Schema(WireResult::Engine(deadline_error())),
            Self::Columns(_) => WireReply::Columns(WireResult::Engine(deadline_error())),
        }
    }

    fn execute(
        self,
        engine: &InProcessEngine,
        context: &RequestContext,
        policy: TimeZonePolicy,
    ) -> Result<Outcome, ModelError> {
        let reply = match self {
            Self::AskBatch(queries) => WireReply::AskBatch(
                queries
                    .into_iter()
                    .map(|query| query.execute(engine, context, policy))
                    .collect::<Result<_, _>>()?,
            ),
            Self::Scan { path, format } => {
                return Ok(Outcome::Scanned(engine.scan(context, &path, format)));
            }
            Self::Schema(frame) => WireReply::Schema(wire_result(
                frame
                    .map_err(QueryError::Rejected)
                    .and_then(|frame| engine.schema(context, &frame)),
                |schema| WireSchema::from_model(&schema),
            )?),
            Self::Columns(frame) => WireReply::Columns(wire_result(
                frame
                    .map_err(QueryError::Rejected)
                    .and_then(|frame| engine.columns(context, &frame)),
                |columns| {
                    Ok::<_, ModelError>(columns.iter().map(WireColumnDescription::from).collect())
                },
            )?),
        };
        Ok(Outcome::Reply(reply))
    }
}

fn deadline_error() -> WireEngineError {
    WireEngineError::from_model(&EngineError::deadline_exceeded("engine request"))
}

pub(super) struct Job {
    pub(super) operation: Operation,
    pub(super) context: RequestContext,
}

pub(super) enum Outcome {
    Reply(WireReply),
    Scanned(OperationResult<Frame>),
}

impl Outcome {
    pub(super) fn into_reply(self, frames: &mut Frames) -> Result<WireReply, WorkerError> {
        match self {
            Self::Reply(reply) => Ok(reply),
            Self::Scanned(result) => {
                wire_result(result, |frame| frames.issue(frame)).map(WireReply::Scan)
            }
        }
    }
}

fn wire_result<T, W, E>(
    result: OperationResult<T>,
    success: impl FnOnce(T) -> Result<W, E>,
) -> Result<WireResult<W, WireEngineError>, E> {
    match result {
        Ok(value) => success(value).map(WireResult::Value),
        Err(QueryError::Rejected(error)) => {
            Ok(WireResult::Rejected(WireEngineError::from_model(&error)))
        }
        Err(QueryError::Engine(error)) => {
            Ok(WireResult::Engine(WireEngineError::from_model(&error)))
        }
    }
}

pub(super) fn run(
    jobs: Receiver<Job>,
    events: &SyncSender<Event>,
    lifecycle: &Lifecycle,
    policy: TimeZonePolicy,
) {
    let engine = InProcessEngine::new();
    let mut session = None;
    while let Ok(job) = jobs.recv() {
        let answer = if job.context.check().is_err() {
            Ok(Outcome::Reply(job.operation.expired()))
        } else {
            if session.is_none() && job.operation.requires_native() {
                session = Some(PolarsSession::start());
            }
            job.operation.execute(&engine, &job.context, policy)
        };
        lifecycle.finish_native();
        if !send_event(events, lifecycle, Event::Answered(answer)) {
            return;
        }
    }
}
