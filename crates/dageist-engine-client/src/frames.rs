use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    Epoch, HandleKind, ModelError, NativePath, WireCall, WireDocumentExecution, WireEngineError,
    WireHandle, WireInputDescription, WireInputError, WireNativeStep, WireOperation, WirePreview,
    WireReply, WireResult, WireScalar, WireSchema, WireTableMetadata, WireTableRef,
    WireWorkingRows,
};
use dageist_engine_contract::{
    Call, ColumnDescription, ConnectedColumn, DocumentExecution, EngineError, FileFormat, Frame,
    FrameCache, FrameCacheGeneration, HandleError, HandleOwner, OperationResult, ParkedFrame,
    ParquetTable, Preview, RequestContext, Schema, Table, TableRef, WorkingRows,
};
use tokio::sync::Notify;

use crate::EngineClient;
use crate::failure::{Failure, ProtocolViolation, WorkerFailure, retires_generation};
use crate::request::{Demand, InputPin, Response, call, call_with_stop};

const RELEASE_BATCH: usize = 256;

#[derive(Debug)]
pub(crate) struct FrameLeases {
    owner: HandleOwner,
    current: Mutex<Option<EpochLeases>>,
    wake: Notify,
    activity_changed: Notify,
}

/// Identifies a continuous interval without foreground lease activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IdleActivity(u64);

#[derive(Debug)]
struct EpochLeases {
    epoch: Epoch,
    pending: VecDeque<WireHandle>,
    active: u64,
    activity: IdleActivity,
    retired_by_failure: Arc<AtomicBool>,
    cache_generation: FrameCacheGeneration,
    /// The operating system's identity of the worker process of this generation, once known.
    process: Option<u32>,
}

struct CachedGeneration {
    epoch: Epoch,
    retired_by_failure: Arc<AtomicBool>,
}

impl EpochLeases {
    fn owns(&self, token: &ResourceToken) -> bool {
        self.epoch == token.handle.epoch()
            && Arc::ptr_eq(&self.retired_by_failure, &token.retired_by_failure)
    }

    fn idle(&self) -> bool {
        self.active == 0 && self.pending.is_empty()
    }

    fn record_activity(&mut self) {
        self.activity.0 = self
            .activity
            .0
            .checked_add(1)
            .expect("lease activity exhausted");
    }
}

impl FrameLeases {
    pub(crate) fn new() -> Self {
        Self {
            owner: HandleOwner::new(),
            current: Mutex::new(None),
            wake: Notify::new(),
            activity_changed: Notify::new(),
        }
    }

    fn current(&self) -> MutexGuard<'_, Option<EpochLeases>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn publish(&self, epoch: Epoch) {
        let mut current = self.current();
        if current.as_ref().is_some_and(|active| active.epoch == epoch) {
            return;
        }
        let retired_by_failure = Arc::new(AtomicBool::new(false));
        let cache_generation = FrameCacheGeneration::with_payload(
            &self.owner,
            CachedGeneration {
                epoch,
                retired_by_failure: Arc::clone(&retired_by_failure),
            },
        );
        let previous = current.replace(EpochLeases {
            epoch,
            pending: VecDeque::new(),
            active: 0,
            activity: IdleActivity(0),
            retired_by_failure,
            cache_generation,
            process: None,
        });
        drop(current);
        drop(previous);
    }

    /// Records the process the worker of `epoch` runs in, while that generation is current.
    pub(crate) fn note_process(&self, epoch: Epoch, process: u32) {
        if let Some(active) = self
            .current()
            .as_mut()
            .filter(|active| active.epoch == epoch)
        {
            active.process = Some(process);
        }
    }

    /// The generation of the worker that is running, with its process, where both are known.
    ///
    /// A worker that has been retired, or has not yet been welcomed, is not running.
    pub(crate) fn running_process(&self) -> Option<(Epoch, u32)> {
        self.current()
            .as_ref()
            .and_then(|active| active.process.map(|process| (active.epoch, process)))
    }

    pub(crate) fn retire(&self, epoch: Epoch) {
        self.invalidate(epoch, false);
    }

    pub(crate) fn retire_failed(&self, epoch: Epoch) {
        self.invalidate(epoch, true);
    }

    fn invalidate(&self, epoch: Epoch, failed: bool) {
        let mut current = self.current();
        if let Some(active) = current.as_ref().filter(|active| active.epoch == epoch) {
            if failed {
                active.retired_by_failure.store(true, Ordering::Release);
            }
            let retired = current.take();
            drop(current);
            drop(retired);
        }
    }

    pub(crate) fn idle_activity(&self, epoch: Epoch) -> Option<IdleActivity> {
        self.current()
            .as_ref()
            .filter(|active| active.epoch == epoch && active.idle())
            .map(|active| active.activity)
    }

    pub(crate) fn retire_if_idle(&self, epoch: Epoch, activity: IdleActivity) -> bool {
        let mut current = self.current();
        if current.as_ref().is_some_and(|active| {
            active.epoch == epoch && active.idle() && active.activity == activity
        }) {
            let retired = current.take();
            drop(current);
            drop(retired);
            return true;
        }
        false
    }

    pub(crate) async fn wait_for_activity(&self) {
        self.activity_changed.notified().await;
    }

    pub(crate) async fn wait_for_releases(&self) {
        loop {
            let notified = self.wake.notified();
            if self
                .current()
                .as_ref()
                .is_some_and(|active| !active.pending.is_empty())
            {
                return;
            }
            notified.await;
        }
    }

    pub(crate) fn take_releases(&self, epoch: Epoch) -> Vec<WireHandle> {
        let mut current = self.current();
        let Some(active) = current.as_mut().filter(|active| active.epoch == epoch) else {
            return Vec::new();
        };
        let count = active.pending.len().min(RELEASE_BATCH);
        active.pending.drain(..count).collect()
    }

    fn enqueue(&self, token: &ResourceToken) {
        let mut current = self.current();
        let Some(active) = current.as_mut().filter(|active| active.owns(token)) else {
            return;
        };
        let was_empty = active.pending.is_empty();
        if was_empty {
            active.record_activity();
        }
        active.pending.push_back(token.handle);
        drop(current);
        if was_empty {
            self.wake.notify_one();
        }
    }

    fn activate(
        &self,
        current: &mut Option<EpochLeases>,
        token: &Arc<ResourceToken>,
    ) -> Option<ResourceLease> {
        if !std::ptr::eq(token.releases.as_ptr(), self) {
            return None;
        }
        let active = current.as_mut().filter(|active| active.owns(token))?;
        self.record_activation(active);
        Some(ResourceLease {
            token: Arc::clone(token),
        })
    }

    fn record_activation(&self, active: &mut EpochLeases) {
        if active.active == 0 {
            active.record_activity();
            self.activity_changed.notify_one();
        }
        active.active += 1;
    }

    fn deactivate(&self, token: &ResourceToken) {
        let mut current = self.current();
        let Some(active) = current.as_mut().filter(|active| active.owns(token)) else {
            return;
        };
        active.active -= 1;
        let now_idle = active.active == 0;
        drop(current);
        if now_idle {
            self.activity_changed.notify_one();
        }
    }

    pub(crate) fn wire_handle(&self, frame: &Frame) -> OperationResult<WireHandle> {
        self.active_handle(frame.payload(&self.owner), Failure::StaleFrame)
    }

    pub(crate) fn rows_handle(&self, rows: &WorkingRows) -> OperationResult<WireHandle> {
        self.active_handle(rows.payload(&self.owner), Failure::StaleRows)
    }

    pub(crate) fn column_handle(&self, column: &ConnectedColumn) -> OperationResult<WireHandle> {
        self.active_handle(column.payload(&self.owner), Failure::StaleColumn)
    }

    pub(crate) fn table_handle(&self, table: TableRef<'_>) -> OperationResult<WireTableRef> {
        let handle = self.active_handle(self.table_lease(table), Failure::StaleTable)?;
        Ok(match table {
            TableRef::WorkingWindow(_) => WireTableRef::WorkingWindow(handle),
            TableRef::Stored(_) => WireTableRef::Stored(handle),
        })
    }

    fn table_lease<'a>(&self, table: TableRef<'a>) -> Result<&'a ResourceLease, HandleError> {
        match table {
            TableRef::WorkingWindow(table) => table.payload(&self.owner),
            TableRef::Stored(table) => table.payload(&self.owner),
        }
    }

    pub(crate) fn table_recovery(&self, table: TableRef<'_>) -> OperationResult<TableRecovery> {
        let lease = self
            .table_lease(table)
            .map_err(|error| QueryError::Rejected(EngineError::backend(error)))?;
        Ok(TableRecovery(Arc::clone(&lease.token)))
    }

    fn active_handle(
        &self,
        lease: Result<&ResourceLease, HandleError>,
        stale: Failure,
    ) -> OperationResult<WireHandle> {
        let lease = lease.map_err(|error| QueryError::Rejected(EngineError::backend(error)))?;
        let is_current = self
            .current()
            .as_ref()
            .is_some_and(|active| active.owns(&lease.token));
        if !is_current {
            return Err(QueryError::Engine(lease.stale_failure(stale).into()));
        }
        Ok(lease.token.handle)
    }

    pub(crate) fn stale_binding_failure(
        &self,
        handle: WireHandle,
        pins: &[InputPin],
        fallback: Failure,
    ) -> Failure {
        let lease = pins
            .iter()
            .filter_map(|pin| {
                let lease: Result<&ResourceLease, _> = match pin {
                    InputPin::Frame { _lease: frame } => frame.payload(&self.owner),
                    InputPin::WorkingRows { _lease: rows } => rows.payload(&self.owner),
                    InputPin::ConnectedColumn { _lease: column } => column.payload(&self.owner),
                    InputPin::Table { _lease: table } => table.payload(&self.owner),
                    InputPin::ParquetTable { _lease: table } => table.payload(&self.owner),
                };
                lease.ok()
            })
            .find(|lease| lease.token.handle == handle);
        match lease {
            Some(lease) => lease.stale_failure(fallback),
            None => fallback,
        }
    }

    fn issue_lease(
        self: &Arc<Self>,
        handle: WireHandle,
        kind: HandleKind,
        epoch: Epoch,
        last_token: &mut u64,
    ) -> Result<ResourceLease, WorkerFailure> {
        handle.require_kind(kind).map_err(WorkerFailure::Model)?;
        if handle.epoch() != epoch {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::HandleFromOtherEpoch(kind),
            ));
        }
        if handle.token().get() <= *last_token {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::HandleTokenNotNew(kind),
            ));
        }
        let mut current = self.current();
        let Some(active) = current.as_mut().filter(|active| active.epoch == epoch) else {
            return Err(WorkerFailure::GenerationRetired);
        };
        // Account for the activation before creating a token whose drop can lock this set.
        self.record_activation(active);
        let token = Arc::new(ResourceToken {
            handle,
            releases: Arc::downgrade(self),
            retired_by_failure: Arc::clone(&active.retired_by_failure),
        });
        *last_token = handle.token().get();
        Ok(ResourceLease { token })
    }

    fn decode_working_rows(
        self: &Arc<Self>,
        rows: WireWorkingRows,
        epoch: Epoch,
        last_token: &mut u64,
    ) -> Result<WorkingRows, WorkerFailure> {
        let estimated_bytes = rows.bytes_usize().map_err(WorkerFailure::Model)?;
        let lease = self.issue_lease(rows.handle, HandleKind::WorkingRows, epoch, last_token)?;
        Ok(WorkingRows::with_payload(
            &self.owner,
            lease,
            estimated_bytes,
        ))
    }

    pub(crate) fn decode_reply(
        self: &Arc<Self>,
        reply: WireReply,
        epoch: Epoch,
        last_token: &mut u64,
    ) -> Result<(Response, bool), WorkerFailure> {
        match reply {
            WireReply::Scan(outcome)
            | WireReply::ReadFile(outcome)
            | WireReply::EmptyFrame(outcome) => checked(
                outcome,
                |handle| {
                    let lease = self.issue_lease(handle, HandleKind::Frame, epoch, last_token)?;
                    Ok(Frame::with_payload(&self.owner, lease))
                },
                Response::Frame,
            ),
            WireReply::Schema(outcome) => checked(
                outcome,
                |schema: WireSchema| schema.into_model().map_err(WorkerFailure::Model),
                Response::Schema,
            ),
            WireReply::Columns(outcome) => checked(
                outcome,
                |columns| Ok(columns.into_iter().map(ColumnDescription::from).collect()),
                Response::Columns,
            ),
            WireReply::WorkingRows(outcome) => checked(
                outcome,
                |rows| {
                    rows.map(|rows| self.decode_working_rows(rows, epoch, last_token))
                        .transpose()
                },
                Response::WorkingRows,
            ),
            WireReply::Document(outcome) => checked(
                outcome,
                |document| {
                    document
                        .map(|document| match document {
                            WireDocumentExecution::Report {
                                source,
                                steps,
                                output,
                            } => {
                                let source = source.into_model().map_err(WorkerFailure::Model)?;
                                let steps = steps
                                    .into_iter()
                                    .map(WireNativeStep::into_model)
                                    .collect::<Result<_, _>>()
                                    .map_err(WorkerFailure::Model)?;
                                let output = output
                                    .map(|handle| {
                                        let lease = self.issue_lease(
                                            handle,
                                            HandleKind::Frame,
                                            epoch,
                                            last_token,
                                        )?;
                                        Ok::<_, WorkerFailure>(Frame::with_payload(
                                            &self.owner,
                                            lease,
                                        ))
                                    })
                                    .transpose()?;
                                Ok(DocumentExecution::Report {
                                    source,
                                    steps,
                                    output,
                                })
                            }
                            WireDocumentExecution::Preview { rows, refusal } => {
                                let refusal = refusal
                                    .map(|refusal| refusal.into_model())
                                    .transpose()
                                    .map_err(WorkerFailure::Model)?;
                                let rows = rows
                                    .map(|rows| self.decode_working_rows(rows, epoch, last_token))
                                    .transpose()?;
                                Ok(DocumentExecution::Preview { rows, refusal })
                            }
                        })
                        .transpose()
                },
                Response::Document,
            ),
            WireReply::RenderPreview(outcome) => checked(
                outcome,
                |preview: WirePreview| preview.into_model().map_err(WorkerFailure::Model),
                Response::Preview,
            ),
            WireReply::ReadColumn(outcome) => checked_reply(
                outcome,
                |column| {
                    let dtype = column.dtype.into_model().map_err(WorkerFailure::Model)?;
                    let lease = self.issue_lease(
                        column.handle,
                        HandleKind::ConnectedColumn,
                        epoch,
                        last_token,
                    )?;
                    Ok(ConnectedColumn::with_payload(&self.owner, lease, dtype))
                },
                WireInputError::into_model,
                Response::ReadColumn,
            ),
            WireReply::ParseParameter(outcome) => checked_reply(
                outcome,
                |value: WireScalar| value.into_model().map_err(WorkerFailure::Model),
                WireInputError::into_model,
                Response::ParseParameter,
            ),
            WireReply::DescribeInputs(outcome) => checked_reply(
                outcome,
                |descriptions| {
                    descriptions
                        .into_iter()
                        .map(|description: WireInputDescription| {
                            description.into_model().map_err(WorkerFailure::Model)
                        })
                        .collect()
                },
                WireInputError::into_model,
                Response::DescribeInputs,
            ),
            WireReply::GenerateSample(outcome) => checked(
                outcome,
                |paths| {
                    paths
                        .into_iter()
                        .map(NativePath::into_path)
                        .collect::<Result<_, _>>()
                        .map_err(WorkerFailure::Model)
                },
                Response::GenerateSample,
            ),
            WireReply::LoadKeys(outcome) => checked(
                outcome,
                |handle| {
                    let lease = self.issue_lease(handle, HandleKind::Table, epoch, last_token)?;
                    Ok(Table::with_payload(&self.owner, lease))
                },
                Response::LoadKeys,
            ),
            WireReply::OpenParquet(outcome) => checked(
                outcome,
                |handle| {
                    let lease =
                        self.issue_lease(handle, HandleKind::ParquetTable, epoch, last_token)?;
                    Ok(ParquetTable::with_payload(&self.owner, lease))
                },
                Response::OpenParquet,
            ),
            WireReply::TableMetadata(outcome) => checked(
                outcome,
                |table: WireTableMetadata| table.into_model().map_err(WorkerFailure::Model),
                Response::TableMetadata,
            ),
            WireReply::Block(outcome) => checked(
                outcome,
                |_| {
                    Err(WorkerFailure::Protocol(
                        ProtocolViolation::DirectBlockHeader,
                    ))
                },
                Response::Block,
            ),
            WireReply::Memory(memory) => Ok((Response::Memory(epoch, memory.into()), false)),
            // A question's reply is decoded where the question is asked, before it reaches here.
            WireReply::Ask(_) => Err(WorkerFailure::Unexpected("reply for the frame operation")),
        }
    }
}

fn checked<V, T>(
    outcome: WireResult<V, WireEngineError>,
    decode: impl FnOnce(V) -> Result<T, WorkerFailure>,
    respond: impl FnOnce(OperationResult<T>) -> Response,
) -> Result<(Response, bool), WorkerFailure> {
    checked_reply(outcome, decode, WireEngineError::into_model, respond)
}

fn checked_reply<V, T, W, E>(
    outcome: WireResult<V, W>,
    decode: impl FnOnce(V) -> Result<T, WorkerFailure>,
    reject: impl FnOnce(W) -> E,
    respond: impl FnOnce(Result<T, QueryError<E>>) -> Response,
) -> Result<(Response, bool), WorkerFailure> {
    let outcome = match outcome {
        WireResult::Value(value) => Ok(decode(value)?),
        WireResult::Rejected(error) => Err(QueryError::Rejected(reject(error))),
        WireResult::Engine(error) => Err(QueryError::Engine(error.into_model())),
    };
    let retires_worker =
        matches!(&outcome, Err(QueryError::Engine(error)) if retires_generation(error));
    Ok((respond(outcome), retires_worker))
}

impl FrameCache for FrameLeases {
    fn current_generation(&self) -> Option<FrameCacheGeneration> {
        self.current()
            .as_ref()
            .map(|active| active.cache_generation.clone())
    }

    fn park_frame(&self, generation: &FrameCacheGeneration, frame: &Frame) -> Option<ParkedFrame> {
        let lease = frame.payload::<ResourceLease>(&self.owner).ok()?;
        let current = self.current();
        current
            .as_ref()
            .filter(|active| active.cache_generation == *generation && active.owns(&lease.token))?;
        let token = Arc::clone(&lease.token);
        drop(current);
        Some(ParkedFrame::with_payload(&self.owner, token))
    }

    fn restore_frame(
        &self,
        generation: &FrameCacheGeneration,
        parked: &ParkedFrame,
    ) -> Option<Frame> {
        let token = parked.payload::<Arc<ResourceToken>>(&self.owner).ok()?;
        let mut current = self.current();
        current
            .as_ref()
            .filter(|active| active.cache_generation == *generation)?;
        let lease = self.activate(&mut current, token)?;
        drop(current);
        Some(Frame::with_payload(&self.owner, lease))
    }

    fn with_current_generation(
        &self,
        generation: &FrameCacheGeneration,
        action: &mut dyn FnMut(),
    ) -> Result<bool, EngineError> {
        let Ok(observed) = generation.payload::<CachedGeneration>(&self.owner) else {
            return Ok(false);
        };
        let current = self.current();
        if current
            .as_ref()
            .is_some_and(|active| active.cache_generation == *generation)
        {
            action();
            return Ok(true);
        }
        if observed.retired_by_failure.load(Ordering::Acquire) {
            return Err(failed_generation(observed.epoch).into());
        }
        Ok(false)
    }
}

fn failed_generation(epoch: Epoch) -> Failure {
    Failure::from(WorkerFailure::GenerationRetired)
        .correlated(epoch, None)
        .after_retirement(epoch)
}

/// The one Release obligation for a worker resource, shared with passive cache owners.
/// A token alone keeps the resource available but does not count as foreground activity.
struct ResourceToken {
    handle: WireHandle,
    releases: Weak<FrameLeases>,
    // The exact generation's evidence remains available to outstanding leases and their pins.
    retired_by_failure: Arc<AtomicBool>,
}

impl Drop for ResourceToken {
    fn drop(&mut self) {
        if let Some(releases) = self.releases.upgrade() {
            releases.enqueue(self);
        }
    }
}

/// Proof that a descriptor refers to a table previously issued by this client.
pub(crate) struct TableRecovery(Arc<ResourceToken>);

impl TableRecovery {
    pub(crate) fn unavailable(&self) -> Failure {
        self.0.stale_failure(Failure::StaleTable)
    }
}

impl ResourceToken {
    fn stale_failure(&self, fallback: Failure) -> Failure {
        if self.retired_by_failure.load(Ordering::Acquire) {
            failed_generation(self.handle.epoch())
        } else {
            fallback
        }
    }
}

/// An active payload. Ordinary frame clones and dependency pins share the same payload.
struct ResourceLease {
    token: Arc<ResourceToken>,
}

impl ResourceLease {
    fn stale_failure(&self, fallback: Failure) -> Failure {
        self.token.stale_failure(fallback)
    }
}

impl Drop for ResourceLease {
    fn drop(&mut self) {
        if let Some(releases) = self.token.releases.upgrade() {
            releases.deactivate(&self.token);
        }
    }
}

impl EngineClient {
    /// Plans a lazy source scan using the worker's native path units.
    ///
    /// # Errors
    ///
    /// Returns a worker rejection, caller cancellation or deadline, or a transport failure.
    pub fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        match self.frame_operation(request, None, || {
            Ok(WireOperation::Scan {
                path: NativePath::from_path(path)?,
                format: format.into(),
            })
        })? {
            Response::Frame(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Plans the scan of the one file at `path` by the call of a reader.
    ///
    /// # Errors
    ///
    /// Returns a worker rejection, caller cancellation or deadline, or a transport failure.
    pub fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        path: &Path,
    ) -> OperationResult<Frame> {
        match self.frame_operation(request, None, || {
            Ok(WireOperation::ReadFile {
                reader: WireCall::from_model(reader)?,
                path: NativePath::from_path(path)?,
            })
        })? {
            Response::Frame(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Plans an empty table, of zero columns and zero rows.
    ///
    /// # Errors
    ///
    /// Returns a worker rejection, caller cancellation or deadline, or a transport failure.
    pub fn empty_frame(&self, request: &RequestContext) -> OperationResult<Frame> {
        match self.frame_operation(request, None, || Ok(WireOperation::EmptyFrame))? {
            Response::Frame(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Resolves the frame's ordered schema without collecting rows.
    ///
    /// # Errors
    ///
    /// A foreign frame is rejected locally. A stale worker generation is an engine failure.
    /// Remote resolution preserves the worker's ordinary rejections and engine failures.
    pub fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        request.check().map_err(QueryError::Engine)?;
        let handle = self.frames.wire_handle(frame)?;
        let pin = InputPin::Frame {
            _lease: frame.clone(),
        };
        match self.frame_operation(request, Some(pin), || {
            Ok(WireOperation::Schema { frame: handle })
        })? {
            Response::Schema(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Resolves the column names and displayed dtype words in output order.
    ///
    /// # Errors
    ///
    /// A foreign frame is rejected locally. A stale worker generation is an engine failure.
    /// Remote resolution preserves the worker's ordinary rejections and engine failures.
    pub fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        request.check().map_err(QueryError::Engine)?;
        let handle = self.frames.wire_handle(frame)?;
        let pin = InputPin::Frame {
            _lease: frame.clone(),
        };
        match self.frame_operation(request, Some(pin), || {
            Ok(WireOperation::Columns { frame: handle })
        })? {
            Response::Columns(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Materializes up to the requested number of rows using the frame's worker.
    ///
    /// A cooperative stop before native collection returns `Ok(None)`. The callback
    /// runs on the blocking caller's thread.
    ///
    /// # Errors
    ///
    /// Returns a local handle error, native rejection, caller cancellation or deadline,
    /// or transport failure.
    pub fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        request.check().map_err(QueryError::Engine)?;
        let handle = self.frames.wire_handle(frame)?;
        let response = call_with_stop(self, request, stop, || {
            let rows = u64::try_from(rows)
                .map_err(|_| EngineError::request("working rows", "row limit exceeds wire size"))?;
            Ok(Demand::operation(
                WireOperation::WorkingRows {
                    frame: handle,
                    rows,
                },
                vec![InputPin::Frame {
                    _lease: frame.clone(),
                }],
            ))
        })
        .map_err(QueryError::Engine)?;
        match response {
            Response::WorkingRows(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Renders preview cells and displayed columns using the rows' worker.
    ///
    /// # Errors
    ///
    /// Returns a local handle error, native rejection, caller cancellation or deadline,
    /// or transport failure.
    pub fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        request.check().map_err(QueryError::Engine)?;
        let handle = self.frames.rows_handle(rows)?;
        let pin = InputPin::WorkingRows {
            _lease: rows.clone(),
        };
        match self.frame_operation(request, Some(pin), || {
            Ok(WireOperation::RenderPreview { rows: handle })
        })? {
            Response::Preview(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    fn frame_operation(
        &self,
        request: &RequestContext,
        pin: Option<InputPin>,
        operation: impl FnOnce() -> Result<WireOperation, ModelError>,
    ) -> OperationResult<Response> {
        call(self, request, || {
            Ok(Demand::operation(
                operation().map_err(WorkerFailure::Model)?,
                pin.into_iter().collect(),
            ))
        })
        .map_err(QueryError::Engine)
    }
}

fn wrong_reply() -> QueryError<EngineError> {
    QueryError::Engine(WorkerFailure::Unexpected("reply for the frame operation").into())
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::num::NonZeroU64;
    use std::time::Duration;

    use dageist_engine_contract::wire::{WireColumnDescription, WireConnectedColumn, WireDtype};
    use dageist_engine_contract::{Dtype, StaleHandle};

    use super::*;

    const FIRST: Epoch = Epoch::new(41).unwrap();
    const NEXT: Epoch = Epoch::new(42).unwrap();

    fn handle(epoch: Epoch, token: u64, kind: HandleKind) -> WireHandle {
        WireHandle::new(epoch, NonZeroU64::new(token).unwrap(), kind)
    }

    fn scan_reply(handle: WireHandle) -> WireReply {
        WireReply::Scan(WireResult::Value(handle))
    }

    fn mint(leases: &Arc<FrameLeases>, epoch: Epoch, last_token: &mut u64, token: u64) -> Frame {
        let (response, retires_worker) = leases
            .decode_reply(
                scan_reply(handle(epoch, token, HandleKind::Frame)),
                epoch,
                last_token,
            )
            .unwrap();
        assert!(!retires_worker);
        let Response::Frame(Ok(frame)) = response else {
            panic!("expected a minted frame");
        };
        frame
    }

    #[tokio::test]
    async fn final_clone_wakes_idle_release_once() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let frame = mint(&leases, FIRST, &mut 0, 1);
        let clone = frame.clone();
        drop(frame);

        tokio::select! {
            biased;
            () = leases.wait_for_releases() => panic!("a live clone released its frame"),
            () = std::future::ready(()) => {}
        }

        drop(clone);
        tokio::time::timeout(Duration::from_secs(1), leases.wait_for_releases())
            .await
            .unwrap();
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 1, HandleKind::Frame)]
        );
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn abandoned_scan_reply_releases_its_frame_once() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let token = handle(FIRST, 1, HandleKind::Frame);
        let (response, retires_worker) = leases
            .decode_reply(scan_reply(token), FIRST, &mut 0)
            .unwrap();
        assert!(!retires_worker);
        assert!(matches!(
            &response,
            Response::Frame(Ok(frame)) if leases.wire_handle(frame).unwrap() == token
        ));

        let (reply, receiver) = crate::reply::reply_channel::<Result<Response, Failure>>();
        drop(receiver);
        let undelivered = reply
            .send(Ok(response))
            .expect_err("caller abandoned the reply");
        assert!(leases.take_releases(FIRST).is_empty());

        drop(undelivered.0);
        assert_eq!(leases.take_releases(FIRST), [token]);
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn quiescence_requires_final_pin_and_pending_release_to_clear() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        assert!(leases.idle_activity(FIRST).is_some());
        let mut last_token = 0;
        let live = mint(&leases, FIRST, &mut last_token, 1);
        let handle = leases.wire_handle(&live).unwrap();
        let pin = InputPin::Frame {
            _lease: live.clone(),
        };
        drop(live);
        assert!(
            !leases.idle_activity(FIRST).is_some(),
            "a dependency pin keeps the worker live"
        );
        drop(pin);
        assert!(
            !leases.idle_activity(FIRST).is_some(),
            "the final drop leaves a pending release"
        );
        assert_eq!(leases.take_releases(FIRST), vec![handle]);
        assert!(leases.idle_activity(FIRST).is_some());
    }

    #[test]
    fn old_epoch_drop_cannot_clear_a_live_replacement() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        let old = mint(&leases, FIRST, &mut last_token, 1);
        leases.retire(FIRST);
        let next = Epoch::new(FIRST.get() + 1).unwrap();
        leases.publish(next);
        last_token = 0;
        let live = mint(&leases, next, &mut last_token, 1);
        drop(old);
        assert!(!leases.idle_activity(next).is_some());
        assert!(leases.take_releases(next).is_empty());
        drop(live);
        assert_eq!(leases.take_releases(next).len(), 1);
        assert!(leases.idle_activity(next).is_some());
    }

    #[test]
    fn exhausted_activity_can_unwind_before_it_creates_a_token() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        leases.current().as_mut().unwrap().activity = IdleActivity(u64::MAX);
        let mut last_token = 0;

        let exhausted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            mint(&leases, FIRST, &mut last_token, 1)
        }));
        assert!(exhausted.is_err());
        assert_eq!(last_token, 0);
        assert!(leases.take_releases(FIRST).is_empty());
        assert_eq!(leases.idle_activity(FIRST), Some(IdleActivity(u64::MAX)));
    }

    #[test]
    fn a_passive_frame_can_be_restored_only_before_its_own_epoch_idles() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let active = mint(&leases, FIRST, &mut 0, 1);
        let generation = leases.current_generation().unwrap();
        let passive = leases.park_frame(&generation, &active).unwrap();
        drop(active);

        let before = leases.idle_activity(FIRST).unwrap();
        let mut updates = 0;
        assert!(
            leases
                .with_current_generation(&generation, &mut || {
                    assert!(matches!(
                        leases.current.try_lock(),
                        Err(std::sync::TryLockError::WouldBlock)
                    ));
                    updates += 1;
                })
                .unwrap()
        );
        assert_eq!(updates, 1);
        let foreign_running_same_epoch = Arc::new(FrameLeases::new());
        foreign_running_same_epoch.publish(FIRST);
        let foreign_generation = foreign_running_same_epoch.current_generation().unwrap();
        assert_ne!(generation, foreign_generation);
        assert!(
            foreign_running_same_epoch
                .restore_frame(&foreign_generation, &passive)
                .is_none()
        );

        let active = leases.restore_frame(&generation, &passive).unwrap();
        assert_eq!(
            leases.wire_handle(&active).unwrap(),
            handle(FIRST, 1, HandleKind::Frame)
        );
        assert!(leases.idle_activity(FIRST).is_none());
        assert!(
            !leases.retire_if_idle(FIRST, before),
            "restore won the idle claim"
        );
        drop(active);

        // Both ends of the actor's observations are quiet; it did not poll
        // while a live foreground frame occupied the interval.
        let after = leases.idle_activity(FIRST).unwrap();
        assert_ne!(before, after);
        assert!(!leases.retire_if_idle(FIRST, before));
        assert!(
            leases.retire_if_idle(FIRST, after),
            "idle won the next restore"
        );
        assert!(leases.restore_frame(&generation, &passive).is_none());

        leases.publish(NEXT);
        let replacement = leases.current_generation().unwrap();
        assert!(leases.restore_frame(&generation, &passive).is_none());
        assert!(leases.restore_frame(&replacement, &passive).is_none());
        drop(passive);
        assert!(leases.take_releases(NEXT).is_empty());
    }

    #[tokio::test]
    async fn final_passive_owner_wakes_one_release_and_never_releases_an_active_pin() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let active = mint(&leases, FIRST, &mut 0, 1);
        let generation = leases.current_generation().unwrap();
        let passive = leases.park_frame(&generation, &active).unwrap();
        let final_passive = passive.clone();
        let restored = leases.restore_frame(&generation, &passive).unwrap();
        let pin = restored.clone();

        // Consume the initial acquisition's wake independently of the last
        // active drop, which must wake the actor even while a token stays parked.
        tokio::time::timeout(Duration::from_secs(1), leases.wait_for_activity())
            .await
            .unwrap();
        drop(active);
        drop(restored);
        drop(passive);
        assert!(leases.take_releases(FIRST).is_empty());
        assert!(leases.idle_activity(FIRST).is_none());
        drop(pin);
        tokio::time::timeout(Duration::from_secs(1), leases.wait_for_activity())
            .await
            .unwrap();

        let quiet = leases.idle_activity(FIRST).unwrap();
        assert!(leases.take_releases(FIRST).is_empty());
        drop(final_passive);
        tokio::time::timeout(Duration::from_secs(1), leases.wait_for_releases())
            .await
            .unwrap();
        assert!(!leases.retire_if_idle(FIRST, quiet));
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 1, HandleKind::Frame)]
        );
        assert!(leases.take_releases(FIRST).is_empty());
        assert_ne!(leases.idle_activity(FIRST), Some(quiet));
    }

    #[test]
    fn reopening_a_lease_set_at_the_same_epoch_disarms_the_old_handles() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let old = mint(&leases, FIRST, &mut 0, 1);

        leases.retire(FIRST);
        leases.publish(FIRST);
        let fresh = mint(&leases, FIRST, &mut 0, 1);
        let aliased_old = leases.wire_handle(&old);
        let live = leases.wire_handle(&fresh);
        drop(old);
        let releases = leases.take_releases(FIRST);

        // Neither result retains a token beyond this lifetime. Disarm the test
        // set before dropping fresh even when the old implementation aliased it.
        leases.retire(FIRST);
        drop(fresh);
        assert!(matches!(aliased_old, Err(QueryError::Engine(_))));
        assert_eq!(live.unwrap(), handle(FIRST, 1, HandleKind::Frame));
        assert!(
            releases.is_empty(),
            "the old token cannot release the fresh one"
        );
    }

    #[test]
    fn retirement_disarms_old_queued_and_live_frames() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        drop(mint(&leases, FIRST, &mut last_token, 1));
        let stale = mint(&leases, FIRST, &mut last_token, 2);
        let other = FrameLeases::new();
        assert!(matches!(
            other.wire_handle(&stale),
            Err(QueryError::Rejected(error)) if
                error.source().and_then(|source| source.downcast_ref::<HandleError>()) ==
                    Some(&HandleError::ForeignOwner)
        ));

        leases.retire(FIRST);
        assert!(leases.current().is_none());
        assert!(matches!(
            leases.wire_handle(&stale),
            Err(QueryError::Engine(error)) if
                error.stale() == Some(StaleHandle::Frame) &&
                    error.to_string() == "engine handle: the frame belongs to an inactive worker generation"
        ));
        leases.publish(NEXT);
        let frame = mint(&leases, NEXT, &mut 0, 1);
        drop(stale);
        leases.retire(FIRST);
        assert_eq!(
            leases.wire_handle(&frame).unwrap(),
            handle(NEXT, 1, HandleKind::Frame)
        );
        assert!(leases.take_releases(FIRST).is_empty());
        assert!(leases.take_releases(NEXT).is_empty());
        drop(frame);
        assert_eq!(
            leases.take_releases(NEXT),
            [handle(NEXT, 1, HandleKind::Frame)]
        );
    }

    #[test]
    fn failed_retirement_evidence_follows_exact_outstanding_pins() {
        let leases = Arc::new(FrameLeases::new());
        let second = Epoch::new(42).unwrap();
        let third = Epoch::new(43).unwrap();
        let mut last_token = 0;
        leases.publish(FIRST);
        let orderly = mint(&leases, FIRST, &mut last_token, 1);
        let orderly_handle = leases.wire_handle(&orderly).unwrap();
        leases.retire(FIRST);

        leases.publish(second);
        last_token = 0;
        let failed = mint(&leases, second, &mut last_token, 1);
        let failed_handle = leases.wire_handle(&failed).unwrap();
        let evidence = Arc::downgrade(
            &failed
                .payload::<ResourceLease>(&leases.owner)
                .unwrap()
                .token
                .retired_by_failure,
        );
        leases.retire_failed(second);

        leases.publish(third);
        last_token = 0;
        let live = mint(&leases, third, &mut last_token, 1);
        assert_eq!(leases.wire_handle(&live).unwrap().epoch(), third);
        assert!(
            matches!(leases.wire_handle(&orderly), Err(QueryError::Engine(error))
            if error.stale() == Some(StaleHandle::Frame) && error.source().is_none())
        );

        let pins = [
            InputPin::Frame { _lease: live },
            InputPin::Frame { _lease: orderly },
            InputPin::Frame { _lease: failed },
        ];
        assert!(matches!(
            leases.stale_binding_failure(orderly_handle, &pins, Failure::StaleFrame),
            Failure::StaleFrame
        ));
        let unrelated = handle(second, 2, HandleKind::Frame);
        assert!(matches!(
            leases.stale_binding_failure(unrelated, &pins, Failure::StaleFrame),
            Failure::StaleFrame
        ));
        let Failure::Backend(cause) =
            leases.stale_binding_failure(failed_handle, &pins, Failure::StaleFrame)
        else {
            panic!("the queued binding lost its failed generation evidence");
        };
        assert_eq!(cause.retired_epoch(), Some(second));
        assert_eq!(cause.correlation(), Some((second, None)));
        assert!(evidence.upgrade().is_some());
        drop(pins);
        assert!(evidence.upgrade().is_none());
    }

    #[test]
    fn one_lease_does_not_keep_its_release_queue_alive() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let frame = mint(&leases, FIRST, &mut 0, 1);
        let observer = Arc::downgrade(&leases);
        drop(leases);
        assert!(observer.upgrade().is_none());
        drop(frame);
    }

    #[tokio::test]
    async fn release_batches_keep_fifo_order_and_wake_while_work_remains() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        for token in 1..=257 {
            drop(mint(&leases, FIRST, &mut last_token, token));
        }
        let first = leases.take_releases(FIRST);
        let expected = (1..=256).map(|token| handle(FIRST, token, HandleKind::Frame));
        assert!(first.into_iter().eq(expected));
        tokio::time::timeout(Duration::from_secs(1), leases.wait_for_releases())
            .await
            .unwrap();
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 257, HandleKind::Frame)]
        );
        tokio::select! {
            biased;
            () = leases.wait_for_releases() => panic!("a drained batch still signalled work"),
            () = std::future::ready(()) => {}
        }
    }

    #[test]
    fn scan_validates_kind_epoch_and_token_before_minting() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        let frame = mint(&leases, FIRST, &mut last_token, 4);
        for invalid in [
            handle(FIRST, 5, HandleKind::Table),
            handle(NEXT, 5, HandleKind::Frame),
            handle(FIRST, 4, HandleKind::Frame),
            handle(FIRST, 3, HandleKind::Frame),
        ] {
            assert!(
                leases
                    .decode_reply(scan_reply(invalid), FIRST, &mut last_token)
                    .is_err()
            );
            assert_eq!(last_token, 4);
        }
        assert!(leases.take_releases(FIRST).is_empty());
        drop(frame);
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 4, HandleKind::Frame)]
        );
    }

    fn working_rows_reply(handle: WireHandle, estimated_bytes: u64) -> WireReply {
        WireReply::WorkingRows(WireResult::Value(Some(WireWorkingRows {
            handle,
            estimated_bytes,
        })))
    }

    #[test]
    fn working_rows_and_frames_share_token_order_and_final_clone_release() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        let frame = mint(&leases, FIRST, &mut last_token, 4);
        for invalid in [
            handle(FIRST, 5, HandleKind::Frame),
            handle(NEXT, 5, HandleKind::WorkingRows),
            handle(FIRST, 4, HandleKind::WorkingRows),
        ] {
            assert!(
                leases
                    .decode_reply(working_rows_reply(invalid, 512), FIRST, &mut last_token)
                    .is_err()
            );
            assert_eq!(last_token, 4);
        }

        let rows_token = handle(FIRST, 6, HandleKind::WorkingRows);
        let (response, retires_worker) = leases
            .decode_reply(working_rows_reply(rows_token, 512), FIRST, &mut last_token)
            .unwrap();
        assert!(!retires_worker);
        let Response::WorkingRows(Ok(Some(rows))) = response else {
            panic!("expected a minted working rows lease");
        };
        assert_eq!(rows.estimated_bytes(), 512);
        assert_eq!(leases.rows_handle(&rows).unwrap(), rows_token);
        let invalid_frame = scan_reply(handle(FIRST, 5, HandleKind::Frame));
        assert!(
            leases
                .decode_reply(invalid_frame, FIRST, &mut last_token)
                .is_err()
        );

        let (stopped, retires_worker) = leases
            .decode_reply(
                WireReply::WorkingRows(WireResult::Value(None)),
                FIRST,
                &mut last_token,
            )
            .unwrap();
        assert!(matches!(stopped, Response::WorkingRows(Ok(None))));
        assert!(!retires_worker);
        assert_eq!(last_token, 6);

        let clone = rows.clone();
        drop(rows);
        assert!(leases.take_releases(FIRST).is_empty());
        drop(frame);
        drop(clone);
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 4, HandleKind::Frame), rows_token]
        );
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn abandoned_working_rows_reply_releases_its_token_once() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let token = handle(FIRST, 1, HandleKind::WorkingRows);
        let (response, _) = leases
            .decode_reply(working_rows_reply(token, 100), FIRST, &mut 0)
            .unwrap();
        assert!(matches!(&response, Response::WorkingRows(Ok(Some(_)))));

        let (reply, receiver) = crate::reply::reply_channel::<Result<Response, Failure>>();
        drop(receiver);
        let undelivered = reply
            .send(Ok(response))
            .expect_err("caller abandoned the reply");
        assert!(leases.take_releases(FIRST).is_empty());
        drop(undelivered.0);
        assert_eq!(leases.take_releases(FIRST), [token]);
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn preview_rows_reject_foreign_ownership_and_fail_a_stale_generation() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let token = handle(FIRST, 1, HandleKind::WorkingRows);
        let (response, _) = leases
            .decode_reply(working_rows_reply(token, 100), FIRST, &mut 0)
            .unwrap();
        let Response::WorkingRows(Ok(Some(rows))) = response else {
            panic!("expected working rows");
        };

        let other = FrameLeases::new();
        other.publish(FIRST);
        assert!(matches!(
            other.rows_handle(&rows),
            Err(QueryError::Rejected(error)) if
                error.source().and_then(|source| source.downcast_ref::<HandleError>()) ==
                    Some(&HandleError::ForeignOwner)
        ));
        leases.retire(FIRST);
        leases.publish(NEXT);
        assert!(matches!(
            leases.rows_handle(&rows),
            Err(QueryError::Engine(error)) if
                error.stale() == Some(StaleHandle::WorkingRows) &&
                    error.to_string() == "engine handle: the working rows belong to an inactive worker generation"
        ));
        drop(rows);
        assert!(leases.take_releases(FIRST).is_empty());
        assert!(leases.take_releases(NEXT).is_empty());
    }

    #[test]
    fn preview_preserves_display_order_and_nulls_and_refuses_a_wrong_width() {
        let leases = Arc::new(FrameLeases::new());
        let columns = vec![
            WireColumnDescription {
                name: "second".into(),
                dtype: "String".into(),
            },
            WireColumnDescription {
                name: "first".into(),
                dtype: "Int64".into(),
            },
        ];
        let preview = WirePreview {
            columns,
            rows: vec![vec![None, Some("123".into())], vec![Some("".into()), None]],
        };
        let (response, retires_worker) = leases
            .decode_reply(
                WireReply::RenderPreview(WireResult::Value(preview.clone())),
                FIRST,
                &mut 0,
            )
            .unwrap();
        assert!(!retires_worker);
        let Response::Preview(Ok(response)) = response else {
            panic!("expected rendered preview");
        };
        assert_eq!(
            response.columns(),
            [
                ColumnDescription::new("second".into(), "String".into()),
                ColumnDescription::new("first".into(), "Int64".into())
            ],
        );
        assert_eq!(
            response.rows(),
            [
                vec![None, Some("123".to_owned())],
                vec![Some(String::new()), None]
            ]
        );

        let invalid = WirePreview {
            rows: vec![vec![None]],
            ..preview
        };
        assert!(matches!(
            leases.decode_reply(
                WireReply::RenderPreview(WireResult::Value(invalid)),
                FIRST,
                &mut 0
            ),
            Err(WorkerFailure::Model(_))
        ));
    }

    fn column_reply(handle: WireHandle, dtype: &Dtype) -> WireReply {
        WireReply::ReadColumn(WireResult::Value(WireConnectedColumn {
            handle,
            dtype: WireDtype::from_model(dtype).unwrap(),
        }))
    }

    #[test]
    fn connected_column_uses_the_shared_token_order_and_last_clone_release() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        let frame = mint(&leases, FIRST, &mut last_token, 4);
        let dtype = Dtype::List(Box::new(Dtype::Int16));
        for invalid in [
            handle(FIRST, 5, HandleKind::WorkingRows),
            handle(NEXT, 5, HandleKind::ConnectedColumn),
            handle(FIRST, 4, HandleKind::ConnectedColumn),
        ] {
            assert!(
                leases
                    .decode_reply(column_reply(invalid, &dtype), FIRST, &mut last_token)
                    .is_err()
            );
            assert_eq!(last_token, 4);
        }

        let token = handle(FIRST, 6, HandleKind::ConnectedColumn);
        let (response, retires_worker) = leases
            .decode_reply(column_reply(token, &dtype), FIRST, &mut last_token)
            .unwrap();
        assert!(!retires_worker);
        let Response::ReadColumn(Ok(column)) = response else {
            panic!("expected a connected column lease");
        };
        assert_eq!(column.dtype(), &dtype);
        assert_eq!(leases.column_handle(&column).unwrap(), token);
        assert_eq!(last_token, 6);
        let invalid_frame = scan_reply(handle(FIRST, 5, HandleKind::Frame));
        assert!(
            leases
                .decode_reply(invalid_frame, FIRST, &mut last_token)
                .is_err()
        );

        let clone = column.clone();
        drop(column);
        assert!(leases.take_releases(FIRST).is_empty());
        drop(frame);
        drop(clone);
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 4, HandleKind::Frame), token]
        );
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn abandoned_connected_column_reply_releases_its_token_once() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let token = handle(FIRST, 1, HandleKind::ConnectedColumn);
        let (response, retires_worker) = leases
            .decode_reply(column_reply(token, &Dtype::String), FIRST, &mut 0)
            .unwrap();
        assert!(!retires_worker);
        assert!(matches!(
            &response,
            Response::ReadColumn(Ok(column)) if leases.column_handle(column).unwrap() == token
        ));

        let (reply, receiver) = crate::reply::reply_channel::<Result<Response, Failure>>();
        drop(receiver);
        let undelivered = reply
            .send(Ok(response))
            .expect_err("caller abandoned the reply");
        assert!(leases.take_releases(FIRST).is_empty());
        drop(undelivered.0);
        assert_eq!(leases.take_releases(FIRST), [token]);
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn abandoned_table_replies_release_the_exact_working_window_and_stored_tokens() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let working_window = handle(FIRST, 1, HandleKind::Table);
        let stored = handle(FIRST, 2, HandleKind::ParquetTable);
        let mut last_token = 0;

        for (token, reply) in [
            (
                working_window,
                WireReply::LoadKeys(WireResult::Value(working_window)),
            ),
            (stored, WireReply::OpenParquet(WireResult::Value(stored))),
        ] {
            let (response, retires_worker) =
                leases.decode_reply(reply, FIRST, &mut last_token).unwrap();
            assert!(!retires_worker);
            match (&response, token.kind()) {
                (Response::LoadKeys(Ok(table)), HandleKind::Table) => {
                    assert_eq!(
                        leases.table_handle(TableRef::WorkingWindow(table)).unwrap(),
                        WireTableRef::WorkingWindow(token)
                    );
                }
                (Response::OpenParquet(Ok(table)), HandleKind::ParquetTable) => {
                    assert_eq!(
                        leases.table_handle(TableRef::Stored(table)).unwrap(),
                        WireTableRef::Stored(token)
                    );
                }
                _ => panic!("unexpected table grant role"),
            }

            let (reply, receiver) = crate::reply::reply_channel::<Result<Response, Failure>>();
            drop(receiver);
            let undelivered = reply
                .send(Ok(response))
                .expect_err("caller abandoned the reply");
            assert!(leases.take_releases(FIRST).is_empty());
            drop(undelivered.0);
            assert_eq!(leases.take_releases(FIRST), [token]);
            assert!(leases.take_releases(FIRST).is_empty());
        }
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn generated_paths_preserve_native_units_and_reject_foreign_units() {
        use std::{ffi::OsString, path::PathBuf};

        #[cfg(unix)]
        let (wire, expected, foreign) = {
            use std::os::unix::ffi::OsStringExt as _;

            let units = vec![b'p', 0xff];
            (
                NativePath::Unix(units.clone()),
                OsString::from_vec(units),
                NativePath::Windows(vec![0x70]),
            )
        };
        #[cfg(windows)]
        let (wire, expected, foreign) = {
            use std::os::windows::ffi::OsStringExt as _;

            let units = vec![0x70, 0xd800];
            (
                NativePath::Windows(units.clone()),
                OsString::from_wide(&units),
                NativePath::Unix(vec![b'p']),
            )
        };

        let leases = Arc::new(FrameLeases::new());
        let plain = PathBuf::from("plain.parquet");
        let plain_wire = NativePath::from_path(&plain).unwrap();
        let mut last_token = 13;
        let (response, retires_worker) = leases
            .decode_reply(
                WireReply::GenerateSample(WireResult::Value(vec![plain_wire.clone(), wire])),
                FIRST,
                &mut last_token,
            )
            .unwrap();
        assert!(!retires_worker);
        assert!(matches!(
            response,
            Response::GenerateSample(Ok(paths)) if paths == [plain, PathBuf::from(expected)]
        ));
        assert!(matches!(
            leases.decode_reply(
                WireReply::GenerateSample(WireResult::Value(vec![plain_wire, foreign])),
                FIRST,
                &mut last_token,
            ),
            Err(WorkerFailure::Model(_))
        ));
        assert_eq!(last_token, 13);
    }

    #[test]
    fn operation_reply_preserves_rejection_and_only_typed_stops_retire() {
        let leases = Arc::new(FrameLeases::new());
        let invalid = WireEngineError::from_model(&EngineError::request("source", "unknown file"));
        let (rejected, retires_worker) = leases
            .decode_reply(
                WireReply::Scan(WireResult::Rejected(invalid)),
                FIRST,
                &mut 0,
            )
            .unwrap();
        assert!(matches!(
            rejected,
            Response::Frame(Err(QueryError::Rejected(error))) if
                error.is_invalid_request() && error.to_string() == "source: unknown file"
        ));
        assert!(!retires_worker);

        for stop in [
            EngineError::cancelled("worker frame operation"),
            EngineError::deadline_exceeded("worker frame operation"),
        ] {
            let (response, retires_worker) = leases
                .decode_reply(
                    WireReply::Schema(WireResult::Engine(WireEngineError::from_model(&stop))),
                    FIRST,
                    &mut 0,
                )
                .unwrap();
            assert!(matches!(
                response,
                Response::Schema(Err(QueryError::Engine(error))) if
                    error.is_cancelled() == stop.is_cancelled() &&
                    error.is_deadline_exceeded() == stop.is_deadline_exceeded()
            ));
            assert!(retires_worker);
        }
    }
}
