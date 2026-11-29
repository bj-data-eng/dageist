//! Operations available through the selected dataframe engine.

use std::path::{Path, PathBuf};

use crate::polars::{PolarsQuestions, QueryError};
use crate::{
    Block, ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    EngineError, FileFormat, Frame, InputDescription, InputError, Inputs, ParquetTable, Preview,
    RequestContext, SampleSpec, Scalar, Schema, StepId, Table, TableMetadata, TableRef,
    WorkingRows,
};

/// The outcome of a table or document operation.
pub type OperationResult<T> = Result<T, QueryError<EngineError>>;

/// The engine operations used by the application, including its pure editor questions.
///
/// Ordinary request and data errors are [rejections](QueryError::Rejected). Failure to complete
/// a request, including expiry and explicit cancellation, is an [engine error](QueryError::Engine).
pub trait Engine: PolarsQuestions {
    /// Plans a scan at the supplied native path without collecting rows.
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame>;

    /// Resolves the plan's ordered schema without collecting rows.
    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema>;

    /// Resolves the columns and dtype names shown by the editor.
    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>>;

    /// Materializes up to the requested number of rows for the editor.
    ///
    /// A cooperative stop before native collection returns None. An explicit request
    /// cancellation or deadline produces an engine error.
    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>>;

    /// Executes one document transaction, asking the editor gate before each step.
    ///
    /// A cooperative stop discards the transaction and returns None.
    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>>;

    /// Formats collected preview rows, preserving their columns and display values.
    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview>;

    /// Reads a column of a bound frame as a list of its values.
    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>>;

    /// Reads the text of a parameter as a value of the specified dtype.
    fn read_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        text: &str,
    ) -> Result<Scalar, QueryError<InputError>>;

    /// Describes the named bindings, including first values for connected lists.
    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>>;

    /// Writes the sample to the directory and returns the generated paths.
    fn generate_sample(
        &self,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>>;

    /// Loads every row of the first requested distinct values of the key column.
    fn load_keys(
        &self,
        request: &RequestContext,
        directory: &Path,
        key_column: &str,
        keys: u32,
    ) -> OperationResult<Table>;

    /// Opens a stored Parquet table without materializing its rows.
    fn open_parquet(
        &self,
        request: &RequestContext,
        directory: &Path,
    ) -> OperationResult<ParquetTable>;

    /// Reads the table's dimensions and column metadata.
    fn table_metadata(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<TableMetadata>;

    /// Reads a row range and the selected columns as an Arrow IPC block of text.
    fn block(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
        offset: usize,
        length: usize,
        columns: &[String],
    ) -> OperationResult<Block>;
}
