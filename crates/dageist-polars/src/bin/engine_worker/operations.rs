//! The worker's serial native operation lane.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    Epoch, ModelError, NativePath, RequestId, WireColumnDescription, WireEngineError,
    WireInputDescription, WireInputError, WireOperation, WirePreview, WireQuery, WireReply,
    WireResult, WireScalar, WireSchema, WireTableMetadata,
};
use dageist_engine_contract::{
    Block, ConnectedColumn, Engine, EngineError, FileFormat, Frame, InputError, Inputs,
    OperationResult, ParquetTable, RequestContext, SampleSpec, Table, TimeZonePolicy, WorkingRows,
};
use dageist_polars::{InProcessEngine, PolarsSession};

use super::{
    Event, Lifecycle, WorkerError,
    dispatch::reply,
    input_bindings, questions,
    resources::{PinnedTable, Resources},
    send_event,
    transport::{BlockPacket, FirstWriteClaim, WriteCommand},
};

pub(super) const MAX_QUESTIONS: usize = 256;

pub(super) enum Operation {
    AskBatch(Vec<WireQuery>),
    Scan {
        path: PathBuf,
        format: FileFormat,
    },
    Schema(Result<Frame, EngineError>),
    Columns(Result<Frame, EngineError>),
    WorkingRows {
        frame: Result<Frame, EngineError>,
        rows: usize,
        stop: StopSignal,
    },
    RenderPreview(Result<WorkingRows, EngineError>),
    ReadColumn {
        frame: Result<Frame, InputError>,
        column: String,
    },
    ReadParameter {
        dtype: String,
        text: String,
    },
    DescribeInputs(Result<Inputs, InputError>),
    GenerateSample {
        directory: PathBuf,
        spec: SampleSpec,
    },
    LoadKeys {
        directory: PathBuf,
        key_column: String,
        keys: u32,
    },
    OpenParquet {
        directory: PathBuf,
    },
    TableMetadata(Result<PinnedTable, EngineError>),
    Block {
        table: Result<PinnedTable, EngineError>,
        offset: usize,
        length: usize,
        columns: Vec<String>,
    },
}

#[derive(Clone, Default)]
pub(super) struct StopSignal(Arc<AtomicBool>);

impl StopSignal {
    pub(super) fn request(&self) -> bool {
        !self.0.swap(true, Ordering::AcqRel)
    }

    pub(super) fn requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

impl Operation {
    pub(super) fn admit(operation: WireOperation, frames: &Resources) -> Result<Self, WorkerError> {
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
            WireOperation::Schema { frame } => Ok(Self::Schema(frames.frame(frame)?)),
            WireOperation::Columns { frame } => Ok(Self::Columns(frames.frame(frame)?)),
            WireOperation::WorkingRows { frame, rows } => {
                let rows = usize::try_from(rows).map_err(|_| {
                    WorkerError::Model(ModelError::Invalid {
                        field: "working row count",
                        detail: "does not fit the receiving platform".to_owned(),
                    })
                })?;
                Ok(Self::WorkingRows {
                    frame: frames.frame(frame)?,
                    rows,
                    stop: StopSignal::default(),
                })
            }
            WireOperation::RenderPreview { rows } => {
                Ok(Self::RenderPreview(frames.working_rows(rows)?))
            }
            WireOperation::ReadColumn { frame, column } => Ok(Self::ReadColumn {
                frame: frames.frame(frame)?.map_err(InputError::Unreadable),
                column,
            }),
            WireOperation::ReadParameter { dtype, text } => Ok(Self::ReadParameter { dtype, text }),
            WireOperation::DescribeInputs(inputs) => {
                Ok(Self::DescribeInputs(input_bindings::admit(inputs, frames)?))
            }
            WireOperation::GenerateSample { directory, spec } => Ok(Self::GenerateSample {
                directory: directory.into_path().map_err(WorkerError::Model)?,
                spec: spec.into(),
            }),
            WireOperation::LoadKeys {
                directory,
                key_column,
                keys,
            } => Ok(Self::LoadKeys {
                directory: directory.into_path().map_err(WorkerError::Model)?,
                key_column,
                keys,
            }),
            WireOperation::OpenParquet { directory } => Ok(Self::OpenParquet {
                directory: directory.into_path().map_err(WorkerError::Model)?,
            }),
            WireOperation::TableMetadata { table } => Ok(Self::TableMetadata(frames.table(table)?)),
            WireOperation::Block {
                table,
                offset,
                length,
                columns,
            } => Ok(Self::Block {
                table: frames.table(table)?,
                offset: block_index("block offset", offset)?,
                length: block_index("block length", length)?,
                columns,
            }),
            _ => Err(WorkerError::Protocol(
                "the worker does not support this operation",
            )),
        }
    }

    pub(super) fn is_empty_batch(&self) -> bool {
        matches!(self, Self::AskBatch(questions) if questions.is_empty())
    }

    pub(super) fn stop(&self) -> Option<&StopSignal> {
        match self {
            Self::WorkingRows { stop, .. } => Some(stop),
            _ => None,
        }
    }

    fn requires_native(&self) -> bool {
        matches!(
            self,
            Self::AskBatch(_)
                | Self::Scan { .. }
                | Self::Schema(Ok(_))
                | Self::Columns(Ok(_))
                | Self::WorkingRows { frame: Ok(_), .. }
                | Self::RenderPreview(Ok(_))
                | Self::ReadColumn { frame: Ok(_), .. }
                | Self::ReadParameter { .. }
                | Self::DescribeInputs(Ok(_))
                | Self::GenerateSample { .. }
                | Self::LoadKeys { .. }
                | Self::OpenParquet { .. }
                | Self::TableMetadata(Ok(_))
                | Self::Block { table: Ok(_), .. }
        )
    }

    pub(super) fn expired(&self) -> WireReply {
        match self {
            Self::AskBatch(queries) => WireReply::AskBatch(questions::deadline_answers(queries)),
            Self::Scan { .. } => WireReply::Scan(WireResult::Engine(deadline_error())),
            Self::Schema(_) => WireReply::Schema(WireResult::Engine(deadline_error())),
            Self::Columns(_) => WireReply::Columns(WireResult::Engine(deadline_error())),
            Self::WorkingRows { .. } => {
                WireReply::WorkingRows(WireResult::Engine(deadline_error()))
            }
            Self::ReadColumn { .. } => WireReply::ReadColumn(WireResult::Engine(deadline_error())),
            Self::ReadParameter { .. } => {
                WireReply::ReadParameter(WireResult::Engine(deadline_error()))
            }
            Self::DescribeInputs(_) => {
                WireReply::DescribeInputs(WireResult::Engine(deadline_error()))
            }
            Self::RenderPreview(_) => {
                WireReply::RenderPreview(WireResult::Engine(deadline_error()))
            }
            Self::GenerateSample { .. } => {
                WireReply::GenerateSample(WireResult::Engine(deadline_error()))
            }
            Self::LoadKeys { .. } => WireReply::LoadKeys(WireResult::Engine(deadline_error())),
            Self::OpenParquet { .. } => {
                WireReply::OpenParquet(WireResult::Engine(deadline_error()))
            }
            Self::TableMetadata(_) => {
                WireReply::TableMetadata(WireResult::Engine(deadline_error()))
            }
            Self::Block { .. } => WireReply::Block(WireResult::Engine(deadline_error())),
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
            Self::WorkingRows { frame, rows, stop } => {
                let resolved = frame.map_err(QueryError::Rejected).and_then(|frame| {
                    engine.working_rows(context, &frame, rows, &|| stop.requested())
                });
                return Ok(Outcome::Materialized(resolved));
            }
            Self::RenderPreview(rows) => WireReply::RenderPreview(wire_result(
                rows.map_err(QueryError::Rejected)
                    .and_then(|rows| engine.render_preview(context, &rows)),
                |preview| Ok::<_, ModelError>(WirePreview::from_model(&preview)),
            )?),
            Self::ReadColumn { frame, column } => {
                let read = frame
                    .map_err(QueryError::Rejected)
                    .and_then(|frame| engine.read_column(context, &frame, &column));
                return Ok(Outcome::Connected(read));
            }
            Self::ReadParameter { dtype, text } => WireReply::ReadParameter(wire_input_result(
                engine.read_parameter(context, &dtype, &text),
                |scalar| WireScalar::from_model(&scalar),
            )?),
            Self::DescribeInputs(inputs) => WireReply::DescribeInputs(wire_input_result(
                inputs
                    .map_err(QueryError::Rejected)
                    .and_then(|inputs| engine.describe_inputs(context, &inputs)),
                |descriptions| {
                    descriptions
                        .iter()
                        .map(WireInputDescription::from_model)
                        .collect()
                },
            )?),
            Self::GenerateSample { directory, spec } => WireReply::GenerateSample(wire_result(
                engine.generate_sample(context, &directory, spec),
                |paths| {
                    paths
                        .iter()
                        .map(|path| NativePath::from_path(path))
                        .collect()
                },
            )?),
            Self::LoadKeys {
                directory,
                key_column,
                keys,
            } => {
                return Ok(Outcome::LoadedKeys(engine.load_keys(
                    context,
                    &directory,
                    &key_column,
                    keys,
                )));
            }
            Self::OpenParquet { directory } => {
                return Ok(Outcome::OpenedParquet(
                    engine.open_parquet(context, &directory),
                ));
            }
            Self::TableMetadata(table) => WireReply::TableMetadata(wire_result(
                table
                    .map_err(QueryError::Rejected)
                    .and_then(|table| engine.table_metadata(context, table.as_ref())),
                |metadata| WireTableMetadata::from_model(&metadata),
            )?),
            Self::Block {
                table,
                offset,
                length,
                columns,
            } => {
                let table = match table {
                    Ok(table) => table,
                    Err(error) => {
                        return Ok(Outcome::Reply(WireReply::Block(WireResult::Rejected(
                            WireEngineError::from_model(&error),
                        ))));
                    }
                };
                let started = Instant::now();
                let result = engine.block(context, table.as_ref(), offset, length, &columns);
                let build_duration = started.elapsed();
                match result {
                    Ok(block) => {
                        return Ok(Outcome::Block {
                            block,
                            build_duration,
                        });
                    }
                    Err(QueryError::Rejected(error)) => {
                        WireReply::Block(WireResult::Rejected(WireEngineError::from_model(&error)))
                    }
                    Err(QueryError::Engine(error)) => {
                        WireReply::Block(WireResult::Engine(WireEngineError::from_model(&error)))
                    }
                }
            }
        };
        Ok(Outcome::Reply(reply))
    }
}

fn block_index(field: &'static str, index: u64) -> Result<usize, WorkerError> {
    usize::try_from(index).map_err(|_| {
        WorkerError::Model(ModelError::Invalid {
            field,
            detail: "does not fit the receiving platform".to_owned(),
        })
    })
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
    Materialized(OperationResult<Option<WorkingRows>>),
    Connected(InputResult<ConnectedColumn>),
    LoadedKeys(OperationResult<Table>),
    OpenedParquet(OperationResult<ParquetTable>),
    Block {
        block: Block,
        build_duration: Duration,
    },
}

impl Outcome {
    pub(super) fn working_rows_retirement(&self) -> Option<WireReply> {
        let Self::Materialized(Err(QueryError::Engine(error))) = self else {
            return None;
        };
        Some(WireReply::WorkingRows(WireResult::Engine(
            WireEngineError::from_model(error),
        )))
    }

    pub(super) fn into_write(
        self,
        frames: &mut Resources,
        epoch: Epoch,
        id: RequestId,
        first_write: Option<FirstWriteClaim>,
    ) -> Result<WriteCommand, WorkerError> {
        let body = match self {
            Self::Reply(reply) => Ok(reply),
            Self::Scanned(result) => {
                wire_result(result, |frame| frames.issue_frame(frame)).map(WireReply::Scan)
            }
            Self::Materialized(result) => wire_result(result, |rows| {
                rows.map(|rows| frames.issue_rows(rows)).transpose()
            })
            .map(WireReply::WorkingRows),
            Self::Connected(result) => {
                wire_input_result(result, |column| frames.issue_column(column))
                    .map(WireReply::ReadColumn)
            }
            Self::LoadedKeys(result) => wire_result(result, |table| {
                frames.issue_table(PinnedTable::Window(table))
            })
            .map(WireReply::LoadKeys),
            Self::OpenedParquet(result) => wire_result(result, |table| {
                frames.issue_table(PinnedTable::Stored(table))
            })
            .map(WireReply::OpenParquet),
            Self::Block {
                block,
                build_duration,
            } => {
                return BlockPacket::new(epoch, id, block, build_duration).map(WriteCommand::Block);
            }
        }?;
        reply(epoch, id, body).map(|control| WriteCommand::Control(control, first_write))
    }
}

type InputResult<T> = Result<T, QueryError<InputError>>;

fn wire_result<T, W, E>(
    result: OperationResult<T>,
    success: impl FnOnce(T) -> Result<W, E>,
) -> Result<WireResult<W, WireEngineError>, E> {
    wire_query_result(result, success, WireEngineError::from_model)
}

fn wire_input_result<T, W, E>(
    result: InputResult<T>,
    success: impl FnOnce(T) -> Result<W, E>,
) -> Result<WireResult<W, WireInputError>, E> {
    wire_query_result(result, success, WireInputError::from_model)
}

fn wire_query_result<T, W, E, Rejected, WireRejected>(
    result: Result<T, QueryError<Rejected>>,
    success: impl FnOnce(T) -> Result<W, E>,
    rejected: impl FnOnce(&Rejected) -> WireRejected,
) -> Result<WireResult<W, WireRejected>, E> {
    match result {
        Ok(value) => success(value).map(WireResult::Value),
        Err(QueryError::Rejected(error)) => Ok(WireResult::Rejected(rejected(&error))),
        Err(QueryError::Engine(error)) => {
            Ok(WireResult::Engine(WireEngineError::from_model(&error)))
        }
    }
}

pub(super) fn run(
    jobs: impl IntoIterator<Item = Job>,
    events: &SyncSender<Event>,
    lifecycle: &Lifecycle,
    policy: TimeZonePolicy,
) {
    let engine = InProcessEngine::new();
    let mut session = None;
    for job in jobs {
        let answer = if let Err(error) = job.context.check() {
            if job.operation.stop().is_some() {
                Ok(Outcome::Materialized(Err(QueryError::Engine(error))))
            } else {
                Ok(Outcome::Reply(job.operation.expired()))
            }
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use dageist_engine_contract::wire::WireSampleSpec;

    use super::*;

    fn generate_sample(resources: &Resources) -> Operation {
        Operation::admit(
            WireOperation::GenerateSample {
                directory: NativePath::from_path(Path::new("")).expect("native path"),
                spec: WireSampleSpec {
                    keys: 1,
                    filler_columns: 2,
                },
            },
            resources,
        )
        .expect("admit the native sample operation")
    }

    #[test]
    fn generate_sample_preserves_the_native_rejection() {
        let resources = Resources::new(Epoch::new(1).unwrap());
        let engine = InProcessEngine::new();
        let outcome = generate_sample(&resources)
            .execute(&engine, &RequestContext::local(), TimeZonePolicy::Validate)
            .expect("encode the native result");
        let Outcome::Reply(WireReply::GenerateSample(WireResult::Rejected(error))) = outcome else {
            panic!("expected a rejected sample destination");
        };
        let error = error.into_model();
        assert!(error.is_invalid_request());
        assert_eq!(
            error.to_string(),
            "generating sample documents: the sample directory has no name"
        );
    }

    #[test]
    fn generate_sample_preserves_the_worker_request_context_and_reply_kind() {
        let resources = Resources::new(Epoch::new(1).unwrap());
        let engine = InProcessEngine::new();
        let request = RequestContext::local();
        request.cancel();
        let outcome = generate_sample(&resources)
            .execute(&engine, &request, TimeZonePolicy::Validate)
            .expect("encode the native result");
        let Outcome::Reply(WireReply::GenerateSample(WireResult::Engine(error))) = outcome else {
            panic!("expected a cancelled sample request");
        };
        assert!(error.into_model().is_cancelled());

        let WireReply::GenerateSample(WireResult::Engine(error)) =
            generate_sample(&resources).expired()
        else {
            panic!("expected a sample deadline reply");
        };
        assert!(error.into_model().is_deadline_exceeded());
    }
}
