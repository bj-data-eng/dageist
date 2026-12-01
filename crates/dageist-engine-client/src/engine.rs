//! The portable client as the neutral engine selected by application callers.

use std::path::{Path, PathBuf};

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Block, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    Engine, FileFormat, Frame, FrameCache, InputDescription, InputError, Inputs, OperationResult,
    ParquetTable, Preview, RequestContext, SampleSpec, Scalar, Schema, StepId, Table,
    TableMetadata, TableRef, WorkingRows,
};

use crate::EngineClient;

impl Engine for EngineClient {
    fn frame_cache(&self) -> Option<&dyn FrameCache> {
        Some(self.frames.as_ref())
    }

    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        EngineClient::scan(self, request, path, format)
    }

    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        EngineClient::schema(self, request, frame)
    }

    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        EngineClient::columns(self, request, frame)
    }

    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        EngineClient::working_rows(self, request, frame, rows, stop)
    }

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

    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        EngineClient::render_preview(self, request, rows)
    }

    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        EngineClient::read_column(self, request, frame, column)
    }

    fn read_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        text: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        EngineClient::read_parameter(self, request, dtype, text)
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        EngineClient::describe_inputs(self, request, inputs)
    }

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
