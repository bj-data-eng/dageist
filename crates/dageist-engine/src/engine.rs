//! The synchronous engine interface and its in-process table operations.

use std::fmt;
use std::path::{Path, PathBuf};

use polars::prelude::DataFrame;

use crate::document::{
    ColumnDescription, ConnectedColumn, DocumentExecution, DocumentGate, DocumentMode,
    InputDescription, Inputs, ParameterValue, Preview, Schema, StepId, execute_native,
};
use crate::questions::{InProcessEngine, PolarsQuestions, QueryError, RequestContext};
use crate::{
    Block, ColumnInfo, EngineError, FileFormat, Frame, InputError, ParquetTable, SampleSpec, Table,
    generate_documents,
};

/// An engine operation can fail to complete or return an ordinary request or data error.
pub type OperationResult<T> = Result<T, QueryError<EngineError>>;

/// A bounded set of materialized rows for the document editor's reports and previews.
pub struct WorkingRows(DataFrame);

impl fmt::Debug for WorkingRows {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkingRows")
    }
}

impl WorkingRows {
    /// Wraps existing materialized Polars rows for adapters and oracle fixtures.
    #[must_use]
    pub const fn of_native(frame: DataFrame) -> Self {
        Self(frame)
    }

    /// Borrows the native frame for adapters and oracle fixtures.
    #[must_use]
    pub const fn native(&self) -> &DataFrame {
        &self.0
    }

    /// The estimated bytes of the visible row buffers, which may share a larger allocation.
    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        self.0.estimated_size(true)
    }
}

/// A table open for metadata and block reads.
#[derive(Debug, Clone, Copy)]
pub enum TableRef<'a> {
    /// A materialized window of whole keys.
    Window(&'a Table),
    /// A table stored in Parquet files and read in blocks.
    Stored(&'a ParquetTable),
}

/// A table's dimensions and renderer metadata in table column order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableMetadata {
    /// The number of rows in the table.
    pub height: usize,
    /// The names, displayed dtypes and numeric alignment of its columns.
    pub columns: Vec<ColumnInfo>,
}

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
    ) -> Result<ParameterValue, QueryError<InputError>>;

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

impl Engine for InProcessEngine {
    fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        operation(request, || Frame::scan(path, format))
    }

    fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        operation(request, || frame.schema())
    }

    fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        operation(request, || frame.columns())
    }

    fn working_rows(
        &self,
        request: &RequestContext,
        frame: &Frame,
        rows: usize,
        stop: &dyn Fn() -> bool,
    ) -> OperationResult<Option<WorkingRows>> {
        operation(request, || {
            frame
                .working_until(rows, &|| stop() || request.check().is_err())
                .map(|rows| rows.map(WorkingRows::of_native))
        })
    }

    fn execute_document<'doc>(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
        mode: DocumentMode<'_>,
        steps: &[StepId],
        gate: &mut dyn DocumentGate<'doc>,
    ) -> OperationResult<Option<DocumentExecution>> {
        execute_native(self, request, inputs, mode, steps, gate)
    }

    fn render_preview(
        &self,
        request: &RequestContext,
        rows: &WorkingRows,
    ) -> OperationResult<Preview> {
        operation(request, || {
            crate::startup::ensure();
            Preview::of_native(rows.native()).map_err(EngineError::backend)
        })
    }

    fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        operation(request, || ConnectedColumn::read(frame, column))
    }

    fn read_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        text: &str,
    ) -> Result<ParameterValue, QueryError<InputError>> {
        operation(request, || ParameterValue::read(dtype, text))
    }

    fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        operation(request, || {
            inputs.describe().map_err(InputError::Unreadable)
        })
    }

    fn generate_sample(
        &self,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>> {
        operation(request, || generate_documents(directory, spec))
    }

    fn load_keys(
        &self,
        request: &RequestContext,
        directory: &Path,
        key_column: &str,
        keys: u32,
    ) -> OperationResult<Table> {
        operation(request, || Table::load_keys(directory, key_column, keys))
    }

    fn open_parquet(
        &self,
        request: &RequestContext,
        directory: &Path,
    ) -> OperationResult<ParquetTable> {
        operation(request, || ParquetTable::open(directory))
    }

    fn table_metadata(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<TableMetadata> {
        operation(request, || {
            let (height, columns) = match table {
                TableRef::Window(table) => (table.height(), table.columns()),
                TableRef::Stored(table) => (table.height(), table.columns()),
            };
            Ok(TableMetadata {
                height,
                columns: columns.to_vec(),
            })
        })
    }

    fn block(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
        offset: usize,
        length: usize,
        columns: &[String],
    ) -> OperationResult<Block> {
        operation(request, || match table {
            TableRef::Window(table) => table.block(offset, length, columns),
            TableRef::Stored(table) => table.block(offset, length, columns),
        })
    }
}

fn operation<T, E>(
    request: &RequestContext,
    perform: impl FnOnce() -> Result<T, E>,
) -> Result<T, QueryError<E>> {
    request.check()?;
    let result = perform();
    request.check()?;
    result.map_err(QueryError::Rejected)
}

#[cfg(test)]
mod tests {
    use polars::prelude::{IntoLazy, col, df};

    use super::*;
    use crate::document::Dtype;

    fn frame() -> Frame {
        Frame::of_lazy(
            df!("z" => [1_i64, 2, 3], "a" => ["one", "two", "three"])
                .expect("a frame")
                .lazy(),
        )
    }

    #[test]
    fn schema_and_working_rows_use_the_plan_and_preserve_column_order() {
        let engine: &dyn Engine = &InProcessEngine;
        let request = RequestContext::local();
        let frame = frame();

        let schema = engine.schema(&request, &frame).expect("the schema");
        assert_eq!(
            schema.iter().map(|field| field.name()).collect::<Vec<_>>(),
            ["z", "a"],
        );
        assert_eq!(schema.get("a"), Some(&Dtype::String));
        let columns = engine.columns(&request, &frame).expect("the columns");
        assert_eq!(
            columns
                .iter()
                .map(ColumnDescription::dtype)
                .collect::<Vec<_>>(),
            ["Int64", "String"],
        );

        let rows = engine
            .working_rows(&request, &frame, 2, &|| false)
            .expect("working rows")
            .expect("the request continued");
        assert_eq!(rows.native().shape(), (2, 2));
        assert!(rows.estimated_bytes() > 0);
        let preview = engine.render_preview(&request, &rows).expect("the preview");
        assert_eq!(
            preview.rows(),
            [
                [Some("1".to_owned()), Some("one".to_owned())].to_vec(),
                [Some("2".to_owned()), Some("two".to_owned())].to_vec(),
            ],
        );
    }

    #[test]
    fn native_failure_cooperative_stop_and_context_cancellation_stay_distinct() {
        let engine: &dyn Engine = &InProcessEngine;
        let request = RequestContext::local();
        let broken = Frame::of_lazy(frame().lazy().select([col("unknown")]));

        assert!(matches!(
            engine.schema(&request, &broken),
            Err(QueryError::Rejected(error)) if error.to_string().contains("unknown")
        ));
        assert!(matches!(
            engine.working_rows(&request, &broken, 2, &|| true),
            Ok(None)
        ));
        assert!(matches!(
            engine.working_rows(&request, &broken, 2, &|| {
                request.cancel();
                false
            }),
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
    }

    #[test]
    fn binding_questions_keep_the_native_reason_and_request_failure_separate() {
        let engine: &dyn Engine = &InProcessEngine;
        let request = RequestContext::local();
        assert!(matches!(
            engine.read_parameter(&request, "Boolean", "yes"),
            Err(QueryError::Rejected(InputError::Unreadable(reason)))
                if reason.to_string() == "\"yes\" is neither true nor false"
        ));
        assert!(matches!(
            engine.read_column(&request, &frame(), "missing"),
            Err(QueryError::Rejected(InputError::Unreadable(reason)))
                if reason.to_string().starts_with("reading the column: ") && reason.to_string().contains("missing")
        ));
        assert!(
            engine
                .describe_inputs(&request, &Inputs::new())
                .expect("the bindings")
                .is_empty()
        );
        request.cancel();
        assert!(matches!(
            engine.describe_inputs(&request, &Inputs::new()),
            Err(QueryError::Engine(error)) if error.is_cancelled()
        ));
    }
}
