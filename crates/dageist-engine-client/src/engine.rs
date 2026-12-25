//! The portable client as the neutral engine selected by application callers: one implementation
//! of each capability, which together make it an [`Engine`](dageist_engine_contract::Engine).

use std::path::{Path, PathBuf};

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Block, Call, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    DocumentRuns, FileFormat, Frame, FrameCache, FrameCaching, FrameColumns, FrameRows, FrameScans,
    FrameSchemas, InputDescription, InputError, InputReads, Inputs, OperationResult, ParquetTable,
    Preview, Previews, RequestContext, SampleSpec, SampleTables, Scalar, Schema, StepId,
    StoredTables, Table, TableMetadata, TableRef, WorkingRows,
};

use crate::EngineClient;

impl FrameCaching for EngineClient {
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        Some(self.frames.as_ref())
    }
}

impl FrameScans for EngineClient {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        EngineClient::scan(self, request, path, format)
    }

    fn read_file(
        &self,
        request: &RequestContext,
        reader: &Call,
        file: &Path,
    ) -> OperationResult<Frame> {
        EngineClient::read_file(self, request, reader, file)
    }

    fn empty_frame(&self, request: &RequestContext) -> OperationResult<Frame> {
        EngineClient::empty_frame(self, request)
    }
}

impl FrameSchemas for EngineClient {
    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        EngineClient::schema(self, request, frame)
    }
}

impl FrameColumns for EngineClient {
    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        EngineClient::columns(self, request, frame)
    }
}

impl FrameRows for EngineClient {
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        EngineClient::working_rows(self, request, frame, rows, stop)
    }
}

impl DocumentRuns for EngineClient {
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        EngineClient::execute_document(self, request, inputs, mode, steps, gate)
    }
}

impl Previews for EngineClient {
    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        EngineClient::render_preview(self, request, rows)
    }
}

impl InputReads for EngineClient {
    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        EngineClient::read_column(self, request, frame, column)
    }

    fn parse_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        string: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        EngineClient::parse_parameter(self, request, dtype, string)
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        EngineClient::describe_inputs(self, request, inputs)
    }
}

impl SampleTables for EngineClient {
    fn generate_sample(
        &self,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>> {
        EngineClient::generate_sample(self, request, directory, spec)
    }

    fn load_keys(
        &self,
        request: &RequestContext,
        directory: &Path,
        key_column: &str,
        keys: u32,
    ) -> OperationResult<Table> {
        EngineClient::load_keys(self, request, directory, key_column, keys)
    }
}

impl StoredTables for EngineClient {
    fn open_parquet(
        &self,
        request: &RequestContext,
        directory: &Path,
    ) -> OperationResult<ParquetTable> {
        EngineClient::open_parquet(self, request, directory)
    }

    fn table_metadata(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<TableMetadata> {
        EngineClient::table_metadata(self, request, table)
    }

    fn block(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
        offset: usize,
        length: usize,
        columns: &[String],
    ) -> OperationResult<Block> {
        EngineClient::block(self, request, table, offset, length, columns)
    }
}
