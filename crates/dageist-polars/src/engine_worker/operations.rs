//! The worker's serial native operation lane.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{InProcessEngine, PolarsSession};
use dageist_engine_contract::limits::{self, Limit};
use dageist_engine_contract::polars::QueryError;
#[cfg(test)]
use dageist_engine_contract::wire::RequestId;
use dageist_engine_contract::wire::{
    MAX_OUTSTANDING_REQUESTS, ModelError, NativePath, OperationKind, WireCall,
    WireColumnDescription, WireEngineError, WireInputDescription, WireInputError, WireOperation,
    WirePreview, WireQuery, WireReply, WireResult, WireScalar, WireSchema, WireTableMetadata,
};
use dageist_engine_contract::{
    Block, ConnectedColumn, EngineError, FileFormat, Frame, FrameColumns, FrameRows, FrameScans,
    FrameSchemas, InputError, InputReads, Inputs, OperationResult, ParquetTable, PolarsPanic,
    Previews, RequestContext, SampleSpec, SampleTables, Schema, StoredTables, Table,
    TimeZonePolicy, WorkingRows,
};

use super::{
    Event, PANIC_EXIT_STATUS, WorkerError, input_bindings,
    lifecycle::NativePermit,
    memory, panics,
    resources::{PinnedTable, Resources},
    send_event,
};

#[cfg(test)]
pub(super) type WorkingRowsObserver = fn(RequestId, &RequestContext);

pub(super) enum Operation {
    /// A request the engine refused before doing any work, for asking more than it allows.
    Refused(Refusal),
    Document(Box<super::document::Execution>),
    Ask(WireQuery),
    /// A question the dispatcher answers itself, at once, whatever native work is running.
    Memory,
    Scan {
        path: PathBuf,
        format: FileFormat,
    },
    ReadFile {
        reader: WireCall,
        path: PathBuf,
    },
    EmptyFrame,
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
    ParseParameter {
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

/// The refusal of a request that asks for more than the engine allows, in the reply of the
/// operation it refused.
pub(super) enum Refusal {
    Scan(WireEngineError),
    ReadFile(WireEngineError),
    EmptyFrame(WireEngineError),
    /// The collection keeps the stop signal an admitted one has, as its caller settles it.
    WorkingRows(WireEngineError, StopSignal),
    ReadColumn(WireInputError),
    LoadKeys(WireEngineError),
    OpenParquet(WireEngineError),
    Block(WireEngineError),
    GenerateSample(WireEngineError),
}

impl Refusal {
    /// Holds an operation to what it may ask of the engine, given the leases the engine keeps.
    ///
    /// A request to make a lease is refused when the engine keeps as many as it may. A window,
    /// working rows and a block are held to their own limits before that.
    fn of(operation: &WireOperation, resources: &Resources) -> Option<Self> {
        let refused = |error: EngineError| WireEngineError::from_model(&error);
        match operation {
            WireOperation::Scan { .. } => resources
                .admit_lease()
                .err()
                .map(|error| Self::Scan(refused(error))),
            WireOperation::ReadFile { .. } => resources
                .admit_lease()
                .err()
                .map(|error| Self::ReadFile(refused(error))),
            WireOperation::EmptyFrame => resources
                .admit_lease()
                .err()
                .map(|error| Self::EmptyFrame(refused(error))),
            WireOperation::WorkingRows { rows, .. } => Limit::WorkingRows
                .check(*rows)
                .and_then(|()| resources.admit_lease())
                .and_then(|()| resources.admit_working_rows())
                .err()
                .map(|error| Self::WorkingRows(refused(error), StopSignal::default())),
            WireOperation::ReadColumn { .. } => resources.admit_lease().err().map(|error| {
                Self::ReadColumn(WireInputError::from_model(&InputError::Unreadable(error)))
            }),
            WireOperation::LoadKeys { keys, .. } => limits::check_working_window_keys(*keys)
                .and_then(|()| resources.admit_lease())
                .and_then(|()| resources.admit_working_window())
                .err()
                .map(|error| Self::LoadKeys(refused(error))),
            WireOperation::OpenParquet { .. } => resources
                .admit_lease()
                .err()
                .map(|error| Self::OpenParquet(refused(error))),
            WireOperation::Block { length, .. } => Limit::BlockRows
                .check(*length)
                .err()
                .map(|error| Self::Block(refused(error))),
            WireOperation::GenerateSample { spec, .. } => limits::check_sample((*spec).into())
                .err()
                .map(|error| Self::GenerateSample(refused(error))),
            // These ask for no lease and name no size to hold to a limit.
            WireOperation::Schema { .. }
            | WireOperation::Columns { .. }
            | WireOperation::RenderPreview { .. }
            | WireOperation::ParseParameter { .. }
            | WireOperation::DescribeInputs(_)
            | WireOperation::TableMetadata { .. }
            | WireOperation::Document(_)
            | WireOperation::Ask(_)
            | WireOperation::Memory => None,
        }
    }

    fn reply(&self) -> WireReply {
        match self {
            Self::Scan(error) => WireReply::Scan(WireResult::Rejected(error.clone())),
            Self::ReadFile(error) => WireReply::ReadFile(WireResult::Rejected(error.clone())),
            Self::EmptyFrame(error) => WireReply::EmptyFrame(WireResult::Rejected(error.clone())),
            Self::WorkingRows(error, _) => {
                WireReply::WorkingRows(WireResult::Rejected(error.clone()))
            }
            Self::ReadColumn(error) => WireReply::ReadColumn(WireResult::Rejected(error.clone())),
            Self::LoadKeys(error) => WireReply::LoadKeys(WireResult::Rejected(error.clone())),
            Self::OpenParquet(error) => WireReply::OpenParquet(WireResult::Rejected(error.clone())),
            Self::Block(error) => WireReply::Block(WireResult::Rejected(error.clone())),
            Self::GenerateSample(error) => {
                WireReply::GenerateSample(WireResult::Rejected(error.clone()))
            }
        }
    }

    /// The stop signal of a refused collection, which its caller settles as it does an admitted
    /// one.
    fn stop(&self) -> Option<&StopSignal> {
        match self {
            Self::WorkingRows(_, stop) => Some(stop),
            Self::Scan(_)
            | Self::ReadFile(_)
            | Self::EmptyFrame(_)
            | Self::ReadColumn(_)
            | Self::LoadKeys(_)
            | Self::OpenParquet(_)
            | Self::Block(_)
            | Self::GenerateSample(_) => None,
        }
    }

    fn kind(&self) -> OperationKind {
        match self {
            Self::Scan(_) => OperationKind::Scan,
            Self::ReadFile(_) => OperationKind::ReadFile,
            Self::EmptyFrame(_) => OperationKind::EmptyFrame,
            Self::WorkingRows(..) => OperationKind::WorkingRows,
            Self::ReadColumn(_) => OperationKind::ReadColumn,
            Self::LoadKeys(_) => OperationKind::LoadKeys,
            Self::OpenParquet(_) => OperationKind::OpenParquet,
            Self::Block(_) => OperationKind::Block,
            Self::GenerateSample(_) => OperationKind::GenerateSample,
        }
    }
}

pub(super) enum SchemaResolutionLookup {
    Schema(Frame),
    Ask(WireQuery),
}

impl SchemaResolutionLookup {
    pub(super) fn answer(
        self,
        engine: &InProcessEngine,
        context: &RequestContext,
        policy: TimeZonePolicy,
    ) -> Result<WireReply, ModelError> {
        match self {
            Self::Schema(frame) => schema_reply(engine.schema(context, &frame)),
            Self::Ask(question) => {
                if context.check().is_err() {
                    return Ok(WireReply::Ask(question.deadline_answer()));
                }
                question_reply(question, engine, context, policy)
            }
        }
    }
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
        if let Some(refusal) = Refusal::of(&operation, frames) {
            return Ok(Self::Refused(refusal));
        }
        match operation {
            WireOperation::Document(request) => Ok(Self::Document(Box::new(
                super::document::Execution::admit(request, frames)?,
            ))),
            WireOperation::Ask(question) => Ok(Self::Ask(question)),
            WireOperation::Memory => Ok(Self::Memory),
            WireOperation::Scan { path, format } => Ok(Self::Scan {
                path: path.into_path().map_err(WorkerError::Model)?,
                format: format.into(),
            }),
            WireOperation::ReadFile { reader, path } => Ok(Self::ReadFile {
                reader,
                path: path.into_path().map_err(WorkerError::Model)?,
            }),
            WireOperation::EmptyFrame => Ok(Self::EmptyFrame),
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
            WireOperation::ParseParameter { dtype, text } => {
                Ok(Self::ParseParameter { dtype, text })
            }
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
        }
    }

    /// The reply of an operation that has nothing to run, which the dispatcher gives itself
    /// instead of handing the operation to a native lane: it is the same whatever else is
    /// running, so it neither waits for a lane nor holds one.
    pub(super) fn inline_reply(&self) -> Option<WireReply> {
        match self {
            Self::Memory => Some(memory_reply()),
            Self::Refused(_)
            | Self::Document(_)
            | Self::Ask(_)
            | Self::Scan { .. }
            | Self::ReadFile { .. }
            | Self::EmptyFrame
            | Self::Schema(_)
            | Self::Columns(_)
            | Self::WorkingRows { .. }
            | Self::RenderPreview(_)
            | Self::ReadColumn { .. }
            | Self::ParseParameter { .. }
            | Self::DescribeInputs(_)
            | Self::GenerateSample { .. }
            | Self::LoadKeys { .. }
            | Self::OpenParquet { .. }
            | Self::TableMetadata(_)
            | Self::Block { .. } => None,
        }
    }

    pub(super) fn stop(&self) -> Option<&StopSignal> {
        match self {
            Self::WorkingRows { stop, .. } => Some(stop),
            Self::Refused(refusal) => refusal.stop(),
            Self::Document(_)
            | Self::Ask(_)
            | Self::Memory
            | Self::Scan { .. }
            | Self::ReadFile { .. }
            | Self::EmptyFrame
            | Self::Schema(_)
            | Self::Columns(_)
            | Self::RenderPreview(_)
            | Self::ReadColumn { .. }
            | Self::ParseParameter { .. }
            | Self::DescribeInputs(_)
            | Self::GenerateSample { .. }
            | Self::LoadKeys { .. }
            | Self::OpenParquet { .. }
            | Self::TableMetadata(_)
            | Self::Block { .. } => None,
        }
    }

    pub(super) fn schema_resolution_stop(&self) -> Option<&StopSignal> {
        match self {
            Self::Document(document) => document.schema_resolution_stop(),
            Self::Refused(_)
            | Self::Ask(_)
            | Self::Memory
            | Self::Scan { .. }
            | Self::ReadFile { .. }
            | Self::EmptyFrame
            | Self::Schema(_)
            | Self::Columns(_)
            | Self::WorkingRows { .. }
            | Self::RenderPreview(_)
            | Self::ReadColumn { .. }
            | Self::ParseParameter { .. }
            | Self::DescribeInputs(_)
            | Self::GenerateSample { .. }
            | Self::LoadKeys { .. }
            | Self::OpenParquet { .. }
            | Self::TableMetadata(_)
            | Self::Block { .. } => None,
        }
    }

    /// Whether running the operation needs the native session, which starts with its first use.
    ///
    /// An operation that was refused, answered inline, or whose handle did not resolve runs
    /// nothing native, so each operation says so for itself.
    fn requires_native(&self) -> bool {
        match self {
            Self::Document(document) => document.requires_native(),
            Self::Refused(_) | Self::Memory => false,
            Self::Ask(_)
            | Self::Scan { .. }
            | Self::ReadFile { .. }
            | Self::EmptyFrame
            | Self::ParseParameter { .. }
            | Self::GenerateSample { .. }
            | Self::LoadKeys { .. }
            | Self::OpenParquet { .. } => true,
            Self::Schema(frame) | Self::Columns(frame) => frame.is_ok(),
            Self::WorkingRows { frame, .. } => frame.is_ok(),
            Self::RenderPreview(rows) => rows.is_ok(),
            Self::ReadColumn { frame, .. } => frame.is_ok(),
            Self::DescribeInputs(inputs) => inputs.is_ok(),
            Self::TableMetadata(table) | Self::Block { table, .. } => table.is_ok(),
        }
    }

    /// What the operation is, as the wire names it.
    /// What answers this operation should Polars panic while it runs.
    fn failing(&self) -> Failing {
        match self {
            Self::Ask(question) => Failing::Question(question.clone()),
            other => Failing::Operation(other.kind()),
        }
    }

    fn kind(&self) -> OperationKind {
        match self {
            Self::Refused(refusal) => refusal.kind(),
            Self::Document(_) => OperationKind::Document,
            Self::Ask(_) => OperationKind::Ask,
            Self::Memory => OperationKind::Memory,
            Self::Scan { .. } => OperationKind::Scan,
            Self::ReadFile { .. } => OperationKind::ReadFile,
            Self::EmptyFrame => OperationKind::EmptyFrame,
            Self::Schema(_) => OperationKind::Schema,
            Self::Columns(_) => OperationKind::Columns,
            Self::WorkingRows { .. } => OperationKind::WorkingRows,
            Self::RenderPreview(_) => OperationKind::RenderPreview,
            Self::ReadColumn { .. } => OperationKind::ReadColumn,
            Self::ParseParameter { .. } => OperationKind::ParseParameter,
            Self::DescribeInputs(_) => OperationKind::DescribeInputs,
            Self::GenerateSample { .. } => OperationKind::GenerateSample,
            Self::LoadKeys { .. } => OperationKind::LoadKeys,
            Self::OpenParquet { .. } => OperationKind::OpenParquet,
            Self::TableMetadata(_) => OperationKind::TableMetadata,
            Self::Block { .. } => OperationKind::Block,
        }
    }

    /// The reply of the operation when its request runs out of time, as the wire defines it.
    pub(super) fn expired(&self) -> WireReply {
        match self {
            // A question answers a deadline in the role of its own question.
            Self::Ask(question) => WireReply::Ask(question.deadline_answer()),
            // The memory has no deadline to miss: the worker answers it at once.
            Self::Memory => memory_reply(),
            // Every other operation answers a deadline in the reply its definition names.
            _ => self
                .kind()
                .deadline_reply()
                .expect("the definition of an operation names the reply to its deadline"),
        }
    }

    fn execute(
        self,
        engine: &InProcessEngine,
        context: &RequestContext,
        policy: TimeZonePolicy,
        #[cfg(test)] checkpoint: Option<(RequestId, WorkingRowsObserver)>,
    ) -> Result<Outcome, ModelError> {
        let reply = match self {
            Self::Refused(refusal) => refusal.reply(),
            Self::Document(document) => {
                return Ok(Outcome::Document(document.execute(engine, context, policy)));
            }
            Self::Ask(question) => question_reply(question, engine, context, policy)?,
            Self::Memory => memory_reply(),
            Self::Scan { path, format } => {
                return Ok(Outcome::Scanned(engine.scan(context, &path, format)));
            }
            Self::ReadFile { reader, path } => {
                let reader = reader.into_model(policy)?;
                return Ok(Outcome::Read(engine.read_file(context, &reader, &path)));
            }
            Self::EmptyFrame => return Ok(Outcome::EmptyFrame(engine.empty_frame(context))),
            Self::Schema(frame) => schema_reply(
                frame
                    .map_err(QueryError::Rejected)
                    .and_then(|frame| engine.schema(context, &frame)),
            )?,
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
                    engine.working_rows(context, &frame, rows, &|| {
                        #[cfg(test)]
                        if let Some((id, observe)) = checkpoint {
                            observe(id, context);
                        }
                        stop.requested()
                    })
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
            Self::ParseParameter { dtype, text } => WireReply::ParseParameter(wire_input_result(
                engine.parse_parameter(context, &dtype, &text),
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

pub(super) fn parked_deadline(operation: &WireOperation) -> Result<WireReply, WorkerError> {
    Ok(operation.deadline_reply().unwrap_or_else(memory_reply))
}

/// The reply of an operation that has no deadline to miss: the worker's memory, read as asked.
fn memory_reply() -> WireReply {
    WireReply::Memory(memory::report().into())
}

pub(super) struct Job {
    pub(super) permit: NativePermit,
    pub(super) operation: Operation,
    pub(super) context: RequestContext,
    pub(super) decisions: Option<mpsc::Receiver<super::document::GateCommand>>,
}

pub(super) enum Outcome {
    Reply(WireReply),
    Document(OperationResult<Option<dageist_engine_contract::DocumentExecution>>),
    Scanned(OperationResult<Frame>),
    Read(OperationResult<Frame>),
    EmptyFrame(OperationResult<Frame>),
    Materialized(OperationResult<Option<WorkingRows>>),
    Connected(InputResult<ConnectedColumn>),
    LoadedKeys(OperationResult<Table>),
    OpenedParquet(OperationResult<ParquetTable>),
    Block {
        block: Block,
        build_duration: Duration,
    },
    /// The reply of an operation whose native work ended in a panic of Polars.
    Panicked(WireReply),
}

impl Outcome {
    pub(super) fn document_retirement(&self) -> Option<WireReply> {
        let Self::Document(Err(QueryError::Engine(error))) = self else {
            return None;
        };
        (error.is_cancelled() || error.is_deadline_exceeded())
            .then(|| WireReply::Document(WireResult::Engine(WireEngineError::from_model(error))))
    }

    pub(super) fn is_cooperatively_stopped_schema_resolution(&self) -> bool {
        matches!(self, Self::Document(Ok(None)))
    }

    pub(super) fn working_rows_retirement(&self) -> Option<WireReply> {
        let Self::Materialized(Err(QueryError::Engine(error))) = self else {
            return None;
        };
        Some(WireReply::WorkingRows(WireResult::Engine(
            WireEngineError::from_model(error),
        )))
    }
}

/// What answers an operation whose native work panicked, kept before the work begins since the
/// work consumes the operation.
enum Failing {
    /// A question answers in the role of its own question.
    Question(WireQuery),
    /// Any other operation answers in the reply its definition names.
    Operation(OperationKind),
}

impl Failing {
    /// The reply that answers the operation with the panic that ended its work, if the operation
    /// has one.
    fn answer(self, panic: PolarsPanic) -> Option<WireReply> {
        let error = WireEngineError::from_model(&EngineError::panicked(panic));
        match self {
            Self::Question(question) => Some(WireReply::Ask(question.failure_answer(error))),
            Self::Operation(kind) => kind.failure_reply(error),
        }
    }
}

type InputResult<T> = Result<T, QueryError<InputError>>;

fn schema_reply(result: OperationResult<Schema>) -> Result<WireReply, ModelError> {
    wire_result(result, |schema| WireSchema::from_model(&schema)).map(WireReply::Schema)
}

fn question_reply(
    question: WireQuery,
    engine: &InProcessEngine,
    context: &RequestContext,
    policy: TimeZonePolicy,
) -> Result<WireReply, ModelError> {
    question
        .execute(engine, context, policy)
        .map(WireReply::Ask)
}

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

struct NativeRunner {
    engine: InProcessEngine,
    session: OnceLock<PolarsSession>,
    policy: TimeZonePolicy,
}

impl NativeRunner {
    fn new(policy: TimeZonePolicy) -> Self {
        Self {
            engine: InProcessEngine::new(),
            session: OnceLock::new(),
            policy,
        }
    }

    fn answer(
        &self,
        operation: Operation,
        context: &RequestContext,
        #[cfg(test)] checkpoint: Option<(RequestId, WorkingRowsObserver)>,
    ) -> Result<Outcome, ModelError> {
        if let Err(error) = context.check() {
            if operation.stop().is_some() {
                return Ok(Outcome::Materialized(Err(QueryError::Engine(error))));
            }
            if matches!(operation, Operation::Document(_)) {
                return Ok(Outcome::Document(Err(QueryError::Engine(error))));
            }
            return Ok(Outcome::Reply(operation.expired()));
        }
        if operation.requires_native() {
            let _ = self.session.get_or_init(PolarsSession::start);
        }
        operation.execute(
            &self.engine,
            context,
            self.policy,
            #[cfg(test)]
            checkpoint,
        )
    }
}

struct NativeLane {
    jobs: SyncSender<Job>,
    done: JoinHandle<()>,
}

pub(super) struct NativePool {
    #[cfg(test)]
    document_policy: Option<TimeZonePolicy>,
    runner: Arc<NativeRunner>,
    events: SyncSender<Event>,
    lanes: [Option<NativeLane>; MAX_OUTSTANDING_REQUESTS],
    #[cfg(test)]
    before_native: Option<fn(&Job)>,
    #[cfg(test)]
    working_rows_checkpoint: Option<WorkingRowsObserver>,
}

impl NativePool {
    pub(super) fn new(events: SyncSender<Event>, policy: TimeZonePolicy) -> Self {
        Self {
            #[cfg(test)]
            document_policy: None,
            runner: Arc::new(NativeRunner::new(policy)),
            events,
            lanes: std::array::from_fn(|_| None),
            #[cfg(test)]
            before_native: None,
            #[cfg(test)]
            working_rows_checkpoint: None,
        }
    }

    #[cfg(test)]
    pub(super) fn observe_jobs(&mut self, observer: fn(&Job)) {
        self.before_native = Some(observer);
    }

    #[cfg(test)]
    pub(super) fn observe_working_rows(&mut self, observer: WorkingRowsObserver) {
        self.working_rows_checkpoint = Some(observer);
    }

    #[cfg(test)]
    pub(super) fn enable_document_schema_resolutions(&mut self) {
        self.document_policy = Some(self.runner.policy);
    }

    #[cfg(test)]
    pub(super) fn document_policy(&self) -> Option<TimeZonePolicy> {
        self.document_policy
    }

    pub(super) fn launch(&mut self, mut job: Job) -> Result<(), WorkerError> {
        if let Operation::Document(document) = &mut job.operation {
            document.connect(
                job.permit.request_id(),
                self.events.clone(),
                job.decisions
                    .take()
                    .expect("a document job owns its decision port"),
            );
        }
        let slot = job.permit.slot();
        let lane = &mut self.lanes[slot];
        if lane.is_none() {
            let runner = Arc::clone(&self.runner);
            let events = self.events.clone();
            let (jobs, incoming) = mpsc::sync_channel::<Job>(1);
            #[cfg(test)]
            let before_native = self.before_native;
            #[cfg(test)]
            let working_rows_checkpoint = self.working_rows_checkpoint;
            let done = thread::Builder::new()
                .name(format!("engine-native-{slot}"))
                .spawn(move || {
                    for job in incoming {
                        #[cfg(test)]
                        if let Some(observe) = before_native {
                            if job.context.check().is_ok() && job.operation.requires_native() {
                                let _ = runner.session.get_or_init(PolarsSession::start);
                            }
                            observe(&job);
                        }
                        let id = job.permit.request_id();
                        let failing = job.operation.failing();
                        let answer = std::panic::catch_unwind(AssertUnwindSafe(|| {
                            runner.answer(
                                job.operation,
                                &job.context,
                                #[cfg(test)]
                                working_rows_checkpoint.map(|observe| (id, observe)),
                            )
                        }))
                        .unwrap_or_else(|payload| {
                            let panic = panics::caught(&*payload);
                            failing.answer(panic).map_or_else(
                                || process::exit(PANIC_EXIT_STATUS),
                                |reply| Ok(Outcome::Panicked(reply)),
                            )
                        });
                        drop(job.permit);
                        if !send_event(&events, Event::Answered { id, answer }) {
                            return;
                        }
                    }
                })
                .map_err(|error| WorkerError::Io("starting the native operation thread", error))?;
            *lane = Some(NativeLane { jobs, done });
        }
        lane.as_ref()
            .expect("the native lane is open")
            .jobs
            .try_send(job)
            .map_err(|_| WorkerError::Protocol("native operation lane is unavailable"))
    }

    pub(super) fn join(self) -> Result<(), WorkerError> {
        for lane in self.lanes.into_iter().flatten() {
            drop(lane.jobs);
            lane.done
                .join()
                .map_err(|_| WorkerError::Protocol("native operation thread panicked"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::wire::Epoch;

    use std::path::Path;

    use dageist_engine_contract::wire::{
        HandleKind, WireFileFormat, WireHandle, WireQueryAnswer, WireSampleSpec,
    };
    use dageist_engine_contract::{Call, HandleOwner, Table};

    use crate::engine_worker::resources::{PinnedTable, Resource};

    use super::*;

    fn panic_of_polars() -> PolarsPanic {
        PolarsPanic::new(
            "deliberate panic",
            Some("vendor/polars/crates/polars/src/lib.rs:1:1"),
        )
    }

    #[test]
    fn a_panic_answers_a_question_in_the_role_of_the_question() {
        let failing = Operation::Ask(WireQuery::CheckPattern {
            pattern: "a".to_owned(),
        })
        .failing();
        let Some(WireReply::Ask(WireQueryAnswer::CheckPattern(WireResult::Engine(error)))) =
            failing.answer(panic_of_polars())
        else {
            panic!("a question answers a panic in its own role");
        };
        let error = error.into_model();
        assert!(error.is_panicked());
        assert_eq!(error.panic().unwrap().message(), "deliberate panic");
    }

    #[test]
    fn a_panic_answers_another_operation_in_the_reply_its_definition_names() {
        let failing = Operation::Scan {
            path: PathBuf::from("unused-panicked-path.parquet"),
            format: FileFormat::Parquet,
        }
        .failing();
        let Some(WireReply::Scan(WireResult::Engine(error))) = failing.answer(panic_of_polars())
        else {
            panic!("a scan answers a panic as a scan");
        };
        assert!(error.into_model().is_panicked());
    }

    #[test]
    fn the_memory_has_no_panic_to_answer() {
        assert!(
            Operation::Memory
                .failing()
                .answer(panic_of_polars())
                .is_none()
        );
    }

    #[test]
    fn a_preexpired_native_operation_does_not_start_the_runner_session() {
        let runner = NativeRunner::new(TimeZonePolicy::Validate);
        let operation = Operation::Scan {
            path: PathBuf::from("unused-expired-path.parquet"),
            format: FileFormat::Parquet,
        };
        let context = RequestContext::new(Instant::now());
        let answer = runner.answer(operation, &context, None).unwrap();
        let Outcome::Reply(WireReply::Scan(WireResult::Engine(error))) = answer else {
            panic!("an expired scan must keep its typed terminal");
        };
        assert!(error.into_model().is_deadline_exceeded());
        assert!(runner.session.get().is_none());
    }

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

    fn lease(resources: &mut Resources, resource: Resource) -> WireHandle {
        let kind = match &resource {
            Resource::Frame(_) => HandleKind::Frame,
            Resource::WorkingRows(_) => HandleKind::WorkingRows,
            Resource::ConnectedColumn(_) => HandleKind::ConnectedColumn,
            Resource::Table(PinnedTable::WorkingWindow(_)) => HandleKind::Table,
            Resource::Table(PinnedTable::Stored(_)) => HandleKind::ParquetTable,
        };
        let handle = resources.next_handle(kind).expect("a prospective token");
        resources.publish(handle, resource).expect("a live lease");
        handle
    }

    fn admitted_scan(resources: &Resources) -> Operation {
        Operation::admit(
            WireOperation::Scan {
                path: NativePath::from_path(Path::new("unused.parquet")).expect("native path"),
                format: WireFileFormat::Parquet,
            },
            resources,
        )
        .expect("admit the scan")
    }

    fn refused_reply(operation: Operation) -> WireReply {
        let outcome = operation
            .execute(
                &InProcessEngine::new(),
                &RequestContext::within(std::time::Duration::from_secs(60)),
                TimeZonePolicy::Validate,
                None,
            )
            .expect("encode the refusal");
        let Outcome::Reply(reply) = outcome else {
            panic!("a refused request is answered without native work");
        };
        reply
    }

    #[test]
    fn a_request_that_makes_a_lease_is_refused_once_the_engine_keeps_as_many_as_it_may() {
        const MOST: usize = 16_384;
        let owner = HandleOwner::new();
        let mut resources = Resources::new(Epoch::new(1).unwrap());
        let mut held = Vec::new();
        for _ in 1..MOST {
            held.push(lease(
                &mut resources,
                Resource::Frame(Frame::with_payload(&owner, ())),
            ));
        }
        assert!(matches!(admitted_scan(&resources), Operation::Scan { .. }));

        held.push(lease(
            &mut resources,
            Resource::Frame(Frame::with_payload(&owner, ())),
        ));
        let WireReply::Scan(WireResult::Rejected(error)) = refused_reply(admitted_scan(&resources))
        else {
            panic!("a scan past the lease limit must be refused");
        };
        assert!(error.into_model().to_string().contains("leases"));
        let empty =
            Operation::admit(WireOperation::EmptyFrame, &resources).expect("admit the empty table");
        let WireReply::EmptyFrame(WireResult::Rejected(error)) = refused_reply(empty) else {
            panic!("an empty table past the lease limit must be refused");
        };
        assert!(error.into_model().to_string().contains("leases"));
        let read = Operation::admit(
            WireOperation::ReadFile {
                reader: WireCall::from_model(&Call::from_parts("polars.scan_parquet", Vec::new()))
                    .expect("a call"),
                path: NativePath::from_path(Path::new("unused")).expect("native path"),
            },
            &resources,
        )
        .expect("admit the read");
        let WireReply::ReadFile(WireResult::Rejected(error)) = refused_reply(read) else {
            panic!("a read past the lease limit must be refused");
        };
        assert!(error.into_model().to_string().contains("leases"));

        resources.release(&held[..1]).unwrap();
        assert!(matches!(admitted_scan(&resources), Operation::Scan { .. }));
    }

    #[test]
    fn a_working_window_is_refused_once_the_engine_keeps_as_many_as_it_may() {
        const MOST: usize = 8;
        let owner = HandleOwner::new();
        let mut resources = Resources::new(Epoch::new(1).unwrap());
        let load = |resources: &Resources| {
            Operation::admit(
                WireOperation::LoadKeys {
                    directory: NativePath::from_path(Path::new("unused")).expect("native path"),
                    key_column: "key".to_owned(),
                    keys: 1,
                },
                resources,
            )
            .expect("admit the working window")
        };
        let mut held = Vec::new();
        for _ in 0..MOST {
            assert!(matches!(load(&resources), Operation::LoadKeys { .. }));
            held.push(lease(
                &mut resources,
                Resource::Table(PinnedTable::WorkingWindow(Table::with_payload(&owner, ()))),
            ));
        }
        let WireReply::LoadKeys(WireResult::Rejected(error)) = refused_reply(load(&resources))
        else {
            panic!("a working window past the limit must be refused");
        };
        assert!(error.into_model().to_string().contains("windows"));
        resources.release(&held[..1]).unwrap();
        assert!(matches!(load(&resources), Operation::LoadKeys { .. }));
    }

    #[test]
    fn working_rows_are_refused_while_a_worst_case_set_would_pass_the_live_byte_limit() {
        const MOST: usize = 1024 * 1024 * 1024;
        const PER_SET: usize = 128 * 1024 * 1024;
        let owner = HandleOwner::new();
        let mut resources = Resources::new(Epoch::new(1).unwrap());
        let frame = lease(
            &mut resources,
            Resource::Frame(Frame::with_payload(&owner, ())),
        );
        let collect = |resources: &Resources| {
            Operation::admit(WireOperation::WorkingRows { frame, rows: 1 }, resources)
                .expect("admit the collection")
        };
        let held = lease(
            &mut resources,
            Resource::WorkingRows(WorkingRows::with_payload(&owner, (), MOST - PER_SET)),
        );
        assert!(matches!(collect(&resources), Operation::WorkingRows { .. }));
        resources.release(&[held]).unwrap();
        lease(
            &mut resources,
            Resource::WorkingRows(WorkingRows::with_payload(&owner, (), MOST - PER_SET + 1)),
        );
        let WireReply::WorkingRows(WireResult::Rejected(error)) =
            refused_reply(collect(&resources))
        else {
            panic!("a collection that could pass the limit must be refused");
        };
        assert!(error.into_model().to_string().contains("working rows"));
    }

    #[test]
    fn a_sample_past_a_limit_is_refused_before_anything_is_generated() {
        const KEYS: u32 = 1_000_000;
        const FILLER_COLUMNS: u16 = 512;
        let resources = Resources::new(Epoch::new(1).unwrap());
        for (keys, filler_columns) in [(KEYS + 1, 0), (1, FILLER_COLUMNS + 1)] {
            let operation = Operation::admit(
                WireOperation::GenerateSample {
                    directory: NativePath::from_path(Path::new("unused-sample"))
                        .expect("native path"),
                    spec: WireSampleSpec {
                        keys,
                        filler_columns,
                    },
                },
                &resources,
            )
            .expect("admit the sample");
            // A request that is stopped already generates nothing, even if it is taken.
            let request = RequestContext::within(Duration::from_secs(60));
            request.cancel();
            let outcome = operation
                .execute(
                    &InProcessEngine::new(),
                    &request,
                    TimeZonePolicy::Validate,
                    None,
                )
                .expect("encode the reply");
            let Outcome::Reply(WireReply::GenerateSample(WireResult::Rejected(error))) = outcome
            else {
                panic!("{keys} keys and {filler_columns} filler columns must be refused");
            };
            let exceeded = error.into_model().limit().expect("a typed refusal");
            assert_eq!(
                exceeded.limit(),
                if keys > KEYS {
                    Limit::SampleKeys
                } else {
                    Limit::SampleFillerColumns
                }
            );
        }
    }

    #[test]
    fn generate_sample_preserves_the_native_rejection() {
        let resources = Resources::new(Epoch::new(1).unwrap());
        let engine = InProcessEngine::new();
        let outcome = generate_sample(&resources)
            .execute(
                &engine,
                &RequestContext::within(std::time::Duration::from_secs(60)),
                TimeZonePolicy::Validate,
                None,
            )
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
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        request.cancel();
        let outcome = generate_sample(&resources)
            .execute(&engine, &request, TimeZonePolicy::Validate, None)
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

/// Requests and replies that stand for any ordinary operation, for tests that exercise the
/// worker's bookkeeping and not what an operation asks.
#[cfg(test)]
pub(super) mod examples {
    use dageist_engine_contract::wire::{
        WireOperation, WireQuery, WireQueryAnswer, WireReply, WireResult,
    };

    /// A question that is cheap to answer.
    pub(in crate::engine_worker) fn question() -> WireOperation {
        WireOperation::Ask(WireQuery::ParseDate {
            date: "2026-03-12".to_owned(),
        })
    }

    /// The answer to [`question`].
    pub(in crate::engine_worker) fn answer() -> WireReply {
        WireReply::Ask(WireQueryAnswer::ParseDate(WireResult::Value(
            "2026-03-12".to_owned(),
        )))
    }
}
