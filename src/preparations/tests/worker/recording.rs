//! An engine that records the native work a walk and a collection do.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dageist_engine_contract::polars::{
    DateReadError, DurationError, DurationUse, LiteralError, LocalPolarsQuestions, MomentDtype,
    PatternError, QueryError, RangeCount, RangeError, RangeRequest,
};
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentDtype, DocumentExecution, DocumentGate,
    DocumentMode, Dtype, Engine, FileFormat, Frame, FrameCache, InputDescription, InputError,
    Inputs, LiteralValue, OperationResult, ParquetTable, Preview, RequestContext, SampleSpec,
    Scalar, Schema, StepId, Table, TableMetadata, TableRef, TimeZonePolicy, WorkingRows,
};
use dageist_polars::InProcessEngine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    Scan,
    Plan,
    Collect,
}

/// The in-process engine, with each scan, plan and collection it does recorded in order.
pub(super) struct Recording {
    native: InProcessEngine,
    cache_frames: bool,
    operations: Mutex<Vec<Operation>>,
}

impl Recording {
    /// An engine that parks frames, so that worked results can be retained.
    pub(super) fn caching_frames() -> Self {
        Self {
            native: InProcessEngine::new(),
            cache_frames: true,
            operations: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn take_operations(&self) -> Vec<Operation> {
        std::mem::take(&mut *self.operations.lock().unwrap())
    }

    fn record(&self, operation: Operation) {
        self.operations.lock().unwrap().push(operation);
    }
}

impl LocalPolarsQuestions for Recording {
    fn time_zone_policy(&self) -> TimeZonePolicy {
        self.native.time_zone_policy()
    }

    fn literal_dtype(
        &self,
        request: &RequestContext,
        value: &LiteralValue,
    ) -> Result<Option<Dtype>, QueryError<LiteralError>> {
        self.native.literal_dtype(request, value)
    }

    fn typed_literal(
        &self,
        request: &RequestContext,
        value: &LiteralValue,
        dtype: &DocumentDtype,
    ) -> Result<Scalar, QueryError<LiteralError>> {
        self.native.typed_literal(request, value, dtype)
    }

    fn read_date(
        &self,
        request: &RequestContext,
        text: &str,
    ) -> Result<String, QueryError<DateReadError>> {
        self.native.read_date(request, text)
    }

    fn check_pattern(
        &self,
        request: &RequestContext,
        text: &str,
    ) -> Result<(), QueryError<PatternError>> {
        self.native.check_pattern(request, text)
    }

    fn pattern_groups(
        &self,
        request: &RequestContext,
        text: &str,
    ) -> Result<Vec<String>, QueryError<PatternError>> {
        self.native.pattern_groups(request, text)
    }

    fn check_duration(
        &self,
        request: &RequestContext,
        text: &str,
        using: DurationUse,
        on: &MomentDtype,
    ) -> Result<(), QueryError<DurationError>> {
        self.native.check_duration(request, text, using, on)
    }

    fn range_count(
        &self,
        request: &RequestContext,
        range: &RangeRequest,
    ) -> Result<RangeCount, QueryError<RangeError>> {
        self.native.range_count(request, range)
    }
}

impl Engine for Recording {
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        if self.cache_frames {
            self.native.frame_cache()
        } else {
            None
        }
    }

    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        let frame = self.native.scan(request, path, format)?;
        self.record(Operation::Scan);
        Ok(frame)
    }

    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        self.native.schema(request, frame)
    }

    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        self.native.columns(request, frame)
    }

    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        if matches!(mode, DocumentMode::Plan { .. }) {
            self.record(Operation::Plan);
        }
        self.native
            .execute_document(request, inputs, mode, steps, gate)
    }

    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        limit: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        let rows = self.native.working_rows(request, frame, limit, stop)?;
        if rows.is_some() {
            self.record(Operation::Collect);
        }
        Ok(rows)
    }

    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        self.native.render_preview(request, rows)
    }

    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        self.native.read_column(request, frame, column)
    }

    fn read_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        text: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        self.native.read_parameter(request, dtype, text)
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        self.native.describe_inputs(request, inputs)
    }

    fn generate_sample(
        &self,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>> {
        self.native.generate_sample(request, directory, spec)
    }

    fn load_keys(
        &self,
        request: &RequestContext,
        directory: &Path,
        key: &str,
        keys: u32,
    ) -> OperationResult<Table> {
        self.native.load_keys(request, directory, key, keys)
    }

    fn open_parquet(
        &self,
        request: &RequestContext,
        directory: &Path,
    ) -> OperationResult<ParquetTable> {
        self.native.open_parquet(request, directory)
    }

    fn table_metadata(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<TableMetadata> {
        self.native.table_metadata(request, table)
    }

    fn block(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
        offset: usize,
        length: usize,
        columns: &[String],
    ) -> OperationResult<Block> {
        self.native.block(request, table, offset, length, columns)
    }
}
