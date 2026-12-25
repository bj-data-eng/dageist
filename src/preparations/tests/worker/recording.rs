//! An engine that records the native work a walk and a collection do.

use std::path::Path;
use std::sync::Mutex;

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Call, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    DocumentRuns, FileFormat, Frame, FrameCache, FrameCaching, FrameColumns, FrameRows, FrameScans,
    InputDescription, InputError, InputReads, Inputs, OperationResult, Preview, Previews,
    RequestContext, Scalar, StepId, WorkingRows,
};
use dageist_polars::InProcessEngine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    Scan,
    SchemaResolution,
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

impl FrameCaching for Recording {
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        if self.cache_frames {
            self.native.frame_cache()
        } else {
            None
        }
    }
}

impl FrameScans for Recording {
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

    fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        file: &Path,
    ) -> OperationResult<Frame> {
        self.native.read_file(request, reader, file)
    }

    fn empty_frame(&self, request: &RequestContext) -> OperationResult<Frame> {
        self.native.empty_frame(request)
    }
}

impl FrameColumns for Recording {
    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        self.native.columns(request, frame)
    }
}

impl FrameRows for Recording {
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
}

impl DocumentRuns for Recording {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        if matches!(mode, DocumentMode::SchemaResolution { .. }) {
            self.record(Operation::SchemaResolution);
        }
        self.native
            .execute_document(request, inputs, mode, steps, gate)
    }
}

impl Previews for Recording {
    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        self.native.render_preview(request, rows)
    }
}

impl InputReads for Recording {
    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        self.native.read_column(request, frame, column)
    }

    fn parse_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        string: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        self.native.parse_parameter(request, dtype, string)
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        self.native.describe_inputs(request, inputs)
    }
}
